//! The settings section of the "Settings and about" screen (M6). Every
//! change is saved at once (`settings.json`, see `lisek_storage::Settings`).

use iced::widget::{Row, button, column, pick_list, row, text, toggler};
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

/// Languages offered in the preference lists: ISO 639-2 code (what the
/// player matches) and the name in that language.
const LANGUAGES: [(&str, &str); 14] = [
    ("pol", "Polski"),
    ("eng", "English"),
    ("deu", "Deutsch"),
    ("fra", "Français"),
    ("spa", "Español"),
    ("ita", "Italiano"),
    ("por", "Português"),
    ("nld", "Nederlands"),
    ("ces", "Čeština"),
    ("ukr", "Українська"),
    ("rus", "Русский"),
    ("jpn", "日本語"),
    ("kor", "한국어"),
    ("zho", "中文"),
];

/// An entry of a language list: a code, or none (empty code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LangChoice {
    code: String,
    label: String,
}

impl std::fmt::Display for LangChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// First and second choice from lists instead of typed ISO codes. The
/// setting stays a comma list, so codes after the second are kept.
fn language_lists<'a>(
    lang: Lang,
    title: &'a str,
    current: &str,
    change: fn(String) -> Change,
) -> Element<'a, Change> {
    let codes: Vec<String> = current
        .split(',')
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty())
        .collect();
    let mut options = vec![LangChoice {
        code: String::new(),
        label: tr(lang, "settings.language_none").to_owned(),
    }];
    options.extend(LANGUAGES.iter().map(|(code, name)| LangChoice {
        code: (*code).to_owned(),
        label: (*name).to_owned(),
    }));
    // A code typed in an older version stays visible and selected.
    for code in codes.iter().take(2) {
        if !options.iter().any(|o| &o.code == code) {
            options.push(LangChoice {
                code: code.clone(),
                label: code.clone(),
            });
        }
    }
    let at = |i: usize| codes.get(i).cloned().unwrap_or_default();
    let selected = |code: String| options.iter().find(|o| o.code == code).cloned();
    let join = move |first: String, second: String, rest: Vec<String>| {
        let mut all: Vec<String> = Vec::new();
        for code in std::iter::once(first)
            .chain(std::iter::once(second))
            .chain(rest)
        {
            if !code.is_empty() && !all.contains(&code) {
                all.push(code);
            }
        }
        change(all.join(","))
    };
    let rest: Vec<String> = codes.iter().skip(2).cloned().collect();
    let (first, second) = (at(0), at(1));
    let first_list = {
        let (second, rest) = (second.clone(), rest.clone());
        pick_list(
            options.clone(),
            selected(first.clone()),
            move |c: LangChoice| join(c.code, second.clone(), rest.clone()),
        )
    };
    let second_list = {
        let (first, rest) = (first.clone(), rest.clone());
        pick_list(
            options.clone(),
            selected(second.clone()),
            move |c: LangChoice| join(first.clone(), c.code, rest.clone()),
        )
    };
    let small = |key| text(tr(lang, key)).size(font::XS).color(color::TEXT_MUTED);
    column![
        label(title),
        row![
            column![
                small("settings.language_first"),
                first_list
                    .text_size(font::SM)
                    .padding(gap::S2)
                    .width(Length::Fill)
                    .style(style::pick_list),
            ]
            .spacing(gap::S1)
            .width(Length::Fill),
            column![
                small("settings.language_second"),
                second_list
                    .text_size(font::SM)
                    .padding(gap::S2)
                    .width(Length::Fill)
                    .style(style::pick_list),
            ]
            .spacing(gap::S1)
            .width(Length::Fill),
        ]
        .spacing(gap::S3),
    ]
    .spacing(gap::S2)
    .into()
}

/// The playback card of the settings screen.
pub fn playback<'a>(lang: Lang, settings: &'a Settings) -> Element<'a, Change> {
    let t = |key| tr(lang, key);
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
    column![
        language_lists(
            lang,
            t("settings.audio_languages"),
            &settings.audio_languages,
            Change::AudioLanguages
        ),
        language_lists(
            lang,
            t("settings.subtitle_languages"),
            &settings.subtitle_languages,
            Change::SubtitleLanguages
        ),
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
    ]
    .spacing(gap::S4)
    .width(Length::Fill)
    .into()
}

/// The application card of the settings screen.
pub fn application<'a>(lang: Lang, settings: &'a Settings) -> Element<'a, Change> {
    let t = |key| tr(lang, key);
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
