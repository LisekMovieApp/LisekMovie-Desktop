//! Interface strings in Polish and English.
//!
//! Keys follow the web panel's i18n keys where the same text exists there
//! (`auth.sign_in`, `nav.home`, ...), so both clients use the same wording.
//! The full dictionaries of the web panel are imported in a later milestone.

/// Interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// Polski.
    Pl,
    /// English.
    En,
}

impl Lang {
    /// Language from `LISEK_LANG`, else the OS locale, else English.
    pub fn detect() -> Self {
        let raw = std::env::var("LISEK_LANG")
            .ok()
            .or_else(sys_locale::get_locale)
            .unwrap_or_default();
        if raw.to_ascii_lowercase().starts_with("pl") {
            Lang::Pl
        } else {
            Lang::En
        }
    }
}

/// Looks up `key`; unknown keys are returned as-is so a missing string is
/// visible instead of silently empty.
pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    let pair = match key {
        "app.name" => ("LisekMovie", "LisekMovie"),
        "servers.title" => ("Serwery", "Servers"),
        "servers.subtitle" => (
            "Wybierz serwer LisekMovie albo dodaj nowy.",
            "Choose a LisekMovie server or add a new one.",
        ),
        "servers.empty_title" => ("Nie dodano jeszcze serwera", "No server added yet"),
        "servers.empty_message" => (
            "Dodaj adres swojego serwera LisekMovie, np. 192.168.1.10:8096.",
            "Add the address of your LisekMovie server, e.g. 192.168.1.10:8096.",
        ),
        "servers.add" => ("Dodaj serwer", "Add server"),
        "servers.add_title" => ("Nowy serwer", "New server"),
        "servers.field_address" => ("Adres serwera", "Server address"),
        "servers.field_address_hint" => (
            "Adres URL lub IP, z portem i ścieżką, jeśli trzeba",
            "URL or IP, with port and path if needed",
        ),
        "servers.field_name" => ("Własna nazwa (opcjonalnie)", "Display name (optional)"),
        "servers.field_name_hint" => ("np. Dom", "e.g. Home"),
        "servers.save" => ("Zapisz", "Save"),
        "servers.address_required" => ("Podaj adres serwera.", "Enter the server address."),
        "servers.not_connected" => (
            "Test połączenia pojawi się w kolejnej wersji.",
            "Connection test arrives in a later version.",
        ),
        "common.cancel" => ("Anuluj", "Cancel"),
        "nav.about" => ("O aplikacji", "About"),
        "about.version" => ("Wersja", "Version"),
        "about.privacy" => (
            "Aplikacja łączy się wyłącznie z wybranym serwerem. Brak telemetrii.",
            "The app connects only to the server you choose. No telemetry.",
        ),
        "about.player_checking" => ("Sprawdzanie odtwarzacza…", "Checking the player…"),
        "about.player_ok" => ("Odtwarzacz gotowy", "Player ready"),
        "about.player_missing" => (
            "Odtwarzacz wideo jest niedostępny. Przeglądanie działa, ale odtwarzanie nie.",
            "The video player is unavailable. Browsing works, playback does not.",
        ),
        "common.back" => ("Wstecz", "Back"),
        _ => (key, key),
    };
    match lang {
        Lang::Pl => pair.0,
        Lang::En => pair.1,
    }
}
