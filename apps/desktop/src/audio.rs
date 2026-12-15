//! The music player (M6): a queue played by an audio-only libmpv instance,
//! shown as a bar at the bottom of the browsing screens.
//!
//! - Streams go through a [`StreamProxy`] started with the session, so the
//!   token is never in mpv's URLs, logs or command line, and pinned
//!   certificates apply to `https` servers.
//! - Native files seek with HTTP ranges. Converted ones (`native: false`)
//!   are reopened with `?start=`, and `offset` keeps the shown position.
//! - Reports `POST /api/activity/heartbeat` every 30 s while playing, on
//!   pause and when a track is left.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::widget::{Column, button, column, container, image, row, slider, text, tooltip};
use iced::{Alignment, ContentFit, Element, Length, Padding, Subscription, Task};

use lisek_core::music::MUSIC_HEARTBEAT_SECONDS;
use lisek_core::{ApiClient, ApiError, Lyrics, MusicHeartbeat, StreamProxy, Track};
use lisek_player::mpv::{CacheSize, MpvOptions, MpvPlayer};
use lisek_player::{PlaybackState, Player, PlayerError, PlayerEvent, PlayerStatus};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::i18n::{Lang, tr};
use crate::images::{Images, Shape};

/// Messages of the music player.
#[derive(Debug, Clone)]
pub enum Message {
    ProxyReady(Result<Arc<StreamProxy>, String>),
    Player(PlayerEvent),
    TogglePause,
    Next,
    Previous,
    JumpTo(usize),
    SeekDrag(f32),
    SeekRelease,
    /// Seconds into the track (system media controls).
    SeekTo(f64),
    Volume(f32),
    ToggleQueue,
    ToggleLyrics,
    /// Off, then the whole queue, then one track.
    CycleRepeat,
    LyricsLoaded(String, Box<Result<Option<Lyrics>, ApiError>>),
    Heartbeat,
    Beat(Box<Result<(), ApiError>>),
    Close,
}

/// What happens at the end of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    /// Play to the end of the queue and stop.
    #[default]
    Off,
    /// Start the queue again after its last track.
    All,
    /// Play the same track again.
    One,
}

impl Repeat {
    fn next(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    /// The track to play after `index` ended in a queue of `len`.
    pub fn after(self, index: usize, len: usize) -> Option<usize> {
        match self {
            Repeat::One if index < len => Some(index),
            _ if index + 1 < len => Some(index + 1),
            Repeat::All if len > 0 => Some(0),
            _ => None,
        }
    }
}

/// Where a player's event receiver waits for its subscription.
pub(crate) type EventSlot = Mutex<Option<mpsc::UnboundedReceiver<PlayerEvent>>>;

static EVENTS: EventSlot = Mutex::new(None);
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn player_events(_serial: &u64) -> mpsc::UnboundedReceiver<PlayerEvent> {
    take_events(&EVENTS)
}

pub(crate) fn take_events(slot: &EventSlot) -> mpsc::UnboundedReceiver<PlayerEvent> {
    slot.lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_else(|| mpsc::unbounded().1)
}

/// The music player and its queue.
pub struct AudioPlayer {
    lang: Lang,
    client: ApiClient,
    proxy: Option<Arc<StreamProxy>>,
    player: Option<MpvPlayer>,
    queue: Vec<Track>,
    index: usize,
    status: PlayerStatus,
    /// Seconds cut off the start of a converted stream reopened at a position.
    offset: f64,
    seek_preview: Option<f32>,
    /// The current track ended and the next one was started.
    end_handled: bool,
    pub error: Option<String>,
    show_queue: bool,
    lyrics: Option<(String, Option<Lyrics>)>,
    show_lyrics: bool,
    repeat: Repeat,
}

impl std::fmt::Debug for AudioPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPlayer")
            .field("queue", &self.queue.len())
            .field("index", &self.index)
            .field("state", &self.status.state)
            .finish_non_exhaustive()
    }
}

impl AudioPlayer {
    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Starts the player for a server; it plays once the proxy is up.
    pub fn new(lang: Lang, client: ApiClient, volume: f32) -> (Self, Task<Message>) {
        let (player, error) = match create_player(volume, &EVENTS, &SERIAL) {
            Ok(player) => (Some(player), None),
            Err(error) => (None, Some(crate::watch::player_error_text(lang, &error))),
        };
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
        let audio = Self {
            lang,
            client,
            proxy: None,
            player,
            queue: Vec::new(),
            index: 0,
            status: PlayerStatus::default(),
            offset: 0.0,
            seek_preview: None,
            end_handled: false,
            error,
            show_queue: false,
            lyrics: None,
            show_lyrics: false,
            repeat: Repeat::Off,
        };
        (audio, proxy)
    }

