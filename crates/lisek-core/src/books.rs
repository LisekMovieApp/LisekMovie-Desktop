//! Audiobooks and e-books (M7): `/api/audiobooks/*` and `/api/ebooks/*`.
//!
//! The shapes follow the server's `lisek-db` rows (`AudiobookRow`,
//! `EbookRow`, …). Note that the server has two `ProgressRequest` types and
//! the OpenAPI document shows only the e-book one: audiobook progress is
//! `{position_seconds, finished?, speed?}` ([`AudiobookProgress`]).

use serde::{Deserialize, Serialize};

/// Fastest and slowest playback speed the server accepts for audiobooks.
pub const SPEED_RANGE: std::ops::RangeInclusive<f32> = 0.5..=3.0;

/// How often the audiobook player saves its position while playing.
pub const AUDIOBOOK_PROGRESS_SECONDS: u64 = 30;

/// List filter and sort for a book library (`?q=&filter=&sort=`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BooksQuery {
    pub q: Option<String>,
    /// Audiobooks: `in_progress`, `unheard`, `finished`. E-books:
    /// `in_progress`, `unread`, `finished`.
    pub filter: Option<String>,
    /// Audiobooks: `title`, `author`, `series`, `recent`, `listened`.
    /// E-books: `title`, `author`, `series`, `recent`, `read`.
    pub sort: Option<String>,
}

// ---- audiobooks -------------------------------------------------------------

/// A book of an audiobook library (`AudiobookRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Audiobook {
    pub id: String,
    pub library_id: String,
    pub title: String,
    pub author: Option<String>,
    pub narrator: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub duration_seconds: f64,
    pub file_count: i64,
    pub has_cover: bool,
    /// The viewer's position in the whole book.
    pub position_seconds: Option<f64>,
    pub speed: Option<f32>,
    pub finished: bool,
    pub listened_at: Option<String>,
    pub created_at: String,
}

impl Audiobook {
    pub fn cover_url(&self) -> Option<String> {
        self.has_cover
            .then(|| format!("/api/audiobooks/books/{}/cover", self.id))
    }

    /// How far the viewer got, `0..=1`.
    pub fn fraction(&self) -> f32 {
        if self.finished {
            return 1.0;
        }
        match self.position_seconds {
            Some(p) if self.duration_seconds > 0.0 => {
                (p / self.duration_seconds).clamp(0.0, 1.0) as f32
            }
            _ => 0.0,
        }
    }
}

/// One audio file of a book (`PlayerFile`). Files play one after another;
/// `offset_seconds` is where the file starts in the whole book.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudiobookFile {
    pub id: String,
    pub position: i32,
    pub offset_seconds: f64,
    pub duration_seconds: f64,
    pub codec: Option<String>,
    pub name: String,
    /// `false`: the server converts the stream, and seeking asks again with
    /// `?start=`.
    #[serde(default = "yes")]
    pub native: bool,
}

fn yes() -> bool {
    true
}

impl AudiobookFile {
    /// Server-relative stream path, starting at `start` seconds of this
    /// file. The start is only sent for converted streams.
    pub fn stream_path(&self, start: f64) -> String {
        let base = format!("/api/audiobooks/files/{}/stream", self.id);
        if !self.native && start > 0.5 {
            format!("{base}?start={start:.1}")
        } else {
            base
        }
    }
}

/// A chapter of a book, in book time (`ChapterRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BookChapter {
    pub title: String,
    pub start_seconds: f64,
}

/// A bookmark (`BookmarkRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    pub id: String,
    pub position_seconds: f64,
    pub note: Option<String>,
    pub created_at: String,
}

/// `GET /api/audiobooks/books/{id}` (`BookDetail`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudiobookDetail {
    pub book: Audiobook,
    pub files: Vec<AudiobookFile>,
    pub chapters: Vec<BookChapter>,
    pub bookmarks: Vec<Bookmark>,
}

impl AudiobookDetail {
    /// Length of the whole book: the book's own figure, or the files'.
    pub fn duration(&self) -> f64 {
        let files = self
            .files
            .last()
            .map_or(0.0, |f| f.offset_seconds + f.duration_seconds);
        if self.book.duration_seconds > 0.0 {
            self.book.duration_seconds
        } else {
            files
        }
    }

    /// The file playing at `seconds` of the book, and the time in it.
    pub fn locate(&self, seconds: f64) -> Option<(usize, f64)> {
        if self.files.is_empty() {
            return None;
        }
        let seconds = seconds.max(0.0);
        let index = self
            .files
            .iter()
            .rposition(|f| f.offset_seconds <= seconds + 0.001)
            .unwrap_or(0);
        let file = &self.files[index];
        let inside = (seconds - file.offset_seconds).max(0.0);
        // Past the end of the last file: its end.
        Some((index, inside.min(file.duration_seconds.max(0.0)).max(0.0)))
    }

