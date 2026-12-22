//! Platform-independent core of the LisekMovie clients.
//!
//! This crate is shared by the desktop client and the Android client, so it
//! must not depend on any UI toolkit, media engine or OS facility. Anything
//! platform-specific (secret storage, config paths, playback) is reached
//! through traits that the application implements.
//!
//! Public API stability matters: other repositories build against it.

pub mod address;
pub mod books;
pub mod browse;
pub mod client;
pub mod client_info;
pub mod discovery;
pub mod download;
pub mod error;
pub mod files;
pub mod live;
pub mod models;
pub mod music;
pub mod plain;
pub mod playback;
pub mod reader;
pub mod remote;
pub mod reports;
pub mod secrets;
pub mod server;
pub mod session;
pub mod stream_proxy;
pub mod tls;
pub mod together;
pub mod updates;

pub use address::{AddressError, NetworkScope, Security, ServerAddress};
pub use books::{
    Audiobook, AudiobookDetail, AudiobookFile, AudiobookProgress, BookChapter, Bookmark,
    BooksQuery, ComicInfo, Ebook, EbookAnnotation, EbookDetail, EbookFile, EbookPosition,
    EbookProgress, ReaderKind,
};
pub use browse::{
    AudioOption, Chapter, Collection, Credit, Episode, FilmographyEntry, FlagsUpdate, HomeFeed,
    ImageResponse, ItemDetails, ItemFlags, Library, LibraryLetter, LibraryPage, LibraryQuery,
    LibraryRow, LibrarySort, MediaItem, Person, SearchResults, SeasonCard, SeasonPage,
    SubtitleOption, WatchState,
};
pub use client::ApiClient;
pub use client_info::ClientInfo;
pub use download::{DownloadEnd, DownloadTicket};
pub use error::{ApiError, ConnectionProblem, ErrorKind};
pub use files::{
    FileDifference, FileFacts, FileFlags, FileMark, FileMarks, FileStatus, ReuploadChange,
    ReuploadedItem,
};
pub use live::{GuideRow, LiveChannel, LiveKey, LiveProgram, LiveSession, LiveSource};
pub use models::{
    AvatarResponse, ClientHello, DeviceCodeStart, DevicePoll, Health, HelloVerdict, LoginResponse,
    Me, SessionToken, Status, SystemInfo, User,
};
pub use music::{
    Album, AlbumDetail, Artist, ArtistDetail, Genre, Lyrics, MusicHeartbeat, MusicQuery, Playlist,
    PlaylistDetail, Track,
};
pub use playback::{
    AudioTrack, ClientCapabilities, NextEpisode, PlaybackMode, PlaybackProgress, ProgressAck,
    ProgressEvent, StartRequest, StartResponse, SubtitleTrack, TrickplayManifest, TrickplayTile,
};
pub use reports::{BugReport, ReportCategory, ReportCreated, Screenshot};
pub use secrets::{SecretError, SecretStore};
pub use server::{
    ApiLevel, Attempt, ConnectError, ServerIdentity, ServerProbe, connect, probe, probe_pinned,
};
pub use session::{Session, TokenKeeper, Tokens};
pub use stream_proxy::StreamProxy;
pub use tls::CertificateIssue;

/// Version of this crate (and of the desktop client built from this workspace).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Compiles the example in README.md as a doctest, so it cannot go stale.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
