//! The window: which screen to show and the shared frame.

use iced::widget::{button, column, container, row, space, stack, svg, text, text_input};
use iced::{Alignment, Element, Length, Padding};

use lisek_ui::theme::tokens::{color, size, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use super::{App, Message, Screen};
use crate::browse;

impl App {
    // ---- view --------------------------------------------------------------

    pub(super) fn view(&self) -> Element<'_, Message> {
        // Always a stack, so the page keeps its state when a message comes.
        stack![self.screen_view()].push(self.notice_view()).into()
    }

    fn screen_view(&self) -> Element<'_, Message> {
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
                if let Some(bar) = self.dev_notice_bar() {
                    page = page.push(bar);
                }
                if let Some(bar) = self.update_bar() {
                    page = page.push(bar);
                }
                return widget::page(page);
            }
            Screen::Watch(watch) => return watch.view().map(Message::Watch),
            Screen::Live(live) => return live.view().map(Message::Live),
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

    pub(super) fn content<'a>(
        &self,
        inner: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        container(container(inner).max_width(720))
            .center_x(Length::Fill)
            .padding(Padding::from([gap::S6, gap::S8]))
            .into()
    }

    pub(super) fn card<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        self.content(
            container(inner)
                .padding(gap::S6)
                .width(Length::Fill)
                .style(style::container_card),
        )
    }

    /// A labelled text field. `secure` hides the input (passwords).
    pub(super) fn field<'a>(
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
}
