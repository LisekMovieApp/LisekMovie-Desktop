//! Live TV player: one channel at a time, the next and the previous one a
//! key away.
//!
//! A channel has no position, no end and no reports to the server: the
//! server keeps a session alive while its segments are fetched, and
//! [`LivePlayer::stop`] ends it. A broken stream is asked for again; an IPTV
//! stream that never played is asked for re-encoded once.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, image, mouse_area, row, slider, stack, text};
use iced::{
    Alignment, Background, Color, ContentFit, Element, Length, Padding, Subscription, Task,
};

use lisek_core::{
    ApiClient, ApiError, LiveChannel, LiveKey, LiveProgram, LiveSession, LiveSource, StreamProxy,
};
use lisek_player::mpv::MpvPlayer;
use lisek_player::{PlaybackState, Player, PlayerEvent, PlayerStatus};
use lisek_storage::Settings;
use lisek_ui::theme::style;
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, widget};

use crate::app::{api_error_text, sleep};
use crate::i18n::{Lang, tr};
use crate::watch::{create_player, player_error_text, player_subscription};

const CONTROLS_TIMEOUT: Duration = Duration::from_secs(4);

/// Keys held down pass channels by; only the one stopped at is asked for.
const ZAP_DELAY: Duration = Duration::from_millis(350);

/// Waits before a broken stream is asked for again.
const RETRY_DELAYS: [u64; 6] = [1, 2, 4, 8, 15, 30];

/// A stream that played this long starts counting retries anew.
const STEADY: Duration = Duration::from_secs(30);

/// Nothing arrived for this long: the stream is asked for again.
const DEAD_STALL: Duration = Duration::from_secs(25);

/// After a longer pause the server has dropped what comes next, so playing
/// goes on with what is on air now.
const LONG_PAUSE: Duration = Duration::from_secs(15);

/// How often what is on now and next is asked for.
pub const REFRESH: Duration = Duration::from_secs(60);

/// Numbers every request for a stream, so that an answer nobody waits for
/// any more is known (and its session ended).
static REQUESTS: AtomicU64 = AtomicU64::new(0);

// ---- times ------------------------------------------------------------------

/// A time from the server.
pub fn moment(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// "18:30" on the viewer's clock.
pub fn clock(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%H:%M").to_string()
}

/// "18:30–19:15".
pub fn clock_range(program: &LiveProgram) -> Option<String> {
    let (start, end) = (moment(&program.starts_at)?, moment(&program.ends_at)?);
    Some(format!("{}–{}", clock(start), clock(end)))
}

/// How far a programme is, 0 to 1; `None` when it is not on.
pub fn progress(program: &LiveProgram, now: DateTime<Utc>) -> Option<f32> {
    let (start, end) = (moment(&program.starts_at)?, moment(&program.ends_at)?);
    if now < start || now >= end {
        return None;
    }
    let ms = |d: chrono::Duration| d.num_milliseconds() as f32;
    Some(ms(now - start) / ms(end - start))
}

/// What is on now and what follows. The list may be a minute old, so a
/// programme that has ended gives way to the next one.
pub fn on_air(
    channel: &LiveChannel,
    at: DateTime<Utc>,
) -> (Option<&LiveProgram>, Option<&LiveProgram>) {
    let over = channel
        .now
        .as_ref()
        .and_then(|p| moment(&p.ends_at))
        .is_some_and(|end| at >= end);
    let next = channel.next.as_ref();
    if over || channel.now.is_none() {
        return match next.filter(|p| progress(p, at).is_some()) {
            Some(now) => (Some(now), None),
            None => (None, next),
        };
    }
    (channel.now.as_ref(), next)
}

/// Why a channel does not play, in the viewer's words.
fn error_text(lang: Lang, error: &ApiError) -> String {
    let key = match error {
        ApiError::Http { code, .. } => match code.as_deref() {
            Some("tv_capacity_reached" | "live_capacity_reached") => "live.capacity",
            Some("tv_stream_unavailable" | "live_stream_unavailable") => "live.unavailable",
            Some("channel_not_found") => "live.not_found",
            _ => return api_error_text(lang, error),
        },
        _ => return api_error_text(lang, error),
    };
    tr(lang, key).to_owned()
}

// ---- the player ---------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Tuned {
    session: LiveSession,
    proxy: Option<Arc<StreamProxy>>,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// To the app.
    Close,
    SessionLost,
    /// The zapping stopped: ask for the channel.
    Ask(u64),
    Tuned(u64, Box<Result<Tuned, ApiError>>),
    /// The late session was ended.
    Stopped,
    Player(PlayerEvent),
    FrameReady(Result<image::Allocation, image::Error>),
    Tick,
    Refresh,
    Listed(Vec<LiveChannel>),
    /// Channels forward (negative: back).
    Zap(i32),
    Retry,
    TogglePause,
    ToggleMute,
    Volume(f32),
    MouseMoved,
    ToggleFullscreen,
    Key(keyboard::Event),
}

