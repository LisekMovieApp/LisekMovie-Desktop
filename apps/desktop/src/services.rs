//! Everything the UI needs that is not UI: the saved server list, the secret
//! store, the client identity, and building API clients for saved servers.

use std::any::Any;
use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use lisek_core::{
    ApiClient, ApiError, ClientInfo, LoginResponse, SecretError, SecretStore, Session,
    SessionToken, TokenKeeper, Tokens,
};
use lisek_storage::{
    Account, AppDirs, Installation, KeyringStore, MemoryStore, ServerRecord, ServerStore,
};

/// Name the client reports to servers.
pub const CLIENT_NAME: &str = "LisekMovie Desktop";

/// Storage and identity shared by all screens.
pub struct Services {
    /// Saved servers.
    pub store: ServerStore,
    secrets: Arc<dyn SecretStore>,
    /// Sessions in use, by server. All clients of a server share one: its
    /// refresh token works only once.
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// `false` when no OS keyring is available and sessions live in memory.
    pub persistent_secrets: bool,
    /// How this client introduces itself.
    pub info: ClientInfo,
    /// Configuration directory (servers, settings).
    pub config: PathBuf,
}

/// The configuration directory: `LISEK_CONFIG_DIR` (tests), else the
/// portable or per-user one.
pub fn config_dir() -> Result<PathBuf, String> {
    match std::env::var_os("LISEK_CONFIG_DIR") {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(AppDirs::resolve().map_err(|e| e.to_string())?.config),
    }
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services")
            .field("servers", &self.store.servers().len())
            .field("persistent_secrets", &self.persistent_secrets)
            .finish_non_exhaustive()
    }
}

impl Services {
    /// Opens the config directory (`LISEK_CONFIG_DIR` overrides it, for tests
    /// and portable use), the server list and the keyring.
    pub fn open() -> Result<Self, String> {
        let config = config_dir()?;
        let store = ServerStore::load(&config).map_err(|e| e.to_string())?;
        let installation = Installation::load_or_create(&config).map_err(|e| e.to_string())?;
        let (secrets, persistent_secrets): (Arc<dyn SecretStore>, bool) = match KeyringStore::open()
        {
            Ok(keyring) => (Arc::new(keyring), true),
            Err(error) => {
                tracing::warn!(%error, "no OS keyring, sessions are kept in memory only");
                (Arc::new(MemoryStore::default()), false)
            }
        };
        Ok(Self {
            store,
            secrets,
            sessions: Mutex::default(),
            persistent_secrets,
            info: ClientInfo::new(CLIENT_NAME, device_name(), installation.device_id),
            config,
        })
    }

    /// Image cache folder of a saved server: `<cache>/images/<entry id>`, or
    /// `<LISEK_CONFIG_DIR>/cache/images/<entry id>` when that override is set.
    /// `None` if no cache directory can be found (images stay in memory).
    pub fn image_dir(&self, server_id: &str) -> Option<PathBuf> {
        let base = match std::env::var_os("LISEK_CONFIG_DIR") {
            Some(dir) => PathBuf::from(dir).join("cache"),
            None => AppDirs::resolve().ok()?.cache,
        };
        Some(base.join("images").join(server_id))
    }

    /// A client for a saved server, with its pinned certificate and, if one is
    /// stored, its session token.
    pub fn client(&self, server_id: &str) -> Result<ApiClient, ApiError> {
        let record = self
            .store
            .get(server_id)
            .ok_or_else(|| ApiError::Setup("unknown server".to_owned()))?;
        let client = ApiClient::with_pinned_certificate(
            record.address.clone(),
            self.info.clone(),
            record.cert_sha256.clone(),
        )?;
        Ok(match self.session(record) {
            Some(session) => client.with_session(session),
            None => client,
        })
    }

    fn session(&self, record: &ServerRecord) -> Option<Arc<Session>> {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(session) = sessions.get(&record.id)
            && session.tokens().is_some()
        {
            return Some(session.clone());
        }
        let keeper = self.keeper(record);
        let session = Arc::new(Session::new(keeper.load()?, Some(Arc::new(keeper))));
        sessions.insert(record.id.clone(), session.clone());
        Some(session)
    }

    fn keeper(&self, record: &ServerRecord) -> StoredTokens {
        StoredTokens {
            secrets: self.secrets.clone(),
            key: record.secret_key(),
            lock_file: self.config.join("session.lock"),
        }
    }

    /// Stops using the session of a server; a renewal under way is dropped.
    fn close_session(&self, server_id: &str) {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(session) = sessions.remove(server_id) {
            session.close();
        }
    }

    /// `true` if a session token is stored for the server.
    pub fn has_session(&self, server_id: &str) -> bool {
        self.store
            .get(server_id)
            .is_some_and(|r| r.account.is_some() && self.session(r).is_some())
    }

    /// Stores a new session (token in the keyring, account in the list).
    pub fn save_session(&mut self, server_id: &str, login: &LoginResponse) -> Result<(), String> {
        self.close_session(server_id);
        let record = self
            .store
            .get(server_id)
            .ok_or_else(|| "unknown server".to_owned())?;
        self.keeper(record)
            .store(&Tokens::from(login))
            .map_err(|e| e.to_string())?;
        let record = self
            .store
            .get_mut(server_id)
            .ok_or_else(|| "unknown server".to_owned())?;
        record.last_username = Some(login.user.username.clone());
        record.account = Some(Account {
            user_id: login.user.id.clone(),
            username: login.user.username.clone(),
            is_admin: login.user.is_admin,
        });
        self.store.touch(server_id);
        if let Some(session) = self.store.get(server_id).and_then(|r| self.session(r)) {
            session.expires_in(login.expires_in);
        }
        self.store.save().map_err(|e| e.to_string())
    }