    /// Whether this player streams from `client`'s server.
    pub fn serves(&self, client: &ApiClient) -> bool {
        self.client.address() == client.address()
    }

    pub fn current(&self) -> Option<&Track> {
        self.queue.get(self.index)
    }

    /// Replaces the queue and plays from `index`.
    pub fn play(&mut self, tracks: Vec<Track>, index: usize) -> Task<Message> {
        let leave = self.beat_left();
        self.queue = tracks;
        self.index = index.min(self.queue.len().saturating_sub(1));
        Task::batch([leave, self.load_current(0.0)])
    }

    /// Appends to the queue; starts playing if nothing was queued.
    pub fn enqueue(&mut self, tracks: Vec<Track>) -> Task<Message> {
        let was_empty = self.queue.is_empty();
        self.queue.extend(tracks);
        if was_empty {
            self.index = 0;
            return self.load_current(0.0);
        }
        Task::none()
    }

    /// Pauses (e.g. a video starts).
    pub fn pause(&mut self) -> Task<Message> {
        if let Some(player) = &mut self.player
            && self.status.state == PlaybackState::Playing
        {
            let _ = player.set_paused(true);
            return self.beat(false, false);
        }
        Task::none()
    }

    /// Stops and reports the current track as left.
    pub fn shutdown(&mut self) -> Task<Message> {
        let beat = self.beat_left();
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
        self.queue.clear();
        beat
    }

    fn load_current(&mut self, start: f64) -> Task<Message> {
        self.end_handled = false;
        self.offset = 0.0;
        self.seek_preview = None;
        // The old track's position must not leak into the new one's reports.
        self.status.position = None;
        self.status.duration = None;
        self.status.ended = false;
        let Some(track) = self.queue.get(self.index).cloned() else {
            return Task::none();
        };
        let (Some(player), Some(proxy)) = (&mut self.player, &self.proxy) else {
            // Plays when the proxy is ready.
            return Task::none();
        };
        let url = proxy.local_url(&track.stream_path(start));
        let mpv_start = if track.native {
            Duration::from_secs_f64(start.max(0.0))
        } else {
            self.offset = if start > 0.5 { start } else { 0.0 };
            Duration::ZERO
        };
        if let Err(e) = player.load(&url, mpv_start) {
            self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed")));
        } else {
            self.error = None;
        }
        let lyrics = if self.show_lyrics {
            self.load_lyrics()
        } else {
            Task::none()
        };
        Task::batch([lyrics, self.beat(true, false)])
    }

    fn load_lyrics(&mut self) -> Task<Message> {
        let Some(track) = self.current() else {
            return Task::none();
        };
        if self.lyrics.as_ref().map(|l| l.0.as_str()) == Some(track.id.as_str()) {
            return Task::none();
        }
        let id = track.id.clone();
        if !track.has_lyrics {
            self.lyrics = Some((id, None));
            return Task::none();
        }
        let client = self.client.clone();
        Task::perform(
            {
                let id = id.clone();
                async move { client.lyrics(&id).await }
            },
            move |r| Message::LyricsLoaded(id.clone(), Box::new(r)),
        )
    }

    fn position(&self) -> f64 {
        self.status.position.map_or(0.0, |p| p.as_secs_f64()) + self.offset
    }

    fn duration(&self) -> Option<f64> {
        self.current()
            .and_then(|t| t.duration_seconds)
            .or(self.status.duration.map(|d| d.as_secs_f64() + self.offset))
    }

    fn beat(&self, playing: bool, ended: bool) -> Task<Message> {
        let Some(track) = self.current() else {
            return Task::none();
        };
        let mut beat = MusicHeartbeat::new(&track.id, self.position(), self.duration(), playing);
        beat.ended = ended;
        let client = self.client.clone();
        Task::perform(async move { client.music_heartbeat(&beat).await }, |r| {
            Message::Beat(Box::new(r))
        })
    }

    /// The "let go of it" report of the current track.
    fn beat_left(&self) -> Task<Message> {
        if self.queue.is_empty() {
            return Task::none();
        }
        self.beat(false, true)
    }

