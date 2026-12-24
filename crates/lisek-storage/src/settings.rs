//! User preferences of the desktop client (`settings.json` in the config
//! directory). Unknown or missing fields fall back to defaults, so files of
//! older and newer versions still load.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::StorageError;
use crate::servers::write_atomic;

/// How subtitles are picked when a video starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleMode {
    /// The file's defaults and forced tracks (mpv's choice).
    #[default]
    Auto,
    /// A track in the preferred language whenever there is one.
    Always,
    /// Only forced subtitles (signs, foreign dialogue).
    ForcedOnly,
    /// None.
    Off,
}

/// Highest video quality asked from the server (it transcodes above it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    #[default]
    Original,
    P1080,
    P720,
    P480,
}

impl Quality {
    /// `max_height` of the playback request; `None` for the original.
    pub fn max_height(self) -> Option<i32> {
        match self {
            Self::Original => None,
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
        }
    }
}

/// Interface language of the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    /// The signed-in account's language, else the system's.
    #[default]
    Auto,
    Pl,
    En,
}

impl UiLanguage {
    /// The code the server uses (`pl`, `en`); `None` for automatic.
    pub fn code(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Pl => Some("pl"),
            Self::En => Some("en"),
        }
    }
}

/// Renderer used at the next start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RendererChoice {
    /// GPU with software fallback; software first on machines without a
    /// GPU or with little memory (decided by the app at start).
    #[default]
    Auto,
    Gpu,
    Software,
}

impl RendererChoice {
    /// Value of `--renderer`, `None` for automatic.
    pub fn as_arg(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Gpu => Some("gpu"),
            Self::Software => Some("software"),
        }
    }
}

/// The preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Preferred audio languages, ISO 639 codes in order (`pol,eng`).
    pub audio_languages: String,
    /// Preferred subtitle languages.
    pub subtitle_languages: String,
    pub subtitle_mode: SubtitleMode,
    pub quality: Quality,
    pub hardware_decoding: bool,
    /// Start the next episode after a 10 s countdown.
    pub autoplay_next: bool,
    /// Player volume, 0-100, kept between videos.
    pub volume: f32,
    pub renderer: RendererChoice,
    /// Look for a new version at start (and every few hours).
    pub check_updates: bool,
    /// List the servers announced on the local network when adding one.
    pub find_servers: bool,
    /// Download and install a new version found by the check; it goes in
    /// place when the app closes.
    pub auto_update: bool,
    /// Install releases that carry no signature. A wrong signature is
    /// refused even so.
    pub allow_unsigned_updates: bool,
    /// Text size of the e-book reader, in points.
    pub reader_font_size: f32,
    /// Interface language.
    pub ui_language: UiLanguage,
    /// Subtitle size in the player: 0 small, 1 medium, 2 large.
    pub subtitle_size: u8,
    /// Box behind subtitles: 0 none, then 25, 50, 75, 100 % (1 to 4).
    pub subtitle_background: u8,
    /// The "still in development" bar was closed by the user.
    pub dev_notice_dismissed: bool,
}

/// Smallest and largest text size of the e-book reader.
pub const READER_FONT_RANGE: std::ops::RangeInclusive<f32> = 12.0..=36.0;

impl Default for Settings {
    fn default() -> Self {
        Self {
            audio_languages: "pol,eng".to_owned(),
            subtitle_languages: "pol,eng".to_owned(),
            subtitle_mode: SubtitleMode::Auto,
            quality: Quality::Original,
            hardware_decoding: true,
            autoplay_next: true,
            volume: 100.0,
            renderer: RendererChoice::Auto,
            check_updates: true,
            find_servers: true,
            auto_update: true,
            allow_unsigned_updates: false,
            reader_font_size: 19.0,
            ui_language: UiLanguage::Auto,
            subtitle_size: 1,
            subtitle_background: 1,
            dev_notice_dismissed: false,
        }
    }
}

impl Settings {
    /// Path of the settings file in `config_dir`.
    pub fn path(config_dir: &Path) -> PathBuf {
        config_dir.join("settings.json")
    }

    /// Loads the settings. A missing or damaged file gives the defaults (a
    /// damaged one is logged, and replaced on the next save).
    pub fn load(config_dir: &Path) -> Self {
        let path = Self::path(config_dir);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(%error, path = %path.display(), "settings damaged, using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Saves atomically.
    pub fn save(&self, config_dir: &Path) -> Result<(), StorageError> {
        let json =
            serde_json::to_vec_pretty(self).map_err(|e| StorageError::Format(e.to_string()))?;
        write_atomic(&Self::path(config_dir), &json)
    }

    /// Language list cleaned for mpv's `alang`/`slang`: lower case, no
    /// spaces or empty entries.
    pub fn language_list(value: &str) -> String {
        value
            .split([',', ' ', ';'])
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphabetic() || c == '-'))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// mpv options for these preferences (track choice, decoding).
    pub fn mpv_options(&self) -> Vec<(String, String)> {
        let mut options = vec![
            (
                "alang".to_owned(),
                Self::language_list(&self.audio_languages),
            ),
            (
                "slang".to_owned(),
                Self::language_list(&self.subtitle_languages),
            ),
        ];
        match self.subtitle_mode {
            SubtitleMode::Auto => {}
            SubtitleMode::Always => {
                options.push(("subs-fallback".to_owned(), "yes".to_owned()));
                options.push(("subs-with-matching-audio".to_owned(), "yes".to_owned()));
            }
            SubtitleMode::ForcedOnly => {
                options.push(("sid".to_owned(), "auto".to_owned()));
                options.push(("subs-fallback".to_owned(), "no".to_owned()));
                options.push(("subs-with-matching-audio".to_owned(), "forced".to_owned()));
            }
            SubtitleMode::Off => options.push(("sid".to_owned(), "no".to_owned())),
        }
        options.push((
            "volume".to_owned(),
            format!("{:.0}", self.volume.clamp(0.0, 100.0)),
        ));
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_unknown_fields() {
        let dir = std::env::temp_dir().join(format!("lisek-settings-{}", uuid::Uuid::new_v4()));
        let mut settings = Settings::default();
        assert_eq!(Settings::load(&dir), settings);
        settings.quality = Quality::P720;
        settings.subtitle_mode = SubtitleMode::Off;
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);

        std::fs::write(
            Settings::path(&dir),
            br#"{"quality":"p480","future_field":1,"renderer":"software"}"#,
        )
        .unwrap();
        let loaded = Settings::load(&dir);
        assert_eq!(loaded.quality, Quality::P480);
        assert_eq!(loaded.renderer, RendererChoice::Software);
        assert!(loaded.autoplay_next);

        std::fs::write(Settings::path(&dir), b"{not json").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn languages_are_cleaned() {
        assert_eq!(
            Settings::language_list(" POL, en;;de-AT, x\"y"),
            "pol,en,de-at"
        );
    }

    #[test]
    fn mpv_options_follow_mode() {
        let mut s = Settings {
            subtitle_mode: SubtitleMode::Off,
            ..Default::default()
        };
        assert!(
            s.mpv_options()
                .contains(&("sid".to_owned(), "no".to_owned()))
        );
        s.subtitle_mode = SubtitleMode::Auto;
        assert!(!s.mpv_options().iter().any(|(k, _)| k == "sid"));
    }
}
