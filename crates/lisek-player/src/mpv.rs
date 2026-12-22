//! libmpv backend: [`MpvPlayer`].
//!
//! - One `mpv_handle` per player, created with `vo=libmpv` so that video is
//!   drawn through the render API instead of a window of mpv's own.
//! - An event thread turns mpv events into [`PlayerStatus`] updates and
//!   [`PlayerEvent`] notifications.
//! - A render thread uses the software render API (`MPV_RENDER_API_TYPE_SW`)
//!   to draw each new video frame as RGBA at the size the UI asks for
//!   (mpv scales and letterboxes). See `docs/ADR-003-video-output.md`.
//!
//! Teardown order matters: both threads stop first, the render context is
//! freed by the render thread, and only then is the handle destroyed (when
//! the last `Arc<Core>` goes away).

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ffi::{self, Api, MpvHandle, MpvRenderContext, MpvRenderParam};
use crate::mpv_lib::{LoadError, MpvLibrary};
use crate::{
    PlaybackState, Player, PlayerError, PlayerEvent, PlayerStatus, Track, TrackKind, VideoFrame,
};

/// Largest frame the software renderer draws (pixels). Bigger widgets get a
/// frame scaled down to this area; the UI stretches it.
const MAX_FRAME_PIXELS: u64 = 3840 * 2160;

/// How often position updates are passed on to the UI.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Callback the player uses to tell the UI that something changed. Called
/// from the player's own threads; it must return quickly.
pub type Notify = Arc<dyn Fn(PlayerEvent) + Send + Sync>;

/// Settings fixed when the player is created.
#[derive(Debug, Clone)]
pub struct MpvOptions {
    /// HTTP `User-Agent` mpv sends.
    pub user_agent: String,
    /// Draw video frames (false: audio only, e.g. music).
    pub video: bool,
    /// Hardware decoding (`hwdec=auto-copy-safe`, frames copied back for the
    /// software renderer).
    pub hardware_decoding: bool,
    /// Size of the demuxer cache (read-ahead and seek-back buffer).
    pub cache: CacheSize,
    /// Extra mpv options, applied last (e.g. `ao=null` in tests).
    pub extra: Vec<(String, String)>,
    /// User preferences (`alang`, `slang`, ...). Applied after `extra`; one
    /// that this libmpv does not know is logged and skipped, not fatal.
    pub preferences: Vec<(String, String)>,
}

impl Default for MpvOptions {
    fn default() -> Self {
        Self {
            user_agent: format!("LisekMovie-Desktop/{}", env!("CARGO_PKG_VERSION")),
            video: true,
            hardware_decoding: true,
            cache: CacheSize::LARGE,
            extra: Vec::new(),
            preferences: Vec::new(),
        }
    }
}

/// Demuxer cache limits, in MiB: how much mpv reads ahead
/// (`demuxer-max-bytes`) and keeps behind the playing position for seeking
/// back (`demuxer-max-back-bytes`). mpv allocates it as it fills, so these
/// are the peak a long stream reaches, not what every stream takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheSize {
    pub ahead_mib: u32,
    pub back_mib: u32,
}

impl CacheSize {
    /// Video on a machine with more than 8 GiB of memory.
    pub const LARGE: Self = Self {
        ahead_mib: 150,
        back_mib: 50,
    };
    /// Video with 4-8 GiB.
    pub const MEDIUM: Self = Self {
        ahead_mib: 96,
        back_mib: 32,
    };
    /// Video with 4 GiB or less: ~1 minute of a 10 Mbit/s 1080p stream.
    pub const SMALL: Self = Self {
        ahead_mib: 64,
        back_mib: 16,
    };
    /// Music and audiobooks: minutes of even a lossless track.
    pub const AUDIO: Self = Self {
        ahead_mib: 24,
        back_mib: 8,
    };

    /// The video cache for a machine with `memory` bytes of RAM (`None`:
    /// unknown, the large cache).
    pub fn for_video(memory: Option<u64>) -> Self {
        const GIB: u64 = 1024 * 1024 * 1024;
        match memory {
            // "4 GiB" machines report a little less (memory kept by firmware).
            Some(bytes) if bytes <= 4 * GIB + GIB / 2 => Self::SMALL,
            Some(bytes) if bytes <= 8 * GIB + GIB / 2 => Self::MEDIUM,
            _ => Self::LARGE,
        }
    }
}

/// An `mpv_handle` and the library it came from.
struct Core {
    api: Api,
    handle: *mut MpvHandle,
    // Keeps the function pointers in `api` valid. Dropped after `handle`.
    _library: Arc<MpvLibrary>,
}

