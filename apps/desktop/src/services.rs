//! Everything the UI needs that is not UI: the saved server list, the secret
//! store, the client identity, and building API clients for saved servers.

use std::path::PathBuf;
use std::sync::Arc;

use lisek_core::{ApiClient, ApiError, ClientInfo, LoginResponse, SecretStore, SessionToken};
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
        Ok(match self.token(record) {
            Some(token) => client.with_token(token),
            None => client,
        })
    }

    fn token(&self, record: &ServerRecord) -> Option<SessionToken> {
        match self.secrets.get(&record.secret_key()) {
            Ok(token) => token.map(SessionToken::new),
            Err(error) => {
                tracing::warn!(%error, "cannot read session from the keyring");
                None
            }
        }
    }

    /// `true` if a session token is stored for the server.
    pub fn has_session(&self, server_id: &str) -> bool {
        self.store
            .get(server_id)
            .is_some_and(|r| r.account.is_some() && self.token(r).is_some())
    }

    /// Stores a new session (token in the keyring, account in the list).
    pub fn save_session(&mut self, server_id: &str, login: &LoginResponse) -> Result<(), String> {
        let record = self
            .store
            .get_mut(server_id)
            .ok_or_else(|| "unknown server".to_owned())?;
        self.secrets
            .set(&record.secret_key(), login.token.expose())
            .map_err(|e| e.to_string())?;
        record.last_username = Some(login.user.username.clone());
        record.account = Some(Account {
            user_id: login.user.id.clone(),
            username: login.user.username.clone(),
            is_admin: login.user.is_admin,
        });
        self.store.touch(server_id);
        self.store.save().map_err(|e| e.to_string())
    }

    /// Forgets the session of a server (keyring and account), keeping the server.
    pub fn clear_session(&mut self, server_id: &str) -> Result<(), String> {
        if let Some(record) = self.store.get_mut(server_id) {
            record.account = None;
            let key = record.secret_key();
            self.secrets.delete(&key).map_err(|e| e.to_string())?;
        }
        self.store.save().map_err(|e| e.to_string())
    }

    /// Removes a server and its session.
    pub fn remove_server(&mut self, server_id: &str) -> Result<(), String> {
        if let Some(record) = self.store.remove(server_id) {
            self.secrets
                .delete(&record.secret_key())
                .map_err(|e| e.to_string())?;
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
