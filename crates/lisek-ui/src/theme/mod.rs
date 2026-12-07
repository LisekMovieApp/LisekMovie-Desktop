//! The application theme and widget styles, built from [`tokens`].

pub mod style;
pub mod tokens;

use iced::Theme;
use iced::theme::Palette;

use tokens::color;

/// The LisekMovie dark theme for Iced's built-in widgets.
///
/// Our own widgets use [`style`] directly; this palette keeps Iced's
/// defaults (scrollbars, pick lists, tooltips) in the same colours.
pub fn lisek_theme() -> Theme {
    Theme::custom(
        "LisekMovie",
        Palette {
            background: color::BASE,
            text: color::TEXT_PRIMARY,
            primary: color::GOLD,
            success: color::SUCCESS,
            warning: color::WARNING,
            danger: color::ERROR,
        },
    )
}
