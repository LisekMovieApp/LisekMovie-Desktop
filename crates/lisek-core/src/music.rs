//! Music models: albums, artists, tracks, playlists, lyrics
//! (`docs/SERVER_API.md` §6 "Music and audiobooks").
//!
//! Every field has a default, so an older or newer server does not break
//! decoding. Track streams need the session header: play them through
//! [`crate::StreamProxy::start_with_session`], never with the token in a URL.

use serde::{Deserialize, Serialize};

/// An album card (`AlbumRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Album {
    pub id: String,
    pub library_id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub track_count: i64,
    pub duration_seconds: Option<f64>,
    pub has_cover: bool,
    pub compilation: bool,
}

impl Album {
    /// Server-relative cover path, when the album has one.
    pub fn cover_url(&self) -> Option<String> {
        self.has_cover
            .then(|| format!("/api/music/albums/{}/cover", self.id))
    }
}

/// An artist card (`ArtistRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
    /// An album of the artist that has a cover.
    pub cover_album_id: Option<String>,
}

impl Artist {
    pub fn cover_url(&self) -> Option<String> {
        self.cover_album_id
            .as_ref()
            .map(|id| format!("/api/music/albums/{id}/cover"))
    }
}

/// A track (`Track`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub library_id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    pub album_artist: String,
    pub track_number: Option<i32>,
    pub disc_number: i32,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_seconds: Option<f64>,
    pub codec: Option<String>,
    pub has_cover: bool,
    pub has_lyrics: bool,
    pub liked: bool,
    /// `false`: the server converts the stream, and seeking asks again with
    /// `?start=`.
    #[serde(default = "yes")]
    pub native: bool,
}

fn yes() -> bool {
    true
}

impl Track {
    /// Server-relative stream path, starting at `start` seconds. The start
    /// is only sent for converted (not native) streams; native ones seek
    /// with HTTP ranges.
    pub fn stream_path(&self, start: f64) -> String {
        let base = format!("/api/music/tracks/{}/stream", self.id);
        if !self.native && start > 0.5 {
            format!("{base}?start={start:.1}")
        } else {
            base
        }
    }

    pub fn cover_url(&self) -> Option<String> {
        (self.has_cover && !self.album_id.is_empty())
            .then(|| format!("/api/music/albums/{}/cover", self.album_id))
    }
}

/// `GET /api/music/albums/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumDetail {
    pub album: Album,
    pub tracks: Vec<Track>,
}

/// `GET /api/music/artists/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistDetail {
    pub id: String,
    pub library_id: String,
    pub name: String,
    pub albums: Vec<Album>,
    /// Albums of other artists (compilations) with tracks by this one.
    pub appears_on: Vec<Album>,
    pub top_tracks: Vec<Track>,
}

/// `GET /api/music/{library}/genres` entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Genre {
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
}

/// `GET /api/music/playlists` entry.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub track_count: i64,
    pub duration_seconds: Option<f64>,
    pub updated_at: Option<String>,
}

/// `GET /api/music/playlists/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistDetail {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
}

/// `GET /api/music/tracks/{id}/lyrics`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lyrics {
    /// `lrc` (timed lines) or `plain`.
    pub kind: String,
    pub text: String,
}

impl Lyrics {
    /// Timed lines of `lrc` lyrics, sorted by time; plain lyrics give one
    /// line per text line at time 0.
    pub fn lines(&self) -> Vec<(f64, String)> {
        if self.kind != "lrc" {
            return self.text.lines().map(|l| (0.0, l.to_owned())).collect();
        }
        let mut lines = Vec::new();
        for raw in self.text.lines() {
            let mut rest = raw.trim();
            let mut stamps = Vec::new();
            while let Some(stripped) = rest.strip_prefix('[') {
                let Some(end) = stripped.find(']') else { break };
                if let Some(t) = parse_lrc_time(&stripped[..end]) {
                    stamps.push(t);
                }
                rest = &stripped[end + 1..];
            }
            for t in stamps {
                lines.push((t, rest.trim().to_owned()));
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines
    }
}

/// `mm:ss.xx` to seconds; tags like `ar:Name` give `None`.
fn parse_lrc_time(stamp: &str) -> Option<f64> {
    let (m, s) = stamp.split_once(':')?;
    let m: f64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().parse().ok()?;
    Some(m * 60.0 + s)
}

/// Filters of `GET /api/music/{library}/albums|artists|tracks`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MusicQuery {
    pub q: Option<String>,
    pub artist: Option<String>,
    pub genre: Option<String>,
    /// Passed as is; the server's values are not documented, so the
    /// client leaves it out and sorts on its side.
    pub sort: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub liked: bool,
}

/// `POST /api/activity/heartbeat` body: what the audio player plays.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MusicHeartbeat {
    pub kind: &'static str,
    pub subject_id: String,
    pub position_seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    pub playing: bool,
    pub ended: bool,
}

impl MusicHeartbeat {
    pub fn new(track_id: &str, position: f64, duration: Option<f64>, playing: bool) -> Self {
        Self {
            kind: "music",
            subject_id: track_id.to_owned(),
            position_seconds: position.max(0.0),
            duration_seconds: duration,
            playing,
            ended: false,
        }
    }
}

/// Seconds between music heartbeats while playing.
pub const MUSIC_HEARTBEAT_SECONDS: u64 = 30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_lines_sorted_and_multi_stamp() {
        let lyrics = Lyrics {
            kind: "lrc".into(),
            text: "[ar:Someone]\n[00:12.50]second\n[00:01.00][00:30.00]first\n".into(),
        };
        let lines = lyrics.lines();
        assert_eq!(
            lines,
            vec![
                (1.0, "first".to_owned()),
                (12.5, "second".to_owned()),
                (30.0, "first".to_owned())
            ]
        );
    }

    #[test]
    fn track_defaults_to_native_and_stream_path() {
        let t: Track = serde_json::from_str(r#"{"id":"t1"}"#).unwrap();
        assert!(t.native);
        assert_eq!(t.stream_path(20.0), "/api/music/tracks/t1/stream");
        let t: Track = serde_json::from_str(r#"{"id":"t1","native":false}"#).unwrap();
        assert_eq!(
            t.stream_path(20.0),
            "/api/music/tracks/t1/stream?start=20.0"
        );
        assert_eq!(t.stream_path(0.0), "/api/music/tracks/t1/stream");
    }

    #[test]
    fn heartbeat_shape() {
        let v = serde_json::to_value(MusicHeartbeat::new("t", 3.0, None, true)).unwrap();
        assert_eq!(v["kind"], "music");
        assert!(v.get("duration_seconds").is_none());
        assert_eq!(v["ended"], false);
    }
}
