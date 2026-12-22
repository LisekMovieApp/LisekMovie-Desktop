//! Small widgets and text helpers of the pages.

use iced::widget::{
    Row, Space, button, container, image, operation, row, scrollable, text, tooltip,
};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{ApiError, Episode, Me, MediaItem, WatchState};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::{Message, PAGE_SCROLL};
use crate::i18n::Lang;
use crate::images::Images;

/// Badge in the top left corner of a card.
pub(super) enum CardBadge {
    /// "Nowy serial": gold fill.
    Gold(String),
    /// "Kolekcja · 2": dark, gold text and a box icon.
    Collection(String),
}

pub(super) fn to_top() -> Task<Message> {
    operation::snap_to(PAGE_SCROLL, operation::RelativeOffset::START)
}

/// Image for a "Continue watching" card: use the same backdrop as web entryAsItem.
pub(super) fn continue_image(entry: &WatchState) -> String {
    format!("/api/media/{}/backdrop", entry.id)
}

pub(super) fn minutes_left(duration: f64, position: f64) -> i64 {
    ((duration - position) / 60.0).round().max(1.0) as i64
}

/// Centres a block in a column of at most `max` pixels (web
/// `mx-auto max-w-*`).
pub(super) fn centered<'a>(
    inner: impl Into<Element<'a, Message>>,
    max: f32,
) -> Element<'a, Message> {
    container(container(inner).max_width(max))
        .center_x(Length::Fill)
        .into()
}

/// Id of the scrollable of the row of cards with this key.
pub(super) fn row_id(key: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("row:{key}"))
}

/// Width of a row's `<` / `>` strip (web Carousel `md:w-14`).
const ARROW_STRIP: f32 = 56.0;

impl super::Browser {
    /// A horizontal row of cards with `<` / `>` buttons at its edges instead
    /// of a scrollbar (web `Carousel`). The arrows show while the pointer is
    /// over the row, each only when there is more to see on its side, and
    /// move the row by 90 % of its width. `key` names the row on its page.
    pub(super) fn carousel<'a>(
        &self,
        key: &str,
        cards: impl Iterator<Item = Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let owned = key.to_owned();
        let list = scrollable(Row::with_children(cards).spacing(gap::S2))
            .id(row_id(key))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .on_scroll(move |viewport| {
                let (bounds, content) = (viewport.bounds(), viewport.content_bounds());
                Message::RowScrolled(
                    owned.clone(),
                    viewport.absolute_offset().x,
                    (content.width - bounds.width).max(0.0),
                    bounds.width,
                )
            })
            .width(Length::Fill);
        // A row that fits its window never reports a size.
        let state = self.rows.get(key).copied();
        let more_left = state.is_some_and(|row| row.x > 1.0);
        let more_right = state.is_some_and(|row| row.x < row.max - 1.0);
        let arrows = row![
            arrow(key, -1.0, more_left),
            Space::new().width(Length::Fill),
            arrow(key, 1.0, more_right),
        ]
        .height(Length::Fill);
        iced::widget::hover(list, arrows)
    }
}

/// One edge arrow of a carousel, or an empty strip the pointer passes through.
fn arrow<'a>(key: &str, direction: f32, shown: bool) -> Element<'a, Message> {
    if !shown {
        return Space::new()
            .width(Length::Fixed(ARROW_STRIP))
            .height(Length::Fill)
            .into();
    }
    let glyph = if direction < 0.0 {
        Icon::ChevronLeft
    } else {
        Icon::ChevronRight
    };
    let chevron = iced::widget::svg(glyph.handle())
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .style(|_, status| iced::widget::svg::Style {
            color: Some(match status {
                iced::widget::svg::Status::Hovered => color::GOLD,
                iced::widget::svg::Status::Idle => color::TEXT_STRONG,
            }),
        });
    // Base colour fading to clear towards the row (web `from-base/90`).
    let angle = if direction < 0.0 {
        iced::Radians(std::f32::consts::FRAC_PI_2)
    } else {
        iced::Radians(-std::f32::consts::FRAC_PI_2)
    };
    let fade = iced::gradient::Linear::new(angle)
        .add_stop(
            0.0,
            iced::Color {
                a: 0.9,
                ..color::BASE
            },
        )
        .add_stop(
            0.5,
            iced::Color {
                a: 0.5,
                ..color::BASE
            },
        )
        .add_stop(
            1.0,
            iced::Color {
                a: 0.0,
                ..color::BASE
            },
        );
    button(container(chevron).center(Length::Fill))
        .width(Length::Fixed(ARROW_STRIP))
        .height(Length::Fill)
        .padding(0)
        .style(move |_, _| button::Style {
            background: Some(iced::Background::Gradient(fade.into())),
            ..button::Style::default()
        })
        .on_press(Message::RowPage(key.to_owned(), direction))
        .into()
}

