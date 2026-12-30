//! Message handling of the app.

use std::time::Duration;

use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::operation;
use iced::{Task, keyboard, window};

use lisek_core::ApiError;

use super::helpers::{api_error_text, save_png, sleep, update_error};
use super::settings::{pick_avatar, probe_player};
use super::{
    AddServerForm, App, Message, ProfileState, RELEASES_REPO, Screen, UPDATE_INTERVAL, UpdateState,
};
use crate::browse;

impl App {
    // ---- update ------------------------------------------------------------

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_inner(message);
        let now = self.now_playing();
        self.media.show(now);
        task
    }

    /// What plays now: the video, else the audiobook, else the music.
    pub(super) fn now_playing(&self) -> Option<crate::media::NowPlaying> {
        if let Screen::Watch(watch) = &self.screen {
            return Some(watch.now_playing());
        }
        if let Screen::Live(live) = &self.screen {
            return Some(live.now_playing());
        }
        if let Some(book) = &self.book {
            return Some(book.now_playing());
        }
        self.audio.as_ref().and_then(|a| a.now_playing())
    }

    /// Sends a system media command to what plays now.
    pub(super) fn on_media(&mut self, command: crate::media::Command) -> Task<Message> {
        if let Screen::Watch(watch) = &self.screen {
            return match watch.media_message(command) {
                Some(message) => self.on_watch(message),
                None => Task::none(),
            };
        }
        if let Screen::Live(live) = &self.screen {
            return match live.media_message(command) {
                Some(message) => self.on_live(message),
                None => Task::none(),
            };
        }
        if let Some(book) = &self.book {
            return match book.media_message(command) {
                Some(message) => self.on_book(message),
                None => Task::none(),
            };
        }
        match self.audio.as_ref().and_then(|a| a.media_message(command)) {
            Some(message) => self.on_audio(message),
            None => Task::none(),
        }
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenServers => {
                self.notice = None;
                self.screen = Screen::Servers;
            }
            Message::OpenAbout => {
                let previous = std::mem::replace(&mut self.screen, Screen::About);
                if let Screen::Browse(browser) = previous {
                    self.stashed = Some(browser);
                }
                let report = self.ask_report_feature();
                if self.player.is_none() {
                    return Task::batch([probe_player(), report]);
                }
                return report;
            }
            Message::OpenDownloads => {
                let previous = std::mem::replace(&mut self.screen, Screen::Downloads);
                if let Screen::Browse(browser) = previous {
                    self.stashed = Some(browser);
                }
            }
            Message::Downloads(message) => return self.on_downloads(message),
            Message::PlayerProbed(result) => self.player = Some(result),
            Message::CloseAbout => {
                self.screen = match self.stashed.take() {
                    Some(browser) => Screen::Browse(browser),
                    None => Screen::Servers,
                };
            }
            Message::CheckUpdates => {
                // Nothing to look for while a found version downloads or waits.
                if matches!(
                    self.update,
                    Some(
                        UpdateState::Checking
                            | UpdateState::Downloading { .. }
                            | UpdateState::Ready(_)
                    )
                ) {
                    return Task::none();
                }
                self.update = Some(UpdateState::Checking);
                let info = self.client_info();
                return Task::perform(
                    async move {
                        lisek_core::updates::newer_release(
                            RELEASES_REPO,
                            lisek_core::VERSION,
                            false,
                            &info,
                        )
                        .await
                    },
                    |r| Message::UpdateChecked(Box::new(r)),
                );
            }
            Message::Settings(change) => {
                let language = match &change {
                    crate::settings::Change::UiLanguage(v) => Some(*v),
                    _ => None,
                };
                self.restart_needed |= crate::settings::apply(&mut self.settings, change);
                self.save_settings();
                if let Some(language) = language {
                    self.apply_lang();
                    // The web panel and other clients follow the account.
                    if let (Some(code), Some(browser)) = (language.code(), self.browser())
                        && browser.me.as_ref().map(|m| m.user.ui_language.as_str()) != Some(code)
                    {
                        let client = browser.client();
                        return Task::perform(
                            async move { client.set_language(code).await },
                            |r| Message::LanguageSaved(Box::new(r)),
                        );
                    }
                }
            }
            Message::LanguageSaved(result) => match *result {
                Ok(me) => {
                    if let Some(browser) = self.browser_mut() {
                        browser.me = Some(me);
                    }
                }
                Err(error) => tracing::warn!(?error, "saving the account language failed"),
            },
            Message::PickAvatar => {
                if self.profile.busy || self.browser().is_none() {
                    return Task::none();
                }
                self.profile = ProfileState {
                    busy: true,
                    error: None,
                };
                return Task::perform(pick_avatar(), Message::AvatarPicked);
            }
            Message::AvatarPicked(result) => {
                let picked = match result {
                    Ok(Some(picked)) => picked,
                    Ok(None) => {
                        self.profile.busy = false;
                        return Task::none();
                    }
                    Err(key) => {
                        self.profile = ProfileState {
                            busy: false,
                            error: Some(self.t(key).to_owned()),
                        };
                        return Task::none();
                    }
                };
                let Some(client) = self.browser().map(|b| b.client()) else {
                    self.profile.busy = false;
                    return Task::none();
                };
                let (bytes, content_type) = picked;
                return Task::perform(
                    async move { client.upload_avatar(bytes, &content_type).await },
                    |r| Message::AvatarSaved(Box::new(r)),
                );
            }
            Message::AvatarSaved(result) => {
                self.profile.busy = false;
                match *result {
                    Ok(url) => return self.set_avatar(url),
                    Err(error) => {
                        self.profile.error = Some(api_error_text(self.lang, &error));
                    }
                }
            }
            Message::RemoveAvatar => {
                let Some(client) = self.browser().map(|b| b.client()) else {
                    return Task::none();
                };
                if self.profile.busy {
                    return Task::none();
                }
                self.profile = ProfileState {
                    busy: true,
                    error: None,
                };
                return Task::perform(async move { client.delete_avatar().await }, |r| {
                    Message::AvatarRemoved(Box::new(r))
                });
            }
            Message::Report(message) => return self.on_report(message),
            Message::AvatarRemoved(result) => {
                self.profile.busy = false;
                match *result {
                    Ok(()) => return self.set_avatar(None),
                    Err(error) => {
                        self.profile.error = Some(api_error_text(self.lang, &error));
                    }
                }
            }
            Message::UpdateChecked(result) => {
                // Automatic checks repeat every few hours while the app runs.
                let again = if self.auto_check && self.settings.check_updates {
                    Task::perform(sleep(UPDATE_INTERVAL), |()| Message::CheckUpdates)
                } else {
                    Task::none()
                };
                if let Ok(Some(release)) = result.as_ref() {
                    let installable = crate::updater::installable(&self.install, release);
                    // Installed on its own when allowed; the user sees it in
                    // About and is told once it is ready.
                    if installable && self.settings.auto_update {
                        let release = Box::new(release.clone());
                        return Task::batch([again, self.update(Message::InstallUpdate(release))]);
                    }
                    // Otherwise announced in a bar under the page.
                    self.update_bar = true;
                }
                self.update = Some(match *result {
                    Ok(Some(release)) => UpdateState::Available(release),
                    Ok(None) => UpdateState::UpToDate,
                    Err(e) => {
                        tracing::warn!(?e, "update check failed");
                        UpdateState::Failed(api_error_text(self.lang, &e))
                    }
                });
                return again;
            }
            Message::InstallUpdate(release) => {
                if matches!(
                    self.update,
                    Some(UpdateState::Downloading { .. } | UpdateState::Ready(_))
                ) {
                    return Task::none();
                }
                self.update = Some(UpdateState::Downloading {
                    version: release.version.clone(),
                    received: 0,
                    total: 0,
                });
                let install = self.install.clone();
                let info = self.client_info();
                let unsigned = self.settings.allow_unsigned_updates;
                let stream = iced::stream::channel(8, async move |mut out| {
                    use iced::futures::SinkExt;
                    let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
                    let work = crate::updater::prepare(
                        install,
                        *release,
                        info,
                        unsigned,
                        move |got, total| {
                            let _ = tx.unbounded_send(Message::UpdateProgress(got, total));
                        },
                    );
                    let mut work = std::pin::pin!(work);
                    // Progress is forwarded at most every 250 ms.
                    let mut last = std::time::Instant::now();
                    let result = loop {
                        use iced::futures::{FutureExt, StreamExt};
                        iced::futures::select! {
                            result = work.as_mut().fuse() => break result,
                            progress = rx.next() => {
                                if let Some(progress) = progress
                                    && last.elapsed() >= Duration::from_millis(250)
                                {
                                    last = std::time::Instant::now();
                                    let _ = out.send(progress).await;
                                }
                            }
                        }
                    };
                    let _ = out.send(Message::UpdatePrepared(Box::new(result))).await;
                });
                return Task::run(stream, |m| m);
            }
            Message::UpdateProgress(got, total) => {
                if let Some(UpdateState::Downloading {
                    received, total: t, ..
                }) = &mut self.update
                {
                    *received = got;
                    *t = total;
                }
            }
            Message::UpdatePrepared(result) => match *result {
                Ok(staged) => {
                    let version = staged.version.clone();
                    // Installed when the app closes, unless the user restarts now.
                    crate::updater::apply_on_exit(staged, false);
                    self.update_bar = true;
                    self.update = Some(UpdateState::Ready(version));
                }
                Err(error) => {
                    tracing::warn!(%error, "update download failed");
                    self.update = Some(UpdateState::Failed(update_error(self.lang, &error)));
                }
            },
            Message::HideUpdateBar => self.update_bar = false,
            Message::DismissDevNotice => {
                self.settings.dev_notice_dismissed = true;
                self.save_settings();
            }
            Message::RestartForUpdate => {
                crate::updater::restart_after_exit();
                return window::latest().and_then(|id| Task::done(Message::CloseRequested(id)));
            }
            Message::OpenUrl(url) => {
                // Only our own release pages are opened (https, GitHub).
                if url.starts_with("https://github.com/")
                    && let Err(error) = open::that_detached(&url)
                {
                    tracing::warn!(%error, "cannot open the browser");
                }
            }
            Message::OpenCodeLink(url) | Message::OpenServerPage(url) => {
                if let Err(error) = open::that_detached(&url) {
                    tracing::warn!(%error, "cannot open the browser");
                }
            }
            Message::OpenAddServer => {
                self.notice = None;
                self.screen = Screen::AddServer(AddServerForm::default());
                return operation::focus_next();
            }
            Message::ServerAnnounced(found) => {
                let info = self.client_info();
                return Task::perform(
                    async move { found.check(&info).await },
                    Message::ServerFound,
                );
            }
            Message::ServerFound(found) => {
                if let (Screen::AddServer(form), Some(found)) = (&mut self.screen, found) {
                    // Announced again: maybe at another address.
                    form.found.retain(|f| f.key != found.key);
                    form.found.push(found);
                    form.found
                        .sort_by(|a, b| (&a.name, &a.key).cmp(&(&b.name, &b.key)));
                }
            }
            Message::PickFound(found) => {
                if let Screen::AddServer(form) = &mut self.screen
                    && !form.busy
                {
                    form.address = found.address.as_str().to_owned();
                    if form.name.trim().is_empty() {
                        form.name = found.name;
                    }
                    // The same way in as a typed address: http and
                    // certificate rules included.
                    return self.submit_server();
                }
            }
            Message::AddressChanged(value) => {
                if let Screen::AddServer(form) = &mut self.screen {
                    form.address = value;
                    form.error = None;
                }
            }
            Message::NameChanged(value) => {
                if let Screen::AddServer(form) = &mut self.screen {
                    form.name = value;
                }
            }
            Message::SubmitServer => return self.submit_server(),
            Message::Connected(result) => return self.on_connected(*result),
            Message::AcceptUnencrypted => {
                if let Screen::ConfirmUnencrypted { probe, name } = &self.screen {
                    let (probe, name) = (probe.clone(), name.clone());
                    return self.save_server(&probe, name, None);
                }
            }
            Message::TrustCertificate => return self.trust_certificate(),
            Message::CertificateProbed(result) => return self.on_certificate_probed(*result),
            Message::OpenServer(id) => return self.open_server(id),
            Message::RemoveServer(id) => {
                let result = self.services.as_mut().map(|s| s.remove_server(&id));
                if let Some(Err(error)) = result {
                    self.notice = Some(self.save_failed(&error));
                }
            }
            Message::SessionChecked(id, result) => return self.on_session_checked(id, *result),
            Message::UsernameChanged(value) => {
                if let Screen::Login(form) = &mut self.screen {
                    form.username = value;
                    form.error = None;
                }
            }
            Message::PasswordChanged(value) => {
                if let Screen::Login(form) = &mut self.screen {
                    form.password = value;
                    form.error = None;
                }
            }
            Message::LockTick => self.end_lock(),
            Message::SubmitLogin => return self.submit_login(),
            Message::LoggedIn(result) => return self.on_logged_in(*result),
            Message::StartCodeLogin => return self.start_code_login(),
            Message::CodeStarted(round, result) => return self.on_code_started(round, *result),
            Message::CodePolled(round, result) => return self.on_code_polled(round, *result),
            Message::CancelCodeLogin => self.cancel_code_login(),
            Message::CurrentPasswordChanged(v) => self.edit_password(|f| f.current = v),
            Message::NewPasswordChanged(v) => self.edit_password(|f| f.new = v),
            Message::RepeatPasswordChanged(v) => self.edit_password(|f| f.repeat = v),
            Message::SubmitPasswordChange => return self.submit_password_change(),
            Message::PasswordChangeDone(result) => return self.on_password_changed(*result),
            Message::Browse(message) => return self.on_browse(message),
            Message::LoggedOut(id, result) => {
                if let Err(error) = *result {
                    tracing::warn!(
                        ?error,
                        "sign-out on the server failed; local session removed"
                    );
                }
                let cleared = self.services.as_mut().map(|s| s.clear_session(&id));
                self.notice = match cleared {
                    Some(Err(error)) => Some(self.save_failed(&error)),
                    _ => None,
                };
                self.screen = Screen::Servers;
            }
            Message::Remote(event) => return self.on_remote(event),
            Message::RemoteNoticeOver(number) => return self.close_notice(Some(number)),
            Message::CloseRemoteNotice => return self.close_notice(None),
            Message::Key(event) if self.remote_notice.is_some() => {
                return self.on_notice_key(&event);
            }
            Message::Key(event) if matches!(self.screen, Screen::Watch(_)) => {
                return self.on_watch(crate::watch::Message::Key(event));
            }
            Message::Key(event) if matches!(self.screen, Screen::Live(_)) => {
                return self.on_live(crate::live::Message::Key(event));
            }
            Message::Key(event) if matches!(self.screen, Screen::Read(_)) => {
                return self.on_reader(crate::reader::Message::Key(event));
            }
            Message::Watch(message) => return self.on_watch(message),
            Message::Live(message) => return self.on_live(message),
            Message::Audio(message) => return self.on_audio(message),
            Message::Book(message) => return self.on_book(message),
            Message::Media(command) => return self.on_media(command),
            Message::WindowReady(id) => {
                // Not in screenshot runs (`--exit-after`): no system state.
                if self.screenshot.is_none() {
                    self.media.attach(Some(id));
                }
            }
            Message::Reader(message) => return self.on_reader(message),
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                Key::Named(Named::Tab) if modifiers.shift() => return operation::focus_previous(),
                Key::Named(Named::Tab) => return operation::focus_next(),
                Key::Named(Named::Escape) => match &self.screen {
                    Screen::Browse(browser) if browser.can_go_back() => {
                        return self.on_browse(browse::Message::Back);
                    }
                    Screen::Browse(_) => {}
                    // Back to browsing (and the music bar), not to the list.
                    Screen::About => return self.update(Message::CloseAbout),
                    Screen::Downloads => {
                        return self.on_downloads(crate::downloads::Message::Close);
                    }
                    _ => self.screen = Screen::Servers,
                },
                Key::Character(c)
                    if modifiers.command()
                        && c.as_str().eq_ignore_ascii_case("k")
                        && matches!(self.screen, Screen::Browse(_)) =>
                {
                    return self.on_browse(browse::Message::OpenSearch);
                }
                _ => {}
            },
            Message::Key(_) => {}
            Message::Resized(size) => {
                // Windows reports a minimized window as 0 x 0.
                self.minimized = size.width <= 0.0 || size.height <= 0.0;
                if !self.minimized {
                    crate::images::set_window_width(size.width);
                    self.width = size.width;
                    self.height = size.height;
                }
                if let Screen::Watch(watch) = &mut self.screen {
                    watch.resize((size.width, size.height));
                }
                if let Screen::Live(live) = &mut self.screen {
                    live.resize((size.width, size.height));
                }
                if !self.minimized
                    && let Some(browser) = self.browser_mut()
                {
                    browser.resize(size.width, size.height);
                }
            }
            Message::ScaleFactor(scale) => {
                crate::images::set_scale_factor(scale);
                crate::images::set_window_width(self.width);
            }
            Message::Focus(_, true) => return self.update_inner(Message::Minimized(false)),
            Message::Focus(id, false) => {
                return window::is_minimized(id)
                    .map(|minimized| Message::Minimized(minimized.unwrap_or(false)));
            }
            Message::Minimized(minimized) => {
                if minimized != self.minimized {
                    tracing::debug!(minimized, "window state");
                    let size = if minimized {
                        (0.0, 0.0)
                    } else {
                        (self.width, self.height)
                    };
                    if let Screen::Watch(watch) = &mut self.screen {
                        watch.resize(size);
                    }
                    if let Screen::Live(live) = &mut self.screen {
                        live.resize(size);
                    }
                }
                self.minimized = minimized;
            }
            Message::CloseRequested(id) => {
                // Downloads stop; their part files go on at the next start.
                self.downloads.stop_all();
                if let Screen::Watch(watch) = &self.screen
                    && watch.is_offline()
                {
                    let (item, position, duration) = watch.position();
                    if let Some(position) = position {
                        self.downloads.set_position(&item, position, duration);
                    }
                }
                // A playing session is reported as stopped first, so the server
                // keeps the position. Waits at most 2 s for the server.
                if let Screen::Watch(watch) = &mut self.screen
                    && let Some(report) = watch.final_report()
                {
                    let wait = async move {
                        let report = std::pin::pin!(report);
                        let timeout = std::pin::pin!(sleep(Duration::from_secs(2)));
                        iced::futures::future::select(report, timeout).await;
                    };
                    return Task::perform(wait, move |()| Message::CloseWindow(id));
                }
                if let Screen::Live(live) = &mut self.screen
                    && let Some(stop) = live.final_stop()
                {
                    let wait = async move {
                        let stop = std::pin::pin!(stop);
                        let timeout = std::pin::pin!(sleep(Duration::from_secs(2)));
                        iced::futures::future::select(stop, timeout).await;
                    };
                    return Task::perform(wait, move |()| Message::CloseWindow(id));
                }
                // The audiobook and the reader save their place first.
                let mut saves = Vec::new();
                if let Some(book) = &mut self.book {
                    saves.push(book.shutdown().map(Message::Book));
                }
                if let Screen::Read(reader) = &mut self.screen {
                    saves.push(reader.save().map(Message::Reader));
                }
                if !saves.is_empty() {
                    saves.push(Task::perform(
                        sleep(Duration::from_millis(1500)),
                        move |()| Message::CloseWindow(id),
                    ));
                    return Task::batch(saves);
                }
                return window::close(id);
            }
            Message::CloseWindow(id) => return window::close(id),
            Message::Exit => {
                if self.screenshot.is_some() {
                    return window::latest()
                        .and_then(window::screenshot)
                        .map(Message::Screenshot);
                }
                return iced::exit();
            }
            Message::Screenshot(shot) => {
                if let Some(path) = self.screenshot.take() {
                    save_png(&path, &shot);
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    pub(super) fn on_browse(&mut self, message: browse::Message) -> Task<Message> {
        // Pictures that arrive while another screen is open (the avatar on
        // the settings screen, covers of the music bar) still go in the cache.
        if let browse::Message::Image(_) = &message
            && !matches!(self.screen, Screen::Browse(_))
        {
            return match self.stashed.as_mut() {
                Some(browser) => browser.update(message).map(Message::Browse),
                None => Task::none(),
            };
        }
        // The top bar stays over settings and downloads: the account menu
        // opens there, anything else goes back to browsing first.
        if !matches!(self.screen, Screen::Browse(_))
            && matches!(self.screen, Screen::About | Screen::Downloads)
            && self.stashed.is_some()
        {
            if matches!(
                message,
                browse::Message::ToggleMenu | browse::Message::CloseMenu
            ) {
                return match self.stashed.as_mut() {
                    Some(browser) => browser.update(message).map(Message::Browse),
                    None => Task::none(),
                };
            }
            if let Some(browser) = self.stashed.take() {
                self.screen = Screen::Browse(browser);
            }
        }
        let Screen::Browse(browser) = &mut self.screen else {
            return Task::none();
        };
        match message {
            browse::Message::SwitchServer => {
                self.notice = None;
                self.screen = Screen::Servers;
                Task::batch([self.stop_audio(), self.stop_book()])
            }
            browse::Message::Logout => {
                let stop = Task::batch([self.stop_audio(), self.stop_book()]);
                Task::batch([stop, self.logout()])
            }
            browse::Message::Books(crate::books::Message::Listen(detail, at)) => {
                let client = browser.client();
                let music = self.stop_audio();
                Task::batch([music, self.start_book(client, *detail, at)])
            }
            browse::Message::Books(crate::books::Message::Read(detail, file)) => {
                let client = browser.client();
                let previous = std::mem::replace(&mut self.screen, Screen::Servers);
                if let Screen::Browse(browser) = previous {
                    self.stashed = Some(browser);
                }
                let (reader, task) = crate::reader::Reader::open(
                    self.lang,
                    client,
                    *detail,
                    &file,
                    self.settings.reader_font_size,
                );
                self.screen = Screen::Read(Box::new(reader));
                task.map(Message::Reader)
            }
            browse::Message::Music(crate::music::Message::Play(tracks, index)) => {
                let client = browser.client();
                let book = self.stop_book();
                let start = Task::batch([book, self.ensure_audio(client)]);
                let task = match &mut self.audio {
                    Some(audio) => audio.play(tracks, index).map(Message::Audio),
                    None => Task::none(),
                };
                Task::batch([start, task, self.audio_images()])
            }
            browse::Message::Music(crate::music::Message::Enqueue(tracks)) => {
                let client = browser.client();
                let book = self.stop_book();
                let start = Task::batch([book, self.ensure_audio(client)]);
                let task = match &mut self.audio {
                    Some(audio) => audio.enqueue(tracks).map(Message::Audio),
                    None => Task::none(),
                };
                Task::batch([start, task, self.audio_images()])
            }
            browse::Message::About => Task::done(Message::OpenAbout),
            browse::Message::AdminPanel => {
                let client = browser.client();
                Task::perform(
                    async move { client.admin_panel().await.to_string() },
                    Message::OpenServerPage,
                )
            }
            browse::Message::OpenDownloads => Task::done(Message::OpenDownloads),
            browse::Message::Download(request) => {
                let task = self.start_download(vec![request]);
                self.sync_downloaded();
                task
            }
            browse::Message::DownloadAll(requests) => {
                let task = self.start_download(requests);
                self.sync_downloaded();
                task
            }
            browse::Message::Play(request) => {
                let client = browser.client();
                let previous = std::mem::replace(&mut self.screen, Screen::Servers);
                if let Screen::Browse(browser) = previous {
                    self.stashed = Some(browser);
                }
                self.start_watch(client, request)
            }
            browse::Message::PlayLive(channels, index) => {
                let client = browser.client();
                self.start_live(client, channels, index)
            }
            browse::Message::SessionLost => {
                let id = browser.server_id.clone();
                self.on_session_checked(
                    id,
                    Err(ApiError::Http {
                        status: 401,
                        code: None,
                        message: None,
                        retry_after: None,
                    }),
                )
            }
            message => browser.update(message).map(Message::Browse),
        }
    }
}
