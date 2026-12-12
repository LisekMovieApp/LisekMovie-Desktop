//! A library page: rows, grid, sorting, paging and the letter rail.

use iced::widget::{Column, Row, button, column, container, pick_list, row, text, tooltip};
use iced::{Alignment, Element, Length, Padding};

use lisek_core::{LibraryPage, LibrarySort};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{centered, tip_owned};
use super::{Browser, LibraryState, Load, Message, PAGE_MAX, POSTER_H, POSTER_W, SortChoice};

impl Browser {
    // -- library

    pub(super) fn library_view<'a>(&'a self, state: &'a LibraryState) -> Element<'a, Message> {
        let name = state.library.name.as_str();
        let mut page = Column::new()
            .spacing(gap::S8)
            .padding(Padding::ZERO.top(gap::S6));
        let mut title = column![widget::page_title(name)].spacing(gap::S1);
        if let Some(sub) = state.library.subtitle.as_deref() {
            title = title.push(widget::muted(sub));
        }
        page = page.push(centered(self.padded(title), PAGE_MAX));

        // The rows only make sense on the unfiltered first page.
        let plain = state.query.page <= 1 && state.query.letter.is_none();
        if plain && let Some(rows) = state.rows.ready() {
            for (key, items) in [
                ("library.row_recently_added", &rows.recent),
                ("library.row_recommended", &rows.recommended),
                ("library.row_popular", &rows.popular),
            ] {
                if !items.is_empty() {
                    page = page.push(self.wide_row(self.t(key).replace("{name}", name), items));
                }
            }
        }

        let mut all = Column::new().spacing(gap::S4);
        all = all.push(widget::section_title(
            self.t("library.all_items_title").replace("{name}", name),
        ));
        let (card_w, card_h) = if self.compact {
            (120.0, 180.0)
        } else {
            (POSTER_W, POSTER_H)
        };
        let grid: Element<'a, Message> = match &state.page {
            Load::Loading => self.loading(),
            Load::Failed(e) => self.failure(e),
            Load::Ready(result) if result.items.is_empty() => {
                widget::muted(self.t("library.empty")).into()
            }
            Load::Ready(result) => {
                all = all.push(self.library_toolbar(state, result));
                column![
                    Row::with_children(
                        result
                            .items
                            .iter()
                            .map(|i| self.poster_card_sized(i, card_w, card_h))
                    )
                    .spacing(gap::S2)
                    .wrap()
                    .vertical_spacing(gap::S4),
                    container(self.pager(result)).center_x(Length::Fill),
                ]
                .spacing(gap::S6)
                .into()
            }
        };
        all = all.push(
            row![container(grid).width(Length::Fill), self.letter_rail(state)].spacing(gap::S4),
        );
        page = page.push(self.padded(all));
        page.into()
    }

    /// Above the grid (web `LibraryAllSection`): range with arrows, sort
    /// list and view density.
    fn library_toolbar<'a>(
        &'a self,
        state: &'a LibraryState,
        page: &LibraryPage,
    ) -> Element<'a, Message> {
        let sorts: Vec<SortChoice> = [
            (LibrarySort::TitleAsc, "library.sort_title_asc"),
            (LibrarySort::TitleDesc, "library.sort_title_desc"),
            (LibrarySort::Recent, "library.sort_recent"),
        ]
        .into_iter()
        .map(|(sort, key)| SortChoice {
            sort,
            label: self.t(key).to_owned(),
        })
        .collect();
        let selected = sorts.iter().find(|c| c.sort == state.query.sort).cloned();
        let density = |compact: bool, key| {
            button(text(self.t(key)).size(font::SM))
                .padding(Padding::from([6.0, gap::S2]))
                .style(style::button_chip(self.compact == compact))
                .on_press(Message::Density(compact))
        };
        row![
            self.pager_arrows(page),
            tooltip(
                pick_list(sorts, selected, Message::SortPicked)
                    .text_size(font::SM)
                    .padding(Padding::from([6.0, gap::S2]))
                    .style(style::pick_list),
                tip_owned(self.t("library.sort_label").to_owned()),
                tooltip::Position::Bottom,
            ),
            row![
                density(false, "library.view_comfortable"),
                density(true, "library.view_compact"),
            ]
            .spacing(gap::S1),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(gap::S2)
        .into()
    }

    /// "1–60 of 240" with previous and next arrows.
    fn pager_arrows<'a>(&self, page: &LibraryPage) -> Element<'a, Message> {
        let size = u64::from(page.page_size.max(1));
        let from = (u64::from(page.page.max(1)) - 1) * size + 1;
        let to = (from + page.items.len() as u64).saturating_sub(1);
        let range = self
            .t("library.showing_range")
            .replace("{from}", &from.to_string())
            .replace("{to}", &to.to_string())
            .replace("{total}", &page.total.to_string());
        let current = page.page.max(1);
        let arrow = |glyph, key, target: Option<Message>| {
            tooltip(
                button(
                    container(widget::icon(glyph, 16.0, color::TEXT_STRONG))
                        .center(Length::Fixed(32.0)),
                )
                .padding(0)
                .style(style::button_secondary)
                .on_press_maybe(target),
                tip_owned(self.t(key).to_owned()),
                tooltip::Position::Bottom,
            )
        };
        row![
            text(range).size(font::SM).color(color::TEXT_MUTED),
            row![
                arrow(
                    Icon::ChevronLeft,
                    "library.prev",
                    (current > 1).then_some(Message::PageTo(current - 1))
                ),
                arrow(
                    Icon::ChevronRight,
                    "library.next",
                    page.has_more().then_some(Message::PageTo(current + 1))
                ),
            ]
            .spacing(gap::S1),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .into()
    }

    /// The bottom pager: arrows around "1–60 of 240".
    fn pager<'a>(&self, page: &LibraryPage) -> Element<'a, Message> {
        self.pager_arrows(page)
    }

    /// `#` and A–Z down the grid's right edge (web `AlphaPicker`, vertical).
    /// Letters without titles are dimmed; the picked one filters the grid,
    /// a second click shows everything again.
    fn letter_rail<'a>(&self, state: &LibraryState) -> Element<'a, Message> {
        let active = state.query.letter.as_deref();
        let mut rail = Column::new().spacing(1).align_x(Alignment::Center);
        for letter in std::iter::once('#').chain('A'..='Z') {
            let key = letter.to_string();
            let available = state.letters.iter().any(|l| l.letter == key);
            let on = active == Some(key.as_str());
            let tone = if on {
                color::BASE
            } else if available {
                color::TEXT_BODY
            } else {
                color::TEXT_DISABLED
            };
            let target = if on {
                Message::Letter(None)
            } else {
                Message::Letter(Some(key.clone()))
            };
            rail = rail.push(
                button(
                    container(
                        text(key)
                            .size(font::XS)
                            .font(widget::semibold())
                            .color(tone),
                    )
                    .center(Length::Fixed(22.0)),
                )
                .padding(0)
                .style(style::button_letter(on))
                .on_press_maybe(available.then_some(target)),
            );
        }
        container(rail).padding(Padding::ZERO.top(44.0)).into()
    }
}
