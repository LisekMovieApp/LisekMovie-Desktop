//! Playback sessions: start, progress reports, stop, next episode.
//!
//! See `docs/SERVER_API.md` §6. The desktop client plays with libmpv, which
//! decodes practically everything, so [`ClientCapabilities::desktop`] reports
//! broad capabilities and the server answers with direct play in most cases.
//!
//! The stream URL returned by the server carries a playback ticket
//! (`?ticket=`). It is a credential: never log it. [`StartResponse`]'s `Debug`
//! output hides it.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How the client plays HLS (`HlsSupport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HlsSupport {
    /// The player reads HLS by itself (mpv does).
    #[default]
    Native,
    /// Media Source Extensions (browsers with hls.js).
    Mse,
    /// No HLS at all.
    None,
}

/// What the client decodes (`ClientCapabilities`). The server rejects unknown
/// fields, so this struct must only hold fields the server knows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientCapabilities {
    /// `chrome`, `edge`, `firefox`, `safari`, `tv` or `unknown`.
    pub family: String,
    pub containers: Vec<String>,
    pub video_codecs: Vec<String>,
    pub audio_codecs: Vec<String>,
    pub max_audio_channels: u32,
    pub hdr_formats: Vec<String>,
    pub hls: HlsSupport,
    pub interlaced: bool,
    /// Screen width in pixels, 0 for no limit.
    pub max_width: u32,
    /// Screen height in pixels, 0 for no limit.
    pub max_height: u32,
}

impl ClientCapabilities {
    /// Capabilities of a libmpv player: every container and codec the server
    /// knows, native HLS and deinterlacing. `max_audio_channels` is what the
    /// audio device outputs without downmixing; `screen` is the picture size
    /// worth sending when the server has to re-encode (0, 0 for no limit).
    pub fn desktop(max_audio_channels: u32, screen: (u32, u32)) -> Self {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        Self {
            family: "unknown".to_owned(),
            containers: list(&["mp4", "webm", "mkv", "ts", "avi", "mov"]),
            video_codecs: list(&[
                "h264",
                "h264_10bit",
                "hevc",
                "hevc_10bit",
                "av1",
                "av1_10bit",
                "vp9",
                "vp9_10bit",
                "mpeg2video",
                "vc1",
                "mpeg4",
            ]),
            audio_codecs: list(&[
                "aac", "mp3", "opus", "flac", "ac3", "eac3", "alac", "dts", "truehd", "vorbis",
            ]),
            max_audio_channels: max_audio_channels.clamp(1, 8),
            // mpv tone-maps HDR10 and HLG to SDR itself. Dolby Vision profile 5
            // has no HDR10 fallback layer, so it is left to the server.
            hdr_formats: list(&["hdr10", "hlg"]),
            hls: HlsSupport::Native,
            interlaced: true,
            max_width: screen.0,
            max_height: screen.1,
        }
    }
}

/// Body of `POST /api/media/{id}/playback` (`StartRequest`). Every field is
/// optional; `None` fields are left out of the JSON.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct StartRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<ClientCapabilities>,
    /// ffprobe index from [`StartResponse::audio_tracks`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_stream_index: Option<i32>,
    /// `s<index>` (embedded) or `x<n>` (external file).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub burn_subtitle: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force_transcode: bool,
    /// Start here instead of at the saved resume position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_position_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bitrate_kbps: Option<i32>,
}

/// An audio stream of the file (`AudioTrack`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioTrack {
    /// ffprobe stream index.
    pub index: i32,
    pub is_default: bool,
    pub codec: Option<String>,
    pub channels: Option<i32>,
    pub channel_layout: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
}

/// A subtitle track (`SubtitleTrack`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleTrack {
    /// `s<index>` (embedded) or `x<n>` (file next to the video).
    pub id: String,
    pub kind: String,
    pub forced: bool,
    pub is_default: bool,
    pub external: bool,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    /// WebVTT URL (server-relative, with ticket) in direct play.
    pub url: Option<String>,
    pub hls_rendition: Option<u32>,
}

impl SubtitleTrack {
    /// ffprobe stream index of an embedded track (`s3` gives 3).
    pub fn embedded_index(&self) -> Option<i32> {
        embedded_index(&self.id)
    }
}

/// ffprobe stream index of an embedded track id; `None` for a separate file.
pub fn embedded_index(id: &str) -> Option<i32> {
    id.strip_prefix('s')?.parse().ok()
}

/// What actually reaches the client (`DeliveredStreams`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeliveredStreams {
    pub video_codec: String,
    pub width: u32,
    pub height: u32,
    pub video_copied: bool,
    pub tone_mapped: bool,
    pub audio_copied: bool,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<u32>,
    pub downmix: Option<String>,
}

/// How the server delivers the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackMode {
    /// The original file.
    #[default]
    DirectPlay,
    /// Streams copied into another container.
    Remux,
    /// Re-encoded.
    Transcode,
}

