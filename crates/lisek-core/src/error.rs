//! Errors returned by the API client.
//!
//! The server has no single error envelope: most handlers answer
//! `{"error_code": "...", "message": "..."}`, some only a status code, streams
//! plain text. The client therefore maps the **status first** and the
//! `error_code` second, and never requires a body (docs/SERVER_API.md §3).

use std::time::Duration;

use serde::Deserialize;

use crate::address::AddressError;
use crate::tls::CertificateIssue;

/// Any failure of an API call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ApiError {
    /// The address could not be parsed.
    #[error(transparent)]
    Address(#[from] AddressError),
    /// The server could not be reached (DNS, connection refused, network down).
    #[error("cannot reach the server: {0}")]
    Connect(String),
    /// The server did not answer in time.
    #[error("the server did not answer in time")]
    Timeout,
    /// The TLS handshake failed (untrusted or changed certificate, wrong host).
    #[error("secure connection failed: {0}")]
    Tls(String),
    /// The certificate is not trusted or not the pinned one; the user can decide.
    #[error("{}", match .0 {
        CertificateIssue::Untrusted { .. } => "the server's certificate is not trusted by this system",
        CertificateIssue::Changed { .. } => "the server's certificate has changed",
    })]
    Certificate(CertificateIssue),
    /// The server answered with an error status.
    #[error("server error {status}{}", code.as_deref().map(|c| format!(" ({c})")).unwrap_or_default())]
    Http {
        /// HTTP status code.
        status: u16,
        /// `error_code` from the JSON body, if any.
        code: Option<String>,
        /// `message` from the JSON body, if any. Server text, not localized.
        message: Option<String>,
        /// `Retry-After` header, for `429`.
        retry_after: Option<Duration>,
    },
    /// The answer was not what the API describes.
    #[error("unexpected answer from the server: {0}")]
    Decode(String),
    /// Something answered, but it is not a LisekMovie server.
    #[error("this address is not a LisekMovie server")]
    NotLisekServer,
    /// The call needs a session and the client has none.
    #[error("not signed in")]
    NotSignedIn,
    /// The HTTP client could not be built (TLS set-up).
    #[error("cannot set up the connection: {0}")]
    Setup(String),
}

/// What the UI should do about an error. Stable across server versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Wrong user name or password, or the account is disabled.
    InvalidCredentials,
    /// The session expired or was revoked: show the login screen again.
    SessionExpired,
    /// The account must change its temporary password first.
    PasswordChangeRequired,
    /// The account may not do this.
    Forbidden,
    /// An administrator blocked this device (server API 1).
    DeviceBlocked,
    /// This app version is below the server's minimum (server API 1, `426`).
    UpdateRequired,
    /// Too many attempts; see [`ApiError::retry_after`].
    RateLimited,
    /// The server is not set up yet or its database is down.
    ServerNotReady,
    /// The server is busy: all its transcoding slots are taken
    /// (`503 transcode_capacity_reached`). Trying later or the original
    /// quality helps.
    ServerBusy,
    /// The administrator's limits do not let the server convert this file
    /// (`403 transcode_limit_exceeded`). The original quality may still play.
    TranscodeLimit,
    /// The item or endpoint does not exist.
    NotFound,
    /// The item is known, but its file is missing on the server.
    FileUnavailable,
    /// The request was rejected as invalid.
    BadRequest,
    /// The server failed.
    ServerFailure,
    /// Network, timeout or TLS problem.
    Connection,
    /// Self-signed or otherwise untrusted certificate: ask the user.
    CertificateUntrusted,
    /// The pinned certificate was replaced: warn the user.
    CertificateChanged,
    /// Not a LisekMovie server or an unexpected answer.
    Incompatible,
    /// No session, bad address or local set-up problem.
    Client,
}

impl ApiError {
    /// Classifies the error for the UI.
    pub fn kind(&self) -> ErrorKind {
        match self {
            ApiError::Http { status, code, .. } => classify(*status, code.as_deref()),
            ApiError::Connect(_) | ApiError::Timeout | ApiError::Tls(_) => ErrorKind::Connection,
            ApiError::Certificate(CertificateIssue::Untrusted { .. }) => {
                ErrorKind::CertificateUntrusted
            }
            ApiError::Certificate(CertificateIssue::Changed { .. }) => {
                ErrorKind::CertificateChanged
            }
            ApiError::Decode(_) | ApiError::NotLisekServer => ErrorKind::Incompatible,
            ApiError::Address(_) | ApiError::NotSignedIn | ApiError::Setup(_) => ErrorKind::Client,
        }
    }

