//! The page frame: which page to show, padding, loading and failure states.

use iced::widget::{Space, button, column, container, image, row, text};
use iced::{Alignment, ContentFit, Element, Length, Padding};

use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{centered, error_box};
use super::{Browser, Message, NAV_H, PAGE_MAX, PAGE_SCROLL, Page};

impl Browser {
    /// The current page.
    pub fn view(&self) -> Element<'_, Message> {
        let body = match &self.page {
            Page::Home(load) => self.home_view(load),
            Page::Library(state) => self.library_view(state),
            Page::Item(state) => self.item_view(state),
            Page::Collection(_, load) => self.collection_view(load),
            Page::Search(state) => self.search_view(state),
            Page::MyList(load) => self.my_list_view(load),
            Page::Live(state) => self.live_view(state),
            Page::Person(_, load) => self.person_view(load),
            Page::Music(page) => {
                self.page_padded(page.view(self.lang, &self.images).map(Message::Music))
            }
            Page::Books(page) => centered(
                self.page_padded(page.view(&self.images).map(Message::Books)),
                PAGE_MAX,
            ),
        };
        let mut page = column![];
        if !self.under_nav() {
            page = page.push(Space::new().height(Length::Fixed(NAV_H)));
        }
        if let Some(notice) = &self.notice {
            page = page.push(
                container(error_box(notice.clone())).padding(Padding::from([gap::S2, gap::S8])),
            );
        }
        page = page.push(body);
        widget::vertical_scroll(page.padding(Padding::ZERO.bottom(gap::S12)))
            .id(PAGE_SCROLL)
            .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
            .height(Length::Fill)
            .into()
    }

    /// A page of its own (not under a hero): side and top padding.
    pub(super) fn page_padded<'a>(
        &self,
        inner: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        container(inner)
            .padding(Padding::from([0.0, gap::S8]).top(gap::S6))
            .width(Length::Fill)
            .into()
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        if self.width != width {
            // Rows that still do not fit report their new size.
            self.rows.clear();
        }
        self.width = width;
        self.height = height;
    }

    pub(super) fn padded<'a>(
        &self,
        inner: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        container(inner)
            .padding(Padding::from([0.0, gap::S8]))
            .width(Length::Fill)
            .into()
    }

    pub(super) fn loading<'a>(&self) -> Element<'a, Message> {
        container(widget::muted(self.t("common.loading")))
            .padding(gap::S12)
            .center_x(Length::Fill)
            .into()
    }

    pub(super) fn failure<'a>(&self, message: &str) -> Element<'a, Message> {
        let mut body = column![text(message.to_owned()).size(font::SM).color(color::ERROR)];
        if self.auto_retry {
            body = body.push(widget::muted(self.t("error.auto_retry")));
        }
        container(
            body.push(widget::secondary_button(self.t("common.retry")).on_press(Message::Retry))
                .spacing(gap::S3)
                .align_x(Alignment::Center),
        )
        .padding(gap::S12)
        .center_x(Length::Fill)
        .into()
    }

    pub(super) fn back_button(&self) -> Element<'_, Message> {
        button(
            row![
                widget::icon(Icon::Back, 18.0, color::TEXT_BODY),
                text(self.t("common.back")).size(font::SM),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([gap::S1, gap::S2]))
        .style(style::button_nav(false))
        .on_press(Message::Back)
        .into()
    }

    /// A backdrop filling `height` and the page width, cropped, at the
    /// given opacity; a dark surface until it loads.
    pub(super) fn cover_backdrop<'a>(
        &'a self,
        path: &str,
        height: f32,
        opacity: f32,
    ) -> Element<'a, Message> {
        match self.images.get(path) {
            Some(picture) => container(
                image(picture.handle.clone())
                    .content_fit(ContentFit::Cover)
                    .opacity(opacity)
                    .width(Length::Fill)
                    .height(Length::Fixed(height)),
            )
            .clip(true)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .into(),
            None => container(
                Space::new()
                    .width(Length::Fill)
                    .height(Length::Fixed(height)),
            )
            .style(style::container_placeholder)
            .into(),
        }
    }

    /// Home hero height: 78 % of the window, 460 to 900 px (web `HeroBanner`).
    pub(super) fn hero_height(&self) -> f32 {
        // Whole pixels: a fractional edge leaves a thin bright seam
        // between the backdrop and the page below it.
        (self.height * 0.78).clamp(460.0, 900.0).round()
    }
}