    fn go_to(&mut self, index: usize) -> Task<Message> {
        if index >= self.queue.len() {
            return Task::none();
        }
        let leave = self.beat_left();
        self.index = index;
        Task::batch([leave, self.load_current(0.0)])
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
                iced::time::every(Duration::from_secs(MUSIC_HEARTBEAT_SECONDS))
                    .map(|_| Message::Heartbeat),
            );
        }
        Subscription::batch(subs)
    }

    /// Handles a message. `Close` is handled by the app.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Close => Task::none(),
            Message::ProxyReady(result) => match result {
                Ok(proxy) => {
                    self.proxy = Some(proxy);
                    self.load_current(0.0)
                }
                Err(e) => {
                    self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed")));
                    Task::none()
                }
            },
            Message::Player(event) => self.on_event(event),
            Message::TogglePause => {
                let Some(player) = &mut self.player else {
                    return Task::none();
                };
                if self.status.ended {
                    return self.load_current(0.0);
                }
                let pause = !self.status.paused;
                let _ = player.set_paused(pause);
                self.status = player.status();
                self.beat(!pause, false)
            }
            Message::Next => match (self.index + 1 < self.queue.len(), self.repeat) {
                (true, _) => self.go_to(self.index + 1),
                (false, Repeat::All) => self.go_to(0),
                (false, _) => Task::none(),
            },
            Message::CycleRepeat => {
                self.repeat = self.repeat.next();
                Task::none()
            }
            Message::Previous => {
                // Like other players: restart the track after 3 seconds.
                if self.position() > 3.0 || self.index == 0 {
                    return self.seek_to(0.0);
                }
                self.go_to(self.index - 1)
            }
            Message::JumpTo(index) => self.go_to(index),
            Message::SeekDrag(value) => {
                self.seek_preview = Some(value);
                Task::none()
            }
            Message::SeekRelease => {
                let Some(target) = self.seek_preview.take() else {
                    return Task::none();
                };
                self.seek_to(f64::from(target))
            }
            Message::SeekTo(seconds) => self.seek_to(seconds),
            Message::Volume(volume) => {
                if let Some(player) = &mut self.player {
                    let _ = player.set_volume(f64::from(volume));
                    self.status = player.status();
                }
                Task::none()
            }
            Message::ToggleQueue => {
                self.show_queue = !self.show_queue;
                self.show_lyrics = false;
                Task::none()
            }
            Message::ToggleLyrics => {
                self.show_lyrics = !self.show_lyrics;
                self.show_queue = false;
                if self.show_lyrics {
                    return self.load_lyrics();
                }
                Task::none()
            }
            Message::LyricsLoaded(id, result) => {
                if self.current().map(|t| t.id.as_str()) == Some(id.as_str()) {
                    self.lyrics = Some((id, (*result).unwrap_or(None)));
                }
                Task::none()
            }
            Message::Heartbeat => {
                if self.status.state == PlaybackState::Playing {
                    self.beat(true, false)
                } else {
                    Task::none()
                }
            }
            Message::Beat(result) => {
                if let Err(error) = *result {
                    tracing::debug!(?error, "music heartbeat failed");
                }
                Task::none()
            }
        }
    }

    fn seek_to(&mut self, seconds: f64) -> Task<Message> {
        let Some(track) = self.current() else {
            return Task::none();
        };
        if track.native {
            if let Some(player) = &mut self.player {
                let _ = player.seek(Duration::from_secs_f64(seconds.max(0.0)));
            }
            Task::none()
        } else {
            self.load_current(seconds)
        }
    }

    fn on_event(&mut self, event: PlayerEvent) -> Task<Message> {
        let Some(player) = &self.player else {
            return Task::none();
        };
        self.status = player.status();
        if self.status.ended && !self.end_handled && !self.queue.is_empty() {
            self.end_handled = true;
            let ended = self.beat(false, true);
            if let Some(next) = self.repeat.after(self.index, self.queue.len()) {
                self.index = next;
                return Task::batch([ended, self.load_current(0.0)]);
            }
            return ended;
        }
        if let PlayerEvent::Error(e) = event {
            self.error = Some(format!("{} {e}", tr(self.lang, "music.player_failed")));
        }
        Task::none()
    }

    /// What the system media controls show.
    pub fn now_playing(&self) -> Option<crate::media::NowPlaying> {
        let track = self.current()?;
        Some(crate::media::NowPlaying {
            title: track.title.clone(),
            artist: Some(track.artist.clone()).filter(|a| !a.is_empty()),
            album: Some(track.album.clone()).filter(|a| !a.is_empty()),
            duration: self.duration(),
            playing: self.status.state == PlaybackState::Playing,
        })
    }

    /// The message for a command of the system media controls.
    pub fn media_message(&self, command: crate::media::Command) -> Option<Message> {
        use crate::media::Command;
        let playing = self.status.state == PlaybackState::Playing;
        Some(match command {
            Command::Toggle => Message::TogglePause,
            Command::Play if !playing => Message::TogglePause,
            Command::Pause | Command::Stop if playing => Message::TogglePause,
            Command::Next => Message::Next,
            Command::Previous => Message::Previous,
            Command::SeekBy(by) => Message::SeekTo((self.position() + by).max(0.0)),
            Command::SetPosition(at) => Message::SeekTo(at),
            _ => return None,
        })
    }

    // ---- view --------------------------------------------------------------

    /// The bar under the page, with the queue or lyrics above it when open.
    pub fn view<'a>(&'a self, images: &'a Images) -> Element<'a, Message> {
        let t = |key| tr(self.lang, key);
        let Some(track) = self.current() else {
            return column![].into();
        };
        let cover: Element<'a, Message> = match track.cover_url().and_then(|c| images.get(&c)) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Fill)
                .width(Length::Fixed(48.0))
                .height(Length::Fixed(48.0))
                .border_radius(4.0)
                .into(),
            None => container(widget::icon(Icon::Music, 20.0, color::TEXT_DISABLED))
                .center(Length::Fixed(48.0))
                .style(style::container_placeholder)
                .into(),
        };
        let info = column![
            text(track.title.as_str())
                .size(font::SM)
                .wrapping(text::Wrapping::None),
            text(track.artist.as_str())
                .size(font::XS)
                .color(color::TEXT_MUTED)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fixed(220.0))
        .clip(true);

        let playing = self.status.state == PlaybackState::Playing;
        let controls = row![
            widget::icon_button(Icon::Previous).on_press(Message::Previous),
            widget::icon_button(if playing { Icon::Pause } else { Icon::Play })
                .on_press(Message::TogglePause),
            widget::icon_button(Icon::Next).on_press_maybe(
                (self.index + 1 < self.queue.len() || self.repeat == Repeat::All)
                    .then_some(Message::Next),
            ),
        ]
        .spacing(gap::S1)
        .align_y(Alignment::Center);

        let duration = self.duration().unwrap_or(0.0).max(1.0) as f32;
        let position = self
            .seek_preview
            .unwrap_or(self.position() as f32)
            .clamp(0.0, duration);
        let seek = row![
            text(crate::music::duration(f64::from(position)))
                .size(font::XS)
                .color(color::TEXT_MUTED),
            slider(0.0..=duration, position, Message::SeekDrag)
                .on_release(Message::SeekRelease)
                .step(1.0_f32),
            text(crate::music::duration(f64::from(duration)))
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
                .width(Length::Fixed(90.0)),
        ]
        .spacing(gap::S1)
        .align_y(Alignment::Center);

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
            volume,
            tooltip(
                row![
                    toggle(
                        Icon::Repeat,
                        self.repeat != Repeat::Off,
                        Message::CycleRepeat
                    ),
                    text(if self.repeat == Repeat::One { "1" } else { "" })
                        .size(font::XS)
                        .color(color::GOLD),
                ]
                .align_y(Alignment::Center),
                container(
                    text(t(match self.repeat {
                        Repeat::Off => "music.repeat_off",
                        Repeat::All => "music.repeat_all",
                        Repeat::One => "music.repeat_one",
                    }))
                    .size(font::XS)
                )
                .padding(gap::S1_5)
                .style(style::container_raised),
                tooltip::Position::Top,
            ),
            toggle(Icon::Subtitles, self.show_lyrics, Message::ToggleLyrics),
            toggle(Icon::Queue, self.show_queue, Message::ToggleQueue),
            widget::icon_button(Icon::Close).on_press(Message::Close),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .padding(Padding::from([gap::S2, gap::S6]));

        let mut out = Column::new();
        if self.show_queue {
            out = out.push(self.queue_view(t("music.queue")));
        }
        if self.show_lyrics {
            out = out.push(self.lyrics_view());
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

    fn queue_view<'a>(&'a self, title: &'a str) -> Element<'a, Message> {
        let rows = Column::with_children(self.queue.iter().enumerate().map(|(i, track)| {
            let current = i == self.index;
            button(
                row![
                    text(track.title.as_str())
                        .size(font::SM)
                        .color(if current {
                            color::GOLD
                        } else {
                            color::TEXT_PRIMARY
                        })
                        .width(Length::Fill),
                    text(track.artist.as_str())
                        .size(font::XS)
                        .color(color::TEXT_MUTED),
                ]
                .spacing(gap::S3),
            )
            .padding(Padding::from([gap::S1, gap::S2]))
            .width(Length::Fill)
            .style(style::button_row(current))
            .on_press(Message::JumpTo(i))
            .into()
        }));
        container(
            column![
                widget::section_title(title),
                widget::vertical_scroll(rows).height(Length::Fixed(220.0))
            ]
            .spacing(gap::S2),
        )
        .padding(Padding::from([gap::S3, gap::S6]))
        .into()
    }

    fn lyrics_view(&self) -> Element<'_, Message> {
        let body: Element<'_, Message> = match &self.lyrics {
            Some((_, Some(lyrics))) => {
                let lines = lyrics.lines();
                let now = self.position();
                let timed = lyrics.kind == "lrc";
                // The current line and a few around it.
                let current = if timed {
                    lines.iter().rposition(|(t, _)| *t <= now).unwrap_or(0)
                } else {
                    0
                };
                let start = if timed { current.saturating_sub(3) } else { 0 };
                let end = if timed {
                    (current + 6).min(lines.len())
                } else {
                    lines.len()
                };
                let shown = Column::with_children(lines[start..end].iter().enumerate().map(
                    |(i, (_, line))| {
                        let active = timed && start + i == current;
                        text(line.clone())
                            .size(if active { font::BASE } else { font::SM })
                            .color(if active {
                                color::GOLD
                            } else {
                                color::TEXT_BODY
                            })
                            .into()
                    },
                ))
                .spacing(gap::S1);
                if timed {
                    shown.into()
                } else {
                    widget::vertical_scroll(shown)
                        .height(Length::Fixed(220.0))
                        .into()
                }
            }
            Some((_, None)) => widget::muted(tr(self.lang, "music.no_lyrics")).into(),
            None => widget::muted(tr(self.lang, "common.loading")).into(),
        };
        container(
            column![widget::section_title(tr(self.lang, "music.lyrics")), body].spacing(gap::S2),
        )
        .padding(Padding::from([gap::S3, gap::S6]))
        .into()
    }

    /// Covers the bar needs.
    pub fn images(&self) -> Vec<(String, Shape)> {
        self.current()
            .and_then(Track::cover_url)
            .map(|c| vec![(c, Shape::Square)])
            .unwrap_or_default()
    }
}