/// Answer of `POST /api/media/{id}/playback` (`StartResponse`).
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StartResponse {
    pub session_id: String,
    pub item_id: String,
    pub title: String,
    /// Server-relative URL with `?ticket=`: the file or the HLS master
    /// playlist. A credential; see [`crate::ApiClient::stream_url`].
    pub stream_url: String,
    /// Resume point.
    pub position_seconds: f64,
    pub duration_seconds: Option<f64>,
    /// `direct_play`, `remux` or `transcode`.
    pub mode: String,
    pub hls: bool,
    pub reasons: Vec<String>,
    pub delivered: DeliveredStreams,
    pub audio_tracks: Vec<AudioTrack>,
    pub subtitle_tracks: Vec<SubtitleTrack>,
    pub selected_audio_stream_index: Option<i32>,
    pub selected_subtitle: Option<String>,
    /// `external`, `hls` or `burn_in`.
    pub subtitle_delivery: Option<String>,
    pub source_height: Option<u32>,
}

impl StartResponse {
    /// [`Self::mode`] as an enum; unknown values count as a transcode.
    pub fn playback_mode(&self) -> PlaybackMode {
        match self.mode.as_str() {
            "direct_play" => PlaybackMode::DirectPlay,
            "remux" => PlaybackMode::Remux,
            _ => PlaybackMode::Transcode,
        }
    }

    /// The selected subtitle track, if any.
    pub fn selected_subtitle_track(&self) -> Option<&SubtitleTrack> {
        let id = self.selected_subtitle.as_deref()?;
        self.subtitle_tracks.iter().find(|t| t.id == id)
    }
}

impl fmt::Debug for StartResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartResponse")
            .field("session_id", &self.session_id)
            .field("item_id", &self.item_id)
            .field("title", &self.title)
            .field("stream_url", &redact_ticket(&self.stream_url))
            .field("position_seconds", &self.position_seconds)
            .field("duration_seconds", &self.duration_seconds)
            .field("mode", &self.mode)
            .field("hls", &self.hls)
            .field("reasons", &self.reasons)
            .field("audio_tracks", &self.audio_tracks.len())
            .field("subtitle_tracks", &self.subtitle_tracks.len())
            .finish_non_exhaustive()
    }
}

/// Replaces the value of every `ticket=` / `token=` query parameter with `***`.
pub fn redact_ticket(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let query: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, _)) if key == "ticket" || key == "token" => format!("{key}=***"),
            _ => pair.to_owned(),
        })
        .collect();
    format!("{base}?{}", query.join("&"))
}

/// Why the player sends a report (`ProgressEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressEvent {
    Heartbeat,
    Play,
    Pause,
    Seek,
    Ended,
    Stop,
}

impl ProgressEvent {
    /// `ended` and `stop` end the server session.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Ended | Self::Stop)
    }
}

/// Body of `POST /api/telemetry/playback-progress` (`PlaybackProgress`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaybackProgress {
    pub session_id: String,
    pub position_seconds: f64,
    pub duration_seconds: f64,
    pub paused: bool,
    pub event: ProgressEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffered_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropped_frames: Option<u32>,
}

/// Answer to a progress report (`ProgressAck`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressAck {
    pub resume_position_seconds: f64,
    pub watched: bool,
    /// Heartbeat interval the client must use.
    pub next_report_seconds: u32,
}

impl ProgressAck {
    /// Heartbeat interval: the server's value, kept between 5 and 60 s
    /// (15 s when the server sends 0).
    pub fn heartbeat(&self) -> std::time::Duration {
        let seconds = match self.next_report_seconds {
            0 => DEFAULT_HEARTBEAT_SECONDS,
            n => n.clamp(5, 60),
        };
        std::time::Duration::from_secs(u64::from(seconds))
    }
}

/// Heartbeat interval before the first answer from the server.
pub const DEFAULT_HEARTBEAT_SECONDS: u32 = 15;

/// `GET /api/media/{id}/next` (`NextEpisodeResponse`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NextEpisode {
    pub id: String,
    /// Series title.
    pub title: String,
    pub season: i32,
    pub episode: i32,
    pub end_episode: Option<i32>,
    pub overview: Option<String>,
    pub poster_url: String,
    pub backdrop_url: String,
    pub duration_seconds: Option<f64>,
}

/// `GET /api/media/{id}/trickplay`: seek preview thumbnails on JPEG sheets.
/// Thumbnail `n` (the moment `n * interval_seconds`) is on sheet
/// `n / (columns * rows)`, column `n % columns`, row
/// `(n % (columns * rows)) / columns`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrickplayManifest {
    pub interval_seconds: u32,
    /// Tile size in pixels.
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    /// Thumbnails in total (the last sheet may be partly empty).
    pub count: u32,
    /// Server-relative sheet URLs in order.
    pub sheets: Vec<String>,
}

