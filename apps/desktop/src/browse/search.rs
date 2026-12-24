//! The search page.

use iced::widget::{Column, Row, button, column, text, text_input};
use iced::{ContentFit, Element, Length, Padding};

use lisek_core::SearchResults;
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{style, widget};

use super::{Browser, Load, Message, SEARCH_INPUT, SearchState, WIDE_H, WIDE_W};

impl Browser {
    // -- search

    pub(super) fn search_view<'a>(&'a self, state: &'a SearchState) -> Element<'a, Message> {
        let input = text_input(self.t("search.placeholder"), &state.query)
            .id(SEARCH_INPUT)
            .on_input(Message::SearchInput)
            .on_submit(Message::SearchFire(state.seq))
            .padding(Padding::from([gap::S3, gap::S4]))
            .size(font::LG)
            .style(style::input);
        let mut page = column![widget::page_title(self.t("search.title")), input].spacing(gap::S4);
        page = page.push(match &state.results {
            None => widget::muted(self.t("search.hint")).into(),
            Some(Load::Loading) => widget::muted(self.t("search.searching")).into(),
            Some(Load::Failed(e)) => self.failure(e),
            Some(Load::Ready(results)) if results.is_empty() => widget::muted(
                self.t("search.nothing")
                    .replace("{query}", state.query.trim()),
            )
            .into(),
            Some(Load::Ready(results)) => self.search_results(results),
        });
        self.padded(page.padding(Padding::ZERO.top(gap::S6)))
    }

    fn search_results<'a>(&'a self, results: &'a SearchResults) -> Element<'a, Message> {
        let mut out = Column::new().spacing(gap::S6);
        for (key, items) in [
            ("search.movies", &results.movies),
            ("search.series", &results.series),
            ("search.collections", &results.collections),
        ] {
            if !items.is_empty() {
                out = out.push(
                    column![
                        widget::section_title(self.t(key)),
                        Row::with_children(items.iter().map(|i| self.poster_card(i)))
                            .spacing(gap::S2)
                            .wrap()
                            .vertical_spacing(gap::S4),
                    ]
                    .spacing(gap::S3),
                );
            }
        }
        if !results.episodes.is_empty() {
            let cards = Row::with_children(results.episodes.iter().map(|hit| {
                let label = format!(
                    "{} · {}",
                    hit.series_title,
                    self.t("home.episode_short")
                        .replace("{season}", &hit.season.to_string())
                        .replace("{episode}", &hit.episode.to_string())
                );
                button(
                    column![
                        self.picture(&hit.thumb_url, WIDE_W, WIDE_H, ContentFit::Cover),
                        text(hit.title.as_str()).size(font::SM),
                        text(label).size(font::XS).color(color::TEXT_MUTED),
                    ]
                    .spacing(gap::S1)
                    .width(Length::Fixed(WIDE_W)),
                )
                .padding(4)
                .style(style::button_card)
                .on_press(Message::OpenItem(hit.id.clone()))
                .into()
            }))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S4);
            out = out.push(
                column![widget::section_title(self.t("search.episodes")), cards].spacing(gap::S3),
            );
        }
        if !results.people.is_empty() {
            let people = Row::with_children(results.people.iter().map(|p| {
                button(
                    column![
                        text(p.name.as_str()).size(font::SM),
                        text(
                            p.character
                                .clone()
                                .unwrap_or_else(|| crate::names::role(self.lang, &p.role)),
                        )
                        .size(font::XS)
                        .color(color::TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fixed(150.0)),
                )
                .padding(gap::S2)
                .style(style::button_card)
                .on_press_maybe(
                    (!p.person_id.is_empty()).then(|| Message::OpenPerson(p.person_id.clone())),
                )
                .into()
            }))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S2);
            out = out.push(
                column![widget::section_title(self.t("search.people")), people].spacing(gap::S3),
            );
        }
        out.into()
    }
}
