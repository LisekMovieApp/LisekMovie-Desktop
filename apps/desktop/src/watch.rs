//! Video player screen (`/watch/[id]` in the web panel).
//!
//! Starts a playback session on the server, plays its stream with libmpv
//! ([`MpvPlayer`]) and reports progress the way the server asks
//! (`docs/SERVER_API.md` §6): `play` on start, `pause`/`seek` on change, a
//! heartbeat on the server's interval and a final `stop`/`ended`.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Column, Space, button, column, container, image, mouse_area, row, slider, stack, text,
};
use iced::{
    Alignment, Background, Color, ContentFit, Element, Length, Padding, Subscription, Task,
};
use lisek_core::playback::{ClientCapabilities, NextEpisode, PlaybackProgress, ProgressAck};
use lisek_core::together::{Action, Refusal, out_of_step};
use lisek_core::{
    ApiClient, ApiError, ErrorKind, ProgressEvent, StartRequest, StartResponse, StreamProxy,
};
use lisek_core::{TrickplayManifest, TrickplayTile};
use lisek_player::mpv::{CacheSize, MpvOptions, MpvPlayer};
use lisek_player::mpv_lib::{MpvLibrary, default_candidates};
use lisek_player::{PlaybackState, Player, PlayerError, PlayerEvent, PlayerStatus, TrackKind};
use lisek_storage::Quality;
use lisek_storage::Settings;
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, widget};

use crate::app::api_error_text;
use crate::i18n::{Lang, tr};
use crate::names;
use crate::stats::{
    self, History, HistorySnapshot, Rating, Stats, StatsGroup, StatsLevel, StatsRow,
};
use crate::together::{self, Heard, InRoom};

/// Controls hide after this long without mouse movement while playing.
/// In a room, a player that drifts is moved at most this often.
const CORRECT_EVERY: Duration = Duration::from_secs(20);

const CONTROLS_TIMEOUT: Duration = Duration::from_secs(3);
/// Seconds the "next episode" card counts down before playing it.
const NEXT_COUNTDOWN: u64 = 10;
/// Step of the arrow keys.
const SEEK_STEP: Duration = Duration::from_secs(10);
/// Waits between reconnection attempts after the stream broke; the last one
/// repeats until [`RECONNECT_ATTEMPTS`] are used (about 5 minutes in all).
const RECONNECT_DELAYS: [u64; 6] = [1, 2, 4, 8, 15, 30];
const RECONNECT_ATTEMPTS: u32 = 14;
/// mpv's space under subtitles, in lines of a 720-line picture.
const SUBTITLE_MARGIN: u32 = 22;
/// Stalls this close together (count, window) lower the quality.
const STALLS_TO_LOWER: usize = 3;
const STALL_WINDOW: Duration = Duration::from_secs(120);
/// One stall this long lowers the quality at once.
const LONG_STALL: Duration = Duration::from_secs(8);
/// Buffering this long while playing counts as a lost connection.
const DEAD_STALL: Duration = Duration::from_secs(30);
/// Buffering right after a start or seek is expected, not a stall.
const SETTLE_TIME: Duration = Duration::from_secs(4);
/// An end of stream this far before the media's end is a broken connection.
const EARLY_END_MARGIN: Duration = Duration::from_secs(30);
/// How long a notice (quality lowered, connection back) stays on screen.
const NOTICE_TIME: Duration = Duration::from_secs(6);

/// What to play.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayRequest {
    pub item_id: String,
    /// Shown until the server answers.
    pub title: String,
    /// `true`: ignore the saved resume position.
    pub from_start: bool,
    /// Start here (seconds), e.g. at a chapter. Wins over `from_start`.
    pub start_at: Option<f64>,
    /// Audio track picked on the detail page (ffprobe index); `None`: the
    /// server's choice.
    pub audio: Option<i32>,
    /// Subtitle picked on the detail page: a track id, or empty for none;
    /// `None`: the server's choice.
    pub subtitle: Option<String>,
    /// Line under the title in the player (year, episode).
    pub subheading: Option<String>,
    /// The room this is watched in together with others.
    pub room: Option<String>,
}

/// Messages of the player screen.
#[derive(Debug, Clone)]
pub enum Message {
    // To the app.
    Close,
    SessionLost,
    // Internal.
    Started(Box<Result<Started, ApiError>>),
    NextLoaded(Option<NextEpisode>),
    /// Chapters and the picture summary of the file (statistics).
    DetailsLoaded(Vec<lisek_core::Chapter>, Option<String>),
    SeekChapter(f64),
    /// The answer to a progress report of the session with this id.
    Reported(String, Box<Result<ProgressAck, ApiError>>),
    Player(PlayerEvent),
    /// A video frame is in GPU memory and can be shown without a gap.
    FrameReady(Result<image::Allocation, image::Error>),
    Heartbeat,
    Tick,
    MouseMoved,
    TogglePause,
    SeekDrag(f32),
    SeekRelease,
    SeekBy(i64),
    Volume(f32),
    ToggleMute,
    ToggleMenu(Menu),
    CloseMenu,
    /// Subtitle size: 0 small, 1 medium, 2 large.
    SubtitleSize(u8),
    /// Box behind subtitles: 0 none to 4 (100 %).
    SubtitleBackground(u8),
    SelectAudio(i64),
    SelectSubtitle(Option<i64>),
    AddSubtitle(String),
    PlayNext,
    CancelNext,
    ToggleFullscreen,
    Key(keyboard::Event),
    /// Ask the server for another quality; playback goes on where it is.
    SelectQuality(Quality),
    /// Seek-bar previews: the manifest and its decoded sheets.
    TrickplayLoaded(Option<Arc<Trickplay>>),
    /// The pointer is over the seek bar, this many pixels from its left.
    SeekHover(f32),
    SeekHoverEnd,
    /// Show or hide the playback statistics.
    ToggleStats,
    /// The statistics switch of the settings menu: full panel or off.
    ToggleStatsFromMenu,
    /// Try to start again after an error.
    Retry,
    /// From the room this is watched in.
    Room(together::Message),
    CopyRoomLink,
}

/// The stream broke and the player is trying to get it back.
#[derive(Debug, Clone, Copy)]
struct Reconnect {
    /// Attempts made so far.
    attempt: u32,
    /// When the next attempt starts; `None` while one is running.
    at: Option<Instant>,
    /// Where to continue (seconds).
    resume_at: Option<f64>,
}

/// Where the pointer is on the seek bar. The bar tells when the pointer leaves it, but not
/// when it was hidden or rebuilt meanwhile; then the next move elsewhere ends the hover.
#[derive(Debug, Default)]
struct SeekHover {
    /// Distance from the left end of the bar (logical pixels).
    x: Option<f32>,
    /// The bar has reported a move the player has not heard of yet.
    reported: bool,
}

impl SeekHover {
    fn over(&mut self, x: f32) {
        *self = Self {
            x: Some(x),
            reported: true,
        };
    }

    /// The pointer moved somewhere over the player; for a move on the bar, the bar has
    /// reported it first. True when that ends the hover.
    fn pointer_moved(&mut self) -> bool {
        !std::mem::take(&mut self.reported) && self.x.take().is_some()
    }
}

/// Seek-bar preview thumbnails, decoded once per item.
#[derive(Debug)]
pub struct Trickplay {
    manifest: TrickplayManifest,
    /// RGBA sheets in manifest order; `None` where one failed to load.
    sheets: Vec<Option<::image::RgbaImage>>,
}

impl Trickplay {
    /// Loads the manifest and all its sheets; `None` without previews.
    async fn load(client: ApiClient, item_id: String) -> Option<Arc<Self>> {
        let manifest = match client.trickplay(&item_id).await {
            Ok(Some(manifest)) => manifest,
            Ok(None) => return None,
            Err(error) => {
                tracing::debug!(?error, "trickplay manifest failed");
                return None;
            }
        };
        let mut sheets = Vec::with_capacity(manifest.sheets.len());
        for url in &manifest.sheets {
            let sheet = match client.file_bytes(url, TRICKPLAY_SHEET_MAX).await {
                Ok(bytes) => ::image::load_from_memory(&bytes)
                    .map(|img| img.to_rgba8())
                    .map_err(|e| tracing::debug!(error = %e, "trickplay sheet undecodable"))
                    .ok(),
                Err(error) => {
                    tracing::debug!(?error, "trickplay sheet failed");
                    None
                }
            };
            sheets.push(sheet);
        }
        sheets
            .iter()
            .any(Option::is_some)
            .then(|| Arc::new(Self { manifest, sheets }))
    }

    /// The thumbnail at `seconds`, cut out of its sheet.
    fn thumbnail(&self, seconds: f64) -> Option<(TrickplayTile, image::Handle)> {
        let tile = self.manifest.tile_at(seconds)?;
        let sheet = self.sheets.get(tile.sheet)?.as_ref()?;
        if tile.x + tile.width > sheet.width() || tile.y + tile.height > sheet.height() {
            return None;
        }
        let cut =
            ::image::imageops::crop_imm(sheet, tile.x, tile.y, tile.width, tile.height).to_image();
        Some((
            tile,
            image::Handle::from_rgba(tile.width, tile.height, cut.into_raw()),
        ))
    }
}

/// A started session and, for `https` servers, the loopback proxy that
/// carries its streams (libmpv cannot use the client's TLS checks).
#[derive(Debug, Clone)]
pub struct Started {
    response: StartResponse,
    proxy: Option<Arc<StreamProxy>>,
}

/// Open track menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// Audio and subtitles.
    Subtitles,
    /// Quality, subtitle look, chapters.
    Quality,
}

/// Largest trickplay sheet accepted (bytes).
const TRICKPLAY_SHEET_MAX: u64 = 16 * 1024 * 1024;
/// Width of the preview above the seek bar (logical pixels).
const PREVIEW_WIDTH: f32 = 240.0;
/// Distance of the preview from the bottom of the window: above the seek
/// bar (control padding, button row, bar and gaps).
const PREVIEW_BOTTOM: f32 = 108.0;

/// The player screen.
pub struct Watch {
    lang: Lang,
    /// `None` when playing a downloaded file (no server, no reports).
    client: Option<ApiClient>,
    request: PlayRequest,
    session: Option<StartResponse>,
    proxy: Option<Arc<StreamProxy>>,
    player: Option<MpvPlayer>,
    status: PlayerStatus,
    /// The frame on screen. Holding its allocation keeps it drawable.
    frame: Option<image::Allocation>,
    /// A newer frame is being uploaded; frames that arrive meanwhile are
    /// picked up when it is done (only the latest one matters).
    frame_uploading: bool,
    frame_waiting: bool,
    error: Option<String>,
    heartbeat: Duration,
    /// Last `paused` state reported to the server.
    reported_paused: Option<bool>,
    finished: bool,
    /// The end of the media was handled (reported, countdown started).
    end_handled: bool,
    next: Option<NextEpisode>,
    next_deadline: Option<Instant>,
    seek_preview: Option<f32>,
    menu: Option<Menu>,
    /// Subtitle look (settings `subtitle_size`, `subtitle_background`).
    sub_size: u8,
    sub_back: u8,
    last_motion: Instant,
    fullscreen: bool,
    /// External subtitles already handed to mpv (server track ids).
    added_subtitles: Vec<String>,
    /// Size of the window, logical pixels; the video fills it.
    size: (f32, f32),
    /// Whether subtitles are currently lifted above the control bar.
    subtitles_lifted: u32,
    /// Count down to the next episode (else only offer it).
    autoplay_next: bool,
    /// Highest video height asked from the server (quality setting).
    max_height: Option<i32>,
    /// Chapters from the item details (file or generated scenes).
    chapters: Vec<lisek_core::Chapter>,
    /// Quality picked in the player (starts at the setting).
    quality: Quality,
    trickplay: Option<Arc<Trickplay>>,
    /// Pointer position over the seek bar (pixels from its left).
    seek_hover: SeekHover,
    /// The thumbnail shown above the seek bar and its time (seconds).
    preview: Option<(TrickplayTile, image::Handle, f64)>,
    /// Quality the user picked (the setting or the player menu); [`Self::quality`]
    /// may be lower after stalls.
    chosen_quality: Quality,
    /// The user picked a quality in this player: no automatic changes.
    quality_locked: bool,
    /// The server gave no lower quality of this video, so the original plays
    /// instead of [`Self::chosen_quality`].
    original_only: bool,
    /// Streams in a row that broke before their first picture.
    dead_starts: u32,
    /// Whether the current stream showed a picture.
    shown: bool,
    /// Reconnecting after the stream broke.
    reconnect: Option<Reconnect>,
    /// Attempts made since the stream last played: a new session alone does not
    /// mean that it works again.
    retries: u32,
    /// The error can be fixed by trying again (network, busy server).
    error_retry: bool,
    /// Recent stalls (start times) and the one going on.
    stalls: Vec<Instant>,
    stall_since: Option<Instant>,
    /// Last start of a stream or seek: buffering just after is expected.
    settled_from: Instant,
    /// The picture is not back yet after that start or seek.
    settling: bool,
    /// Last position seen while the stream was going (for resuming after it
    /// broke: mpv may report the broken stream as its end).
    last_position: Option<Duration>,
    /// A short message over the video and when it goes away.
    notice: Option<(String, Instant)>,
    /// Playback statistics: off, bar or full panel, and what they show
    /// (refreshed every tick).
    stats_level: StatsLevel,
    stats: Option<Stats>,
    /// The last minute of buffer and download speed, for the statistics.
    stats_history: History,
    /// The file's picture as the detail page names it ("4K HDR10 HEVC").
    source_video: Option<String>,
    /// Watching together with others.
    room: Option<InRoom>,
    /// When this player was last moved to where the room is.
    /// Tracks picked on the title's page still have to be set in the player.
    pick_pending: bool,
    /// Ask the server for the picked tracks. Off while the original file plays:
    /// it has all of them, and the server need not make a stream for one.
    server_tracks: bool,
    corrected: Option<Instant>,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch")
            .field("request", &self.request)
            .field("session", &self.session)
            .field("status", &self.status.state)
            .finish_non_exhaustive()
    }
}

