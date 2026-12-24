//! Design tokens: the single source of colours, sizes and timings.
//!
//! Values come from the web panel (see `docs/DESIGN_TOKENS.md`). Views and
//! widgets use these constants only; no colour or size is written inline
//! anywhere else in the UI.

use iced::Color;

/// Colours.
pub mod color {
    use super::Color;

    // Brand (`@theme` in the web panel's layout.css).
    /// Page background.
    pub const BASE: Color = Color::from_rgb8(0x00, 0x00, 0x00);
    /// Cards, panels, nav menu, containers.
    pub const SURFACE: Color = Color::from_rgb8(0x1a, 0x1a, 0x1a);
    /// Primary accent: CTAs, active state, focus ring.
    pub const GOLD: Color = Color::from_rgb8(0xbd, 0xa2, 0x4d);
    /// Hover/pressed state, secondary accent.
    pub const GOLD_DIM: Color = Color::from_rgb8(0x8a, 0x76, 0x38);

    // Text (Tailwind neutral scale).
    /// neutral-50: text on highlighted controls.
    pub const TEXT_STRONG: Color = Color::from_rgb8(0xfa, 0xfa, 0xfa);
    /// neutral-100: titles, primary text.
    pub const TEXT_PRIMARY: Color = Color::from_rgb8(0xf5, 0xf5, 0xf5);
    /// neutral-200: secondary emphasis.
    pub const TEXT_SECONDARY: Color = Color::from_rgb8(0xe5, 0xe5, 0xe5);
    /// neutral-300: body copy.
    pub const TEXT_BODY: Color = Color::from_rgb8(0xd4, 0xd4, 0xd4);
    /// neutral-400: metadata, labels, hints.
    pub const TEXT_MUTED: Color = Color::from_rgb8(0xa1, 0xa1, 0xa1);
    /// neutral-500: years, counters.
    pub const TEXT_SUBTLE: Color = Color::from_rgb8(0x73, 0x73, 0x73);
    /// neutral-600: disabled.
    pub const TEXT_DISABLED: Color = Color::from_rgb8(0x52, 0x52, 0x52);
    /// Text on gold fills.
    pub const TEXT_ON_GOLD: Color = BASE;

    // Lines and neutral surfaces.
    /// neutral-700: inputs, outlined buttons, dividers.
    pub const BORDER: Color = Color::from_rgb8(0x40, 0x40, 0x40);
    /// neutral-600.
    pub const BORDER_STRONG: Color = Color::from_rgb8(0x52, 0x52, 0x52);
    /// neutral-900: menus, modals.
    pub const SURFACE_RAISED: Color = Color::from_rgb8(0x17, 0x17, 0x17);
    /// neutral-950: drawer, player bars.
    pub const SURFACE_SUNKEN: Color = Color::from_rgb8(0x0a, 0x0a, 0x0a);
    /// white/10: standard hover fill on dark.
    pub const HOVER: Color = Color::from_rgba8(0xff, 0xff, 0xff, 0.10);
    /// white/15: focused fill.
    pub const FOCUS_FILL: Color = Color::from_rgba8(0xff, 0xff, 0xff, 0.15);
    /// white/25: progress track.
    pub const TRACK: Color = Color::from_rgba8(0xff, 0xff, 0xff, 0.25);
    /// gold/15: selected/active background.
    pub const GOLD_TINT: Color = Color::from_rgba8(0xbd, 0xa2, 0x4d, 0.15);
    /// black/60: modal scrim.
    pub const SCRIM: Color = Color::from_rgba8(0x00, 0x00, 0x00, 0.60);
    /// black/80: behind the administrator's message, readable over any video.
    pub const REMOTE_SCRIM: Color = Color::from_rgba8(0x00, 0x00, 0x00, 0.80);