/// `/api/people/{id}/image`.
/// The account's picture, or its initial on gold, in a circle.
pub fn avatar<'a>(images: &'a Images, me: &Me, px: f32) -> Element<'a, Message> {
    if let Some(picture) = me.avatar_url.as_deref().and_then(|url| images.get(url)) {
        return image(picture.handle.clone())
            .content_fit(ContentFit::Cover)
            .width(Length::Fixed(px))
            .height(Length::Fixed(px))
            .border_radius(px / 2.0)
            .into();
    }
    let initial = me
        .user
        .username
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    container(
        text(initial)
            .size(px * 0.45)
            .font(widget::semibold())
            .color(color::TEXT_ON_GOLD),
    )
    .center(Length::Fixed(px))
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(color::GOLD)),
        border: iced::Border::default().rounded(px / 2.0),
        ..container::Style::default()
    })
    .into()
}

pub(super) fn person_image(id: &str) -> String {
    format!("/api/people/{id}/image")
}

pub(super) fn chip<'a>(label: &str, active: bool, message: Message) -> Element<'a, Message> {
    button(text(label.to_owned()).size(font::SM))
        .padding(Padding::from([gap::S1, gap::S3]))
        .style(style::button_chip(active))
        .on_press(message)
        .into()
}

/// What to download for an episode: "Series · S1E2 · Title" with the
/// series poster.
pub(super) fn episode_request(
    series: Option<&MediaItem>,
    season: i32,
    episode: &Episode,
) -> crate::downloads::Request {
    let mut title = format!("S{season}{}", episode.number());
    if let Some(series) = series {
        title = format!("{} · {title}", series.title);
    }
    if let Some(name) = episode.title.as_deref().filter(|t| !t.is_empty()) {
        title = format!("{title} · {name}");
    }
    crate::downloads::Request {
        item_id: episode.id.clone(),
        title,
        poster: series
            .map(|s| s.poster_url.clone())
            .filter(|p| !p.is_empty()),
    }
}

/// A small tooltip label.
pub(super) fn tip<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(font::XS))
        .padding(gap::S1_5)
        .style(style::container_raised)
        .into()
}

/// Size of a `w` x `h` picture scaled to fit `max_w` x `max_h`.
pub(super) fn fit_box(w: u32, h: u32, max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (max_w / w).min(max_h / h);
    ((w * scale).round(), (h * scale).round())
}

/// The default sans-serif system font at weight 700.
pub(super) fn bold() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Bold,
        ..iced::Font::DEFAULT
    }
}

/// A large hero button with an icon (web: `px-8 py-3 md:text-lg`).
pub(super) fn hero_button<'a>(
    glyph: Icon,
    label: &str,
    style: fn(&iced::Theme, button::Status) -> button::Style,
    tint: iced::Color,
) -> button::Button<'a, Message> {
    button(
        row![
            widget::icon(glyph, 24.0, tint),
            text(label.to_owned())
                .size(font::LG)
                .font(widget::semibold()),
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([14.0, gap::S8]))
    .style(style)
}

pub(super) fn card_badge<'a>(label: String) -> Element<'a, Message> {
    container(
        container(text(label).size(font::XS).font(widget::semibold()))
            .padding(Padding::from([2.0, gap::S1_5]))
            .style(style::container_badge_gold),
    )
    .padding(gap::S1_5)
    .into()
}

/// Round icon action of the detail page with a tooltip: gold play, or an
/// outlined circle that turns gold when `on`.
pub(super) fn round_action<'a>(
    glyph: Icon,
    label: &str,
    primary: bool,
    on: bool,
    message: Message,
) -> Element<'a, Message> {
    let tint = if primary {
        color::TEXT_ON_GOLD
    } else if on {
        color::GOLD
    } else {
        color::TEXT_STRONG
    };
    let px = if primary { 52.0 } else { 44.0 };
    tooltip(
        button(container(widget::icon(glyph, 24.0, tint)).center(Length::Fixed(px)))
            .padding(0)
            .style(style::button_round(primary, on))
            .on_press(message),
        tip_owned(label.to_owned()),
        tooltip::Position::Bottom,
    )
    .into()
}

/// A play button that is off, with the reason as a tooltip.
pub(super) fn play_off<'a>(reason: &str, px: f32) -> Element<'a, Message> {
    tooltip(
        button(
            container(widget::icon(Icon::Play, 24.0, color::TEXT_DISABLED))
                .center(Length::Fixed(px)),
        )
        .padding(0)
        .style(style::button_round(false, false)),
        tip_owned(reason.to_owned()),
        tooltip::Position::Bottom,
    )
    .into()
}

