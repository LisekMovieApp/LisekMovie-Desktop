//! The saved server list (`servers.json` in the config directory).
//!
//! Only non-secret data lives here. Session tokens are kept in the OS keyring
//! under [`ServerRecord::secret_key`].

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lisek_core::{ServerAddress, ServerIdentity};
use serde::{Deserialize, Serialize};

use crate::StorageError;

/// File format version of `servers.json`.
const FORMAT: u32 = 1;

/// The account last signed in on a server. The token itself is in the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Account id on the server.
    pub user_id: String,
    /// Login name, shown in the server list.
    pub username: String,
    /// Administrator account.
    #[serde(default)]
    pub is_admin: bool,
}

/// One saved server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRecord {
    /// Local id of this entry (random, never sent anywhere).
    pub id: String,
    /// Display name chosen by the user, or the host name.
    pub name: String,
    /// Base address that worked last.
    pub address: ServerAddress,
    /// Stable server id, once servers report one.
    #[serde(default)]
    pub server_id: Option<String>,
    /// Server version seen last.
    #[serde(default)]
    pub version: String,
    /// SHA-256 of the server certificate the user accepted (lowercase hex),
    /// for servers whose certificate the system does not trust.
    #[serde(default)]
    pub cert_sha256: Option<String>,
    /// Account signed in last; `None` when signed out.
    #[serde(default)]
    pub account: Option<Account>,
    /// User name typed last, kept after sign-out to prefill the login form.
    #[serde(default)]
    pub last_username: Option<String>,
    /// When the entry was added (Unix seconds).
    #[serde(default)]
    pub added_at: u64,
    /// When the server was last opened (Unix seconds).
    #[serde(default)]
    pub last_used: Option<u64>,
}

