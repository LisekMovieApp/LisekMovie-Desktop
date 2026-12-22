//! Widget styles. Every function maps a widget status to tokens.

use iced::widget::scrollable as scroll;
use iced::widget::{button, container, svg, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

use super::tokens::{color, focus, radius};

fn border(color: Color, width: f32, radius: f32) -> Border {
    Border {
        color,
        width,
        radius: radius.into(),
    }
}

/// Gold call-to-action button (web: `bg-gold text-black hover:bg-gold-dim`).
pub fn button_primary(_theme: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Active => color::GOLD,
        button::Status::Hovered | button::Status::Pressed => color::GOLD_DIM,
        button::Status::Disabled => color::GOLD.scale_alpha(0.4),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: color::TEXT_ON_GOLD,
        border: border(Color::TRANSPARENT, 0.0, radius::MD),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Outlined button (web: `border border-neutral-700 hover:border-gold-dim`).
pub fn button_secondary(_theme: &Theme, status: button::Status) -> button::Style {
    let (line, text) = match status {
        button::Status::Active => (color::BORDER, color::TEXT_SECONDARY),
        button::Status::Hovered | button::Status::Pressed => (color::GOLD_DIM, color::TEXT_PRIMARY),
        button::Status::Disabled => (color::BORDER, color::TEXT_DISABLED),
    };
    button::Style {
        background: None,
        text_color: text,
        border: border(line, 1.0, radius::MD),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Round icon button (navbar: `hover:bg-white/10 hover:text-gold`).
pub fn button_icon(_theme: &Theme, status: button::Status) -> button::Style {
    let (fill, text) = match status {
        button::Status::Active => (None, color::TEXT_STRONG),
        button::Status::Hovered => (Some(color::HOVER), color::GOLD),
        button::Status::Pressed => (Some(color::FOCUS_FILL), color::GOLD),
        button::Status::Disabled => (None, color::TEXT_DISABLED),
    };
    button::Style {
        background: fill.map(Background::Color),
        text_color: text,
        border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Text link in navigation (active item is gold).
pub fn button_nav(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text = match (active, status) {
            (true, _) => color::GOLD,
            (false, button::Status::Hovered | button::Status::Pressed) => color::TEXT_PRIMARY,
            (false, button::Status::Disabled) => color::TEXT_DISABLED,
            (false, button::Status::Active) => color::TEXT_BODY,
        };
        button::Style {
            background: None,
            text_color: text,
            border: border(Color::TRANSPARENT, 0.0, radius::MD),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// A list row that highlights on hover (server list, menus).
pub fn button_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (fill, line) = match (selected, status) {
            (true, _) => (color::GOLD_TINT, color::GOLD),
            (false, button::Status::Hovered | button::Status::Pressed) => {
                (color::HOVER, color::GOLD_DIM)
            }
            (false, _) => (color::SURFACE, color::BORDER),
        };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: color::TEXT_PRIMARY,
            border: border(line, 1.0, radius::LG),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Page background.
pub fn container_page(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(color::BASE)),
        ..container::Style::default()
    }
}

/// Card / panel on the page (`bg-surface rounded-lg`).
pub fn container_surface(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(color::SURFACE)),
        border: border(color::BORDER, 1.0, radius::LG),
        ..container::Style::default()
    }
}

/// Menu or modal above the page (`bg-neutral-900 shadow-2xl rounded-xl`).
pub fn container_raised(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(color::SURFACE_RAISED)),
        border: border(color::BORDER, 1.0, radius::XL),
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.25),
            offset: Vector::new(0.0, 25.0),
            blur_radius: 50.0,
        },
        snap: true,
    }
}

/// Form card on the page: like [`container_raised`] without the drop shadow.
///
/// Iced 0.14's software renderer redraws only damaged regions and repaints the
/// translucent shadow over text that it does not repaint, so text inside a
/// shadowed card fades out when a text cursor blinks. Cards that hold inputs
/// use this style; see docs/UI_PARITY.md.
pub fn container_card(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(color::SURFACE_RAISED)),
        border: border(color::BORDER, 1.0, radius::XL),
        ..container::Style::default()
    }
}

