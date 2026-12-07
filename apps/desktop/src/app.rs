//! Application state, update and view (Elm architecture).
//!
//! M1 skeleton: the window, theme, top bar, the server list screen with an
//! in-memory "add server" form, and the about screen. Address normalization,
//! connection tests, persistence and login arrive in M2/M3.

use std::path::PathBuf;
use std::time::Duration;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Column, button, column, container, operation, row, scrollable, space, svg, text, text_input,
};
use iced::{Alignment, Element, Length, Padding, Size, Subscription, Task, Theme, window};

use lisek_ui::theme::tokens::{color, size, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use crate::i18n::{Lang, tr};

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
            ..window::Settings::default()
        })
        .run()
}

/// A server the user added (M1: kept in memory only).
#[derive(Debug, Clone)]
struct ServerEntry {
    name: String,
    address: String,
}

#[derive(Debug, Clone, Default)]
struct AddServerForm {
    address: String,
    name: String,
    error: Option<&'static str>,
}

#[derive(Debug, Clone)]
enum Screen {
    Servers,
    AddServer(AddServerForm),
    About,
}

/// Messages of the application.
#[derive(Debug, Clone)]
pub enum Message {
    OpenServers,
    OpenAddServer,
    OpenAbout,
    AddressChanged(String),
    NameChanged(String),
    SubmitServer,
    Key(keyboard::Event),
    Exit,
    Screenshot(window::Screenshot),
    PlayerProbed(Result<String, String>),
}

/// Root application state.
#[derive(Debug)]
pub struct App {
    lang: Lang,
    screen: Screen,
    servers: Vec<ServerEntry>,
    notice: Option<&'static str>,
    screenshot: Option<PathBuf>,
    /// Result of the libmpv probe, filled in when the about screen opens.
    player: Option<Result<String, String>>,
}

impl App {
    fn new(launch: Launch) -> (Self, Task<Message>) {
        let screen = match launch.screen.as_deref() {
            Some("add-server") => Screen::AddServer(AddServerForm::default()),
            Some("about") => Screen::About,
            _ => Screen::Servers,
        };
        let app = App {
            lang: Lang::detect(),
            screen,
            servers: Vec::new(),
            notice: None,
            screenshot: launch.screenshot,
            player: None,
        };
        let task = match launch.exit_after {
            Some(delay) => Task::perform(
                async move {
                    std::thread::sleep(delay);
                },
                |()| Message::Exit,
            ),
            None => Task::none(),
        };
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
        keyboard::listen().map(Message::Key)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenServers => self.screen = Screen::Servers,
            Message::OpenAbout => {
                self.screen = Screen::About;
                if self.player.is_none() {
                    return probe_player();
                }
            }
            Message::PlayerProbed(result) => self.player = Some(result),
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
            Message::SubmitServer => {
                if let Screen::AddServer(form) = &mut self.screen {
                    let address = form.address.trim().to_owned();
                    if address.is_empty() {
                        form.error = Some("servers.address_required");
                        return Task::none();
                    }
                    let name = match form.name.trim() {
                        "" => address.clone(),
                        name => name.to_owned(),
                    };
                    self.servers.push(ServerEntry { name, address });
                    self.notice = Some("servers.not_connected");
                    self.screen = Screen::Servers;
                }
            }
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                Key::Named(Named::Tab) if modifiers.shift() => return operation::focus_previous(),
                Key::Named(Named::Tab) => return operation::focus_next(),
                Key::Named(Named::Escape) => self.screen = Screen::Servers,
                _ => {}
            },
            Message::Key(_) => {}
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

    fn view(&self) -> Element<'_, Message> {
        let body: Element<'_, Message> = match &self.screen {
            Screen::Servers => self.servers_view(),
            Screen::AddServer(form) => self.add_server_view(form),
            Screen::About => self.about_view(),
        };
        widget::page(column![
            self.top_bar(),
            scrollable(body).height(Length::Fill)
        ])
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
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

        let about = widget::icon_button(Icon::Info).on_press(Message::OpenAbout);

        row![logo, space().width(Length::Fill), about]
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

    fn servers_view(&self) -> Element<'_, Message> {
        let header = column![
            widget::page_title(self.t("servers.title")),
            widget::muted(self.t("servers.subtitle")),
        ]
        .spacing(gap::S1);

        let list: Element<'_, Message> = if self.servers.is_empty() {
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
            Column::with_children(self.servers.iter().map(|server| {
                button(
                    row![
                        widget::icon(Icon::Tv, size::ICON, color::GOLD),
                        column![
                            text(server.name.as_str())
                                .size(font::BASE)
                                .font(widget::semibold()),
                            text(server.address.as_str())
                                .size(font::SM)
                                .color(color::TEXT_MUTED),
                        ]
                        .spacing(2),
                    ]
                    .spacing(gap::S4)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(gap::S4)
                .style(style::button_row(false))
                .into()
            }))
            .spacing(gap::S2)
            .into()
        };

        let mut page = column![header, list].spacing(gap::S6);
        if let Some(notice) = self.notice {
            page = page.push(widget::muted(self.t(notice)));
        }
        page = page
            .push(widget::primary_button(self.t("servers.add")).on_press(Message::OpenAddServer));
        self.content(page)
    }

    fn add_server_view(&self, form: &AddServerForm) -> Element<'_, Message> {
        let field = |label: &'static str,
                     hint: &'static str,
                     value: &str,
                     on_input: fn(String) -> Message| {
            column![
                text(self.t(label)).size(font::SM).color(color::TEXT_BODY),
                text_input(self.t(hint), value)
                    .on_input(on_input)
                    .on_submit(Message::SubmitServer)
                    .padding(Padding::from([gap::S2, gap::S3]))
                    .size(font::SM)
                    .style(style::input),
            ]
            .spacing(gap::S1_5)
        };

        let mut card = column![
            widget::page_title(self.t("servers.add_title")),
            field(
                "servers.field_address",
                "servers.field_address_hint",
                &form.address,
                Message::AddressChanged
            ),
            field(
                "servers.field_name",
                "servers.field_name_hint",
                &form.name,
                Message::NameChanged
            ),
        ]
        .spacing(gap::S4);

        if let Some(error) = form.error {
            card = card.push(
                container(text(self.t(error)).size(font::SM))
                    .padding(Padding::from([gap::S2, gap::S3]))
                    .width(Length::Fill)
                    .style(style::container_error),
            );
        }

        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                widget::primary_button(self.t("servers.save")).on_press(Message::SubmitServer),
            ]
            .spacing(gap::S2),
        );

        self.content(
            container(card)
                .padding(gap::S6)
                .style(style::container_raised),
        )
    }

    fn about_view(&self) -> Element<'_, Message> {
        let version = format!("{} {}", self.t("about.version"), lisek_core::VERSION);
        let card = column![
            svg(brand::logo_mark())
                .width(Length::Fixed(96.0))
                .height(Length::Fixed(96.0)),
            widget::page_title(self.t("nav.about")),
            text(version).size(font::SM).color(color::TEXT_BODY),
            widget::muted(self.t("about.privacy")),
            self.player_status(),
            widget::secondary_button(self.t("common.back")).on_press(Message::OpenServers),
        ]
        .spacing(gap::S3)
        .align_x(Alignment::Center);
        self.content(container(card).center_x(Length::Fill))
    }
}

impl App {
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
