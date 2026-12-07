//! Desktop storage: where configuration and caches live, and (from M3) the
//! keyring-backed [`lisek_core::SecretStore`].

use std::path::PathBuf;

use directories::ProjectDirs;
use thiserror::Error;

/// Storage errors.
#[derive(Debug, Error)]
pub enum StorageError {
    /// The OS did not report a home directory.
    #[error("no home directory found for the current user")]
    NoHome,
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