pub struct LivePlayer {
    lang: Lang,
    client: ApiClient,
    /// The list the channel was picked from: zapping goes through it.
    channels: Vec<LiveChannel>,
    index: usize,
    player: Option<MpvPlayer>,
    status: PlayerStatus,
    session: Option<LiveSession>,
    proxy: Option<Arc<StreamProxy>>,
    /// The request whose answer is waited for.
    request: u64,
    /// Asked for re-encoded.
    transcode: bool,
    /// The channel has shown a picture (or sound).
    played: bool,
    retries: usize,
    retry_at: Option<Instant>,
    playing_since: Option<Instant>,
    stalled_since: Option<Instant>,
    paused_since: Option<Instant>,
    error: Option<String>,
    frame: Option<image::Allocation>,
    frame_uploading: bool,
    frame_waiting: bool,
    last_motion: Instant,
    fullscreen: bool,
}

impl std::fmt::Debug for LivePlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LivePlayer")
            .field("channel", &self.channel().name)
            .field("status", &self.status.state)
            .finish_non_exhaustive()
    }
}

/// Ends the session of an answer that came after the player closed.
pub fn end_late(client: &ApiClient, message: Message) -> Task<Message> {
    match message {
        Message::Tuned(_, result) => match *result {
            Ok(tuned) => end(client, Some(tuned.session)),
            Err(_) => Task::none(),
        },
        _ => Task::none(),
    }
}

fn end(client: &ApiClient, session: Option<LiveSession>) -> Task<Message> {
    let Some(session) = session else {
        return Task::none();
    };
    let client = client.clone();
    Task::perform(
        async move {
            if let Err(error) = client.stop_live(&session).await {
                tracing::debug!(?error, "the live session was not ended");
            }
        },
        |()| Message::Stopped,
    )
}