// SAFETY: the libmpv client API is thread-safe for a handle (client.h:
// "all functions are thread-safe" except where noted; we use none of those).
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Drop for Core {
    fn drop(&mut self) {
        // SAFETY: last reference; every render context was freed before.
        unsafe { (self.api.terminate_destroy)(self.handle) };
    }
}

impl Core {
    fn check(&self, code: c_int, what: &str) -> Result<(), PlayerError> {
        if code >= 0 {
            return Ok(());
        }
        // SAFETY: mpv_error_string returns a static string for any code.
        let message = unsafe { CStr::from_ptr((self.api.error_string)(code)) }.to_string_lossy();
        Err(PlayerError::Command(format!("{what}: {message}")))
    }

    fn set_option(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        let (n, v) = (cstring(name)?, cstring(value)?);
        // SAFETY: valid handle and NUL-terminated strings.
        let code = unsafe { (self.api.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) };
        self.check(code, name)
    }

    /// Sets an option that only some libmpv builds have (for example the
    /// Lua script switches `osc` and `ytdl`, which a build without Lua does
    /// not know). A missing option is skipped; any other error still fails.
    fn set_optional_option(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        let (n, v) = (cstring(name)?, cstring(value)?);
        // SAFETY: valid handle and NUL-terminated strings.
        let code = unsafe { (self.api.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) };
        if code == ffi::ERROR_OPTION_NOT_FOUND {
            tracing::debug!(%name, "mpv option not in this libmpv build, skipped");
            return Ok(());
        }
        self.check(code, name)
    }

    fn set_string(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        let (n, v) = (cstring(name)?, cstring(value)?);
        // SAFETY: as above.
        let code = unsafe { (self.api.set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) };
        self.check(code, name)
    }

    fn set_flag(&self, name: &str, value: bool) -> Result<(), PlayerError> {
        let n = cstring(name)?;
        let mut flag: c_int = value.into();
        // SAFETY: FORMAT_FLAG takes a pointer to an int.
        let code = unsafe {
            (self.api.set_property)(
                self.handle,
                n.as_ptr(),
                ffi::FORMAT_FLAG,
                (&raw mut flag).cast(),
            )
        };
        self.check(code, name)
    }

    fn set_double(&self, name: &str, value: f64) -> Result<(), PlayerError> {
        let n = cstring(name)?;
        let mut v = value;
        // SAFETY: FORMAT_DOUBLE takes a pointer to a double.
        let code = unsafe {
            (self.api.set_property)(
                self.handle,
                n.as_ptr(),
                ffi::FORMAT_DOUBLE,
                (&raw mut v).cast(),
            )
        };
        self.check(code, name)
    }

    fn get_double(&self, name: &str) -> Option<f64> {
        let n = CString::new(name).ok()?;
        let mut v = 0.0f64;
        // SAFETY: as above.
        let code = unsafe {
            (self.api.get_property)(
                self.handle,
                n.as_ptr(),
                ffi::FORMAT_DOUBLE,
                (&raw mut v).cast(),
            )
        };
        (code >= 0).then_some(v)
    }

    fn get_string(&self, name: &str) -> Option<String> {
        let n = CString::new(name).ok()?;
        // SAFETY: returns NULL or a string we must free with mpv_free.
        let raw = unsafe { (self.api.get_property_string)(self.handle, n.as_ptr()) };
        if raw.is_null() {
            return None;
        }
        // SAFETY: non-NULL, NUL-terminated, owned by us until mpv_free.
        let value = unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: allocated by mpv.
        unsafe { (self.api.free)(raw.cast()) };
        Some(value)
    }

    fn command(&self, args: &[&str]) -> Result<(), PlayerError> {
        let owned = args
            .iter()
            .map(|a| cstring(a))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointers: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: NULL-terminated array of valid strings, alive for the call.
        let code = unsafe { (self.api.command)(self.handle, pointers.as_mut_ptr()) };
        self.check(code, args.first().copied().unwrap_or("command"))
    }

    fn observe(&self, id: u64, name: &str, format: c_int) -> Result<(), PlayerError> {
        let n = cstring(name)?;
        // SAFETY: valid handle and name.
        let code = unsafe { (self.api.observe_property)(self.handle, id, n.as_ptr(), format) };
        self.check(code, name)
    }
}

fn cstring(value: &str) -> Result<CString, PlayerError> {
    CString::new(value).map_err(|_| PlayerError::Command(format!("NUL in argument: {value:?}")))
}

