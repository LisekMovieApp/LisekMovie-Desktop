//! Secret storage abstraction.
//!
//! Session tokens never live in plain configuration files. The desktop app
//! implements [`SecretStore`] with the OS keyring (`lisek-storage`); Android
//! will implement it with the Android Keystore.

use thiserror::Error;

/// Errors a secret store can report.
#[derive(Debug, Error)]
pub enum SecretError {
    /// The platform secret service is not available (e.g. no Secret Service
    /// daemon on a minimal Linux desktop).
    #[error("secret storage is unavailable: {0}")]
    Unavailable(String),
    /// Any other failure of the backend.
    #[error("secret storage failed: {0}")]
    Backend(String),
}

/// Stores small secrets (session tokens) under a string key.
///
/// Keys are chosen by the caller and must not contain secrets themselves.
pub trait SecretStore: Send + Sync {
    /// Returns the secret stored under `key`, or `None` if there is none.
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    /// Stores `secret` under `key`, replacing any previous value.
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError>;
    /// Removes the secret under `key`. Removing a missing key is not an error.
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}
