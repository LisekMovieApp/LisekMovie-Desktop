//! Music, audiobooks, the reader, video and downloads.

use iced::{Task, window};

use super::{App, Message, Screen};
use crate::browse;

impl App {
    /// Starts the music player for `client`'s server unless it runs.
    /// Returns the start task (the stream proxy).
    pub(super) fn ensure_audio(&mut self, client: lisek_core::ApiClient) -> Task<Message> {
        if self.audio.as_ref().is_some_and(|a| a.serves(&client)) {
            return Task::none();
        }
        let old = self.stop_audio();
        let (audio, task) = crate::audio::AudioPlayer::new(self.lang, client, self.settings.volume);
        self.audio = Some(Box::new(audio));
        Task::batch([old, task.map(Message::Audio)])
    }

    /// Covers for the music bar, fetched through the open browser.
    pub(super) fn audio_images(&mut self) -> Task<Message> {
        let paths = self.audio.as_ref().map(|a| a.images()).unwrap_or_default();
        let browser = match &mut self.screen {
            Screen::Browse(browser) => Some(browser),
            _ => self.stashed.as_mut(),
        };
        match browser {
            Some(browser) if !paths.is_empty() => {
                browser.request_images(paths).map(Message::Browse)
            }
            _ => Task::none(),
        }
    }

    pub(super) fn stop_audio(&mut self) -> Task<Message> {
        match self.audio.take() {
            Some(mut audio) => audio.shutdown().map(Message::Audio),
            None => Task::none(),
        }
    }

    pub(super) fn on_audio(&mut self, message: crate::audio::Message) -> Task<Message> {
        if matches!(message, crate::audio::Message::Close) {
            return self.stop_audio();
        }
        let Some(audio) = &mut self.audio else {
            return Task::none();
        };
        let before = audio.current().map(|t| t.id.clone());
        let task = audio.update(message).map(Message::Audio);
        if audio.current().map(|t| t.id.clone()) != before {
            return Task::batch([task, self.audio_images()]);
        }
        task
    }

    /// Plays an audiobook; the same book just moves to `at`.
    pub(super) fn start_book(
        &mut self,
        client: lisek_core::ApiClient,
        detail: lisek_core::AudiobookDetail,
        at: f64,
    ) -> Task<Message> {
        if let Some(book) = &mut self.book
            && book.book_id() == detail.book.id
            && book.serves(&client)
        {
            return book.play_at(at).map(Message::Book);
        }
        let old = self.stop_book();
        let (book, task) =
            crate::audiobook::BookPlayer::new(self.lang, client, detail, at, self.settings.volume);
        self.book = Some(Box::new(book));
        Task::batch([old, task.map(Message::Book), self.book_images()])
    }

    pub(super) fn stop_book(&mut self) -> Task<Message> {
        match self.book.take() {
            Some(mut book) => book.shutdown().map(Message::Book),
            None => Task::none(),
        }
    }

    /// The cover for the audiobook bar.
    fn book_images(&mut self) -> Task<Message> {
        let paths = self.book.as_ref().map(|b| b.images()).unwrap_or_default();
        let browser = match &mut self.screen {
            Screen::Browse(browser) => Some(browser),
            _ => self.stashed.as_mut(),
        };
        match browser {
            Some(browser) if !paths.is_empty() => {
                browser.request_images(paths).map(Message::Browse)
            }
            _ => Task::none(),
        }
    }

    pub(super) fn on_book(&mut self, message: crate::audiobook::Message) -> Task<Message> {
        if matches!(message, crate::audiobook::Message::Close) {
            return self.stop_book();
        }
        match &mut self.book {
            Some(book) => book.update(message).map(Message::Book),
            None => Task::none(),
        }
    }

    pub(super) fn on_reader(&mut self, message: crate::reader::Message) -> Task<Message> {
        let Screen::Read(reader) = &mut self.screen else {
            return Task::none();
        };
        if matches!(message, crate::reader::Message::Close) {
            let save = reader.save().map(Message::Reader);
            let size = reader.font_size;
            if (size - self.settings.reader_font_size).abs() > 0.1 {
                self.settings.reader_font_size = size;
                self.save_settings();
            }
            self.screen = match self.stashed.take() {
                Some(browser) => Screen::Browse(browser),
                None => Screen::Servers,
            };
            // The book page shows the new place once it is saved.
            return save.chain(Task::done(Message::Browse(browse::Message::Retry)));
        }
        reader.update(message).map(Message::Reader)
    }

