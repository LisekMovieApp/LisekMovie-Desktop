//! Application state, update and view (Elm architecture).
//!
//! Saved servers, adding a server (address detection, unencrypted and
//! certificate warnings), signing in per server with the session kept in the
//! OS keyring, the forced password change, signing out and removing servers
//! (M3). Once signed in, [`crate::browse::Browser`] shows the server (M4).

mod helpers;
mod login;
mod playback;
mod remote;
mod report;
mod servers;
mod settings;
mod update;
mod view;

pub(crate) use helpers::{api_error_text, sleep};

use std::path::PathBuf;
use std::time::{Duration, Instant};

use iced::{Size, Subscription, Task, Theme, keyboard, window};

use lisek_core::discovery::{Announcement, FoundServer};
use lisek_core::updates::Release;
use lisek_core::{
    ApiError, CertificateIssue, ConnectError, LoginResponse, Me, ServerAddress, ServerProbe,
};
use lisek_ui::brand;

use crate::browse;
use crate::browse::Browser;
use crate::i18n::{Lang, tr};
use crate::services::Services;
use settings::probe_player;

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
    /// Servers found on the local network, by name.
    found: Vec<FoundServer>,
}

#[derive(Debug, Clone)]
struct LoginForm {
    server_id: String,
    username: String,
    password: String,
    error: Option<String>,
    /// Too many attempts: no new try before this moment.
    locked_until: Option<Instant>,
    busy: bool,
    /// Signing in with a code approved on another device (server API 1).
    code: Option<CodeLogin>,
    /// Bumped whenever a code sign-in starts or stops: answers of an older
    /// one are ignored.
    code_round: u32,
}

/// A device code shown while waiting for the approval.
#[derive(Debug, Clone)]
struct CodeLogin {
    start: lisek_core::DeviceCodeStart,
    /// Seconds between polls (grows by 5 on `slow_down`).
    interval: u64,
}

