//! Application state, update and view (Elm architecture).
//!
//! Saved servers, adding a server (address detection, unencrypted and
//! certificate warnings), signing in per server with the session kept in the
//! OS keyring, the forced password change, signing out and removing servers
//! (M3). Once signed in, [`crate::browse::Browser`] shows the server (M4).

use std::path::PathBuf;
use std::time::Duration;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Column, button, column, container, operation, row, space, stack, svg, text, text_input,
};
use iced::{Alignment, Element, Length, Padding, Size, Subscription, Task, Theme, window};

use lisek_core::tls::display_fingerprint;
use lisek_core::updates::Release;
use lisek_core::{
    ApiError, CertificateIssue, ConnectError, ErrorKind, LoginResponse, Me, Security,
    ServerAddress, ServerProbe,
};
use lisek_storage::ServerRecord;
use lisek_ui::theme::tokens::{color, size, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use crate::browse::{self, Browser};
use crate::i18n::{Lang, tr};
use crate::images::Images;
use crate::services::Services;

/// Start-up options of the GUI (normally all defaults).
#[derive(Debug, Clone, Default)]
pub struct Launch {
    /// Close the window after this long (GUI smoke test in CI).
    pub exit_after: Option<Duration>,
    /// Save a PNG of the window before closing (needs `exit_after`).
    pub screenshot: Option<PathBuf>,
    /// Screen to open first: `servers` (default), `add-server`, `about`.
    pub screen: Option<String>,
}

/// Starts the GUI.
pub fn run(launch: Launch) -> iced::Result {
    let icon = window::icon::from_file_data(brand::APP_ICON_PNG, None).ok();
    iced::application(move || App::new(launch.clone()), App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1280.0, 800.0),
            min_size: Some(Size::new(480.0, 360.0)),
            icon,
            // Closing goes through Message::CloseRequested (final playback report).
            exit_on_close_request: false,
            ..window::Settings::default()
        })
        .run()
}

#[derive(Debug, Clone, Default)]
struct AddServerForm {
    address: String,
    name: String,
    error: Option<String>,
    busy: bool,
}

#[derive(Debug, Clone)]
struct LoginForm {
    server_id: String,
    username: String,
    password: String,
    error: Option<String>,
    busy: bool,
}

#[derive(Debug, Clone)]
struct PasswordForm {
    server_id: String,
    current: String,
    new: String,
    repeat: String,
    error: Option<String>,
    busy: bool,
}

/// Where an untrusted or changed certificate was met.
#[derive(Debug, Clone)]
enum CertContext {
    /// While adding a new server.
    Adding {
        address: ServerAddress,
        name: String,
    },
    /// On a saved server.
    Saved { server_id: String },
}

#[derive(Debug)]
enum Screen {
    Servers,
    AddServer(AddServerForm),
    /// Public `http` address: confirm before saving.
    ConfirmUnencrypted {
        probe: Box<ServerProbe>,
        name: String,
    },
    /// Certificate the system does not trust, or not the pinned one.
    Certificate {
        context: CertContext,
        issue: CertificateIssue,
        busy: bool,
        error: Option<String>,
    },
    Login(LoginForm),
    ChangePassword(PasswordForm),
    /// Signed in: browsing the server.
    Browse(Box<Browser>),
    /// Playing a video; the browser waits in `App::stashed`.
    Watch(Box<crate::watch::Watch>),
    /// Reading an e-book; the browser waits in `App::stashed`.
    Read(Box<crate::reader::Reader>),
    About,
    /// Offline downloads (works without a server).
    Downloads,
}

/// Messages of the application.
#[derive(Debug, Clone)]
pub enum Message {
    OpenServers,
    OpenAddServer,
    OpenAbout,
    OpenDownloads,
    Downloads(crate::downloads::Message),
    AddressChanged(String),
    NameChanged(String),
    SubmitServer,
    Connected(Box<Result<ServerProbe, ConnectError>>),
    AcceptUnencrypted,
    TrustCertificate,
    CertificateProbed(Box<Result<ServerProbe, ApiError>>),
    OpenServer(String),
    RemoveServer(String),
    SessionChecked(String, Box<Result<Me, ApiError>>),
    UsernameChanged(String),
    PasswordChanged(String),
    SubmitLogin,
    LoggedIn(Box<Result<LoginResponse, ApiError>>),
    CurrentPasswordChanged(String),
    NewPasswordChanged(String),
    RepeatPasswordChanged(String),
    SubmitPasswordChange,
    PasswordChangeDone(Box<Result<LoginResponse, ApiError>>),
    LoggedOut(String, Box<Result<(), ApiError>>),
    Browse(browse::Message),
    Watch(crate::watch::Message),
    Audio(crate::audio::Message),
    Book(crate::audiobook::Message),
    Reader(crate::reader::Message),
    /// A command of the system media controls.
    Media(crate::media::Command),
    /// The native id of the main window (for the media controls).
    WindowReady(u64),
    Key(keyboard::Event),
    Resized(Size),
    /// The user closed the window.
    CloseRequested(window::Id),
    CloseWindow(window::Id),
    Exit,
    Screenshot(window::Screenshot),
    PlayerProbed(Result<String, String>),
    CloseAbout,
    CheckUpdates,
    Settings(crate::settings::Change),
    UpdateChecked(Box<Result<Option<Release>, ApiError>>),
    /// Download and install this release.
    InstallUpdate(Box<Release>),
    /// Bytes received and expected.
    UpdateProgress(u64, u64),
    UpdatePrepared(Box<Result<crate::updater::Staged, String>>),
    /// Close the app, put the update in place and start the new version.
    RestartForUpdate,
    HideUpdateBar,
    OpenUrl(String),
    /// The account's language was saved on the server.
    LanguageSaved(Box<Result<Me, ApiError>>),
    /// Choose a picture for the account's avatar.
    PickAvatar,
    /// The chosen picture (bytes, content type), `None` when cancelled.
    AvatarPicked(Result<Option<(Vec<u8>, String)>, &'static str>),
    AvatarSaved(Box<Result<Option<String>, ApiError>>),
    RemoveAvatar,
    AvatarRemoved(Box<Result<(), ApiError>>),
}

/// Root application state.
#[derive(Debug)]
pub struct App {
    lang: Lang,
    screen: Screen,
    services: Option<Services>,
    /// Problem opening the config directory; the app still runs without saving.
    storage_error: Option<String>,
    notice: Option<String>,
    screenshot: Option<PathBuf>,
    /// Result of the libmpv probe, filled in when the about screen opens.
    player: Option<Result<String, String>>,
    /// Window width in logical pixels.
    width: f32,
    /// Window height in logical pixels.
    height: f32,
    /// Result of the last update check (about screen).
    update: Option<UpdateState>,
    /// How this copy is installed (decides how updates are applied).
    install: crate::updater::Install,
    /// Checks run without the user asking (start and every few hours).
    auto_check: bool,
    /// Whether the new-version bar shows (until closed).
    update_bar: bool,
    /// Browsing state kept while the about screen is open.
    stashed: Option<Box<Browser>>,
    /// User preferences (saved in the config directory).
    settings: lisek_storage::Settings,
    /// A setting changed that applies at the next start.
    restart_needed: bool,
    /// The music player, kept while browsing.
    audio: Option<Box<crate::audio::AudioPlayer>>,
    /// The audiobook player, kept while browsing.
    book: Option<Box<crate::audiobook::BookPlayer>>,
    /// The system media controls (media keys, MPRIS, SMTC, Now Playing).
    media: crate::media::MediaKeys,
    /// Avatar change in progress or its error (settings screen).
    profile: ProfileState,
    /// Offline downloads of films and episodes.
    downloads: crate::downloads::Downloads,
}

/// The account part of the settings screen.
#[derive(Debug, Clone, Default)]
struct ProfileState {
    busy: bool,
    error: Option<String>,
}

/// Where the update check stands.
#[derive(Debug, Clone)]
enum UpdateState {
    Checking,
    UpToDate,
    Available(Release),
    Downloading {
        version: String,
        received: u64,
        total: u64,
    },
    /// Downloaded and unpacked: installs when the app closes.
    Ready(String),
    Failed(String),
}

/// How often a running app looks for a new version again.
const UPDATE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Repository whose GitHub releases are the client's updates.
const RELEASES_REPO: &str = "LisekMovieApp/LisekMovie-Desktop";

impl App {
    fn new(launch: Launch) -> (Self, Task<Message>) {
        let screen = match launch.screen.as_deref() {
            Some("add-server") => Screen::AddServer(AddServerForm::default()),
            Some("about" | "settings") => Screen::About,
            _ => Screen::Servers,
        };
        let (services, storage_error) = match Services::open() {
            Ok(services) => (Some(services), None),
            Err(error) => {
                tracing::error!(%error, "cannot open storage");
                (None, Some(error))
            }
        };
        let settings = services
            .as_ref()
            .map(|s| lisek_storage::Settings::load(&s.config))
            .unwrap_or_default();
        let check_updates = settings.check_updates && launch.exit_after.is_none();
        let install = crate::updater::Install::detect();
        crate::updater::cleanup(&install);
        tracing::debug!(?install, "installation");
        let app = App {
            lang: match settings.ui_language {
                lisek_storage::UiLanguage::Pl => Lang::Pl,
                lisek_storage::UiLanguage::En => Lang::En,
                lisek_storage::UiLanguage::Auto => Lang::detect(),
            },
            screen,
            services,
            storage_error,
            notice: None,
            screenshot: launch.screenshot,
            player: None,
            width: 1280.0,
            height: 800.0,
            update: None,
            install,
            auto_check: check_updates,
            update_bar: false,
            stashed: None,
            settings,
            restart_needed: false,
            audio: None,
            book: None,
            media: crate::media::MediaKeys::default(),
            profile: ProfileState::default(),
            downloads: crate::downloads::Downloads::load(crate::downloads::default_root()),
        };
        let task = match launch.exit_after {
            Some(delay) => Task::perform(sleep(delay), |()| Message::Exit),
            None => Task::none(),
        };
        let size = window::latest()
            .and_then(window::size)
            .map(Message::Resized);
        let raw = window::latest()
            .and_then(window::raw_id::<Message>)
            .map(Message::WindowReady);
        let size = Task::batch([size, raw]);
        let mut task = Task::batch([task, size]);
        if check_updates {
            task = Task::batch([task, Task::done(Message::CheckUpdates)]);
        }
        let task = if matches!(app.screen, Screen::About) {
            Task::batch([task, probe_player()])
        } else {
            task
        };
        (app, task)
    }