    pub(super) fn start_watch(
        &mut self,
        client: lisek_core::ApiClient,
        request: crate::watch::PlayRequest,
    ) -> Task<Message> {
        let pause = self.pause_sound();
        let (watch, task) = crate::watch::Watch::open(
            self.lang,
            client,
            request,
            if self.minimized {
                (0.0, 0.0)
            } else {
                (self.width, self.height)
            },
            &self.settings,
        );
        self.screen = Screen::Watch(Box::new(watch));
        Task::batch([pause, task.map(Message::Watch)])
    }

    /// Music and audiobooks pause while a video plays.
    fn pause_sound(&mut self) -> Task<Message> {
        let music = match &mut self.audio {
            Some(audio) => audio.pause().map(Message::Audio),
            None => Task::none(),
        };
        match &mut self.book {
            Some(book) => Task::batch([music, book.pause().map(Message::Book)]),
            None => music,
        }
    }

    pub(super) fn start_live(
        &mut self,
        client: lisek_core::ApiClient,
        channels: Vec<lisek_core::LiveChannel>,
        index: usize,
    ) -> Task<Message> {
        let size = if self.minimized {
            (0.0, 0.0)
        } else {
            (self.width, self.height)
        };
        let Some((live, task)) =
            crate::live::LivePlayer::open(self.lang, client, channels, index, size, &self.settings)
        else {
            return Task::none();
        };
        let pause = self.pause_sound();
        let screen = Screen::Live(Box::new(live));
        if let Screen::Browse(browser) = std::mem::replace(&mut self.screen, screen) {
            self.stashed = Some(browser);
        }
        Task::batch([pause, task.map(Message::Live)])
    }

    /// Leaves the channel: ends its session and goes back to browsing.
    fn close_live(&mut self) -> Task<Message> {
        let Screen::Live(live) = &mut self.screen else {
            return Task::none();
        };
        let stop = live.stop().map(Message::Live);
        if let Some(volume) = live.volume()
            && (volume - self.settings.volume).abs() > 0.5
        {
            self.settings.volume = volume;
            self.save_settings();
        }
        let leave_fullscreen =
            window::latest().and_then(|id| window::set_mode(id, window::Mode::Windowed));
        self.screen = match self.stashed.take() {
            Some(browser) => Screen::Browse(browser),
            None => Screen::Servers,
        };
        Task::batch([stop, leave_fullscreen])
    }

    pub(super) fn on_live(&mut self, message: crate::live::Message) -> Task<Message> {
        use crate::live::Message as L;
        let Screen::Live(live) = &mut self.screen else {
            // A channel opened after the player closed: end it as well.
            return match self.browser() {
                Some(browser) => {
                    crate::live::end_late(&browser.client(), message).map(Message::Live)
                }
                None => Task::none(),
            };
        };
        match message {
            L::Close => {
                let close = self.close_live();
                // The account may have lost a channel meanwhile: ask for the list anew.
                let reload = match &mut self.screen {
                    Screen::Browse(browser) => browser.reload_live().map(Message::Browse),
                    _ => Task::none(),
                };
                Task::batch([close, reload])
            }
            L::SessionLost => {
                let close = self.close_live();
                Task::batch([
                    close,
                    Task::done(Message::Browse(browse::Message::SessionLost)),
                ])
            }
            message => live.update(message).map(Message::Live),
        }
    }

    /// Whether a video or a channel fills the window.
    pub(super) fn in_player(&self) -> bool {
        matches!(self.screen, Screen::Watch(_) | Screen::Live(_))
    }

    pub(super) fn close_player(&mut self) -> Task<Message> {
        match self.screen {
            Screen::Live(_) => self.on_live(crate::live::Message::Close),
            _ => self.on_watch(crate::watch::Message::Close),
        }
    }

    /// Starts downloads of the open server's films or episodes.
    pub(super) fn start_download(
        &mut self,
        requests: Vec<crate::downloads::Request>,
    ) -> Task<Message> {
        let Some(browser) = self.browser() else {
            return Task::none();
        };
        let (client, id, name) = (
            browser.client(),
            browser.server_id.clone(),
            browser.server_name.clone(),
        );
        let tasks: Vec<_> = requests
            .into_iter()
            .map(|request| {
                self.downloads
                    .start(client.clone(), id.clone(), name.clone(), request)
                    .map(Message::Downloads)
            })
            .collect();
        Task::batch(tasks)
    }

    /// Tells the browser which items have a download (its buttons show it).
    pub(super) fn sync_downloaded(&mut self) {
        let states = self.downloads.states();
        if let Some(browser) = self.browser_mut() {
            browser.downloaded = states;
        }
    }