// Observed properties, by reply id.
const OBS_TIME_POS: u64 = 1;
const OBS_DURATION: u64 = 2;
const OBS_PAUSE: u64 = 3;
const OBS_BUFFERING: u64 = 4;
const OBS_EOF: u64 = 5;
const OBS_TRACKS: u64 = 6;
const OBS_VOLUME: u64 = 7;
const OBS_MUTE: u64 = 8;
const OBS_CACHE: u64 = 9;
const OBS_AID: u64 = 10;
const OBS_SID: u64 = 11;
const OBS_VIDEO_SIZE_W: u64 = 12;
const OBS_VIDEO_SIZE_H: u64 = 13;

/// The libmpv player.
pub struct MpvPlayer {
    core: Arc<Core>,
    status: Arc<Mutex<PlayerStatus>>,
    stopping: Arc<AtomicBool>,
    events: Option<JoinHandle<()>>,
    video: Option<VideoThread>,
}

impl std::fmt::Debug for MpvPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MpvPlayer")
            .field("video", &self.video.is_some())
            .finish_non_exhaustive()
    }
}

impl MpvPlayer {
    /// Creates a player on a loaded libmpv. `notify` is called from the
    /// player's threads whenever the status or the video frame changes.
    pub fn new(
        library: Arc<MpvLibrary>,
        options: &MpvOptions,
        notify: Notify,
    ) -> Result<Self, PlayerError> {
        let api =
            Api::load(&library).map_err(|e: LoadError| PlayerError::Unavailable(e.to_string()))?;
        // SAFETY: plain constructor; NULL on out-of-memory.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err(PlayerError::Unavailable("mpv_create failed".to_owned()));
        }
        let core = Arc::new(Core {
            api,
            handle,
            _library: library,
        });

        // Never read the user's mpv config or scripts, never open windows or
        // read the terminal: the app is the only UI.
        let base = [
            ("config", "no"),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("sub-auto", "no"),
            ("audio-display", "no"),
            ("cache", "yes"),
            ("network-timeout", "30"),
        ];
        for (name, value) in base {
            core.set_option(name, value)?;
        }
        core.set_option(
            "demuxer-max-bytes",
            &format!("{}MiB", options.cache.ahead_mib),
        )?;
        core.set_option(
            "demuxer-max-back-bytes",
            &format!("{}MiB", options.cache.back_mib),
        )?;
        // Script switches: they exist only when libmpv was built with a
        // scripting backend (Lua for osc/ytdl). Without one there are no
        // scripts to turn off.
        let scripts = [("osc", "no"), ("load-scripts", "no"), ("ytdl", "no")];
        for (name, value) in scripts {
            core.set_optional_option(name, value)?;
        }
        core.set_option("user-agent", &options.user_agent)?;
        core.set_option("vo", if options.video { "libmpv" } else { "null" })?;
        if !options.video {
            core.set_option("vid", "no")?;
        }
        core.set_option(
            "hwdec",
            if options.hardware_decoding {
                "auto-copy-safe"
            } else {
                "no"
            },
        )?;
        for (name, value) in &options.extra {
            core.set_option(name, value)?;
        }
        for (name, value) in &options.preferences {
            if let Err(error) = core.set_option(name, value) {
                tracing::warn!(%name, %value, %error, "mpv option not applied");
            }
        }
        // SAFETY: valid, not yet initialized handle.
        let code = unsafe { (core.api.initialize)(core.handle) };
        core.check(code, "mpv_initialize")?;

        for (id, name, format) in [
            (OBS_TIME_POS, "time-pos", ffi::FORMAT_DOUBLE),
            (OBS_DURATION, "duration", ffi::FORMAT_DOUBLE),
            (OBS_PAUSE, "pause", ffi::FORMAT_FLAG),
            (OBS_BUFFERING, "paused-for-cache", ffi::FORMAT_FLAG),
            (OBS_EOF, "eof-reached", ffi::FORMAT_FLAG),
            (OBS_TRACKS, "track-list", ffi::FORMAT_NONE),
            (OBS_VOLUME, "volume", ffi::FORMAT_DOUBLE),
            (OBS_MUTE, "mute", ffi::FORMAT_FLAG),
            (OBS_CACHE, "demuxer-cache-duration", ffi::FORMAT_DOUBLE),
            (OBS_AID, "aid", ffi::FORMAT_STRING),
            (OBS_SID, "sid", ffi::FORMAT_STRING),
            (OBS_VIDEO_SIZE_W, "dwidth", ffi::FORMAT_INT64),
            (OBS_VIDEO_SIZE_H, "dheight", ffi::FORMAT_INT64),
        ] {
            core.observe(id, name, format)?;
        }
        {
            let level = CString::new("warn").expect("static");
            // SAFETY: valid handle and string.
            unsafe { (core.api.request_log_messages)(core.handle, level.as_ptr()) };
        }

