//! Music library pages (M6): albums, artists, tracks, genres, playlists and
//! liked tracks of one music library, with album, artist, genre and playlist
//! details. Playlists can be created, renamed, deleted and edited (add and
//! remove tracks), as in the web panel.
//!
//! The page only browses. Playing goes to the app's [`crate::audio`] player
//! through [`Message::Play`] and [`Message::Enqueue`], which the app
//! intercepts, so music keeps playing while the user browses elsewhere.

use std::time::Duration;

use iced::widget::{
    Column, Row, Space, button, column, container, image, operation, row, text, text_input,
};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{
    Album, AlbumDetail, ApiClient, ApiError, Artist, ArtistDetail, Genre, Library, MusicQuery,
    Playlist, PlaylistDetail, Track,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::i18n::{Lang, tr};
use crate::images::{Images, Shape};

const COVER: f32 = 168.0;
const LIST_LIMIT: u32 = 500;
const FILTER_DELAY: Duration = Duration::from_millis(300);
/// The playlist name field (new playlist, rename); focused when opened.
const NAME_INPUT: &str = "music-playlist-name";

/// Lists of a music library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Albums,
    Artists,
    Tracks,
    Genres,
    Playlists,
    Liked,
}

#[derive(Debug, Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum List {
    Albums(Vec<Album>),
    Artists(Vec<Artist>),
    Tracks(Vec<Track>),
    Genres(Vec<Genre>),
    Playlists(Vec<Playlist>),
}

/// Albums and tracks of one genre.
#[derive(Debug, Clone)]
pub struct GenreDetail {
    albums: Vec<Album>,
    tracks: Vec<Track>,
}

#[derive(Debug, Clone)]
enum Detail {
    Album(Load<AlbumDetail>),
    Artist(Load<ArtistDetail>),
    Genre(String, Load<GenreDetail>),
    Playlist(Load<PlaylistDetail>),
}

/// The "add to playlist" chooser, shown under the track (or the buttons)
/// it was opened from.
#[derive(Debug, Clone)]
struct Picker {
    /// Index of the track in the shown list; `None`: all shown tracks.
    at: Option<usize>,
    track_ids: Vec<String>,
    playlists: Load<Vec<Playlist>>,
    /// Name of a new playlist to create with these tracks.
    new_name: String,
    busy: bool,
}

/// Editing of the open playlist.
#[derive(Debug, Clone, Default)]
struct PlaylistEdit {
    /// `Some`: the rename field is open.
    rename: Option<String>,
    confirm_delete: bool,
    busy: bool,
}

/// Messages of the music pages.
#[derive(Debug, Clone)]
pub enum Message {
    Tab(Tab),
    Filter(String),
    FilterFire(u64),
    ListLoaded(Tab, u64, Box<Result<List, ApiError>>),
    OpenAlbum(String),
    OpenArtist(String),
    OpenPlaylist(String),
    AlbumLoaded(String, Box<Result<AlbumDetail, ApiError>>),
    ArtistLoaded(String, Box<Result<ArtistDetail, ApiError>>),
    PlaylistLoaded(String, Box<Result<PlaylistDetail, ApiError>>),
    CloseDetail,
    /// Play the shown tracks from this index.
    PlayFrom(usize),
    /// Play the shown tracks in random order.
    ShuffleAll,
    /// Queue the shown tracks (`None`: all).
    EnqueueShown(Option<usize>),
    /// To the app: play these tracks from this index.
    Play(Vec<Track>, usize),
    /// To the app: append to the queue.
    Enqueue(Vec<Track>),
    Like(String, bool),
    Liked(String, bool, Box<Result<(), ApiError>>),
    OpenGenre(String),
    GenreLoaded(String, Box<Result<GenreDetail, ApiError>>),
    // Playlists.
    /// Opens the "new playlist" field on the playlists tab.
    NewPlaylist,
    NewPlaylistName(String),
    CreatePlaylist,
    PlaylistCreated(Box<Result<String, ApiError>>),
    CancelNewPlaylist,
    RenameStart,
    RenameInput(String),
    RenameSave,
    RenameCancel,
    DeleteAsk(bool),
    DeleteConfirm,
    PlaylistDeleted(String, Box<Result<(), ApiError>>),
    /// Remove the track at this index from the open playlist.
    RemoveFromPlaylist(usize),
    /// The open playlist was changed on the server (reload it).
    PlaylistSaved(String, Box<Result<(), ApiError>>),
    /// Open the "add to playlist" chooser for the track at this index
    /// (`None`: all shown tracks).
    PickPlaylist(Option<usize>),
    PickerLoaded(Box<Result<Vec<Playlist>, ApiError>>),
    PickerName(String),
    /// Add the picked tracks to this playlist (id, name).
    AddToPlaylist(String, String),
    /// Create a playlist with the picker's name and the picked tracks.
    AddToNewPlaylist,
    AddedToPlaylist(String, Box<Result<(), ApiError>>),
    ClosePicker,
}

/// One music library.
#[derive(Debug, Clone)]
pub struct MusicPage {
    client: ApiClient,
    library: Library,
    tab: Tab,
    filter: String,
    /// Bumped on every list request; only the latest answer is kept.
    seq: u64,
    list: Load<List>,
    detail: Option<Detail>,
    /// Id of the album, artist or playlist in `detail`.
    detail_id: String,
    pub error: Option<String>,
    /// A short confirmation, e.g. "Added to Road trip".
    info: Option<String>,
    /// `Some`: the "new playlist" name field on the playlists tab.
    new_playlist: Option<String>,
    picker: Option<Picker>,
    edit: PlaylistEdit,
    lang: Lang,
}

