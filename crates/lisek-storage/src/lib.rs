//! Desktop storage: where configuration and caches live, the saved server
//! list, the installation id, and the keyring-backed [`lisek_core::SecretStore`].

pub mod installation;
pub mod secrets;
pub mod servers;

pub use installation::Installation;
pub use secrets::{KeyringStore, MemoryStore};
pub use servers::{Account, ServerRecord, ServerStore};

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

impl AppDirs {
    /// Resolves the directories for the current user. Does not create them.
    pub fn resolve() -> Result<Self, StorageError> {
        let dirs =
            ProjectDirs::from("app", "LisekMovie", "LisekMovie").ok_or(StorageError::NoHome)?;
        Ok(Self {
            config: dirs.config_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
            data: dirs.data_local_dir().to_path_buf(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_distinct_directories() {
        let dirs = AppDirs::resolve().expect("home directory");
        assert_ne!(dirs.config, dirs.cache);
    }
}
