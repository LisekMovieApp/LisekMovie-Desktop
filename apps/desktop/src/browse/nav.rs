//! The navigation bar and the account menu.

use iced::widget::{
    Row, Space, button, column, container, mouse_area, row, scrollable, stack, text, tooltip,
};
use iced::{Alignment, Element, Length, Padding};

use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use super::home::hero_items;
use super::widgets::{avatar, row_id, tip};
use super::{Browser, Load, Message, NAV_H, Page};

/// Key of the tabs among the rows that scroll sideways.
const NAV_ROW: &str = "nav";

impl Browser {
    // ---- view --------------------------------------------------------------

    /// The navigation bar: logo, home, libraries, search, server and account.
    pub fn nav(&self) -> Element<'_, Message> {
        self.nav_bar(false)
    }

    /// The top bar over another screen (settings, downloads): solid, no
    /// tab marked.
    pub fn nav_elsewhere(&self) -> Element<'_, Message> {
        self.nav_bar(true)
    }

    fn nav_bar(&self, elsewhere: bool) -> Element<'_, Message> {
        let logo = button(
            iced::widget::svg(brand::logo_full())
                .height(Length::Fixed(lisek_ui::theme::tokens::size::NAV_LOGO_WIDE))
                .width(Length::Shrink),
        )
        .padding(0)
        .style(style::button_nav(false))
        .on_press(Message::Home);

        // Same order as the web bar: home, the libraries, then My list.
        let mut tabs = Row::new().spacing(gap::S1).align_y(Alignment::Center);
        tabs = tabs.push(nav_link(
            self.t("nav.home"),
            !elsewhere && matches!(self.page, Page::Home(_)),
            Message::Home,
        ));
        for library in self.libraries.iter().filter(|l| {
            l.is_video() || matches!(l.library_type.as_str(), "music" | "audiobooks" | "ebooks")
        }) {
            let active = !elsewhere
                && match &self.page {
                    Page::Library(state) => state.library.id == library.id,
                    Page::Music(page) => page.library_id() == library.id,
                    Page::Books(page) => page.library_id() == library.id,
                    _ => false,
                };
            tabs = tabs.push(nav_link_with(
                &library.name,
                library
                    .subtitle
                    .as_deref()
                    .filter(|_| library.subtitle_in_nav),
                active,
                Message::OpenLibrary(library.id.clone()),
            ));
        }
        if self.has_live {
            tabs = tabs.push(nav_link(
                self.t("live.title"),
                !elsewhere && matches!(self.page, Page::Live(_)),
                Message::OpenLive,
            ));
        }
        tabs = tabs.push(nav_link(
            self.t("nav.my_list"),
            !elsewhere && matches!(self.page, Page::MyList(_)),
            Message::OpenMyList,
        ));
        let list = scrollable(tabs)
            .id(row_id(NAV_ROW))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .on_scroll(|viewport| {
                let (bounds, content) = (viewport.bounds(), viewport.content_bounds());
                Message::RowScrolled(
                    NAV_ROW.to_owned(),
                    viewport.absolute_offset().x,
                    (content.width - bounds.width).max(0.0),
                    bounds.width,
                )
            })
            .width(Length::Fill);
        // Tabs that do not fit: arrows at both ends, and the wheel moves them.
        let mut tabs = row![].align_y(Alignment::Center).width(Length::Fill);
        let state = self.rows.get(NAV_ROW).copied().filter(|r| r.max > 1.0);
        let arrow = |glyph: Icon, direction: f32, on: bool| {
            button(widget::icon(
                glyph,
                20.0,
                if on {
                    color::TEXT_STRONG
                } else {
                    color::TEXT_DISABLED
                },
            ))
            .padding(gap::S1)
            .style(style::button_nav(false))
            .on_press_maybe(on.then(|| Message::RowPage(NAV_ROW.to_owned(), direction)))
        };
        tabs = tabs.push(state.map(|r| arrow(Icon::ChevronLeft, -1.0, r.x > 1.0)));
        tabs = tabs.push(mouse_area(list).on_scroll(|delta| {
            let lines = match delta {
                iced::mouse::ScrollDelta::Lines { y, .. } => y,
                iced::mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
            };
            Message::RowPage(NAV_ROW.to_owned(), -lines.clamp(-1.0, 1.0) * 0.4)
        }));
        tabs = tabs.push(state.map(|r| arrow(Icon::ChevronRight, 1.0, r.x < r.max - 1.0)));

        let picture: Element<'_, Message> = match &self.me {
            Some(me) => tooltip(
                button(avatar(&self.images, me, 36.0))
                    .padding(0)
                    .style(style::button_nav(false))
                    .on_press(Message::ToggleMenu),
                tip(self.t("nav.account_menu")),
                tooltip::Position::Bottom,
            )
            .into(),
            None => widget::icon_button(Icon::User)
                .on_press(Message::ToggleMenu)
                .into(),
        };
        let bar = row![
            logo,
            tabs,
            tooltip(
                widget::icon_button(Icon::Search).on_press(Message::OpenSearch),
                tip(self.t("search.title")),
                tooltip::Position::Bottom,
            ),
            picture,
        ]
        .spacing(gap::S4)
        .align_y(Alignment::Center)
        .padding(Padding::from([0.0, gap::S8]));
        container(bar)
            .height(Length::Fixed(NAV_H))
            .center_y(Length::Fixed(NAV_H))
            .width(Length::Fill)
            .style(style::container_navbar(
                elsewhere || self.scrolled || !self.under_nav(),
            ))
            .into()
    }

    /// The account menu over the page, while it is open: who is signed in,
    /// settings, downloads, the administrator's panel, server switch and sign
    /// out (web `UserMenu`).
    pub fn overlay(&self) -> Option<Element<'_, Message>> {
        if let Some(dialog) = &self.dialog {
            return Some(self.dialog_view(dialog));
        }
        if !self.menu_open {
            return None;
        }
        let who = self
            .me
            .as_ref()
            .map(|me| me.user.username.clone())
            .unwrap_or_default();
        let head = column![
            row![
                text(self.t("profile.menu.signed_in_as"))
                    .size(font::SM)
                    .color(color::TEXT_BODY),
                text(who)
                    .size(font::SM)
                    .font(widget::semibold())
                    .color(color::TEXT_STRONG),
            ]
            .spacing(gap::S1),
            text(self.server_name.as_str())
                .size(font::XS)
                .color(color::TEXT_MUTED),
        ]
        .spacing(2);
        let entry = |glyph: Icon, label: &str, message: Message| -> Element<'_, Message> {
            button(
                row![
                    widget::icon(glyph, 18.0, color::TEXT_MUTED),
                    text(label.to_owned()).size(font::SM),
                ]
                .spacing(gap::S3)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([gap::S2, gap::S3]))
            .style(style::button_menu_item)
            .on_press(Message::MenuPick(Box::new(message)))
            .into()
        };
        let join = self.can_share.then(|| {
            entry(
                Icon::Users,
                self.t("together.menu"),
                Message::Together(super::together::Message::AskCode),
            )
        });
        // The server's web panel, in the browser (as the games are).
        let admin = self
            .me
            .as_ref()
            .is_some_and(|me| me.user.is_admin)
            .then(|| entry(Icon::Shield, self.t("nav.admin_panel"), Message::AdminPanel));
        let entries = column![
            entry(Icon::Settings, self.t("nav.settings"), Message::About),
            entry(
                Icon::Download,
                self.t("downloads.title"),
                Message::OpenDownloads
            ),
            join,
            admin,
            entry(Icon::Tv, self.t("nav.switch_server"), Message::SwitchServer),
            entry(Icon::Logout, self.t("auth.sign_out"), Message::Logout),
        ]
        .spacing(2)
        .padding(gap::S2);
        let menu = container(
            column![
                container(head).padding(Padding::from([gap::S3, gap::S4])),
                container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
                    .style(style::container_tab_line_dim),
                entries,
            ]
            .width(Length::Fixed(288.0)),
        )
        .style(style::container_menu);
        Some(
            stack![
                mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                    .on_press(Message::CloseMenu),
                container(menu)
                    .padding(Padding::ZERO.top(NAV_H - gap::S2).right(gap::S8))
                    .align_right(Length::Fill),
            ]
            .into(),
        )
    }

    /// Whether the page starts with a full-width picture that runs under the
    /// top bar (home hero, detail backdrop).
    pub(super) fn under_nav(&self) -> bool {
        match &self.page {
            Page::Home(Load::Ready(data)) => !hero_items(&data.feed).is_empty(),
            Page::Item(state) => matches!(state.item, Load::Ready(_)),
            _ => false,
        }
    }
}

