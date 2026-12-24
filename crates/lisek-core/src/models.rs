//! Data types the server sends and receives (subset used by the clients).
//!
//! Unknown fields are ignored everywhere, so newer servers stay compatible.

use std::fmt;

use serde::{Deserialize, Serialize};

/// `GET /api/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    /// `"ok"` when the server is alive.
    pub status: String,
    /// `"lisek-server"` for a LisekMovie server.
    pub service: String,
    /// Server version, e.g. `1.0.0-beta`.
    pub version: String,
}

/// `GET /api/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The first-run setup has not been completed in the web panel.
    pub setup_required: bool,
    /// The server can reach its database.
    pub database_connected: bool,
}

/// `GET /api/system/info`, proposed in `proposals/SERVER_TODO.md` (P1-1) and
/// not served by `1.0.0-beta`. Every field is optional so a partial
/// implementation is still usable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemInfo {
    /// Stable id of the server installation.
    pub server_id: Option<String>,
    /// Admin-chosen display name.
    pub server_name: Option<String>,
    /// `"lisek-server"`.
    pub product: Option<String>,
    /// Server version.
    pub version: Option<String>,
    /// API level, bumped on breaking changes.
    pub api_version: Option<u32>,
    /// Feature flags.
    pub features: Vec<String>,
}

/// A user account (`User` in the server's OpenAPI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// Account id (UUID).
    pub id: String,
    /// Login name.
    pub username: String,
    /// E-mail, if set.
    #[serde(default)]
    pub email: Option<String>,
    /// Administrator account.
    pub is_admin: bool,
    /// Disabled accounts cannot log in.
    pub disabled: bool,
    /// The account must set a new password before anything else works.
    pub must_change_password: bool,
    /// Interface language chosen for the account, e.g. `pl`.
    pub ui_language: String,
    /// Creation time, RFC 3339.
    pub created_at: String,
}

/// `GET /api/auth/me`: the signed-in account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    /// The account.
    #[serde(flatten)]
    pub user: User,
    /// `/api/users/{id}/avatar?v=…`, or `None` without an avatar.
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// Server default language for metadata.
    pub server_language: String,
}

/// `POST /api/users/me/avatar` answer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AvatarResponse {
    /// `None` after the avatar was removed.
    pub avatar_url: Option<String>,
}

/// An opaque session token. `Debug` and `Display` never show the value, so it
/// cannot end up in logs by accident; use [`SessionToken::expose`] to send it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionToken(String);

impl SessionToken {
    /// Wraps a token read from secure storage.
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The raw token, for the `Authorization` header or secure storage only.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

/// `POST /api/auth/login` and `POST /api/auth/password` answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginResponse {
    /// New access token. Lives an hour when there is a `refresh_token`,
    /// otherwise (older servers, password changes) 30 days.
    pub token: SessionToken,
    /// The account.
    pub user: User,
    /// Renews `token`; works once (`POST /api/auth/refresh`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<SessionToken>,
    /// Seconds `token` lives, when it can be renewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u64>,
}

/// `GET /api/client/hello` (server API 1). Every field is optional so a
/// newer or partial server still decodes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientHello {
    /// Always `lisek-server`.
    pub product: Option<String>,
    /// Stable id of the server installation.
    pub server_id: Option<String>,
    /// Admin-chosen display name.
    pub server_name: Option<String>,
    /// Server version.
    pub version: Option<String>,
    /// API level, bumped on breaking changes.
    pub api_version: Option<u32>,
    /// Feature flags (`device_code`, `refresh_tokens`, …).
    pub features: Vec<String>,
    /// Widths of picture copies (`?w=`), with the `image_variants` feature.
    pub image_variants: Vec<u32>,
    /// How the server judges this app's version.
    pub client: HelloVerdict,
}

impl ClientHello {
    /// The server offers sign-in with a code (`/link`).
    pub fn has_device_code(&self) -> bool {
        self.features.iter().any(|f| f == "device_code")
    }
}

/// This app's version against the administrator's policy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HelloVerdict {
    /// `ok`, `update_recommended`, `update_required` or `unknown`.
    pub status: Option<String>,
    /// Lowest supported version, if the administrator set one.
    pub min_version: Option<String>,
    /// Recommended version, if set.
    pub recommended_version: Option<String>,
    /// Where to get the update (https).
    pub update_url: Option<String>,
    /// The administrator's message, if any.
    pub message: Option<String>,
}

/// `POST /api/auth/device/start`: what to show while waiting.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeStart {
    /// Secret the app polls with; never shown.
    pub device_code: String,
    /// What the user types, e.g. `ACDE-FGHJ`.
    pub user_code: String,
    /// The approval page (`{server}/link`).
    pub verification_uri: String,
    /// The approval page with the code filled in (for a QR code).
    pub verification_uri_complete: String,
    /// Seconds until the code expires.
    pub expires_in: u64,
    /// Seconds between polls.
    pub interval: u64,
}

impl fmt::Debug for DeviceCodeStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCodeStart")
            .field("user_code", &self.user_code)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

/// One poll of a device code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePoll {
    /// Not decided yet: poll again after `interval`.
    Pending,
    /// Polled too fast: wait 5 s longer from now on.
    SlowDown,
    /// The user refused.
    Denied,
    /// The code expired or was used: start again.
    Expired,
    /// Approved: signed in.
    Approved(Box<LoginResponse>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_redacted_in_debug() {
        let t = SessionToken::new("secret-value");
        assert!(!format!("{t:?}").contains("secret"));
        assert_eq!(t.expose(), "secret-value");
    }

    #[test]
    fn me_flattens_user_and_ignores_unknown_fields() {
        let json = r#"{"id":"u1","username":"a","email":null,"is_admin":false,
            "disabled":false,"must_change_password":false,"ui_language":"pl",
            "created_at":"2026-01-01T00:00:00Z","server_language":"pl","new_field":1}"#;
        let me: Me = serde_json::from_str(json).unwrap();
        assert_eq!(me.user.username, "a");
        assert_eq!(me.avatar_url, None);
    }
}