/// libmpv, loaded once per process.
pub(crate) fn mpv_library() -> Result<Arc<MpvLibrary>, String> {
    static LIBRARY: OnceLock<Result<Arc<MpvLibrary>, String>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            MpvLibrary::load_first(&default_candidates())
                .map(Arc::new)
                .map_err(|e| e.to_string())
        })
        .clone()
}

/// Player notifications waiting for the subscription. There is at most one
/// player at a time; a new player replaces the receiver.
static EVENTS: Mutex<Option<mpsc::UnboundedReceiver<PlayerEvent>>> = Mutex::new(None);

/// Increases with every player, so the event subscription restarts.
static PLAYER_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The text shown when the player cannot start: "libmpv is missing" only
/// when the library itself could not be loaded, otherwise the start error.
pub(crate) fn player_error_text(lang: Lang, error: &PlayerError) -> String {
    match error {
        PlayerError::Unavailable(reason) => {
            format!("{} {reason}", tr(lang, "player.unavailable"))
        }
        PlayerError::Command(reason) => {
            format!("{} {reason}", tr(lang, "player.start_failed"))
        }
    }
}

pub(crate) fn create_player(settings: &Settings) -> Result<(MpvPlayer, u64), PlayerError> {
    let library = mpv_library().map_err(PlayerError::Unavailable)?;
    let (sender, receiver) = mpsc::unbounded();
    let options = MpvOptions {
        hardware_decoding: settings.hardware_decoding,
        cache: CacheSize::for_video(crate::system::total_memory()),
        preferences: settings.mpv_options(),
        ..MpvOptions::default()
    };
    let player = MpvPlayer::new(
        library,
        &options,
        Arc::new(move |event| {
            let _ = sender.unbounded_send(event);
        }),
    )?;
    *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(receiver);
    let serial = PLAYER_SERIAL.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    Ok((player, serial))
}

/// What the current player reports.
pub(crate) fn player_subscription() -> Subscription<PlayerEvent> {
    Subscription::run_with(
        PLAYER_SERIAL.load(std::sync::atomic::Ordering::SeqCst),
        player_events,
    )
}

fn player_events(_serial: &u64) -> mpsc::UnboundedReceiver<PlayerEvent> {
    EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        // No player: a stream that ends at once.
        .unwrap_or_else(|| mpsc::unbounded().1)
}

impl Watch {
    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Opens the player and starts a playback session.
    pub fn open(
        lang: Lang,
        client: ApiClient,
        request: PlayRequest,
        size: (f32, f32),
        settings: &Settings,
    ) -> (Self, Task<Message>) {
        let (player, error) = match create_player(settings) {
            Ok((player, _)) => (Some(player), None),
            Err(error) => (None, Some(player_error_text(lang, &error))),
        };
        let mut watch = Self {
            lang,
            client: Some(client),
            request,
            session: None,
            proxy: None,
            player,
            status: PlayerStatus::default(),
            frame: None,
            frame_uploading: false,
            frame_waiting: false,
            error,
            heartbeat: Duration::from_secs(u64::from(
                lisek_core::playback::DEFAULT_HEARTBEAT_SECONDS,
            )),
            reported_paused: None,
            finished: false,
            end_handled: false,
            next: None,
            next_deadline: None,
            seek_preview: None,
            menu: None,
            sub_size: settings.subtitle_size.min(2),
            sub_back: settings.subtitle_background.min(4),
            last_motion: Instant::now(),
            fullscreen: false,
            added_subtitles: Vec::new(),
            size,
            subtitles_lifted: SUBTITLE_MARGIN,
            autoplay_next: settings.autoplay_next,
            max_height: settings.quality.max_height(),
            chapters: Vec::new(),
            quality: settings.quality,
            trickplay: None,
            seek_hover: SeekHover::default(),
            preview: None,
            chosen_quality: settings.quality,
            quality_locked: false,
            reconnect: None,
            retries: 0,
            original_only: false,
            dead_starts: 0,
            shown: false,
            error_retry: false,
            stalls: Vec::new(),
            stall_since: None,
            settled_from: Instant::now(),
            settling: true,
            last_position: None,
            notice: None,
            stats_level: StatsLevel::Off,
            stats: None,
            stats_history: History::default(),
            source_video: None,
            room: None,
            pick_pending: false,
            server_tracks: false,
            corrected: None,
        };
        watch.room = watch.request.room.clone().map(InRoom::new);
        watch.resize(size);
        watch.apply_subtitle_style();
        if watch.player.is_none() {
            return (watch, Task::none());
        }
        let task = watch.start(None);
        (watch, task)
    }

    /// Plays a downloaded file: no server session, nothing reported. The
    /// caller keeps the position ([`Watch::position`]) for the next time.
    pub fn open_local(
        lang: Lang,
        request: PlayRequest,
        path: &std::path::Path,
        size: (f32, f32),
        settings: &Settings,
    ) -> Self {
        let (player, error) = match create_player(settings) {
            Ok((player, _)) => (Some(player), None),
            Err(error) => (None, Some(player_error_text(lang, &error))),
        };
        let start = Duration::from_secs_f64(request.start_at.unwrap_or(0.0).max(0.0));
        let mut watch = Self {
            lang,
            client: None,
            request,
            session: None,
            proxy: None,
            player,
            status: PlayerStatus::default(),
            frame: None,
            frame_uploading: false,
            frame_waiting: false,
            error,
            heartbeat: Duration::from_secs(u64::from(
                lisek_core::playback::DEFAULT_HEARTBEAT_SECONDS,
            )),
            reported_paused: None,
            finished: true,
            end_handled: false,
            next: None,
            next_deadline: None,
            seek_preview: None,
            menu: None,
            sub_size: settings.subtitle_size.min(2),
            sub_back: settings.subtitle_background.min(4),
            last_motion: Instant::now(),
            fullscreen: false,
            added_subtitles: Vec::new(),
            size,
            subtitles_lifted: SUBTITLE_MARGIN,
            autoplay_next: false,
            max_height: None,
            chapters: Vec::new(),
            quality: Quality::Original,
            trickplay: None,
            seek_hover: SeekHover::default(),
            preview: None,
            chosen_quality: Quality::Original,
            quality_locked: true,
            reconnect: None,
            retries: 0,
            original_only: false,
            dead_starts: 0,
            shown: false,
            error_retry: false,
            stalls: Vec::new(),
            stall_since: None,
            settled_from: Instant::now(),
            settling: true,
            last_position: None,
            notice: None,
            stats_level: StatsLevel::Off,
            stats: None,
            stats_history: History::default(),
            source_video: None,
            room: None,
            pick_pending: false,
            server_tracks: false,
            corrected: None,
        };
        watch.resize(size);
        watch.apply_subtitle_style();
        if let Some(player) = &mut watch.player
            && let Err(error) = player.load(&path.to_string_lossy(), start)
        {
            watch.error = Some(error.to_string());
        }
        watch
    }

    /// Whether this plays a downloaded file.
    pub fn is_offline(&self) -> bool {
        self.client.is_none()
    }

    /// The item played and where it is now (seconds), and its length.
    pub fn position(&self) -> (String, Option<f64>, Option<f64>) {
        (
            self.request.item_id.clone(),
            self.status.position.map(|p| p.as_secs_f64()),
            self.status.duration.map(|d| d.as_secs_f64()),
        )
    }

    fn start(&self, start_position: Option<f64>) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let item = self.request.item_id.clone();
        let ask = self.server_tracks || self.max_height.is_some();
        let request = StartRequest {
            // libmpv downmixes by itself, so all 8 channels are accepted.
            client: Some(ClientCapabilities::desktop(8, (0, 0))),
            start_position_seconds: start_position
                .or(self.request.start_at)
                .or(self.request.from_start.then_some(0.0)),
            max_height: self.max_height,
            audio_stream_index: self.request.audio.filter(|_| ask),
            subtitle: self
                .request
                .subtitle
                .clone()
                .filter(|id| ask || lisek_core::playback::embedded_index(id).is_none()),
            ..StartRequest::default()
        };
        Task::perform(
            async move {
                let response = client.start_playback(&item, &request).await?;
                let proxy = if client.address().is_encrypted() {
                    Some(Arc::new(StreamProxy::start(&client).await?))
                } else {
                    None
                };
                Ok(Started { response, proxy })
            },
            |r| Message::Started(Box::new(r)),
        )
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    /// The episode to play next, once the user asked for it.
    pub fn next_request(&self) -> Option<PlayRequest> {
        self.next.as_ref().map(|next| PlayRequest {
            item_id: next.id.clone(),
            title: next.title.clone(),
            from_start: false,
            start_at: None,
            subheading: Some(format!("S{}:E{}", next.season, next.episode)),
            ..Default::default()
        })
    }

    /// Quality the user left the player at (kept for the next video). A
    /// quality lowered automatically after stalls is not kept.
    pub fn saved_quality(&self) -> Quality {
        self.chosen_quality
    }

    /// Subtitle size and background the user left the player at.
    pub fn subtitle_style(&self) -> (u8, u8) {
        (self.sub_size, self.sub_back)
    }

    /// Size (`sub-scale`) and the box behind subtitles (web "Tło napisów").
    fn apply_subtitle_style(&self) {
        let Some(player) = &self.player else {
            return;
        };
        let scale = ["0.8", "1.0", "1.3"][usize::from(self.sub_size.min(2))];
        let _ = player.set_property("sub-scale", scale);
        if self.sub_back == 0 {
            let _ = player.set_property("sub-border-style", "outline-and-shadow");
            let _ = player.set_property("sub-outline-color", "#FF000000");
            let _ = player.set_property("sub-back-color", "#00000000");
        } else {
            let alpha = [0x40, 0x80, 0xbf, 0xff][usize::from(self.sub_back.min(4) - 1)];
            let _ = player.set_property("sub-border-style", "opaque-box");
            let _ = player.set_property("sub-back-color", &format!("#{alpha:02X}000000"));
            let _ = player.set_property("sub-outline-color", &format!("#{alpha:02X}000000"));
        }
    }

    /// Volume the user left the player at, once a player ran.
    pub fn volume(&self) -> Option<f32> {
        // `status` is the default until the player reported once.
        self.player
            .as_ref()
            .filter(|_| self.session.is_some())
            .map(|p| p.status().volume as f32)
    }

    /// Window resized (logical pixels).
    pub fn resize(&mut self, size: (f32, f32)) {
        self.size = size;
        if let Some(player) = &self.player {
            player.set_video_size(size.0.round() as u32, size.1.round() as u32);
        }
    }