/// A tab of the top bar: white when current, with a gold underline.
fn nav_link<'a>(label: &str, active: bool, message: Message) -> Element<'a, Message> {
    nav_link_with(label, None, active, message)
}

/// A tab with the library's subtitle after its name, small and gold (web
/// `LibraryTitle` "inline", e.g. "Anime · Seriale").
fn nav_link_with<'a>(
    label: &str,
    subtitle: Option<&str>,
    active: bool,
    message: Message,
) -> Element<'a, Message> {
    let line: Element<'a, Message> = if active {
        container(Space::new().width(Length::Fill).height(Length::Fixed(2.0)))
            .style(style::container_tab_line)
            .into()
    } else {
        Space::new().height(Length::Fixed(2.0)).into()
    };
    button(
        column![
            {
                let mut name = row![
                    text(label.to_owned())
                        .size(15.0)
                        .wrapping(text::Wrapping::None)
                ]
                .spacing(6.0)
                .align_y(Alignment::End);
                if let Some(subtitle) = subtitle.filter(|s| !s.is_empty()) {
                    name = name.push(
                        text(subtitle.to_owned())
                            .size(11.0)
                            .color(style::fade_color(color::GOLD, 0.7))
                            .wrapping(text::Wrapping::None),
                    );
                }
                name
            },
            line,
        ]
        .spacing(gap::S1)
        .width(Length::Shrink),
    )
    .padding(Padding::from([gap::S2, gap::S3]).bottom(gap::S1))
    .style(style::button_tab(active))
    .on_press(message)
    .into()
}
