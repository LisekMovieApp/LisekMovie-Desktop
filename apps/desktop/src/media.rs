//! System media controls (M7): MPRIS on Linux, the System Media Transport
//! Controls on Windows and Now Playing (MediaRemote) on macOS, through
//! `souvlaki`.
//!
//! The app tells the system what plays (title, artist, length, playing or
//! paused) and gets the media keys and the system's play, pause, next and
//! seek buttons back as [`Command`]s. Without a session bus (Linux without
//! D-Bus) the controls are simply off; the app works the same.

use std::sync::Mutex;
use std::time::Duration;

use iced::Subscription;
use iced::futures::channel::mpsc;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

/// What the system asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    /// Seconds forward (negative: back).
    SeekBy(f64),
    /// Seconds from the start.
    SetPosition(f64),
}

/// What plays now, as shown by the system.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub playing: bool,
}

static EVENTS: Mutex<Option<mpsc::UnboundedReceiver<Command>>> = Mutex::new(None);

fn events(_: &u8) -> mpsc::UnboundedReceiver<Command> {
    EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_else(|| mpsc::unbounded().1)
}

/// The commands of the system controls.
pub fn subscription() -> Subscription<Command> {
    Subscription::run_with(0u8, events)
}

/// Whether the D-Bus session bus answers (Linux): the address from
/// `DBUS_SESSION_BUS_ADDRESS`, else `$XDG_RUNTIME_DIR/bus`.
#[cfg(target_os = "linux")]
fn session_bus_reachable() -> bool {
    use std::os::unix::net::UnixStream;
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
    let path = match address.as_deref() {
        Some(address) => {
            let Some(unix) = address
                .split(';')
                .find_map(|entry| entry.strip_prefix("unix:"))
            else {
                return false;
            };
            let mut path = None;
            for pair in unix.split(',') {
                match pair.split_once('=') {
                    Some(("path", value)) => path = Some(value.to_owned()),
                    // Abstract sockets cannot be probed without libc; trust them.
                    Some(("abstract", _)) => return true,
                    _ => {}
                }
            }
            match path {
                Some(path) => path,
                None => return false,
            }
        }
        None => match std::env::var("XDG_RUNTIME_DIR") {
            Ok(dir) => format!("{dir}/bus"),
            Err(_) => return false,
        },
    };
    UnixStream::connect(path).is_ok()
}

/// The connection to the system controls.
#[derive(Debug, Default)]
pub struct MediaKeys {
    controls: Option<MediaControls>,
    shown: Option<NowPlaying>,
    attached: bool,
}

impl MediaKeys {
    /// Connects to the system. `window` is the native window id (the
    /// `HWND` on Windows, where the controls belong to a window).
    pub fn attach(&mut self, window: Option<u64>) {
        if self.attached {
            return;
        }
        self.attached = true;
        #[cfg(not(target_os = "windows"))]
        let hwnd = {
            let _ = window;
            None
        };
        #[cfg(target_os = "windows")]
        let hwnd = match window {
            Some(id) => Some(id as usize as *mut std::ffi::c_void),
            None => {
                tracing::debug!("no window handle: media controls off");
                return;
            }
        };
        // souvlaki serves MPRIS on its own thread and unwraps every D-Bus
        // error there; with `panic = "abort"` that would end the app. So
        // check the bus first, and give each instance its own name so a
        // second window never finds the name taken.
        #[cfg(target_os = "linux")]
        if !session_bus_reachable() {
            tracing::info!("no D-Bus session bus: media controls off");
            return;
        }
        let dbus_name = format!("lisekmovie.instance{}", std::process::id());
        let config = PlatformConfig {
            display_name: "LisekMovie",
            dbus_name: &dbus_name,
            hwnd,
        };
        let mut controls = match MediaControls::new(config) {
            Ok(controls) => controls,
            Err(error) => {
                tracing::info!(?error, "media controls unavailable");
                return;
            }
        };
        let (sender, receiver) = mpsc::unbounded();
        let attached = controls.attach(move |event| {
            if let Some(command) = command(event) {
                let _ = sender.unbounded_send(command);
            }
        });
        if let Err(error) = attached {
            tracing::info!(?error, "media controls unavailable");
            return;
        }
        *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(receiver);
        self.controls = Some(controls);
    }

    /// Whether the system controls are connected.
    pub fn connected(&self) -> bool {
        self.controls.is_some()
    }

    /// Shows what plays (or nothing). Only changes reach the system.
    pub fn show(&mut self, now: Option<NowPlaying>) {
        if self.shown == now {
            return;
        }
        let Some(controls) = &mut self.controls else {
            self.shown = now;
            return;
        };
        let result = match &now {
            None => controls.set_playback(MediaPlayback::Stopped),
            Some(now) => {
                let metadata_changed = self.shown.as_ref().is_none_or(|old| {
                    old.title != now.title
                        || old.artist != now.artist
                        || old.album != now.album
                        || old.duration != now.duration
                });
                let metadata = if metadata_changed {
                    controls.set_metadata(MediaMetadata {
                        title: Some(&now.title),
                        artist: now.artist.as_deref(),
                        album: now.album.as_deref(),
                        cover_url: None,
                        duration: now
                            .duration
                            .filter(|d| d.is_finite() && *d > 0.0)
                            .map(Duration::from_secs_f64),
                    })
                } else {
                    Ok(())
                };
                metadata.and_then(|()| {
                    controls.set_playback(if now.playing {
                        MediaPlayback::Playing { progress: None }
                    } else {
                        MediaPlayback::Paused { progress: None }
                    })
                })
            }
        };
        if let Err(error) = result {
            tracing::debug!(?error, "media controls not updated");
        }
        self.shown = now;
    }
}

/// The app's command for a system event; `None` for events it ignores.
fn command(event: MediaControlEvent) -> Option<Command> {
    const STEP: f64 = 10.0;
    Some(match event {
        MediaControlEvent::Toggle => Command::Toggle,
        MediaControlEvent::Play => Command::Play,
        MediaControlEvent::Pause => Command::Pause,
        MediaControlEvent::Next => Command::Next,
        MediaControlEvent::Previous => Command::Previous,
        MediaControlEvent::Stop => Command::Stop,
        MediaControlEvent::Seek(SeekDirection::Forward) => Command::SeekBy(STEP),
        MediaControlEvent::Seek(SeekDirection::Backward) => Command::SeekBy(-STEP),
        MediaControlEvent::SeekBy(SeekDirection::Forward, by) => Command::SeekBy(by.as_secs_f64()),
        MediaControlEvent::SeekBy(SeekDirection::Backward, by) => {
            Command::SeekBy(-by.as_secs_f64())
        }
        MediaControlEvent::SetPosition(MediaPosition(at)) => Command::SetPosition(at.as_secs_f64()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_map_to_commands() {
        assert_eq!(command(MediaControlEvent::Toggle), Some(Command::Toggle));
        assert_eq!(
            command(MediaControlEvent::SeekBy(
                SeekDirection::Backward,
                Duration::from_secs(5)
            )),
            Some(Command::SeekBy(-5.0))
        );
        assert_eq!(command(MediaControlEvent::Raise), None);
    }

    #[test]
    fn showing_without_system_controls_is_harmless() {
        let mut keys = MediaKeys::default();
        keys.show(Some(NowPlaying {
            title: "x".into(),
            ..Default::default()
        }));
        keys.show(None);
    }
}
