//! Tests of the text and picture helpers.

use lisek_core::WatchState;

use super::widgets::{clip_text, continue_image, format_runtime};

#[test]
fn runtime_and_clipping() {
    assert_eq!(format_runtime(112), "1 h 52 min");
    assert_eq!(format_runtime(48), "48 min");
    assert_eq!(clip_text("short", 10), "short");
    assert_eq!(clip_text("one two three four", 10), "one two…");
}

#[test]
fn continue_images() {
    let mut entry = WatchState {
        id: "abc".into(),
        item_type: "episode".into(),
        ..Default::default()
    };
    assert_eq!(continue_image(&entry), "/api/media/abc/thumb");
    entry.item_type = "movie".into();
    assert_eq!(continue_image(&entry), "/api/media/abc/backdrop");
}