/// Inline error message box (`bg-red-500/10 text-red-400`).
pub fn container_error(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::ERROR),
        background: Some(Background::Color(color::ERROR_TINT)),
        border: border(color::ERROR.scale_alpha(0.4), 1.0, radius::MD),
        ..container::Style::default()
    }
}

/// Form input (`border-neutral-700 bg-black focus:border-gold`).
pub fn input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let line = match status {
        text_input::Status::Active => color::BORDER,
        text_input::Status::Hovered => color::BORDER_STRONG,
        text_input::Status::Focused { .. } => color::GOLD,
        text_input::Status::Disabled => color::BORDER,
    };
    let width = match status {
        text_input::Status::Focused { .. } => focus::WIDTH,
        _ => 1.0,
    };
    text_input::Style {
        background: Background::Color(color::SURFACE_SUNKEN),
        border: border(line, width, radius::MD),
        icon: color::TEXT_MUTED,
        placeholder: color::TEXT_SUBTLE,
        value: color::TEXT_PRIMARY,
        selection: color::GOLD.scale_alpha(0.4),
    }
}

/// Multi-line form input, styled like [`input`].
pub fn editor(
    theme: &Theme,
    status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    use iced::widget::text_editor::Status as S;
    let line = input(
        theme,
        match status {
            S::Active => text_input::Status::Active,
            S::Hovered => text_input::Status::Hovered,
            S::Focused { is_hovered } => text_input::Status::Focused { is_hovered },
            S::Disabled => text_input::Status::Disabled,
        },
    );
    iced::widget::text_editor::Style {
        background: line.background,
        border: line.border,
        placeholder: line.placeholder,
        value: line.value,
        selection: line.selection,
    }
}

/// Tints a monochrome SVG icon with the given colour.
pub fn svg_tint(tint: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
    move |_theme, _status| svg::Style { color: Some(tint) }
}

/// A poster or thumbnail card: no fill, a gold ring on hover (web:
/// `ring-gold` on focus/hover). The image is the content.
pub fn button_card(_theme: &Theme, status: button::Status) -> button::Style {
    let line = match status {
        button::Status::Hovered | button::Status::Pressed => color::GOLD,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: None,
        text_color: color::TEXT_PRIMARY,
        border: border(line, focus::CARD_WIDTH, radius::LG),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// A small pill: letters of the alpha picker, sort options, season tabs.
pub fn button_chip(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (fill, text, line) = match (active, status) {
            (true, _) => (color::GOLD, color::TEXT_ON_GOLD, color::GOLD),
            (false, button::Status::Hovered | button::Status::Pressed) => {
                (color::HOVER, color::TEXT_PRIMARY, color::BORDER_STRONG)
            }
            (false, button::Status::Disabled) => {
                (Color::TRANSPARENT, color::TEXT_DISABLED, color::BORDER)
            }
            (false, button::Status::Active) => {
                (Color::TRANSPARENT, color::TEXT_BODY, color::BORDER)
            }
        };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: text,
            border: border(line, 1.0, radius::FULL),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Grey box shown while an image loads or when there is none.
pub fn container_placeholder(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_SUBTLE),
        background: Some(Background::Color(color::SURFACE)),
        border: border(Color::TRANSPARENT, 0.0, radius::LG),
        ..container::Style::default()
    }
}

/// Dark gradient over the bottom and left of a backdrop, so text on it reads
/// (web: `bg-gradient-to-t from-black`).
pub fn container_hero_scrim(_theme: &Theme) -> container::Style {
    let gradient = iced::gradient::Linear::new(iced::Radians(0.0))
        .add_stop(0.0, color::BASE)
        .add_stop(0.45, color::BASE.scale_alpha(0.75))
        .add_stop(1.0, Color::TRANSPARENT);
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Gradient(gradient.into())),
        ..container::Style::default()
    }
}