impl MusicPage {
    pub fn open(lang: Lang, client: ApiClient, library: Library) -> (Self, Task<Message>) {
        let mut page = Self {
            client,
            library,
            tab: Tab::Albums,
            filter: String::new(),
            seq: 0,
            list: Load::Loading,
            detail: None,
            detail_id: String::new(),
            error: None,
            info: None,
            new_playlist: None,
            picker: None,
            edit: PlaylistEdit::default(),
            lang,
        };
        let task = page.load_list();
        (page, task)
    }

    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn library_id(&self) -> &str {
        &self.library.id
    }

    pub fn reload(&mut self) -> Task<Message> {
        self.detail = None;
        self.picker = None;
        self.load_list()
    }

    fn load_list(&mut self) -> Task<Message> {
        self.seq += 1;
        self.list = Load::Loading;
        let (seq, tab) = (self.seq, self.tab);
        let client = self.client.clone();
        let library = self.library.id.clone();
        let query = MusicQuery {
            q: Some(self.filter.clone()),
            limit: Some(LIST_LIMIT),
            ..Default::default()
        };
        Task::perform(
            async move {
                Ok(match tab {
                    Tab::Albums => List::Albums(client.music_albums(&library, &query).await?),
                    Tab::Artists => List::Artists(client.music_artists(&library, &query).await?),
                    Tab::Tracks => List::Tracks(client.music_tracks(&library, &query).await?),
                    Tab::Genres => List::Genres(client.music_genres(&library).await?),
                    Tab::Playlists => List::Playlists(client.playlists().await?),
                    Tab::Liked => List::Tracks(client.liked_tracks().await?),
                })
            },
            move |r| Message::ListLoaded(tab, seq, Box::new(r)),
        )
    }

