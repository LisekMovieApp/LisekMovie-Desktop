//! The settings screen: profile, updates and the player status.

use iced::widget::{button, column, container, row, svg, text};
use iced::{Alignment, Element, Length, Padding, Task};

use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use super::{App, Message, Screen, UpdateState};
use crate::browse;

impl App {
    /// Shows a new avatar (or the initial) and loads its picture.
    pub(super) fn set_avatar(&mut self, url: Option<String>) -> Task<Message> {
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

    pub(super) fn about_view(&self) -> Element<'_, Message> {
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
            text(self.t("about.dev_notice"))
                .size(font::SM)
                .color(color::GOLD),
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
        if let Some(report) = self.report_view() {
            page = page.push(settings_card(
                Some((Icon::Alert, self.t("report.title"))),
                report,
            ));
        }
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
    /// The server's page with games, for the browser: it has them, the app does not.
    fn games_link(&self, server_id: &str) -> Option<String> {
        if self.report.games.as_deref() != Some(server_id) {
            return None;
        }
        let server = self.services.as_ref()?.store.get(server_id)?;
        Some(server.address.join("games").to_string())
    }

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
        if let Some(url) = self.games_link(&browser.server_id) {
            buttons = buttons.push(
                button(
                    row![
                        widget::icon(Icon::External, 16.0, color::TEXT_BODY),
                        text(self.t("profile.games")).size(font::SM),
                    ]
                    .spacing(gap::S1_5)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([gap::S2, gap::S4]))
                .style(style::button_secondary)
                .on_press(Message::OpenServerPage(url)),
            );
        }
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
pub(super) async fn pick_avatar() -> Result<Option<(Vec<u8>, String)>, &'static str> {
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

impl App {
    /// The bar under the page that says the app is still in development,
    /// until the user closes it.
    pub(super) fn dev_notice_bar(&self) -> Option<Element<'_, Message>> {
        if self.settings.dev_notice_dismissed {
            return None;
        }
        let mut bar = row![
            text(self.t("dev_notice.bar"))
                .size(font::SM)
                .color(color::GOLD)
                .width(Length::Fill),
        ]
        .spacing(gap::S4)
        .align_y(Alignment::Center);
        if self.reports_available() {
            bar = bar.push(
                widget::secondary_button(self.t("report.title")).on_press(Message::OpenAbout),
            );
        }
        bar = bar.push(widget::icon_button(Icon::Close).on_press(Message::DismissDevNotice));
        Some(
            container(bar)
                .padding(Padding::from([gap::S2, gap::S4]))
                .width(Length::Fill)
                .style(style::container_card)
                .into(),
        )
    }

    /// The bar under the page that announces a new version.
    pub(super) fn update_bar(&self) -> Option<Element<'_, Message>> {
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
pub(super) fn probe_player() -> Task<Message> {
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
