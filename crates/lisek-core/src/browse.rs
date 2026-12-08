//! Browsing models: home feed, libraries, item details, seasons, search.
//!
//! Field names follow the server's JSON (`docs/SERVER_API.md` §4, §5, §7).
//! Every field that a server could leave out has a default, so an older or
//! newer server does not break decoding. Image fields (`*_url`) are
//! server-relative paths; fetch them with [`crate::ApiClient::image`].

use serde::{Deserialize, Serialize};

/// A card: film, series, episode or collection (`MediaItemResponse`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    /// `movie`, `series`, `episode`, `collection`, ...
    pub item_type: String,
    pub year: Option<i32>,
    pub overview: Option<String>,
    pub poster_url: String,
    pub backdrop_url: String,
    pub logo_url: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// Number of films in a collection card.
    pub item_count: Option<i64>,
    pub badge: Option<String>,
    pub certification: Option<String>,
    pub age_rating: Option<i32>,
}

impl MediaItem {
    /// Whether this card opens a series (seasons and episodes).
    pub fn is_series(&self) -> bool {
        matches!(self.item_type.as_str(), "series" | "tv_show" | "show")
    }

    /// Whether this card is a collection of films.
    pub fn is_collection(&self) -> bool {
        self.item_type == "collection"
    }
}

/// `GET /api/home`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeFeed {
    pub hero: Option<MediaItem>,
    pub top10: Vec<MediaItem>,
    pub recently_added: Vec<MediaItem>,
    pub recommended: Vec<MediaItem>,
    pub popular: Vec<MediaItem>,
}

/// One entry of `GET /api/me/list`: the viewer's per-item state, newest first.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchState {
    pub id: String,
    pub title: String,
    pub item_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub position_seconds: f64,
    pub duration_seconds: Option<f64>,
    pub watched: bool,
    pub favorite: bool,
}

impl WatchState {
    /// Started but not finished: what the "Continue watching" row shows.
    pub fn in_progress(&self) -> bool {
        !self.watched && self.position_seconds > 0.0
    }

    /// Progress from 0 to 1, when the duration is known.
    pub fn progress(&self) -> Option<f32> {
        let duration = self.duration_seconds.filter(|d| *d > 0.0)?;
        Some((self.position_seconds / duration).clamp(0.0, 1.0) as f32)
    }
}

/// `GET /api/libraries` entry.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub id: String,
    pub name: String,
    /// `movies`, `tv_shows`, `music`, `audiobooks`, `ebooks`, `concerts`.
    pub library_type: String,
    pub subtitle: Option<String>,
    pub subtitle_in_nav: bool,
}

impl Library {
    /// Libraries this client can browse as a poster grid (films and series).
    pub fn is_video(&self) -> bool {
        matches!(
            self.library_type.as_str(),
            "movies" | "tv_shows" | "concerts"
        )
    }
}

/// Sort order of a library grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum LibrarySort {
    #[default]
    TitleAsc,
    TitleDesc,
    Recent,
}

impl LibrarySort {
    /// Value of the `sort` query parameter.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TitleAsc => "title_asc",
            Self::TitleDesc => "title_desc",
            Self::Recent => "recent",
        }
    }
}

/// Query of `GET /api/libraries/{id}/items`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryQuery {
    /// Page number, from 1.
    pub page: u32,
    /// Items per page (server default 100, maximum 200). 0 means the default.
    pub page_size: u32,
    pub sort: LibrarySort,
    /// One ASCII letter, or `#` for titles that start with something else.
    pub letter: Option<String>,
    /// Title substring.
    pub q: Option<String>,
}

/// `GET /api/libraries/{id}/items`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryPage {
    pub library: Library,
    pub items: Vec<MediaItem>,
    pub page: u32,
    pub page_size: u32,
    pub total: u64,
}

impl LibraryPage {
    /// Whether another page follows this one.
    pub fn has_more(&self) -> bool {
        u64::from(self.page.max(1)) * u64::from(self.page_size.max(1)) < self.total
    }
}

/// One entry of the alpha picker: the first index of titles with `letter`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryLetter {
    pub letter: String,
    pub index: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LettersResponse {
    pub letters: Vec<LibraryLetter>,
}