    fn title(&self) -> String {
        tr(self.lang, "app.name").to_owned()
    }

    fn theme(&self) -> Theme {
        lisek_ui::lisek_theme()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            keyboard::listen().map(Message::Key),
            window::resize_events().map(|(_, size)| Message::Resized(size)),
            window::close_requests().map(Message::CloseRequested),
        ];
        // Only once connected: the stream takes the receiver that
        // `attach` leaves, so it must not start before it.
        if self.media.connected() {
            subs.push(crate::media::subscription().map(Message::Media));
        }
        if let Screen::Watch(watch) = &self.screen {
            subs.push(watch.subscription().map(Message::Watch));
        }
        if let Screen::Browse(browser) = &self.screen {
            subs.push(browser.subscription().map(Message::Browse));
        }
        if let Some(audio) = &self.audio {
            subs.push(audio.subscription().map(Message::Audio));
        }
        if let Some(book) = &self.book {
            subs.push(book.subscription().map(Message::Book));
        }
        if let Screen::Read(reader) = &self.screen {
            subs.push(reader.subscription().map(Message::Reader));
        }
        Subscription::batch(subs)
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    fn save_settings(&mut self) {
        let result = self
            .services
            .as_ref()
            .map(|s| self.settings.save(&s.config));
        if let Some(Err(error)) = result {
            self.notice = Some(self.save_failed(&error.to_string()));
        }
    }

    fn save_failed(&self, error: &str) -> String {
        format!("{} {error}", self.t("storage.save_failed"))
    }

    // ---- update ------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_inner(message);
        let now = self.now_playing();
        self.media.show(now);
        task
    }

    /// What plays now: the video, else the audiobook, else the music.
    fn now_playing(&self) -> Option<crate::media::NowPlaying> {
        if let Screen::Watch(watch) = &self.screen {
            return Some(watch.now_playing());
        }
        if let Some(book) = &self.book {
            return Some(book.now_playing());
        }
        self.audio.as_ref().and_then(|a| a.now_playing())
    }

