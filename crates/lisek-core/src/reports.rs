//! Bug reports sent to the server (`POST /api/reports`, feature
//! `bug_reports`; see `proposals/BUG_REPORTS.md`).
//!
//! The report goes as `multipart/form-data`: a JSON part `report` and an
//! optional picture `screenshot`. Logs are cleaned of tokens and passwords
//! with [`redact_log`] before they leave the device.

use serde::{Deserialize, Serialize};

/// Feature flag in `/api/client/hello`.
pub const FEATURE: &str = "bug_reports";
/// Longest description the server takes (characters).
pub const MAX_DESCRIPTION: usize = 5000;
/// Longest log sent (bytes); the end is kept.
pub const MAX_LOG_BYTES: usize = 256 * 1024;
/// Largest picture the server takes.
pub const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;

/// What the problem is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportCategory {
    Playback,
    Ui,
    Account,
    Downloads,
    #[default]
    Other,
}

impl ReportCategory {
    pub const ALL: [ReportCategory; 5] = [
        ReportCategory::Playback,
        ReportCategory::Ui,
        ReportCategory::Account,
        ReportCategory::Downloads,
        ReportCategory::Other,
    ];

    /// The value sent to the server.
    pub fn code(self) -> &'static str {
        match self {
            ReportCategory::Playback => "playback",
            ReportCategory::Ui => "ui",
            ReportCategory::Account => "account",
            ReportCategory::Downloads => "downloads",
            ReportCategory::Other => "other",
        }
    }
}

/// The JSON part of a report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BugReport {
    pub description: String,
    pub category: ReportCategory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

/// A picture added to a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    pub bytes: Vec<u8>,
    /// `image/png`, `image/jpeg` or `image/webp`.
    pub content_type: String,
}

/// The server's answer to a new report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ReportCreated {
    pub id: String,
    pub created_at: Option<String>,
}

/// The image type of `bytes` from its signature (the types the server takes).
pub fn screenshot_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Removes secrets from a log: `Bearer …` and `Basic …` values, and the
/// values after `token`, `password`, `secret`, `api_key`, `ticket`,
/// `authorization` and `cookie` (in `key=value`, `key: value` and JSON
/// `"key":"value"` forms). Keeps the last [`MAX_LOG_BYTES`] bytes.
pub fn redact_log(log: &str) -> String {
    let tail = keep_tail(log, MAX_LOG_BYTES);
    tail.lines().map(redact_line).collect::<Vec<_>>().join("\n")
}

fn keep_tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    // Start at a whole line.
    match text[start..].find('\n') {
        Some(newline) => &text[start + newline + 1..],
        None => &text[start..],
    }
}

const SECRET_KEYS: [&str; 10] = [
    "access_token",
    "refresh_token",
    "token",
    "password",
    "passwd",
    "secret",
    "api_key",
    "ticket",
    "authorization",
    "cookie",
];

