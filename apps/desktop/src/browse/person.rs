//! The page of a person.

use iced::widget::{Row, column, container, row, text};
use iced::{ContentFit, Element, Length};

use lisek_core::Person;
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::widget;

use super::widgets::{centered, person_image};
use super::{Browser, Load, Message, PAGE_MAX, POSTER_H, POSTER_W};

impl Browser {
    pub(super) fn person_view<'a>(&'a self, load: &'a Load<Person>) -> Element<'a, Message> {
        let person = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => {
                return column![self.padded(self.back_button()), self.failure(e)].into();
            }
            Load::Ready(p) => p,
        };
        let mut facts = Vec::new();
        if let Some(born) = person.birth_date.as_deref() {
            let mut line = format!("{} {born}", self.t("person.born"));
            if let Some(place) = person.birth_place.as_deref().filter(|p| !p.is_empty()) {
                line.push_str(&format!(", {place}"));
            }
            facts.push(line);
        }
        if let Some(died) = person.death_date.as_deref() {
            facts.push(format!("{} {died}", self.t("person.died")));
        }
        if let Some(age) = person.age {
            facts.push(format!("{} {age}", self.t("person.age")));
        }
        let mut info = column![
            widget::page_title(person.name.as_str()),
            text(facts.join(" · "))
                .size(font::SM)
                .color(color::TEXT_BODY),
        ]
        .spacing(gap::S3);
        if let Some(bio) = person.biography.as_deref().filter(|b| !b.is_empty()) {
            info = info.push(
                container(text(bio).size(font::SM).color(color::TEXT_SECONDARY)).max_width(760),
            );
        }
        let header = row![
            self.picture(
                &person_image(&person.id),
                POSTER_W,
                POSTER_H,
                ContentFit::Cover
            ),
            info
        ]
        .spacing(gap::S6);
        let films = Row::with_children(person.filmography.iter().map(|entry| {
            let role = entry
                .character
                .as_deref()
                .filter(|c| !c.is_empty())
                .map(|c| format!("{} {c}", self.t("person.as")))
                .unwrap_or_else(|| {
                    let roles = entry.roles.iter().map(|r| crate::names::role(self.lang, r));
                    roles.collect::<Vec<_>>().join(", ")
                });
            column![
                self.poster_card(&entry.item),
                text(role)
                    .size(font::XS)
                    .color(color::TEXT_MUTED)
                    .width(Length::Fixed(POSTER_W)),
            ]
            .into()
        }))
        .spacing(gap::S3)
        .wrap()
        .vertical_spacing(gap::S4);
        centered(
            self.page_padded(
                column![
                    self.back_button(),
                    header,
                    widget::section_title(self.t("person.filmography")),
                    films
                ]
                .spacing(gap::S6),
            ),
            PAGE_MAX,
        )
    }
}