/// Where one thumbnail is: sheet index and its pixel rectangle on the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrickplayTile {
    pub sheet: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl TrickplayManifest {
    /// Whether the geometry makes sense (no zero sizes, sheets present).
    pub fn is_usable(&self) -> bool {
        self.interval_seconds > 0
            && self.width > 0
            && self.height > 0
            && self.columns > 0
            && self.rows > 0
            && self.count > 0
            && !self.sheets.is_empty()
    }

    /// The thumbnail for the moment `seconds`, or `None` past the last one.
    pub fn tile_at(&self, seconds: f64) -> Option<TrickplayTile> {
        if !self.is_usable() || !seconds.is_finite() {
            return None;
        }
        let n = (seconds.max(0.0) / f64::from(self.interval_seconds)) as u32;
        let n = n.min(self.count - 1);
        let per_sheet = self.columns * self.rows;
        let sheet = (n / per_sheet) as usize;
        if sheet >= self.sheets.len() {
            return None;
        }
        let in_sheet = n % per_sheet;
        Some(TrickplayTile {
            sheet,
            x: (in_sheet % self.columns) * self.width,
            y: (in_sheet / self.columns) * self.height,
            width: self.width,
            height: self.height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_ticket() {
        assert_eq!(
            redact_ticket("/api/playback/a/stream?ticket=SECRET&x=1"),
            "/api/playback/a/stream?ticket=***&x=1"
        );
        assert_eq!(redact_ticket("/plain"), "/plain");
        let response = StartResponse {
            stream_url: "/s?ticket=SECRET".to_owned(),
            ..Default::default()
        };
        assert!(!format!("{response:?}").contains("SECRET"));
    }

    #[test]
    fn start_request_skips_empty_fields() {
        let body = serde_json::to_value(StartRequest::default()).unwrap();
        assert_eq!(body, serde_json::json!({}));
        let body = serde_json::to_value(StartRequest {
            client: Some(ClientCapabilities::desktop(6, (3840, 2160))),
            subtitle: Some("s3".to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["client"]["hls"], "native");
        assert_eq!(body["client"]["max_audio_channels"], 6);
        assert_eq!(body["subtitle"], "s3");
        assert!(body.get("burn_subtitle").is_none());
    }

    #[test]
    fn decodes_start_response() {
        let json = serde_json::json!({
            "session_id": "s-1", "item_id": "i-1", "title": "Film",
            "stream_url": "/api/playback/s-1/stream?ticket=t",
            "position_seconds": 61.5, "time_offset_seconds": 0, "mode": "direct_play",
            "hls": false, "reasons": [], "delivered": {"video_codec": "hevc", "width": 1920,
            "height": 1080, "video_copied": true, "tone_mapped": false, "audio_copied": true},
            "audio_tracks": [{"index": 1, "is_default": true, "language": "pol"}],
            "subtitle_tracks": [{"id": "s3", "kind": "text", "forced": false,
                "is_default": false, "external": false}],
            "selected_subtitle": "s3", "future_field": 1
        });
        let response: StartResponse = serde_json::from_value(json).unwrap();
        assert_eq!(response.playback_mode(), PlaybackMode::DirectPlay);
        assert_eq!(response.audio_tracks[0].index, 1);
        assert_eq!(
            response.selected_subtitle_track().unwrap().embedded_index(),
            Some(3)
        );
    }

    #[test]
    fn heartbeat_is_clamped() {
        let ack = |n| ProgressAck {
            next_report_seconds: n,
            ..Default::default()
        };
        assert_eq!(ack(0).heartbeat().as_secs(), 15);
        assert_eq!(ack(1).heartbeat().as_secs(), 5);
        assert_eq!(ack(30).heartbeat().as_secs(), 30);
        assert_eq!(ack(600).heartbeat().as_secs(), 60);
    }

    #[test]
    fn progress_event_names() {
        let body = serde_json::to_value(PlaybackProgress {
            session_id: "s".to_owned(),
            position_seconds: 1.0,
            duration_seconds: 2.0,
            paused: false,
            event: ProgressEvent::Heartbeat,
            buffered_seconds: None,
            dropped_frames: None,
        })
        .unwrap();
        assert_eq!(body["event"], "heartbeat");
        assert!(body.get("buffered_seconds").is_none());
    }

    #[test]
    fn trickplay_tiles() {
        let m = TrickplayManifest {
            interval_seconds: 10,
            width: 320,
            height: 180,
            columns: 10,
            rows: 10,
            count: 150,
            sheets: vec!["/a".into(), "/b".into()],
        };
        assert_eq!(
            m.tile_at(0.0),
            Some(TrickplayTile {
                sheet: 0,
                x: 0,
                y: 0,
                width: 320,
                height: 180
            })
        );
        // n = 123: sheet 1, index 23: column 3, row 2.
        assert_eq!(
            m.tile_at(1235.0),
            Some(TrickplayTile {
                sheet: 1,
                x: 960,
                y: 360,
                width: 320,
                height: 180
            })
        );
        // Past the end: the last thumbnail.
        assert_eq!(
            m.tile_at(99_999.0).map(|t| (t.sheet, t.x, t.y)),
            Some((1, 2880, 720))
        );
        assert_eq!(TrickplayManifest::default().tile_at(5.0), None);
    }
}