    /// Forgets the session of a server (keyring and account), keeping the server.
    pub fn clear_session(&mut self, server_id: &str) -> Result<(), String> {
        self.close_session(server_id);
        if let Some(record) = self.store.get_mut(server_id) {
            record.account = None;
        }
        if let Some(record) = self.store.get(server_id) {
            self.keeper(record).delete().map_err(|e| e.to_string())?;
        }
        self.store.save().map_err(|e| e.to_string())
    }

    /// Removes a server and its session.
    pub fn remove_server(&mut self, server_id: &str) -> Result<(), String> {
        self.close_session(server_id);
        if let Some(record) = self.store.remove(server_id) {
            self.keeper(&record).delete().map_err(|e| e.to_string())?;
            if let Some(dir) = self.image_dir(server_id)
                && dir.exists()
                && let Err(error) = std::fs::remove_dir_all(&dir)
            {
                tracing::warn!(%error, "cannot remove the image cache of a removed server");
            }
        }
        self.store.save().map_err(|e| e.to_string())
    }

    /// Adds (or updates) a server and saves the list. Returns its local id.
    pub fn add_server(&mut self, record: ServerRecord) -> Result<String, String> {
        let id = self.store.upsert(record);
        self.store.save().map_err(|e| e.to_string())?;
        Ok(id)
    }

    /// Pins a new certificate for a saved server.
    pub fn pin_certificate(&mut self, server_id: &str, sha256: String) -> Result<(), String> {
        if let Some(record) = self.store.get_mut(server_id) {
            record.cert_sha256 = Some(sha256);
        }
        self.store.save().map_err(|e| e.to_string())
    }
}

/// The tokens of one server in the secret store: the access token under the
/// server's key (as before refresh tokens), the refresh token next to it.
struct StoredTokens {
    secrets: Arc<dyn SecretStore>,
    key: String,
    /// Locked by the copy of the app that renews a session.
    lock_file: PathBuf,
}

impl StoredTokens {
    fn refresh_key(&self) -> String {
        format!("{}/refresh", self.key)
    }

    fn store(&self, tokens: &Tokens) -> Result<(), SecretError> {
        // The refresh token first: with it alone the session can go on.
        match &tokens.refresh {
            Some(refresh) => self.secrets.set(&self.refresh_key(), refresh.expose())?,
            None => self.secrets.delete(&self.refresh_key())?,
        }
        self.secrets.set(&self.key, tokens.access.expose())
    }

    fn delete(&self) -> Result<(), SecretError> {
        self.secrets.delete(&self.refresh_key())?;
        self.secrets.delete(&self.key)
    }

    fn read(&self, key: &str) -> Option<SessionToken> {
        match self.secrets.get(key) {
            Ok(token) => token.map(SessionToken::new),
            Err(error) => {
                tracing::warn!(%error, "cannot read session from the keyring");
                None
            }
        }
    }
}

impl TokenKeeper for StoredTokens {
    fn load(&self) -> Option<Tokens> {
        Some(Tokens {
            access: self.read(&self.key)?,
            refresh: self.read(&self.refresh_key()),
        })
    }

    fn save(&self, tokens: &Tokens) {
        if let Err(error) = self.store(tokens) {
            tracing::warn!(%error, "cannot store the renewed session");
        }
    }

    fn lock(&self) -> Option<Box<dyn Any + Send>> {
        // The system releases the lock when the file is closed, also after a crash.
        let locked = File::create(&self.lock_file).and_then(|f| f.lock().map(|()| f));
        match locked {
            Ok(file) => Some(Box::new(file)),
            Err(error) => {
                tracing::warn!(%error, "cannot lock the session file");
                None
            }
        }
    }
}

/// Human-readable name of this computer, shown to server administrators next
/// to the session. Falls back to a generic name.
fn device_name() -> String {
    let from_env = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok();
    let from_file = || {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .map(|s| s.trim().to_owned())
    };
    from_env
        .or_else(from_file)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Desktop".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_tokens_round_trip_and_old_sessions_still_load() {
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let keeper = StoredTokens {
            secrets: secrets.clone(),
            key: "session/a".to_owned(),
            lock_file: PathBuf::new(),
        };
        // Written by versions before refresh tokens.
        secrets.set("session/a", "classic").unwrap();
        let old = Tokens {
            access: SessionToken::new("classic"),
            refresh: None,
        };
        assert_eq!(keeper.load(), Some(old.clone()));

        let new = Tokens {
            access: SessionToken::new("a1"),
            refresh: Some(SessionToken::new("r1")),
        };
        keeper.store(&new).unwrap();
        assert_eq!(keeper.load(), Some(new));
        // A password change ends with a 30-day session again.
        keeper.store(&old).unwrap();
        assert_eq!(keeper.load(), Some(old));
        keeper.delete().unwrap();
        assert_eq!(keeper.load(), None);
        assert_eq!(secrets.get("session/a/refresh").unwrap(), None);
    }
}
