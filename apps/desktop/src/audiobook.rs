//! The audiobook player (M7): one book, its files played one after another
//! by an audio-only libmpv instance, shown as a bar at the bottom of the
//! browsing screens like the music player.
//!
//! - Positions are in book time: a file's `offset_seconds` plus the time in
//!   the file. Converted files (`native: false`) are reopened with
//!   `?start=` like music.
//! - Streams go through a [`StreamProxy`] with the session, so the token is
//!   never in mpv's URLs.
//! - Saves `PUT /api/audiobooks/books/{id}/progress` (position and speed)
//!   every 30 s while playing, on pause, on seek, when closed, and with
//!   `finished` at the end of the last file.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::widget::{Column, button, column, container, image, row, slider, text};
use iced::{Alignment, ContentFit, Element, Length, Padding, Subscription, Task};

use lisek_core::books::AUDIOBOOK_PROGRESS_SECONDS;
use lisek_core::{ApiClient, ApiError, AudiobookDetail, AudiobookProgress, Bookmark, StreamProxy};
use lisek_player::mpv::MpvPlayer;
use lisek_player::{PlaybackState, Player, PlayerEvent, PlayerStatus};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::audio::{EventSlot, create_player, take_events};
use crate::books::clock;
use crate::i18n::{Lang, tr};
use crate::images::{Images, Shape};

/// Speeds offered by the speed button, in order.
pub const SPEEDS: [f32; 8] = [0.75, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5];
/// Seconds of the skip buttons.
pub const SKIP_BACK: f64 = 15.0;
pub const SKIP_FORWARD: f64 = 30.0;

static EVENTS: EventSlot = Mutex::new(None);
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn player_events(_serial: &u64) -> iced::futures::channel::mpsc::UnboundedReceiver<PlayerEvent> {
    take_events(&EVENTS)
}

/// The panel above the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Chapters,
    Bookmarks,
}

/// Messages of the audiobook player.
#[derive(Debug, Clone)]
pub enum Message {
    ProxyReady(Result<Arc<StreamProxy>, String>),
    Player(PlayerEvent),
    TogglePause,
    /// Seconds forward (negative: back).
    Skip(f64),
    PreviousChapter,
    NextChapter,
    SeekDrag(f32),
    SeekRelease,
    /// Book second to go to (chapter, bookmark).
    JumpTo(f64),
    CycleSpeed,
    Volume(f32),
    Panel(Panel),
    AddBookmark,
    BookmarkAdded(Box<Result<Bookmark, ApiError>>),
    DeleteBookmark(String),
    BookmarkDeleted(String, Box<Result<(), ApiError>>),
    Tick,
    Saved(Box<Result<(), ApiError>>),
    Close,
}

/// The audiobook player.
pub struct BookPlayer {
    lang: Lang,
    client: ApiClient,
    proxy: Option<Arc<StreamProxy>>,
    player: Option<MpvPlayer>,
    detail: AudiobookDetail,
    file: usize,
    /// Seconds cut off the start of a converted stream reopened at a position.
    offset: f64,
    /// Book second to start at once the proxy is up.
    pending: Option<f64>,
    status: PlayerStatus,
    seek_preview: Option<f32>,
    speed: f32,
    end_handled: bool,
    finished: bool,
    panel: Option<Panel>,
    pub error: Option<String>,
}

impl std::fmt::Debug for BookPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BookPlayer")
            .field("book", &self.detail.book.id)
            .field("file", &self.file)
            .field("state", &self.status.state)
            .finish_non_exhaustive()
    }
}

impl BookPlayer {
    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Starts playing `detail` at book second `start`.
    pub fn new(
        lang: Lang,
        client: ApiClient,
        detail: AudiobookDetail,
        start: f64,
        volume: f32,
    ) -> (Self, Task<Message>) {
        let (player, error) = match create_player(volume, &EVENTS, &SERIAL) {
            Ok(player) => (Some(player), None),
            Err(error) => (None, Some(crate::watch::player_error_text(lang, &error))),
        };
        let speed = detail.book.speed.unwrap_or(1.0).clamp(0.5, 3.0);
        let proxy = {
            let client = client.clone();
            Task::perform(
                async move {
                    StreamProxy::start_with_session(&client)
                        .await
                        .map(Arc::new)
                        .map_err(|e| e.to_string())
                },
                Message::ProxyReady,
            )
        };
        let book = Self {
            lang,
            client,
            proxy: None,
            player,
            detail,
            file: 0,
            offset: 0.0,
            pending: Some(start),
            status: PlayerStatus::default(),
            seek_preview: None,
            speed,
            end_handled: false,
            finished: false,
            panel: None,
            error,
        };
        (book, proxy)
    }