/// Track of a watch-progress bar.
pub fn container_progress_track(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color::TRACK)),
        border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        ..container::Style::default()
    }
}

/// Filled part of a watch-progress bar.
pub fn container_progress_fill(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color::GOLD)),
        border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        ..container::Style::default()
    }
}

/// Small label on a card (badge, rating, "new").
pub fn container_badge(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(color::SCRIM)),
        border: border(Color::TRANSPARENT, 0.0, radius::SM),
        ..container::Style::default()
    }
}

/// A linear gradient from `from` (at the start edge) to transparent.
/// `angle` follows `iced::gradient::Linear`: 0 runs bottom to top,
/// `PI / 2` left to right, `PI` top to bottom.
fn fade(angle: f32, stops: &[(f32, Color)]) -> Background {
    let mut gradient = iced::gradient::Linear::new(iced::Radians(angle));
    for (offset, stop) in stops {
        gradient = gradient.add_stop(*offset, *stop);
    }
    Background::Gradient(gradient.into())
}

/// Navigation tab (web `Navbar`: `text-neutral-300`, white on hover and when
/// current; the current tab also gets a gold underline, drawn by the caller).
pub fn button_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text = match (active, status) {
            (true, _) => color::TEXT_STRONG,
            (false, button::Status::Hovered | button::Status::Pressed) => color::TEXT_STRONG,
            (false, button::Status::Disabled) => color::TEXT_DISABLED,
            (false, button::Status::Active) => color::TEXT_BODY,
        };
        let fill = match status {
            button::Status::Pressed => Some(Background::Color(color::HOVER)),
            _ => None,
        };
        button::Style {
            background: fill,
            text_color: text,
            border: border(Color::TRANSPARENT, 0.0, radius::MD),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// The gold underline of the current navigation tab.
pub fn container_tab_line(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color::GOLD)),
        border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        ..container::Style::default()
    }
}

/// Top bar over the page (web `Navbar`): a fade from black over a hero,
/// near-solid black once the page is scrolled.
pub fn container_navbar(solid: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(if solid {
            // The web bar blurs the page under it; without a blur, text would show.
            Background::Color(Color::from_rgba8(0, 0, 0, 0.97))
        } else {
            fade(
                std::f32::consts::PI,
                &[
                    (0.0, Color::from_rgba8(0, 0, 0, 0.80)),
                    (0.5, Color::from_rgba8(0, 0, 0, 0.40)),
                    (1.0, Color::TRANSPARENT),
                ],
            )
        }),
        shadow: if solid {
            Shadow {
                color: Color::from_rgba8(0, 0, 0, 0.5),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 24.0,
            }
        } else {
            Shadow::default()
        },
        ..container::Style::default()
    }
}