        let status = Arc::new(Mutex::new(PlayerStatus {
            volume: core.get_double("volume").unwrap_or(100.0),
            ..PlayerStatus::default()
        }));
        let video = if options.video {
            Some(VideoThread::start(core.clone(), notify.clone())?)
        } else {
            None
        };
        let stopping = Arc::new(AtomicBool::new(false));
        let events = {
            let (core, status, stopping) = (core.clone(), status.clone(), stopping.clone());
            std::thread::Builder::new()
                .name("mpv-events".to_owned())
                .spawn(move || event_loop(&core, &status, &stopping, &notify))
                .map_err(|e| PlayerError::Unavailable(e.to_string()))?
        };
        Ok(Self {
            core,
            status,
            stopping,
            events: Some(events),
            video,
        })
    }

    /// Size (physical pixels) of the area the video is shown in. The next
    /// frame is drawn at this size. Zero size suspends drawing until restored.
    pub fn set_video_size(&self, width: u32, height: u32) {
        if let Some(video) = &self.video {
            video.set_size(width, height);
        }
    }

    /// Takes the newest video frame, if one was drawn since the last call.
    pub fn take_frame(&self) -> Option<VideoFrame> {
        self.video.as_ref().and_then(VideoThread::take_frame)
    }

    /// Sets any mpv property from a string (e.g. `sub-margin-y`).
    pub fn set_property(&self, name: &str, value: &str) -> Result<(), PlayerError> {
        self.core.set_string(name, value)
    }

    /// Reads any mpv property as a string (diagnostics, tests).
    pub fn property(&self, name: &str) -> Option<String> {
        self.core.get_string(name)
    }

    fn lock(&self) -> MutexGuard<'_, PlayerStatus> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // SAFETY: valid handle; makes mpv_wait_event return.
        unsafe { (self.core.api.wakeup)(self.core.handle) };
        if let Some(events) = self.events.take() {
            let _ = events.join();
        }
        // VideoThread's Drop joins the render thread and frees the context;
        // `core` (and the handle) goes last.
        self.video.take();
    }
}

impl Player for MpvPlayer {
    fn load(&mut self, url: &str, start: Duration) -> Result<(), PlayerError> {
        let start = if start.is_zero() {
            "none".to_owned()
        } else {
            format!("{:.3}", start.as_secs_f64())
        };
        // `start` is an option that applies to the next file loaded.
        self.core.set_string("start", &start)?;
        {
            let mut status = self.lock();
            *status = PlayerStatus {
                state: PlaybackState::Loading,
                volume: status.volume,
                muted: status.muted,
                ..PlayerStatus::default()
            };
        }
        self.core.set_flag("pause", false)?;
        self.core.command(&["loadfile", url, "replace"])
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), PlayerError> {
        self.core.set_flag("pause", paused)
    }

    fn seek(&mut self, position: Duration) -> Result<(), PlayerError> {
        let target = format!("{:.3}", position.as_secs_f64());
        self.core.command(&["seek", &target, "absolute"])?;
        let mut status = self.lock();
        status.position = Some(position);
        status.ended = false;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), PlayerError> {
        self.core.command(&["stop"])?;
        let mut status = self.lock();
        status.state = PlaybackState::Idle;
        status.position = None;
        Ok(())
    }

    fn state(&self) -> PlaybackState {
        self.lock().state
    }

    fn position(&self) -> Option<Duration> {
        self.lock().position
    }

    fn status(&self) -> PlayerStatus {
        self.lock().clone()
    }

    fn set_volume(&mut self, volume: f64) -> Result<(), PlayerError> {
        self.core.set_double("volume", volume.clamp(0.0, 100.0))
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), PlayerError> {
        self.core.set_flag("mute", muted)
    }

    fn select_audio(&mut self, track: Option<i64>) -> Result<(), PlayerError> {
        self.core
            .set_string("aid", &track.map_or("no".to_owned(), |t| t.to_string()))
    }

    fn select_subtitle(&mut self, track: Option<i64>) -> Result<(), PlayerError> {
        self.core
            .set_string("sid", &track.map_or("no".to_owned(), |t| t.to_string()))
    }

    fn add_subtitle(
        &mut self,
        url: &str,
        title: Option<&str>,
        language: Option<&str>,
    ) -> Result<(), PlayerError> {
        self.core.command(&[
            "sub-add",
            url,
            "select",
            title.unwrap_or(""),
            language.unwrap_or(""),
        ])
    }
}

