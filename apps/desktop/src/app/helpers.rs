//! Error texts and small helpers.

use std::time::{Duration, Instant};

use iced::widget::{container, text};
use iced::{Element, Length, Padding, window};

use lisek_core::{ApiError, ConnectError, ConnectionProblem, ErrorKind};
use lisek_ui::style;
use lisek_ui::theme::tokens::{space as gap, text as font};

use super::Message;
use crate::i18n::{Lang, tr};

/// Error message box.
pub(super) fn error_box<'a>(message: String) -> Element<'a, Message> {
    container(text(message).size(font::SM))
        .padding(Padding::from([gap::S2, gap::S3]))
        .width(Length::Fill)
        .style(style::container_error)
        .into()
}

/// `45 s`, or whole minutes (rounded up) from 90 seconds on: `15 min`.
fn wait_text(seconds: u64) -> String {
    if seconds < 90 {
        format!("{} s", seconds.max(1))
    } else {
        format!("{} min", seconds.div_ceil(60))
    }
}

/// When the next try is allowed after too many attempts (429); `None` for
/// other errors.
pub(super) fn locked_until(error: &ApiError) -> Option<Instant> {
    (error.kind() == ErrorKind::RateLimited)
        .then(|| Instant::now() + error.retry_after().unwrap_or(Duration::from_secs(60)))
}

/// `Too many attempts. Try again in 14:37.`, or `None` once the wait is over.
pub(super) fn lock_text(lang: Lang, until: Option<Instant>) -> Option<String> {
    let left = until?.saturating_duration_since(Instant::now());
    (!left.is_zero()).then(|| {
        let left = countdown(left.as_millis().div_ceil(1000));
        format!("{} {left}.", tr(lang, "error.rate_limited"))
    })
}

/// `45 s`, or minutes and seconds: `14:37`.
fn countdown(seconds: u128) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

/// What to tell the user when an update could not be prepared.
pub(crate) fn update_error(lang: Lang, error: &crate::updater::PrepareError) -> String {
    use crate::updater::PrepareError;
    use lisek_core::updates::SignatureError;
    let key = match error {
        PrepareError::Other(text) => return text.clone(),
        PrepareError::Signature(SignatureError::NoKeys | SignatureError::BadKey) => {
            "update.no_keys"
        }
        PrepareError::Signature(SignatureError::Missing) => "update.unsigned",
        PrepareError::Signature(SignatureError::Invalid) => "update.bad_signature",
    };
    tr(lang, key).to_owned()
}

/// User-facing text for an API error.
pub(crate) fn api_error_text(lang: Lang, error: &ApiError) -> String {
    let key = match error.kind() {
        ErrorKind::InvalidCredentials => "error.invalid_credentials",
        ErrorKind::SessionExpired => "auth.session_expired",
        ErrorKind::PasswordChangeRequired => "auth.change_password_required",
        ErrorKind::Forbidden => "error.forbidden",
        ErrorKind::DeviceBlocked => "error.device_blocked",
        ErrorKind::UpdateRequired => "error.update_required",
        ErrorKind::RateLimited => {
            let wait = error.retry_after().map(|d| d.as_secs()).unwrap_or(60);
            return format!("{} {}.", tr(lang, "error.rate_limited"), wait_text(wait));
        }
        ErrorKind::ServerNotReady => "servers.not_ready",
        ErrorKind::NotFound => "error.not_found",
        ErrorKind::FileUnavailable => "error.file_unavailable",
        ErrorKind::BadRequest => "error.bad_request",
        ErrorKind::ServerFailure => "error.server_failure",
        ErrorKind::ServerBusy => "error.server_busy",
        ErrorKind::TranscodeLimit => "error.transcode_limit",
        ErrorKind::Connection => match error.connection_problem() {
            Some(ConnectionProblem::NoNetwork) => "error.no_network",
            Some(ConnectionProblem::NameNotFound) => "error.name_not_found",
            Some(ConnectionProblem::Refused) => "error.server_stopped",
            Some(ConnectionProblem::NoAnswer) => "error.no_answer",
            _ => "error.connection",
        },
        ErrorKind::CertificateUntrusted => "security.cert_untrusted_title",
        ErrorKind::CertificateChanged => "security.cert_changed_title",
        ErrorKind::Incompatible => "error.not_lisek",
        _ => "error.generic",
    };
    let detail = match error {
        ApiError::Connect(d) | ApiError::Tls(d) => Some(d.clone()),
        ApiError::Http {
            message: Some(m), ..
        } if error.kind() == ErrorKind::BadRequest => Some(m.clone()),
        _ => None,
    };
    match detail {
        Some(d) => format!("{}\n{d}", tr(lang, key)),
        None => tr(lang, key).to_owned(),
    }
}

pub(super) fn connect_error_text(lang: Lang, error: &ConnectError) -> String {
    match error {
        ConnectError::InvalidAddress(e) => format!("{} {e}", tr(lang, "servers.invalid_address")),
        _ => match error.main_error() {
            Some(ApiError::NotLisekServer) => tr(lang, "error.not_lisek").to_owned(),
            Some(e) => api_error_text(lang, e),
            None => tr(lang, "error.connection").to_owned(),
        },
    }
}

/// Waits without blocking an executor thread.
pub(crate) async fn sleep(delay: Duration) {
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let _ = tx.send(());
    });
    let _ = rx.await;
}

/// Writes a window screenshot as PNG; failures are logged, not fatal.
pub(super) fn save_png(path: &std::path::Path, shot: &window::Screenshot) {
    let result = image::RgbaImage::from_raw(shot.size.width, shot.size.height, shot.rgba.to_vec())
        .ok_or_else(|| "screenshot buffer has an unexpected size".to_owned())
        .and_then(|img| img.save(path).map_err(|e| e.to_string()));
    match result {
        Ok(()) => tracing::info!(path = %path.display(), "screenshot saved"),
        Err(error) => tracing::error!(%error, "cannot save screenshot"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_are_short_and_readable() {
        assert_eq!(countdown(45), "45 s");
        assert_eq!(countdown(60), "1:00");
        assert_eq!(countdown(877), "14:37");
        assert_eq!(wait_text(45), "45 s");
        assert_eq!(wait_text(877), "15 min");
    }

    #[test]
    fn the_lock_ends_by_itself() {
        let now = Instant::now();
        assert!(lock_text(Lang::En, None).is_none());
        assert!(lock_text(Lang::En, Some(now)).is_none());
        let text = lock_text(Lang::En, Some(now + Duration::from_secs(877))).unwrap();
        assert!(text.contains("14:3"), "{text}");
    }
}
