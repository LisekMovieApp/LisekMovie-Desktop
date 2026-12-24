//! Poster and wide cards shared by the pages.

use iced::widget::{Stack, button, column, container, image, row, sensor, stack, text};
use iced::{Alignment, ContentFit, Element, Length, Padding};

use lisek_core::{FileMark, MediaItem};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{CardBadge, card_badge, fit_line, progress_bar};
use super::{Browser, CARD_H, CARD_W, LOAD_AHEAD, Message, POSTER_H, POSTER_W};
use crate::images::{Shape, wide_key};

impl Browser {
    /// 16:9 card: the backdrop with the title over its bottom fade, a badge
    /// top left (web `MediaCard`).
    pub(super) fn wide_card<'a>(&'a self, item: &'a MediaItem) -> Element<'a, Message> {
        let mut caption = None;
        if item.is_collection() {
            caption = None;
        } else if let (Some(s), Some(e)) = (item.season, item.episode) {
            caption = Some(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        let badge = if item.is_collection() {
            Some(CardBadge::Collection(self.t("collections.badge").replace(
                "{count}",
                &item.item_count.unwrap_or(0).to_string(),
            )))
        } else {
            item.badge
                .as_deref()
                .and_then(|b| self.badge_text(b))
                .map(CardBadge::Gold)
        };
        // No backdrop, or it failed to load: the poster, cropped to 16:9.
        let backdrop = wide_key(&item.backdrop_url);
        let picture = if backdrop.is_empty() || self.images.failed(&backdrop) {
            wide_key(&item.poster_url)
        } else {
            backdrop
        };
        self.wide_tile(
            &picture,
            &item.title,
            caption,
            (badge, self.marks.of(&item.id)),
            None,
            self.open_message(item),
        )
    }

    /// The file mark of a card, top right (web `CardFlag`).
    pub(super) fn file_badge<'a>(&self, mark: FileMark, width: f32) -> Element<'a, Message> {
        container(self.file_chip(mark))
            .padding(gap::S1_5)
            .width(Length::Fixed(width))
            .align_right(Length::Fixed(width))
            .into()
    }

    /// "Niedostępne" or "Zreuploadowano".
    pub(super) fn file_chip<'a>(&self, mark: FileMark) -> Element<'a, Message> {
        let (key, tint) = match mark {
            FileMark::Missing => ("files.missing", color::WARNING),
            FileMark::Reuploaded => ("files.reuploaded", color::SUCCESS),
        };
        container(
            text(self.t(key))
                .size(font::XS)
                .font(widget::semibold())
                .color(tint),
        )
        .padding(Padding::from([2.0, gap::S1_5]))
        .style(style::container_badge_tinted(tint))
        .into()
    }

    /// The 16:9 tile of [`Self::wide_card`] and the continue-watching card.
    pub(super) fn wide_tile<'a>(
        &'a self,
        picture: &str,
        title: &str,
        caption: Option<String>,
        (badge, mark): (Option<CardBadge>, Option<FileMark>),
        progress: Option<f32>,
        message: Message,
    ) -> Element<'a, Message> {
        let mut lines = column![
            text(fit_line(title, font::SM, CARD_W - 2.0 * gap::S2))
                .size(font::SM)
                .color(color::TEXT_PRIMARY)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fixed(CARD_W - 2.0 * gap::S2))
        .clip(true);
        if let Some(caption) = caption {
            lines = lines.push(
                text(caption)
                    .size(font::XS)
                    .color(color::TEXT_BODY)
                    .wrapping(text::Wrapping::None),
            );
        }
        let bottom = gap::S2 + if progress.is_some() { 4.0 } else { 0.0 };
        let mut layers = Stack::new()
            .push(self.picture(picture, CARD_W, CARD_H, ContentFit::Cover))
            .push(
                container(
                    container(lines)
                        .padding(Padding {
                            top: gap::S6,
                            right: gap::S2,
                            bottom,
                            left: gap::S2,
                        })
                        .width(Length::Fill)
                        .style(style::container_card_scrim),
                )
                .width(Length::Fixed(CARD_W))
                .height(Length::Fixed(CARD_H))
                .align_bottom(Length::Fixed(CARD_H)),
            );
        match badge {
            Some(CardBadge::Gold(label)) => layers = layers.push(card_badge(label)),
            Some(CardBadge::Collection(label)) => {
                layers = layers.push(
                    container(
                        container(
                            row![
                                widget::icon(Icon::Stack, 13.0, color::GOLD),
                                text(label).size(font::XS).font(widget::semibold()),
                            ]
                            .spacing(gap::S1)
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([2.0, gap::S1_5]))
                        .style(style::container_badge_outline),
                    )
                    .padding(Padding::from([gap::S2, gap::S1_5])),
                );
            }
            None => {}
        }
        if let Some(mark) = mark {
            layers = layers.push(self.file_badge(mark, CARD_W));
        }
        if let Some(progress) = progress {
            layers = layers.push(
                container(progress_bar(progress, CARD_W))
                    .width(Length::Fixed(CARD_W))
                    .height(Length::Fixed(CARD_H))
                    .align_bottom(Length::Fixed(CARD_H)),
            );
        }
        button(layers)
            .padding(3)
            .style(style::button_card)
            .on_press(message)
            .into()
    }