impl LivePlayer {
    /// Opens the player on `channels[index]`.
    pub fn open(
        lang: Lang,
        client: ApiClient,
        channels: Vec<LiveChannel>,
        index: usize,
        size: (f32, f32),
        settings: &Settings,
    ) -> Option<(Self, Task<Message>)> {
        if index >= channels.len() {
            return None;
        }
        let (player, error) = match create_player(settings) {
            Ok((player, _)) => (Some(player), None),
            Err(error) => (None, Some(player_error_text(lang, &error))),
        };
        let mut live = Self {
            lang,
            client,
            channels,
            index,
            player,
            status: PlayerStatus::default(),
            session: None,
            proxy: None,
            request: 0,
            transcode: false,
            played: false,
            retries: 0,
            retry_at: None,
            playing_since: None,
            stalled_since: None,
            paused_since: None,
            error,
            frame: None,
            frame_uploading: false,
            frame_waiting: false,
            last_motion: Instant::now(),
            fullscreen: false,
        };
        live.resize(size);
        let task = if live.player.is_some() {
            live.ask()
        } else {
            Task::none()
        };
        Some((live, task))
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn resize(&mut self, size: (f32, f32)) {
        if let Some(player) = &self.player {
            player.set_video_size(size.0.round() as u32, size.1.round() as u32);
        }
    }

    pub fn channel(&self) -> &LiveChannel {
        &self.channels[self.index]
    }

    /// Volume to keep, once the player reported it.
    pub fn volume(&self) -> Option<f32> {
        self.player
            .as_ref()
            .filter(|_| self.played)
            .map(|p| p.status().volume as f32)
    }

    /// Whether a channel is on (or paused), for the remote commands.
    pub fn is_on(&self) -> bool {
        self.session.is_some() && self.error.is_none()
    }

    pub fn now_playing(&self) -> crate::media::NowPlaying {
        crate::media::NowPlaying {
            title: self.channel().name.clone(),
            artist: on_air(self.channel(), Utc::now())
                .0
                .map(|p| p.title.clone()),
            album: None,
            duration: None,
            playing: self.is_on() && !self.status.paused,
        }
    }

    pub fn media_message(&self, command: crate::media::Command) -> Option<Message> {
        use crate::media::Command;
        let playing = !self.status.paused;
        Some(match command {
            Command::Toggle => Message::TogglePause,
            Command::Play if !playing => Message::TogglePause,
            Command::Pause | Command::Stop if playing => Message::TogglePause,
            Command::Next => Message::Zap(1),
            Command::Previous => Message::Zap(-1),
            _ => return None,
        })
    }

    pub fn subscription(&self, minimized: bool) -> Subscription<Message> {
        let mut subs = vec![
            player_subscription().map(Message::Player),
            iced::time::every(REFRESH).map(|_| Message::Refresh),
        ];
        // Minimized: only a stream that has to be asked for again.
        if !minimized || self.retry_at.is_some() || self.stalled_since.is_some() {
            subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    /// Stops the picture and ends the server session.
    pub fn stop(&mut self) -> Task<Message> {
        self.halt();
        end(&self.client, self.session.take())
    }

    /// The end of the session as a future, for closing the window.
    pub fn final_stop(&mut self) -> Option<impl Future<Output = ()> + Send + 'static> {
        self.halt();
        let session = self.session.take()?;
        let client = self.client.clone();
        Some(async move {
            let _ = client.stop_live(&session).await;
        })
    }

    fn halt(&mut self) {
        // An answer on its way is not for anybody now.
        self.request = 0;
        if let Some(player) = &mut self.player {
            let _ = player.stop();
        }
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    // ---- tuning ----------------------------------------------------------------

    /// Asks the server for the current channel.
    fn ask(&mut self) -> Task<Message> {
        let number = REQUESTS.fetch_add(1, Ordering::Relaxed) + 1;
        self.request = number;
        self.error = None;
        self.retry_at = None;
        self.playing_since = None;
        self.stalled_since = None;
        self.paused_since = None;
        let (client, key, transcode) = (
            self.client.clone(),
            self.channel().key(),
            self.transcode && self.channel().source == LiveSource::Iptv,
        );
        let proxy = self.proxy.clone();
        Task::perform(
            async move {
                let proxy = match proxy {
                    None if client.address().is_encrypted() => {
                        Some(Arc::new(StreamProxy::start(&client).await?))
                    }
                    kept => kept,
                };
                let session = client.play_live(&key, transcode).await?;
                Ok(Tuned { session, proxy })
            },
            move |r| Message::Tuned(number, Box::new(r)),
        )
    }

    /// Ends the session and asks for the channel anew.
    fn again(&mut self) -> Task<Message> {
        let stop = self.stop();
        Task::batch([stop, self.ask()])
    }

    fn zap(&mut self, by: i32) -> Task<Message> {
        self.last_motion = Instant::now();
        if self.channels.len() < 2 || self.player.is_none() {
            return Task::none();
        }
        let count = self.channels.len() as i32;
        self.index = (self.index as i32 + by).rem_euclid(count) as usize;
        let stop = self.stop();
        self.transcode = false;
        self.played = false;
        self.retries = 0;
        self.retry_at = None;
        self.error = None;
        self.frame = None;
        let number = REQUESTS.fetch_add(1, Ordering::Relaxed) + 1;
        self.request = number;
        let wait = Task::perform(sleep(ZAP_DELAY), move |()| Message::Ask(number));
        Task::batch([stop, wait])
    }

    fn on_tuned(&mut self, result: Result<Tuned, ApiError>) -> Task<Message> {
        self.request = 0;
        let tuned = match result {
            Ok(tuned) => tuned,
            Err(error) if error.status() == Some(401) => return Task::done(Message::SessionLost),
            Err(error) => {
                tracing::warn!(?error, "the channel was not opened");
                // It did play: the server may be restarting.
                if self.played && error.is_temporary() && self.wait_to_retry() {
                    return Task::none();
                }
                self.error = Some(error_text(self.lang, &error));
                return Task::none();
            }
        };
        let url = match &tuned.proxy {
            Some(proxy) => proxy.local_url(&tuned.session.stream_url),
            None => self
                .client
                .stream_url(&tuned.session.stream_url)
                .to_string(),
        };
        self.proxy = tuned.proxy;
        self.session = Some(tuned.session);
        if let Some(player) = &mut self.player {
            if let Err(error) = player.load(&url, Duration::ZERO) {
                self.error = Some(error.to_string());
            }
            self.status = player.status();
        }
        self.last_motion = Instant::now();
        Task::none()
    }

    /// Plans the next try; `false` when there were enough.
    fn wait_to_retry(&mut self) -> bool {
        let Some(delay) = RETRY_DELAYS.get(self.retries) else {
            return false;
        };
        self.retries += 1;
        self.retry_at = Some(Instant::now() + Duration::from_secs(*delay));
        true
    }

    /// The stream ended or cannot be played. A channel has no end, so either
    /// way it broke.
    fn on_broken(&mut self) -> Task<Message> {
        // Not again while the next try is already planned.
        if self.session.is_none() || self.retry_at.is_some() {
            return Task::none();
        }
        let first = !self.played;
        let stop = self.stop();
        self.playing_since = None;
        self.stalled_since = None;
        if first && self.channel().source == LiveSource::Iptv && !self.transcode {
            self.transcode = true;
            return Task::batch([stop, self.ask()]);
        }
        if !self.wait_to_retry() {
            self.error = Some(self.t("live.failed").to_owned());
        }
        stop
    }

    /// Follows playing, waiting and pausing.
    fn track(&mut self) {
        let now = Instant::now();
        let paused = self.status.paused;
        // Without a session the status is still that of the last channel.
        let playing = self.session.is_some()
            && self.status.state == PlaybackState::Playing
            && !self.status.buffering;
        if playing {
            self.played = true;
            self.playing_since.get_or_insert(now);
        } else {
            self.playing_since = None;
        }
        if playing || paused || self.session.is_none() {
            self.stalled_since = None;
        } else {
            self.stalled_since.get_or_insert(now);
        }
        if paused {
            self.paused_since.get_or_insert(now);
        } else {
            self.paused_since = None;
        }
        if self.playing_since.is_some_and(|s| s.elapsed() >= STEADY) {
            self.retries = 0;
        }
    }

    // ---- update ----------------------------------------------------------------

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // Handled by the app.
            Message::Close | Message::SessionLost | Message::Stopped => Task::none(),
            Message::Ask(number) if number == self.request => self.ask(),
            Message::Ask(_) => Task::none(),
            Message::Tuned(number, result) if number == self.request => self.on_tuned(*result),
            Message::Tuned(..) => end_late(&self.client, message),
            Message::Player(event) => self.on_player(event),
            Message::FrameReady(result) => {
                self.frame_uploading = false;
                match result {
                    // Not the last picture of the channel just left.
                    Ok(allocation) if self.session.is_some() => self.frame = Some(allocation),
                    Ok(_) => {}
                    Err(error) => tracing::debug!(?error, "video frame upload failed"),
                }
                if std::mem::take(&mut self.frame_waiting) {
                    return self.upload_frame();
                }
                Task::none()
            }
            Message::Tick => {
                let now = Instant::now();
                self.track();
                if self.retry_at.is_some_and(|at| now >= at) {
                    return self.ask();
                }
                if self
                    .stalled_since
                    .is_some_and(|since| now.duration_since(since) >= DEAD_STALL)
                {
                    return self.on_broken();
                }
                Task::none()
            }
            Message::Refresh => {
                let client = self.client.clone();
                Task::perform(
                    async move { client.live_channels().await.unwrap_or_default() },
                    Message::Listed,
                )
            }
            Message::Listed(fresh) => {
                let mut fresh: std::collections::HashMap<LiveKey, LiveChannel> =
                    fresh.into_iter().map(|c| (c.key(), c)).collect();
                for channel in &mut self.channels {
                    if let Some(new) = fresh.remove(&channel.key()) {
                        *channel = new;
                    }
                }
                Task::none()
            }
            Message::Zap(by) => self.zap(by),
            Message::Retry => {
                if self.player.is_none() {
                    return Task::none();
                }
                self.retries = 0;
                self.again()
            }
            Message::TogglePause => {
                self.last_motion = Instant::now();
                if self.session.is_none() {
                    return Task::none();
                }
                if self.status.paused && self.paused_since.is_some_and(|s| s.elapsed() > LONG_PAUSE)
                {
                    return self.again();
                }
                if let Some(player) = &mut self.player {
                    let _ = player.set_paused(!self.status.paused);
                }
                Task::none()
            }
            Message::ToggleMute => {
                if let Some(player) = &mut self.player {
                    let _ = player.set_muted(!self.status.muted);
                }
                Task::none()
            }
            Message::Volume(volume) => {
                self.last_motion = Instant::now();
                if let Some(player) = &mut self.player {
                    let _ = player.set_volume(f64::from(volume));
                    if self.status.muted {
                        let _ = player.set_muted(false);
                    }
                }
                Task::none()
            }
            Message::MouseMoved => {
                self.last_motion = Instant::now();
                Task::none()
            }
            Message::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                let mode = if self.fullscreen {
                    iced::window::Mode::Fullscreen
                } else {
                    iced::window::Mode::Windowed
                };
                iced::window::latest().and_then(move |id| iced::window::set_mode(id, mode))
            }
            Message::Key(event) => match self.key_message(event) {
                Some(message) => Task::done(message),
                None => Task::none(),
            },
        }
    }

