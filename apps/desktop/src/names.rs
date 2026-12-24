//! Names of languages, tracks and roles, the same on every screen.

use crate::i18n::{Lang, tr};

/// The Polish and English name of an ISO 639 language code.
fn language_names(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code.to_ascii_lowercase().as_str() {
        "pol" | "pl" => ("Polski", "Polish"),
        "eng" | "en" => ("Angielski", "English"),
        "ger" | "deu" | "de" => ("Niemiecki", "German"),
        "fre" | "fra" | "fr" => ("Francuski", "French"),
        "spa" | "es" => ("Hiszpański", "Spanish"),
        "ita" | "it" => ("Włoski", "Italian"),
        "por" | "pt" => ("Portugalski", "Portuguese"),
        "dut" | "nld" | "nl" => ("Holenderski", "Dutch"),
        "cze" | "ces" | "cs" => ("Czeski", "Czech"),
        "ukr" | "uk" => ("Ukraiński", "Ukrainian"),
        "rus" | "ru" => ("Rosyjski", "Russian"),
        "jpn" | "ja" => ("Japoński", "Japanese"),
        "kor" | "ko" => ("Koreański", "Korean"),
        "chi" | "zho" | "zh" => ("Chiński", "Chinese"),
        _ => return None,
    })
}

/// The name of an ISO 639 language code in the interface language.
pub fn language(lang: Lang, code: &str) -> String {
    match language_names(code) {
        Some((pl, _)) if matches!(lang, Lang::Pl) => pl.to_owned(),
        Some((_, en)) => en.to_owned(),
        None => code.to_owned(),
    }
}

/// "Polski" or "Francuski – SDH": a track's language, then its title when that
/// says more than the language. `None` when the track has neither.
pub fn track(lang: Lang, code: Option<&str>, title: Option<&str>) -> Option<String> {
    let code = code.map(str::trim).filter(|c| !c.is_empty() && *c != "und");
    let title = title.map(str::trim).filter(|t| !t.is_empty());
    match (code, title) {
        (Some(code), Some(title)) => {
            let title_key = title.to_lowercase();
            let repeats = title_key == code.to_lowercase()
                || language_names(code)
                    .is_some_and(|(pl, en)| [pl, en].iter().any(|n| n.to_lowercase() == title_key));
            let name = language(lang, code);
            Some(if repeats {
                name
            } else {
                format!("{name} – {title}")
            })
        }
        (Some(code), None) => Some(language(lang, code)),
        (None, title) => title.map(str::to_owned),
    }
}

/// "Reżyser" for `Director`; a role the app does not know stays as it is.
pub fn role(lang: Lang, role: &str) -> String {
    let key = match role.to_ascii_lowercase().as_str() {
        "actor" => "role.actor",
        "director" => "role.director",
        "writer" => "role.writer",
        "producer" => "role.producer",
        "composer" => "role.composer",
        _ => return role.to_owned(),
    };
    tr(lang, key).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_are_named_by_language_first() {
        let name = |code, title| track(Lang::Pl, code, title);
        assert_eq!(name(Some("pol"), None).as_deref(), Some("Polski"));
        assert_eq!(name(Some("pol"), Some("Polish")).as_deref(), Some("Polski"));
        assert_eq!(name(Some("pl"), Some("polski")).as_deref(), Some("Polski"));
        // A French track called "off" in Polish: not the same as no subtitles.
        assert_eq!(
            name(Some("fre"), Some("wył.")).as_deref(),
            Some("Francuski – wył.")
        );
        assert_eq!(name(None, Some("Lektor")).as_deref(), Some("Lektor"));
        assert_eq!(name(Some("und"), Some("")), None);
        assert_eq!(name(Some("xyz"), None).as_deref(), Some("xyz"));
        assert_eq!(
            track(Lang::En, Some("pol"), None).as_deref(),
            Some("Polish")
        );
    }

    #[test]
    fn roles_follow_the_interface_language() {
        assert_eq!(role(Lang::Pl, "Director"), "Reżyser");
        assert_eq!(role(Lang::En, "writer"), "Writer");
        assert_eq!(role(Lang::Pl, "Editor"), "Editor");
    }
}