fn event_loop(core: &Core, status: &Mutex<PlayerStatus>, stopping: &AtomicBool, notify: &Notify) {
    let mut last_progress = Instant::now() - PROGRESS_INTERVAL;
    loop {
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        // SAFETY: valid handle; the event stays valid until the next call.
        let event = unsafe { &*(core.api.wait_event)(core.handle, 1.0) };
        let lock = || status.lock().unwrap_or_else(|e| e.into_inner());
        match event.event_id {
            ffi::EVENT_NONE => {}
            ffi::EVENT_SHUTDOWN => return,
            ffi::EVENT_LOG_MESSAGE => {
                // SAFETY: data is an mpv_event_log_message for this event.
                let log = unsafe { &*event.data.cast::<ffi::MpvEventLogMessage>() };
                // SAFETY: NUL-terminated strings owned by the event.
                let (prefix, text) = unsafe {
                    (
                        CStr::from_ptr(log.prefix).to_string_lossy(),
                        CStr::from_ptr(log.text).to_string_lossy(),
                    )
                };
                // mpv may print URLs carrying the playback ticket.
                tracing::debug!(target: "mpv", "{prefix}: {}", redact(text.trim_end()));
            }
            ffi::EVENT_START_FILE => {
                lock().state = PlaybackState::Loading;
                notify(PlayerEvent::StateChanged);
            }
            ffi::EVENT_FILE_LOADED => notify(PlayerEvent::Loaded),
            ffi::EVENT_PLAYBACK_RESTART => {
                {
                    let mut s = lock();
                    if s.state == PlaybackState::Loading || s.state == PlaybackState::Idle {
                        s.state = if s.paused {
                            PlaybackState::Paused
                        } else {
                            PlaybackState::Playing
                        };
                    }
                }
                notify(PlayerEvent::StateChanged);
            }
            ffi::EVENT_SEEK => notify(PlayerEvent::Seeking),
            ffi::EVENT_END_FILE => {
                // SAFETY: data is an mpv_event_end_file for this event.
                let end = unsafe { &*event.data.cast::<ffi::MpvEventEndFile>() };
                let mut s = lock();
                match end.reason {
                    ffi::END_FILE_ERROR => {
                        // SAFETY: static string for any code.
                        let message = unsafe { CStr::from_ptr((core.api.error_string)(end.error)) }
                            .to_string_lossy()
                            .into_owned();
                        s.state = PlaybackState::Idle;
                        s.error = Some(message.clone());
                        drop(s);
                        notify(PlayerEvent::Error(message));
                    }
                    ffi::END_FILE_EOF => {
                        s.state = PlaybackState::Ended;
                        s.ended = true;
                        drop(s);
                        notify(PlayerEvent::Ended);
                    }
                    ffi::END_FILE_STOP | ffi::END_FILE_QUIT => {
                        // Replaced by another file, or stopped by us.
                    }
                    _ => {}
                }
            }
            ffi::EVENT_PROPERTY_CHANGE => {
                // SAFETY: data is an mpv_event_property for this event.
                let property = unsafe { &*event.data.cast::<ffi::MpvEventProperty>() };
                let changed = apply_property(core, &mut lock(), event.reply_userdata, property);
                match changed {
                    Changed::Nothing => {}
                    Changed::Progress => {
                        if last_progress.elapsed() >= PROGRESS_INTERVAL {
                            last_progress = Instant::now();
                            notify(PlayerEvent::Progress);
                        }
                    }
                    Changed::State => notify(PlayerEvent::StateChanged),
                    Changed::Tracks => notify(PlayerEvent::TracksChanged),
                    Changed::Ended => notify(PlayerEvent::Ended),
                }
            }
            _ => {}
        }
    }
}

enum Changed {
    Nothing,
    Progress,
    State,
    Tracks,
    Ended,
}