    fn key_message(&self, event: keyboard::Event) -> Option<Message> {
        let keyboard::Event::KeyPressed { key, .. } = event else {
            return None;
        };
        let volume = |by: f64| Message::Volume((self.status.volume + by).clamp(0.0, 100.0) as f32);
        Some(match key.as_ref() {
            Key::Named(Named::ArrowUp | Named::PageUp | Named::ChannelDown) => Message::Zap(-1),
            Key::Named(Named::ArrowDown | Named::PageDown | Named::ChannelUp) => Message::Zap(1),
            Key::Named(Named::ArrowLeft) => volume(-5.0),
            Key::Named(Named::ArrowRight) => volume(5.0),
            Key::Named(Named::Space) => Message::TogglePause,
            Key::Character(c) if c.eq_ignore_ascii_case("k") => Message::TogglePause,
            Key::Character(c) if c.eq_ignore_ascii_case("m") => Message::ToggleMute,
            Key::Character(c) if c.eq_ignore_ascii_case("f") => Message::ToggleFullscreen,
            Key::Named(Named::Escape) if self.fullscreen => Message::ToggleFullscreen,
            Key::Named(Named::Escape | Named::BrowserBack) => Message::Close,
            _ => return None,
        })
    }

    fn on_player(&mut self, event: PlayerEvent) -> Task<Message> {
        let Some(player) = &self.player else {
            return Task::none();
        };
        if event == PlayerEvent::Frame {
            if self.frame_uploading {
                self.frame_waiting = true;
                return Task::none();
            }
            return self.upload_frame();
        }
        self.status = player.status();
        self.track();
        if self.status.ended || matches!(event, PlayerEvent::Error(_)) {
            if let PlayerEvent::Error(error) = &event {
                tracing::warn!(%error, "the channel stopped");
            }
            return self.on_broken();
        }
        Task::none()
    }