    /// The chapter at `seconds` of the book.
    pub fn chapter_at(&self, seconds: f64) -> Option<usize> {
        self.chapters
            .iter()
            .rposition(|c| c.start_seconds <= seconds + 0.5)
    }

    /// Where the viewer resumes: the saved position, or the start when the
    /// book was finished or the position is at its very end.
    pub fn resume_at(&self) -> f64 {
        let position = self.book.position_seconds.unwrap_or(0.0);
        if self.book.finished || position >= self.duration() - 5.0 {
            0.0
        } else {
            position.max(0.0)
        }
    }
}

/// `PUT /api/audiobooks/books/{id}/progress`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AudiobookProgress {
    pub position_seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

impl AudiobookProgress {
    pub fn new(position_seconds: f64, speed: f32) -> Self {
        Self {
            position_seconds: position_seconds.max(0.0),
            finished: None,
            speed: Some(speed.clamp(*SPEED_RANGE.start(), *SPEED_RANGE.end())),
        }
    }

    /// "Mark as finished" (or, with `false`, as not heard: back to 0).
    pub fn mark(finished: bool, position_seconds: f64) -> Self {
        Self {
            position_seconds: if finished {
                position_seconds.max(0.0)
            } else {
                0.0
            },
            finished: Some(finished),
            speed: None,
        }
    }
}

// ---- e-books ------------------------------------------------------------------

/// A book of an e-book library (`EbookRow`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ebook {
    pub id: String,
    pub library_id: String,
    pub title: String,
    pub author: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub right_to_left: bool,
    pub has_cover: bool,
    /// The formats available, e.g. `["epub", "pdf"]`.
    pub formats: Vec<String>,
    pub default_file_id: Option<String>,
    /// How far the viewer got, `0..=1`.
    pub fraction: Option<f32>,
    pub finished: bool,
    pub read_at: Option<String>,
    pub created_at: String,
}

impl Ebook {
    pub fn cover_url(&self) -> Option<String> {
        self.has_cover
            .then(|| format!("/api/ebooks/books/{}/cover", self.id))
    }

    pub fn progress(&self) -> f32 {
        if self.finished {
            1.0
        } else {
            self.fraction.unwrap_or(0.0).clamp(0.0, 1.0)
        }
    }
}

/// How the reader opens a file (`ReaderFile.reader`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderKind {
    Epub,
    Pdf,
    Comic,
    Html,
    Text,
    /// Converted by the server to EPUB (or PDF for DJVU) through `/epub`.
    Convert,
    /// Only downloadable.
    Download,
}

impl ReaderKind {
    pub fn parse(value: &str) -> Self {
        match value {
            "epub" => Self::Epub,
            "pdf" => Self::Pdf,
            "comic" => Self::Comic,
            "html" => Self::Html,
            "text" => Self::Text,
            "convert" => Self::Convert,
            _ => Self::Download,
        }
    }
}

/// A file of an e-book (`ReaderFile`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EbookFile {
    pub id: String,
    pub format: String,
    pub file_size: Option<i64>,
    pub page_count: Option<i32>,
    pub name: String,
    /// `epub`, `pdf`, `comic`, `html`, `text`, `convert` or `download`.
    pub reader: String,
    /// For `convert`: the server has the tool (else download only).
    pub convertible: bool,
}

impl EbookFile {
    pub fn kind(&self) -> ReaderKind {
        match ReaderKind::parse(&self.reader) {
            ReaderKind::Convert if !self.convertible => ReaderKind::Download,
            kind => kind,
        }
    }

    pub fn content_path(&self) -> String {
        format!("/api/ebooks/files/{}/content", self.id)
    }

    pub fn converted_path(&self) -> String {
        format!("/api/ebooks/files/{}/epub", self.id)
    }

    pub fn download_path(&self) -> String {
        format!("/api/ebooks/files/{}/download", self.id)
    }

    /// A comic page (0-based), as a picture.
    pub fn page_path(&self, page: usize) -> String {
        format!("/api/ebooks/files/{}/page/{page}", self.id)
    }
}

/// The viewer's place in an e-book (`EbookProgress`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EbookPosition {
    pub file_id: Option<String>,
    /// Reader specific: an EPUB CFI, `page:12`, `pos:0.4321`.
    pub locator: String,
    pub fraction: f32,
    pub finished: bool,
    pub updated_at: String,
}

/// A highlight or note (`EbookAnnotation`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EbookAnnotation {
    pub id: String,
    pub kind: String,
    pub locator: String,
    pub quote: Option<String>,
    pub note: Option<String>,
    pub color: Option<String>,
    pub created_at: String,
}

