//! Desktop storage: where configuration and caches live, the saved server
//! list, the installation id, and the keyring-backed [`lisek_core::SecretStore`].

pub mod installation;
pub mod secrets;
pub mod servers;
pub mod settings;

pub use installation::Installation;
pub use secrets::{KeyringStore, MemoryStore};
pub use servers::{Account, ServerRecord, ServerStore};
pub use settings::{
    Quality, READER_FONT_RANGE, RendererChoice, Settings, SubtitleMode, UiLanguage,
};

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use thiserror::Error;

/// Storage errors.
#[derive(Debug, Error)]
pub enum StorageError {
    /// The OS did not report a home directory.
    #[error("no home directory found for the current user")]
    NoHome,
    /// Reading or writing a file failed.
    #[error("{path}: {message}")]
    Io {
        /// File or directory.
        path: PathBuf,
        /// OS error text.
        message: String,
    },
    /// Data could not be encoded.
    #[error("cannot encode data: {0}")]
    Format(String),
    /// The file was written by a newer version of the app.
    #[error("{path} was written by a newer version (format {format})")]
    NewerFormat {
        /// File.
        path: PathBuf,
        /// Format found in the file.
        format: u32,
    },
}

impl StorageError {
    pub(crate) fn io(path: &Path, error: std::io::Error) -> Self {
        StorageError::Io {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

/// Platform-conventional directories of the application.
///
/// - Linux: `~/.config/lisekmovie`, `~/.cache/lisekmovie`
/// - Windows: `%APPDATA%\LisekMovie\LisekMovie\config`, `%LOCALAPPDATA%\…\cache`
/// - macOS: `~/Library/Application Support/app.LisekMovie.LisekMovie`, `~/Library/Caches/…`
#[derive(Debug, Clone)]
pub struct AppDirs {
    /// Configuration (server list, preferences).
    pub config: PathBuf,
    /// Disposable cache (images).
    pub cache: PathBuf,
    /// Persistent local data (logs).
    pub data: PathBuf,
}

/// Marker file next to the executable that turns on portable mode: all
/// data then lives in a `data` folder beside it (Windows portable zip).
pub const PORTABLE_MARKER: &str = "lisekmovie.portable";

impl AppDirs {
    /// Resolves the directories for the current user. Does not create them.
    /// In portable mode (see [`PORTABLE_MARKER`]) they are next to the
    /// executable.
    pub fn resolve() -> Result<Self, StorageError> {
        if let Some(base) = portable_base() {
            return Ok(Self::portable(&base));
        }
        let dirs =
            ProjectDirs::from("app", "LisekMovie", "LisekMovie").ok_or(StorageError::NoHome)?;
        Ok(Self {
            config: dirs.config_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
            data: dirs.data_local_dir().to_path_buf(),
        })
    }

    /// Directories of a portable installation rooted at `base`.
    pub fn portable(base: &Path) -> Self {
        let root = base.join("data");
        Self {
            config: root.join("config"),
            cache: root.join("cache"),
            data: root.join("local"),
        }
    }
}

/// True when this copy runs in portable mode (see [`PORTABLE_MARKER`]).
pub fn is_portable() -> bool {
    portable_base().is_some()
}

/// Folder of the executable when it carries the portable marker.
fn portable_base() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join(PORTABLE_MARKER)
        .is_file()
        .then(|| dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_distinct_directories() {
        let dirs = AppDirs::resolve().expect("home directory");
        assert_ne!(dirs.config, dirs.cache);
    }

    #[test]
    fn portable_dirs_stay_under_base() {
        let base = Path::new("/opt/lisek");
        let dirs = AppDirs::portable(base);
        assert!(dirs.config.starts_with(base) && dirs.cache.starts_with(base));
    }
}