    fn upload_frame(&mut self) -> Task<Message> {
        let Some(frame) = self.player.as_ref().and_then(|p| p.take_frame()) else {
            return Task::none();
        };
        self.frame_uploading = true;
        let handle = image::Handle::from_rgba(frame.width, frame.height, frame.pixels);
        image::allocate(handle).map(Message::FrameReady)
    }

    // ---- view ------------------------------------------------------------------

    fn controls_visible(&self) -> bool {
        self.status.state != PlaybackState::Playing || self.last_motion.elapsed() < CONTROLS_TIMEOUT
    }

    pub fn view(&self) -> Element<'_, Message> {
        let video: Element<'_, Message> = match &self.frame {
            Some(frame) => image(frame.handle().clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            None => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };
        let mut layers: Vec<Element<'_, Message>> = vec![
            container(video)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::BLACK)),
                    ..container::Style::default()
                })
                .into(),
        ];
        let notice = if self.error.is_some() {
            None
        } else if self.retry_at.is_some() || (self.played && self.session.is_none()) {
            Some(self.t("player.reconnecting").to_owned())
        } else if self.session.is_none() || self.status.state == PlaybackState::Loading {
            Some(
                self.t("live.tuning")
                    .replace("{channel}", &self.channel().name),
            )
        } else {
            self.status
                .buffering
                .then(|| self.t("player.buffering").to_owned())
        };
        if let Some(notice) = notice {
            layers.push(centered(text(notice).size(font::LG)));
        }
        if self.error.is_some() || self.controls_visible() {
            layers.push(self.controls());
        }
        // Last: its buttons lie over the controls.
        if let Some(error) = &self.error {
            layers.push(self.error_view(error));
        }
        mouse_area(stack(layers).width(Length::Fill).height(Length::Fill))
            .on_move(|_| Message::MouseMoved)
            .on_press(Message::MouseMoved)
            .on_double_click(Message::ToggleFullscreen)
            .into()
    }

    fn error_view<'a>(&self, error: &str) -> Element<'a, Message> {
        let mut buttons = row![].spacing(gap::S3);
        if self.player.is_some() {
            buttons = buttons
                .push(widget::primary_button(self.t("common.retry")).on_press(Message::Retry));
        }
        buttons =
            buttons.push(widget::secondary_button(self.t("common.back")).on_press(Message::Close));
        centered(
            column![
                container(
                    text(error.to_owned())
                        .size(font::BASE)
                        .color(color::TEXT_BODY)
                )
                .max_width(640),
                buttons,
            ]
            .spacing(gap::S4)
            .align_x(Alignment::Center),
        )
    }

    fn controls(&self) -> Element<'_, Message> {
        let control = |glyph: Icon, size: f32, message: Message| {
            button(
                container(widget::icon(glyph, size, color::TEXT_STRONG))
                    .center(Length::Fixed(48.0)),
            )
            .padding(0)
            .style(style::button_player)
            .on_press(message)
        };
        let line = |value: String, size: f32, tint: Color| {
            text(value)
                .size(size)
                .color(tint)
                .wrapping(text::Wrapping::None)
        };
        let now = Utc::now();
        let (on, next) = on_air(self.channel(), now);

        let mut heading = column![
            line(self.channel().label(), font::XL2, color::TEXT_STRONG).font(widget::semibold()),
        ];
        if let Some(on) = on {
            let mut title = on.title.clone();
            if let Some(sub) = on.subtitle.as_deref().filter(|s| !s.is_empty()) {
                title = format!("{title} · {sub}");
            }
            heading = heading.push(line(title, font::BASE, color::TEXT_PRIMARY));
        }
        let top = container(
            row![control(Icon::Back, 28.0, Message::Close), heading]
                .spacing(gap::S3)
                .align_y(Alignment::Start),
        )
        .padding(Padding::from([gap::S6, gap::S8]).bottom(80.0))
        .width(Length::Fill)
        .style(style::container_player_top);

        let mut bottom = column![].spacing(gap::S2);
        if let Some((program, done)) = on.and_then(|p| Some((p, progress(p, now)?))) {
            bottom = bottom.push(
                row![
                    line(
                        clock_range(program).unwrap_or_default(),
                        font::SM,
                        color::TEXT_BODY
                    ),
                    bar(done),
                ]
                .spacing(gap::S3)
                .align_y(Alignment::Center),
            );
        }
        if let Some((program, at)) = next.and_then(|p| Some((p, moment(&p.starts_at)?))) {
            bottom = bottom.push(line(
                next_line(self.lang, at, &program.title),
                font::SM,
                color::TEXT_MUTED,
            ));
        }
        let volume_icon = if self.status.muted || self.status.volume < 1.0 {
            Icon::Muted
        } else if self.status.volume < 50.0 {
            Icon::VolumeLow
        } else {
            Icon::Volume
        };
        let mut buttons = row![control(
            if self.status.paused {
                Icon::Play
            } else {
                Icon::Pause
            },
            32.0,
            Message::TogglePause
        )]
        .spacing(gap::S1)
        .align_y(Alignment::Center);
        if self.channels.len() > 1 {
            buttons = buttons
                .push(control(Icon::Previous, 28.0, Message::Zap(-1)))
                .push(control(Icon::Next, 28.0, Message::Zap(1)));
        }
        buttons = buttons
            .push(control(volume_icon, 28.0, Message::ToggleMute))
            .push(
                slider(0.0..=100.0, self.status.volume as f32, Message::Volume)
                    .width(Length::Fixed(96.0))
                    .style(style::slider_gold),
            )
            .push(
                container(
                    container(line(
                        self.t("live.badge").to_owned(),
                        font::XS,
                        color::TEXT_ON_GOLD,
                    ))
                    .padding(Padding::from([2.0, gap::S2]))
                    .style(style::container_badge_gold),
                )
                .padding(Padding::ZERO.left(gap::S3)),
            )
            .push(Space::new().width(Length::Fill))
            .push(control(
                if self.fullscreen {
                    Icon::FullscreenExit
                } else {
                    Icon::Fullscreen
                },
                28.0,
                Message::ToggleFullscreen,
            ));
        let bottom = container(bottom.push(buttons))
            .padding(Padding::from([gap::S6, gap::S8]).top(112.0))
            .width(Length::Fill)
            .style(style::container_player_bottom);
        column![top, Space::new().height(Length::Fill), bottom].into()
    }
}