/// `GET /api/ebooks/books/{id}` (`EbookDetail`). Files come best reader
/// first.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EbookDetail {
    pub book: Ebook,
    pub files: Vec<EbookFile>,
    pub annotations: Vec<EbookAnnotation>,
    pub progress: Option<EbookPosition>,
}

impl EbookDetail {
    /// The file the reader opens first: the one the progress was saved
    /// in, else the book's default, else the best one.
    pub fn preferred_file(&self) -> Option<&EbookFile> {
        let by_id = |id: &Option<String>| {
            id.as_ref()
                .and_then(|id| self.files.iter().find(|f| &f.id == id))
        };
        by_id(&self.progress.as_ref().and_then(|p| p.file_id.clone()))
            .or_else(|| by_id(&self.book.default_file_id))
            .or_else(|| self.files.first())
    }
}

/// `PUT /api/ebooks/books/{id}/progress`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EbookProgress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    pub locator: String,
    pub fraction: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<bool>,
}

impl EbookProgress {
    pub fn new(file_id: &str, locator: String, fraction: f32) -> Self {
        Self {
            file_id: Some(file_id.to_owned()),
            locator,
            fraction: fraction.clamp(0.0, 1.0),
            finished: None,
        }
    }
}

/// `GET /api/ebooks/files/{id}/pages` (`ComicInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ComicInfo {
    pub pages: usize,
    pub right_to_left: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail() -> AudiobookDetail {
        AudiobookDetail {
            book: Audiobook {
                duration_seconds: 300.0,
                ..Default::default()
            },
            files: vec![
                AudiobookFile {
                    id: "a".into(),
                    offset_seconds: 0.0,
                    duration_seconds: 100.0,
                    native: true,
                    ..Default::default()
                },
                AudiobookFile {
                    id: "b".into(),
                    offset_seconds: 100.0,
                    duration_seconds: 200.0,
                    native: false,
                    ..Default::default()
                },
            ],
            chapters: vec![
                BookChapter {
                    title: "1".into(),
                    start_seconds: 0.0,
                },
                BookChapter {
                    title: "2".into(),
                    start_seconds: 150.0,
                },
            ],
            bookmarks: Vec::new(),
        }
    }

    #[test]
    fn locate_maps_book_time_to_files() {
        let d = detail();
        assert_eq!(d.locate(0.0), Some((0, 0.0)));
        assert_eq!(d.locate(99.0), Some((0, 99.0)));
        assert_eq!(d.locate(100.0), Some((1, 0.0)));
        assert_eq!(d.locate(250.0), Some((1, 150.0)));
        assert_eq!(d.locate(999.0), Some((1, 200.0)));
        assert_eq!(d.chapter_at(149.0), Some(0));
        assert_eq!(d.chapter_at(151.0), Some(1));
    }

    #[test]
    fn stream_path_sends_start_only_for_converted_files() {
        let d = detail();
        assert_eq!(
            d.files[0].stream_path(30.0),
            "/api/audiobooks/files/a/stream"
        );
        assert_eq!(
            d.files[1].stream_path(30.0),
            "/api/audiobooks/files/b/stream?start=30.0"
        );
    }

    #[test]
    fn resume_restarts_finished_books() {
        let mut d = detail();
        d.book.position_seconds = Some(120.0);
        assert_eq!(d.resume_at(), 120.0);
        d.book.finished = true;
        assert_eq!(d.resume_at(), 0.0);
    }

    #[test]
    fn progress_json() {
        let p = serde_json::to_value(AudiobookProgress::new(12.5, 9.0)).unwrap();
        assert_eq!(
            p,
            serde_json::json!({"position_seconds": 12.5, "speed": 3.0})
        );
        let p = serde_json::to_value(AudiobookProgress::mark(false, 50.0)).unwrap();
        assert_eq!(
            p,
            serde_json::json!({"position_seconds": 0.0, "finished": false})
        );
    }

    #[test]
    fn preferred_file_follows_progress_then_default() {
        let file = |id: &str| EbookFile {
            id: id.into(),
            ..Default::default()
        };
        let mut d = EbookDetail {
            files: vec![file("a"), file("b"), file("c")],
            ..Default::default()
        };
        assert_eq!(d.preferred_file().unwrap().id, "a");
        d.book.default_file_id = Some("b".into());
        assert_eq!(d.preferred_file().unwrap().id, "b");
        d.progress = Some(EbookPosition {
            file_id: Some("c".into()),
            ..Default::default()
        });
        assert_eq!(d.preferred_file().unwrap().id, "c");
    }

    #[test]
    fn convert_without_tool_is_download() {
        let f = EbookFile {
            reader: "convert".into(),
            convertible: false,
            ..Default::default()
        };
        assert_eq!(f.kind(), ReaderKind::Download);
    }
}
