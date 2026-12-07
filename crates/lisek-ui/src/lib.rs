//! Shared UI of the LisekMovie desktop client: design tokens, theme, styles,
//! icons and reusable widgets. Views never hard-code colours or sizes; they
//! use [`theme::tokens`] through the helpers here.

pub mod brand;
pub mod icon;
pub mod theme;
pub mod widget;

pub use icon::Icon;
pub use theme::{lisek_theme, style, tokens};
