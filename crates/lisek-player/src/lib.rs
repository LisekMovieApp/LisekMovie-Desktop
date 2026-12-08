//! Player abstraction.
//!
//! The UI talks to a [`Player`] only. [`mpv::MpvPlayer`] is the libmpv
//! backend (loaded at run time, see `docs/ADR-002-libmpv-distribution.md`);
//! [`NullPlayer`] keeps the application usable and testable without it.

mod ffi;
pub mod mpv;
pub mod mpv_lib;

use std::time::Duration;

use thiserror::Error;

/// Errors reported by a player backend.
#[derive(Debug, Error)]
pub enum PlayerError {
    /// The backend library (e.g. libmpv) could not be loaded.
    #[error("player backend unavailable: {0}")]
    Unavailable(String),
    /// The backend rejected a command.
    #[error("player command failed: {0}")]
    Command(String),
}

/// What the player is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackState {
    /// Nothing loaded.
    #[default]
    Idle,
    /// Opening or buffering.
    Loading,
    /// Playing.
    Playing,
    /// Paused by the user.
    Paused,
    /// Reached the end of the media.
    Ended,
}

/// Kind of a media track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

/// A track of the loaded media, as the backend sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Backend track id, unique per kind (what `select_*` takes).
    pub id: i64,
    pub kind: TrackKind,
    /// Stream index in the file (FFmpeg/ffprobe), to match server tracks.
    pub ff_index: Option<i64>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub external: bool,
    pub default: bool,
    pub forced: bool,
    pub selected: bool,
}

/// Everything the UI shows about playback.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    pub position: Option<Duration>,
    pub duration: Option<Duration>,
    pub paused: bool,
    /// Waiting for the network.
    pub buffering: bool,
    /// Media buffered ahead of the position.
    pub buffered: Option<Duration>,
    pub ended: bool,
    /// 0 to 100.
    pub volume: f64,
    pub muted: bool,
    pub tracks: Vec<Track>,
    /// Selected audio track id.
    pub audio: Option<i64>,
    /// Selected subtitle track id.
    pub subtitle: Option<i64>,
    /// Display size of the video, once known.
    pub video_size: Option<(u32, u32)>,
    /// Why the last file could not be played.
    pub error: Option<String>,
}

impl PlayerStatus {
    /// Tracks of one kind.
    pub fn tracks(&self, kind: TrackKind) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }
}

/// Notification from a backend; read [`Player::status`] for the details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerEvent {
    /// The file is open; tracks and duration are known.
    Loaded,
    /// Playing, paused, buffering, volume or similar changed.
    StateChanged,
    /// Position or duration changed (throttled).
    Progress,
    /// A seek started.
    Seeking,
    /// Track list or track selection changed.
    TracksChanged,
    /// A new video frame is ready.
    Frame,
    /// Reached the end of the media.
    Ended,
    /// The media could not be played.
    Error(String),
}

/// One video frame, RGBA 8-bit, `width * 4` bytes per row.
#[derive(Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Increases with every frame.
    pub serial: u64,
}

impl std::fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("serial", &self.serial)
            .finish_non_exhaustive()
    }
}

/// A media player backend.
pub trait Player: Send {
    /// Opens `url` and starts playback at `start`.
    fn load(&mut self, url: &str, start: Duration) -> Result<(), PlayerError>;
    /// Pauses or resumes playback.
    fn set_paused(&mut self, paused: bool) -> Result<(), PlayerError>;
    /// Seeks to an absolute position.
    fn seek(&mut self, position: Duration) -> Result<(), PlayerError>;
    /// Stops playback and unloads the media.
    fn stop(&mut self) -> Result<(), PlayerError>;
    /// Current playback state.
    fn state(&self) -> PlaybackState;
    /// Current position, if known.
    fn position(&self) -> Option<Duration>;
    /// Full status.
    fn status(&self) -> PlayerStatus;
    /// Volume from 0 to 100.
    fn set_volume(&mut self, volume: f64) -> Result<(), PlayerError>;
    /// Mutes or unmutes audio.
    fn set_muted(&mut self, muted: bool) -> Result<(), PlayerError>;
    /// Selects an audio track by [`Track::id`], `None` for no audio.
    fn select_audio(&mut self, track: Option<i64>) -> Result<(), PlayerError>;
    /// Selects a subtitle track by [`Track::id`], `None` to hide subtitles.
    fn select_subtitle(&mut self, track: Option<i64>) -> Result<(), PlayerError>;
    /// Adds and selects an external subtitle file (e.g. WebVTT URL).
    fn add_subtitle(
        &mut self,
        url: &str,
        title: Option<&str>,
        language: Option<&str>,
    ) -> Result<(), PlayerError>;
}

/// A player that accepts every command and plays nothing.
#[derive(Debug, Default)]
pub struct NullPlayer {
    state: PlaybackState,
    position: Option<Duration>,
}

impl Player for NullPlayer {
    fn load(&mut self, _url: &str, start: Duration) -> Result<(), PlayerError> {
        self.state = PlaybackState::Paused;
        self.position = Some(start);
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), PlayerError> {
        if self.state != PlaybackState::Idle {
            self.state = if paused {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            };
        }
        Ok(())
    }

    fn seek(&mut self, position: Duration) -> Result<(), PlayerError> {
        if self.state != PlaybackState::Idle {
            self.position = Some(position);
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), PlayerError> {
        self.state = PlaybackState::Idle;
        self.position = None;
        Ok(())
    }

    fn state(&self) -> PlaybackState {
        self.state
    }

    fn position(&self) -> Option<Duration> {
        self.position
    }

    fn status(&self) -> PlayerStatus {
        PlayerStatus {
            state: self.state,
            position: self.position,
            paused: self.state == PlaybackState::Paused,
            volume: 100.0,
            ..PlayerStatus::default()
        }
    }

    fn set_volume(&mut self, _volume: f64) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_muted(&mut self, _muted: bool) -> Result<(), PlayerError> {
        Ok(())
    }

    fn select_audio(&mut self, _track: Option<i64>) -> Result<(), PlayerError> {
        Ok(())
    }

    fn select_subtitle(&mut self, _track: Option<i64>) -> Result<(), PlayerError> {
        Ok(())
    }

    fn add_subtitle(
        &mut self,
        _url: &str,
        _title: Option<&str>,
        _language: Option<&str>,
    ) -> Result<(), PlayerError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_player_tracks_state() {
        let mut player = NullPlayer::default();
        assert_eq!(player.state(), PlaybackState::Idle);
        player
            .load("http://example.invalid/x", Duration::from_secs(5))
            .unwrap();
        player.set_paused(false).unwrap();
        assert_eq!(player.state(), PlaybackState::Playing);
        player.seek(Duration::from_secs(60)).unwrap();
        assert_eq!(player.position(), Some(Duration::from_secs(60)));
        player.stop().unwrap();
        assert_eq!(player.state(), PlaybackState::Idle);
        assert_eq!(player.position(), None);
    }
}
