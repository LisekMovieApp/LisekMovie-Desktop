//! The signed-in session of one server: a short-lived access token and the
//! refresh token that renews it (server API 1, `POST /api/auth/refresh`).
//!
//! Clones of an [`crate::ApiClient`] share one [`Session`], because a refresh
//! token works once: presenting a spent one makes the server end the session.
//! Sessions of older servers have no refresh token and work as before.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::models::{LoginResponse, SessionToken};

/// The tokens of a session. `Debug` never shows their values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tokens {
    /// Sent in the `Authorization` header.
    pub access: SessionToken,
    /// Renews `access` once it has expired; `None` for a 30-day session.
    pub refresh: Option<SessionToken>,
}

impl From<&LoginResponse> for Tokens {
    fn from(login: &LoginResponse) -> Self {
        Self {
            access: login.token.clone(),
            refresh: login.refresh_token.clone(),
        }
    }
}

/// Where renewed tokens are kept between runs of the app. Called from a
/// thread that may block.
pub trait TokenKeeper: Send + Sync {
    /// The stored tokens: another running copy of the app may have renewed them.
    fn load(&self) -> Option<Tokens>;
    /// Stores renewed tokens.
    fn save(&self, tokens: &Tokens);
    /// Waits until no other running copy of the app renews its session, and
    /// keeps the others waiting until the returned guard is dropped. `None`
    /// when copies cannot share these tokens, or cannot be locked out.
    fn lock(&self) -> Option<Box<dyn Any + Send>> {
        None
    }
}

/// One session, shared by every clone of its client.
pub struct Session {
    tokens: Mutex<Option<Tokens>>,
    /// Held while the tokens are being renewed.
    pub(crate) gate: tokio::sync::Mutex<()>,
    keeper: Option<Arc<dyn TokenKeeper>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("tokens", &self.tokens())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// A session with these tokens; `keeper` stores the renewed ones.
    pub fn new(tokens: Tokens, keeper: Option<Arc<dyn TokenKeeper>>) -> Self {
        Self {
            tokens: Mutex::new(Some(tokens)),
            gate: tokio::sync::Mutex::new(()),
            keeper,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Tokens>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The current tokens; `None` once the session was closed.
    pub fn tokens(&self) -> Option<Tokens> {
        self.lock().clone()
    }

    /// Forgets the tokens. A renewal still under way is not stored any more.
    pub fn close(&self) {
        *self.lock() = None;
    }

    /// The server refused the refresh token: do not present it again.
    pub(crate) fn drop_refresh(&self) {
        if let Some(tokens) = self.lock().as_mut() {
            tokens.refresh = None;
        }
    }

    /// [`TokenKeeper::lock`], off the async threads.
    pub(crate) async fn lock_stored(&self) -> Option<Box<dyn Any + Send>> {
        let keeper = self.keeper.clone()?;
        tokio::task::spawn_blocking(move || keeper.lock())
            .await
            .ok()
            .flatten()
    }

    /// Takes over tokens renewed by another copy of the app. `true` if the
    /// stored ones differ from ours.
    pub(crate) async fn adopt_stored(self: &Arc<Self>) -> bool {
        let session = self.clone();
        tokio::task::spawn_blocking(move || {
            let Some(stored) = session.keeper.as_ref().and_then(|k| k.load()) else {
                return false;
            };
            let mut tokens = session.lock();
            match tokens.as_mut() {
                Some(current) if *current != stored => {
                    *current = stored;
                    true
                }
                _ => false,
            }
        })
        .await
        .unwrap_or(false)
    }

    /// Replaces the tokens and stores them, unless the session was closed.
    pub(crate) async fn renewed(self: &Arc<Self>, tokens: Tokens) {
        let session = self.clone();
        let _ = tokio::task::spawn_blocking(move || {
            // Held while storing, so `close` cannot come in between.
            let mut current = session.lock();
            if current.is_some() {
                *current = Some(tokens.clone());
                if let Some(keeper) = &session.keeper {
                    keeper.save(&tokens);
                }
            }
        })
        .await;
    }
}