    /// `minimized`: the window is minimized, so the controls need no timer;
    /// only a next-episode countdown keeps it.
    pub fn subscription(&self, minimized: bool) -> Subscription<Message> {
        let mut subs = vec![player_subscription().map(Message::Player)];
        if self.session.is_some() && !self.finished {
            subs.push(iced::time::every(self.heartbeat).map(|_| Message::Heartbeat));
        }
        if let (Some(room), Some(client)) = (&self.room, &self.client) {
            subs.push(room.subscription(client).map(Message::Room));
        }
        // Hides the controls and drives the next-episode countdown and
        // reconnection attempts.
        if !minimized
            || self.next_deadline.is_some()
            || self.reconnect.is_some()
            || (self.session.is_some()
                && (self.status.buffering || self.status.state == PlaybackState::Loading))
        {
            subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    /// Ends the server session (`stop`). Called when leaving the screen.
    pub fn stop(&mut self) -> Task<Message> {
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        if self.finished {
            return Task::none();
        }
        self.finished = true;
        self.report(ProgressEvent::Stop)
    }

    /// The final `stop` report as a future, for closing the window: the app
    /// waits for it (briefly) before exiting. `None` when nothing is open.
    pub fn final_report(&mut self) -> Option<impl Future<Output = ()> + Send + 'static> {
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        if self.finished {
            return None;
        }
        self.finished = true;
        let (client, progress) = self.progress(ProgressEvent::Stop)?;
        Some(async move {
            let _ = client.report_progress(&progress).await;
        })
    }

    /// The place to report and to come back to. The player knows none while it opens a
    /// stream and after one broke; reporting 0 then would lose the saved place.
    fn place(&self) -> f64 {
        place(self.status.position, self.last_position)
    }

    fn progress(&self, event: ProgressEvent) -> Option<(ApiClient, PlaybackProgress)> {
        let session = self.session.as_ref()?;
        let progress = PlaybackProgress {
            session_id: session.session_id.clone(),
            position_seconds: self.place(),
            duration_seconds: self
                .status
                .duration
                .map(|d| d.as_secs_f64())
                .or(session.duration_seconds)
                .unwrap_or(0.0),
            paused: self.status.paused,
            event,
            buffered_seconds: self.status.buffered.map(|b| b.as_secs_f64()),
            dropped_frames: self
                .player
                .as_ref()
                .and_then(|p| p.property("frame-drop-count"))
                .and_then(|v| v.parse().ok()),
        };
        Some((self.client.clone()?, progress))
    }

    fn report(&mut self, event: ProgressEvent) -> Task<Message> {
        let Some((client, progress)) = self.progress(event) else {
            return Task::none();
        };
        let session = progress.session_id.clone();
        Task::perform(
            async move { client.report_progress(&progress).await },
            move |r| Message::Reported(session, Box::new(r)),
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.lift_subtitles();
        task
    }

    /// Keeps subtitles above the control bar while it is shown.
    fn lift_subtitles(&mut self) {
        let margin = if self.controls_visible() {
            lifted_margin(self.size.1)
        } else {
            SUBTITLE_MARGIN
        };
        if margin == self.subtitles_lifted {
            return;
        }
        self.subtitles_lifted = margin;
        if let Some(player) = &self.player {
            let _ = player.set_property("sub-margin-y", &margin.to_string());
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Close | Message::SessionLost => Task::none(),
            Message::Started(result) => self.on_started(*result),
            // A room is for one title.
            Message::NextLoaded(_) if self.room.is_some() => Task::none(),
            Message::NextLoaded(next) => {
                self.next = next;
                if self.next.is_some() && self.status.ended && self.autoplay_next {
                    self.next_deadline = Some(Instant::now() + Duration::from_secs(NEXT_COUNTDOWN));
                }
                Task::none()
            }
            Message::Reported(session, result) => match *result {
                Ok(ack) => {
                    self.heartbeat = ack.heartbeat();
                    Task::none()
                }
                Err(error) if error.status() == Some(401) => Task::done(Message::SessionLost),
                // The server ended this session (it restarted, or the item was
                // removed). Ask for a new one; if the item is gone, that
                // answer leaves the player.
                Err(error)
                    if error.status() == Some(404)
                        && !self.finished
                        && self.reconnect.is_none()
                        && self
                            .session
                            .as_ref()
                            .is_some_and(|s| s.session_id == session) =>
                {
                    self.begin_reconnect()
                }
                Err(error) => {
                    tracing::debug!(?error, "progress report failed");
                    Task::none()
                }
            },
            Message::Player(event) => self.on_player_event(event),
            Message::FrameReady(result) => {
                self.frame_uploading = false;
                match result {
                    // The old frame stays until this point, so the screen is
                    // never empty between two frames.
                    Ok(allocation) => self.frame = Some(allocation),
                    Err(error) => tracing::debug!(?error, "video frame upload failed"),
                }
                if std::mem::take(&mut self.frame_waiting) {
                    return self.upload_frame();
                }
                Task::none()
            }
            Message::Heartbeat => {
                if self.status.state == PlaybackState::Playing {
                    self.report(ProgressEvent::Heartbeat)
                } else {
                    Task::none()
                }
            }
            Message::Tick => {
                let now = Instant::now();
                if self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
                    self.notice = None;
                }
                self.sample_history(now);
                if self.stats_level != StatsLevel::Off {
                    self.stats = self.collect_stats();
                }
                if let Some(Reconnect { at: Some(at), .. }) = self.reconnect
                    && now >= at
                {
                    return self.reconnect_now();
                }
                // A buffering event may arrive within the initial grace period and never repeat.
                self.track_stall();
                if let Some(task) = self.check_stall(now) {
                    return task;
                }
                if let Some(deadline) = self.next_deadline
                    && now >= deadline
                {
                    self.next_deadline = None;
                    return Task::done(Message::PlayNext);
                }
                Task::none()
            }
            Message::ToggleStats => {
                self.stats_level = self.stats_level.next();
                self.stats = self.collect_stats();
                Task::none()
            }
            Message::ToggleStatsFromMenu => {
                // The full panel, seen once the menu closes.
                self.stats_level = if self.stats_level == StatsLevel::Off {
                    self.menu = None;
                    StatsLevel::Full
                } else {
                    StatsLevel::Off
                };
                self.stats = self.collect_stats();
                Task::none()
            }
            Message::Retry => {
                if !self.error_retry || self.player.is_none() {
                    return Task::none();
                }
                // Unknown when nothing has played yet: the server knows the place.
                let resume_at = self
                    .status
                    .position
                    .or(self.last_position)
                    .map(|p| p.as_secs_f64());
                self.error = None;
                self.error_retry = false;
                self.reconnect = Some(Reconnect {
                    attempt: 0,
                    at: None,
                    resume_at,
                });
                self.reconnect_now()
            }
            Message::MouseMoved => {
                self.last_motion = Instant::now();
                if self.seek_hover.pointer_moved() {
                    self.update_preview();
                }
                Task::none()
            }
            Message::TogglePause => {
                self.last_motion = Instant::now();
                if self.status.ended {
                    self.tell_room(Action::Play, Duration::ZERO);
                    return self.seek_to(Duration::ZERO);
                }
                if let Some(player) = &mut self.player {
                    let _ = player.set_paused(!self.status.paused);
                }
                let action = if self.status.paused {
                    Action::Play
                } else {
                    Action::Pause
                };
                self.tell_room(action, self.status.position.unwrap_or_default());
                Task::none()
            }
            Message::SeekDrag(value) => {
                self.last_motion = Instant::now();
                self.seek_preview = Some(value);
                self.update_preview();
                Task::none()
            }
            Message::SeekRelease => {
                let task = match self.seek_preview.take() {
                    Some(value) => self.move_to(Duration::from_secs_f32(value.max(0.0))),
                    None => Task::none(),
                };
                self.update_preview();
                task
            }
            Message::SeekHover(x) => {
                self.last_motion = Instant::now();
                self.seek_hover.over(x);
                self.update_preview();
                Task::none()
            }
            Message::SeekHoverEnd => {
                self.seek_hover = SeekHover::default();
                self.update_preview();
                Task::none()
            }
            Message::TrickplayLoaded(trickplay) => {
                self.trickplay = trickplay;
                self.update_preview();
                Task::none()
            }
            Message::SelectQuality(quality) => {
                self.menu = None;
                if self.session.is_none() {
                    return Task::none();
                }
                // Also when it plays already, because the app went to it by itself:
                // the pick is what the next videos start with.
                self.chosen_quality = quality;
                self.quality_locked = true;
                self.original_only = false;
                if quality == self.quality {
                    return Task::none();
                }
                self.quality = quality;
                self.dead_starts = 0;
                self.max_height = quality.max_height();
                self.restart()
            }
            Message::DetailsLoaded(chapters, video) => {
                self.chapters = chapters;
                self.source_video = video;
                Task::none()
            }
            Message::SeekChapter(seconds) => {
                self.menu = None;
                self.move_to(Duration::from_secs_f64(seconds.max(0.0)))
            }
            Message::SeekBy(seconds) => {
                self.last_motion = Instant::now();
                let now = self.status.position.unwrap_or_default().as_secs_f64();
                let mut target = (now + seconds as f64).max(0.0);
                if let Some(duration) = self.status.duration {
                    target = target.min(duration.as_secs_f64() - 1.0).max(0.0);
                }
                self.move_to(Duration::from_secs_f64(target))
            }
            Message::Volume(volume) => {
                if let Some(player) = &mut self.player {
                    let _ = player.set_volume(f64::from(volume));
                    if self.status.muted {
                        let _ = player.set_muted(false);
                    }
                }
                Task::none()
            }
            Message::ToggleMute => {
                if let Some(player) = &mut self.player {
                    let _ = player.set_muted(!self.status.muted);
                }
                Task::none()
            }
            Message::ToggleMenu(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
                Task::none()
            }
            Message::CloseMenu => {
                self.menu = None;
                Task::none()
            }
            Message::SubtitleSize(size) => {
                self.sub_size = size.min(2);
                self.apply_subtitle_style();
                Task::none()
            }
            Message::SubtitleBackground(back) => {
                self.sub_back = back.min(4);
                self.apply_subtitle_style();
                Task::none()
            }
            Message::SelectAudio(id) => {
                self.menu = None;
                self.settle();
                // Kept for the next stream of this title (another quality, a
                // reconnection).
                if let Some(index) = self.stream_index(TrackKind::Audio, id) {
                    self.request.audio = Some(index);
                }
                if let Some(player) = &mut self.player {
                    let _ = player.select_audio(Some(id));
                }
                Task::none()
            }
            Message::SelectSubtitle(id) => {
                self.menu = None;
                self.pick_pending = false;
                self.settle();
                self.request.subtitle = match id {
                    None => Some(String::new()),
                    Some(id) => self
                        .stream_index(TrackKind::Subtitle, id)
                        .map(|index| format!("s{index}")),
                };
                if let Some(player) = &mut self.player {
                    let _ = player.select_subtitle(id);
                }
                Task::none()
            }
            Message::AddSubtitle(id) => {
                self.menu = None;
                self.add_server_subtitle(&id);
                Task::none()
            }
            Message::PlayNext | Message::CancelNext => {
                self.next_deadline = None;
                if matches!(message, Message::CancelNext) {
                    self.next = None;
                }
                Task::none()
            }
            Message::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                let mode = if self.fullscreen {
                    iced::window::Mode::Fullscreen
                } else {
                    iced::window::Mode::Windowed
                };
                iced::window::latest().and_then(move |id| iced::window::set_mode(id, mode))
            }
            Message::Key(event) => self.on_key(event),
            Message::Room(message) => self.on_room(message),
            Message::CopyRoomLink => {
                let (Some(room), Some(client)) = (&self.room, &self.client) else {
                    return Task::none();
                };
                let link = client.room_link(&room.code);
                self.show_notice(self.t("together.copied").to_owned());
                iced::clipboard::write(link)
            }
        }
    }

    // ---- watching together -------------------------------------------------

    /// Whether the player can be told where to be.
    fn can_follow(&self) -> bool {
        self.session.is_some()
            && self.status.position.is_some()
            && !matches!(
                self.status.state,
                PlaybackState::Idle | PlaybackState::Loading
            )
    }

    /// The user did something: the others do the same.
    fn tell_room(&mut self, action: Action, position: Duration) {
        let ready = self.can_follow();
        if let Some(room) = &mut self.room {
            room.held = false;
            if ready {
                room.did(action, position.as_secs_f64());
            }
        }
    }

    /// The user moved to another place.
    fn move_to(&mut self, position: Duration) -> Task<Message> {
        self.tell_room(Action::Seek, position);
        self.seek_to(position)
    }

    fn on_room(&mut self, message: together::Message) -> Task<Message> {
        let Some(room) = &mut self.room else {
            return Task::none();
        };
        match room.hear(message) {
            Heard::Nothing => Task::none(),
            Heard::Be(place, now) => self.follow(place.playing, place.position(), now),
            Heard::Refused => {
                // Goes on alone.
                if std::mem::take(&mut room.held)
                    && let Some(player) = &mut self.player
                {
                    let _ = player.set_paused(false);
                }
                Task::none()
            }
            Heard::Did(Action::Seek, position, by) => {
                let playing = room
                    .waiting
                    .map_or(!self.status.paused, |place| place.playing);
                let task = self.follow(playing, position, true);
                self.show_notice(self.t("together.moved").replace("{name}", &by));
                task
            }
            Heard::Did(action, position, by) => {
                let playing = action == Action::Play;
                let task = self.follow(playing, position, true);
                let key = if playing {
                    "together.played"
                } else {
                    "together.paused"
                };
                self.show_notice(self.t(key).replace("{name}", &by));
                task
            }
        }
    }

    /// Brings the player to where the room is. `now`: somebody has just done
    /// something, so small differences count as well.
    fn follow(&mut self, playing: bool, position: f64, now: bool) -> Task<Message> {
        let ready = self.can_follow();
        let Some(room) = &mut self.room else {
            return Task::none();
        };
        if !ready {
            room.wait_for(playing, position);
            return Task::none();
        }
        room.waiting = None;
        room.held = false;
        let end = self
            .known_duration()
            .checked_sub(Duration::from_secs(1))
            .map(|d| d.as_secs_f64())
            .filter(|d| *d > 0.0);
        // The room's clock runs on after the end of the film.
        if self.status.ended && end.is_some_and(|end| position >= end) {
            return Task::none();
        }
        let position = end.map_or(position, |end| position.min(end));
        let here = self.status.position.unwrap_or_default().as_secs_f64();
        // A slow connection would otherwise jump again before it recovers.
        let patient = !now
            && self
                .corrected
                .is_some_and(|at| at.elapsed() < CORRECT_EVERY);
        let mut task = Task::none();
        if !patient && out_of_step(here, position, now) {
            self.corrected = Some(Instant::now());
            task = self.seek_to(Duration::from_secs_f64(position));
        }
        if self.status.paused == playing
            && let Some(player) = &mut self.player
        {
            let _ = player.set_paused(!playing);
        }
        task
    }

    /// Ends the current server session and starts a new one at the same
    /// position (after a quality change).
    fn restart(&mut self) -> Task<Message> {
        let position = self.place();
        // Unload the old stream first: the stop report ends its server
        // session, and mpv would report the cut stream as "loading failed"
        // (seen when switching quality).
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        let stop = if self.finished {
            Task::none()
        } else {
            self.report(ProgressEvent::Stop)
        };
        self.session = None;
        self.reported_paused = None;
        self.finished = false;
        self.end_handled = false;
        self.next_deadline = None;
        self.added_subtitles.clear();
        self.error = None;
        self.error_retry = false;
        self.stalls.clear();
        self.settle();
        // The new session only after the old one is closed on the server.
        stop.chain(self.start(Some(position)))
    }