    /// Handles a message; returns a task and the images to fetch.
    /// `Play` and `Enqueue` are handled by the app.
    pub fn update(&mut self, message: Message) -> (Task<Message>, Vec<(String, Shape)>) {
        let none = (Task::none(), Vec::new());
        if !matches!(
            message,
            Message::ListLoaded(..)
                | Message::FilterFire(_)
                | Message::PickerLoaded(_)
                | Message::GenreLoaded(..)
                | Message::AlbumLoaded(..)
                | Message::ArtistLoaded(..)
                | Message::PlaylistLoaded(..)
                | Message::Play(..)
                | Message::Enqueue(_)
        ) {
            self.info = None;
        }
        match message {
            Message::Play(..) | Message::Enqueue(_) => none,
            Message::PlayFrom(index) => match self.visible_tracks() {
                Some(tracks) if index < tracks.len() => (
                    Task::done(Message::Play(tracks.to_vec(), index)),
                    Vec::new(),
                ),
                _ => none,
            },
            Message::ShuffleAll => match self.visible_tracks() {
                Some(tracks) if !tracks.is_empty() => {
                    let mut tracks = tracks.to_vec();
                    shuffle(&mut tracks);
                    (Task::done(Message::Play(tracks, 0)), Vec::new())
                }
                _ => none,
            },
            Message::EnqueueShown(index) => match self.visible_tracks() {
                Some(tracks) => {
                    let picked = match index {
                        Some(i) => tracks.get(i).cloned().into_iter().collect(),
                        None => tracks.to_vec(),
                    };
                    (Task::done(Message::Enqueue(picked)), Vec::new())
                }
                None => none,
            },
            Message::Tab(tab) => {
                self.tab = tab;
                self.detail = None;
                self.picker = None;
                self.new_playlist = None;
                (self.load_list(), Vec::new())
            }
            Message::Filter(value) => {
                self.filter = value;
                self.seq += 1;
                let seq = self.seq;
                (
                    Task::perform(crate::app::sleep(FILTER_DELAY), move |()| {
                        Message::FilterFire(seq)
                    }),
                    Vec::new(),
                )
            }
            // Genres are filtered on screen; the server has no genre search.
            Message::FilterFire(_) if self.tab == Tab::Genres => none,
            Message::FilterFire(seq) if seq == self.seq => (self.load_list(), Vec::new()),
            Message::FilterFire(_) => none,
            Message::ListLoaded(tab, seq, result) => {
                if tab != self.tab || seq != self.seq {
                    return none;
                }
                match *result {
                    Ok(list) => {
                        let images = list_images(&list);
                        self.list = Load::Ready(list);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        self.list = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::OpenAlbum(id) => {
                self.picker = None;
                self.detail = Some(Detail::Album(Load::Loading));
                self.detail_id = id.clone();
                let client = self.client.clone();
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.album(&id).await }
                        },
                        move |r| Message::AlbumLoaded(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::OpenArtist(id) => {
                self.picker = None;
                self.detail = Some(Detail::Artist(Load::Loading));
                self.detail_id = id.clone();
                let client = self.client.clone();
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.artist(&id).await }
                        },
                        move |r| Message::ArtistLoaded(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::OpenPlaylist(id) => {
                self.picker = None;
                self.edit = PlaylistEdit::default();
                self.detail = Some(Detail::Playlist(Load::Loading));
                self.detail_id = id.clone();
                (self.load_playlist(id), Vec::new())
            }
            Message::AlbumLoaded(id, result) => {
                if id != self.detail_id {
                    return none;
                }
                let Some(Detail::Album(load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(album) => {
                        let images = album
                            .album
                            .cover_url()
                            .map(|c| vec![(c, Shape::Square)])
                            .unwrap_or_default();
                        *load = Load::Ready(album);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::ArtistLoaded(id, result) => {
                if id != self.detail_id {
                    return none;
                }
                let Some(Detail::Artist(load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(artist) => {
                        let images = artist
                            .albums
                            .iter()
                            .chain(&artist.appears_on)
                            .filter_map(Album::cover_url)
                            .map(|c| (c, Shape::Square))
                            .collect();
                        *load = Load::Ready(artist);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::PlaylistLoaded(id, result) => {
                if id != self.detail_id {
                    return none;
                }
                let Some(Detail::Playlist(load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(playlist) => {
                        let images = track_images(&playlist.tracks);
                        *load = Load::Ready(playlist);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::CloseDetail => {
                self.detail = None;
                self.picker = None;
                // Track counts or names may have changed.
                if self.tab == Tab::Playlists {
                    return (self.load_list(), Vec::new());
                }
                none
            }
            Message::OpenGenre(name) => {
                self.picker = None;
                self.detail = Some(Detail::Genre(name.clone(), Load::Loading));
                self.detail_id = name.clone();
                let client = self.client.clone();
                let library = self.library.id.clone();
                let query = MusicQuery {
                    genre: Some(name.clone()),
                    limit: Some(LIST_LIMIT),
                    ..Default::default()
                };
                (
                    Task::perform(
                        async move {
                            let albums = client.music_albums(&library, &query).await?;
                            let tracks = client.music_tracks(&library, &query).await?;
                            Ok(GenreDetail { albums, tracks })
                        },
                        move |r| Message::GenreLoaded(name.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::GenreLoaded(name, result) => {
                if name != self.detail_id {
                    return none;
                }
                let Some(Detail::Genre(_, load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(genre) => {
                        let mut images = list_images(&List::Albums(genre.albums.clone()));
                        images.extend(track_images(&genre.tracks));
                        *load = Load::Ready(genre);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::NewPlaylist => {
                self.new_playlist = Some(String::new());
                (operation::focus(NAME_INPUT), Vec::new())
            }
            Message::NewPlaylistName(name) => {
                self.new_playlist = Some(name);
                none
            }
            Message::CancelNewPlaylist => {
                self.new_playlist = None;
                none
            }
            Message::CreatePlaylist => {
                let Some(name) = self.new_playlist.as_deref().map(str::trim) else {
                    return none;
                };
                if name.is_empty() {
                    return none;
                }
                let client = self.client.clone();
                let name = name.to_owned();
                (
                    Task::perform(
                        async move { client.create_playlist(&name, &[]).await },
                        |r| Message::PlaylistCreated(Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::PlaylistCreated(result) => match *result {
                Ok(_) => {
                    self.new_playlist = None;
                    (self.load_list(), Vec::new())
                }
                Err(e) => {
                    self.error = Some(e.to_string());
                    none
                }
            },
            Message::RenameStart => {
                if let Some(Detail::Playlist(Load::Ready(p))) = &self.detail {
                    self.edit.rename = Some(p.name.clone());
                    self.edit.confirm_delete = false;
                    return (operation::focus(NAME_INPUT), Vec::new());
                }
                none
            }
            Message::RenameInput(name) => {
                if self.edit.rename.is_some() {
                    self.edit.rename = Some(name);
                }
                none
            }
            Message::RenameCancel => {
                self.edit.rename = None;
                none
            }
            Message::RenameSave => {
                let Some(name) = self.edit.rename.as_deref().map(|n| n.trim().to_owned()) else {
                    return none;
                };
                if name.is_empty() || self.edit.busy {
                    return none;
                }
                let Some(Detail::Playlist(Load::Ready(p))) = &mut self.detail else {
                    return none;
                };
                p.name = name.clone();
                self.edit.rename = None;
                self.edit.busy = true;
                let (client, id) = (self.client.clone(), p.id.clone());
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.update_playlist(&id, Some(&name), None).await }
                        },
                        move |r| Message::PlaylistSaved(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::DeleteAsk(ask) => {
                self.edit.confirm_delete = ask;
                self.edit.rename = None;
                none
            }
            Message::DeleteConfirm => {
                let Some(Detail::Playlist(Load::Ready(p))) = &self.detail else {
                    return none;
                };
                self.edit.busy = true;
                let (client, id) = (self.client.clone(), p.id.clone());
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.delete_playlist(&id).await }
                        },
                        move |r| Message::PlaylistDeleted(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::PlaylistDeleted(id, result) => {
                self.edit = PlaylistEdit::default();
                match *result {
                    Ok(()) => {
                        if self.detail_id == id {
                            self.detail = None;
                        }
                        (self.load_list(), Vec::new())
                    }
                    Err(e) => {
                        self.error = Some(e.to_string());
                        none
                    }
                }
            }
            Message::RemoveFromPlaylist(index) => {
                if self.edit.busy {
                    return none;
                }
                let Some(Detail::Playlist(Load::Ready(p))) = &mut self.detail else {
                    return none;
                };
                if index >= p.tracks.len() {
                    return none;
                }
                p.tracks.remove(index);
                self.edit.busy = true;
                let ids: Vec<String> = p.tracks.iter().map(|t| t.id.clone()).collect();
                let (client, id) = (self.client.clone(), p.id.clone());
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.update_playlist(&id, None, Some(&ids)).await }
                        },
                        move |r| Message::PlaylistSaved(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::PlaylistSaved(id, result) => {
                self.edit.busy = false;
                if let Err(e) = *result {
                    self.error = Some(e.to_string());
                    // Show what the server has.
                    if self.detail_id == id {
                        return (self.load_playlist(id), Vec::new());
                    }
                }
                none
            }
            Message::PickPlaylist(at) => {
                if self.picker.as_ref().is_some_and(|p| p.at == at) {
                    self.picker = None;
                    return none;
                }
                let Some(tracks) = self.visible_tracks() else {
                    return none;
                };
                let track_ids: Vec<String> = match at {
                    Some(i) => tracks.get(i).map(|t| t.id.clone()).into_iter().collect(),
                    None => tracks.iter().map(|t| t.id.clone()).collect(),
                };
                if track_ids.is_empty() {
                    return none;
                }
                self.picker = Some(Picker {
                    at,
                    track_ids,
                    playlists: Load::Loading,
                    new_name: String::new(),
                    busy: false,
                });
                let client = self.client.clone();
                (
                    Task::perform(async move { client.playlists().await }, |r| {
                        Message::PickerLoaded(Box::new(r))
                    }),
                    Vec::new(),
                )
            }
            Message::PickerLoaded(result) => {
                if let Some(picker) = &mut self.picker {
                    picker.playlists = match *result {
                        Ok(list) => Load::Ready(list),
                        Err(e) => Load::Failed(e.to_string()),
                    };
                }
                none
            }
            Message::PickerName(name) => {
                if let Some(picker) = &mut self.picker {
                    picker.new_name = name;
                }
                none
            }
            Message::ClosePicker => {
                self.picker = None;
                none
            }
            Message::AddToPlaylist(id, name) => {
                let Some(picker) = &mut self.picker else {
                    return none;
                };
                if picker.busy {
                    return none;
                }
                picker.busy = true;
                let (client, ids) = (self.client.clone(), picker.track_ids.clone());
                (
                    Task::perform(
                        async move { client.add_to_playlist(&id, &ids).await },
                        move |r| Message::AddedToPlaylist(name.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::AddToNewPlaylist => {
                let Some(picker) = &mut self.picker else {
                    return none;
                };
                let name = picker.new_name.trim().to_owned();
                if name.is_empty() || picker.busy {
                    return none;
                }
                picker.busy = true;
                let (client, ids) = (self.client.clone(), picker.track_ids.clone());
                (
                    Task::perform(
                        {
                            let name = name.clone();
                            async move { client.create_playlist(&name, &ids).await.map(|_| ()) }
                        },
                        move |r| Message::AddedToPlaylist(name.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::AddedToPlaylist(name, result) => {
                match *result {
                    Ok(()) => {
                        self.picker = None;
                        self.info = Some(format!("{} {name}", tr(self.lang, "music.added_to")));
                        // The open playlist may be the one that grew.
                        if let Some(Detail::Playlist(Load::Ready(p))) = &self.detail
                            && p.name == name
                        {
                            let id = p.id.clone();
                            return (self.load_playlist(id), Vec::new());
                        }
                        if self.tab == Tab::Playlists && self.detail.is_none() {
                            return (self.load_list(), Vec::new());
                        }
                    }
                    Err(e) => {
                        if let Some(picker) = &mut self.picker {
                            picker.busy = false;
                        }
                        self.error = Some(e.to_string());
                    }
                }
                none
            }
            Message::Like(id, liked) => {
                self.set_liked(&id, liked);
                let client = self.client.clone();
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.like_track(&id, liked).await }
                        },
                        move |r| Message::Liked(id.clone(), liked, Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::Liked(id, liked, result) => {
                if let Err(e) = *result {
                    self.set_liked(&id, !liked);
                    self.error = Some(e.to_string());
                }
                none
            }
        }
    }

    fn load_playlist(&self, id: String) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(
            {
                let id = id.clone();
                async move { client.playlist(&id).await }
            },
            move |r| Message::PlaylistLoaded(id.clone(), Box::new(r)),
        )
    }

    /// The track list on screen (album, top tracks, playlist or list).
    fn visible_tracks(&self) -> Option<&[Track]> {
        match &self.detail {
            Some(Detail::Album(Load::Ready(a))) => Some(&a.tracks),
            Some(Detail::Artist(Load::Ready(a))) => Some(&a.top_tracks),
            Some(Detail::Genre(_, Load::Ready(g))) => Some(&g.tracks),
            Some(Detail::Playlist(Load::Ready(p))) => Some(&p.tracks),
            Some(_) => None,
            None => match &self.list {
                Load::Ready(List::Tracks(tracks)) => Some(tracks),
                _ => None,
            },
        }
    }

    /// Updates the like flag of a track everywhere it is shown.
    fn set_liked(&mut self, id: &str, liked: bool) {
        let fix = |tracks: &mut Vec<Track>| {
            for t in tracks.iter_mut().filter(|t| t.id == id) {
                t.liked = liked;
            }
        };
        if let Load::Ready(List::Tracks(tracks)) = &mut self.list {
            fix(tracks);
        }
        match &mut self.detail {
            Some(Detail::Album(Load::Ready(a))) => fix(&mut a.tracks),
            Some(Detail::Artist(Load::Ready(a))) => fix(&mut a.top_tracks),
            Some(Detail::Playlist(Load::Ready(p))) => fix(&mut p.tracks),
            Some(Detail::Genre(_, Load::Ready(g))) => fix(&mut g.tracks),
            _ => {}
        }
    }

    // ---- view --------------------------------------------------------------

    pub fn view<'a>(&'a self, lang: Lang, images: &'a Images) -> Element<'a, Message> {
        let t = |key| tr(lang, key);
        let mut page = Column::new().spacing(gap::S6);
        if let Some(error) = &self.error {
            page = page.push(text(error.as_str()).size(font::SM).color(color::ERROR));
        }
        if let Some(info) = &self.info {
            page = page.push(text(info.as_str()).size(font::SM).color(color::GOLD));
        }
        let tracks = |tracks: &'a [Track], show_album: bool, removable: bool| {
            track_list(TrackList {
                lang,
                tracks,
                show_album,
                removable,
                picker: self.picker.as_ref(),
            })
        };
        let buttons = |list: &'a [Track]| play_buttons(lang, list, self.picker.as_ref());
        if let Some(detail) = &self.detail {
            page = page.push(
                button(
                    row![
                        widget::icon(Icon::Back, 16.0, color::TEXT_BODY),
                        text(t("common.back")).size(font::SM)
                    ]
                    .spacing(gap::S2)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([gap::S1, gap::S2]))
                .style(style::button_nav(false))
                .on_press(Message::CloseDetail),
            );
            page = page.push(match detail {
                Detail::Album(load) => match load {
                    Load::Ready(album) => {
                        album_view(lang, images, album, buttons(&album.tracks), {
                            tracks(&album.tracks, false, false)
                        })
                    }
                    other => status(lang, other),
                },
                Detail::Artist(load) => match load {
                    Load::Ready(artist) => artist_view(
                        lang,
                        images,
                        artist,
                        buttons(&artist.top_tracks),
                        tracks(&artist.top_tracks, true, false),
                    ),
                    other => status(lang, other),
                },
                Detail::Genre(name, load) => {
                    let mut genre = column![widget::page_title(name.as_str())].spacing(gap::S6);
                    match load {
                        Load::Ready(g) => {
                            if !g.albums.is_empty() {
                                genre = genre.push(
                                    column![
                                        widget::section_title(t("music.albums")),
                                        album_grid(images, &g.albums)
                                    ]
                                    .spacing(gap::S3),
                                );
                            }
                            genre = genre.push(
                                column![
                                    widget::section_title(t("music.tracks")),
                                    buttons(&g.tracks),
                                    tracks(&g.tracks, true, false),
                                ]
                                .spacing(gap::S3),
                            );
                        }
                        other => genre = genre.push(status(lang, other)),
                    }
                    genre.into()
                }
                Detail::Playlist(load) => match load {
                    Load::Ready(p) => {
                        let header =
                            column![self.playlist_title(p), buttons(&p.tracks),].spacing(gap::S3);
                        let body: Element<'a, Message> = if p.tracks.is_empty() {
                            widget::muted(t("music.playlist_empty")).into()
                        } else {
                            tracks(&p.tracks, true, true)
                        };
                        column![header, body].spacing(gap::S4).into()
                    }
                    other => status(lang, other),
                },
            });
            return page.into();
        }

        let tabs = Row::with_children(
            [
                (Tab::Albums, "music.albums"),
                (Tab::Artists, "music.artists"),
                (Tab::Tracks, "music.tracks"),
                (Tab::Genres, "music.genres"),
                (Tab::Playlists, "music.playlists"),
                (Tab::Liked, "music.liked"),
            ]
            .into_iter()
            .map(|(tab, key)| {
                button(text(t(key)).size(font::SM))
                    .padding(Padding::from([gap::S1, gap::S3]))
                    .style(style::button_chip(tab == self.tab))
                    .on_press(Message::Tab(tab))
                    .into()
            }),
        )
        .spacing(gap::S2);
        let mut controls = row![tabs, Space::new().width(Length::Fill)]
            .spacing(gap::S3)
            .align_y(Alignment::Center);
        if matches!(
            self.tab,
            Tab::Albums | Tab::Artists | Tab::Tracks | Tab::Genres
        ) {
            controls = controls.push(
                text_input(t("music.filter"), &self.filter)
                    .on_input(Message::Filter)
                    .style(style::input)
                    .padding(gap::S2)
                    .size(font::SM)
                    .width(Length::Fixed(260.0)),
            );
        }
        page = page
            .push(widget::page_title(self.library.name.as_str()))
            .push(controls);
        if self.tab == Tab::Playlists {
            page = page.push(self.new_playlist_row());
        }
        page = page.push(match &self.list {
            Load::Ready(List::Tracks(list)) if !list.is_empty() => {
                column![buttons(list), tracks(list, true, false)]
                    .spacing(gap::S4)
                    .into()
            }
            Load::Ready(List::Genres(genres)) => {
                let needle = self.filter.trim().to_lowercase();
                genre_view(
                    lang,
                    genres
                        .iter()
                        .filter(|g| needle.is_empty() || g.name.to_lowercase().contains(&needle)),
                )
            }
            Load::Ready(list) => list_view(lang, images, list),
            other => status(lang, other),
        });
        page.into()
    }

    /// The playlist name with rename and delete controls.
    fn playlist_title<'a>(&'a self, p: &'a PlaylistDetail) -> Element<'a, Message> {
        let t = |key| tr(self.lang, key);
        if let Some(name) = &self.edit.rename {
            return row![
                text_input(t("music.playlist_name"), name)
                    .id(NAME_INPUT)
                    .on_input(Message::RenameInput)
                    .on_submit(Message::RenameSave)
                    .style(style::input)
                    .padding(gap::S2)
                    .size(font::LG)
                    .width(Length::Fixed(360.0)),
                widget::primary_button(t("servers.save"))
                    .on_press_maybe((!name.trim().is_empty()).then_some(Message::RenameSave)),
                widget::secondary_button(t("player.cancel")).on_press(Message::RenameCancel),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center)
            .into();
        }
        let mut title = row![
            widget::page_title(p.name.as_str()),
            Space::new().width(Length::Fill),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center);
        if self.edit.confirm_delete {
            title = title
                .push(text(t("music.delete_playlist_confirm")).size(font::SM))
                .push(
                    button(text(t("music.delete_playlist")).size(font::SM))
                        .padding(Padding::from([gap::S2, gap::S4]))
                        .style(style::button_primary)
                        .on_press_maybe((!self.edit.busy).then_some(Message::DeleteConfirm)),
                )
                .push(
                    widget::secondary_button(t("player.cancel"))
                        .on_press(Message::DeleteAsk(false)),
                );
        } else {
            title = title
                .push(widget::secondary_button(t("music.rename")).on_press(Message::RenameStart))
                .push(
                    button(
                        row![
                            widget::icon(Icon::Trash, 16.0, color::TEXT_BODY),
                            text(t("music.delete_playlist")).size(font::SM)
                        ]
                        .spacing(gap::S1)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([gap::S2, gap::S4]))
                    .style(style::button_secondary)
                    .on_press(Message::DeleteAsk(true)),
                );
        }
        title.into()
    }

    /// "New playlist" on the playlists tab.
    fn new_playlist_row(&self) -> Element<'_, Message> {
        let t = |key| tr(self.lang, key);
        match &self.new_playlist {
            None => row![
                widget::secondary_button(t("music.new_playlist")).on_press(Message::NewPlaylist)
            ]
            .into(),
            Some(name) => row![
                text_input(t("music.playlist_name"), name)
                    .id(NAME_INPUT)
                    .on_input(Message::NewPlaylistName)
                    .on_submit(Message::CreatePlaylist)
                    .style(style::input)
                    .padding(gap::S2)
                    .size(font::SM)
                    .width(Length::Fixed(320.0)),
                widget::primary_button(t("music.create"))
                    .on_press_maybe((!name.trim().is_empty()).then_some(Message::CreatePlaylist)),
                widget::secondary_button(t("player.cancel")).on_press(Message::CancelNewPlaylist),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center)
            .into(),
        }
    }
}

/// Genres as chips with their counts; a click opens the genre.
fn genre_view<'a>(lang: Lang, genres: impl Iterator<Item = &'a Genre>) -> Element<'a, Message> {
    let chips: Vec<Element<'a, Message>> = genres
        .map(|g| {
            button(
                column![
                    text(g.name.as_str()).size(font::BASE),
                    text(format!(
                        "{} {} · {} {}",
                        g.album_count,
                        tr(lang, "music.albums_count"),
                        g.track_count,
                        tr(lang, "music.tracks_count")
                    ))
                    .size(font::XS)
                    .color(color::TEXT_MUTED),
                ]
                .spacing(2),
            )
            .padding(Padding::from([gap::S2, gap::S4]))
            .style(style::button_card)
            .on_press(Message::OpenGenre(g.name.clone()))
            .into()
        })
        .collect();
    if chips.is_empty() {
        return widget::muted(tr(lang, "music.empty")).into();
    }
    Row::with_children(chips)
        .spacing(gap::S2)
        .wrap()
        .vertical_spacing(gap::S2)
        .into()
}

fn status<'a, T>(lang: Lang, load: &Load<T>) -> Element<'a, Message> {
    match load {
        Load::Failed(e) => text(e.clone()).size(font::SM).color(color::ERROR).into(),
        _ => widget::muted(tr(lang, "common.loading")).into(),
    }
}

fn list_images(list: &List) -> Vec<(String, Shape)> {
    match list {
        List::Albums(albums) => albums
            .iter()
            .filter_map(Album::cover_url)
            .map(|c| (c, Shape::Square))
            .collect(),
        List::Artists(artists) => artists
            .iter()
            .filter_map(Artist::cover_url)
            .map(|c| (c, Shape::Square))
            .collect(),
        List::Tracks(tracks) => track_images(tracks),
        List::Genres(_) | List::Playlists(_) => Vec::new(),
    }
}

fn track_images(tracks: &[Track]) -> Vec<(String, Shape)> {
    let mut paths: Vec<String> = tracks.iter().filter_map(Track::cover_url).collect();
    paths.sort();
    paths.dedup();
    paths.into_iter().map(|c| (c, Shape::Square)).collect()
}

fn list_view<'a>(lang: Lang, images: &'a Images, list: &'a List) -> Element<'a, Message> {
    let t = |key| tr(lang, key);
    let empty = match list {
        List::Albums(v) => v.is_empty(),
        List::Artists(v) => v.is_empty(),
        List::Tracks(v) => v.is_empty(),
        List::Genres(v) => v.is_empty(),
        List::Playlists(v) => v.is_empty(),
    };
    if empty {
        return widget::muted(t("music.empty")).into();
    }
    match list {
        List::Albums(albums) => album_grid(images, albums),
        List::Artists(artists) => Row::with_children(artists.iter().map(|artist| {
            let sub = format!(
                "{} {} · {} {}",
                artist.album_count,
                t("music.albums_count"),
                artist.track_count,
                t("music.tracks_count")
            );
            cover_card(
                images,
                artist.cover_url(),
                &artist.name,
                sub,
                Message::OpenArtist(artist.id.clone()),
            )
        }))
        .spacing(gap::S3)
        .wrap()
        .vertical_spacing(gap::S4)
        .into(),
        // Shown by the page (with the playlist chooser); empty here.
        List::Tracks(_) | List::Genres(_) => widget::muted(t("music.empty")).into(),
        List::Playlists(playlists) => Column::with_children(playlists.iter().map(|p| {
            let mut sub = format!("{} {}", p.track_count, t("music.tracks_count"));
            if let Some(d) = p.duration_seconds {
                sub.push_str(&format!(" · {}", duration(d)));
            }
            button(
                row![
                    widget::icon(Icon::Queue, 20.0, color::TEXT_BODY),
                    column![
                        text(p.name.as_str()).size(font::BASE),
                        text(sub).size(font::XS).color(color::TEXT_MUTED)
                    ]
                    .spacing(2)
                ]
                .spacing(gap::S3)
                .align_y(Alignment::Center),
            )
            .padding(gap::S3)
            .width(Length::Fill)
            .style(style::button_card)
            .on_press(Message::OpenPlaylist(p.id.clone()))
            .into()
        }))
        .spacing(gap::S2)
        .into(),
    }
}

fn album_grid<'a>(images: &'a Images, albums: &'a [Album]) -> Element<'a, Message> {
    Row::with_children(albums.iter().map(|album| {
        let mut sub = album.artist.clone();
        if let Some(year) = album.year {
            sub.push_str(&format!(" · {year}"));
        }
        cover_card(
            images,
            album.cover_url(),
            &album.title,
            sub,
            Message::OpenAlbum(album.id.clone()),
        )
    }))
    .spacing(gap::S3)
    .wrap()
    .vertical_spacing(gap::S4)
    .into()
}

fn cover<'a>(images: &'a Images, path: Option<&str>, px: f32) -> Element<'a, Message> {
    match path.and_then(|p| images.get(p)) {
        Some(picture) => image(picture.handle.clone())
            .content_fit(ContentFit::Fill)
            .width(Length::Fixed(px))
            .height(Length::Fixed(px))
            .border_radius(6.0)
            .into(),
        None => container(widget::icon(Icon::Music, px / 4.0, color::TEXT_DISABLED))
            .center(Length::Fixed(px))
            .style(style::container_placeholder)
            .into(),
    }
}

fn cover_card<'a>(
    images: &'a Images,
    path: Option<String>,
    title: &'a str,
    sub: String,
    message: Message,
) -> Element<'a, Message> {
    button(
        column![
            cover(images, path.as_deref(), COVER),
            text(title)
                .size(font::SM)
                .color(color::TEXT_PRIMARY)
                .wrapping(text::Wrapping::None),
            text(sub)
                .size(font::XS)
                .color(color::TEXT_MUTED)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(gap::S1)
        .width(Length::Fixed(COVER))
        .clip(true),
    )
    .padding(4)
    .style(style::button_card)
    .on_press(message)
    .into()
}

fn play_buttons<'a>(
    lang: Lang,
    tracks: &[Track],
    picker: Option<&'a Picker>,
) -> Element<'a, Message> {
    let playable = !tracks.is_empty();
    let buttons = row![
        widget::primary_button(tr(lang, "music.play_all"))
            .on_press_maybe(playable.then_some(Message::PlayFrom(0))),
        widget::secondary_button(tr(lang, "music.shuffle"))
            .on_press_maybe(playable.then_some(Message::ShuffleAll)),
        widget::secondary_button(tr(lang, "music.add_to_queue"))
            .on_press_maybe(playable.then_some(Message::EnqueueShown(None))),
        widget::secondary_button(tr(lang, "music.add_to_playlist"))
            .on_press_maybe(playable.then_some(Message::PickPlaylist(None))),
    ]
    .spacing(gap::S3);
    match picker.filter(|p| p.at.is_none()) {
        Some(picker) => column![buttons, picker_view(lang, picker)]
            .spacing(gap::S3)
            .into(),
        None => buttons.into(),
    }
}

/// The "add to playlist" chooser: existing playlists and a new one.
fn picker_view<'a>(lang: Lang, picker: &'a Picker) -> Element<'a, Message> {
    let t = |key| tr(lang, key);
    let mut chips = Row::new().spacing(gap::S2).align_y(Alignment::Center);
    match &picker.playlists {
        Load::Ready(list) => {
            for p in list {
                chips = chips.push(
                    button(text(p.name.as_str()).size(font::SM))
                        .padding(Padding::from([gap::S1, gap::S3]))
                        .style(style::button_chip(false))
                        .on_press_maybe(
                            (!picker.busy)
                                .then(|| Message::AddToPlaylist(p.id.clone(), p.name.clone())),
                        ),
                );
            }
        }
        Load::Loading => chips = chips.push(widget::muted(t("common.loading"))),
        Load::Failed(e) => chips = chips.push(text(e.as_str()).size(font::SM).color(color::ERROR)),
    }
    let new = row![
        text_input(t("music.new_playlist"), &picker.new_name)
            .on_input(Message::PickerName)
            .on_submit(Message::AddToNewPlaylist)
            .style(style::input)
            .padding(gap::S1_5)
            .size(font::SM)
            .width(Length::Fixed(240.0)),
        widget::secondary_button(t("music.create")).on_press_maybe(
            (!picker.busy && !picker.new_name.trim().is_empty())
                .then_some(Message::AddToNewPlaylist)
        ),
        Space::new().width(Length::Fill),
        widget::icon_button(Icon::Close).on_press(Message::ClosePicker),
    ]
    .spacing(gap::S2)
    .align_y(Alignment::Center);
    container(
        column![
            text(t("music.add_to_playlist"))
                .size(font::SM)
                .color(color::TEXT_MUTED),
            chips.wrap().vertical_spacing(gap::S2),
            new,
        ]
        .spacing(gap::S2),
    )
    .padding(gap::S3)
    .width(Length::Fill)
    .style(style::container_raised)
    .into()
}

fn album_view<'a>(
    lang: Lang,
    images: &'a Images,
    album: &'a AlbumDetail,
    buttons: Element<'a, Message>,
    tracks: Element<'a, Message>,
) -> Element<'a, Message> {
    let a = &album.album;
    let mut facts = vec![format!(
        "{} {}",
        album.tracks.len(),
        tr(lang, "music.tracks_count")
    )];
    if let Some(year) = a.year {
        facts.insert(0, year.to_string());
    }
    if let Some(d) = a.duration_seconds {
        facts.push(duration(d));
    }
    let artist: Element<'a, Message> = if a.artist_id.is_empty() {
        text(a.artist.as_str()).size(font::BASE).into()
    } else {
        button(text(a.artist.as_str()).size(font::BASE).color(color::GOLD))
            .padding(0)
            .style(style::button_nav(false))
            .on_press(Message::OpenArtist(a.artist_id.clone()))
            .into()
    };
    let header = row![
        cover(images, a.cover_url().as_deref(), 220.0),
        column![
            widget::page_title(a.title.as_str()),
            artist,
            widget::muted(facts.join(" · ")),
            buttons,
        ]
        .spacing(gap::S3)
    ]
    .spacing(gap::S6)
    .align_y(Alignment::End);
    column![header, tracks].spacing(gap::S6).into()
}

fn artist_view<'a>(
    lang: Lang,
    images: &'a Images,
    artist: &'a ArtistDetail,
    buttons: Element<'a, Message>,
    tracks: Element<'a, Message>,
) -> Element<'a, Message> {
    let mut page = column![widget::page_title(artist.name.as_str())].spacing(gap::S6);
    if !artist.top_tracks.is_empty() {
        page = page.push(
            column![
                widget::section_title(tr(lang, "music.top_tracks")),
                buttons,
                tracks,
            ]
            .spacing(gap::S3),
        );
    }
    if !artist.albums.is_empty() {
        page = page.push(
            column![
                widget::section_title(tr(lang, "music.albums")),
                album_grid(images, &artist.albums)
            ]
            .spacing(gap::S3),
        );
    }
    if !artist.appears_on.is_empty() {
        page = page.push(
            column![
                widget::section_title(tr(lang, "music.appears_on")),
                album_grid(images, &artist.appears_on)
            ]
            .spacing(gap::S3),
        );
    }
    page.into()
}

/// What [`track_list`] shows.
struct TrackList<'a> {
    lang: Lang,
    tracks: &'a [Track],
    show_album: bool,
    /// Rows get a "remove from playlist" button.
    removable: bool,
    picker: Option<&'a Picker>,
}

/// Rows of tracks; a click plays the list from that track.
fn track_list(list: TrackList<'_>) -> Element<'_, Message> {
    let TrackList {
        lang,
        tracks,
        show_album,
        removable,
        picker,
    } = list;
    let mut rows = Column::new().spacing(2);
    for (i, track) in tracks.iter().enumerate() {
        let number = track
            .track_number
            .filter(|_| !show_album)
            .map(|n| n.to_string())
            .unwrap_or_else(|| (i + 1).to_string());
        let mut sub = track.artist.clone();
        if show_album && !track.album.is_empty() {
            sub.push_str(&format!(" · {}", track.album));
        }
        let like = button(widget::icon(
            if track.liked {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            16.0,
            if track.liked {
                color::GOLD
            } else {
                color::TEXT_MUTED
            },
        ))
        .padding(gap::S1)
        .style(style::button_icon)
        .on_press(Message::Like(track.id.clone(), !track.liked));
        let queue = button(widget::icon(Icon::Queue, 16.0, color::TEXT_MUTED))
            .padding(gap::S1)
            .style(style::button_icon)
            .on_press(Message::EnqueueShown(Some(i)));
        let picking = picker.is_some_and(|p| p.at == Some(i));
        let add = button(widget::icon(
            Icon::Plus,
            16.0,
            if picking {
                color::GOLD
            } else {
                color::TEXT_MUTED
            },
        ))
        .padding(gap::S1)
        .style(style::button_icon)
        .on_press(Message::PickPlaylist(Some(i)));
        let remove: Element<'_, Message> = if removable {
            button(widget::icon(Icon::Trash, 16.0, color::TEXT_MUTED))
                .padding(gap::S1)
                .style(style::button_icon)
                .on_press(Message::RemoveFromPlaylist(i))
                .into()
        } else {
            Space::new().width(Length::Shrink).into()
        };
        let row_button = button(
            row![
                text(number)
                    .size(font::SM)
                    .color(color::TEXT_MUTED)
                    .width(Length::Fixed(32.0)),
                column![
                    text(track.title.as_str())
                        .size(font::SM)
                        .wrapping(text::Wrapping::None),
                    text(sub)
                        .size(font::XS)
                        .color(color::TEXT_MUTED)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(2)
                .width(Length::Fill)
                .clip(true),
                like,
                queue,
                add,
                remove,
                text(track.duration_seconds.map(duration).unwrap_or_default())
                    .size(font::SM)
                    .color(color::TEXT_MUTED)
                    .width(Length::Fixed(56.0)),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([gap::S1_5, gap::S2]))
        .width(Length::Fill)
        .style(style::button_card)
        .on_press(Message::PlayFrom(i));
        rows = rows.push(row_button);
        if let Some(picker) = picker.filter(|_| picking) {
            rows = rows.push(picker_view(lang, picker));
        }
    }
    rows.into()
}

/// `3:25` or `1:02:03`.
pub fn duration(seconds: f64) -> String {
    crate::watch::format_time(Duration::from_secs_f64(seconds.max(0.0)))
}

/// Fisher-Yates with a time-seeded xorshift (no `rand` dependency; this
/// only orders songs).
pub fn shuffle<T>(items: &mut [T]) {
    let mut state = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
        | 1;
    for i in (1..items.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffle_keeps_items() {
        let mut v: Vec<u32> = (0..50).collect();
        shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn durations() {
        assert_eq!(duration(205.4), "3:25");
        assert_eq!(duration(3723.0), "1:02:03");
    }
}
