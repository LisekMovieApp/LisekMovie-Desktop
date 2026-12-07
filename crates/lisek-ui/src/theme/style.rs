//! Widget styles. Every function maps a widget status to tokens.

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
