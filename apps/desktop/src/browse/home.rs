//! The home page: hero banner and rows.

use iced::widget::{
    Column, Row, Space, Stack, button, column, container, image, row, text, tooltip,
};
use iced::{Alignment, ContentFit, Element, Length, Padding};

use lisek_core::{FileMark, HomeFeed, MediaItem, WatchState};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{bold, card_badge, clip_text, continue_image, fit_box, hero_button, tip};
use super::{
    Browser, HERO_ITEMS, HERO_OVERLAP, HomeData, Load, Message, TOP_H, TOP_NUMERAL, TOP_W,
};
use crate::images::{Shape, wide_key};

impl Browser {
    // -- home

    pub(super) fn home_view<'a>(&'a self, load: &'a Load<HomeData>) -> Element<'a, Message> {
        let data = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(data) => data,
        };
        let feed = &data.feed;
        let empty = feed.hero.is_none()
            && feed.top10.is_empty()
            && feed.recently_added.is_empty()
            && data.continue_watching.is_empty()
            && data.continue_listening.is_empty()
            && data.continue_reading.is_empty();
        if empty {
            return container(
                column![
                    widget::icon(Icon::Film, 48.0, color::GOLD),
                    text(self.t("home.empty_title"))
                        .size(font::LG)
                        .font(widget::semibold()),
                ]
                .spacing(gap::S3)
                .align_x(Alignment::Center),
            )
            .padding(gap::S12)
            .center_x(Length::Fill)
            .into();
        }
        let mut rows = Column::new().spacing(gap::S8);
        if !data.continue_watching.is_empty() {
            rows = rows.push(
                self.section(
                    self.t("home.row_continue"),
                    self.carousel(
                        "continue",
                        data.continue_watching
                            .iter()
                            .map(|entry| self.continue_card(entry)),
                    ),
                ),
            );
        }
        if !data.continue_listening.is_empty() {
            rows = rows.push(self.section(
                self.t("home.row_continue_listening"),
                self.carousel(
                    "listening",
                    data.continue_listening.iter().map(|b| {
                        crate::books::book_card(
                            &self.images,
                            b.cover_url(),
                            Shape::Square,
                            &b.title,
                            b.author.clone().unwrap_or_default(),
                            b.fraction(),
                            Message::OpenAudiobook(b.library_id.clone(), b.id.clone()),
                        )
                    }),
                ),
            ));
        }
        if !data.continue_reading.is_empty() {
            rows = rows.push(self.section(
                self.t("home.row_continue_reading"),
                self.carousel(
                    "reading",
                    data.continue_reading.iter().map(|b| {
                        crate::books::book_card(
                            &self.images,
                            b.cover_url(),
                            Shape::Poster,
                            &b.title,
                            b.author.clone().unwrap_or_default(),
                            b.progress(),
                            Message::OpenEbook(b.library_id.clone(), b.id.clone()),
                        )
                    }),
                ),
            ));
        }
        // Same order as the web home page.
        if !feed.recently_added.is_empty() {
            rows = rows.push(self.wide_row(
                self.t("home.row_recently_added").to_owned(),
                &feed.recently_added,
            ));
        }
        if !feed.top10.is_empty() {
            rows = rows.push(self.top10_row(&feed.top10));
        }
        for (key, items) in [
            ("home.row_recommended", &feed.recommended),
            ("home.row_popular", &feed.popular),
        ] {
            if !items.is_empty() {
                rows = rows.push(self.wide_row(self.t(key).to_owned(), items));
            }
        }
        let slides = hero_items(feed);
        if slides.is_empty() {
            return rows.into();
        }
        // The rows reach up into the hero's bottom fade, as on the web.
        Stack::new()
            .push(
                column![
                    Space::new().height(Length::Fixed(self.hero_height() - HERO_OVERLAP)),
                    rows
                ]
                .width(Length::Fill),
            )
            .push_under(self.hero(&slides))
            .into()
    }

    fn hero<'a>(&'a self, slides: &[&'a MediaItem]) -> Element<'a, Message> {
        let index = self.hero_index.min(slides.len() - 1);
        let item = slides[index];
        let height = self.hero_height();
        // Everything above the rows, under the top bar's logo line.
        let narrow = self.width < 820.0;
        let side = if narrow { gap::S8 } else { gap::S12 };
        let lift = (height * 0.30).round();
        let title_h = if height < 520.0 { 96.0 } else { 144.0 };
        let text_w = (self.width - 2.0 * side).clamp(200.0, 576.0);
        let dots_h = if narrow { 44.0 } else { 0.0 };
        let lines = ((height - lift - 36.0 - title_h - 126.0 - dots_h) / 27.2).floor();
        let overview_chars = ((lines.max(0.0) * text_w / 8.5) as usize).min(204);
        let title: Element<'a, Message> = match self.images.get(&item.logo_url) {
            Some(picture) => {
                let (w, h) = fit_box(picture.width, picture.height, text_w.min(489.6), title_h);
                image(picture.handle.clone())
                    .content_fit(ContentFit::Fill)
                    .width(Length::Fixed(w))
                    .height(Length::Fixed(h))
                    .into()
            }
            None => text(item.title.as_str())
                .size(if title_h < 100.0 {
                    font::XL4
                } else {
                    font::XL6
                })
                .font(bold())
                .line_height(1.05)
                .color(color::TEXT_STRONG)
                .into(),
        };
        let kind = self.t(if item.is_series() {
            "home.type_series"
        } else {
            "home.type_movie"
        });
        let subtitle = match item.year.filter(|_| !item.is_series()) {
            Some(year) => format!("{year} · {kind}"),
            None => kind.to_owned(),
        };
        let mut info = column![
            container(title)
                .height(Length::Fixed(title_h))
                .align_bottom(Length::Fixed(title_h)),
            text(subtitle).size(font::BASE).color(color::TEXT_SECONDARY),
        ]
        .spacing(gap::S4);
        if let Some(overview) = item
            .overview
            .as_deref()
            .filter(|o| !o.is_empty() && overview_chars > 0)
        {
            info = info.push(
                container(
                    text(clip_text(overview, overview_chars))
                        .size(17.0)
                        .line_height(1.6)
                        .color(color::TEXT_PRIMARY),
                )
                .max_width(576),
            );
        }
        let play_message = if item.is_series() || item.is_collection() {
            self.open_message(item)
        } else {
            Message::Play(crate::watch::PlayRequest {
                item_id: item.id.clone(),
                title: item.title.clone(),
                subheading: item.year.map(|y| y.to_string()),
                ..Default::default()
            })
        };
        let mut actions = Row::new().spacing(gap::S3);
        let button_padding = Padding::from([14.0, if narrow { gap::S4 } else { gap::S8 }]);
        // A film without its file: only its page, which says why.
        if self.marks.of(&item.id) != Some(FileMark::Missing) {
            actions = actions.push(
                hero_button(
                    Icon::Play,
                    self.t("home.play"),
                    style::button_primary,
                    color::TEXT_ON_GOLD,
                )
                .padding(button_padding)
                .on_press(play_message),
            );
        }
        info = info.push(
            actions.push(
                hero_button(
                    Icon::Info,
                    self.t("home.more_info"),
                    style::button_glass,
                    color::TEXT_STRONG,
                )
                .padding(button_padding)
                .on_press(self.open_message(item)),
            ),
        );
        let mut layers = Stack::new()
            .push(self.cover_backdrop(&item.backdrop_url, height, 1.0))
            .push(
                container(
                    Space::new()
                        .width(Length::Fill)
                        .height(Length::Fixed(144.0)),
                )
                .style(style::container_top_scrim),
            )
            .push(
                row![
                    container(Space::new().width(Length::Fill).height(Length::Fill))
                        .width(Length::FillPortion(2))
                        .style(style::container_left_scrim),
                    Space::new().width(Length::FillPortion(1)),
                ]
                .height(Length::Fill),
            )
            .push(
                container(
                    container(Space::new().width(Length::Fill).height(Length::Fill))
                        .style(style::container_bottom_scrim),
                )
                .height(Length::Fill)
                .padding(Padding::ZERO.top((height / 2.0).round())),
            )
            .push(
                container(container(info).max_width(576))
                    .padding(Padding::from([0.0, side]).bottom(lift + dots_h))
                    .height(Length::Fill)
                    .align_bottom(Length::Fill),
            );
        if slides.len() > 1 {
            let mut dots = Row::new()
                .spacing(gap::S2)
                .align_y(Alignment::Center)
                .push(tooltip(
                    button(
                        container(widget::icon(
                            if self.hero_paused {
                                Icon::Play
                            } else {
                                Icon::Pause
                            },
                            14.0,
                            color::TEXT_STRONG,
                        ))
                        .center(Length::Fixed(32.0)),
                    )
                    .padding(0)
                    .style(style::button_round(false, false))
                    .on_press(Message::HeroPause),
                    tip(self.t(if self.hero_paused {
                        "home.hero_resume"
                    } else {
                        "home.hero_pause"
                    })),
                    tooltip::Position::Top,
                ));
            for (i, _) in slides.iter().enumerate() {
                let current = i == index;
                dots = dots.push(
                    button(Space::new())
                        .width(Length::Fixed(if current { 32.0 } else { 12.0 }))
                        .height(Length::Fixed(6.0))
                        .padding(0)
                        .style(style::button_dot(current))
                        .on_press(Message::HeroShow(i)),
                );
            }
            let dots = container(dots)
                .padding(Padding::from([0.0, side]).bottom(if narrow {
                    lift
                } else {
                    lift + gap::S3
                }))
                .align_bottom(Length::Fill);
            // A narrow window: under the buttons instead of beside the text.
            layers = layers.push(if narrow {
                dots.align_left(Length::Fill)
            } else {
                dots.align_right(Length::Fill)
            });
        }
        container(layers)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .clip(true)
            .into()
    }

    pub(super) fn section<'a>(
        &self,
        title: impl Into<String>,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        column![
            self.padded(widget::section_title(title.into())),
            container(content).padding(Padding::from([0.0, gap::S8 - 4.0])),
        ]
        .spacing(gap::S3)
        .into()
    }

    pub(super) fn poster_row<'a>(
        &'a self,
        title: String,
        items: &'a [MediaItem],
    ) -> Element<'a, Message> {
        let row = self.carousel(&title, items.iter().map(|item| self.poster_card(item)));
        self.section(title, row)
    }

    /// A row of 16:9 cards (web `MediaRow`).
    pub(super) fn wide_row<'a>(
        &'a self,
        title: String,
        items: &'a [MediaItem],
    ) -> Element<'a, Message> {
        let row = self.carousel(&title, items.iter().map(|item| self.wide_card(item)));
        self.section(title, row)
    }

    /// Top 10: posters with large outlined gold numerals behind their left
    /// edge (web `Top10Row`).
    fn top10_row<'a>(&'a self, items: &'a [MediaItem]) -> Element<'a, Message> {
        self.section(
            self.t("home.row_top10"),
            self.carousel(
                "top10",
                items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| self.top10_card(i + 1, item)),
            ),
        )
    }

    fn top10_card<'a>(&'a self, rank: usize, item: &'a MediaItem) -> Element<'a, Message> {
        let mut poster =
            Stack::new().push(self.picture(&item.poster_url, TOP_W, TOP_H, ContentFit::Cover));
        if let Some(badge) = item.badge.as_deref().and_then(|b| self.badge_text(b)) {
            poster = poster.push(card_badge(badge));
        }
        if let Some(mark) = self.marks.of(&item.id) {
            poster = poster.push(self.file_badge(mark, TOP_W));
        }
        let poster = button(poster)
            .padding(3)
            .style(style::button_card)
            .on_press(self.open_message(item));
        // The numeral runs under the poster's left edge (web `-mr-7`).
        let numeral_w = if rank >= 10 { 150.0 } else { 86.0 };
        Stack::new()
            .push(row![
                Space::new().width(Length::Fixed(numeral_w - 28.0)),
                poster
            ])
            .push_under(
                container(outlined_numeral(rank))
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .into()
    }

    fn continue_card<'a>(&'a self, entry: &'a WatchState) -> Element<'a, Message> {
        let mut sub = Vec::new();
        if let (Some(s), Some(e)) = (entry.season, entry.episode) {
            sub.push(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        if let Some(duration) = entry.duration_seconds {
            let left = super::widgets::minutes_left(duration, entry.position_seconds);
            sub.push(
                self.t("home.minutes_left")
                    .replace("{minutes}", &left.to_string()),
            );
        }
        let caption = (!sub.is_empty()).then(|| sub.join(" · "));
        let mark = self.marks.of(&entry.id);
        let message = if mark == Some(FileMark::Missing) {
            Message::OpenItem(entry.id.clone())
        } else {
            Message::Play(crate::watch::PlayRequest {
                item_id: entry.id.clone(),
                title: entry.title.clone(),
                subheading: entry
                    .season
                    .zip(entry.episode)
                    .map(|(season, episode)| format!("S{season}:E{episode}")),
                ..Default::default()
            })
        };
        self.wide_tile(
            &wide_key(&continue_image(entry)),
            &entry.title,
            caption,
            (None, mark),
            Some(entry.progress().unwrap_or(0.0)),
            message,
        )
    }
}

/// The home hero's slides: the feed's hero, then distinct recommended,
/// popular and recent items, five at most (web `+page.svelte`).
pub(super) fn hero_items(feed: &HomeFeed) -> Vec<&MediaItem> {
    let mut picked: Vec<&MediaItem> = Vec::new();
    let candidates = feed
        .hero
        .iter()
        .chain(&feed.recommended)
        .chain(&feed.popular)
        .chain(&feed.recently_added);
    for item in candidates {
        if picked.len() >= HERO_ITEMS {
            break;
        }
        if !picked.iter().any(|p| p.id == item.id) {
            picked.push(item);
        }
    }
    picked
}

/// A rank numeral with a 3 px gold outline and a black fill. Iced draws no
/// text stroke, so the gold copies are drawn shifted around the black one.
fn outlined_numeral<'a>(rank: usize) -> Element<'a, Message> {
    const STROKE: f32 = 3.0;
    let glyph = |tint: iced::Color| {
        text(rank.to_string())
            .size(TOP_NUMERAL)
            .font(iced::Font {
                weight: iced::font::Weight::Black,
                ..iced::Font::DEFAULT
            })
            .line_height(1.0)
            .color(tint)
    };
    let mut layers = Stack::new();
    let steps = 16;
    for step in 0..steps {
        let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
        let (dx, dy) = (angle.cos() * STROKE, angle.sin() * STROKE);
        layers = layers.push(container(glyph(color::GOLD)).padding(Padding {
            top: STROKE + dy,
            left: STROKE + dx,
            right: STROKE - dx,
            bottom: STROKE - dy,
        }));
    }
    layers
        .push(container(glyph(color::BASE)).padding(STROKE))
        .into()
}