fn apply_property(
    core: &Core,
    s: &mut PlayerStatus,
    id: u64,
    property: &ffi::MpvEventProperty,
) -> Changed {
    // SAFETY (all four closures): `data` points to a value of the type that
    // `format` names (mpv contract) until the next `mpv_wait_event`, and each
    // closure reads it only for its own format. NONE means unavailable.
    let double =
        || (property.format == ffi::FORMAT_DOUBLE).then(|| unsafe { *property.data.cast::<f64>() });
    let flag = || {
        (property.format == ffi::FORMAT_FLAG)
            .then(|| unsafe { *property.data.cast::<c_int>() } != 0)
    };
    let int =
        || (property.format == ffi::FORMAT_INT64).then(|| unsafe { *property.data.cast::<i64>() });
    let string = || {
        (property.format == ffi::FORMAT_STRING).then(|| unsafe {
            // SAFETY: for FORMAT_STRING `data` holds a `char *` to a
            // NUL-terminated string owned by mpv; it is copied right here.
            let p = *property.data.cast::<*const c_char>();
            CStr::from_ptr(p).to_string_lossy().into_owned()
        })
    };
    match id {
        OBS_TIME_POS => {
            s.position = double().map(|v| Duration::from_secs_f64(v.max(0.0)));
            Changed::Progress
        }
        OBS_DURATION => {
            s.duration = double()
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(Duration::from_secs_f64);
            Changed::Progress
        }
        OBS_PAUSE => {
            s.paused = flag().unwrap_or(false);
            if matches!(s.state, PlaybackState::Playing | PlaybackState::Paused) {
                s.state = if s.paused {
                    PlaybackState::Paused
                } else {
                    PlaybackState::Playing
                };
            }
            Changed::State
        }
        OBS_BUFFERING => {
            s.buffering = flag().unwrap_or(false);
            Changed::State
        }
        OBS_EOF => {
            let eof = flag().unwrap_or(false);
            if eof && !s.ended {
                s.ended = true;
                s.state = PlaybackState::Ended;
                return Changed::Ended;
            }
            if !eof {
                s.ended = false;
            }
            Changed::Nothing
        }
        OBS_TRACKS => {
            let json = core.get_string("track-list").unwrap_or_default();
            s.tracks = parse_track_list(&json);
            Changed::Tracks
        }
        OBS_VOLUME => {
            s.volume = double().unwrap_or(s.volume);
            Changed::State
        }
        OBS_MUTE => {
            s.muted = flag().unwrap_or(false);
            Changed::State
        }
        OBS_CACHE => {
            s.buffered = double().map(Duration::from_secs_f64);
            Changed::Nothing
        }
        OBS_AID => {
            s.audio = string().and_then(|v| v.parse().ok());
            Changed::Tracks
        }
        OBS_SID => {
            s.subtitle = string().and_then(|v| v.parse().ok());
            Changed::Tracks
        }
        OBS_VIDEO_SIZE_W => {
            let w = int().unwrap_or(0).max(0) as u32;
            s.video_size = Some((w, s.video_size.map_or(0, |v| v.1)));
            Changed::Nothing
        }
        OBS_VIDEO_SIZE_H => {
            let h = int().unwrap_or(0).max(0) as u32;
            s.video_size = Some((s.video_size.map_or(0, |v| v.0), h));
            Changed::Nothing
        }
        _ => Changed::Nothing,
    }
}

/// Parses mpv's `track-list` property (JSON when read as a string).
pub fn parse_track_list(json: &str) -> Vec<Track> {
    #[derive(serde::Deserialize)]
    struct Raw {
        id: i64,
        #[serde(rename = "type")]
        kind: String,
        #[serde(rename = "ff-index")]
        ff_index: Option<i64>,
        lang: Option<String>,
        title: Option<String>,
        codec: Option<String>,
        #[serde(default)]
        external: bool,
        #[serde(default)]
        default: bool,
        #[serde(default)]
        forced: bool,
        #[serde(default)]
        selected: bool,
        #[serde(rename = "external-filename")]
        external_filename: Option<String>,
    }
    let raw: Vec<Raw> = serde_json::from_str(json).unwrap_or_default();
    raw.into_iter()
        .filter_map(|t| {
            let kind = match t.kind.as_str() {
                "video" => TrackKind::Video,
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Subtitle,
                _ => return None,
            };
            // Never keep a URL (it carries the ticket); it is not needed.
            let _ = t.external_filename;
            Some(Track {
                id: t.id,
                kind,
                ff_index: t.ff_index,
                language: t.lang,
                title: t.title,
                codec: t.codec,
                external: t.external,
                default: t.default,
                forced: t.forced,
                selected: t.selected,
            })
        })
        .collect()
}

