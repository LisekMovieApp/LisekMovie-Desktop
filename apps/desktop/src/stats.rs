//! Playback statistics of the video player: what they hold, the names they
//! use and the last minute of buffer and download speed. Drawn by
//! `watch.rs`; the Android player shows the same groups and ratings.

use std::collections::VecDeque;
use std::time::Instant;

/// How a value looks for playback: drawn as a coloured dot in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    Good,
    Warn,
    Bad,
    Neutral,
}

/// Off, a one-line bar, or the full panel; the I key goes through them in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatsLevel {
    #[default]
    Off,
    Bar,
    Full,
}

impl StatsLevel {
    pub fn next(self) -> Self {
        match self {
            StatsLevel::Off => StatsLevel::Bar,
            StatsLevel::Bar => StatsLevel::Full,
            StatsLevel::Full => StatsLevel::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatsRow {
    pub label: &'static str,
    pub value: String,
    pub rating: Option<Rating>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatsGroup {
    pub title: &'static str,
    pub rows: Vec<StatsRow>,
}

/// The mode with its reasons, groups of rows, the bar's line and the history.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub mode: String,
    pub mode_rating: Rating,
    pub reasons: Option<String>,
    pub groups: Vec<StatsGroup>,
    pub summary: String,
    pub history: HistorySnapshot,
}

/// Samples kept: one a second.
pub const HISTORY_SIZE: usize = 60;

/// The last minute of buffer (seconds) and download speed (bits per second).
#[derive(Debug, Default)]
pub struct History {
    buffer: VecDeque<f32>,
    network: VecDeque<f32>,
    last: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct HistorySnapshot {
    pub buffer: Vec<f32>,
    pub network: Vec<f32>,
    /// Seconds before now at which stalls began (within the last minute).
    pub stalls_ago: Vec<f32>,
}

impl History {
    /// Adds a sample, at most one a second.
    pub fn add(&mut self, now: Instant, buffer_seconds: f32, network_bits: f32) {
        if self
            .last
            .is_some_and(|last| now.duration_since(last).as_millis() < 950)
        {
            return;
        }
        self.last = Some(now);
        self.buffer.push_back(buffer_seconds);
        self.network.push_back(network_bits);
        while self.buffer.len() > HISTORY_SIZE {
            self.buffer.pop_front();
        }
        while self.network.len() > HISTORY_SIZE {
            self.network.pop_front();
        }
    }

    pub fn snapshot(&self, stalls: &[Instant], now: Instant) -> HistorySnapshot {
        HistorySnapshot {
            buffer: self.buffer.iter().copied().collect(),
            network: self.network.iter().copied().collect(),
            stalls_ago: stalls
                .iter()
                .map(|s| now.saturating_duration_since(*s).as_secs_f32())
                .filter(|ago| *ago <= HISTORY_SIZE as f32)
                .collect(),
        }
    }
}

/// "H.264", "HEVC", "E-AC-3" for an ffmpeg/mpv codec name.
pub fn codec_name(raw: &str) -> String {
    let c = raw.trim().to_ascii_lowercase();
    let c = c.split(['.', ' ']).next().unwrap_or_default();
    match c {
        "avc" | "avc1" | "h264" => "H.264",
        "hevc" | "hvc1" | "hev1" | "h265" => "HEVC",
        "av1" | "av01" => "AV1",
        "vp9" => "VP9",
        "vp8" => "VP8",
        "mpeg2video" | "mpeg2" => "MPEG-2",
        "mpeg4" => "MPEG-4",
        "aac" | "mp4a" => "AAC",
        "ac3" => "AC-3",
        "eac3" => "E-AC-3",
        "truehd" => "TrueHD",
        "dts" | "dca" => "DTS",
        "opus" => "Opus",
        "flac" => "FLAC",
        "mp3" => "MP3",
        "vorbis" => "Vorbis",
        other if other.starts_with("pcm") => "PCM",
        other => return other.to_ascii_uppercase(),
    }
    .to_owned()
}

/// "2.0", "5.1", "7.1" or "3 ch".
pub fn channels_name(channels: u32) -> Option<String> {
    Some(match channels {
        0 => return None,
        1 => "1.0".to_owned(),
        2 => "2.0".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        n => format!("{n} ch"),
    })
}

/// "1080p" for a picture size (the width decides for wide films).
pub fn resolution_name(width: u32, height: u32) -> Option<String> {
    if width == 0 || height == 0 {
        return None;
    }
    let h = height.max(width * 9 / 16);
    Some(match h {
        2000.. => "4K".to_owned(),
        1400.. => "1440p".to_owned(),
        1000.. => "1080p".to_owned(),
        700.. => "720p".to_owned(),
        _ => format!("{height}p"),
    })
}

/// "23.976 fps" without trailing zeros.
pub fn fps_name(fps: f64) -> String {
    let s = format!("{fps:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} fps")
}

/// i18n key of a reason the server gives for not playing the file as it is.
pub fn reason_key(code: &str) -> Option<&'static str> {
    Some(match code {
        "forced_by_client" => "stats.reason.forced_by_client",
        "container_not_supported" => "stats.reason.container",
        "video_codec_not_supported" => "stats.reason.video_codec",
        "video_bit_depth_not_supported" => "stats.reason.bit_depth",
        "video_profile_not_supported" => "stats.reason.video_profile",
        "hdr_not_supported" => "stats.reason.hdr",
        "interlaced_not_supported" => "stats.reason.interlaced",
        "resolution_above_requested" => "stats.reason.resolution",
        "bitrate_above_limit" => "stats.reason.bitrate",
        "audio_codec_not_supported" => "stats.reason.audio_codec",
        "audio_channels_not_supported" => "stats.reason.audio_channels",
        "audio_track_not_first" => "stats.reason.audio_track",
        "downmix_requested" => "stats.reason.downmix",
        "subtitle_burn_in" => "stats.reason.burn_in",
        "subtitle_needs_hls" => "stats.reason.subtitle_hls",
        "no_keyframe_index" => "stats.reason.keyframes",
        "remux_disabled" => "stats.reason.remux_disabled",
        _ => return None,
    })
}

/// Dropped frames as a share of all frames: good under 1 %, bad from 5 %.
pub fn dropped_rating(share_percent: f64) -> Rating {
    if share_percent >= 5.0 {
        Rating::Bad
    } else if share_percent >= 1.0 {
        Rating::Warn
    } else {
        Rating::Good
    }
}

/// Buffer ahead while playing: bad under 1.5 s, low under 5 s.
pub fn buffer_rating(seconds: f64, playing: bool) -> Rating {
    if !playing {
        Rating::Neutral
    } else if seconds < 1.5 {
        Rating::Bad
    } else if seconds < 5.0 {
        Rating::Warn
    } else {
        Rating::Good
    }
}

/// Download speed against the stream's bitrate.
pub fn network_rating(bits: f64, needed: f64) -> Rating {
    if bits < needed {
        Rating::Bad
    } else if bits < needed * 1.3 {
        Rating::Warn
    } else {
        Rating::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn names() {
        assert_eq!(codec_name("h264"), "H.264");
        assert_eq!(codec_name("hevc"), "HEVC");
        assert_eq!(codec_name("eac3"), "E-AC-3");
        assert_eq!(codec_name("pcm_s24le"), "PCM");
        assert_eq!(codec_name("prores"), "PRORES");
        assert_eq!(channels_name(6).as_deref(), Some("5.1"));
        assert_eq!(channels_name(0), None);
        assert_eq!(resolution_name(3840, 1600).as_deref(), Some("4K"));
        assert_eq!(resolution_name(1920, 800).as_deref(), Some("1080p"));
        assert_eq!(resolution_name(720, 576).as_deref(), Some("576p"));
        assert_eq!(fps_name(23.976), "23.976 fps");
        assert_eq!(fps_name(25.0), "25 fps");
        assert_eq!(fps_name(29.97), "29.97 fps");
    }

    #[test]
    fn every_server_reason_has_text() {
        for code in [
            "forced_by_client",
            "container_not_supported",
            "video_codec_not_supported",
            "video_bit_depth_not_supported",
            "video_profile_not_supported",
            "hdr_not_supported",
            "interlaced_not_supported",
            "resolution_above_requested",
            "bitrate_above_limit",
            "audio_codec_not_supported",
            "audio_channels_not_supported",
            "audio_track_not_first",
            "downmix_requested",
            "subtitle_burn_in",
            "subtitle_needs_hls",
            "no_keyframe_index",
            "remux_disabled",
        ] {
            let key = reason_key(code).expect(code);
            for lang in [crate::i18n::Lang::Pl, crate::i18n::Lang::En] {
                assert_ne!(crate::i18n::tr(lang, key), key, "{code}");
            }
        }
        assert_eq!(reason_key("something_new"), None);
    }

    #[test]
    fn history_keeps_a_minute() {
        let mut history = History::default();
        let start = Instant::now();
        for i in 0..90u64 {
            history.add(start + Duration::from_secs(i), i as f32, 1.0);
        }
        // A second sample within the same second is skipped.
        history.add(start + Duration::from_millis(89_500), 0.0, 0.0);
        let now = start + Duration::from_secs(89);
        let snap = history.snapshot(&[start + Duration::from_secs(80), start], now);
        assert_eq!(snap.buffer.len(), HISTORY_SIZE);
        assert_eq!(snap.buffer.last(), Some(&89.0));
        assert_eq!(snap.stalls_ago, vec![9.0]);
    }

    #[test]
    fn ratings() {
        assert_eq!(dropped_rating(0.2), Rating::Good);
        assert_eq!(dropped_rating(2.0), Rating::Warn);
        assert_eq!(buffer_rating(3.0, true), Rating::Warn);
        assert_eq!(buffer_rating(0.5, false), Rating::Neutral);
        assert_eq!(network_rating(10e6, 9e6), Rating::Warn);
        assert_eq!(StatsLevel::Full.next(), StatsLevel::Off);
    }
}