    pub fn book_id(&self) -> &str {
        &self.detail.book.id
    }

    pub fn cover_url(&self) -> Option<String> {
        self.detail.book.cover_url()
    }

    /// What the system media controls show.
    pub fn now_playing(&self) -> crate::media::NowPlaying {
        let chapter = self
            .detail
            .chapter_at(self.position())
            .map(|i| self.detail.chapters[i].title.clone());
        crate::media::NowPlaying {
            title: chapter.unwrap_or_else(|| self.detail.book.title.clone()),
            artist: self.detail.book.author.clone(),
            album: Some(self.detail.book.title.clone()),
            duration: Some(self.detail.duration()),
            playing: self.status.state == PlaybackState::Playing,
        }
    }

    /// The message for a command of the system media controls.
    pub fn media_message(&self, command: crate::media::Command) -> Option<Message> {
        use crate::media::Command;
        let playing = self.status.state == PlaybackState::Playing;
        Some(match command {
            Command::Toggle => Message::TogglePause,
            Command::Play if !playing => Message::TogglePause,
            Command::Pause | Command::Stop if playing => Message::TogglePause,
            Command::Next => Message::NextChapter,
            Command::Previous => Message::PreviousChapter,
            Command::SeekBy(by) => Message::Skip(by),
            Command::SetPosition(at) => Message::JumpTo(at),
            _ => return None,
        })
    }

    /// Whether this player streams from `client`'s server.
    pub fn serves(&self, client: &ApiClient) -> bool {
        self.client.address() == client.address()
    }

    /// Plays another place of the same book (from its page).
    pub fn play_at(&mut self, seconds: f64) -> Task<Message> {
        self.load_at(seconds)
    }

    /// Book seconds now.
    pub fn position(&self) -> f64 {
        let file = self
            .detail
            .files
            .get(self.file)
            .map_or(0.0, |f| f.offset_seconds);
        file + self.offset + self.status.position.map_or(0.0, |p| p.as_secs_f64())
    }

    fn load_at(&mut self, seconds: f64) -> Task<Message> {
        self.end_handled = false;
        self.finished = false;
        self.seek_preview = None;
        self.offset = 0.0;
        self.status.position = None;
        self.status.duration = None;
        self.status.ended = false;
        let Some((index, inside)) = self.detail.locate(seconds) else {
            self.error = Some(tr(self.lang, "books.no_files").to_owned());
            return Task::none();
        };
        let (Some(player), Some(proxy)) = (&mut self.player, &self.proxy) else {
            self.pending = Some(seconds);
            return Task::none();
        };
        self.pending = None;
        self.file = index;
        let file = &self.detail.files[index];
        let url = proxy.local_url(&file.stream_path(inside));
        let start = if file.native {
            Duration::from_secs_f64(inside)
        } else {
            self.offset = if inside > 0.5 { inside } else { 0.0 };
            Duration::ZERO
        };
        match player.load(&url, start) {
            Ok(()) => {
                self.error = None;
                let _ = player.set_property("speed", &format!("{:.2}", self.speed));
            }
            Err(e) => self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed"))),
        }
        Task::none()
    }

    /// Pauses (e.g. a video starts) and saves the place.
    pub fn pause(&mut self) -> Task<Message> {
        if let Some(player) = &mut self.player
            && self.status.state == PlaybackState::Playing
        {
            let _ = player.set_paused(true);
            self.status = player.status();
            return self.save();
        }
        Task::none()
    }

    /// Stops and saves the place.
    pub fn shutdown(&mut self) -> Task<Message> {
        let save = if self.finished {
            Task::none()
        } else {
            self.save()
        };
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        save
    }

    fn save(&self) -> Task<Message> {
        if self.status.position.is_none() && self.offset == 0.0 {
            // Nothing played yet: keep the saved place.
            return Task::none();
        }
        self.save_progress(AudiobookProgress::new(self.position(), self.speed))
    }