impl ServerRecord {
    /// New entry for a server found by `lisek_core::connect`.
    pub fn new(name: impl Into<String>, identity: &ServerIdentity) -> Self {
        let name = name.into();
        let name = if name.trim().is_empty() {
            identity
                .server_name
                .clone()
                .unwrap_or_else(|| identity.address.host())
        } else {
            name.trim().to_owned()
        };
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            address: identity.address.clone(),
            server_id: identity.server_id.clone(),
            version: identity.version.clone(),
            cert_sha256: None,
            account: None,
            last_username: None,
            added_at: now(),
            last_used: None,
        }
    }

    /// Keyring key of this entry's session token.
    pub fn secret_key(&self) -> String {
        format!("session/{}", self.id)
    }

    /// De-duplication key, same rule as [`ServerIdentity::key`].
    pub fn identity_key(&self) -> String {
        match &self.server_id {
            Some(id) => format!("id:{id}"),
            None => format!("url:{}", self.address),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ServerFile {
    format: u32,
    servers: Vec<ServerRecord>,
}

/// The server list, loaded from and saved to one JSON file.
#[derive(Debug)]
pub struct ServerStore {
    path: PathBuf,
    servers: Vec<ServerRecord>,
}

impl ServerStore {
    /// Loads `servers.json` from `config_dir`. A missing file is an empty
    /// list. A damaged file is moved aside (`servers.json.damaged`) and an
    /// empty list is returned, so the app still starts.
    pub fn load(config_dir: &Path) -> Result<Self, StorageError> {
        let path = config_dir.join("servers.json");
        let servers = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<ServerFile>(&bytes) {
                Ok(file) if file.format <= FORMAT => file.servers,
                Ok(file) => {
                    return Err(StorageError::NewerFormat {
                        path,
                        format: file.format,
                    });
                }
                Err(error) => {
                    let aside = path.with_extension("json.damaged");
                    tracing::warn!(%error, aside = %aside.display(), "server list damaged, moved aside");
                    std::fs::rename(&path, &aside).map_err(|e| StorageError::io(&path, e))?;
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(StorageError::io(&path, e)),
        };
        Ok(Self { path, servers })
    }

    /// Saves the list atomically (write to a temporary file, then rename).
    pub fn save(&self) -> Result<(), StorageError> {
        let file = ServerFile {
            format: FORMAT,
            servers: self.servers.clone(),
        };
        let json =
            serde_json::to_vec_pretty(&file).map_err(|e| StorageError::Format(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    /// All servers, most recently used first.
    pub fn servers(&self) -> Vec<&ServerRecord> {
        let mut list: Vec<&ServerRecord> = self.servers.iter().collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.last_used.unwrap_or(s.added_at)));
        list
    }

    /// Finds a server by its local id.
    pub fn get(&self, id: &str) -> Option<&ServerRecord> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// Finds a server by its local id, for changes. Call [`ServerStore::save`] after.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut ServerRecord> {
        self.servers.iter_mut().find(|s| s.id == id)
    }

    /// Adds a server, or updates the existing entry for the same server
    /// (same server id, or same address). Returns the entry's local id.
    pub fn upsert(&mut self, record: ServerRecord) -> String {
        let key = record.identity_key();
        if let Some(existing) = self.servers.iter_mut().find(|s| s.identity_key() == key) {
            existing.address = record.address;
            existing.version = record.version;
            if record.server_id.is_some() {
                existing.server_id = record.server_id;
            }
            if record.cert_sha256.is_some() {
                existing.cert_sha256 = record.cert_sha256;
            }
            return existing.id.clone();
        }
        let id = record.id.clone();
        self.servers.push(record);
        id
    }

    /// Removes a server. Returns the removed entry (its keyring secret must
    /// be deleted by the caller).
    pub fn remove(&mut self, id: &str) -> Option<ServerRecord> {
        let index = self.servers.iter().position(|s| s.id == id)?;
        Some(self.servers.remove(index))
    }

    /// Marks a server as used now.
    pub fn touch(&mut self, id: &str) {
        if let Some(s) = self.get_mut(id) {
            s.last_used = Some(now());
        }
    }

    /// Path of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Current time in Unix seconds.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Writes `bytes` to `path` via a temporary file in the same directory.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let dir = path
        .parent()
        .ok_or_else(|| StorageError::io(path, std::io::Error::other("no parent")))?;
    std::fs::create_dir_all(dir).map_err(|e| StorageError::io(dir, e))?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| StorageError::io(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| StorageError::io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(url: &str, id: Option<&str>) -> ServerIdentity {
        ServerIdentity {
            address: ServerAddress::parse(url).unwrap(),
            server_id: id.map(str::to_owned),
            server_name: None,
            version: "1.0.0-beta".into(),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lisek-storage-test-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = temp_dir("roundtrip");
        let mut store = ServerStore::load(&dir).unwrap();
        assert!(store.servers().is_empty());
        let id = store.upsert(ServerRecord::new(
            "Dom",
            &identity("http://192.168.1.2:8096", None),
        ));
        store.get_mut(&id).unwrap().account = Some(Account {
            user_id: "u".into(),
            username: "alice".into(),
            is_admin: false,
        });
        store.save().unwrap();

        let loaded = ServerStore::load(&dir).unwrap();
        let s = loaded.get(&id).unwrap();
        assert_eq!(s.name, "Dom");
        assert_eq!(s.account.as_ref().unwrap().username, "alice");
        let text = std::fs::read_to_string(loaded.path()).unwrap();
        assert!(!text.contains("token"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn same_server_is_not_added_twice() {
        let dir = temp_dir("dedupe");
        let mut store = ServerStore::load(&dir).unwrap();
        let a = store.upsert(ServerRecord::new("", &identity("http://nas:8096", None)));
        let b = store.upsert(ServerRecord::new("x", &identity("http://nas:8096/", None)));
        assert_eq!(a, b);
        assert_eq!(store.servers().len(), 1);
        assert_eq!(store.get(&a).unwrap().name, "nas");
        // Same server id, other address: the address is updated.
        let c = store.upsert(ServerRecord::new(
            "",
            &identity("https://a.example.com", Some("S1")),
        ));
        let d = store.upsert(ServerRecord::new(
            "",
            &identity("http://10.0.0.9:8096", Some("S1")),
        ));
        assert_eq!(c, d);
        assert_eq!(
            store.get(&c).unwrap().address.as_str(),
            "http://10.0.0.9:8096"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn damaged_file_is_moved_aside() {
        let dir = temp_dir("damaged");
        std::fs::write(dir.join("servers.json"), b"{not json").unwrap();
        let store = ServerStore::load(&dir).unwrap();
        assert!(store.servers().is_empty());
        assert!(dir.join("servers.json.damaged").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn remove_returns_entry() {
        let dir = temp_dir("remove");
        let mut store = ServerStore::load(&dir).unwrap();
        let id = store.upsert(ServerRecord::new("", &identity("http://h:1", None)));
        let removed = store.remove(&id).unwrap();
        assert_eq!(removed.secret_key(), format!("session/{id}"));
        assert!(store.get(&id).is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}