    /// The stream broke: stop it and try again shortly where it stopped.
    fn begin_reconnect(&mut self) -> Task<Message> {
        let resume_at = self
            .last_position
            .or(self.status.position)
            .map(|p| p.as_secs_f64());
        tracing::info!(?resume_at, "stream lost, reconnecting");
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        // Try to close the old session; on a dead network this just fails.
        let stop = if self.finished {
            Task::none()
        } else {
            self.report(ProgressEvent::Stop)
        };
        self.session = None;
        self.reported_paused = None;
        self.finished = false;
        self.end_handled = false;
        self.added_subtitles.clear();
        self.stall_since = None;
        self.stalls.clear();
        // The quality the app lowered on its own does not play at all: back to
        // the one the viewer has chosen.
        if self.retries >= 2 && self.quality != self.chosen_quality && !self.original_only {
            self.quality = self.chosen_quality;
            self.max_height = self.quality.max_height();
            self.quality_locked = true;
        }
        if gives_no_picture(self.dead_starts, self.quality) {
            self.play_original();
        }
        if self.retries >= RECONNECT_ATTEMPTS {
            self.retries = 0;
            self.error_retry = true;
            let reason = self.status.error.as_deref().unwrap_or("…");
            self.error = Some(format!("{} {reason}", self.t("player.failed")));
            return stop;
        }
        let delay = RECONNECT_DELAYS[(self.retries as usize).min(RECONNECT_DELAYS.len() - 1)];
        self.reconnect = Some(Reconnect {
            attempt: self.retries,
            at: Some(Instant::now() + Duration::from_secs(delay)),
            resume_at,
        });
        stop
    }

    /// Notes a stream that broke, and whether it ever showed a picture.
    fn stream_broke(&mut self) -> Task<Message> {
        self.dead_starts = if self.shown { 0 } else { self.dead_starts + 1 };
        self.begin_reconnect()
    }

    /// The connection is fine, the server's stream of a lower quality was not:
    /// trying it once more, or the original, is still the start.
    fn still_starting(&self, reconnect: &Reconnect) -> bool {
        let given_up = self.original_only && self.dead_starts == 0;
        let trying = self.dead_starts > 0 && self.quality != Quality::Original;
        !self.shown && (given_up || trying) && reconnect.attempt <= 3
    }

    /// The server gives no lower quality of this video: the original from now
    /// on. The viewer's choice stays for the next video.
    fn play_original(&mut self) {
        tracing::info!(quality = ?self.quality, "no such stream, playing the original");
        self.quality = Quality::Original;
        self.max_height = None;
        self.quality_locked = true;
        self.original_only = true;
        self.dead_starts = 0;
        self.show_notice(self.t("player.quality_original_only").to_owned());
    }

    /// Starts the next reconnection attempt.
    fn reconnect_now(&mut self) -> Task<Message> {
        let Some(reconnect) = &mut self.reconnect else {
            return Task::none();
        };
        reconnect.attempt += 1;
        reconnect.at = None;
        let resume_at = reconnect.resume_at;
        self.session = None;
        self.error = None;
        self.added_subtitles.clear();
        self.start(resume_at)
    }

    /// The attempt failed: wait longer, or give up after the last one.
    fn schedule_reconnect(&mut self, error: &ApiError) {
        let Some(reconnect) = &mut self.reconnect else {
            return;
        };
        if reconnect.attempt >= RECONNECT_ATTEMPTS {
            self.reconnect = None;
            self.error_retry = true;
            self.error = Some(api_error_text(self.lang, error));
            return;
        }
        let index = (reconnect.attempt as usize).min(RECONNECT_DELAYS.len() - 1);
        reconnect.at = Some(Instant::now() + Duration::from_secs(RECONNECT_DELAYS[index]));
        tracing::debug!(attempt = reconnect.attempt, ?error, "reconnect failed");
    }

    /// The number of a player's track in the original file, while that plays.
    fn stream_index(&self, kind: TrackKind, id: i64) -> Option<i32> {
        if self.session.as_ref().is_none_or(|s| s.hls) {
            return None;
        }
        let track = self.status.tracks(kind).find(|t| t.id == id)?;
        i32::try_from(track.ff_index.filter(|_| !track.external)?).ok()
    }

    /// A seek or another track fills the buffer again: not a slow connection.
    fn settle(&mut self) {
        self.settled_from = Instant::now();
        self.settling = true;
        self.stall_since = None;
    }

    /// Notes when playback stops to fill the buffer (not after a start or
    /// seek, and not when paused).
    fn track_stall(&mut self) {
        let playing =
            !self.status.paused && !self.status.ended && self.session.is_some() && !self.finished;
        // A stream that never starts (no first frame) is watched too, so a
        // hung start ends in a reconnect; only real stalls count towards
        // lowering the quality.
        let opening = self.status.state == PlaybackState::Loading;
        let stalled = (self.status.buffering || opening) && playing;
        self.settling = still_settling(self.settling, stalled, self.settled_from.elapsed());
        match (stalled, self.stall_since) {
            (true, None) if self.settled_from.elapsed() >= SETTLE_TIME => {
                let now = Instant::now();
                self.stall_since = Some(now);
                self.stalls
                    .retain(|t| now.duration_since(*t) < STALL_WINDOW);
                if !opening && !self.settling {
                    self.stalls.push(now);
                }
            }
            (false, Some(_)) => self.stall_since = None,
            _ => {}
        }
    }

    /// Lowers the quality after repeated or long stalls; a stall that does
    /// not end is treated as a lost connection.
    fn check_stall(&mut self, now: Instant) -> Option<Task<Message>> {
        if self.is_offline() || self.session.is_none() || self.finished {
            return None;
        }
        let since = self.stall_since?;
        let stalled_for = now.saturating_duration_since(since);
        if stalled_for >= DEAD_STALL && self.reconnect.is_none() {
            return Some(self.begin_reconnect());
        }
        self.stalls
            .retain(|t| now.saturating_duration_since(*t) < STALL_WINDOW);
        // A slow start (the server may still be starting a transcode) or a
        // slow seek is not a reason to lower the quality; the dead-stall
        // reconnect above still covers one that never comes.
        if self.settling || self.status.state == PlaybackState::Loading {
            return None;
        }
        let repeated = self.stalls.len() >= STALLS_TO_LOWER;
        if (repeated || stalled_for >= LONG_STALL)
            && let Some(lower) = self.lower_quality()
        {
            tracing::info!(
                ?lower,
                stalls = self.stalls.len(),
                "lowering quality after stalls"
            );
            self.quality = lower;
            self.max_height = lower.max_height();
            let text = self
                .t("player.quality_lowered")
                .replace("{quality}", &quality_label(self.lang, lower));
            self.show_notice(text);
            return Some(self.restart());
        }
        None
    }

    /// Whether the stream ended well before the media's end.
    fn stopped_early(&self) -> bool {
        let duration = self
            .session
            .as_ref()
            .and_then(|s| s.duration_seconds)
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(Duration::from_secs_f64)
            .unwrap_or_else(|| self.known_duration());
        premature_end(self.last_position, duration)
    }

    /// The next quality down, if the player may change it on its own.
    fn lower_quality(&self) -> Option<Quality> {
        if self.quality_locked || self.is_offline() || self.session.is_none() {
            return None;
        }
        let source = self.session.as_ref().and_then(|s| s.source_height);
        match self.quality {
            Quality::Original if source.is_some_and(|h| h > 1080) => Some(Quality::P1080),
            Quality::Original | Quality::P1080 => Some(Quality::P720),
            Quality::P720 => Some(Quality::P480),
            Quality::P480 => None,
        }
    }

    fn show_notice(&mut self, text: String) {
        self.notice = Some((text, Instant::now() + NOTICE_TIME));
    }

    /// A mpv property, if set and not empty.
    fn prop(&self, name: &str) -> Option<String> {
        self.player
            .as_ref()
            .and_then(|p| p.property(name))
            .filter(|v| !v.is_empty())
    }

    fn prop_f64(&self, name: &str) -> Option<f64> {
        self.prop(name).and_then(|v| v.parse::<f64>().ok())
    }

    /// One sample a second of buffer and download speed, for the chart.
    fn sample_history(&mut self, now: Instant) {
        if self.player.is_none() || self.status.state != PlaybackState::Playing {
            return;
        }
        let buffer = self.prop_f64("demuxer-cache-duration").unwrap_or(0.0) as f32;
        let speed = self.prop_f64("cache-speed").unwrap_or(0.0) as f32 * 8.0;
        self.stats_history.add(now, buffer, speed);
    }

    /// The statistics: the server's mode and why, then picture, sound and
    /// network, each value with a rating where one makes sense.
    fn collect_stats(&self) -> Option<Stats> {
        if self.stats_level == StatsLevel::Off {
            return None;
        }
        let (mode, mode_rating, short) = match &self.session {
            Some(session) => match session.playback_mode() {
                lisek_core::PlaybackMode::DirectPlay => (
                    self.t("stats.direct"),
                    Rating::Good,
                    self.t("stats.short_direct"),
                ),
                lisek_core::PlaybackMode::Remux => (
                    self.t("stats.remux"),
                    Rating::Warn,
                    self.t("stats.short_remux"),
                ),
                lisek_core::PlaybackMode::Transcode => (
                    self.t("stats.transcode"),
                    Rating::Bad,
                    self.t("stats.short_transcode"),
                ),
            },
            None if self.is_offline() => (
                self.t("stats.offline"),
                Rating::Good,
                self.t("stats.offline"),
            ),
            None => return None,
        };
        let mut reasons: Vec<String> = Vec::new();
        for code in self.session.iter().flat_map(|s| s.reasons.iter()) {
            let text = stats::reason_key(code)
                .map(|key| self.t(key).to_owned())
                .unwrap_or_else(|| code.clone());
            if !reasons.contains(&text) {
                reasons.push(text);
            }
        }
        let delivered = self.session.as_ref().map(|s| &s.delivered);
        let row = |label: &'static str, value: String, rating: Option<Rating>| StatsRow {
            label,
            value,
            rating,
        };

