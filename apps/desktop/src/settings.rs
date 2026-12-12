//! The settings section of the "Settings and about" screen (M6). Every
//! change is saved at once (`settings.json`, see `lisek_storage::Settings`).

use iced::widget::{Row, button, column, row, text, text_input, toggler};
use iced::{Alignment, Element, Length, Padding};

use lisek_storage::{Quality, RendererChoice, Settings, SubtitleMode, UiLanguage};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{style, widget};

use crate::i18n::{Lang, tr};

/// A change of one setting.
#[derive(Debug, Clone)]
pub enum Change {
    AudioLanguages(String),
    SubtitleLanguages(String),
    SubtitleMode(SubtitleMode),
    Quality(Quality),
    HardwareDecoding(bool),
    AutoplayNext(bool),
    Renderer(RendererChoice),
    CheckUpdates(bool),
    AutoUpdate(bool),
    /// Interface language (the app also saves it to the account).
    UiLanguage(UiLanguage),
}

/// Applies a change. Returns whether it only takes effect after a restart.
pub fn apply(settings: &mut Settings, change: Change) -> bool {
    match change {
        Change::AudioLanguages(v) => settings.audio_languages = v,
        Change::SubtitleLanguages(v) => settings.subtitle_languages = v,
        Change::SubtitleMode(v) => settings.subtitle_mode = v,
        Change::Quality(v) => settings.quality = v,
        Change::HardwareDecoding(v) => settings.hardware_decoding = v,
        Change::AutoplayNext(v) => settings.autoplay_next = v,
        Change::Renderer(v) => {
            let restart = settings.renderer != v;
            settings.renderer = v;
            return restart;
        }
        Change::CheckUpdates(v) => settings.check_updates = v,
        Change::AutoUpdate(v) => settings.auto_update = v,
        Change::UiLanguage(v) => settings.ui_language = v,
    }
    false
}

/// The settings form.
pub fn view<'a>(lang: Lang, settings: &'a Settings) -> Element<'a, Change> {
    let t = |key| tr(lang, key);
    let languages = column![
        label(t("settings.audio_languages")),
        text_input("pol,eng", &settings.audio_languages)
            .on_input(Change::AudioLanguages)
            .style(style::input)
            .padding(gap::S2)
            .size(font::SM),
        label(t("settings.subtitle_languages")),
        text_input("pol,eng", &settings.subtitle_languages)
            .on_input(Change::SubtitleLanguages)
            .style(style::input)
            .padding(gap::S2)
            .size(font::SM),
        widget::muted(t("settings.languages_hint")),
    ]
    .spacing(gap::S2);

    let subtitles = choices(
        t("settings.subtitles"),
        [
            (SubtitleMode::Auto, t("settings.subs_auto")),
            (SubtitleMode::Always, t("settings.subs_always")),
            (SubtitleMode::ForcedOnly, t("settings.subs_forced")),
            (SubtitleMode::Off, t("settings.subs_off")),
        ],
        settings.subtitle_mode,
        Change::SubtitleMode,
    );
    let quality = choices(
        t("settings.quality"),
        [
            (Quality::Original, t("settings.quality_original")),
            (Quality::P1080, "1080p"),
            (Quality::P720, "720p"),
            (Quality::P480, "480p"),
        ],
        settings.quality,
        Change::Quality,
    );
    let renderer = choices(
        t("settings.renderer"),
        [
            (RendererChoice::Auto, t("settings.renderer_auto")),
            (RendererChoice::Gpu, t("settings.renderer_gpu")),
            (RendererChoice::Software, t("settings.renderer_software")),
        ],
        settings.renderer,
        Change::Renderer,
    );

    column![
        widget::section_title(t("settings.playback")),
        languages,
        subtitles,
        quality,
        switch(
            t("settings.autoplay_next"),
            settings.autoplay_next,
            Change::AutoplayNext
        ),
        switch(
            t("settings.hardware_decoding"),
            settings.hardware_decoding,
            Change::HardwareDecoding
        ),
        widget::section_title(t("settings.app")),
        choices(
            t("settings.ui_language"),
            [
                (UiLanguage::Auto, t("settings.ui_language_auto")),
                (UiLanguage::Pl, "Polski"),
                (UiLanguage::En, "English"),
            ],
            settings.ui_language,
            Change::UiLanguage,
        ),
        widget::muted(t("settings.ui_language_hint")),
        renderer,
        widget::muted(t("settings.renderer_hint")),
        switch(
            t("settings.check_updates"),
            settings.check_updates,
            Change::CheckUpdates
        ),
        switch(
            t("settings.auto_update"),
            settings.check_updates && settings.auto_update,
            Change::AutoUpdate
        ),
        widget::muted(t("settings.auto_update_hint")),
    ]
    .spacing(gap::S4)
    .width(Length::Fill)
    .into()
}

fn label<'a>(value: &'a str) -> Element<'a, Change> {
    text(value).size(font::SM).color(color::TEXT_BODY).into()
}

fn switch<'a>(
    value: &'a str,
    on: bool,
    change: impl Fn(bool) -> Change + 'a,
) -> Element<'a, Change> {
    row![
        text(value)
            .size(font::SM)
            .color(color::TEXT_BODY)
            .width(Length::Fill),
        toggler(on).on_toggle(change),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn choices<'a, T: Copy + PartialEq + 'a, const N: usize>(
    title: &'a str,
    options: [(T, &'a str); N],
    current: T,
    change: impl Fn(T) -> Change + 'a,
) -> Element<'a, Change> {
    let mut chips = Row::new().spacing(gap::S2);
    for (value, name) in options {
        chips = chips.push(
            button(text(name).size(font::SM))
                .padding(Padding::from([gap::S1, gap::S3]))
                .style(style::button_chip(value == current))
                .on_press(change(value)),
        );
    }
    column![label(title), chips.wrap()].spacing(gap::S2).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_change_needs_restart() {
        let mut s = Settings::default();
        assert!(!apply(&mut s, Change::Quality(Quality::P720)));
        assert_eq!(s.quality, Quality::P720);
        assert!(apply(&mut s, Change::Renderer(RendererChoice::Software)));
        assert!(!apply(&mut s, Change::Renderer(RendererChoice::Software)));
    }
}