/// An audio-only libmpv player whose events go to `slot`; `serial` is
/// bumped so the subscription picks the new receiver up.
pub(crate) fn create_player(
    volume: f32,
    slot: &'static EventSlot,
    serial: &'static AtomicU64,
) -> Result<MpvPlayer, PlayerError> {
    let library = crate::watch::mpv_library().map_err(PlayerError::Unavailable)?;
    let (sender, receiver) = mpsc::unbounded();
    let options = MpvOptions {
        video: false,
        cache: CacheSize::AUDIO,
        preferences: vec![(
            "volume".to_owned(),
            format!("{:.0}", volume.clamp(0.0, 100.0)),
        )],
        ..MpvOptions::default()
    };
    let player = MpvPlayer::new(
        library,
        &options,
        Arc::new(move |event| {
            let _ = sender.unbounded_send(event);
        }),
    )?;
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(receiver);
    serial.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(player)
}

#[cfg(test)]
mod repeat_tests {
    use super::Repeat;

    #[test]
    fn repeat_order() {
        assert_eq!(Repeat::Off.after(0, 3), Some(1));
        assert_eq!(Repeat::Off.after(2, 3), None);
        assert_eq!(Repeat::All.after(2, 3), Some(0));
        assert_eq!(Repeat::One.after(2, 3), Some(2));
        assert_eq!(Repeat::All.after(0, 0), None);
    }
}