#[derive(Debug, Clone)]
struct PasswordForm {
    server_id: String,
    current: String,
    new: String,
    repeat: String,
    error: Option<String>,
    /// Too many attempts: no new try before this moment.
    locked_until: Option<Instant>,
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
    /// Watching a channel; the browser waits in `App::stashed`.
    Live(Box<crate::live::LivePlayer>),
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
    /// A server announced itself on the local network; not checked yet.
    ServerAnnounced(Announcement),
    /// The announced server answered (or nothing there did).
    ServerFound(Option<FoundServer>),
    PickFound(FoundServer),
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
    /// A second of the wait after too many attempts has passed.
    LockTick,
    SubmitLogin,
    LoggedIn(Box<Result<LoginResponse, ApiError>>),
    /// Sign in with a code shown here and approved on a phone or in a browser.
    StartCodeLogin,
    CodeStarted(u32, Box<Result<lisek_core::DeviceCodeStart, ApiError>>),
    CodePolled(u32, Box<Result<lisek_core::DevicePoll, ApiError>>),
    CancelCodeLogin,
    CurrentPasswordChanged(String),
    NewPasswordChanged(String),
    RepeatPasswordChanged(String),
    SubmitPasswordChange,
    PasswordChangeDone(Box<Result<LoginResponse, ApiError>>),
    LoggedOut(String, Box<Result<(), ApiError>>),
    Browse(browse::Message),
    Watch(crate::watch::Message),
    Live(crate::live::Message),
    Audio(crate::audio::Message),
    Book(crate::audiobook::Message),
    Reader(crate::reader::Message),
    /// A command of the system media controls.
    Media(crate::media::Command),
    /// The native id of the main window (for the media controls).
    WindowReady(u64),
    Key(keyboard::Event),
    Resized(Size),
    /// The display scale factor of the window (at start and when it moves
    /// to another screen or the system setting changes).
    ScaleFactor(f32),
    /// The window gained (`true`) or lost focus.
    Focus(window::Id, bool),
    /// Whether the window is minimized, asked when it loses focus.
    Minimized(bool),
    /// The user closed the window.
    CloseRequested(window::Id),
    CloseWindow(window::Id),
    Exit,
    Screenshot(window::Screenshot),
    PlayerProbed(Result<String, String>),
    CloseAbout,
    /// Close the "still in development" bar for good.
    DismissDevNotice,
    CheckUpdates,
    Settings(crate::settings::Change),
    UpdateChecked(Box<Result<Option<Release>, ApiError>>),
    /// Download and install this release.
    InstallUpdate(Box<Release>),
    /// Bytes received and expected.
    UpdateProgress(u64, u64),
    UpdatePrepared(Box<Result<crate::updater::Staged, crate::updater::PrepareError>>),
    /// Close the app, put the update in place and start the new version.
    RestartForUpdate,
    HideUpdateBar,
    OpenUrl(String),
    /// Open the server's page that approves a sign-in code.
    OpenCodeLink(String),
    /// A page of the server's web panel, in the browser.
    OpenServerPage(String),
    /// The account's language was saved on the server.
    LanguageSaved(Box<Result<Me, ApiError>>),
    /// Choose a picture for the account's avatar.
    PickAvatar,
    /// The chosen picture (bytes, content type), `None` when cancelled.
    AvatarPicked(Result<Option<(Vec<u8>, String)>, &'static str>),
    AvatarSaved(Box<Result<Option<String>, ApiError>>),
    RemoveAvatar,
    AvatarRemoved(Box<Result<(), ApiError>>),
    /// Remote control from the administrator's panel.
    Remote(lisek_core::remote::Event),
    /// The time of the message with this number is over.
    RemoteNoticeOver(u64),
    CloseRemoteNotice,
    /// The "Report a problem" form in Settings.
    Report(report::ReportMessage),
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
    /// The window is minimized: timers that only change what is drawn stop.
    minimized: bool,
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
    /// "Report a problem" in Settings.
    report: report::ReportState,
    /// The administrator's message over everything.
    remote_notice: Option<remote::Shown>,
    /// How many messages were shown.
    remote_notices: u64,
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
            minimized: false,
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
            report: report::ReportState::default(),
            remote_notice: None,
            remote_notices: 0,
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
        let scale = window::latest()
            .and_then(window::scale_factor)
            .map(Message::ScaleFactor);
        let size = Task::batch([size, raw, scale]);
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
            iced::event::listen_with(|event, _, id| match event {
                iced::Event::Window(window::Event::Focused) => Some(Message::Focus(id, true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Message::Focus(id, false)),
                iced::Event::Window(window::Event::Rescaled(scale)) => {
                    Some(Message::ScaleFactor(scale))
                }
                _ => None,
            }),
        ];
        // Only once connected: the stream takes the receiver that
        // `attach` leaves, so it must not start before it.
        if self.media.connected() {
            subs.push(crate::media::subscription().map(Message::Media));
        }
        if let Screen::Watch(watch) = &self.screen {
            subs.push(watch.subscription(self.minimized).map(Message::Watch));
        }
        if let Screen::Live(live) = &self.screen {
            subs.push(live.subscription(self.minimized).map(Message::Live));
        }
        // The hero's slideshow stops while nobody can see it.
        if let Screen::Browse(browser) = &self.screen
            && !self.minimized
        {
            subs.push(browser.subscription().map(Message::Browse));
        }
        if self.settings.find_servers && matches!(self.screen, Screen::AddServer(_)) {
            subs.push(crate::discovery::subscription().map(Message::ServerAnnounced));
        }
        // Counts down the wait after too many attempts.
        let locked_until = match &self.screen {
            Screen::Login(form) => form.locked_until,
            Screen::ChangePassword(form) => form.locked_until,
            _ => None,
        };
        if locked_until.is_some() {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::LockTick));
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
        subs.extend(self.remote_subscription());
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
            Screen::Live(live) => live.set_lang(lang),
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

    /// How the client introduces itself to GitHub.
    fn client_info(&self) -> lisek_core::ClientInfo {
        self.services
            .as_ref()
            .map(|s| s.info.clone())
            .unwrap_or_else(|| lisek_core::ClientInfo::new(crate::services::CLIENT_NAME, "", ""))
    }
}