    /// What went wrong on the way to the server, for a [`ErrorKind::Connection`]
    /// error; `None` for every other kind.
    pub fn connection_problem(&self) -> Option<ConnectionProblem> {
        match self {
            ApiError::Timeout => Some(ConnectionProblem::NoAnswer),
            ApiError::Tls(_) => Some(ConnectionProblem::Secure),
            ApiError::Connect(text) => Some(ConnectionProblem::from_text(text)),
            _ => None,
        }
    }

    /// Whether trying the same call again later may work: network trouble,
    /// a restarting or busy server. Not for answers that will not change
    /// (wrong password, not found, blocked device).
    pub fn is_temporary(&self) -> bool {
        matches!(
            self.kind(),
            ErrorKind::Connection
                | ErrorKind::ServerNotReady
                | ErrorKind::ServerFailure
                | ErrorKind::ServerBusy
                | ErrorKind::RateLimited
        )
    }

    /// HTTP status, if the server answered.
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// How long to wait before retrying, if the server said so.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            ApiError::Http { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// Builds an [`ApiError::Http`] from a status, headers and body.
    pub(crate) fn from_response(status: u16, retry_after: Option<&str>, body: &[u8]) -> Self {
        #[derive(Deserialize)]
        struct Body {
            error_code: Option<String>,
            message: Option<String>,
        }
        let parsed = serde_json::from_slice::<Body>(body).ok();
        ApiError::Http {
            status,
            code: parsed.as_ref().and_then(|b| b.error_code.clone()),
            message: parsed.and_then(|b| b.message),
            retry_after: retry_after
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs),
        }
    }

    pub(crate) fn from_reqwest(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            return ApiError::Timeout;
        }
        if error.is_decode() {
            return ApiError::Decode(error.to_string());
        }
        let chain = error_chain(error);
        if is_tls_error(error) {
            ApiError::Tls(chain)
        } else if error.is_connect() || error.is_request() {
            ApiError::Connect(chain)
        } else {
            ApiError::Decode(chain)
        }
    }
}

/// Why the server could not be reached, told apart so the user knows where
/// to look: the own network, the VPN, or the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConnectionProblem {
    /// This device has no network (cable out, Wi-Fi off).
    NoNetwork,
    /// The server's name cannot be found (DNS), often no internet or a typo.
    NameNotFound,
    /// The computer answered but nothing listens on the port: the
    /// LisekMovie server is stopped or restarting.
    Refused,
    /// Nothing answers at the address: the server computer is off, or it
    /// is only reachable through a VPN (WireGuard) that is not connected.
    NoAnswer,
    /// The secure connection (TLS) failed.
    Secure,
}

impl ConnectionProblem {
    /// Reads the operating system's error text (Linux, macOS, Windows).
    fn from_text(text: &str) -> Self {
        let text = text.to_ascii_lowercase();
        let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
        if has(&[
            "network is unreachable",
            "network unreachable",
            "os error 10051",
            "os error 101)",
        ]) {
            ConnectionProblem::NoNetwork
        } else if has(&[
            "dns error",
            "failed to lookup",
            "name or service not known",
            "no such host",
            "nodename nor servname",
            "temporary failure in name resolution",
            "os error 11001",
        ]) {
            ConnectionProblem::NameNotFound
        } else if has(&[
            "connection refused",
            "actively refused",
            "os error 10061",
            "os error 111)",
            "os error 61)",
        ]) {
            ConnectionProblem::Refused
        } else {
            ConnectionProblem::NoAnswer
        }
    }
}

fn classify(status: u16, code: Option<&str>) -> ErrorKind {
    match (status, code) {
        (401, Some("invalid_credentials")) => ErrorKind::InvalidCredentials,
        (401, _) => ErrorKind::SessionExpired,
        (403, Some("password_change_required")) => ErrorKind::PasswordChangeRequired,
        (403, Some("device_blocked")) => ErrorKind::DeviceBlocked,
        (426, _) | (_, Some("client_update_required")) => ErrorKind::UpdateRequired,
        (_, Some("transcode_capacity_reached")) => ErrorKind::ServerBusy,
        (_, Some("transcode_limit_exceeded")) => ErrorKind::TranscodeLimit,
        (403, _) => ErrorKind::Forbidden,
        (404, Some("media_file_unavailable")) => ErrorKind::FileUnavailable,
        (404, _) => ErrorKind::NotFound,
        (429, _) => ErrorKind::RateLimited,
        (503, _) | (_, Some("server_not_ready")) => ErrorKind::ServerNotReady,
        (500..=599, _) => ErrorKind::ServerFailure,
        (400..=499, _) => ErrorKind::BadRequest,
        _ => ErrorKind::Incompatible,
    }
}

fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

fn is_tls_error(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut source = Some(error);
    while let Some(cause) = source {
        if cause.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        source = cause.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_transcoder_is_not_a_server_failure() {
        let e = ApiError::from_response(
            503,
            None,
            br#"{"error_code":"transcode_capacity_reached","message":"busy"}"#,
        );
        assert_eq!(e.kind(), ErrorKind::ServerBusy);
        assert!(e.is_temporary());
        assert!(!ApiError::from_response(404, None, b"").is_temporary());
    }

    #[test]
    fn connection_problems_are_told_apart() {
        let problem = |text: &str| ApiError::Connect(text.into()).connection_problem();
        assert_eq!(
            problem(
                "error sending request: client error (Connect): tcp connect error: Connection refused (os error 111)"
            ),
            Some(ConnectionProblem::Refused)
        );
        assert_eq!(
            problem(
                "tcp connect error: No connection could be made because the target machine actively refused it. (os error 10061)"
            ),
            Some(ConnectionProblem::Refused)
        );
        assert_eq!(
            problem("dns error: failed to lookup address information: Name or service not known"),
            Some(ConnectionProblem::NameNotFound)
        );
        assert_eq!(
            problem("tcp connect error: Network is unreachable (os error 101)"),
            Some(ConnectionProblem::NoNetwork)
        );
        assert_eq!(
            problem("tcp connect error: No route to host (os error 113)"),
            Some(ConnectionProblem::NoAnswer)
        );
        assert_eq!(
            ApiError::Timeout.connection_problem(),
            Some(ConnectionProblem::NoAnswer)
        );
        assert_eq!(ApiError::NotSignedIn.connection_problem(), None);
    }

    #[test]
    fn json_error_body() {
        let e = ApiError::from_response(
            401,
            None,
            br#"{"error_code":"invalid_credentials","message":"nope"}"#,
        );
        assert_eq!(e.kind(), ErrorKind::InvalidCredentials);
        assert_eq!(e.status(), Some(401));
    }

    #[test]
    fn status_without_body() {
        assert_eq!(
            ApiError::from_response(401, None, b"").kind(),
            ErrorKind::SessionExpired
        );
        assert_eq!(
            ApiError::from_response(404, None, b"<html>").kind(),
            ErrorKind::NotFound
        );
        assert_eq!(
            ApiError::from_response(502, None, b"Bad Gateway").kind(),
            ErrorKind::ServerFailure
        );
    }

    #[test]
    fn password_change_and_rate_limit() {
        let e = ApiError::from_response(403, None, br#"{"error_code":"password_change_required"}"#);
        assert_eq!(e.kind(), ErrorKind::PasswordChangeRequired);
        let e = ApiError::from_response(
            429,
            Some("17"),
            br#"{"error_code":"too_many_attempts","message":"wait"}"#,
        );
        assert_eq!(e.kind(), ErrorKind::RateLimited);
        assert_eq!(e.retry_after(), Some(Duration::from_secs(17)));
        let e = ApiError::from_response(404, None, br#"{"error_code":"media_file_unavailable"}"#);
        assert_eq!(e.kind(), ErrorKind::FileUnavailable);
    }

    #[test]
    fn server_api_1_codes() {
        let e = ApiError::from_response(403, None, br#"{"error_code":"device_blocked"}"#);
        assert_eq!(e.kind(), ErrorKind::DeviceBlocked);
        let e = ApiError::from_response(426, None, br#"{"error_code":"client_update_required"}"#);
        assert_eq!(e.kind(), ErrorKind::UpdateRequired);
        let e = ApiError::from_response(401, None, br#"{"error_code":"refresh_token_reused"}"#);
        assert_eq!(e.kind(), ErrorKind::SessionExpired);
    }

    #[test]
    fn a_conversion_limit_is_not_a_missing_permission() {
        let e = ApiError::from_response(403, None, br#"{"error_code":"transcode_limit_exceeded"}"#);
        assert_eq!(e.kind(), ErrorKind::TranscodeLimit);
        assert!(!e.is_temporary());
    }

    #[test]
    fn server_not_ready() {
        let e = ApiError::from_response(503, None, br#"{"error_code":"server_not_ready"}"#);
        assert_eq!(e.kind(), ErrorKind::ServerNotReady);
    }
}
