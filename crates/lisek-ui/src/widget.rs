//! Reusable widgets built from tokens and styles.

use iced::widget::{Button, Svg, Text, button, container, scrollable, svg, text};
use iced::{Color, Element, Length, Padding};

use crate::Icon;
use crate::theme::style;
use crate::theme::tokens::{color, size, space, text as font};

/// An icon at `px` size in the given colour.
pub fn icon<'a>(icon: Icon, px: f32, tint: Color) -> Svg<'a> {
    svg(icon.handle())
        .width(Length::Fixed(px))
        .height(Length::Fixed(px))
        .style(style::svg_tint(tint))
}

/// Gold call-to-action button.
pub fn primary_button<'a, Message: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
) -> Button<'a, Message> {
    button(text(label).size(font::SM))
        .padding(Padding::from([space::S2, space::S4]))
        .style(style::button_primary)
}

/// Outlined secondary button.
pub fn secondary_button<'a, Message: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
) -> Button<'a, Message> {
    button(text(label).size(font::SM))
        .padding(Padding::from([space::S2, space::S4]))
        .style(style::button_secondary)
}

/// Round icon-only button. The caller adds the accessible label via a tooltip.
pub fn icon_button<'a, Message: Clone + 'a>(glyph: Icon) -> Button<'a, Message> {
    let inner = container(
        svg(glyph.handle())
            .width(Length::Fixed(size::ICON))
            .height(Length::Fixed(size::ICON))
            .style(|_theme, status| svg::Style {
                color: Some(match status {
                    svg::Status::Hovered => color::GOLD,
                    svg::Status::Idle => color::TEXT_STRONG,
                }),
            }),
    )
    .center(Length::Fixed(size::ICON_BUTTON));
    button(inner).padding(0).style(style::button_icon)
}

/// Page title (`text-2xl font-semibold`).
pub fn page_title<'a>(label: impl text::IntoFragment<'a>) -> Text<'a> {
    text(label)
        .size(font::XL2)
        .color(color::TEXT_PRIMARY)
        .font(semibold())
}

/// Row/section heading (`text-lg font-semibold`).
pub fn section_title<'a>(label: impl text::IntoFragment<'a>) -> Text<'a> {
    text(label)
        .size(font::LG)
        .color(color::TEXT_PRIMARY)
        .font(semibold())
}

/// Secondary text (`text-sm text-neutral-400`).
pub fn muted<'a>(label: impl text::IntoFragment<'a>) -> Text<'a> {
    text(label).size(font::SM).color(color::TEXT_MUTED)
}

/// The default sans-serif system font at weight 600.
///
/// Weight 500 ("medium", used by the web for buttons) is not offered: system
/// font lookup can resolve it to a symbol font (seen with Segoe UI), so
/// buttons use the regular weight. See `docs/UI_PARITY.md`.
pub fn semibold() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Semibold,
        ..iced::Font::DEFAULT
    }
}

/// Wraps a view as a full page with the page background.
pub fn page<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(style::container_page)
        .into()
}

/// The web's 11 px scrollbar: a 5 px thumb with 3 px of air around it.
pub fn thin_scrollbar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new()
        .width(5)
        .scroller_width(5)
        .margin(3)
}

/// A vertical page scroller with the thin gold scrollbar.
pub fn vertical_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(thin_scrollbar()))
        .style(style::scrollable)
}