    pub(super) fn on_downloads(&mut self, message: crate::downloads::Message) -> Task<Message> {
        use crate::downloads::Message as D;
        let task = match message {
            D::Close => {
                if matches!(self.screen, Screen::Downloads) {
                    self.screen = match self.stashed.take() {
                        Some(browser) => Screen::Browse(browser),
                        None => Screen::Servers,
                    };
                }
                Task::none()
            }
            D::Resume(id) => {
                let server = self.downloads.entry(&id).map(|e| e.server_id.clone());
                match self
                    .browser()
                    .filter(|b| Some(&b.server_id) == server.as_ref())
                {
                    Some(browser) => {
                        let client = browser.client();
                        self.downloads.resume(client, &id).map(Message::Downloads)
                    }
                    None => Task::none(),
                }
            }
            D::Play(id) => return self.play_download(&id),
            message => self.downloads.update(message).map(Message::Downloads),
        };
        self.sync_downloaded();
        task
    }

    /// Plays a downloaded file, without a server.
    fn play_download(&mut self, item_id: &str) -> Task<Message> {
        let (Some(entry), Some(path)) = (
            self.downloads.entry(item_id).cloned(),
            self.downloads.file(item_id),
        ) else {
            return Task::none();
        };
        let pause = self.pause_sound();
        let request = crate::watch::PlayRequest {
            item_id: entry.item_id.clone(),
            title: entry.title.clone(),
            from_start: false,
            start_at: Some(entry.position_seconds).filter(|p| *p > 0.0),
            ..Default::default()
        };
        let watch = crate::watch::Watch::open_local(
            self.lang,
            request,
            &path,
            if self.minimized {
                (0.0, 0.0)
            } else {
                (self.width, self.height)
            },
            &self.settings,
        );
        self.screen = Screen::Watch(Box::new(watch));
        pause
    }

    /// Keeps what was picked in the player for the next video: volume, quality
    /// and the look of subtitles.
    fn keep_choices(&mut self) {
        let Screen::Watch(watch) = &self.screen else {
            return;
        };
        let mut changed = false;
        if let Some(volume) = watch.volume()
            && (volume - self.settings.volume).abs() > 0.5
        {
            self.settings.volume = volume;
            changed = true;
        }
        let (size, back) = watch.subtitle_style();
        if (size, back)
            != (
                self.settings.subtitle_size,
                self.settings.subtitle_background,
            )
        {
            self.settings.subtitle_size = size;
            self.settings.subtitle_background = back;
            changed = true;
        }
        if !watch.is_offline() && watch.saved_quality() != self.settings.quality {
            self.settings.quality = watch.saved_quality();
            changed = true;
        }
        if changed {
            self.save_settings();
        }
    }

    /// Leaves the player: ends the server session and goes back to browsing
    /// (a downloaded file: back to the downloads, its position saved).
    fn close_watch(&mut self) -> Task<Message> {
        let Screen::Watch(watch) = &mut self.screen else {
            return Task::none();
        };
        let offline = watch.is_offline();
        if offline {
            let (item, position, duration) = watch.position();
            if let Some(position) = position {
                self.downloads.set_position(&item, position, duration);
            }
        }
        let Screen::Watch(watch) = &mut self.screen else {
            return Task::none();
        };
        let stop = watch.stop().map(Message::Watch);
        self.keep_choices();
        let Screen::Watch(_) = &self.screen else {
            return stop;
        };
        let leave_fullscreen =
            window::latest().and_then(|id| window::set_mode(id, window::Mode::Windowed));
        self.screen = if offline {
            Screen::Downloads
        } else {
            match self.stashed.take() {
                Some(browser) => Screen::Browse(browser),
                None => Screen::Servers,
            }
        };
        Task::batch([stop, leave_fullscreen])
    }

    pub(super) fn on_watch(&mut self, message: crate::watch::Message) -> Task<Message> {
        use crate::watch::Message as W;
        let Screen::Watch(watch) = &mut self.screen else {
            // A late answer (e.g. the final report) after the player closed.
            return Task::none();
        };
        match message {
            W::Close => self.close_watch(),
            W::SessionLost => {
                let close = self.close_watch();
                Task::batch([
                    close,
                    Task::done(Message::Browse(browse::Message::SessionLost)),
                ])
            }
            W::PlayNext => {
                let Some(request) = watch.next_request() else {
                    return Task::none();
                };
                let stop = watch.stop().map(Message::Watch);
                let client = self.stashed.as_ref().map(|b| b.client());
                let Some(client) = client else {
                    return stop;
                };
                self.keep_choices();
                Task::batch([stop, self.start_watch(client, request)])
            }
            message => watch.update(message).map(Message::Watch),
        }
    }
}