    // States.
    /// red-400: error text.
    pub const ERROR: Color = Color::from_rgb8(0xff, 0x64, 0x67);
    /// red-500: destructive fill.
    pub const ERROR_FILL: Color = Color::from_rgb8(0xfb, 0x2c, 0x36);
    /// red-500/10: error tint.
    pub const ERROR_TINT: Color = Color::from_rgba8(0xfb, 0x2c, 0x36, 0.10);
    /// emerald-300: success text.
    pub const SUCCESS: Color = Color::from_rgb8(0x5e, 0xe9, 0xb5);
    /// emerald-500/15: success tint.
    pub const SUCCESS_TINT: Color = Color::from_rgba8(0x00, 0xbc, 0x7d, 0.15);
    /// amber-300: warning text.
    pub const WARNING: Color = Color::from_rgb8(0xff, 0xd2, 0x30);
    /// sky-300: info text.
    pub const INFO: Color = Color::from_rgb8(0x74, 0xd4, 0xff);
}

/// Font sizes in logical pixels (Tailwind `text-*`).
pub mod text {
    /// 12 px: badges, metadata.
    pub const XS: f32 = 12.0;
    /// 14 px: default UI text.
    pub const SM: f32 = 14.0;
    /// 16 px.
    pub const BASE: f32 = 16.0;
    /// 18 px: row headings.
    pub const LG: f32 = 18.0;
    /// 20 px: row headings on wide windows.
    pub const XL: f32 = 20.0;
    /// 24 px: page titles.
    pub const XL2: f32 = 24.0;
    /// 30 px: detail titles.
    pub const XL3: f32 = 30.0;
    /// 36 px: hero title (narrow).
    pub const XL4: f32 = 36.0;
    /// 60 px: hero title (wide).
    pub const XL6: f32 = 60.0;
}

/// Spacing in logical pixels (Tailwind unit = 4 px).
pub mod space {
    /// 4 px.
    pub const S1: f32 = 4.0;
    /// 6 px.
    pub const S1_5: f32 = 6.0;
    /// 8 px.
    pub const S2: f32 = 8.0;
    /// 12 px.
    pub const S3: f32 = 12.0;
    /// 16 px.
    pub const S4: f32 = 16.0;
    /// 24 px.
    pub const S6: f32 = 24.0;
    /// 32 px.
    pub const S8: f32 = 32.0;
    /// 48 px.
    pub const S12: f32 = 48.0;
    /// Gap between cards in a carousel.
    pub const CARD_GAP: f32 = S2;
}

/// Corner radii in logical pixels.
pub mod radius {
    /// Badges, small chips.
    pub const SM: f32 = 4.0;
    /// Default: buttons, inputs, cards, posters.
    pub const MD: f32 = 6.0;
    /// Panels, menus.
    pub const LG: f32 = 8.0;
    /// Modals.
    pub const XL: f32 = 12.0;
    /// Large dialogs.
    pub const XL2: f32 = 16.0;
    /// Pills, avatars, icon buttons.
    pub const FULL: f32 = 9999.0;
}

/// Focus ring.
pub mod focus {
    /// Outline width.
    pub const WIDTH: f32 = 2.0;
    /// Outline width on cards.
    pub const CARD_WIDTH: f32 = 3.0;
}

/// Durations in milliseconds and the standard easing curve.
pub mod motion {
    /// Tailwind default transition.
    pub const FAST_MS: u64 = 150;
    /// Card transform/shadow.
    pub const NORMAL_MS: u64 = 200;
    /// Image zoom, hero.
    pub const SLOW_MS: u64 = 300;
    /// `cubic-bezier(0.4, 0, 0.2, 1)`.
    pub const EASING_STANDARD: [f32; 4] = [0.4, 0.0, 0.2, 1.0];
}

/// Window-width breakpoints, same as the web panel.
pub mod breakpoint {
    /// `sm`.
    pub const SM: f32 = 640.0;
    /// `md`.
    pub const MD: f32 = 768.0;
    /// `lg`.
    pub const LG: f32 = 1024.0;
    /// `xl`.
    pub const XL: f32 = 1280.0;
}

/// Fixed component sizes.
pub mod size {
    /// Icon glyph.
    pub const ICON: f32 = 24.0;
    /// Round icon button (narrow / wide).
    pub const ICON_BUTTON: f32 = 40.0;
    /// Logo height in the navbar (narrow / wide).
    pub const NAV_LOGO: f32 = 36.0;
    /// Logo height in the navbar on wide windows.
    pub const NAV_LOGO_WIDE: f32 = 44.0;
    /// Poster width in a carousel on wide windows.
    pub const POSTER_WIDTH: f32 = 168.0;
}