    fn save_progress(&self, progress: AudiobookProgress) -> Task<Message> {
        let client = self.client.clone();
        let id = self.detail.book.id.clone();
        Task::perform(
            async move { client.audiobook_progress(&id, &progress).await },
            |r| Message::Saved(Box::new(r)),
        )
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run_with(
                SERIAL.load(std::sync::atomic::Ordering::SeqCst),
                player_events,
            )
            .map(Message::Player),
        ];
        if self.status.state == PlaybackState::Playing {
            subs.push(
                iced::time::every(Duration::from_secs(AUDIOBOOK_PROGRESS_SECONDS))
                    .map(|_| Message::Tick),
            );
        }
        Subscription::batch(subs)
    }

    fn seek_to(&mut self, seconds: f64) -> Task<Message> {
        let seconds = seconds.clamp(0.0, self.detail.duration());
        let Some((index, inside)) = self.detail.locate(seconds) else {
            return Task::none();
        };
        let native = self.detail.files[index].native;
        let task = if index == self.file && native {
            if let Some(player) = &mut self.player {
                let _ = player.seek(Duration::from_secs_f64(inside));
            }
            Task::none()
        } else {
            self.load_at(seconds)
        };
        let save = self.save_progress(AudiobookProgress::new(seconds, self.speed));
        Task::batch([task, save])
    }

    /// Handles a message. `Close` is handled by the app.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Close => Task::none(),
            Message::ProxyReady(result) => match result {
                Ok(proxy) => {
                    self.proxy = Some(proxy);
                    let start = self.pending.take().unwrap_or(0.0);
                    self.load_at(start)
                }
                Err(e) => {
                    self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed")));
                    Task::none()
                }
            },
            Message::Player(event) => self.on_event(event),
            Message::TogglePause => {
                if self.finished || self.status.ended {
                    return self.load_at(0.0);
                }
                let Some(player) = &mut self.player else {
                    return Task::none();
                };
                let pause = !self.status.paused;
                let _ = player.set_paused(pause);
                self.status = player.status();
                if pause { self.save() } else { Task::none() }
            }
            Message::Skip(delta) => self.seek_to(self.position() + delta),
            Message::PreviousChapter => {
                let now = self.position();
                let target = match self.detail.chapter_at(now) {
                    // Like other players: the chapter's start, or the one
                    // before when already near the start.
                    Some(i) => {
                        let start = self.detail.chapters[i].start_seconds;
                        if now - start > 3.0 || i == 0 {
                            start
                        } else {
                            self.detail.chapters[i - 1].start_seconds
                        }
                    }
                    None => 0.0,
                };
                self.seek_to(target)
            }
            Message::NextChapter => {
                let now = self.position();
                match self
                    .detail
                    .chapters
                    .iter()
                    .find(|c| c.start_seconds > now + 0.5)
                {
                    Some(c) => {
                        let at = c.start_seconds;
                        self.seek_to(at)
                    }
                    None => Task::none(),
                }
            }
            Message::SeekDrag(value) => {
                self.seek_preview = Some(value);
                Task::none()
            }
            Message::SeekRelease => match self.seek_preview.take() {
                Some(target) => self.seek_to(f64::from(target)),
                None => Task::none(),
            },
            Message::JumpTo(seconds) => self.seek_to(seconds),
            Message::CycleSpeed => {
                let next = SPEEDS
                    .iter()
                    .copied()
                    .find(|s| *s > self.speed + 0.01)
                    .unwrap_or(SPEEDS[0]);
                self.speed = next;
                if let Some(player) = &mut self.player {
                    let _ = player.set_property("speed", &format!("{next:.2}"));
                }
                self.save()
            }
            Message::Volume(volume) => {
                if let Some(player) = &mut self.player {
                    let _ = player.set_volume(f64::from(volume));
                    self.status = player.status();
                }
                Task::none()
            }
            Message::Panel(panel) => {
                self.panel = if self.panel == Some(panel) {
                    None
                } else {
                    Some(panel)
                };
                Task::none()
            }
            Message::AddBookmark => {
                let client = self.client.clone();
                let id = self.detail.book.id.clone();
                let at = self.position();
                self.panel = Some(Panel::Bookmarks);
                Task::perform(
                    async move { client.add_bookmark(&id, at, None).await },
                    |r| Message::BookmarkAdded(Box::new(r)),
                )
            }
            Message::BookmarkAdded(result) => {
                match *result {
                    Ok(bookmark) => {
                        self.detail.bookmarks.push(bookmark);
                        self.detail
                            .bookmarks
                            .sort_by(|a, b| a.position_seconds.total_cmp(&b.position_seconds));
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
                Task::none()
            }
            Message::DeleteBookmark(id) => {
                let client = self.client.clone();
                Task::perform(
                    {
                        let id = id.clone();
                        async move { client.delete_bookmark(&id).await }
                    },
                    move |r| Message::BookmarkDeleted(id.clone(), Box::new(r)),
                )
            }
            Message::BookmarkDeleted(id, result) => {
                match *result {
                    Ok(()) => self.detail.bookmarks.retain(|b| b.id != id),
                    Err(e) => self.error = Some(e.to_string()),
                }
                Task::none()
            }
            Message::Tick => {
                if self.status.state == PlaybackState::Playing {
                    self.save()
                } else {
                    Task::none()
                }
            }
            Message::Saved(result) => {
                if let Err(error) = *result {
                    tracing::debug!(?error, "audiobook progress not saved");
                }
                Task::none()
            }
        }
    }

    fn on_event(&mut self, event: PlayerEvent) -> Task<Message> {
        let Some(player) = &self.player else {
            return Task::none();
        };
        self.status = player.status();
        if self.status.ended && !self.end_handled {
            self.end_handled = true;
            if self.file + 1 < self.detail.files.len() {
                let next = self.detail.files[self.file + 1].offset_seconds;
                return self.load_at(next);
            }
            // The end of the book.
            self.finished = true;
            let end = self.detail.duration();
            return self.save_progress(AudiobookProgress {
                finished: Some(true),
                ..AudiobookProgress::new(end, self.speed)
            });
        }
        if let PlayerEvent::Error(e) = event {
            self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed")));
        }
        Task::none()
    }

    // ---- view --------------------------------------------------------------

    /// The bar under the page, with chapters or bookmarks above it when open.
    pub fn view<'a>(&'a self, images: &'a Images) -> Element<'a, Message> {
        let t = |key| tr(self.lang, key);
        let book = &self.detail.book;
        let cover: Element<'a, Message> = match book.cover_url().and_then(|c| images.get(&c)) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Fill)
                .width(Length::Fixed(48.0))
                .height(Length::Fixed(48.0))
                .border_radius(4.0)
                .into(),
            None => container(widget::icon(Icon::Headphones, 20.0, color::TEXT_DISABLED))
                .center(Length::Fixed(48.0))
                .style(style::container_placeholder)
                .into(),
        };
        let now = self.seek_preview.map_or(self.position(), f64::from);
        let chapter = self
            .detail
            .chapter_at(now)
            .map(|i| self.detail.chapters[i].title.clone())
            .or_else(|| book.author.clone())
            .unwrap_or_default();
        let info = column![
            text(book.title.as_str())
                .size(font::SM)
                .wrapping(text::Wrapping::None),
            text(chapter)
                .size(font::XS)
                .color(color::TEXT_MUTED)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fixed(220.0))
        .clip(true);

        let playing = self.status.state == PlaybackState::Playing;
        let has_chapters = !self.detail.chapters.is_empty();
        let controls = row![
            widget::icon_button(Icon::Previous)
                .on_press_maybe(has_chapters.then_some(Message::PreviousChapter)),
            widget::icon_button(Icon::Rewind).on_press(Message::Skip(-SKIP_BACK)),
            widget::icon_button(if playing { Icon::Pause } else { Icon::Play })
                .on_press(Message::TogglePause),
            widget::icon_button(Icon::Forward).on_press(Message::Skip(SKIP_FORWARD)),
            widget::icon_button(Icon::Next)
                .on_press_maybe(has_chapters.then_some(Message::NextChapter)),
        ]
        .spacing(gap::S1)
        .align_y(Alignment::Center);

        let duration = self.detail.duration().max(1.0) as f32;
        let position = (now as f32).clamp(0.0, duration);
        let seek = row![
            text(clock(f64::from(position)))
                .size(font::XS)
                .color(color::TEXT_MUTED),
            slider(0.0..=duration, position, Message::SeekDrag)
                .on_release(Message::SeekRelease)
                .step(1.0_f32),
            text(clock(f64::from(duration)))
                .size(font::XS)
                .color(color::TEXT_MUTED),
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let volume = row![
            widget::icon(Icon::Volume, 16.0, color::TEXT_MUTED),
            slider(0.0..=100.0, self.status.volume as f32, Message::Volume)
                .step(1.0_f32)
                .width(Length::Fixed(80.0)),
        ]
        .spacing(gap::S1)
        .align_y(Alignment::Center);

        let speed = button(text(speed_label(self.speed)).size(font::SM))
            .padding(Padding::from([gap::S1, gap::S2]))
            .style(style::button_chip(self.speed != 1.0))
            .on_press(Message::CycleSpeed);

        let toggle = |glyph, on: bool, message| {
            button(widget::icon(
                glyph,
                18.0,
                if on { color::GOLD } else { color::TEXT_BODY },
            ))
            .padding(gap::S1_5)
            .style(style::button_icon)
            .on_press(message)
        };
        let bar = row![
            cover,
            info,
            controls,
            seek,
            speed,
            volume,
            toggle(
                Icon::Queue,
                self.panel == Some(Panel::Chapters),
                Message::Panel(Panel::Chapters)
            ),
            toggle(
                Icon::Bookmark,
                self.panel == Some(Panel::Bookmarks),
                Message::Panel(Panel::Bookmarks)
            ),
            widget::icon_button(Icon::Close).on_press(Message::Close),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .padding(Padding::from([gap::S2, gap::S6]));

        let mut out = Column::new();
        match self.panel {
            Some(Panel::Chapters) => out = out.push(self.chapters_view(t("books.chapters"), now)),
            Some(Panel::Bookmarks) => out = out.push(self.bookmarks_view()),
            None => {}
        }
        if let Some(error) = &self.error {
            out = out.push(
                container(text(error.as_str()).size(font::XS).color(color::ERROR))
                    .padding(Padding::from([gap::S1, gap::S6])),
            );
        }
        out = out.push(bar);
        // No drop shadow: the software renderer's partial redraws would
        // fade the text under it (see `PERF.md`).
        container(out)
            .width(Length::Fill)
            .style(style::container_card)
            .into()
    }

    fn chapters_view<'a>(&'a self, title: &'a str, now: f64) -> Element<'a, Message> {
        let current = self.detail.chapter_at(now);
        let body: Element<'a, Message> = if self.detail.chapters.is_empty() {
            widget::muted(tr(self.lang, "books.no_chapters")).into()
        } else {
            let rows =
                Column::with_children(self.detail.chapters.iter().enumerate().map(|(i, c)| {
                    let active = current == Some(i);
                    button(
                        row![
                            text(c.title.as_str())
                                .size(font::SM)
                                .color(if active {
                                    color::GOLD
                                } else {
                                    color::TEXT_PRIMARY
                                })
                                .width(Length::Fill),
                            text(clock(c.start_seconds))
                                .size(font::XS)
                                .color(color::TEXT_MUTED),
                        ]
                        .spacing(gap::S3),
                    )
                    .padding(Padding::from([gap::S1, gap::S2]))
                    .width(Length::Fill)
                    .style(style::button_row(active))
                    .on_press(Message::JumpTo(c.start_seconds))
                    .into()
                }));
            iced::widget::scrollable(rows)
                .height(Length::Fixed(220.0))
                .into()
        };
        container(column![widget::section_title(title), body].spacing(gap::S2))
            .padding(Padding::from([gap::S3, gap::S6]))
            .into()
    }

    fn bookmarks_view(&self) -> Element<'_, Message> {
        let t = |key| tr(self.lang, key);
        let add = widget::secondary_button(format!(
            "{} {}",
            t("books.add_bookmark"),
            clock(self.position())
        ))
        .on_press(Message::AddBookmark);
        let body: Element<'_, Message> = if self.detail.bookmarks.is_empty() {
            widget::muted(t("books.no_bookmarks")).into()
        } else {
            let rows = Column::with_children(self.detail.bookmarks.iter().map(|b| {
                row![
                    button(
                        row![
                            text(clock(b.position_seconds)).size(font::SM),
                            text(b.note.clone().unwrap_or_default())
                                .size(font::SM)
                                .color(color::TEXT_MUTED),
                        ]
                        .spacing(gap::S3),
                    )
                    .padding(Padding::from([gap::S1, gap::S2]))
                    .width(Length::Fill)
                    .style(style::button_row(false))
                    .on_press(Message::JumpTo(b.position_seconds)),
                    widget::icon_button(Icon::Trash)
                        .on_press(Message::DeleteBookmark(b.id.clone())),
                ]
                .spacing(gap::S2)
                .align_y(Alignment::Center)
                .into()
            }));
            iced::widget::scrollable(rows)
                .height(Length::Fixed(200.0))
                .into()
        };
        container(
            column![
                row![widget::section_title(t("books.bookmarks")), add]
                    .spacing(gap::S4)
                    .align_y(Alignment::Center),
                body
            ]
            .spacing(gap::S2),
        )
        .padding(Padding::from([gap::S3, gap::S6]))
        .into()
    }

    /// Covers the bar needs.
    pub fn images(&self) -> Vec<(String, Shape)> {
        self.cover_url()
            .map(|c| vec![(c, Shape::Square)])
            .unwrap_or_default()
    }
}

/// `1×`, `1.25×`.
pub fn speed_label(speed: f32) -> String {
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_labels() {
        assert_eq!(speed_label(1.0), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(1.5), "1.5×");
    }

    #[test]
    fn speeds_are_in_server_range() {
        assert!(
            SPEEDS
                .iter()
                .all(|s| lisek_core::books::SPEED_RANGE.contains(s))
        );
    }
}