/// "4.3 GB" for a file size (decimal units, as the web shows).
pub(super) fn file_size(bytes: i64) -> String {
    let mut value = bytes.max(0) as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1000.0 {
            break;
        }
        value /= 1000.0;
        unit = next;
    }
    if unit == "B" || value >= 100.0 {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

/// An info chip of the detail page (year, length, rating).
pub(super) fn info_chip<'a>(label: String) -> Element<'a, Message> {
    container(text(label).size(font::SM))
        .padding(Padding::from([2.0, gap::S2]))
        .style(style::container_chip)
        .into()
}

/// A tooltip label for text built at run time.
pub(super) fn tip_owned<'a>(label: String) -> Element<'a, Message> {
    container(text(label).size(font::XS))
        .padding(gap::S1_5)
        .style(style::container_raised)
        .into()
}

/// "Polski · E-AC-3 · 5.1" for an audio track.
pub(super) fn audio_label(lang: Lang, track: &lisek_core::AudioOption) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = crate::names::track(lang, track.language.as_deref(), track.title.as_deref())
    {
        parts.push(name);
    }
    if let Some(codec) = track.codec.as_deref().filter(|c| !c.is_empty()) {
        parts.push(codec.to_uppercase());
    }
    match track.channels {
        Some(6) => parts.push("5.1".into()),
        Some(8) => parts.push("7.1".into()),
        Some(2) => parts.push("2.0".into()),
        Some(1) => parts.push("1.0".into()),
        _ => {}
    }
    if parts.is_empty() {
        parts.push(format!("#{}", track.index));
    }
    parts.join(" · ")
}

/// "Polski · SRT" for a subtitle track.
pub(super) fn subtitle_label(lang: Lang, track: &lisek_core::SubtitleOption) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = crate::names::track(lang, track.language.as_deref(), track.title.as_deref())
    {
        parts.push(name);
    }
    if let Some(codec) = track.codec.as_deref().filter(|c| !c.is_empty()) {
        parts.push(codec.to_uppercase());
    }
    if parts.is_empty() {
        parts.push(track.id.clone());
    }
    parts.join(" · ")
}

/// "JD" for "Jan Dąbrowski": the placeholder of a person without a photo.
pub(super) fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

pub(super) fn progress_bar<'a>(progress: f32, width: f32) -> Element<'a, Message> {
    let filled = (width * progress.clamp(0.0, 1.0)).max(2.0);
    container(
        container(Space::new())
            .width(Length::Fixed(filled))
            .height(Length::Fixed(3.0))
            .style(style::container_progress_fill),
    )
    .width(Length::Fixed(width))
    .height(Length::Fixed(3.0))
    .style(style::container_progress_track)
    .into()
}

pub(super) fn error_box<'a>(message: String) -> Element<'a, Message> {
    container(text(message).size(font::SM))
        .padding(Padding::from([gap::S2, gap::S3]))
        .width(Length::Fill)
        .style(style::container_error)
        .into()
}

pub(super) fn error_text(lang: Lang, error: &ApiError) -> String {
    crate::app::api_error_text(lang, error)
}

/// "1 h 52 min" / "48 min".
pub(super) fn format_runtime(minutes: i64) -> String {
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// Cuts a line that does not fit `width` pixels at font size `size` and adds an
/// ellipsis. By the usual widths of letters, so a few pixels either way.
pub(super) fn fit_line(value: &str, size: f32, width: f32) -> String {
    let advance = |c: char| {
        size * match c {
            'i' | 'j' | 'l' | 'ł' | 'I' | '.' | ',' | ':' | '\'' | '!' | '|' => 0.27,
            'f' | 'r' | 't' | ' ' | '-' | '(' | ')' => 0.36,
            'm' | 'w' | 'M' | 'W' | '—' => 0.86,
            c if c.is_uppercase() => 0.68,
            _ => 0.6,
        }
    };
    if value.chars().map(advance).sum::<f32>() <= width {
        return value.to_owned();
    }
    let mut left = width - size;
    let cut: String = value
        .chars()
        .take_while(|c| {
            left -= advance(*c);
            left >= 0.0
        })
        .collect();
    format!("{}…", cut.trim_end_matches([' ', ',', '.', ';', ':', '-']))
}

/// Cuts long text at a word boundary and adds an ellipsis.
pub(super) fn clip_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let cut: String = value.chars().take(max_chars).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a).unwrap_or(&cut);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}