/// Rows of a library page (`recent`, `popular`, `recommended`, `collections`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryRow {
    Recent,
    Popular,
    Recommended,
    Collections,
}

impl LibraryRow {
    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Popular => "popular",
            Self::Recommended => "recommended",
            Self::Collections => "collections",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RowResponse {
    pub items: Vec<MediaItem>,
}

/// A director or writer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CrewMember {
    pub name: String,
    pub person_id: Option<String>,
}

/// An audio track the player can pick.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioOption {
    pub index: i64,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<i64>,
    pub is_default: bool,
}

/// A subtitle track the player can pick.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleOption {
    pub id: String,
    pub kind: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub external: bool,
    pub forced: bool,
    pub is_default: bool,
}

/// Video stream summary, e.g. "4K HDR10 HEVC".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSummary {
    pub label: String,
    pub resolution: Option<String>,
    pub hdr: Option<String>,
    pub codec: Option<String>,
}

/// A named link (IMDb, TMDB, ...).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NamedLink {
    pub name: String,
    pub url: String,
}

/// `GET /api/media/{id}/details`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemDetails {
    pub original_title: Option<String>,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub runtime_minutes: Option<i64>,
    pub rating: Option<f64>,
    pub directors: Vec<CrewMember>,
    pub writers: Vec<CrewMember>,
    pub studios: Vec<String>,
    pub tags: Vec<String>,
    pub external_links: Vec<NamedLink>,
    pub audio_tracks: Vec<AudioOption>,
    pub subtitle_tracks: Vec<SubtitleOption>,
    pub default_audio_index: Option<i64>,
    pub video: Option<VideoSummary>,
    pub chapters: Vec<Chapter>,
    /// `true`: the file has no chapters and `chapters` are evenly spaced scenes.
    pub chapters_generated: bool,
}

/// One credit of `GET /api/media/{id}/people`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Credit {
    pub person_id: String,
    pub name: String,
    /// `actor`, `director`, `writer`, ...
    pub role: String,
    pub character: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PeopleResponse {
    pub items: Vec<Credit>,
}

/// One season card of `GET /api/media/{id}/season-cards`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SeasonCard {
    pub season: i32,
    pub name: Option<String>,
    pub air_year: Option<i32>,
    pub episode_count: u32,
    pub unwatched_count: u32,
    pub favorite: bool,
    pub poster_url: String,
    /// Episode to play from this card.
    pub play_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SeasonCardsResponse {
    pub items: Vec<SeasonCard>,
}

/// One episode row of a season page.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Episode {
    pub id: String,
    pub episode: i32,
    /// Last episode of a double episode (`E01-E02`).
    pub end_episode: Option<i32>,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub duration_seconds: Option<f64>,
    pub position_seconds: f64,
    pub rating: Option<f64>,
    pub watched: bool,
    pub favorite: bool,
    pub thumb_url: String,
}

impl Episode {
    /// "E3" or "E1-E2".
    pub fn number(&self) -> String {
        match self.end_episode {
            Some(end) if end > self.episode => format!("E{}-E{}", self.episode, end),
            _ => format!("E{}", self.episode),
        }
    }

    /// Progress from 0 to 1 when started and not finished.
    pub fn progress(&self) -> Option<f32> {
        if self.watched || self.position_seconds <= 0.0 {
            return None;
        }
        let duration = self
            .duration_seconds
            .or(self.runtime_minutes.map(|m| m as f64 * 60.0))
            .filter(|d| *d > 0.0)?;
        Some((self.position_seconds / duration).clamp(0.0, 1.0) as f32)
    }
}

/// `GET /api/media/{id}/seasons/{n}/episodes`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SeasonPage {
    pub season: i32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub air_year: Option<i32>,
    pub poster_url: String,
    pub episodes: Vec<Episode>,
}

/// `GET /api/collections/{id}` and `GET /api/media/{id}/collection`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub item_count: u32,
    pub first_year: Option<i32>,
    pub last_year: Option<i32>,
    pub poster_url: String,
    pub backdrop_url: String,
    pub items: Vec<MediaItem>,
}

/// A chapter of a film or episode (`ChapterResponse`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chapter {
    pub index: u32,
    pub start_seconds: f64,
    /// The file's own name; `None` for numbered or generated chapters.
    pub title: Option<String>,
    pub image_url: String,
}