/// "18:30: title" of what follows.
pub fn next_line(lang: Lang, at: DateTime<Utc>, title: &str) -> String {
    tr(lang, "live.next")
        .replace("{time}", &clock(at))
        .replace("{title}", title)
}

fn centered<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(inner)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

/// A bar as wide as there is room.
fn bar<'a>(done: f32) -> Element<'a, Message> {
    let filled = (done.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let part = |portion: u16| {
        container(Space::new())
            .width(Length::FillPortion(portion.max(1)))
            .height(Length::Fixed(3.0))
    };
    container(row![
        part(filled).style(style::container_progress_fill),
        part(1000 - filled)
    ])
    .width(Length::Fill)
    .style(style::container_progress_track)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(title: &str, start: &str, end: &str) -> LiveProgram {
        LiveProgram {
            title: title.into(),
            starts_at: start.into(),
            ends_at: end.into(),
            ..LiveProgram::default()
        }
    }

    fn channel() -> LiveChannel {
        LiveChannel {
            now: Some(program(
                "A",
                "2026-12-22T10:00:00Z",
                "2026-12-22T11:00:00+00:00",
            )),
            next: Some(program(
                "B",
                "2026-12-22T11:00:00.5Z",
                "2026-12-22T12:00:00Z",
            )),
            ..LiveChannel::default()
        }
    }

    #[test]
    fn what_is_on_moves_with_the_clock() {
        let channel = channel();
        let titles = |at: &str| {
            let (now, next) = on_air(&channel, moment(at).unwrap());
            (
                now.map(|p| p.title.as_str()),
                next.map(|p| p.title.as_str()),
            )
        };
        assert_eq!(titles("2026-12-22T10:30:00Z"), (Some("A"), Some("B")));
        // The list was read before the programme ended.
        assert_eq!(titles("2026-12-22T11:30:00Z"), (Some("B"), None));
        assert_eq!(titles("2026-12-22T11:00:00Z"), (None, Some("B")));
    }

    #[test]
    fn progress_only_while_on() {
        let a = channel().now.unwrap();
        let at = |t: &str| progress(&a, moment(t).unwrap());
        assert_eq!(at("2026-12-22T10:15:00Z"), Some(0.25));
        assert_eq!(at("2026-12-22T09:59:00Z"), None);
        assert_eq!(at("2026-12-22T11:00:00Z"), None);
        assert_eq!(
            progress(&LiveProgram::default(), chrono::Utc::now()),
            None,
            "no times"
        );
    }

    #[test]
    fn refusals_are_explained() {
        let refused = |code: &str| ApiError::Http {
            status: 502,
            code: Some(code.into()),
            message: None,
            retry_after: None,
        };
        let said = |code: &str| error_text(Lang::En, &refused(code));
        assert_eq!(said("live_capacity_reached"), said("tv_capacity_reached"));
        assert_ne!(said("tv_capacity_reached"), said("tv_stream_unavailable"));
        assert_eq!(said("channel_not_found"), tr(Lang::En, "live.not_found"));
    }
}
