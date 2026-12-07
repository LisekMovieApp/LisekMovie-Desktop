//! Player abstraction.
//!
//! The UI talks to a [`Player`] only. The libmpv backend arrives in M5 after
//! the embedding prototype (see `docs/ADR-001-ui-framework.md`); until then
//! [`NullPlayer`] keeps the rest of the application buildable and testable.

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
