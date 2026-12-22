//! State of the files behind items (server feature `file_status`): a file
//! that is missing, and a file replaced by a better one.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Feature flag of the endpoints in this module.
pub const FEATURE: &str = "file_status";

/// `GET /api/media/{id}/file-status`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileStatus {
    /// `missing`, or `None` when the file is fine.
    pub state: Option<String>,
    pub missing_since: Option<String>,
    /// Set for some days after the file was replaced (RFC 3339).
    pub reuploaded_at: Option<String>,
    pub reupload_change: Option<ReuploadChange>,
}

impl FileStatus {
    /// The file is not on the server's disk: it cannot be played.
    pub fn is_missing(&self) -> bool {
        self.state.as_deref() == Some("missing")
    }
}

/// What the replaced file was like, and what the new one is like.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReuploadChange {
    pub before: Option<FileFacts>,
    pub after: Option<FileFacts>,
}

/// Facts about a video file; each may be unknown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileFacts {
    pub height: Option<i64>,
    /// Bytes.
    pub size: Option<i64>,
    pub video_codec: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
}

/// A fact that differs between the old and the new file.
#[derive(Debug, Clone, PartialEq)]
pub enum FileDifference {
    Height(i64, i64),
    Size(i64, i64),
    Codec(String, String),
    /// Seconds.
    Duration(f64, f64),
}

impl ReuploadChange {
    /// The facts known on both sides that differ. Lengths within a second
    /// of each other count as equal.
    pub fn differences(&self) -> Vec<FileDifference> {
        let (Some(before), Some(after)) = (&self.before, &self.after) else {
            return Vec::new();
        };
        let known = |n: Option<i64>| n.filter(|n| *n > 0);
        let mut found = Vec::new();
        if let (Some(b), Some(a)) = (known(before.height), known(after.height))
            && a != b
        {
            found.push(FileDifference::Height(b, a));
        }
        if let (Some(b), Some(a)) = (known(before.size), known(after.size))
            && a != b
        {
            found.push(FileDifference::Size(b, a));
        }
        if let (Some(b), Some(a)) = (&before.video_codec, &after.video_codec)
            && !a.is_empty()
            && !b.is_empty()
            && !a.eq_ignore_ascii_case(b)
        {
            found.push(FileDifference::Codec(b.clone(), a.clone()));
        }
        if let (Some(b), Some(a)) = (before.duration, after.duration)
            && b > 0.0
            && a > 0.0
            && (a - b).abs() >= 1.0
        {
            found.push(FileDifference::Duration(b, a));
        }
        found
    }
}

/// `GET /api/media/file-flags`: the marks of the whole library at once.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileFlags {
    pub reuploaded: Vec<ReuploadedItem>,
    pub missing: Vec<String>,
}

/// An item whose file was replaced lately.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReuploadedItem {
    pub id: String,
    /// The series card an episode shows under.
    pub series_item_id: Option<String>,
    pub reuploaded_at: Option<String>,
    pub missing: bool,
}

/// The mark a card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMark {
    Missing,
    Reuploaded,
}

/// [`FileFlags`] ready to look items up in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileMarks {
    missing: HashSet<String>,
    reuploaded: HashSet<String>,
}

impl From<FileFlags> for FileMarks {
    fn from(flags: FileFlags) -> Self {
        let mut marks = Self {
            missing: flags.missing.into_iter().collect(),
            reuploaded: HashSet::new(),
        };
        for item in flags.reuploaded {
            // A series card stands for its episodes.
            marks.reuploaded.extend(item.series_item_id);
            marks.reuploaded.insert(item.id);
        }
        marks
    }
}

impl FileMarks {
    /// The mark of an item; a missing file wins over a replaced one.
    pub fn of(&self, id: &str) -> Option<FileMark> {
        if self.missing.contains(id) {
            Some(FileMark::Missing)
        } else if self.reuploaded.contains(id) {
            Some(FileMark::Reuploaded)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_wins_and_series_cards_are_marked() {
        let flags: FileFlags = serde_json::from_value(serde_json::json!({
            "reuploaded": [
                {"id": "e1", "series_item_id": "s1", "reuploaded_at": "2026-12-21T09:00:00Z", "missing": false},
                {"id": "m1", "series_item_id": null, "reuploaded_at": "2026-12-21T09:00:00Z", "missing": true}
            ],
            "missing": ["m1", "m2"],
            "later": 1
        }))
        .unwrap();
        let marks = FileMarks::from(flags);
        assert_eq!(marks.of("e1"), Some(FileMark::Reuploaded));
        assert_eq!(marks.of("s1"), Some(FileMark::Reuploaded));
        assert_eq!(marks.of("m1"), Some(FileMark::Missing));
        assert_eq!(marks.of("m2"), Some(FileMark::Missing));
        assert_eq!(marks.of("x"), None);
    }

    #[test]
    fn only_known_facts_that_differ_are_listed() {
        let status: FileStatus = serde_json::from_value(serde_json::json!({
            "state": null,
            "reuploaded_at": "2026-12-21T09:00:00Z",
            "reupload_change": {
                "before": {"height": 720, "size": 100, "video_codec": "h264", "duration": 5400.2},
                "after": {"height": 1080, "size": null, "video_codec": "H264", "duration": 5400.9}
            }
        }))
        .unwrap();
        assert!(!status.is_missing());
        assert_eq!(
            status.reupload_change.unwrap().differences(),
            vec![FileDifference::Height(720, 1080)]
        );
        assert!(ReuploadChange::default().differences().is_empty());
    }
}
