//! Finding and identifying a server: which address works, whether it is a
//! LisekMovie server, which API level it speaks.

use serde::{Deserialize, Serialize};

use crate::address::{AddressError, Security, ServerAddress};
use crate::client::ApiClient;
use crate::client_info::ClientInfo;
use crate::error::ApiError;
use crate::models::{Health, Status, SystemInfo};

/// Value of `service` in `/api/health` for a LisekMovie server.
pub const SERVICE_NAME: &str = "lisek-server";

/// API level the client talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiLevel {
    /// Compatibility mode "API 0 (legacy beta)": servers without
    /// `/api/system/info` (everything up to `1.0.0-beta`). Identity is the
    /// address, the version comes from `/api/health`, features are assumed
    /// from the `1.0.0-beta` API.
    Legacy0,
    /// Server with `/api/system/info` reporting `api_version` 1 or later.
    V1,
}

/// Who a server is. Two entries with the same [`ServerIdentity::key`] are the
/// same server, even when reached through different addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerIdentity {
    /// Address the server was reached at.
    pub address: ServerAddress,
    /// Stable server id, once servers report one (`/api/system/info`).
    pub server_id: Option<String>,
    /// Display name reported by the server, if any.
    pub server_name: Option<String>,
    /// Server version, e.g. `1.0.0-beta`.
    pub version: String,
}

impl ServerIdentity {
    /// De-duplication key: the server id when known, otherwise the address.
    pub fn key(&self) -> String {
        match &self.server_id {
            Some(id) => format!("id:{id}"),
            None => format!("url:{}", self.address),
        }
    }
}

/// Everything learned about a server before signing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerProbe {
    /// Who the server is.
    pub identity: ServerIdentity,
    /// API level to use.
    pub api_level: ApiLevel,
    /// Feature flags from `/api/system/info`; empty in API 0.
    pub features: Vec<String>,
    /// From `/api/status`: setup in the web panel is not finished.
    pub setup_required: bool,
    /// From `/api/status`: the server's database is reachable.
    pub database_connected: bool,
}

impl ServerProbe {
    /// Connection protection of the address, for the UI warning.
    pub fn security(&self) -> Security {
        self.identity.address.security()
    }

    /// `true` when the server can accept logins.
    pub fn is_ready(&self) -> bool {
        !self.setup_required && self.database_connected
    }
}

/// One failed attempt while connecting to an address the user typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// Address tried.
    pub address: ServerAddress,
    /// What went wrong.
    pub error: ApiError,
}

/// Why [`connect`] found no server.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    /// The text is not a usable address.
    #[error(transparent)]
    InvalidAddress(#[from] AddressError),
    /// No candidate address led to a LisekMovie server.
    #[error("no LisekMovie server found at this address")]
    NotFound {
        /// Every address tried, in order, with its error.
        attempts: Vec<Attempt>,
    },
}

impl ConnectError {
    /// The most useful error to show: one from a server that answered (not a
    /// LisekMovie server, or an HTTP error) beats a connection failure.
    pub fn main_error(&self) -> Option<&ApiError> {
        match self {
            ConnectError::InvalidAddress(_) => None,
            ConnectError::NotFound { attempts } => attempts
                .iter()
                .map(|a| &a.error)
                .find(|e| !matches!(e, ApiError::Connect(_) | ApiError::Timeout))
                .or_else(|| attempts.first().map(|a| &a.error)),
        }
    }
}

/// Checks one address: `/api/health` (must be a LisekMovie server),
/// `/api/system/info` (optional) and `/api/status`.
pub async fn probe(address: &ServerAddress, info: &ClientInfo) -> Result<ServerProbe, ApiError> {
    let client = ApiClient::new(address.clone(), info.clone())?;
    probe_with(&client).await
}

/// Same as [`probe`], accepting only the certificate with this fingerprint
/// (after the user trusted it; see [`crate::tls`]).
pub async fn probe_pinned(
    address: &ServerAddress,
    info: &ClientInfo,
    cert_sha256: &str,
) -> Result<ServerProbe, ApiError> {
    let client = ApiClient::with_pinned_certificate(
        address.clone(),
        info.clone(),
        Some(cert_sha256.to_owned()),
    )?;
    probe_with(&client).await
}