        // Picture: the file, what arrives, how it is decoded and how smoothly.
        let mut picture = Vec::new();
        let lowered = self.quality != self.chosen_quality && !self.original_only;
        let mut quality = quality_label(self.lang, self.quality);
        if lowered {
            quality = format!("{quality} ({})", self.t("stats.lowered"));
        }
        picture.push(row(
            "player.quality",
            quality,
            lowered.then_some(Rating::Warn),
        ));
        if let Some(source) = &self.source_video {
            picture.push(row("stats.source", source.clone(), None));
        }
        let size = self
            .prop("video-params/w")
            .zip(self.prop("video-params/h"))
            .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
        let mut arriving = None;
        if let Some((w, h)) = size {
            let mut line = [
                stats::resolution_name(w, h),
                self.prop("current-tracks/video/codec")
                    .or_else(|| self.prop("video-format"))
                    .map(|c| stats::codec_name(&c)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            let hdr = matches!(
                self.prop("video-params/gamma").as_deref(),
                Some("pq" | "hlg")
            );
            let range = if hdr {
                "HDR"
            } else if delivered.is_some_and(|d| d.tone_mapped) {
                self.t("stats.sdr_from_hdr")
            } else {
                "SDR"
            };
            line.push_str(&format!(" · {range}"));
            if let Some(fps) = self
                .prop_f64("container-fps")
                .or_else(|| self.prop_f64("estimated-vf-fps"))
                .filter(|f| *f > 0.0)
            {
                line.push_str(&format!(" · {}", stats::fps_name(fps)));
            }
            arriving = Some(line);
        }
        if let Some(line) = &arriving {
            picture.push(row("stats.arriving", line.clone(), None));
        }
        let bitrate = self.prop_f64("video-bitrate").filter(|b| *b > 0.0);
        if let Some(rate) = bitrate {
            picture.push(row(
                "stats.bitrate",
                format!("{:.1} Mb/s", rate / 1e6),
                None,
            ));
        }
        picture.push(match self.prop("hwdec-current").as_deref() {
            None | Some("no") => row(
                "stats.decoder",
                self.t("stats.software").to_owned(),
                Some(Rating::Warn),
            ),
            Some(hw) => row(
                "stats.decoder",
                format!("{} ({hw})", self.t("stats.hardware")),
                Some(Rating::Good),
            ),
        });
        let dropped = self.prop_f64("frame-drop-count").unwrap_or(0.0)
            + self.prop_f64("decoder-frame-drop-count").unwrap_or(0.0);
        let frames = self.prop_f64("estimated-frame-number").unwrap_or(0.0);
        if frames > 0.0 {
            let share = dropped * 100.0 / frames.max(dropped);
            picture.push(row(
                "stats.dropped",
                self.t("stats.dropped_of")
                    .replace("{n}", &format!("{dropped:.0}"))
                    .replace("{total}", &format!("{frames:.0}"))
                    .replace("{share}", &format!("{share:.2}")),
                Some(stats::dropped_rating(share)),
            ));
        } else {
            picture.push(row("stats.dropped", format!("{dropped:.0}"), None));
        }

        // Sound: the track picked in the file and what arrives.
        let mut sound = Vec::new();
        if let Some(session) = &self.session {
            let picked = self.request.audio.or(session.selected_audio_stream_index);
            let track = match picked {
                Some(index) => session.audio_tracks.iter().find(|t| t.index == index),
                None => session.audio_tracks.iter().find(|t| t.is_default),
            };
            if let Some(track) = track {
                let mut parts = Vec::new();
                let codec = [
                    track.codec.as_deref().map(stats::codec_name),
                    track
                        .channels
                        .and_then(|c| stats::channels_name(c.max(0) as u32)),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
                if !codec.is_empty() {
                    parts.push(codec);
                }
                if let Some(language) = track.language.as_deref().filter(|l| !l.is_empty()) {
                    parts.push(names::language(self.lang, language));
                }
                if !parts.is_empty() {
                    sound.push(row("stats.source", parts.join(" · "), None));
                }
            }
        }
        if let Some(codec) = self.prop("audio-codec-name") {
            let channels = self
                .prop("audio-params/channel-count")
                .and_then(|c| c.parse::<u32>().ok())
                .and_then(stats::channels_name);
            let line = [Some(stats::codec_name(&codec)), channels]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            sound.push(row("stats.arriving", line, None));
        }

        // Network: buffer ahead, download speed against the stream, stalls.
        let mut network = Vec::new();
        let playing = self.status.state == PlaybackState::Playing;
        let buffer = self.prop_f64("demuxer-cache-duration");
        if let Some(cache) = buffer {
            network.push(row(
                "stats.buffer",
                format!("{cache:.1} s"),
                Some(stats::buffer_rating(cache, playing)),
            ));
        }
        let speed = self
            .prop_f64("cache-speed")
            .map(|b| b * 8.0)
            .filter(|b| *b > 0.0);
        if let Some(bits) = speed {
            let mut line = format!("{:.1} Mb/s", bits / 1e6);
            if let Some(needed) = bitrate {
                line.push_str(&format!(
                    " {}",
                    self.t("stats.needed")
                        .replace("{n}", &format!("{:.0}", (needed / 1e6).max(1.0)))
                ));
            }
            network.push(row(
                "stats.network",
                line,
                bitrate.map(|needed| stats::network_rating(bits, needed)),
            ));
        }
        let stalls = self.stalls.len();
        network.push(row(
            "stats.stalls",
            self.t("stats.stalls_value")
                .replace("{n}", &stalls.to_string()),
            Some(match stalls {
                0 => Rating::Neutral,
                1..STALLS_TO_LOWER => Rating::Warn,
                _ => Rating::Bad,
            }),
        ));

        let mut summary = vec![short.to_owned()];
        if let Some(line) = &arriving {
            summary.push(line.split(" · ").next().unwrap_or_default().to_owned());
        }
        if let Some(cache) = buffer {
            summary.push(
                self.t("stats.short_buffer")
                    .replace("{n}", &format!("{cache:.0}")),
            );
        }
        if let Some(bits) = speed {
            summary.push(format!("{:.0} Mb/s", bits / 1e6));
        }
        summary.push(
            self.t("stats.short_dropped")
                .replace("{n}", &format!("{dropped:.0}")),
        );

        Some(Stats {
            mode: mode.to_owned(),
            mode_rating,
            reasons: (!reasons.is_empty()).then(|| reasons.join(" · ")),
            groups: vec![
                StatsGroup {
                    title: "stats.group_video",
                    rows: picture,
                },
                StatsGroup {
                    title: "stats.group_audio",
                    rows: sound,
                },
                StatsGroup {
                    title: "stats.group_network",
                    rows: network,
                },
            ],
            summary: summary.join(" · "),
            history: self.stats_history.snapshot(&self.stalls, Instant::now()),
        })
    }

    /// Duration of the media, as far as it is known.
    fn known_duration(&self) -> Duration {
        self.status
            .duration
            .or(self
                .session
                .as_ref()
                .and_then(|s| s.duration_seconds)
                .map(Duration::from_secs_f64))
            .unwrap_or_default()
    }

    /// Width of the seek bar in logical pixels (the bar fills the window
    /// between the control padding).
    fn seekbar_width(&self) -> f32 {
        // Side padding, then the "−1:23:45" column and its gap.
        (self.size.0 - 2.0 * self.side() - 80.0 - gap::S4).max(1.0)
    }

    /// Picks the thumbnail for the dragged or hovered moment.
    fn update_preview(&mut self) {
        let Some(trickplay) = &self.trickplay else {
            self.preview = None;
            return;
        };
        let duration = self.known_duration().as_secs_f64();
        let seconds = match (self.seek_preview, self.seek_hover.x) {
            (Some(value), _) => f64::from(value),
            (None, Some(x)) if duration > 0.0 => {
                f64::from((x / self.seekbar_width()).clamp(0.0, 1.0)) * duration
            }
            _ => {
                self.preview = None;
                return;
            }
        };
        let tile = trickplay.manifest.tile_at(seconds);
        match (&mut self.preview, tile) {
            // Same thumbnail: only the time moves.
            (Some((shown, _, at)), Some(tile)) if *shown == tile => *at = seconds,
            _ => {
                self.preview = trickplay
                    .thumbnail(seconds)
                    .map(|(tile, handle)| (tile, handle, seconds));
            }
        }
    }

    fn seek_to(&mut self, position: Duration) -> Task<Message> {
        if let Some(player) = &mut self.player {
            let _ = player.seek(position);
            if self.status.ended {
                let _ = player.set_paused(false);
            }
        }
        self.status.position = Some(position);
        self.last_position = Some(position);
        self.settle();
        self.status.ended = false;
        self.end_handled = false;
        self.next_deadline = None;
        self.report(ProgressEvent::Seek)
    }

    /// URL the player opens for a server-relative stream or subtitle URL.
    fn media_url(&self, relative: &str) -> String {
        match &self.proxy {
            Some(proxy) => proxy.local_url(relative),
            None => match &self.client {
                Some(client) => client.stream_url(relative).to_string(),
                None => relative.to_owned(),
            },
        }
    }

    fn on_started(&mut self, result: Result<Started, ApiError>) -> Task<Message> {
        let session = match result {
            Ok(Started { response, proxy }) => {
                self.proxy = proxy;
                response
            }
            Err(error) if error.status() == Some(401) => return Task::done(Message::SessionLost),
            Err(error)
                if error.kind() == ErrorKind::TranscodeLimit
                    && self.quality != Quality::Original =>
            {
                self.play_original();
                return self.start(self.last_position.map(|p| p.as_secs_f64()));
            }
            Err(error) if error.is_temporary() && self.reconnect.is_some() => {
                self.schedule_reconnect(&error);
                return Task::none();
            }
            // The item was removed while it was playing.
            Err(error) if error.kind() == ErrorKind::NotFound && self.reconnect.is_some() => {
                return Task::done(Message::Close);
            }
            Err(error) => {
                self.reconnect = None;
                self.error_retry = error.is_temporary();
                self.error = Some(api_error_text(self.lang, &error));
                return Task::none();
            }
        };
        self.retries = self.reconnect.take().map_or(0, |r| r.attempt);
        self.shown = false;
        // Not the original file after all, and without a track that was picked.
        if !self.server_tracks
            && self.max_height.is_none()
            && lacks_picks(
                &session,
                self.request.audio,
                self.request.subtitle.as_deref(),
            )
        {
            self.server_tracks = true;
            self.last_position = Some(Duration::from_secs_f64(session.position_seconds.max(0.0)));
            self.session = Some(session);
            return self.restart();
        }
        self.settle();
        self.last_position = Some(Duration::from_secs_f64(session.position_seconds.max(0.0)));
        tracing::info!(
            mode = %session.mode,
            hls = session.hls,
            reasons = ?session.reasons,
            "playback started"
        );
        let url = self.media_url(&session.stream_url);
        let start = Duration::from_secs_f64(session.position_seconds.max(0.0));
        if let Some(player) = &mut self.player
            && let Err(error) = player.load(&url, start)
        {
            self.error = Some(error.to_string());
        }
        self.pick_pending = self.request.subtitle.is_some() || self.request.audio.is_some();
        // The room says whether to play, and from where.
        if let Some(room) = self.room.as_mut().filter(|r| r.refused.is_none()) {
            room.held = true;
            room.ask();
            if let Some(player) = &mut self.player {
                let _ = player.set_paused(true);
            }
        }
        self.request.title = session.title.clone();
        self.session = Some(session);
        // An external subtitle the server selected is not inside the file.
        if let Some(track) = self
            .session
            .as_ref()
            .and_then(StartResponse::selected_subtitle_track)
            .filter(|t| t.external)
            .map(|t| t.id.clone())
        {
            self.add_server_subtitle(&track);
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let item = self.request.item_id.clone();
        let next_client = client.clone();
        let chapter_client = client.clone();
        let next = Task::perform(
            async move { next_client.next_episode(&item).await.ok().flatten() },
            Message::NextLoaded,
        );
        let item = self.request.item_id.clone();
        let chapters = Task::perform(
            async move {
                chapter_client
                    .item_details(&item)
                    .await
                    .map(|d| {
                        let video = d.video.map(|v| v.label).filter(|l| !l.is_empty());
                        (d.chapters, video)
                    })
                    .unwrap_or_default()
            },
            |(chapters, video)| Message::DetailsLoaded(chapters, video),
        );
        if self.trickplay.is_some() {
            return Task::batch([next, chapters]);
        }
        let trickplay = Task::perform(
            Trickplay::load(client, self.request.item_id.clone()),
            Message::TrickplayLoaded,
        );
        Task::batch([next, chapters, trickplay])
    }

    /// Sets the tracks picked on the title's page: the player would choose by
    /// its own settings. Separate subtitle files are added elsewhere, and
    /// subtitles drawn into the picture need nothing.
    fn apply_picks(&mut self) {
        if !self.pick_pending || self.status.tracks.is_empty() {
            return;
        }
        self.pick_pending = false;
        let (Some(session), Some(player)) = (&self.session, &mut self.player) else {
            return;
        };
        let inside = |kind| self.status.tracks(kind).filter(|t| !t.external);
        if let Some(index) = self.request.audio.filter(|_| !session.hls)
            && let Some(track) =
                inside(TrackKind::Audio).find(|t| t.ff_index == Some(i64::from(index)))
        {
            let _ = player.select_audio(Some(track.id));
        }
        let Some(pick) = self.request.subtitle.as_deref() else {
            return;
        };
        if pick.is_empty() {
            let _ = player.select_subtitle(None);
            return;
        }
        let track = if session.hls {
            let rendition = session
                .subtitle_tracks
                .iter()
                .find(|t| t.id == pick)
                .and_then(|t| t.hls_rendition);
            rendition.and_then(|n| inside(TrackKind::Subtitle).nth(n as usize))
        } else {
            lisek_core::playback::embedded_index(pick).and_then(|index| {
                inside(TrackKind::Subtitle).find(|t| t.ff_index == Some(i64::from(index)))
            })
        };
        if let Some(track) = track {
            let _ = player.select_subtitle(Some(track.id));
        }
    }

    fn add_server_subtitle(&mut self, id: &str) {
        let Some(track) = self
            .session
            .as_ref()
            .and_then(|s| s.subtitle_tracks.iter().find(|t| t.id == id))
        else {
            return;
        };
        let Some(url) = &track.url else { return };
        let url = self.media_url(url);
        let (id, title, language) = (
            track.id.clone(),
            track.title.clone().or_else(|| track.language.clone()),
            track.language.clone(),
        );
        if let Some(player) = &mut self.player
            && player
                .add_subtitle(&url, title.as_deref(), language.as_deref())
                .is_ok()
        {
            self.added_subtitles.push(id);
        }
    }

    /// Uploads the newest decoded frame. Large images reach the GPU
    /// asynchronously in Iced 0.14; showing a handle before that draws
    /// nothing for a frame, which made the video flicker. So a frame is shown
    /// only once its upload is done.
    fn upload_frame(&mut self) -> Task<Message> {
        let Some(frame) = self.player.as_ref().and_then(|p| p.take_frame()) else {
            return Task::none();
        };
        self.frame_uploading = true;
        let handle = image::Handle::from_rgba(frame.width, frame.height, frame.pixels);
        image::allocate(handle).map(Message::FrameReady)
    }

    fn on_player_event(&mut self, event: PlayerEvent) -> Task<Message> {
        let Some(player) = &self.player else {
            return Task::none();
        };
        if event == PlayerEvent::Frame {
            if self.frame_uploading {
                self.frame_waiting = true;
                return Task::none();
            }
            return self.upload_frame();
        }
        self.status = player.status();
        self.track_stall();
        if self.session.is_some()
            && matches!(
                self.status.state,
                PlaybackState::Playing | PlaybackState::Paused
            )
        {
            self.shown = true;
            if std::mem::take(&mut self.retries) > 0 {
                let text = if self.original_only {
                    "player.quality_original_only"
                } else {
                    "player.reconnected"
                };
                self.show_notice(self.t(text).to_owned());
            }
        }
        if !self.status.ended && self.session.is_some() && self.status.position.is_some() {
            self.last_position = self.status.position;
        }
        if self.can_follow()
            && let Some(place) = self.room.as_mut().and_then(|r| r.waiting.take())
        {
            return self.follow(place.playing, place.position(), true);
        }
        // A server stream that stops long before the end did not end: the
        // connection broke (mpv reports that as the end of the file).
        if self.status.ended
            && !self.end_handled
            && self.reconnect.is_none()
            && self.session.is_some()
            && !self.is_offline()
            && self.stopped_early()
        {
            return self.stream_broke();
        }
        // Status is shared with the player thread, so it can already say
        // "ended" before the Ended event itself arrives: act on the status.
        if self.status.ended && !self.end_handled {
            self.end_handled = true;
            if self.next.is_some() && self.autoplay_next {
                self.next_deadline = Some(Instant::now() + Duration::from_secs(NEXT_COUNTDOWN));
            }
            let report = self.report(ProgressEvent::Ended);
            // `ended` closes the server session; no stop report follows.
            self.finished = true;
            return report;
        }
        if matches!(event, PlayerEvent::Loaded | PlayerEvent::TracksChanged) {
            self.apply_picks();
        }
        match event {
            // While a new stream is being asked for, errors belong to the
            // old one.
            PlayerEvent::Error(_) if self.session.is_none() && !self.is_offline() => Task::none(),
            // A stream from the server broke (network, VPN, server restart):
            // get it back where it stopped instead of giving up.
            PlayerEvent::Error(_) if !self.is_offline() && self.reconnect.is_none() => {
                self.stream_broke()
            }
            PlayerEvent::Error(_) if !self.is_offline() => Task::none(),
            PlayerEvent::Error(message) => {
                self.error = Some(format!("{} {message}", self.t("player.failed")));
                Task::none()
            }
            PlayerEvent::StateChanged
                if matches!(
                    self.status.state,
                    PlaybackState::Playing | PlaybackState::Paused
                ) && self.reported_paused != Some(self.status.paused) =>
            {
                let first = self.reported_paused.is_none();
                self.reported_paused = Some(self.status.paused);
                let event = if first || !self.status.paused {
                    ProgressEvent::Play
                } else {
                    ProgressEvent::Pause
                };
                self.report(event)
            }
            _ => Task::none(),
        }
    }

    /// Whether there is something to pause or seek in: the player runs and
    /// the video has not ended.
    pub fn has_picture(&self) -> bool {
        self.player.is_some() && !self.status.ended
    }

    /// What the system media controls show.
    pub fn now_playing(&self) -> crate::media::NowPlaying {
        crate::media::NowPlaying {
            title: self.request.title.clone(),
            artist: None,
            album: None,
            duration: self.status.duration.map(|d| d.as_secs_f64()),
            playing: !self.status.paused && !self.status.ended && self.player.is_some(),
        }
    }

    /// The message for a command of the system media controls.
    pub fn media_message(&self, command: crate::media::Command) -> Option<Message> {
        use crate::media::Command;
        let playing = !self.status.paused && !self.status.ended;
        Some(match command {
            Command::Toggle => Message::TogglePause,
            Command::Play if !playing => Message::TogglePause,
            Command::Pause | Command::Stop if playing => Message::TogglePause,
            Command::Next if self.next.is_some() => Message::PlayNext,
            Command::SeekBy(by) => Message::SeekBy(by.round() as i64),
            _ => return None,
        })
    }

    fn on_key(&mut self, event: keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, .. } = event else {
            return Task::none();
        };
        let message = match key.as_ref() {
            Key::Named(Named::Space) => Message::TogglePause,
            Key::Character(c) if c.eq_ignore_ascii_case("k") => Message::TogglePause,
            Key::Named(Named::ArrowLeft) => Message::SeekBy(-(SEEK_STEP.as_secs() as i64)),
            Key::Named(Named::ArrowRight) => Message::SeekBy(SEEK_STEP.as_secs() as i64),
            Key::Character(c) if c.eq_ignore_ascii_case("j") => Message::SeekBy(-10),
            Key::Character(c) if c.eq_ignore_ascii_case("l") => Message::SeekBy(10),
            Key::Named(Named::ArrowUp) => {
                Message::Volume((self.status.volume + 5.0).min(100.0) as f32)
            }
            Key::Named(Named::ArrowDown) => {
                Message::Volume((self.status.volume - 5.0).max(0.0) as f32)
            }
            Key::Character(c) if c.eq_ignore_ascii_case("m") => Message::ToggleMute,
            Key::Character(c) if c.eq_ignore_ascii_case("f") => Message::ToggleFullscreen,
            Key::Character(c) if c.eq_ignore_ascii_case("i") => Message::ToggleStats,
            Key::Character(c) if c.eq_ignore_ascii_case("n") && self.next.is_some() => {
                Message::PlayNext
            }
            Key::Named(Named::Escape) if self.menu.is_some() => {
                self.menu = None;
                return Task::none();
            }
            Key::Named(Named::Escape) if self.fullscreen => Message::ToggleFullscreen,
            Key::Named(Named::Escape) | Key::Named(Named::BrowserBack) => Message::Close,
            _ => return Task::none(),
        };
        Task::done(message)
    }

    // ---- view ----------------------------------------------------------------

    fn controls_visible(&self) -> bool {
        self.status.state != PlaybackState::Playing
            || self.menu.is_some()
            || self.seek_preview.is_some()
            || self.last_motion.elapsed() < CONTROLS_TIMEOUT
    }

    pub fn view(&self) -> Element<'_, Message> {
        let video: Element<'_, Message> = match &self.frame {
            Some(frame) => image(frame.handle().clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            None => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };
        let mut layers: Vec<Element<'_, Message>> = vec![
            container(video)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::BLACK)),
                    ..container::Style::default()
                })
                .into(),
        ];
        if let Some(error) = &self.error {
            layers.push(self.error_view(error));
        } else if let Some(reconnect) = self.reconnect.as_ref().filter(|r| !self.still_starting(r))
        {
            layers.push(self.reconnect_view(reconnect));
        } else {
            // Always one layer: otherwise the controls above it would change places when
            // buffering starts or ends, and lose a drag or the pointer on the seek bar.
            layers.push(
                if (self.session.is_none() && !self.is_offline())
                    || self.status.state == PlaybackState::Loading
                {
                    self.centered(text(self.t("common.loading")).size(font::LG))
                } else if self.status.buffering {
                    self.centered(text(self.t("player.buffering")).size(font::LG))
                } else {
                    Space::new().into()
                },
            );
            if self.controls_visible() {
                layers.push(self.controls());
            }
            if let (true, Some(next)) = (self.status.ended, &self.next) {
                layers.push(self.next_card(next));
            }
            // Last, so the layers under it keep their place in the tree.
            if let Some(preview) = self.preview_view().filter(|_| self.controls_visible()) {
                layers.push(preview);
            }
        }
        if let Some(stats) = &self.stats
            && self.stats_level == StatsLevel::Full
            && self.menu.is_none()
            && self.reconnect.is_none()
        {
            layers.push(self.stats_view(stats));
        }
        let bar = self
            .stats
            .as_ref()
            .filter(|_| self.stats_level == StatsLevel::Bar && self.menu.is_none());
        if bar.is_some() || self.notice.is_some() {
            layers.push(self.top_messages(bar, self.notice.as_ref().map(|(n, _)| n.as_str())));
        }
        let content = stack(layers).width(Length::Fill).height(Length::Fill);
        mouse_area(content)
            .on_move(|_| Message::MouseMoved)
            .on_press(Message::MouseMoved)
            .on_double_click(Message::ToggleFullscreen)
            .into()
    }

    fn centered<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        container(inner)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }

    fn error_view<'a>(&self, error: &str) -> Element<'a, Message> {
        let body = column![
            text(self.request.title.clone())
                .size(font::XL2)
                .font(widget::semibold()),
            container(
                text(error.to_owned())
                    .size(font::BASE)
                    .color(color::TEXT_BODY)
            )
            .max_width(640),
        ]
        .spacing(gap::S4)
        .align_x(Alignment::Center);
        let mut buttons = row![].spacing(gap::S3);
        if self.error_retry {
            buttons = buttons
                .push(widget::primary_button(self.t("common.retry")).on_press(Message::Retry));
        }
        buttons =
            buttons.push(widget::primary_button(self.t("common.back")).on_press(Message::Close));
        self.centered(body.push(buttons))
    }

    fn reconnect_view<'a>(&self, reconnect: &Reconnect) -> Element<'a, Message> {
        let attempt = self
            .t("player.reconnect_attempt")
            .replace("{n}", &reconnect.attempt.max(1).to_string())
            .replace("{max}", &RECONNECT_ATTEMPTS.to_string());
        let body = column![
            text(self.t("player.reconnecting"))
                .size(font::XL2)
                .font(widget::semibold()),
            text(attempt).size(font::BASE).color(color::TEXT_BODY),
            widget::primary_button(self.t("common.back")).on_press(Message::Close),
        ]
        .spacing(gap::S4)
        .align_x(Alignment::Center);
        self.centered(body)
    }

    /// The statistics bar and a short notice, one under the other at the
    /// top: under the title while the controls show.
    fn top_messages<'a>(&self, bar: Option<&Stats>, notice: Option<&str>) -> Element<'a, Message> {
        let mut items = Column::new().spacing(gap::S2).align_x(Alignment::Center);
        if let Some(stats) = bar {
            items = items.push(
                container(
                    row![
                        rating_dot(stats.mode_rating, 9.0),
                        text(stats.summary.clone())
                            .size(font::SM)
                            .color(color::TEXT_STRONG),
                    ]
                    .spacing(gap::S2)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([gap::S1_5, gap::S4]))
                .style(stats_bar_style),
            );
        }
        if let Some(notice) = notice {
            items = items.push(
                container(
                    text(notice.to_owned())
                        .size(font::BASE)
                        .color(color::TEXT_STRONG),
                )
                .padding(Padding::from([gap::S2, gap::S4]))
                .style(lisek_ui::theme::style::container_player_panel),
            );
        }
        let top = if self.controls_visible() {
            96.0
        } else {
            gap::S4
        };
        container(items)
            .center_x(Length::Fill)
            .padding(Padding::ZERO.top(top))
            .into()
    }

    /// The full statistics: mode and reasons, then picture, sound and network
    /// with coloured ratings, and the last minute of buffer and download.
    fn stats_view<'a>(&self, stats: &Stats) -> Element<'a, Message> {
        let heading = text(self.t("stats.title"))
            .size(font::LG)
            .font(widget::semibold())
            .color(color::TEXT_STRONG);
        let mut mode = column![
            row![
                rating_dot(stats.mode_rating, 9.0),
                text(stats.mode.clone())
                    .size(font::BASE)
                    .font(widget::semibold())
                    .color(color::TEXT_STRONG),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center)
        ]
        .spacing(2);
        if let Some(reasons) = &stats.reasons {
            mode = mode.push(
                container(text(reasons.clone()).size(font::SM).color(color::TEXT_BODY))
                    .padding(Padding::ZERO.left(17.0)),
            );
        }
        let rating = stats.mode_rating;
        let mode = container(mode)
            .width(Length::Fill)
            .padding(Padding::from([gap::S2, gap::S3]))
            .style(move |_| container::Style {
                background: Some(Background::Color(Color {
                    a: 0.12,
                    ..rating_color(rating)
                })),
                border: iced::Border {
                    color: Color {
                        a: 0.35,
                        ..rating_color(rating)
                    },
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..container::Style::default()
            });
        let mut body = column![heading, mode].spacing(gap::S3);
        for group in &stats.groups {
            if group.rows.is_empty() {
                continue;
            }
            let mut rows = column![
                text(self.t(group.title))
                    .size(font::SM)
                    .font(widget::semibold())
                    .color(color::GOLD)
            ]
            .spacing(3);
            for line in &group.rows {
                let mut value = row![].spacing(gap::S2).align_y(Alignment::Center);
                if let Some(rating) = line.rating {
                    value = value.push(rating_dot(rating, 8.0));
                }
                value = value.push(
                    text(line.value.clone())
                        .size(font::SM)
                        .color(color::TEXT_STRONG),
                );
                rows = rows.push(
                    row![
                        text(self.t(line.label))
                            .size(font::SM)
                            .color(color::TEXT_MUTED)
                            .width(Length::Fixed(120.0)),
                        value,
                    ]
                    .spacing(gap::S2),
                );
            }
            body = body.push(rows);
        }
        if stats.history.buffer.len() >= 2 {
            body = body.push(self.history_view(&stats.history));
        }
        container(
            container(body)
                .padding(gap::S4)
                .max_width(460)
                .style(lisek_ui::theme::style::container_player_panel),
        )
        .padding(Padding::from([
            if self.controls_visible() {
                112.0
            } else {
                gap::S6
            },
            gap::S8,
        ]))
        .into()
    }

    /// The last minute as thin bars: buffer (gold, up to 30 s; red where a
    /// stall began) and download speed (blue, against its own peak).
    fn history_view<'a>(&self, history: &HistorySnapshot) -> Element<'a, Message> {
        const HEIGHT: f32 = 30.0;
        let bars = |values: &[f32], top: f32, height: f32, colour: Color, stalls: &[f32]| {
            let mut line = row![]
                .spacing(1)
                .height(Length::Fixed(height))
                .align_y(Alignment::End);
            let pad = stats::HISTORY_SIZE.saturating_sub(values.len());
            for _ in 0..pad {
                line = line.push(Space::new().width(Length::Fill));
            }
            for (i, value) in values.iter().enumerate() {
                let ago = (values.len() - 1 - i) as f32;
                let stalled = stalls.iter().any(|s| (s - ago).abs() < 0.5);
                let h = if stalled {
                    height
                } else if top > 0.0 {
                    (value.clamp(0.0, top) / top * height).max(1.0)
                } else {
                    1.0
                };
                let fill = if stalled { color::ERROR } else { colour };
                line = line.push(
                    container(Space::new())
                        .width(Length::Fill)
                        .height(Length::Fixed(h))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(fill)),
                            ..container::Style::default()
                        }),
                );
            }
            line
        };
        let peak = history.network.iter().copied().fold(0.0f32, f32::max) * 1.1;
        let legend = row![
            text(format!("■ {}", self.t("stats.legend_buffer")))
                .size(font::XS)
                .color(color::GOLD),
            text(format!("■ {}", self.t("stats.legend_network")))
                .size(font::XS)
                .color(NETWORK_BLUE),
            text(format!("■ {}", self.t("stats.legend_stall")))
                .size(font::XS)
                .color(color::ERROR),
            Space::new().width(Length::Fill),
            text("60 s").size(font::XS).color(color::TEXT_MUTED),
        ]
        .spacing(gap::S3);
        column![
            bars(
                &history.buffer,
                30.0,
                HEIGHT,
                color::GOLD,
                &history.stalls_ago
            ),
            bars(&history.network, peak, HEIGHT * 0.6, NETWORK_BLUE, &[]),
            legend,
        ]
        .spacing(3)
        .into()
    }

    /// The room this is watched in and how many are there; copies its link.
    fn room_badge(&self) -> Option<Element<'_, Message>> {
        let room = self.room.as_ref()?;
        let (label, tint) = match room.refused {
            Some(refusal) => (
                self.t(match refusal {
                    Refusal::NotFound => "together.not_found",
                    Refusal::Full => "together.full",
                    Refusal::SignedOut => "together.sign_in",
                })
                .to_owned(),
                color::ERROR,
            ),
            None if room.connected => (
                self.t("together.room").replace("{code}", &room.code),
                color::GOLD,
            ),
            None => (self.t("together.connecting").to_owned(), color::TEXT_MUTED),
        };
        let badge = button(
            row![
                widget::icon(Icon::Users, 18.0, tint),
                room.connected
                    .then(|| text(room.members.len()).size(font::SM)),
                text(label).size(font::SM),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([gap::S1_5, gap::S4]))
        .style(lisek_ui::theme::style::button_glass)
        .on_press_maybe(room.refused.is_none().then_some(Message::CopyRoomLink));
        let names = text(room.members.join(", ")).size(font::SM);
        Some(
            iced::widget::tooltip(
                badge,
                container(names)
                    .padding(Padding::from([gap::S1, gap::S2]))
                    .max_width(320)
                    .style(lisek_ui::theme::style::container_player_panel),
                iced::widget::tooltip::Position::Bottom,
            )
            .into(),
        )
    }

    /// Space at both sides of the controls.
    fn side(&self) -> f32 {
        if self.size.0 < 720.0 {
            gap::S4
        } else {
            gap::S8
        }
    }

    /// A window too low for the wide fades above and below the picture.
    fn low(&self) -> bool {
        self.size.1 < 640.0
    }

    fn controls(&self) -> Element<'_, Message> {
        use lisek_ui::theme::style;
        // What a narrow window has no room for: keys do the same.
        let (narrow, medium) = (self.size.0 < 720.0, self.size.0 < 900.0);
        let hit = if narrow { 40.0 } else { 48.0 };
        // Web player: bare white icons in round hit areas, 28 px.
        let control = |glyph: Icon, size: f32, on: bool, message: Message| {
            button(
                container(widget::icon(
                    glyph,
                    size,
                    if on { color::GOLD } else { color::TEXT_STRONG },
                ))
                .center(Length::Fixed(hit)),
            )
            .padding(0)
            .style(style::button_player)
            .on_press(message)
        };

        let top = container(
            row![control(Icon::Back, 28.0, false, Message::Close), {
                let mut heading = column![
                    text(self.display_title())
                        .size(font::XL2)
                        .font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::DEFAULT
                        })
                        .color(color::TEXT_STRONG)
                        .wrapping(text::Wrapping::None),
                ];
                if let Some(sub) = self.request.subheading.as_deref() {
                    heading = heading.push(
                        text(sub.to_owned())
                            .size(font::BASE)
                            .color(color::TEXT_PRIMARY)
                            .wrapping(text::Wrapping::None),
                    );
                }
                container(heading).width(Length::Fill)
            },]
            .push(self.room_badge())
            .spacing(gap::S3)
            .align_y(Alignment::Start),
        )
        .padding(Padding::from([gap::S6, self.side()]).bottom(if self.low() {
            gap::S6
        } else {
            80.0
        }))
        .width(Length::Fill)
        .style(style::container_player_top);

        let duration = self.known_duration();
        let position = self
            .seek_preview
            .map(|v| Duration::from_secs_f32(v.max(0.0)))
            // Between two streams: the place the next one starts at.
            .or(self.status.position)
            .or(self.last_position)
            .unwrap_or_default();
        let seekbar = slider(
            0.0..=duration.as_secs_f32().max(1.0),
            position.as_secs_f32(),
            Message::SeekDrag,
        )
        .on_release(Message::SeekRelease)
        .step(1.0_f32)
        .height(24.0)
        .style(style::slider_gold);
        let seekbar = mouse_area(seekbar)
            .on_move(|point| Message::SeekHover(point.x))
            .on_exit(Message::SeekHoverEnd);
        let remaining = duration.saturating_sub(position);
        let seek_row = row![
            container(seekbar).width(Length::Fill),
            text(format!("−{}", format_time(remaining)))
                .size(font::BASE)
                .color(color::TEXT_STRONG)
                .width(Length::Fixed(80.0))
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .spacing(gap::S4)
        .align_y(Alignment::Center);

        let play_icon = if self.status.paused || self.status.ended {
            Icon::Play
        } else {
            Icon::Pause
        };
        let volume_icon = if self.status.muted || self.status.volume < 1.0 {
            Icon::Muted
        } else if self.status.volume < 50.0 {
            Icon::VolumeLow
        } else {
            Icon::Volume
        };
        let mut bar = row![control(play_icon, 32.0, false, Message::TogglePause)]
            .spacing(gap::S1)
            .align_y(Alignment::Center);
        if !narrow {
            bar = bar
                .push(control(Icon::Rewind, 28.0, false, Message::SeekBy(-10)))
                .push(control(Icon::Forward, 28.0, false, Message::SeekBy(10)));
        }
        bar = bar.push(control(volume_icon, 28.0, false, Message::ToggleMute));
        if !narrow {
            bar = bar.push(
                slider(0.0..=100.0, self.status.volume as f32, Message::Volume)
                    .width(Length::Fixed(96.0))
                    .style(style::slider_gold),
            );
        }
        let line = |value: String, tint: Color| {
            container(
                text(value)
                    .size(font::BASE)
                    .color(tint)
                    .wrapping(text::Wrapping::None),
            )
            .padding(Padding::ZERO.left(gap::S2))
        };
        bar = bar.push(line(
            format!("{} / {}", format_time(position), format_time(duration)),
            color::TEXT_PRIMARY,
        ));
        if !medium {
            bar = bar.push(line(
                self.ends_at(duration.saturating_sub(position)),
                color::TEXT_BODY,
            ));
        }
        bar = bar.push(Space::new().width(Length::Fill));
        if self.next.is_some() {
            bar = bar.push(control(Icon::Next, 28.0, false, Message::PlayNext));
        }
        // Web: one button for audio and subtitles, one for the settings.
        let tracks_open = self.menu == Some(Menu::Subtitles);
        let settings_open = self.menu == Some(Menu::Quality);
        bar = bar.push(control(
            Icon::Subtitles,
            28.0,
            tracks_open,
            Message::ToggleMenu(Menu::Subtitles),
        ));
        bar = bar.push(control(
            Icon::Tune,
            28.0,
            settings_open,
            Message::ToggleMenu(Menu::Quality),
        ));
        bar = bar.push(control(
            if self.fullscreen {
                Icon::FullscreenExit
            } else {
                Icon::Fullscreen
            },
            28.0,
            false,
            Message::ToggleFullscreen,
        ));

        // Always the same children, so the seek bar and the buttons keep
        // their widget state (hover, press) when a menu opens or closes.
        let menu: Element<'_, Message> = if tracks_open {
            container(self.panel("player.tracks", self.tracks_body()))
                .align_right(Length::Fill)
                .into()
        } else if settings_open {
            container(self.panel("player.settings", self.settings_body()))
                .align_right(Length::Fill)
                .into()
        } else {
            Space::new().height(Length::Shrink).into()
        };
        let bottom = container(
            Column::new()
                .spacing(gap::S1)
                .push(menu)
                .push(seek_row)
                .push(bar),
        )
        .padding(Padding::from([gap::S6, self.side()]).top(if self.low() {
            gap::S6
        } else {
            112.0
        }))
        .width(Length::Fill)
        .style(style::container_player_bottom);

        column![top, Space::new().height(Length::Fill), bottom]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// "Zakończenie o 21:47": now plus what is left, in local time.
    fn ends_at(&self, left: Duration) -> String {
        if left.is_zero() {
            return String::new();
        }
        let end = chrono::Local::now()
            + chrono::Duration::from_std(left).unwrap_or_else(|_| chrono::Duration::zero());
        self.t("player.ends_at")
            .replace("{time}", &end.format("%H:%M").to_string())
    }

    /// A player menu (web `TrackMenu`): heading with a close button, then
    /// the body.
    fn panel<'a>(&self, key: &'static str, body: Element<'a, Message>) -> Element<'a, Message> {
        let close = button(
            container(widget::icon(Icon::Close, 20.0, color::TEXT_STRONG))
                .center(Length::Fixed(40.0)),
        )
        .padding(0)
        .style(lisek_ui::theme::style::button_player)
        .on_press(Message::CloseMenu);
        let header = row![
            text(self.t(key))
                .size(font::LG)
                .font(widget::semibold())
                .color(color::TEXT_STRONG)
                .width(Length::Fill),
            close,
        ]
        .align_y(Alignment::Center)
        .padding(Padding::from([gap::S2, 20.0]));
        // Room for the top bar, the bottom fade and the two control rows.
        let max_height = if self.low() {
            (self.size.1 - 240.0).max(120.0)
        } else {
            self.size.1 - 400.0
        };
        container(column![
            header,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
                .style(lisek_ui::theme::style::container_tab_line_dim),
            widget::vertical_scroll(container(body).padding(gap::S4)).height(Length::Shrink),
        ])
        .width(Length::Fill)
        .max_width(600.0)
        .max_height(max_height)
        .style(lisek_ui::theme::style::container_player_panel)
        .into()
    }

    /// Small capitals heading of a menu section.
    fn section_heading<'a>(&self, key: &'static str) -> Element<'a, Message> {
        container(
            text(self.t(key).to_uppercase())
                .size(font::XS)
                .font(widget::semibold())
                .color(color::TEXT_MUTED),
        )
        .padding(Padding::from([gap::S1, gap::S3]))
        .into()
    }

    /// Audio tracks and subtitles, side by side.
    fn tracks_body(&self) -> Element<'_, Message> {
        let mut audio = column![self.section_heading("details.audio")].spacing(2);
        let audio_tracks: Vec<_> = self.status.tracks(TrackKind::Audio).collect();
        if audio_tracks.len() > 1 {
            for track in audio_tracks {
                let (name, detail) = track_name(self.lang, track);
                audio = audio.push(option_line_with(
                    name,
                    detail,
                    Some(track.id) == self.status.audio,
                    Message::SelectAudio(track.id),
                ));
            }
        } else {
            audio = audio.push(
                container(widget::muted(self.t("player.no_tracks")))
                    .padding(Padding::from([gap::S2, gap::S3])),
            );
        }
        let mut subs = column![
            self.section_heading("details.subtitles"),
            option_line(
                self.t("player.subtitles_off").to_owned(),
                self.status.subtitle.is_none(),
                Message::SelectSubtitle(None),
            ),
        ]
        .spacing(2);
        for track in self.status.tracks(TrackKind::Subtitle) {
            let (name, detail) = track_name(self.lang, track);
            subs = subs.push(option_line_with(
                name,
                detail,
                Some(track.id) == self.status.subtitle,
                Message::SelectSubtitle(Some(track.id)),
            ));
        }
        // External files next to the video that mpv does not have yet.
        if let Some(session) = &self.session {
            for track in session
                .subtitle_tracks
                .iter()
                .filter(|t| t.external && t.url.is_some() && !self.added_subtitles.contains(&t.id))
            {
                let label =
                    names::track(self.lang, track.language.as_deref(), track.title.as_deref())
                        .unwrap_or_else(|| track.id.clone());
                subs = subs.push(option_line(
                    format!("{label} ({})", self.t("player.external")),
                    false,
                    Message::AddSubtitle(track.id.clone()),
                ));
            }
        }
        row![audio.width(Length::Fill), subs.width(Length::Fill)]
            .spacing(gap::S4)
            .into()
    }

    /// Quality tiles, subtitle size and background, chapters.
    fn settings_body(&self) -> Element<'_, Message> {
        use lisek_ui::theme::style;
        let mut body = column![].spacing(20.0);
        if !self.is_offline() {
            let tile = |quality: Quality, hint: String| {
                button(
                    column![
                        text(quality_label(self.lang, quality))
                            .size(font::SM)
                            .font(widget::semibold()),
                        text(hint).size(11.0).color(color::TEXT_MUTED),
                    ]
                    .spacing(2),
                )
                .padding(Padding::from([gap::S2, gap::S3]))
                .width(Length::Fill)
                .height(Length::Fixed(68.0))
                .style(style::button_tile(quality == self.quality))
                .on_press(Message::SelectQuality(quality))
            };
            body = body.push(
                column![
                    self.section_heading("player.quality"),
                    row![
                        tile(
                            Quality::Original,
                            self.t("player.quality_original_hint").to_owned()
                        ),
                        tile(Quality::P1080, "8 Mb/s".to_owned()),
                        tile(Quality::P720, "4 Mb/s".to_owned()),
                        tile(Quality::P480, "2 Mb/s".to_owned()),
                    ]
                    .spacing(gap::S1),
                ]
                .spacing(gap::S2),
            );
        }
        let size_tile = |size: u8, px: f32| {
            button(
                container(text("Aa").size(px).font(widget::semibold()))
                    .center_x(Length::Fill)
                    .center_y(Length::Fixed(44.0)),
            )
            .padding(0)
            .width(Length::Fill)
            .style(style::button_tile_white(self.sub_size == size))
            .on_press(Message::SubtitleSize(size))
        };
        body = body.push(
            column![
                self.section_heading("player.subtitle_size"),
                row![size_tile(0, 13.0), size_tile(1, 17.0), size_tile(2, 22.0)].spacing(gap::S2),
            ]
            .spacing(gap::S2),
        );
        let back_tile = |back: u8| {
            let alpha = [0.0, 0.25, 0.5, 0.75, 1.0][usize::from(back)];
            let sample = container(text("Aa").size(12.0).font(widget::semibold()))
                .padding(Padding::from([1.0, 5.0]))
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, alpha))),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.4),
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..container::Style::default()
                });
            button(
                column![
                    sample,
                    text(format!("{}%", (alpha * 100.0) as u32)).size(11.0)
                ]
                .spacing(gap::S1)
                .width(Length::Fill)
                .align_x(Alignment::Center),
            )
            .padding(Padding::from([gap::S2, 0.0]))
            .width(Length::Fill)
            .style(style::button_tile(self.sub_back == back))
            .on_press(Message::SubtitleBackground(back))
        };
        body = body.push(
            column![
                self.section_heading("player.subtitle_background"),
                row![
                    back_tile(0),
                    back_tile(1),
                    back_tile(2),
                    back_tile(3),
                    back_tile(4)
                ]
                .spacing(gap::S1),
            ]
            .spacing(gap::S2),
        );
        body = body.push(option_line(
            self.t("stats.title").to_owned(),
            self.stats_level != StatsLevel::Off,
            Message::ToggleStatsFromMenu,
        ));
        if !self.chapters.is_empty() {
            let now = self.status.position.unwrap_or_default().as_secs_f64();
            let current = self.chapters.iter().rposition(|c| c.start_seconds <= now);
            let mut list = column![self.section_heading("item.chapters")].spacing(2);
            for (i, chapter) in self.chapters.iter().enumerate() {
                let name = chapter
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("{} {}", self.t("item.chapter"), chapter.index + 1));
                list = list.push(option_line(
                    format!(
                        "{}  {name}",
                        format_time(Duration::from_secs_f64(chapter.start_seconds.max(0.0)))
                    ),
                    current == Some(i),
                    Message::SeekChapter(chapter.start_seconds),
                ));
            }
            body = body.push(list);
        }
        body.into()
    }

    /// The thumbnail above the seek bar, under the pointer.
    fn preview_view(&self) -> Option<Element<'_, Message>> {
        let (tile, handle, seconds) = self.preview.as_ref()?;
        let height = PREVIEW_WIDTH * tile.height as f32 / tile.width.max(1) as f32;
        let duration = self.known_duration().as_secs_f64().max(1.0);
        let x = (seconds / duration) as f32 * self.seekbar_width();
        let left =
            (x - PREVIEW_WIDTH / 2.0).clamp(0.0, (self.seekbar_width() - PREVIEW_WIDTH).max(0.0));
        let card = column![
            image(handle.clone())
                .width(Length::Fixed(PREVIEW_WIDTH))
                .height(Length::Fixed(height))
                .content_fit(ContentFit::Fill)
                .border_radius(4.0),
            text(format_time(Duration::from_secs_f64(seconds.max(0.0))))
                .size(font::SM)
                .color(color::TEXT_PRIMARY),
        ]
        .spacing(gap::S1)
        .align_x(Alignment::Center);
        // Above the seek bar: the control padding, the button row and the bar.
        Some(
            container(row![
                Space::new().width(Length::Fixed(left)),
                container(card)
                    .padding(2)
                    .style(lisek_ui::theme::style::container_raised),
            ])
            .width(Length::Fill)
            .height(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(Padding::from([0.0, self.side()]).bottom(PREVIEW_BOTTOM))
            .into(),
        )
    }

    fn display_title(&self) -> String {
        self.request.title.clone()
    }

    fn next_card<'a>(&self, next: &'a NextEpisode) -> Element<'a, Message> {
        let label = self
            .t("player.next_episode")
            .replace("{season}", &next.season.to_string())
            .replace("{episode}", &next.episode.to_string());
        let countdown = self.next_deadline.map(|deadline| {
            let left = deadline.saturating_duration_since(Instant::now()).as_secs() + 1;
            self.t("player.next_in")
                .replace("{seconds}", &left.min(NEXT_COUNTDOWN).to_string())
        });
        let mut body = column![
            text(next.title.as_str())
                .size(font::LG)
                .font(widget::semibold()),
            text(label).size(font::BASE).color(color::TEXT_BODY),
        ]
        .spacing(gap::S2);
        if let Some(countdown) = countdown {
            body = body.push(widget::muted(countdown));
        }
        body = body.push(
            row![
                widget::primary_button(self.t("player.play_next")).on_press(Message::PlayNext),
                widget::secondary_button(self.t("player.cancel")).on_press(Message::CancelNext),
            ]
            .spacing(gap::S2),
        );
        container(
            container(body)
                .padding(gap::S6)
                .max_width(420)
                .style(lisek_ui::theme::style::container_raised),
        )
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .padding(Padding::from([120.0, gap::S8]))
        .into()
    }
}

