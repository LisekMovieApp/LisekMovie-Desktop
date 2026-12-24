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
fn file_sizes_match_web() {
    use super::widgets::file_size;
    assert_eq!(file_size(0), "0 B");
    assert_eq!(file_size(4_310_000_000), "4.3 GB");
    assert_eq!(file_size(734_000_000), "734 MB");
}

#[test]
fn remaining_minutes_match_web() {
    use super::widgets::minutes_left;
    assert_eq!(minutes_left(150.0, 1.0), 2);
    assert_eq!(minutes_left(151.0, 1.0), 3);
    assert_eq!(minutes_left(10.0, 12.0), 1);
}

#[test]
fn continue_images() {
    let mut entry = WatchState {
        id: "abc".into(),
        item_type: "episode".into(),
        ..Default::default()
    };
    assert_eq!(continue_image(&entry), "/api/media/abc/backdrop");
    entry.item_type = "movie".into();
    assert_eq!(continue_image(&entry), "/api/media/abc/backdrop");
}

#[test]
fn long_lines_end_with_an_ellipsis() {
    use super::widgets::fit_line;
    assert_eq!(fit_line("Vinci", 14.0, 200.0), "Vinci");
    let cut = fit_line(
        "Bardzo długi tytuł filmu, który się nie mieści",
        14.0,
        160.0,
    );
    assert!(
        cut.ends_with('…') && cut.starts_with("Bardzo długi"),
        "{cut}"
    );
    assert!(cut.chars().count() < 30, "{cut}");
}