/// The viewer's flags of one item (`GET /api/media/{id}/state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemFlags {
    pub watched: bool,
    pub favorite: bool,
}

/// A change of flags (`FlagsRequest`): `None` leaves a flag as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FlagsUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watched: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
}

impl FlagsUpdate {
    pub fn watched(value: bool) -> Self {
        Self {
            watched: Some(value),
            favorite: None,
        }
    }

    pub fn favorite(value: bool) -> Self {
        Self {
            watched: None,
            favorite: Some(value),
        }
    }
}

/// `GET /api/people/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub biography: Option<String>,
    pub birth_date: Option<String>,
    pub death_date: Option<String>,
    /// Age today, or at death.
    pub age: Option<i32>,
    pub birth_place: Option<String>,
    pub image_url: Option<String>,
    pub imdb_url: Option<String>,
    pub tmdb_url: Option<String>,
    /// Titles of this server crediting them, newest first.
    pub filmography: Vec<FilmographyEntry>,
}

/// One title of a person's filmography.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmographyEntry {
    pub item: MediaItem,
    /// `Actor`, `Director`, `Writer`.
    pub roles: Vec<String>,
    pub character: Option<String>,
}

/// An episode found by search.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpisodeHit {
    pub id: String,
    pub title: String,
    pub series_title: String,
    pub season: i32,
    pub episode: i32,
    pub thumb_url: String,
}

/// A person found by search.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonHit {
    pub person_id: String,
    pub name: String,
    pub role: String,
    pub character: Option<String>,
    pub image_url: Option<String>,
}

/// `GET /api/search`. Music and book results are kept as raw JSON until the
/// client has screens for them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchResults {
    pub query: String,
    pub movies: Vec<MediaItem>,
    pub series: Vec<MediaItem>,
    pub episodes: Vec<EpisodeHit>,
    pub collections: Vec<MediaItem>,
    pub people: Vec<PersonHit>,
    pub artists: Vec<serde_json::Value>,
    pub albums: Vec<serde_json::Value>,
    pub tracks: Vec<serde_json::Value>,
    pub audiobooks: Vec<serde_json::Value>,
    pub ebooks: Vec<serde_json::Value>,
}

impl SearchResults {
    /// No film, series, episode, collection or person matched.
    pub fn is_empty(&self) -> bool {
        self.movies.is_empty()
            && self.series.is_empty()
            && self.episodes.is_empty()
            && self.collections.is_empty()
            && self.people.is_empty()
    }
}

/// Shortest and longest query `GET /api/search` accepts (in characters).
pub const SEARCH_QUERY_CHARS: std::ops::RangeInclusive<usize> = 2..=100;

/// An image fetched with [`crate::ApiClient::image`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageResponse {
    /// New bytes, with the validator to send next time.
    Fresh {
        bytes: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    /// `304 Not Modified`: the cached copy is still valid.
    NotModified,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_item_tolerates_missing_and_null_fields() {
        let item: MediaItem =
            serde_json::from_str(r#"{"id":"1","title":"A","item_type":"movie","year":null}"#)
                .unwrap();
        assert_eq!(item.title, "A");
        assert!(item.year.is_none());
        assert!(item.poster_url.is_empty());
    }

    #[test]
    fn watch_state_progress() {
        let s = WatchState {
            position_seconds: 30.0,
            duration_seconds: Some(120.0),
            ..Default::default()
        };
        assert!(s.in_progress());
        assert_eq!(s.progress(), Some(0.25));
    }

    #[test]
    fn library_page_has_more() {
        let page = LibraryPage {
            page: 1,
            page_size: 100,
            total: 150,
            ..Default::default()
        };
        assert!(page.has_more());
        let last = LibraryPage { page: 2, ..page };
        assert!(!last.has_more());
    }

    #[test]
    fn episode_number_and_progress() {
        let e = Episode {
            episode: 1,
            end_episode: Some(2),
            position_seconds: 600.0,
            runtime_minutes: Some(40),
            ..Default::default()
        };
        assert_eq!(e.number(), "E1-E2");
        assert_eq!(e.progress(), Some(0.25));
    }
}
