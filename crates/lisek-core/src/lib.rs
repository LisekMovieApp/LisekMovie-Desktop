//! Platform-independent core of the LisekMovie clients.
//!
//! This crate is shared by the desktop client and the Android client, so it
//! must not depend on any UI toolkit, media engine or OS facility. Anything
//! platform-specific (secret storage, config paths, playback) is reached
//! through traits that the application implements.
//!
//! Public API stability matters: other repositories build against it.

pub mod client_info;
pub mod secrets;

pub use client_info::ClientInfo;
pub use secrets::{SecretError, SecretStore};

/// Version of this crate (and of the desktop client built from this workspace).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
