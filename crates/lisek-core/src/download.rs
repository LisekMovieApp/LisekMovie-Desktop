//! Offline downloads of an item's original file (`POST
//! /api/media/{id}/download-ticket`, then `GET` the ticket URL with HTTP
//! Range so a broken download goes on where it stopped).

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::{Deserialize, Serialize};

use crate::client::ApiClient;
use crate::error::ApiError;

/// `POST /api/media/{id}/download-ticket` (`DownloadTicketResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadTicket {
    /// Server-relative (or absolute) URL of the file; carries the ticket,
    /// so it is a credential: do not log it.
    pub url: String,
    pub file_name: String,
    pub size_bytes: u64,
    /// Seconds the URL keeps working.
    pub expires_in: u64,
}

/// How a call to [`ApiClient::download_to`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadEnd {
    /// The whole file is in the part file.
    Complete,
    /// Stopped because the cancel flag was set; the part file is kept.
    Stopped,
}

/// Largest chunk written between two progress callbacks.
const PROGRESS_EVERY: u64 = 512 * 1024;

impl ApiClient {
    /// `POST /api/media/{id}/download-ticket`: a URL for the original file.
    /// `403 downloads_disabled` when the server or account does not allow it.
    pub async fn download_ticket(&self, item_id: &str) -> Result<DownloadTicket, ApiError> {
        let path = format!(
            "api/media/{}/download-ticket",
            url::form_urlencoded::byte_serialize(item_id.as_bytes()).collect::<String>()
        );
        self.post_json_empty(&path).await
    }

    /// Downloads the ticket's file into `part`, appending to what is already
    /// there (HTTP Range). If the server ignores the range, the file starts
    /// over. `progress(done, total)` is called as data arrives; setting
    /// `cancel` stops the download and keeps the part file.
    pub async fn download_to(
        &self,
        ticket: &DownloadTicket,
        part: &Path,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64, u64) + Send,
    ) -> Result<DownloadEnd, ApiError> {
        let io = |e: std::io::Error| ApiError::Decode(format!("download file: {e}"));
        let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        if ticket.size_bytes > 0 && have == ticket.size_bytes {
            progress(have, have);
            return Ok(DownloadEnd::Complete);
        }
        let http = self.streaming_http()?;
        let url = if ticket.url.starts_with("http://") || ticket.url.starts_with("https://") {
            url::Url::parse(&ticket.url).map_err(|e| ApiError::Decode(e.to_string()))?
        } else {
            self.address().join(ticket.url.trim_start_matches('/'))
        };
        let mut request = http.get(url);
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let mut response = request.send().await.map_err(|e| self.map_error(&e))?;
        let status = response.status();
        if status == StatusCode::RANGE_NOT_SATISFIABLE && have > 0 {
            // The part file is already whole (or bigger): trust the size.
            progress(have, have);
            return Ok(DownloadEnd::Complete);
        }
        if !status.is_success() {
            let body = response.bytes().await.unwrap_or_default();
            return Err(ApiError::from_response(status.as_u16(), None, &body));
        }
        let resumed = status == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with(&format!("bytes {have}-")));
        let mut done = if resumed { have } else { 0 };
        let total = response
            .content_length()
            .map(|l| l + done)
            .unwrap_or(ticket.size_bytes);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(part)
            .map_err(io)?;
        progress(done, total);
        let mut since = 0;
        while let Some(chunk) = response.chunk().await.map_err(|e| self.map_error(&e))? {
            file.write_all(&chunk).map_err(io)?;
            done += chunk.len() as u64;
            since += chunk.len() as u64;
            if since >= PROGRESS_EVERY {
                since = 0;
                progress(done, total);
            }
            if cancel.load(Ordering::Relaxed) {
                file.flush().map_err(io)?;
                progress(done, total);
                return Ok(DownloadEnd::Stopped);
            }
        }
        file.flush().map_err(io)?;
        progress(done, total);
        if total > 0 && done < total {
            return Err(ApiError::Decode("download ended early".to_owned()));
        }
        Ok(DownloadEnd::Complete)
    }
}
