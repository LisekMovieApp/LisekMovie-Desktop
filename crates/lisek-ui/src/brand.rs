//! Brand artwork.

use iced::widget::svg;

/// The fox mark without text (gold).
pub fn logo_mark() -> svg::Handle {
    svg::Handle::from_memory(&include_bytes!("../../../assets/brand/logo_notext.svg")[..])
}

/// The fox mark with the "LisekMovie" wordmark.
pub fn logo_full() -> svg::Handle {
    svg::Handle::from_memory(&include_bytes!("../../../assets/brand/logo_text.svg")[..])
}

/// The 512 px application icon as PNG bytes (window icon).
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/app/icon-512.png");