fn redact_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        // `Bearer xyz` / `Basic xyz`.
        if let Some(scheme) = ["bearer ", "basic "]
            .into_iter()
            .find(|s| lower[i..].starts_with(s) && word_start(bytes, i))
        {
            out.push_str(&line[i..i + scheme.len()]);
            i += scheme.len();
            let end = value_end(bytes, i);
            if end > i {
                out.push_str("[redacted]");
            }
            i = end;
            continue;
        }
        if let Some(key) = SECRET_KEYS
            .into_iter()
            .find(|k| lower[i..].starts_with(k) && word_start(bytes, i))
        {
            let mut j = i + key.len();
            // A longer name (`token_type`, `tokenizer`) is not a secret.
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > i + key.len() {
                out.push_str(&line[i..j]);
                i = j;
                continue;
            }
            let mut k = j;
            if k < bytes.len() && bytes[k] == b'"' {
                k += 1;
            }
            while k < bytes.len() && bytes[k] == b' ' {
                k += 1;
            }
            if k < bytes.len() && (bytes[k] == b'=' || bytes[k] == b':') {
                k += 1;
                while k < bytes.len() && bytes[k] == b' ' {
                    k += 1;
                }
                if ["bearer ", "basic "]
                    .iter()
                    .any(|s| lower[k..].starts_with(s))
                {
                    // `Authorization: Bearer …`: the scheme branch hides the value.
                    out.push_str(&line[i..k]);
                    i = k;
                    continue;
                }
                let quoted = k < bytes.len() && bytes[k] == b'"';
                if quoted {
                    k += 1;
                }
                out.push_str(&line[i..k]);
                let end = if quoted {
                    line[k..].find('"').map_or(line.len(), |q| k + q)
                } else {
                    value_end(bytes, k)
                };
                if end > k {
                    out.push_str("[redacted]");
                }
                i = end;
                continue;
            }
            out.push_str(&line[i..j]);
            i = j;
            continue;
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn word_start(bytes: &[u8], i: usize) -> bool {
    // `_` counts as a boundary: `session_token=…` is hidden too.
    i == 0 || !bytes[i - 1].is_ascii_alphanumeric()
}

/// End of an unquoted value: up to a space, `&`, `,`, `;`, quote or bracket.
fn value_end(bytes: &[u8], from: usize) -> usize {
    let mut end = from;
    while end < bytes.len()
        && !matches!(
            bytes[end],
            b' ' | b'&' | b',' | b';' | b'"' | b'\'' | b')' | b'}' | b']'
        )
    {
        end += 1;
    }
    end
}

/// The `multipart/form-data` body of a report: (content type, bytes).
pub(crate) fn multipart_body(
    report: &BugReport,
    screenshot: Option<&Screenshot>,
) -> Result<(String, Vec<u8>), serde_json::Error> {
    let boundary = format!("lisek-report-{:016x}", boundary_seed());
    let json = serde_json::to_vec(report)?;
    let mut body = Vec::with_capacity(json.len() + screenshot.map_or(0, |s| s.bytes.len()) + 512);
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"report\"\r\nContent-Type: application/json\r\n\r\n",
    );
    body.extend_from_slice(&json);
    body.extend_from_slice(b"\r\n");
    if let Some(shot) = screenshot {
        let extension = match shot.content_type.as_str() {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => "png",
        };
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"screenshot\"; filename=\"screenshot.{extension}\"\r\nContent-Type: {}\r\n\r\n",
                shot.content_type
            )
            .as_bytes(),
        );
        body.extend_from_slice(&shot.bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

fn boundary_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ (u64::from(std::process::id()) << 32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_removed() {
        let log = "GET /api/x?ticket=abc123&w=500 Authorization: Bearer eyJhbGciOi.x.y\n\
                   {\"token\":\"t0k3n\",\"token_type\":\"bearer\",\"user\":\"ola\"}\n\
                   password=hunter2 api_key: k-1, cookie=sid=1; other=2";
        let clean = redact_log(log);
        for secret in ["abc123", "eyJhbGciOi", "t0k3n", "hunter2", "k-1", "sid=1"] {
            assert!(!clean.contains(secret), "{secret} left in: {clean}");
        }
        assert!(clean.contains("w=500"));
        assert!(clean.contains("\"user\":\"ola\""));
        assert!(clean.contains("token_type"));
        assert!(!redact_log("session_token=s3cr3t").contains("s3cr3t"));
        assert!(clean.contains("Bearer [redacted]"));
    }

    #[test]
    fn ordinary_words_stay() {
        let line = "player: tokenizer ready, passwordless mode off, 3 tickets";
        assert_eq!(redact_log(line), line);
    }

    #[test]
    fn long_logs_keep_whole_lines_from_the_end() {
        let line = "x".repeat(99);
        let log = vec![line.as_str(); 5000].join("\n");
        let clean = redact_log(&log);
        assert!(clean.len() <= MAX_LOG_BYTES);
        assert!(clean.lines().all(|l| l.len() == 99));
    }

    #[test]
    fn multipart_has_both_parts() {
        let report = BugReport {
            description: "Czarny ekran".into(),
            category: ReportCategory::Playback,
            ..Default::default()
        };
        let shot = Screenshot {
            bytes: b"\x89PNG\r\n\x1a\nrest".to_vec(),
            content_type: "image/png".into(),
        };
        let (content_type, body) = multipart_body(&report, Some(&shot)).unwrap();
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.contains("name=\"report\""));
        assert!(text.contains("\"category\":\"playback\""));
        assert!(text.contains("name=\"screenshot\"; filename=\"screenshot.png\""));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
        assert_eq!(screenshot_type(&shot.bytes), Some("image/png"));
    }
}