    /// Sends a system media command to what plays now.
    fn on_media(&mut self, command: crate::media::Command) -> Task<Message> {
        if let Screen::Watch(watch) = &self.screen {
            return match watch.media_message(command) {
                Some(message) => self.on_watch(message),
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
                if self.player.is_none() {
                    return probe_player();
                }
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
                let stream = iced::stream::channel(8, async move |mut out| {
                    use iced::futures::SinkExt;
                    let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
                    let work =
                        crate::updater::prepare(install, *release, info, move |got, total| {
                            let _ = tx.unbounded_send(Message::UpdateProgress(got, total));
                        });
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
                    self.update = Some(UpdateState::Failed(error));
                }
            },
            Message::HideUpdateBar => self.update_bar = false,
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
            Message::OpenAddServer => {
                self.notice = None;
                self.screen = Screen::AddServer(AddServerForm::default());
                return operation::focus_next();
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
            Message::SubmitLogin => return self.submit_login(),
            Message::LoggedIn(result) => return self.on_logged_in(*result),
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
            Message::Key(event) if matches!(self.screen, Screen::Watch(_)) => {
                return self.on_watch(crate::watch::Message::Key(event));
            }
            Message::Key(event) if matches!(self.screen, Screen::Read(_)) => {
                return self.on_reader(crate::reader::Message::Key(event));
            }
            Message::Watch(message) => return self.on_watch(message),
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
                self.width = size.width;
                self.height = size.height;
                if let Screen::Watch(watch) = &mut self.screen {
                    watch.resize((size.width, size.height));
                }
                if let Some(browser) = self.browser_mut() {
                    browser.width = size.width;
                    browser.height = size.height;
                }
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

    fn submit_server(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::AddServer(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.address.trim().is_empty() {
            form.error = Some(tr(lang, "servers.address_required").to_owned());
            return Task::none();
        }
        form.busy = true;
        form.error = None;
        let input = form.address.clone();
        let info = services.info.clone();
        Task::perform(
            async move { lisek_core::connect(&input, &info).await },
            |r| Message::Connected(Box::new(r)),
        )
    }

    fn on_connected(&mut self, result: Result<ServerProbe, ConnectError>) -> Task<Message> {
        let lang = self.lang;
        let Screen::AddServer(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let name = form.name.clone();
        match result {
            Ok(probe) if !probe.is_ready() => {
                form.error = Some(tr(lang, "servers.not_ready").to_owned());
                Task::none()
            }
            Ok(probe) if probe.security() == Security::PublicUnencrypted => {
                self.screen = Screen::ConfirmUnencrypted {
                    probe: Box::new(probe),
                    name,
                };
                Task::none()
            }
            Ok(probe) => self.save_server(&probe, name, None),
            Err(error) => {
                if let (Some(ApiError::Certificate(issue)), ConnectError::NotFound { attempts }) =
                    (error.main_error(), &error)
                    && let Some(last) = attempts.last()
                {
                    self.screen = Screen::Certificate {
                        context: CertContext::Adding {
                            address: last.address.clone(),
                            name,
                        },
                        issue: issue.clone(),
                        busy: false,
                        error: None,
                    };
                    return Task::none();
                }
                form.error = Some(connect_error_text(lang, &error));
                Task::none()
            }
        }
    }

    /// Saves a found server and continues to its login.
    fn save_server(
        &mut self,
        probe: &ServerProbe,
        name: String,
        pin: Option<String>,
    ) -> Task<Message> {
        let Some(services) = &mut self.services else {
            return Task::none();
        };
        let mut record = ServerRecord::new(name, &probe.identity);
        record.cert_sha256 = pin;
        match services.add_server(record) {
            Ok(id) => self.show_login(id),
            Err(error) => {
                self.notice = Some(self.save_failed(&error));
                self.screen = Screen::Servers;
                Task::none()
            }
        }
    }

    fn trust_certificate(&mut self) -> Task<Message> {
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::Certificate {
            context,
            issue,
            busy,
            error,
        } = &mut self.screen
        else {
            return Task::none();
        };
        let sha = accepted_fingerprint(issue);
        let address = match context {
            CertContext::Adding { address, .. } => address.clone(),
            CertContext::Saved { server_id } => match services.store.get(server_id) {
                Some(record) => record.address.clone(),
                None => return Task::none(),
            },
        };
        *busy = true;
        *error = None;
        let info = services.info.clone();
        Task::perform(
            async move { lisek_core::probe_pinned(&address, &info, &sha).await },
            |r| Message::CertificateProbed(Box::new(r)),
        )
    }

    fn on_certificate_probed(&mut self, result: Result<ServerProbe, ApiError>) -> Task<Message> {
        let lang = self.lang;
        let Screen::Certificate {
            context,
            issue,
            busy,
            error,
        } = &mut self.screen
        else {
            return Task::none();
        };
        *busy = false;
        let sha = accepted_fingerprint(issue);
        let probe = match result {
            Ok(probe) if probe.is_ready() => probe,
            Ok(_) => {
                *error = Some(tr(lang, "servers.not_ready").to_owned());
                return Task::none();
            }
            Err(e) => {
                *error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        match context.clone() {
            CertContext::Adding { name, .. } => self.save_server(&probe, name, Some(sha)),
            CertContext::Saved { server_id } => {
                let pinned = self
                    .services
                    .as_mut()
                    .map(|s| s.pin_certificate(&server_id, sha));
                if let Some(Err(e)) = pinned {
                    self.notice = Some(self.save_failed(&e));
                }
                self.open_server(server_id)
            }
        }
    }

    fn open_server(&mut self, id: String) -> Task<Message> {
        let Some(services) = &mut self.services else {
            return Task::none();
        };
        self.notice = None;
        services.store.touch(&id);
        if !services.has_session(&id) {
            return self.show_login(id);
        }
        let Ok(client) = services.client(&id) else {
            return self.show_login(id);
        };
        let images = Images::new(services.image_dir(&id));
        let name = self.server_name(&id);
        let check = {
            let client = client.clone();
            let id = id.clone();
            Task::perform(async move { client.me().await }, move |r| {
                Message::SessionChecked(id.clone(), Box::new(r))
            })
        };
        let (mut browser, task) = Browser::open(self.lang, id, name, client, images);
        browser.width = self.width;
        browser.height = self.height;
        browser.downloaded = self.downloads.states();
        self.screen = Screen::Browse(Box::new(browser));
        Task::batch([check, task.map(Message::Browse)])
    }

    fn on_browse(&mut self, message: browse::Message) -> Task<Message> {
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

    /// Starts the music player for `client`'s server unless it runs.
    /// Returns the start task (the stream proxy).
    fn ensure_audio(&mut self, client: lisek_core::ApiClient) -> Task<Message> {
        if self.audio.as_ref().is_some_and(|a| a.serves(&client)) {
            return Task::none();
        }
        let old = self.stop_audio();
        let (audio, task) = crate::audio::AudioPlayer::new(self.lang, client, self.settings.volume);
        self.audio = Some(Box::new(audio));
        Task::batch([old, task.map(Message::Audio)])
    }

    /// Covers for the music bar, fetched through the open browser.
    fn audio_images(&mut self) -> Task<Message> {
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

    fn stop_audio(&mut self) -> Task<Message> {
        match self.audio.take() {
            Some(mut audio) => audio.shutdown().map(Message::Audio),
            None => Task::none(),
        }
    }

    fn on_audio(&mut self, message: crate::audio::Message) -> Task<Message> {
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
    fn start_book(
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

    fn stop_book(&mut self) -> Task<Message> {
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

    fn on_book(&mut self, message: crate::audiobook::Message) -> Task<Message> {
        if matches!(message, crate::audiobook::Message::Close) {
            return self.stop_book();
        }
        match &mut self.book {
            Some(book) => book.update(message).map(Message::Book),
            None => Task::none(),
        }
    }

    fn on_reader(&mut self, message: crate::reader::Message) -> Task<Message> {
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

    fn start_watch(
        &mut self,
        client: lisek_core::ApiClient,
        request: crate::watch::PlayRequest,
    ) -> Task<Message> {
        // Music and audiobooks pause while a video plays.
        let mut pause = match &mut self.audio {
            Some(audio) => audio.pause().map(Message::Audio),
            None => Task::none(),
        };
        if let Some(book) = &mut self.book {
            pause = Task::batch([pause, book.pause().map(Message::Book)]);
        }
        let (watch, task) = crate::watch::Watch::open(
            self.lang,
            client,
            request,
            (self.width, self.height),
            &self.settings,
        );
        self.screen = Screen::Watch(Box::new(watch));
        Task::batch([pause, task.map(Message::Watch)])
    }

    /// Starts downloads of the open server's films or episodes.
    fn start_download(&mut self, requests: Vec<crate::downloads::Request>) -> Task<Message> {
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
    fn sync_downloaded(&mut self) {
        let states = self.downloads.states();
        if let Some(browser) = self.browser_mut() {
            browser.downloaded = states;
        }
    }

    fn on_downloads(&mut self, message: crate::downloads::Message) -> Task<Message> {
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
        let mut pause = match &mut self.audio {
            Some(audio) => audio.pause().map(Message::Audio),
            None => Task::none(),
        };
        if let Some(book) = &mut self.book {
            pause = Task::batch([pause, book.pause().map(Message::Book)]);
        }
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
            (self.width, self.height),
            &self.settings,
        );
        self.screen = Screen::Watch(Box::new(watch));
        pause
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
        let mut changed = false;
        if let Some(volume) = watch.volume()
            && (volume - self.settings.volume).abs() > 0.5
        {
            self.settings.volume = volume;
            changed = true;
        }
        // Picked in the player, kept for the next video.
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
        if !offline && watch.quality() != self.settings.quality {
            self.settings.quality = watch.quality();
            changed = true;
        }
        if changed {
            self.save_settings();
        }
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

    fn on_watch(&mut self, message: crate::watch::Message) -> Task<Message> {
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
                Task::batch([stop, self.start_watch(client, request)])
            }
            message => watch.update(message).map(Message::Watch),
        }
    }

    /// The signed-in browser, open or waiting behind another screen.
    fn browser(&self) -> Option<&Browser> {
        match &self.screen {
            Screen::Browse(browser) => Some(browser),
            _ => self.stashed.as_deref(),
        }
    }

    fn browser_mut(&mut self) -> Option<&mut Browser> {
        match &mut self.screen {
            Screen::Browse(browser) => Some(browser),
            _ => self.stashed.as_deref_mut(),
        }
    }

    /// The interface language the settings and the account ask for.
    fn wanted_lang(&self) -> Lang {
        match self.settings.ui_language {
            lisek_storage::UiLanguage::Pl => Lang::Pl,
            lisek_storage::UiLanguage::En => Lang::En,
            lisek_storage::UiLanguage::Auto => {
                match self
                    .browser()
                    .and_then(|b| b.me.as_ref())
                    .map(|me| me.user.ui_language.to_ascii_lowercase())
                    .as_deref()
                {
                    Some(code) if code.starts_with("pl") => Lang::Pl,
                    Some(code) if code.starts_with("en") => Lang::En,
                    _ => Lang::detect(),
                }
            }
        }
    }

    /// Switches every open screen to the wanted language.
    fn apply_lang(&mut self) {
        let lang = self.wanted_lang();
        if lang == self.lang {
            return;
        }
        self.lang = lang;
        match &mut self.screen {
            Screen::Browse(browser) => browser.set_lang(lang),
            Screen::Watch(watch) => watch.set_lang(lang),
            Screen::Read(reader) => reader.set_lang(lang),
            _ => {}
        }
        if let Some(browser) = &mut self.stashed {
            browser.set_lang(lang);
        }
        if let Some(audio) = &mut self.audio {
            audio.set_lang(lang);
        }
        if let Some(book) = &mut self.book {
            book.set_lang(lang);
        }
    }

    /// Shows a new avatar (or the initial) and loads its picture.
    fn set_avatar(&mut self, url: Option<String>) -> Task<Message> {
        let Some(browser) = self.browser_mut() else {
            return Task::none();
        };
        if let Some(me) = &mut browser.me {
            me.avatar_url = url.clone();
        }
        match url {
            Some(url) => browser
                .request_images(vec![(url, crate::images::Shape::Square)])
                .map(Message::Browse),
            None => Task::none(),
        }
    }

    fn on_session_checked(&mut self, id: String, result: Result<Me, ApiError>) -> Task<Message> {
        match result {
            Ok(me) if me.user.must_change_password => self.show_password_change(id),
            Ok(me) => {
                let mut task = Task::none();
                if let Screen::Browse(browser) = &mut self.screen
                    && browser.server_id == id
                {
                    if let Some(url) = me.avatar_url.clone() {
                        task = browser
                            .request_images(vec![(url, crate::images::Shape::Square)])
                            .map(Message::Browse);
                    }
                    browser.me = Some(me);
                }
                self.apply_lang();
                task
            }
            Err(ApiError::Certificate(issue)) => {
                self.screen = Screen::Certificate {
                    context: CertContext::Saved { server_id: id },
                    issue,
                    busy: false,
                    error: None,
                };
                Task::none()
            }
            Err(e) if e.kind() == ErrorKind::SessionExpired => {
                if let Some(services) = &mut self.services {
                    let _ = services.clear_session(&id);
                }
                let task = self.show_login(id);
                let message = self.t("auth.session_expired").to_owned();
                if let Screen::Login(form) = &mut self.screen {
                    form.error = Some(message);
                }
                task
            }
            Err(e) if e.kind() == ErrorKind::PasswordChangeRequired => {
                self.show_password_change(id)
            }
            Err(e) => {
                // Offline or server trouble: stay signed in, say what happened.
                let text = api_error_text(self.lang, &e);
                match &mut self.screen {
                    Screen::Browse(browser) => browser.notice = Some(text),
                    _ => self.notice = Some(text),
                }
                Task::none()
            }
        }
    }

    fn show_login(&mut self, server_id: String) -> Task<Message> {
        let username = self
            .services
            .as_ref()
            .and_then(|s| s.store.get(&server_id))
            .and_then(|r| {
                r.account
                    .as_ref()
                    .map(|a| a.username.clone())
                    .or_else(|| r.last_username.clone())
            })
            .unwrap_or_default();
        self.screen = Screen::Login(LoginForm {
            server_id,
            username,
            password: String::new(),
            error: None,
            busy: false,
        });
        operation::focus_next()
    }

    fn submit_login(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::Login(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.username.trim().is_empty() || form.password.is_empty() {
            form.error = Some(tr(lang, "auth.fields_required").to_owned());
            return Task::none();
        }
        let mut client = match services.client(&form.server_id) {
            Ok(client) => client,
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        form.busy = true;
        form.error = None;
        let username = form.username.clone();
        // The password leaves the form here and is not kept anywhere.
        let password = std::mem::take(&mut form.password);
        Task::perform(
            async move { client.login(&username, &password).await },
            |r| Message::LoggedIn(Box::new(r)),
        )
    }

    fn on_logged_in(&mut self, result: Result<LoginResponse, ApiError>) -> Task<Message> {
        let lang = self.lang;
        let Screen::Login(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let id = form.server_id.clone();
        match result {
            Ok(login) => {
                let saved = self.services.as_mut().map(|s| s.save_session(&id, &login));
                if let Some(Err(e)) = saved {
                    let message = self.save_failed(&e);
                    if let Screen::Login(form) = &mut self.screen {
                        form.error = Some(message);
                    }
                    return Task::none();
                }
                if login.user.must_change_password {
                    self.show_password_change(id)
                } else {
                    self.open_server(id)
                }
            }
            Err(ApiError::Certificate(issue)) => {
                self.screen = Screen::Certificate {
                    context: CertContext::Saved { server_id: id },
                    issue,
                    busy: false,
                    error: None,
                };
                Task::none()
            }
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                Task::none()
            }
        }
    }

    fn show_password_change(&mut self, server_id: String) -> Task<Message> {
        self.screen = Screen::ChangePassword(PasswordForm {
            server_id,
            current: String::new(),
            new: String::new(),
            repeat: String::new(),
            error: None,
            busy: false,
        });
        operation::focus_next()
    }

    fn edit_password(&mut self, edit: impl FnOnce(&mut PasswordForm)) {
        if let Screen::ChangePassword(form) = &mut self.screen {
            edit(form);
            form.error = None;
        }
    }

    fn submit_password_change(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::ChangePassword(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.new.is_empty() || form.new != form.repeat {
            form.error = Some(tr(lang, "auth.passwords_differ").to_owned());
            return Task::none();
        }
        let mut client = match services.client(&form.server_id) {
            Ok(client) => client,
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        form.busy = true;
        let current = std::mem::take(&mut form.current);
        let new = std::mem::take(&mut form.new);
        form.repeat.clear();
        Task::perform(
            async move {
                let current = (!current.is_empty()).then_some(current);
                client.change_password(current.as_deref(), &new).await
            },
            |r| Message::PasswordChangeDone(Box::new(r)),
        )
    }

    fn on_password_changed(&mut self, result: Result<LoginResponse, ApiError>) -> Task<Message> {
        let lang = self.lang;
        let Screen::ChangePassword(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let id = form.server_id.clone();
        match result {
            Ok(login) => {
                let saved = self.services.as_mut().map(|s| s.save_session(&id, &login));
                if let Some(Err(e)) = saved {
                    let message = self.save_failed(&e);
                    if let Screen::ChangePassword(form) = &mut self.screen {
                        form.error = Some(message);
                    }
                    return Task::none();
                }
                self.open_server(id)
            }
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                Task::none()
            }
        }
    }

    fn logout(&mut self) -> Task<Message> {
        let Screen::Browse(browser) = &self.screen else {
            return Task::none();
        };
        let id = browser.server_id.clone();
        let Some(Ok(mut client)) = self.services.as_ref().map(|s| s.client(&id)) else {
            return Task::done(Message::LoggedOut(id, Box::new(Ok(()))));
        };
        Task::perform(async move { client.logout().await }, move |r| {
            Message::LoggedOut(id.clone(), Box::new(r))
        })
    }

    // ---- view --------------------------------------------------------------

    fn view(&self) -> Element<'_, Message> {
        let body: Element<'_, Message> = match &self.screen {
            Screen::Servers => self.servers_view(),
            Screen::AddServer(form) => self.add_server_view(form),
            Screen::ConfirmUnencrypted { probe, .. } => self.unencrypted_view(probe),
            Screen::Certificate {
                issue, busy, error, ..
            } => self.certificate_view(issue, *busy, error.as_deref()),
            Screen::Login(form) => self.login_view(form),
            Screen::ChangePassword(form) => self.password_view(form),
            Screen::Browse(browser) => {
                // The bar lies over the page, as on the web: the hero and the
                // detail backdrop run under it.
                let mut layers = stack![
                    browser.view().map(Message::Browse),
                    browser.nav().map(Message::Browse),
                ];
                if let Some(menu) = browser.overlay() {
                    layers = layers.push(menu.map(Message::Browse));
                }
                let mut page = column![layers.height(Length::Fill)];
                if let Some(audio) = &self.audio {
                    page = page.push(audio.view(browser.image_cache()).map(Message::Audio));
                }
                if let Some(book) = &self.book {
                    page = page.push(book.view(browser.image_cache()).map(Message::Book));
                }
                if let Some(bar) = self.update_bar() {
                    page = page.push(bar);
                }
                return widget::page(page);
            }
            Screen::Watch(watch) => return watch.view().map(Message::Watch),
            Screen::Read(reader) => return reader.view().map(Message::Reader),
            Screen::About | Screen::Downloads if self.stashed.is_some() => {
                let inner = if matches!(self.screen, Screen::About) {
                    self.about_view()
                } else {
                    let signed_in = self.browser().map(|b| b.server_id.as_str());
                    self.downloads
                        .view(self.lang, signed_in)
                        .map(Message::Downloads)
                };
                let browser = self.stashed.as_ref().expect("checked above");
                let body = column![
                    space().height(Length::Fixed(browse::NAV_H)),
                    widget::vertical_scroll(inner).height(Length::Fill),
                ];
                let mut layers = stack![body, browser.nav_elsewhere().map(Message::Browse)];
                if let Some(menu) = browser.overlay() {
                    layers = layers.push(menu.map(Message::Browse));
                }
                let mut page = column![layers.height(Length::Fill)];
                if let Some(audio) = &self.audio {
                    page = page.push(audio.view(browser.image_cache()).map(Message::Audio));
                }
                if let Some(book) = &self.book {
                    page = page.push(book.view(browser.image_cache()).map(Message::Book));
                }
                if let Some(bar) = self.update_bar() {
                    page = page.push(bar);
                }
                return widget::page(page);
            }
            Screen::About => self.about_view(),
            Screen::Downloads => {
                let signed_in = self.browser().map(|b| b.server_id.as_str());
                self.downloads
                    .view(self.lang, signed_in)
                    .map(Message::Downloads)
            }
        };
        widget::page(
            column![
                self.top_bar(),
                widget::vertical_scroll(body).height(Length::Fill)
            ]
            .push(self.update_bar()),
        )
    }

    fn top_bar(&self) -> Element<'_, Message> {
        let logo = button(
            svg(brand::logo_full())
                .height(Length::Fixed(size::NAV_LOGO))
                .width(Length::Shrink),
        )
        .padding(0)
        .style(style::button_nav(false))
        .on_press(Message::OpenServers);

        let about = widget::icon_button(Icon::Settings).on_press(Message::OpenAbout);
        let downloads = widget::icon_button(Icon::Download).on_press(Message::OpenDownloads);

        row![logo, space().width(Length::Fill), downloads, about]
            .spacing(gap::S3)
            .align_y(Alignment::Center)
            .padding(Padding::from([gap::S2, gap::S8]))
            .into()
    }

    fn content<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        container(container(inner).max_width(720))
            .center_x(Length::Fill)
            .padding(Padding::from([gap::S6, gap::S8]))
            .into()
    }

    fn card<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        self.content(
            container(inner)
                .padding(gap::S6)
                .width(Length::Fill)
                .style(style::container_card),
        )
    }

    fn servers_view(&self) -> Element<'_, Message> {
        let header = column![
            widget::page_title(self.t("servers.title")),
            widget::muted(self.t("servers.subtitle")),
        ]
        .spacing(gap::S1);

        let records: Vec<&ServerRecord> = self
            .services
            .as_ref()
            .map(|s| s.store.servers())
            .unwrap_or_default();

        let list: Element<'_, Message> = if records.is_empty() {
            container(
                column![
                    widget::icon(Icon::Tv, 48.0, color::GOLD),
                    text(self.t("servers.empty_title"))
                        .size(font::LG)
                        .font(widget::semibold()),
                    widget::muted(self.t("servers.empty_message")),
                ]
                .spacing(gap::S3)
                .align_x(Alignment::Center),
            )
            .padding(gap::S8)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .style(style::container_surface)
            .into()
        } else {
            Column::with_children(records.into_iter().map(|server| self.server_row(server)))
                .spacing(gap::S2)
                .into()
        };

        let mut page = column![header, list].spacing(gap::S6);
        if let Some(error) = &self.storage_error {
            page = page.push(error_box(format!(
                "{} {error}",
                self.t("storage.unavailable")
            )));
        } else if self
            .services
            .as_ref()
            .is_some_and(|s| !s.persistent_secrets)
        {
            page = page.push(widget::muted(self.t("storage.no_keyring")));
        }
        if let Some(notice) = &self.notice {
            page = page.push(error_box(notice.clone()));
        }
        if self.services.is_some() {
            page = page.push(
                widget::primary_button(self.t("servers.add")).on_press(Message::OpenAddServer),
            );
        }
        self.content(page)
    }

    fn server_row<'a>(&self, server: &'a ServerRecord) -> Element<'a, Message> {
        let status = match &server.account {
            Some(account) => format!("{} {}", self.t("servers.signed_in_as"), account.username),
            None => self.t("servers.signed_out").to_owned(),
        };
        let mut details = column![
            text(server.name.as_str())
                .size(font::BASE)
                .font(widget::semibold()),
            text(server.address.as_str())
                .size(font::SM)
                .color(color::TEXT_MUTED),
            text(status).size(font::XS).color(color::TEXT_SUBTLE),
        ]
        .spacing(2);
        if server.address.security() == Security::PublicUnencrypted {
            details = details.push(
                text(self.t("servers.unencrypted_badge"))
                    .size(font::XS)
                    .color(color::WARNING),
            );
        }
        let open = button(
            row![widget::icon(Icon::Tv, size::ICON, color::GOLD), details]
                .spacing(gap::S4)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(gap::S4)
        .style(style::button_row(false))
        .on_press(Message::OpenServer(server.id.clone()));
        let remove =
            widget::icon_button(Icon::Trash).on_press(Message::RemoveServer(server.id.clone()));
        row![open, remove]
            .spacing(gap::S2)
            .align_y(Alignment::Center)
            .into()
    }

    fn add_server_view<'a>(&'a self, form: &'a AddServerForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("servers.add_title")),
            self.field(
                "servers.field_address",
                "servers.field_address_hint",
                &form.address,
                Message::AddressChanged,
                Message::SubmitServer,
                false,
            ),
            self.field(
                "servers.field_name",
                "servers.field_name_hint",
                &form.name,
                Message::NameChanged,
                Message::SubmitServer,
                false,
            ),
        ]
        .spacing(gap::S4);
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        let submit = widget::primary_button(if form.busy {
            self.t("servers.connecting")
        } else {
            self.t("servers.save")
        })
        .on_press_maybe((!form.busy).then_some(Message::SubmitServer));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                submit,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    fn unencrypted_view<'a>(&'a self, probe: &'a ServerProbe) -> Element<'a, Message> {
        let card = column![
            row![
                widget::icon(Icon::Alert, size::ICON, color::WARNING),
                widget::page_title(self.t("security.unencrypted_title")),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center),
            text(probe.identity.address.as_str())
                .size(font::SM)
                .color(color::TEXT_MUTED),
            text(self.t("security.unencrypted_body"))
                .size(font::SM)
                .color(color::TEXT_BODY),
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                widget::primary_button(self.t("security.continue_anyway"))
                    .on_press(Message::AcceptUnencrypted),
            ]
            .spacing(gap::S2),
        ]
        .spacing(gap::S4);
        self.card(card)
    }

    fn certificate_view<'a>(
        &'a self,
        issue: &'a CertificateIssue,
        busy: bool,
        error: Option<&'a str>,
    ) -> Element<'a, Message> {
        let (title, body) = match issue {
            CertificateIssue::Untrusted { .. } => (
                "security.cert_untrusted_title",
                "security.cert_untrusted_body",
            ),
            CertificateIssue::Changed { .. } => {
                ("security.cert_changed_title", "security.cert_changed_body")
            }
        };
        let mut card = column![
            row![
                widget::icon(Icon::Shield, size::ICON, color::WARNING),
                widget::page_title(self.t(title)),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center),
            text(self.t(body)).size(font::SM).color(color::TEXT_BODY),
        ]
        .spacing(gap::S4);
        match issue {
            CertificateIssue::Untrusted { sha256, .. } => {
                card = card.push(self.fingerprint_block("security.fingerprint", sha256));
            }
            CertificateIssue::Changed { expected, found } => {
                card = card.push(self.fingerprint_block("security.fingerprint_old", expected));
                card = card.push(self.fingerprint_block("security.fingerprint_new", found));
            }
        }
        card = card.push(widget::muted(self.t("security.cert_compare_hint")));
        if let Some(error) = error {
            card = card.push(error_box(error.to_owned()));
        }
        let trust = widget::primary_button(if busy {
            self.t("servers.connecting")
        } else {
            self.t("security.trust")
        })
        .on_press_maybe((!busy).then_some(Message::TrustCertificate));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                trust,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    fn fingerprint_block<'a>(&self, label: &'static str, sha: &str) -> Element<'a, Message> {
        column![
            text(self.t(label)).size(font::XS).color(color::TEXT_MUTED),
            text(display_fingerprint(sha))
                .size(font::SM)
                .font(iced::Font::MONOSPACE)
                .color(color::TEXT_PRIMARY),
        ]
        .spacing(gap::S1)
        .into()
    }

    fn server_name(&self, id: &str) -> String {
        self.services
            .as_ref()
            .and_then(|s| s.store.get(id))
            .map(|r| r.name.clone())
            .unwrap_or_default()
    }

    fn login_view<'a>(&'a self, form: &'a LoginForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("auth.sign_in")),
            widget::muted(self.server_name(&form.server_id)),
            self.field(
                "auth.username",
                "auth.username",
                &form.username,
                Message::UsernameChanged,
                Message::SubmitLogin,
                false,
            ),
            self.field(
                "auth.password",
                "auth.password",
                &form.password,
                Message::PasswordChanged,
                Message::SubmitLogin,
                true,
            ),
        ]
        .spacing(gap::S4);
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        let submit = widget::primary_button(if form.busy {
            self.t("auth.signing_in")
        } else {
            self.t("auth.sign_in")
        })
        .on_press_maybe((!form.busy).then_some(Message::SubmitLogin));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.back")).on_press(Message::OpenServers),
                submit,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    fn password_view<'a>(&'a self, form: &'a PasswordForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("auth.change_password")),
            widget::muted(self.t("auth.change_password_required")),
            self.field(
                "auth.current_password",
                "auth.current_password",
                &form.current,
                Message::CurrentPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
            self.field(
                "auth.new_password",
                "auth.new_password",
                &form.new,
                Message::NewPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
            self.field(
                "auth.repeat_password",
                "auth.repeat_password",
                &form.repeat,
                Message::RepeatPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
        ]
        .spacing(gap::S4);
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                widget::primary_button(self.t("auth.save_password"))
                    .on_press_maybe((!form.busy).then_some(Message::SubmitPasswordChange)),
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    /// A labelled text field. `secure` hides the input (passwords).
    fn field<'a>(
        &self,
        label: &'static str,
        hint: &'static str,
        value: &'a str,
        on_input: fn(String) -> Message,
        on_submit: Message,
        secure: bool,
    ) -> Element<'a, Message> {
        column![
            text(self.t(label)).size(font::SM).color(color::TEXT_BODY),
            text_input(self.t(hint), value)
                .on_input(on_input)
                .on_submit(on_submit)
                .secure(secure)
                .padding(Padding::from([gap::S2, gap::S3]))
                .size(font::SM)
                .style(style::input),
        ]
        .spacing(gap::S1_5)
        .into()
    }

    fn about_view(&self) -> Element<'_, Message> {
        let version = format!("{} {}", self.t("about.version"), lisek_core::VERSION);
        let about = column![
            row![
                svg(brand::logo_mark())
                    .width(Length::Fixed(56.0))
                    .height(Length::Fixed(56.0)),
                column![
                    text("LisekMovie").size(font::LG).font(widget::semibold()),
                    text(version).size(font::SM).color(color::TEXT_BODY),
                ]
                .spacing(2),
            ]
            .spacing(gap::S4)
            .align_y(Alignment::Center),
            widget::muted(self.t("about.privacy")),
            self.player_status(),
            self.update_status(),
        ]
        .spacing(gap::S3);

        let mut page = column![
            column![
                text(self.t("nav.settings"))
                    .size(font::XL3)
                    .font(widget::semibold())
                    .color(color::TEXT_STRONG),
                widget::muted(self.t("settings.subtitle")),
            ]
            .spacing(gap::S1),
        ]
        .spacing(gap::S6);
        if let Some(profile) = self.profile_view() {
            page = page.push(settings_card(None, profile));
        }
        page = page.push(settings_card(
            Some((Icon::Play, self.t("settings.playback"))),
            crate::settings::playback(self.lang, &self.settings).map(Message::Settings),
        ));
        let mut app =
            column![crate::settings::application(self.lang, &self.settings).map(Message::Settings)]
                .spacing(gap::S4);
        if self.restart_needed {
            app = app.push(
                text(self.t("settings.restart_needed"))
                    .size(font::SM)
                    .color(color::GOLD),
            );
        }
        page = page.push(settings_card(
            Some((Icon::Settings, self.t("settings.app"))),
            app,
        ));
        page = page.push(settings_card(
            Some((Icon::Info, self.t("nav.about"))),
            about,
        ));
        if self.stashed.is_none() {
            page = page.push(
                widget::secondary_button(self.t("common.back")).on_press(Message::CloseAbout),
            );
        }
        // Web `max-w-3xl` settings column.
        container(container(page).max_width(768))
            .center_x(Length::Fill)
            .padding(Padding::from([gap::S8, gap::S8]))
            .into()
    }
}

/// A section of the settings screen (web `.card` with `.card-title`).
fn settings_card<'a>(
    title: Option<(Icon, &'a str)>,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut inner = column![].spacing(gap::S4);
    if let Some((glyph, label)) = title {
        inner = inner.push(
            row![
                widget::icon(glyph, 20.0, color::GOLD),
                text(label).size(font::LG).font(widget::semibold()),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center),
        );
    }
    inner = inner.push(body);
    container(inner)
        .padding(gap::S6)
        .width(Length::Fill)
        .style(style::container_card)
        .into()
}

impl App {
    /// The signed-in account: avatar with change and remove buttons.
    fn profile_view(&self) -> Option<Element<'_, Message>> {
        let browser = self.browser()?;
        let me = browser.me.as_ref()?;
        let busy = self.profile.busy;
        let mut buttons = row![
            button(
                row![
                    widget::icon(Icon::Camera, 16.0, color::BASE),
                    text(self.t("profile.change_avatar")).size(font::SM),
                ]
                .spacing(gap::S1_5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([gap::S2, gap::S4]))
            .style(style::button_primary)
            .on_press_maybe((!busy).then_some(Message::PickAvatar)),
        ]
        .spacing(gap::S2);
        buttons = buttons.push(
            button(
                row![
                    widget::icon(Icon::Trash, 16.0, color::ERROR),
                    text(self.t("profile.remove_avatar")).size(font::SM),
                ]
                .spacing(gap::S1_5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([gap::S2, gap::S4]))
            .style(style::button_secondary)
            .on_press_maybe((!busy && me.avatar_url.is_some()).then_some(Message::RemoveAvatar)),
        );
        let mut info = column![
            text(me.user.username.clone())
                .size(font::XL)
                .font(widget::semibold()),
            text(browser.server_name.clone())
                .size(font::SM)
                .color(color::TEXT_MUTED),
            container(buttons).padding(Padding::ZERO.top(gap::S2)),
            widget::muted(self.t("profile.avatar_hint")),
        ]
        .spacing(gap::S1);
        if busy {
            info = info.push(widget::muted(self.t("common.loading")));
        }
        if let Some(error) = &self.profile.error {
            info = info.push(text(error.clone()).size(font::SM).color(color::ERROR));
        }
        Some(
            row![
                browse::avatar(browser.image_cache(), me, 112.0).map(Message::Browse),
                info
            ]
            .spacing(gap::S6)
            .align_y(Alignment::Center)
            .into(),
        )
    }
}

/// Lets the user choose a picture for the avatar (system file dialog).
/// Errors are i18n keys.
async fn pick_avatar() -> Result<Option<(Vec<u8>, String)>, &'static str> {
    /// The server takes up to 10 MB.
    const MAX: usize = 10 * 1024 * 1024;
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("Images", &["jpg", "jpeg", "png", "webp", "gif"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let bytes = file.read().await;
    if bytes.len() > MAX {
        return Err("profile.avatar_too_large");
    }
    let content_type = image_content_type(&bytes).ok_or("profile.avatar_bad_type")?;
    Ok(Some((bytes, content_type.to_owned())))
}

/// The image type of `bytes` from its signature.
fn image_content_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// The fingerprint the user accepts on the certificate screen.
fn accepted_fingerprint(issue: &CertificateIssue) -> String {
    match issue {
        CertificateIssue::Untrusted { sha256, .. } => sha256.clone(),
        CertificateIssue::Changed { found, .. } => found.clone(),
    }
}

/// Error message box.
fn error_box<'a>(message: String) -> Element<'a, Message> {
    container(text(message).size(font::SM))
        .padding(Padding::from([gap::S2, gap::S3]))
        .width(Length::Fill)
        .style(style::container_error)
        .into()
}

/// User-facing text for an API error.
pub(crate) fn api_error_text(lang: Lang, error: &ApiError) -> String {
    let key = match error.kind() {
        ErrorKind::InvalidCredentials => "error.invalid_credentials",
        ErrorKind::SessionExpired => "auth.session_expired",
        ErrorKind::PasswordChangeRequired => "auth.change_password_required",
        ErrorKind::Forbidden => "error.forbidden",
        ErrorKind::RateLimited => {
            let wait = error.retry_after().map(|d| d.as_secs()).unwrap_or(60);
            return format!("{} {wait} s.", tr(lang, "error.rate_limited"));
        }
        ErrorKind::ServerNotReady => "servers.not_ready",
        ErrorKind::NotFound => "error.not_found",
        ErrorKind::BadRequest => "error.bad_request",
        ErrorKind::ServerFailure => "error.server_failure",
        ErrorKind::Connection => "error.connection",
        ErrorKind::CertificateUntrusted => "security.cert_untrusted_title",
        ErrorKind::CertificateChanged => "security.cert_changed_title",
        ErrorKind::Incompatible => "error.not_lisek",
        _ => "error.generic",
    };
    let detail = match error {
        ApiError::Connect(d) | ApiError::Tls(d) => Some(d.clone()),
        ApiError::Http {
            message: Some(m), ..
        } if error.kind() == ErrorKind::BadRequest => Some(m.clone()),
        _ => None,
    };
    match detail {
        Some(d) => format!("{}\n{d}", tr(lang, key)),
        None => tr(lang, key).to_owned(),
    }
}

fn connect_error_text(lang: Lang, error: &ConnectError) -> String {
    match error {
        ConnectError::InvalidAddress(e) => format!("{} {e}", tr(lang, "servers.invalid_address")),
        _ => match error.main_error() {
            Some(ApiError::NotLisekServer) => tr(lang, "error.not_lisek").to_owned(),
            Some(e) => api_error_text(lang, e),
            None => tr(lang, "error.connection").to_owned(),
        },
    }
}

/// Waits without blocking an executor thread.
pub(crate) async fn sleep(delay: Duration) {
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let _ = tx.send(());
    });
    let _ = rx.await;
}

impl App {
    /// How the client introduces itself to GitHub.
    fn client_info(&self) -> lisek_core::ClientInfo {
        self.services
            .as_ref()
            .map(|s| s.info.clone())
            .unwrap_or_else(|| lisek_core::ClientInfo::new(crate::services::CLIENT_NAME, "", ""))
    }

    /// The bar under the page that announces a new version.
    fn update_bar(&self) -> Option<Element<'_, Message>> {
        if !self.update_bar || matches!(self.screen, Screen::About) {
            return None;
        }
        let (line, action): (String, Element<'_, Message>) = match &self.update {
            Some(UpdateState::Available(release)) => (
                format!("{} {}", self.t("about.update_available"), release.version),
                if crate::updater::installable(&self.install, release) {
                    widget::primary_button(self.t("about.install_update"))
                        .on_press(Message::InstallUpdate(Box::new(release.clone())))
                        .into()
                } else {
                    widget::primary_button(self.t("about.download_update"))
                        .on_press(Message::OpenUrl(release.url.clone()))
                        .into()
                },
            ),
            Some(UpdateState::Ready(version)) => (
                format!("{} {version}", self.t("about.update_ready")),
                widget::primary_button(self.t("about.restart_update"))
                    .on_press(Message::RestartForUpdate)
                    .into(),
            ),
            _ => return None,
        };
        let bar = row![
            text(line)
                .size(font::SM)
                .color(color::GOLD)
                .width(Length::Fill),
            action,
            widget::icon_button(Icon::Close).on_press(Message::HideUpdateBar),
        ]
        .spacing(gap::S4)
        .align_y(Alignment::Center);
        Some(
            container(bar)
                .padding(Padding::from([gap::S2, gap::S4]))
                .width(Length::Fill)
                .style(style::container_card)
                .into(),
        )
    }

    /// The update check: a button, then its result.
    fn update_status(&self) -> Element<'_, Message> {
        let check = widget::secondary_button(self.t("about.check_updates")).on_press_maybe(
            (!matches!(self.update, Some(UpdateState::Checking))).then_some(Message::CheckUpdates),
        );
        let line: Element<'_, Message> = match &self.update {
            None => widget::muted(self.t("about.updates_hint")).into(),
            Some(UpdateState::Checking) => widget::muted(self.t("about.updates_checking")).into(),
            Some(UpdateState::UpToDate) => text(self.t("about.up_to_date"))
                .size(font::SM)
                .color(color::SUCCESS)
                .into(),
            Some(UpdateState::Failed(e)) => text(format!("{}\n{e}", self.t("about.update_failed")))
                .size(font::SM)
                .color(color::ERROR)
                .into(),
            Some(UpdateState::Available(release)) => column![
                text(format!(
                    "{} {}",
                    self.t("about.update_available"),
                    release.version
                ))
                .size(font::SM)
                .color(color::GOLD),
                if crate::updater::installable(&self.install, release) {
                    widget::primary_button(self.t("about.install_update"))
                        .on_press(Message::InstallUpdate(Box::new(release.clone())))
                } else {
                    widget::primary_button(self.t("about.download_update"))
                        .on_press(Message::OpenUrl(release.url.clone()))
                },
            ]
            .spacing(gap::S2)
            .align_x(Alignment::Center)
            .into(),
            Some(UpdateState::Downloading {
                version,
                received,
                total,
            }) => {
                let mb = |b: u64| b as f64 / 1_048_576.0;
                let amount = if *total > 0 {
                    format!("{:.1} / {:.1} MB", mb(*received), mb(*total))
                } else {
                    format!("{:.1} MB", mb(*received))
                };
                widget::muted(format!(
                    "{} {version}… {amount}",
                    self.t("about.update_downloading")
                ))
                .into()
            }
            Some(UpdateState::Ready(version)) => column![
                text(format!("{} {version}", self.t("about.update_ready")))
                    .size(font::SM)
                    .color(color::GOLD),
                widget::primary_button(self.t("about.restart_update"))
                    .on_press(Message::RestartForUpdate),
            ]
            .spacing(gap::S2)
            .align_x(Alignment::Center)
            .into(),
        };
        column![check, line]
            .spacing(gap::S2)
            .align_x(Alignment::Center)
            .into()
    }

    /// One line on whether video playback is available. The app works without
    /// libmpv; only playback needs it.
    fn player_status(&self) -> Element<'_, Message> {
        let (line, colour) = match &self.player {
            None => (
                self.t("about.player_checking").to_owned(),
                color::TEXT_MUTED,
            ),
            Some(Ok(version)) => (
                format!("{} (libmpv {version})", self.t("about.player_ok")),
                color::TEXT_BODY,
            ),
            Some(Err(detail)) => (
                format!(
                    "{}
{detail}",
                    self.t("about.player_missing")
                ),
                color::ERROR,
            ),
        };
        text(line).size(font::SM).color(colour).into()
    }
}

/// Loads libmpv on a worker thread and reports its version or the reason it
/// is unavailable. The library is released again; the player loads it later.
fn probe_player() -> Task<Message> {
    Task::perform(
        async {
            lisek_player::mpv_lib::MpvLibrary::load_first(
                &lisek_player::mpv_lib::default_candidates(),
            )
            .map(|library| library.version().to_string())
            .map_err(|error| error.to_string())
        },
        Message::PlayerProbed,
    )
}

/// Writes a window screenshot as PNG; failures are logged, not fatal.
fn save_png(path: &std::path::Path, shot: &window::Screenshot) {
    let result = image::RgbaImage::from_raw(shot.size.width, shot.size.height, shot.rgba.to_vec())
        .ok_or_else(|| "screenshot buffer has an unexpected size".to_owned())
        .and_then(|img| img.save(path).map_err(|e| e.to_string()));
    match result {
        Ok(()) => tracing::info!(path = %path.display(), "screenshot saved"),
        Err(error) => tracing::error!(%error, "cannot save screenshot"),
    }
}