/// Download speed in the statistics chart.
const NETWORK_BLUE: Color = Color::from_rgb8(0x6a, 0xa9, 0xff);

fn rating_color(rating: Rating) -> Color {
    match rating {
        Rating::Good => color::SUCCESS,
        Rating::Warn => color::WARNING,
        Rating::Bad => color::ERROR,
        Rating::Neutral => color::TEXT_SUBTLE,
    }
}

/// The coloured dot in front of a rated value.
fn rating_dot<'a>(rating: Rating, size: f32) -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(rating_color(rating))),
            border: iced::Border {
                radius: (size / 2.0).into(),
                ..iced::Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn stats_bar_style(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba8(0x0a, 0x0a, 0x0a, 0.8))),
        border: iced::Border {
            color: Color::from_rgba8(0xff, 0xff, 0xff, 0.10),
            width: 1.0,
            radius: 9999.0.into(),
        },
        ..container::Style::default()
    }
}

fn quality_label(lang: Lang, quality: Quality) -> String {
    match quality {
        Quality::Original => tr(lang, "settings.quality_original").to_owned(),
        Quality::P1080 => "1080p".to_owned(),
        Quality::P720 => "720p".to_owned(),
        Quality::P480 => "480p".to_owned(),
    }
}

/// A line of a player menu: gold check when picked (web `TrackMenu`).
fn option_line<'a>(label: String, on: bool, message: Message) -> Element<'a, Message> {
    option_line_with(label, None, on, message)
}