/// Same as [`probe`], with an existing client.
pub async fn probe_with(client: &ApiClient) -> Result<ServerProbe, ApiError> {
    let health: Health = match client.health().await {
        Ok(health) => health,
        Err(ApiError::Http { status: 404, .. }) | Err(ApiError::Decode(_)) => {
            return Err(ApiError::NotLisekServer);
        }
        Err(other) => return Err(other),
    };
    if health.service != SERVICE_NAME {
        return Err(ApiError::NotLisekServer);
    }
    let system = client.system_info().await?;
    let status: Status = client.status().await?;
    Ok(build_probe(
        client.address().clone(),
        health,
        system,
        status,
    ))
}

fn build_probe(
    address: ServerAddress,
    health: Health,
    system: Option<SystemInfo>,
    status: Status,
) -> ServerProbe {
    let system = system.filter(|s| s.product.as_deref().is_none_or(|p| p == SERVICE_NAME));
    let api_level = match system.as_ref().and_then(|s| s.api_version) {
        Some(v) if v >= 1 => ApiLevel::V1,
        _ => ApiLevel::Legacy0,
    };
    let system = system.unwrap_or_default();
    ServerProbe {
        identity: ServerIdentity {
            address,
            server_id: system.server_id.filter(|id| !id.trim().is_empty()),
            server_name: system.server_name.filter(|n| !n.trim().is_empty()),
            version: system.version.unwrap_or(health.version),
        },
        api_level,
        features: system.features,
        setup_required: status.setup_required,
        database_connected: status.database_connected,
    }
}

/// Turns what the user typed into a working server: tries every candidate
/// address from [`ServerAddress::candidates`] in order and returns the first
/// LisekMovie server found.
///
/// An `https` candidate that fails the TLS or certificate check is **not**
/// replaced by `http`: connecting stops there and the error is returned, so
/// the UI can explain it or ask the user to trust the certificate. Falling
/// back to plain `http` only happens when `https` could not connect at all.
pub async fn connect(input: &str, info: &ClientInfo) -> Result<ServerProbe, ConnectError> {
    let candidates = ServerAddress::candidates(input)?;
    let mut attempts = Vec::new();
    for address in candidates {
        match probe(&address, info).await {
            Ok(probe) => return Ok(probe),
            Err(error) => {
                let stop = matches!(error, ApiError::Tls(_) | ApiError::Certificate(_));
                attempts.push(Attempt { address, error });
                if stop {
                    break;
                }
            }
        }
    }
    Err(ConnectError::NotFound { attempts })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health() -> Health {
        Health {
            status: "ok".into(),
            service: SERVICE_NAME.into(),
            version: "1.0.0-beta".into(),
        }
    }

    fn status() -> Status {
        Status {
            setup_required: false,
            database_connected: true,
        }
    }

    #[test]
    fn legacy_server_uses_address_identity() {
        let address = ServerAddress::parse("http://192.168.1.2:8096").unwrap();
        let p = build_probe(address, health(), None, status());
        assert_eq!(p.api_level, ApiLevel::Legacy0);
        assert_eq!(p.identity.key(), "url:http://192.168.1.2:8096");
        assert_eq!(p.identity.version, "1.0.0-beta");
        assert!(p.is_ready());
    }

    #[test]
    fn system_info_gives_stable_identity() {
        let address = ServerAddress::parse("https://a.example.com").unwrap();
        let info = SystemInfo {
            server_id: Some("abc".into()),
            server_name: Some("Dom".into()),
            product: Some(SERVICE_NAME.into()),
            version: Some("1.1.0".into()),
            api_version: Some(1),
            features: vec!["hls".into()],
        };
        let p = build_probe(address, health(), Some(info), status());
        assert_eq!(p.api_level, ApiLevel::V1);
        assert_eq!(p.identity.key(), "id:abc");
        assert_eq!(p.identity.version, "1.1.0");
    }

    #[test]
    fn foreign_system_info_is_ignored() {
        let address = ServerAddress::parse("https://a.example.com").unwrap();
        let info = SystemInfo {
            server_id: Some("x".into()),
            product: Some("something-else".into()),
            api_version: Some(3),
            ..SystemInfo::default()
        };
        let p = build_probe(address, health(), Some(info), status());
        assert_eq!(p.api_level, ApiLevel::Legacy0);
        assert_eq!(p.identity.server_id, None);
    }

    #[test]
    fn main_error_prefers_server_answers() {
        let a = ServerAddress::parse("https://h").unwrap();
        let b = ServerAddress::parse("http://h").unwrap();
        let e = ConnectError::NotFound {
            attempts: vec![
                Attempt {
                    address: a,
                    error: ApiError::Connect("refused".into()),
                },
                Attempt {
                    address: b,
                    error: ApiError::NotLisekServer,
                },
            ],
        };
        assert_eq!(e.main_error(), Some(&ApiError::NotLisekServer));
    }
}
