//! The "My list" page.

use iced::widget::{Row, Stack, button, column, text};
use iced::{ContentFit, Element, Length};

use lisek_core::WatchState;
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{style, widget};

use super::{Browser, Load, Message, POSTER_H, POSTER_W};

impl Browser {
    // -- my list and people

    pub(super) fn my_list_view<'a>(
        &'a self,
        load: &'a Load<Vec<WatchState>>,
    ) -> Element<'a, Message> {
        let list = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(list) => list,
        };
        let mut page = column![widget::page_title(self.t("my_list.title"))].spacing(gap::S6);
        if list.is_empty() {
            page = page.push(widget::muted(self.t("my_list.empty")));
        } else {
            let cards = Row::with_children(list.iter().map(|entry| {
                let poster = format!("/api/media/{}/poster", entry.id);
                let mut caption = column![
                    text(entry.title.as_str())
                        .size(font::SM)
                        .color(color::TEXT_PRIMARY)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(2)
                .width(Length::Fixed(POSTER_W))
                .clip(true);
                if entry.watched {
                    caption = caption.push(
                        text(self.t("browse.watched"))
                            .size(font::XS)
                            .color(color::TEXT_MUTED),
                    );
                }
                let mut art =
                    Stack::new().push(self.picture(&poster, POSTER_W, POSTER_H, ContentFit::Cover));
                if let Some(mark) = self.marks.of(&entry.id) {
                    art = art.push(self.file_badge(mark, POSTER_W));
                }
                button(column![art, caption].spacing(gap::S1_5))
                    .padding(4)
                    .style(style::button_card)
                    .on_press(Message::OpenItem(entry.id.clone()))
                    .into()
            }))
            .spacing(gap::S3)
            .wrap()
            .vertical_spacing(gap::S4);
            page = page.push(cards);
        }
        self.page_padded(page)
    }
}
