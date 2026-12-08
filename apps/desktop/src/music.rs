//! Music library pages (M6): albums, artists, tracks, playlists and liked
//! tracks of one music library, with album, artist and playlist details.
//!
//! The page only browses. Playing goes to the app's [`crate::audio`] player
//! through [`Message::Play`] and [`Message::Enqueue`], which the app
//! intercepts, so music keeps playing while the user browses elsewhere.

use std::time::Duration;

use iced::widget::{Column, Row, Space, button, column, container, image, row, text, text_input};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{
    Album, AlbumDetail, ApiClient, ApiError, Artist, ArtistDetail, Library, MusicQuery, Playlist,
    PlaylistDetail, Track,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::i18n::{Lang, tr};
use crate::images::{Images, Shape};

const COVER: f32 = 168.0;
const LIST_LIMIT: u32 = 500;
const FILTER_DELAY: Duration = Duration::from_millis(300);

/// Lists of a music library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Albums,
    Artists,
    Tracks,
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
    Playlists(Vec<Playlist>),
}

#[derive(Debug, Clone)]
enum Detail {
    Album(Load<AlbumDetail>),
    Artist(Load<ArtistDetail>),
    Playlist(Load<PlaylistDetail>),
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
}

impl MusicPage {
    pub fn open(client: ApiClient, library: Library) -> (Self, Task<Message>) {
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
        };
        let task = page.load_list();
        (page, task)
    }

    pub fn library_id(&self) -> &str {
        &self.library.id
    }

    pub fn reload(&mut self) -> Task<Message> {
        match &self.detail {
            Some(Detail::Album(_)) | Some(Detail::Artist(_)) | Some(Detail::Playlist(_)) => {
                self.detail = None;
                self.load_list()
            }
            None => self.load_list(),
        }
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
                self.detail = Some(Detail::Playlist(Load::Loading));
                self.detail_id = id.clone();
                let client = self.client.clone();
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.playlist(&id).await }
                        },
                        move |r| Message::PlaylistLoaded(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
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

    /// The track list on screen (album, top tracks, playlist or list).
    fn visible_tracks(&self) -> Option<&[Track]> {
        match &self.detail {
            Some(Detail::Album(Load::Ready(a))) => Some(&a.tracks),
            Some(Detail::Artist(Load::Ready(a))) => Some(&a.top_tracks),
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
                    Load::Ready(album) => album_view(lang, images, album),
                    other => status(lang, other),
                },
                Detail::Artist(load) => match load {
                    Load::Ready(artist) => artist_view(lang, images, artist),
                    other => status(lang, other),
                },
                Detail::Playlist(load) => match load {
                    Load::Ready(p) => {
                        let header = column![
                            widget::page_title(p.name.as_str()),
                            play_buttons(lang, &p.tracks),
                        ]
                        .spacing(gap::S3);
                        column![header, track_list(&p.tracks, true)]
                            .spacing(gap::S4)
                            .into()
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
        if matches!(self.tab, Tab::Albums | Tab::Artists | Tab::Tracks) {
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
        page = page.push(match &self.list {
            Load::Ready(list) => list_view(lang, images, list),
            other => status(lang, other),
        });
        page.into()
    }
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
        List::Playlists(_) => Vec::new(),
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
        List::Tracks(tracks) => column![play_buttons(lang, tracks), track_list(tracks, true)]
            .spacing(gap::S4)
            .into(),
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

fn play_buttons<'a>(lang: Lang, tracks: &[Track]) -> Element<'a, Message> {
    let playable = !tracks.is_empty();
    row![
        widget::primary_button(tr(lang, "music.play_all"))
            .on_press_maybe(playable.then_some(Message::PlayFrom(0))),
        widget::secondary_button(tr(lang, "music.shuffle"))
            .on_press_maybe(playable.then_some(Message::ShuffleAll)),
        widget::secondary_button(tr(lang, "music.add_to_queue"))
            .on_press_maybe(playable.then_some(Message::EnqueueShown(None))),
    ]
    .spacing(gap::S3)
    .into()
}

fn album_view<'a>(lang: Lang, images: &'a Images, album: &'a AlbumDetail) -> Element<'a, Message> {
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
            play_buttons(lang, &album.tracks),
        ]
        .spacing(gap::S3)
    ]
    .spacing(gap::S6)
    .align_y(Alignment::End);
    column![header, track_list(&album.tracks, false)]
        .spacing(gap::S6)
        .into()
}

fn artist_view<'a>(
    lang: Lang,
    images: &'a Images,
    artist: &'a ArtistDetail,
) -> Element<'a, Message> {
    let mut page = column![widget::page_title(artist.name.as_str())].spacing(gap::S6);
    if !artist.top_tracks.is_empty() {
        page = page.push(
            column![
                widget::section_title(tr(lang, "music.top_tracks")),
                play_buttons(lang, &artist.top_tracks),
                track_list(&artist.top_tracks, true),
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

/// Rows of tracks; a click plays the list from that track.
fn track_list<'a>(tracks: &'a [Track], show_album: bool) -> Element<'a, Message> {
    Column::with_children(tracks.iter().enumerate().map(|(i, track)| {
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
        let queue = button(widget::icon(Icon::Plus, 16.0, color::TEXT_MUTED))
            .padding(gap::S1)
            .style(style::button_icon)
            .on_press(Message::EnqueueShown(Some(i)));
        button(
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
        .on_press(Message::PlayFrom(i))
        .into()
    }))
    .spacing(2)
    .into()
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