/// A menu line with a small second line (codec), as the web shows tracks.
fn option_line_with<'a>(
    label: String,
    detail: Option<String>,
    on: bool,
    message: Message,
) -> Element<'a, Message> {
    let mut lines = column![text(label).size(15.0).font(if on {
        widget::semibold()
    } else {
        iced::Font::DEFAULT
    })];
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        lines = lines.push(text(detail).size(11.0).color(color::TEXT_MUTED));
    }
    button(
        row![
            widget::icon(
                Icon::Check,
                20.0,
                if on { color::GOLD } else { Color::TRANSPARENT }
            ),
            lines,
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([10.0, gap::S3]))
    .width(Length::Fill)
    .style(lisek_ui::theme::style::button_option)
    .on_press(message)
    .into()
}

/// "Polski" / "Polski – Wymuszone" and the codec under it (web
/// `TrackMenu`).
fn track_name(lang: Lang, track: &lisek_player::Track) -> (String, Option<String>) {
    let mut name = names::track(lang, track.language.as_deref(), track.title.as_deref())
        .unwrap_or_else(|| format!("#{}", track.id));
    if track.forced {
        let forced = tr(lang, "player.forced");
        let mut chars = forced.chars();
        let forced: String = chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default();
        name = format!("{name} – {forced}");
    }
    (name, track.codec.as_deref().map(str::to_uppercase))
}

