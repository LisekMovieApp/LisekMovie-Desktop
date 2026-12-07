//! [`SecretStore`] implementations for the desktop.

use std::collections::HashMap;
use std::sync::Mutex;

use lisek_core::{SecretError, SecretStore};

/// Service name under which secrets appear in the OS keyring.
pub const KEYRING_SERVICE: &str = "LisekMovie";

/// Secrets in the operating system's keyring: Windows Credential Manager,
/// macOS Keychain, or the Secret Service on Linux (GNOME Keyring, KWallet).
#[derive(Debug, Default)]
pub struct KeyringStore;

impl KeyringStore {
    /// Checks that the keyring can be used. On Linux without a Secret Service
    /// daemon this fails; the app then keeps sessions in memory only.
    pub fn open() -> Result<Self, SecretError> {
        match keyring::Entry::store_status() {
            Ok(()) => Ok(Self),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }

    fn entry(key: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(KEYRING_SERVICE, key).map_err(map_error)
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_error(e)),
        }
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        Self::entry(key)?.set_password(secret).map_err(map_error)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_error(e)),
        }
    }
}

fn map_error(error: keyring::Error) -> SecretError {
    match error {
        keyring::Error::NoDefaultStore
        | keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_) => SecretError::Unavailable(error.to_string()),
        other => SecretError::Backend(other.to_string()),
    }
}

/// Secrets kept in memory only, lost when the app exits. Used when no OS
/// keyring is available, and in tests.
#[derive(Debug, Default)]
pub struct MemoryStore {
    secrets: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        Ok(self.lock()?.get(key).cloned())
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.lock()?.insert(key.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.lock()?.remove(key);
        Ok(())
    }
}

impl MemoryStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>, SecretError> {
        self.secrets
            .lock()
            .map_err(|_| SecretError::Backend("memory store poisoned".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let store = MemoryStore::default();
        assert_eq!(store.get("k").unwrap(), None);
        store.set("k", "v").unwrap();
        assert_eq!(store.get("k").unwrap().as_deref(), Some("v"));
        store.delete("k").unwrap();
        store.delete("k").unwrap();
        assert_eq!(store.get("k").unwrap(), None);
    }

    /// Uses the real OS keyring. Opt-in, because CI machines usually have none:
    /// `LISEK_TEST_KEYRING=1 cargo test -p lisek-storage keyring`.
    #[test]
    fn keyring_round_trip() {
        if std::env::var_os("LISEK_TEST_KEYRING").is_none() {
            eprintln!("LISEK_TEST_KEYRING not set: skipping OS keyring test");
            return;
        }
        let store = KeyringStore::open().expect("keyring");
        let key = format!("test/{}", uuid::Uuid::new_v4());
        store.set(&key, "value-1").unwrap();
        assert_eq!(store.get(&key).unwrap().as_deref(), Some("value-1"));
        store.delete(&key).unwrap();
        assert_eq!(store.get(&key).unwrap(), None);
    }
}