    /// Message for clicking a card.
    pub(super) fn open_message(&self, item: &MediaItem) -> Message {
        if item.is_collection() {
            Message::OpenCollection(item.id.clone())
        } else {
            Message::OpenItem(item.id.clone())
        }
    }

    pub(super) fn picture<'a>(
        &self,
        path: &str,
        width: f32,
        height: f32,
        fit: ContentFit,
    ) -> Element<'a, Message> {
        match self.images.get(path) {
            // Images arrive cropped to their box (see `images.rs`), so `Fill`
            // neither stretches nor overflows.
            Some(picture) => image(picture.handle.clone())
                .content_fit(if fit == ContentFit::Cover {
                    ContentFit::Fill
                } else {
                    fit
                })
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .border_radius(6.0)
                .into(),
            None => {
                let placeholder = container(widget::icon(Icon::Film, 32.0, color::TEXT_DISABLED))
                    .center_x(Length::Fixed(width))
                    .center_y(Length::Fixed(height))
                    .style(style::container_placeholder);
                if path.is_empty() {
                    return placeholder.into();
                }
                // Not loaded yet: ask for it once the card is near the screen.
                // Asking again for a loading or failed one is a no-op. The sensor
                // fires once per key, so the key changes when a failed image may
                // be tried again.
                let shape = if width < height {
                    Shape::Poster
                } else {
                    Shape::Wide
                };
                let wanted = path.to_owned();
                sensor(placeholder)
                    .key((wanted.clone(), self.images.retry_due(path)))
                    .anticipate(LOAD_AHEAD)
                    .on_show(move |_| Message::ImageWanted(wanted.clone(), shape))
                    .into()
            }
        }
    }

    pub(super) fn poster_card<'a>(&'a self, item: &'a MediaItem) -> Element<'a, Message> {
        self.poster_card_sized(item, POSTER_W, POSTER_H)
    }

    pub(super) fn poster_card_sized<'a>(
        &'a self,
        item: &'a MediaItem,
        width: f32,
        height: f32,
    ) -> Element<'a, Message> {
        let mut poster: Vec<Element<'a, Message>> =
            vec![self.picture(&item.poster_url, width, height, ContentFit::Cover)];
        if let Some(badge) = item.badge.as_deref().and_then(|b| self.badge_text(b)) {
            poster.push(
                container(
                    container(text(badge).size(font::XS))
                        .padding(Padding::from([2.0, gap::S1_5]))
                        .style(style::container_badge),
                )
                .padding(gap::S1_5)
                .into(),
            );
        }
        if let Some(mark) = self.marks.of(&item.id) {
            poster.push(self.file_badge(mark, width));
        }
        let mut caption = column![
            text(fit_line(&item.title, font::SM, width))
                .size(font::SM)
                .color(color::TEXT_PRIMARY)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fixed(width))
        .clip(true);
        if let Some(sub) = self.card_subtitle(item) {
            caption = caption.push(text(sub).size(font::XS).color(color::TEXT_MUTED));
        }
        button(column![stack(poster), caption].spacing(gap::S1_5))
            .padding(4)
            .style(style::button_card)
            .on_press(self.open_message(item))
            .into()
    }

    pub(super) fn badge_text(&self, badge: &str) -> Option<String> {
        let key = match badge {
            "new_series" => "home.badge_new_series",
            "new_season" => "home.badge_new_season",
            "new_episodes" => "home.badge_new_episodes",
            "new_movie" | "new" => "home.badge_new_movie",
            _ => return None,
        };
        Some(self.t(key).to_owned())
    }

    fn card_subtitle(&self, item: &MediaItem) -> Option<String> {
        if item.is_collection() {
            return item
                .item_count
                .map(|n| format!("{} {n}", self.t("browse.films")));
        }
        if let (Some(s), Some(e)) = (item.season, item.episode) {
            return Some(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        item.year.map(|y| y.to_string())
    }
}