/// `1:02:03` or `2:03`.
pub fn format_time(duration: Duration) -> String {
    let total = duration.as_secs();
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Whether a stream made by the server lacks a track picked on the title's page.
fn lacks_picks(session: &StartResponse, audio: Option<i32>, subtitle: Option<&str>) -> bool {
    if !session.hls {
        return false;
    }
    let audio_missing =
        audio.is_some_and(|index| session.selected_audio_stream_index != Some(index));
    let subtitle_missing = subtitle
        .filter(|id| lisek_core::playback::embedded_index(id).is_some())
        .is_some_and(|id| {
            !session
                .subtitle_tracks
                .iter()
                .any(|t| t.id == id && t.hls_rendition.is_some())
        });
    audio_missing || subtitle_missing
}

/// Space under the subtitles that clears the control bar, which is as high in
/// a small window as in a large one.
fn lifted_margin(window_height: f32) -> u32 {
    (122.0 * 720.0 / window_height.max(1.0)).clamp(SUBTITLE_MARGIN as f32, 300.0) as u32
}

/// Seconds of the player's position, or else of the last one known.
fn place(now: Option<Duration>, last: Option<Duration>) -> f64 {
    now.or(last).map_or(0.0, |p| p.as_secs_f64())
}

/// Whether a lower quality is no use: the server opened it twice and it broke
/// each time before the first picture.
fn gives_no_picture(dead_starts: u32, quality: Quality) -> bool {
    dead_starts >= 2 && quality != Quality::Original
}

fn premature_end(position: Option<Duration>, duration: Duration) -> bool {
    position.is_some_and(|at| !duration.is_zero() && at.saturating_add(EARLY_END_MARGIN) < duration)
}

/// Whether the picture is still awaited after a start or a seek. The buffering may
/// be reported a moment late, so playing counts only after the settle time.
fn still_settling(settling: bool, stalled: bool, since: Duration) -> bool {
    settling && (stalled || since < SETTLE_TIME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_seek_is_not_a_slow_connection() {
        let second = Duration::from_secs(1);
        // Buffering has not been reported yet, then lasts however long.
        assert!(still_settling(true, false, second));
        assert!(still_settling(true, true, second * 20));
        // It plays: the next buffering is a stall.
        assert!(!still_settling(true, false, second * 5));
        assert!(!still_settling(false, true, second * 6));
    }

    #[test]
    fn premature_end_uses_last_position_and_margin() {
        let duration = Duration::from_secs(120);
        assert!(premature_end(Some(Duration::from_secs(20)), duration));
        assert!(!premature_end(Some(Duration::from_secs(119)), duration));
        assert!(!premature_end(None, duration));
        assert!(!premature_end(Some(Duration::ZERO), Duration::ZERO));
    }

    #[test]
    fn only_a_lower_quality_is_given_up() {
        assert!(!gives_no_picture(1, Quality::P720));
        assert!(gives_no_picture(2, Quality::P720));
        assert!(!gives_no_picture(9, Quality::Original));
    }

    #[test]
    fn picked_tracks_are_asked_for_only_when_missing() {
        use lisek_core::playback::SubtitleTrack;
        let track = |id: &str, rendition| SubtitleTrack {
            id: id.into(),
            hls_rendition: rendition,
            ..Default::default()
        };
        let mut session = StartResponse {
            selected_audio_stream_index: Some(1),
            subtitle_tracks: vec![track("s3", Some(0)), track("s4", None)],
            ..Default::default()
        };
        // The original file has every track.
        assert!(!lacks_picks(&session, Some(2), Some("s4")));
        session.hls = true;
        assert!(!lacks_picks(&session, None, None));
        assert!(!lacks_picks(&session, Some(1), Some("s3")));
        assert!(!lacks_picks(&session, None, Some("")));
        assert!(!lacks_picks(&session, None, Some("x0")));
        assert!(lacks_picks(&session, Some(2), None));
        assert!(lacks_picks(&session, None, Some("s4")));
    }

    #[test]
    fn subtitles_clear_the_controls_in_any_window() {
        for height in [360.0, 720.0, 1080.0, 2160.0] {
            let pixels = lifted_margin(height) as f32 * height / 720.0;
            assert!(pixels >= 65.0, "{height}: {pixels}");
        }
        assert_eq!(lifted_margin(360.0), 244);
        assert_eq!(lifted_margin(0.0), 300);
    }

    #[test]
    fn a_stream_without_a_position_keeps_the_last_place() {
        let at = |s| Some(Duration::from_secs(s));
        assert_eq!(place(at(70), at(60)), 70.0);
        assert_eq!(place(at(0), at(60)), 0.0);
        assert_eq!(place(None, at(3480)), 3480.0);
        assert_eq!(place(None, None), 0.0);
    }

    #[test]
    fn a_move_away_from_the_seek_bar_ends_the_hover() {
        let mut hover = SeekHover::default();
        assert!(!hover.pointer_moved());
        // On the bar: the bar's own report, then the player's.
        for x in [10.0, 20.0] {
            hover.over(x);
            assert!(!hover.pointer_moved());
            assert_eq!(hover.x, Some(x));
        }
        // Off the bar, which did not say so.
        assert!(hover.pointer_moved());
        assert_eq!(hover.x, None);
        assert!(!hover.pointer_moved());
    }

    #[test]
    fn formats_time() {
        assert_eq!(format_time(Duration::from_secs(0)), "0:00");
        assert_eq!(format_time(Duration::from_secs(125)), "2:05");
        assert_eq!(format_time(Duration::from_secs(3723)), "1:02:03");
    }
}
