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
        "servers.connecting" => ("Łączenie…", "Connecting…"),
        "servers.not_ready" => (
            "Serwer działa, ale nie jest gotowy: dokończ konfigurację w panelu WWW albo sprawdź bazę danych.",
            "The server is running but not ready: finish the setup in the web panel or check its database.",
        ),
        "servers.invalid_address" => ("Nieprawidłowy adres:", "Invalid address:"),
        "servers.signed_in_as" => ("Zalogowano jako", "Signed in as"),
        "servers.signed_out" => ("Niezalogowany", "Not signed in"),
        "servers.unencrypted_badge" => ("Połączenie nieszyfrowane", "Unencrypted connection"),
        "security.unencrypted_title" => ("Połączenie nieszyfrowane", "Unencrypted connection"),
        "security.unencrypted_body" => (
            "Ten adres jest w internecie i używa http, a nie https. Hasło i to, co oglądasz, mogą zostać podejrzane po drodze. Używaj go tylko, jeśli wiesz, co robisz.",
            "This address is on the internet and uses http, not https. Your password and what you watch can be read on the way. Use it only if you know what you are doing.",
        ),
        "security.continue_anyway" => ("Kontynuuj mimo to", "Continue anyway"),
        "security.cert_untrusted_title" => {
            ("Nieznany certyfikat serwera", "Unknown server certificate")
        }
        "security.cert_untrusted_body" => (
            "System nie ufa certyfikatowi tego serwera. Tak bywa z serwerami domowymi z certyfikatem wystawionym samodzielnie. Zaufaj mu tylko, jeśli odcisk zgadza się z certyfikatem Twojego serwera.",
            "The system does not trust this server's certificate. This is common for home servers with a self-signed certificate. Trust it only if the fingerprint matches your server's certificate.",
        ),
        "security.cert_changed_title" => (
            "Certyfikat serwera się zmienił",
            "The server certificate has changed",
        ),
        "security.cert_changed_body" => (
            "Serwer przedstawia inny certyfikat niż ten, któremu zaufano wcześniej. Może to być odnowienie certyfikatu, ale też próba podszycia się pod serwer. Nie kontynuuj, jeśli nie zmieniałeś certyfikatu.",
            "The server presents a different certificate than the one trusted before. This can be a renewal, but also someone impersonating the server. Do not continue unless you changed the certificate.",
        ),
        "security.fingerprint" => ("Odcisk SHA-256", "SHA-256 fingerprint"),
        "security.fingerprint_old" => ("Zaufany wcześniej (SHA-256)", "Trusted before (SHA-256)"),
        "security.fingerprint_new" => ("Przedstawiony teraz (SHA-256)", "Presented now (SHA-256)"),
        "security.cert_compare_hint" => (
            "Odcisk sprawdzisz w przeglądarce (kłódka, szczegóły certyfikatu) albo w konfiguracji serwera lub serwera proxy.",
            "You can check the fingerprint in a browser (padlock, certificate details) or in the server or proxy configuration.",
        ),
        "security.trust" => ("Ufam temu certyfikatowi", "Trust this certificate"),
        "auth.sign_in" => ("Zaloguj się", "Sign in"),
        "auth.signing_in" => ("Logowanie…", "Signing in…"),
        "auth.sign_out" => ("Wyloguj", "Sign out"),
        "auth.username" => ("Nazwa użytkownika", "Username"),
        "auth.password" => ("Hasło", "Password"),
        "auth.fields_required" => (
            "Podaj nazwę użytkownika i hasło.",
            "Enter your username and password.",
        ),
        "auth.session_expired" => (
            "Sesja wygasła. Zaloguj się ponownie.",
            "Your session has expired. Please sign in again.",
        ),
        "auth.change_password" => ("Zmień hasło", "Change password"),
        "auth.change_password_required" => (
            "Administrator wymaga ustawienia nowego hasła przed dalszym korzystaniem.",
            "The administrator requires a new password before you continue.",
        ),
        "auth.current_password" => ("Obecne hasło", "Current password"),
        "auth.new_password" => ("Nowe hasło", "New password"),
        "auth.repeat_password" => ("Powtórz nowe hasło", "Repeat the new password"),
        "auth.passwords_differ" => (
            "Nowe hasła są puste albo się różnią.",
            "The new passwords are empty or do not match.",
        ),
        "auth.save_password" => ("Zapisz hasło", "Save password"),
        "home.checking_session" => ("Sprawdzanie sesji…", "Checking the session…"),
        "home.placeholder" => (
            "Biblioteki, wyszukiwanie i szczegóły pojawią się w kolejnej wersji.",
            "Libraries, search and details arrive in the next version.",
        ),
        "home.switch_server" => ("Zmień serwer", "Switch server"),
        "error.invalid_credentials" => (
            "Nieprawidłowa nazwa użytkownika lub hasło.",
            "Invalid username or password.",
        ),
        "error.rate_limited" => (
            "Zbyt wiele prób. Spróbuj ponownie za",
            "Too many attempts. Try again in",
        ),
        "error.forbidden" => ("Brak uprawnień.", "Not allowed."),
        "error.not_found" => ("Nie znaleziono.", "Not found."),
        "error.bad_request" => (
            "Serwer odrzucił żądanie.",
            "The server rejected the request.",
        ),
        "error.server_failure" => (
            "Błąd serwera. Spróbuj później.",
            "Server error. Try again later.",
        ),
        "error.connection" => (
            "Nie można połączyć się z serwerem. Sprawdź adres i sieć.",
            "Cannot reach the server. Check the address and the network.",
        ),
        "error.not_lisek" => (
            "Pod tym adresem nie ma serwera LisekMovie.",
            "There is no LisekMovie server at this address.",
        ),
        "error.generic" => ("Coś poszło nie tak.", "Something went wrong."),
        "storage.save_failed" => ("Nie udało się zapisać:", "Could not save:"),
        "storage.unavailable" => (
            "Nie można otworzyć folderu ustawień, serwery nie zostaną zapamiętane:",
            "Cannot open the settings folder, servers will not be saved:",
        ),
        "storage.no_keyring" => (
            "Brak systemowego sejfu haseł: logowanie zostanie zapamiętane tylko do zamknięcia aplikacji.",
            "No system keyring: sign-ins are kept only until the app closes.",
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