/// Bottom fade of a 16:9 card behind its title
/// (web `MediaCard`: `from-black/85 via-black/40 to-transparent`).
pub fn container_card_scrim(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(fade(
            0.0,
            &[
                (0.0, Color::from_rgba8(0, 0, 0, 0.85)),
                (0.5, Color::from_rgba8(0, 0, 0, 0.40)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        border: border(Color::TRANSPARENT, 0.0, radius::MD),
        ..container::Style::default()
    }
}

/// Top fade of the hero, under the transparent navigation bar
/// (web `HeroBanner`: `from-black/75 to-transparent`).
pub fn container_top_scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(fade(
            std::f32::consts::PI,
            &[
                (0.0, Color::from_rgba8(0, 0, 0, 0.75)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        ..container::Style::default()
    }
}

/// Left fade of the hero behind its text
/// (web `HeroBanner`: `from-black/85 via-black/35 to-transparent`).
pub fn container_left_scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(fade(
            std::f32::consts::FRAC_PI_2,
            &[
                (0.0, Color::from_rgba8(0, 0, 0, 0.85)),
                (0.5, Color::from_rgba8(0, 0, 0, 0.35)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        ..container::Style::default()
    }
}

/// Bottom fade of the hero into the page (web: `from-base via-base/60`).
pub fn container_bottom_scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(fade(
            0.0,
            &[
                (0.0, color::BASE),
                (0.4, color::BASE.scale_alpha(0.6)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        ..container::Style::default()
    }
}

/// Gold badge on a card ("Nowy serial"): gold fill, black text.
pub fn container_badge_gold(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_ON_GOLD),
        background: Some(Background::Color(color::GOLD)),
        border: border(Color::TRANSPARENT, 0.0, radius::SM),
        ..container::Style::default()
    }
}

/// Dark badge with gold text and a faint gold ring ("Kolekcja · 2", chips on
/// the detail page).
pub fn container_badge_outline(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::GOLD),
        background: Some(Background::Color(Color::from_rgba8(0, 0, 0, 0.75))),
        border: border(color::GOLD.scale_alpha(0.4), 1.0, radius::SM),
        ..container::Style::default()
    }
}

/// Dark badge with text and ring in one colour (file marks on cards).
pub fn container_badge_tinted(tint: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(tint),
        background: Some(Background::Color(Color::from_rgba8(0, 0, 0, 0.75))),
        border: border(tint.scale_alpha(0.5), 1.0, radius::SM),
        ..container::Style::default()
    }
}

/// Metadata chip on the detail page (`rounded border border-white/15
/// bg-black/40 text-xs`).
pub fn container_chip(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_SECONDARY),
        background: Some(Background::Color(Color::from_rgba8(0, 0, 0, 0.40))),
        border: border(Color::from_rgba8(0xff, 0xff, 0xff, 0.15), 1.0, radius::SM),
        ..container::Style::default()
    }
}

/// Translucent button over a picture ("Więcej informacji" on the hero:
/// `bg-white/20 hover:bg-white/30 text-white`).
pub fn button_glass(_theme: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Color::from_rgba8(0xff, 0xff, 0xff, 0.30)
        }
        _ => Color::from_rgba8(0xff, 0xff, 0xff, 0.20),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: Color::WHITE,
        border: border(Color::TRANSPARENT, 0.0, radius::MD),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Round action on the detail page: gold play, or an outlined circle that
/// turns gold when `on` (watched, favourite).
pub fn button_round(primary: bool, on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (fill, text, line) = if primary {
            (
                if hover { color::GOLD_DIM } else { color::GOLD },
                color::TEXT_ON_GOLD,
                Color::TRANSPARENT,
            )
        } else {
            (
                if hover {
                    color::HOVER
                } else {
                    Color::TRANSPARENT
                },
                if on { color::GOLD } else { color::TEXT_STRONG },
                if on || hover {
                    color::GOLD
                } else {
                    Color::from_rgba8(0xff, 0xff, 0xff, 0.40)
                },
            )
        };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: text,
            border: border(line, if primary { 0.0 } else { 1.5 }, radius::FULL),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Dropdown menu (web `UserMenu`: `bg-black/85 border-white/10 rounded-2xl`).
pub fn container_menu(_theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color::TEXT_PRIMARY),
        background: Some(Background::Color(Color::from_rgb8(0x0a, 0x0a, 0x0a))),
        border: border(Color::from_rgba8(0xff, 0xff, 0xff, 0.10), 1.0, radius::XL2),
        ..container::Style::default()
    }
}

/// A row of a dropdown menu.
pub fn button_menu_item(_theme: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => Some(Background::Color(color::HOVER)),
        _ => None,
    };
    button::Style {
        background: fill,
        text_color: color::TEXT_SECONDARY,
        border: border(Color::TRANSPARENT, 0.0, radius::LG),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// A thin divider (`border-white/10`).
pub fn container_tab_line_dim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba8(0xff, 0xff, 0xff, 0.10))),
        ..container::Style::default()
    }
}