/// Hides `ticket=` and `token=` query values in a log line.
fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = ["ticket=", "token="]
        .iter()
        .filter_map(|key| rest.find(key).map(|i| (i, key.len())))
        .min()
    {
        let (start, key_len) = at;
        out.push_str(&rest[..start + key_len]);
        out.push_str("***");
        rest = &rest[start + key_len..];
        let end = rest.find(['&', ' ', '"', '\'']).unwrap_or(rest.len());
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

// ---- video ----------------------------------------------------------------

struct VideoState {
    size: (u32, u32),
    resized: bool,
    update: bool,
    shutdown: bool,
    frame: Option<VideoFrame>,
    serial: u64,
}

struct VideoShared {
    state: Mutex<VideoState>,
    wake: Condvar,
}

impl VideoShared {
    fn lock(&self) -> MutexGuard<'_, VideoState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct VideoThread {
    shared: Arc<VideoShared>,
    thread: Option<JoinHandle<()>>,
}

/// Render context pointer moved into the render thread.
struct RenderContext(*mut MpvRenderContext);
// SAFETY: the context is used by exactly one thread (the render thread) after
// creation; mpv allows that for the software render API.
unsafe impl Send for RenderContext {}

/// mpv's update callback: marks a new frame and wakes the render thread.
/// Must not call into mpv.
unsafe extern "C" fn on_update(context: *mut c_void) {
    // SAFETY: `context` is `Arc::as_ptr` of the VideoShared that the render
    // thread keeps alive until after mpv_render_context_free.
    let shared = unsafe { &*context.cast::<VideoShared>() };
    shared.lock().update = true;
    shared.wake.notify_one();
}

impl VideoThread {
    fn start(core: Arc<Core>, notify: Notify) -> Result<Self, PlayerError> {
        let api_type = CString::new("sw").expect("static");
        let mut params = [
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr().cast_mut().cast(),
            },
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context: *mut MpvRenderContext = std::ptr::null_mut();
        // SAFETY: valid handle created with vo=libmpv; params end with INVALID.
        let code = unsafe {
            (core.api.render_context_create)(&raw mut context, core.handle, params.as_mut_ptr())
        };
        core.check(code, "mpv_render_context_create")
            .map_err(|e| PlayerError::Unavailable(e.to_string()))?;

        let shared = Arc::new(VideoShared {
            state: Mutex::new(VideoState {
                size: (1280, 720),
                resized: true,
                update: false,
                shutdown: false,
                frame: None,
                serial: 0,
            }),
            wake: Condvar::new(),
        });
        // SAFETY: the callback context stays valid until the render thread
        // frees the render context (it holds a clone of `shared`).
        unsafe {
            (core.api.render_context_set_update_callback)(
                context,
                Some(on_update),
                Arc::as_ptr(&shared).cast_mut().cast(),
            );
        }
        let thread = {
            let shared = shared.clone();
            let context = RenderContext(context);
            std::thread::Builder::new()
                .name("mpv-render".to_owned())
                .spawn(move || render_loop(&core, context, &shared, &notify))
                .map_err(|e| PlayerError::Unavailable(e.to_string()))?
        };
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    fn set_size(&self, width: u32, height: u32) {
        let size = if width == 0 || height == 0 {
            (0, 0)
        } else {
            fit_frame(width, height)
        };
        let mut state = self.shared.lock();
        if state.size != size {
            state.size = size;
            state.frame = None;
            state.resized = true;
            drop(state);
            self.shared.wake.notify_one();
        }
    }

    fn take_frame(&self) -> Option<VideoFrame> {
        self.shared.lock().frame.take()
    }
}

impl Drop for VideoThread {
    fn drop(&mut self) {
        self.shared.lock().shutdown = true;
        self.shared.wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Keeps a requested frame size within [`MAX_FRAME_PIXELS`] and at least 2x2.
fn fit_frame(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (u64::from(width.max(2)), u64::from(height.max(2)));
    if w * h <= MAX_FRAME_PIXELS {
        return (w as u32, h as u32);
    }
    let scale = (MAX_FRAME_PIXELS as f64 / (w * h) as f64).sqrt();
    (
        ((w as f64 * scale) as u32).max(2),
        ((h as f64 * scale) as u32).max(2),
    )
}

/// mpv's rgb0 leaves the fourth byte undefined. Working on full groups of
/// pixels lets LLVM combine the masks into vector operations without any
/// alignment requirement or architecture-specific unsafe code.
fn make_opaque(pixels: &mut [u8]) {
    let (blocks, tail) = pixels.as_chunks_mut::<64>();
    for block in blocks {
        for pixel in block.as_chunks_mut::<4>().0 {
            *pixel = (u32::from_le_bytes(*pixel) | 0xff00_0000).to_le_bytes();
        }
    }
    for pixel in tail.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
}

fn render_loop(core: &Core, context: RenderContext, shared: &VideoShared, notify: &Notify) {
    let context = context.0;
    let format = CString::new("rgb0").expect("static");
    loop {
        let size = {
            let mut state = shared.lock();
            while !state.update && !state.resized && !state.shutdown {
                state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            if state.shutdown {
                break;
            }
            state.update = false;
            let resized = std::mem::take(&mut state.resized);
            // SAFETY: called from the render thread only.
            let flags = unsafe { (core.api.render_context_update)(context) };
            if flags & ffi::RENDER_UPDATE_FRAME == 0 && !resized {
                continue;
            }
            state.size
        };

        if size == (0, 0) {
            // Keep mpv's presentation clock running without allocating an
            // invisible software surface or waking Iced for every frame.
            let mut skip: c_int = 1;
            let mut params = [
                MpvRenderParam {
                    kind: ffi::RENDER_PARAM_SKIP_RENDERING,
                    data: (&raw mut skip).cast(),
                },
                MpvRenderParam {
                    kind: ffi::RENDER_PARAM_INVALID,
                    data: std::ptr::null_mut(),
                },
            ];
            // SAFETY: render thread owns context, skip lives through this call.
            unsafe { (core.api.render_context_render)(context, params.as_mut_ptr()) };
            continue;
        }
        let (width, height) = size;
        let stride = width as usize * 4;
        let mut pixels = vec![0u8; stride * height as usize];
        let mut sw_size = [width as c_int, height as c_int];
        let mut sw_stride = stride;
        let mut params = [
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_SW_SIZE,
                data: sw_size.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr().cast_mut().cast(),
            },
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_SW_STRIDE,
                data: (&raw mut sw_stride).cast(),
            },
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_SW_POINTER,
                data: pixels.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                kind: ffi::RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: buffer of stride*height bytes, alive for the call.
        let code = unsafe { (core.api.render_context_render)(context, params.as_mut_ptr()) };
        if code < 0 {
            tracing::debug!(code, "mpv software render failed");
            continue;
        }
        make_opaque(&mut pixels);
        {
            let mut state = shared.lock();
            if state.size != size {
                continue;
            }
            state.serial += 1;
            state.frame = Some(VideoFrame {
                width,
                height,
                pixels,
                serial: state.serial,
            });
        }
        notify(PlayerEvent::Frame);
    }
    // SAFETY: no render call is in progress; freeing stops further callbacks.
    unsafe { (core.api.render_context_free)(context) };
}

#[cfg(test)]
mod cache_tests {
    use super::CacheSize;

    #[test]
    fn video_cache_follows_memory() {
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(CacheSize::for_video(None), CacheSize::LARGE);
        assert_eq!(CacheSize::for_video(Some(2 * GIB)), CacheSize::SMALL);
        assert_eq!(
            CacheSize::for_video(Some(4 * GIB - (200 << 20))),
            CacheSize::SMALL
        );
        assert_eq!(CacheSize::for_video(Some(8 * GIB)), CacheSize::MEDIUM);
        assert_eq!(CacheSize::for_video(Some(16 * GIB)), CacheSize::LARGE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines_are_redacted() {
        assert_eq!(
            redact("Opening http://h/s?ticket=ABC&x=1 failed token=Z"),
            "Opening http://h/s?ticket=***&x=1 failed token=***"
        );
        assert_eq!(redact("plain"), "plain");
    }

    #[test]
    fn opaque_pixels_preserve_rgb_and_handle_partial_blocks() {
        for n in 0..=65 {
            let mut actual: Vec<u8> = (0..n * 4 + 2).map(|i| (i * 43) as u8).collect();
            let mut expected = actual.clone();
            for pixel in expected[1..1 + n * 4].as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            make_opaque(&mut actual[1..1 + n * 4]);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn frame_size_is_capped() {
        assert_eq!(fit_frame(1920, 1080), (1920, 1080));
        assert_eq!(fit_frame(0, 0), (2, 2));
        let (w, h) = fit_frame(7680, 4320);
        assert!(u64::from(w) * u64::from(h) <= MAX_FRAME_PIXELS);
        assert!((f64::from(w) / f64::from(h) - 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn parses_track_list() {
        let json = r#"[
            {"id":1,"type":"video","ff-index":0,"codec":"h264","selected":true},
            {"id":1,"type":"audio","ff-index":1,"lang":"pol","default":true,"selected":true},
            {"id":2,"type":"audio","ff-index":2,"lang":"eng","title":"Commentary"},
            {"id":1,"type":"sub","ff-index":3,"lang":"pol","forced":true},
            {"id":2,"type":"sub","external":true,"external-filename":"http://x/?ticket=SECRET"}
        ]"#;
        let tracks = parse_track_list(json);
        assert_eq!(tracks.len(), 5);
        assert_eq!(tracks[2].kind, TrackKind::Audio);
        assert_eq!(tracks[2].title.as_deref(), Some("Commentary"));
        assert!(tracks[3].forced);
        assert!(tracks[4].external);
        assert!(!format!("{tracks:?}").contains("SECRET"));
        assert!(parse_track_list("garbage").is_empty());
    }
}
