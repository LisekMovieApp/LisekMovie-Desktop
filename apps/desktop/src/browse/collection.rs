//! The page of a collection.

use iced::widget::{Row, column};
use iced::{Element, Padding};

use lisek_core::Collection;
use lisek_ui::theme::tokens::space as gap;
use lisek_ui::widget;

use super::{Browser, Load, Message};

impl Browser {
    // -- collection

    pub(super) fn collection_view<'a>(
        &'a self,
        load: &'a Load<Collection>,
    ) -> Element<'a, Message> {
        let collection = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(c) => c,
        };
        let mut years = String::new();
        if let Some(first) = collection.first_year {
            years = first.to_string();
            if let Some(last) = collection.last_year.filter(|l| *l != first) {
                years = format!("{first}–{last}");
            }
        }
        let header = column![
            self.back_button(),
            widget::page_title(collection.name.as_str()),
            widget::muted(format!(
                "{} {}{}",
                self.t("browse.films"),
                collection.items.len(),
                if years.is_empty() {
                    String::new()
                } else {
                    format!(" · {years}")
                }
            )),
        ]
        .spacing(gap::S2);
        let grid = Row::with_children(collection.items.iter().map(|i| self.poster_card(i)))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S4);
        self.padded(
            column![header, grid]
                .spacing(gap::S6)
                .padding(Padding::ZERO.top(gap::S6)),
        )
    }
}