/// Frame of the detail page poster (`rounded-lg ring-1 ring-white/10`,
/// deep shadow).
pub fn container_poster_frame(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color::SURFACE)),
        border: border(Color::from_rgba8(0xff, 0xff, 0xff, 0.10), 1.0, radius::LG),
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.7),
            offset: Vector::new(0.0, 20.0),
            blur_radius: 50.0,
        },
        ..container::Style::default()
    }
}

/// A slide dot of the hero: a wide gold bar for the current slide.
pub fn button_dot(current: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let fill = match (current, status) {
            (true, _) => color::GOLD,
            (false, button::Status::Hovered | button::Status::Pressed) => {
                Color::from_rgba8(0xff, 0xff, 0xff, 0.70)
            }
            (false, _) => Color::from_rgba8(0xff, 0xff, 0xff, 0.40),
        };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: color::TEXT_STRONG,
            border: border(Color::TRANSPARENT, 0.0, radius::FULL),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Drop-down list (web `.pick`: dark field, neutral border, gold when open).
pub fn pick_list(
    _theme: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::Status;
    let line = match status {
        Status::Active => color::BORDER,
        Status::Hovered => color::GOLD_DIM,
        Status::Opened { .. } => color::GOLD,
    };
    iced::widget::pick_list::Style {
        text_color: color::TEXT_PRIMARY,
        placeholder_color: color::TEXT_SUBTLE,
        handle_color: color::TEXT_MUTED,
        background: Background::Color(color::SURFACE_RAISED),
        border: border(line, 1.0, radius::MD),
    }
}

/// Thin gold scrollbars (web `layout.css`: muted gold thumb on a clear
/// track, bright gold on hover or while dragged).
pub fn scrollable(_theme: &Theme, status: scroll::Status) -> scroll::Style {
    let rail = |hot: bool| scroll::Rail {
        background: None,
        border: Border::default(),
        scroller: scroll::Scroller {
            background: Background::Color(if hot { color::GOLD } else { color::GOLD_DIM }),
            border: border(Color::TRANSPARENT, 0.0, 999.0),
        },
    };
    let (horizontal, vertical) = match status {
        scroll::Status::Active { .. } => (false, false),
        scroll::Status::Hovered {
            is_horizontal_scrollbar_hovered,
            is_vertical_scrollbar_hovered,
            ..
        } => (
            is_horizontal_scrollbar_hovered,
            is_vertical_scrollbar_hovered,
        ),
        scroll::Status::Dragged {
            is_horizontal_scrollbar_dragged,
            is_vertical_scrollbar_dragged,
            ..
        } => (
            is_horizontal_scrollbar_dragged,
            is_vertical_scrollbar_dragged,
        ),
    };
    scroll::Style {
        container: container::Style::default(),
        vertical_rail: rail(vertical),
        horizontal_rail: rail(horizontal),
        gap: None,
        auto_scroll: scroll::AutoScroll {
            background: Background::Color(Color {
                a: 0.9,
                ..color::SURFACE
            }),
            border: border(color::BORDER, 1.0, 999.0),
            shadow: Shadow::default(),
            icon: color::TEXT_BODY,
        },
    }
}

/// A letter of the vertical A–Z rail: gold disc when picked, a faint disc
/// on hover.
pub fn button_letter(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let fill = match (on, status) {
            (true, _) => Some(Background::Color(color::GOLD)),
            (false, button::Status::Hovered | button::Status::Pressed) => {
                Some(Background::Color(Color::from_rgba8(0xff, 0xff, 0xff, 0.10)))
            }
            _ => None,
        };
        button::Style {
            background: fill,
            text_color: color::TEXT_BODY,
            border: border(Color::TRANSPARENT, 0.0, radius::FULL),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Filter pill (web: `bg-gold text-black` when on, `bg-white/5` off).
pub fn button_pill(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (fill, text) = match (on, status) {
            (true, _) => (color::GOLD, color::BASE),
            (false, button::Status::Hovered | button::Status::Pressed) => (
                Color::from_rgba8(0xff, 0xff, 0xff, 0.10),
                color::TEXT_PRIMARY,
            ),
            (false, _) => (
                Color::from_rgba8(0xff, 0xff, 0xff, 0.05),
                color::TEXT_SECONDARY,
            ),
        };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: text,
            border: border(Color::TRANSPARENT, 0.0, radius::FULL),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// A colour at the given opacity (Tailwind `text-gold/70`).
pub fn fade_color(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

/// Player seek and volume bars (web `Seekbar`: white/20 rail, gold fill,
/// a gold knob that grows on hover).
pub fn slider_gold(
    _theme: &Theme,
    status: iced::widget::slider::Status,
) -> iced::widget::slider::Style {
    use iced::widget::slider::{Handle, HandleShape, Rail, Status, Style};
    let (rail, radius) = match status {
        Status::Active => (4.0, 5.0),
        Status::Hovered | Status::Dragged => (6.0, 7.0),
    };
    Style {
        rail: Rail {
            backgrounds: (
                Background::Color(color::GOLD),
                Background::Color(Color::from_rgba8(0xff, 0xff, 0xff, 0.20)),
            ),
            width: rail,
            border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        },
        handle: Handle {
            shape: HandleShape::Circle { radius },
            background: Background::Color(color::GOLD),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// Player buttons (web: bare white icons that brighten on hover).
pub fn button_player(_theme: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Some(Background::Color(Color::from_rgba8(0xff, 0xff, 0xff, 0.12)))
        }
        _ => None,
    };
    button::Style {
        background: fill,
        text_color: color::TEXT_STRONG,
        border: border(Color::TRANSPARENT, 0.0, radius::FULL),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Top fade of the player (web `from-black/85 via-black/45`).
pub fn container_player_top(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(fade(
            std::f32::consts::PI,
            &[
                (0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.85)),
                (0.5, Color::from_rgba(0.0, 0.0, 0.0, 0.45)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        ..container::Style::default()
    }
}

/// Bottom fade of the player (web `from-black via-black/65`).
pub fn container_player_bottom(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(fade(
            0.0,
            &[
                (0.0, Color::BLACK),
                (0.45, Color::from_rgba(0.0, 0.0, 0.0, 0.65)),
                (1.0, Color::TRANSPARENT),
            ],
        )),
        ..container::Style::default()
    }
}

/// Player menu panel (web `TrackMenu`: `bg-neutral-950/95`, rounded,
/// `ring-white/10`).
pub fn container_player_panel(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb8(0x0a, 0x0a, 0x0a))),
        border: border(Color::from_rgba8(0xff, 0xff, 0xff, 0.10), 1.0, 16.0),
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.6),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        ..container::Style::default()
    }
}

/// A line of a player menu (check mark, label), white/10 on hover.
pub fn button_option(_theme: &Theme, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Some(Background::Color(Color::from_rgba8(0xff, 0xff, 0xff, 0.10)))
        }
        _ => None,
    };
    button::Style {
        background: fill,
        text_color: color::TEXT_STRONG,
        border: border(Color::TRANSPARENT, 0.0, 8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// A choice tile (quality, subtitle background): gold frame when picked.
pub fn button_tile(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let line = if on {
            color::GOLD
        } else if hover {
            Color::from_rgba8(0xff, 0xff, 0xff, 0.25)
        } else {
            Color::from_rgba8(0xff, 0xff, 0xff, 0.10)
        };
        button::Style {
            background: Some(Background::Color(if on || hover {
                Color::from_rgba8(0xff, 0xff, 0xff, 0.06)
            } else {
                Color::TRANSPARENT
            })),
            text_color: color::TEXT_STRONG,
            border: border(line, 1.0, 6.0),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Subtitle size tile: white with black text when picked (web).
pub fn button_tile_white(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if on {
            button::Style {
                background: Some(Background::Color(Color::WHITE)),
                text_color: Color::BLACK,
                border: border(Color::WHITE, 1.0, 6.0),
                shadow: Shadow::default(),
                snap: true,
            }
        } else {
            button_tile(false)(theme, status)
        }
    }
}
