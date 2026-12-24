//! The signed-in session of one server: a short-lived access token and the
//! refresh token that renews it (server API 1, `POST /api/auth/refresh`).
//!
//! Clones of an [`crate::ApiClient`] share one [`Session`], because a refresh
//! token works once: presenting a spent one makes the server end the session.
//! Sessions of older servers have no refresh token and work as before.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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
    /// Renew before the next call after this moment. Unknown for tokens read
    /// from the store: those are renewed when the server refuses them.
    renew_at: Mutex<Option<Instant>>,
}

/// How long before its end a token is renewed.
const RENEW_EARLY: Duration = Duration::from_secs(90);
/// The next early try after one that failed.
const RENEW_AGAIN: Duration = Duration::from_secs(30);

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
            renew_at: Mutex::new(None),
        }
    }

    fn renew_at(&self) -> MutexGuard<'_, Option<Instant>> {
        self.renew_at.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The access token lives for `seconds` from now: it is renewed shortly
    /// before that, so calls do not have to be refused first.
    pub fn expires_in(&self, seconds: Option<u64>) {
        *self.renew_at() = seconds
            .map(Duration::from_secs)
            // A very short life leaves no room to be early.
            .filter(|life| *life > RENEW_EARLY * 2)
            .and_then(|life| Instant::now().checked_add(life - RENEW_EARLY));
    }

    /// Whether the access token is about to end. Asked before a call; the
    /// next early try after a `true` is half a minute away.
    pub(crate) fn ends_soon(&self) -> bool {
        let mut renew_at = self.renew_at();
        let due = renew_at.is_some_and(|at| at <= Instant::now());
        if due {
            *renew_at = Some(Instant::now() + RENEW_AGAIN);
        }
        due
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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::matchers::{header_regex, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::{ApiClient, ClientInfo, ServerAddress};

    fn session() -> Arc<Session> {
        let tokens = Tokens {
            access: SessionToken::new("old"),
            refresh: Some(SessionToken::new("r1")),
        };
        Arc::new(Session::new(tokens, None))
    }

    #[test]
    fn a_token_is_renewed_early_but_not_on_every_call() {
        let s = session();
        assert!(!s.ends_soon(), "unknown end");
        s.expires_in(Some(3600));
        assert!(!s.ends_soon());
        *s.renew_at() = Some(Instant::now());
        assert!(s.ends_soon());
        assert!(!s.ends_soon(), "the next try comes later");
        s.expires_in(Some(60));
        assert!(!s.ends_soon(), "too short to be early");
    }

    /// The server still takes the old token: no call has to be refused.
    #[tokio::test]
    async fn an_ending_token_is_renewed_before_the_call() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/auth/refresh"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "token": "new", "refresh_token": "r2", "expires_in": 3600,
                "user": {"id": "1", "username": "ola", "is_admin": false, "disabled": false,
                    "must_change_password": false, "ui_language": "pl", "created_at": "2026-01-01T00:00:00Z"}
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/libraries"))
            .and(header_regex("authorization", "Token=\"new\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .expect(2)
            .mount(&server)
            .await;
        let s = session();
        *s.renew_at() = Some(Instant::now());
        let address = ServerAddress::parse(&server.uri()).unwrap();
        let info = ClientInfo::new("test", "test", "test");
        let client = ApiClient::new(address, info).unwrap().with_session(s);
        client.libraries().await.unwrap();
        client.libraries().await.unwrap();
    }

    /// The early renewal could not reach the server: the call goes on with
    /// the token it has.
    #[tokio::test]
    async fn a_failed_early_renewal_does_not_stop_the_call() {
        let server = MockServer::start().await;
        Mock::given(path("/api/auth/refresh"))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/api/libraries"))
            .and(header_regex("authorization", "Token=\"old\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        let s = session();
        *s.renew_at() = Some(Instant::now());
        let address = ServerAddress::parse(&server.uri()).unwrap();
        let info = ClientInfo::new("test", "test", "test");
        let client = ApiClient::new(address, info).unwrap().with_session(s);
        client.libraries().await.unwrap();
    }
}
