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
        "browse.all_letters" => ("Wszystkie", "All"),
        "browse.audio" => ("Audio", "Audio"),
        "browse.films" => ("Filmy:", "Films:"),
        "browse.from_collection" => ("Z kolekcji", "From the collection"),
        "browse.original_title" => ("Tytuł oryginalny", "Original title"),
        "browse.subtitles" => ("Napisy", "Subtitles"),
        "browse.watched" => ("Obejrzane", "Watched"),
        "common.back" => ("Wstecz", "Back"),
        "common.loading" => ("Ładowanie…", "Loading…"),
        "common.retry" => ("Spróbuj ponownie", "Try again"),
        "detail.season_label" => ("Sezon {number}", "Season {number}"),
        "detail.seasons_title" => ("Sezony", "Seasons"),
        "details.director" => ("Reżyser", "Director"),
        "details.genres" => ("Gatunki", "Genres"),
        "details.studios" => ("Wytwórnie", "Studios"),
        "details.writers" => ("Scenariusz", "Writers"),
        "home.badge_new_episodes" => ("Nowe odcinki", "New Episodes"),
        "home.badge_new_movie" => ("Nowość", "New"),
        "home.badge_new_season" => ("Nowy sezon", "New Season"),
        "home.badge_new_series" => ("Nowy serial", "New Series"),
        "home.empty_title" => ("Twoja biblioteka jest pusta", "Your library is empty"),
        "home.episode_short" => ("S{season}:O{episode}", "S{season}:E{episode}"),
        "home.minutes_left" => ("Zostało {minutes} min", "{minutes} min left"),
        "home.more_info" => ("Więcej informacji", "More Info"),
        "home.play" => ("Odtwórz", "Play"),
        "player.start_over" => ("Od początku", "Start over"),
        "player.unavailable" => (
            "Odtwarzacz jest niedostępny (brak libmpv).",
            "The player is unavailable (libmpv is missing).",
        ),
        "player.failed" => ("Nie udało się odtworzyć:", "Playback failed:"),
        "player.start_failed" => (
            "Nie udało się uruchomić odtwarzacza:",
            "The player could not start:",
        ),
        "player.buffering" => ("Buforowanie…", "Buffering…"),
        "player.subtitles_off" => ("Wyłączone", "Off"),
        "player.external" => ("plik", "file"),
        "player.forced" => ("wymuszone", "forced"),
        "player.next_episode" => (
            "Następny odcinek: S{season} E{episode}",
            "Next episode: S{season} E{episode}",
        ),
        "player.next_in" => ("Start za {seconds} s", "Starts in {seconds} s"),
        "player.play_next" => ("Odtwórz teraz", "Play now"),
        "player.cancel" => ("Anuluj", "Cancel"),
        "home.row_continue" => ("Oglądaj dalej", "Continue Watching"),
        "home.row_popular" => ("Popularne teraz", "Popular Now"),
        "home.row_recently_added" => ("Ostatnio dodane", "Recently Added"),
        "home.row_recommended" => ("Polecane dla Ciebie", "Recommended For You"),
        "home.row_top10" => ("Top 10 dzisiaj", "Top 10 Today"),
        "home.type_movie" => ("Film", "Movie"),
        "home.type_series" => ("Serial", "Series"),
        "library.all_items_title" => ("Wszystkie — {name}", "All — {name}"),
        "library.empty" => (
            "Ta biblioteka jest jeszcze pusta.",
            "This library doesn't have anything in it yet.",
        ),
        "library.next" => ("Następna strona", "Next page"),
        "library.prev" => ("Poprzednia strona", "Previous page"),
        "library.row_popular" => ("Popularne teraz — {name}", "Popular Now — {name}"),
        "library.row_recently_added" => ("Ostatnio dodane — {name}", "Recently Added — {name}"),
        "library.row_recommended" => (
            "Polecane dla Ciebie — {name}",
            "Recommended For You — {name}",
        ),
        "library.showing_range" => ("{from}–{to} z {total}", "{from}–{to} of {total}"),
        "library.sort_recent" => ("Najpierw najnowsze", "Newest first"),
        "library.sort_title_asc" => ("Tytuł A-Z", "Title A-Z"),
        "library.sort_title_desc" => ("Tytuł Z-A", "Title Z-A"),
        "nav.home" => ("Strona główna", "Home"),
        "people.cast_title" => ("Obsada i ekipa", "Cast & crew"),
        "search.collections" => ("Kolekcje", "Collections"),
        "search.episodes" => ("Odcinki", "Episodes"),
        "search.hint" => ("Wpisz co najmniej 2 znaki.", "Type at least 2 characters."),
        "search.movies" => ("Filmy", "Movies"),
        "search.nothing" => (
            "Nic nie znaleziono dla „{query}”.",
            "Nothing found for “{query}”.",
        ),
        "search.people" => ("Osoby", "People"),
        "search.placeholder" => (
            "Filmy, seriale, odcinki, osoby…",
            "Films, series, episodes, people…",
        ),
        "search.searching" => ("Szukam…", "Searching…"),
        "search.series" => ("Seriale", "Series"),
        "search.title" => ("Szukaj", "Search"),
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
        "nav.settings" => ("Ustawienia", "Settings"),
        "nav.my_list" => ("Moja lista", "My list"),
        "settings.playback" => ("Odtwarzanie", "Playback"),
        "settings.app" => ("Aplikacja", "Application"),
        "settings.audio_languages" => ("Preferowane języki dźwięku", "Preferred audio languages"),
        "settings.subtitle_languages" => {
            ("Preferowane języki napisów", "Preferred subtitle languages")
        }
        "settings.languages_hint" => (
            "Kody ISO 639 po przecinku, w kolejności, np. pol,eng.",
            "ISO 639 codes separated by commas, in order, e.g. eng,pol.",
        ),
        "settings.subtitles" => ("Napisy", "Subtitles"),
        "settings.subs_auto" => ("Jak w pliku", "As in the file"),
        "settings.subs_always" => ("Zawsze", "Always"),
        "settings.subs_forced" => ("Tylko wymuszone", "Forced only"),
        "settings.subs_off" => ("Wyłączone", "Off"),
        "settings.quality" => ("Jakość wideo", "Video quality"),
        "settings.quality_original" => ("Oryginalna", "Original"),
        "settings.autoplay_next" => (
            "Automatycznie odtwarzaj następny odcinek",
            "Play the next episode automatically",
        ),
        "settings.hardware_decoding" => ("Dekodowanie sprzętowe", "Hardware decoding"),
        "settings.renderer" => ("Renderer interfejsu", "Interface renderer"),
        "settings.renderer_auto" => ("Automatyczny", "Automatic"),
        "settings.renderer_gpu" => ("GPU", "GPU"),
        "settings.renderer_software" => ("Programowy", "Software"),
        "settings.renderer_hint" => (
            "Programowy zużywa mniej pamięci, GPU płynniej przewija. Zmiana działa po ponownym uruchomieniu.",
            "Software uses less memory, GPU scrolls more smoothly. Applies after a restart.",
        ),
        "settings.check_updates" => (
            "Sprawdzaj aktualizacje przy starcie",
            "Check for updates at start",
        ),
        "settings.auto_update" => (
            "Pobieraj i instaluj aktualizacje automatycznie",
            "Download and install updates automatically",
        ),
        "settings.auto_update_hint" => (
            "Nowa wersja pobiera się w tle i instaluje przy zamknięciu programu.",
            "A new version downloads in the background and installs when the app closes.",
        ),
        "settings.restart_needed" => (
            "Uruchom aplikację ponownie, aby zmienić renderer.",
            "Restart the application to change the renderer.",
        ),
        "item.watched" => ("Obejrzane", "Watched"),
        "item.mark_watched" => ("Oznacz jako obejrzane", "Mark as watched"),
        "item.favorite" => ("Na mojej liście", "On my list"),
        "item.add_favorite" => ("Dodaj do mojej listy", "Add to my list"),
        "item.season_watched" => ("Oznacz sezon jako obejrzany", "Mark season as watched"),
        "item.chapters" => ("Rozdziały", "Chapters"),
        "item.chapter" => ("Rozdział", "Chapter"),
        "my_list.title" => ("Moja lista", "My list"),
        "my_list.empty" => (
            "Twoja lista jest pusta. Dodaj filmy i seriale przyciskiem serca.",
            "Your list is empty. Add films and series with the heart button.",
        ),
        "person.born" => ("Urodzony(a)", "Born"),
        "person.died" => ("Zmarł(a)", "Died"),
        "person.age" => ("wiek", "age"),
        "person.filmography" => ("Filmografia", "Filmography"),
        "person.as" => ("jako", "as"),
        "music.albums" => ("Albumy", "Albums"),
        "music.artists" => ("Wykonawcy", "Artists"),
        "music.tracks" => ("Utwory", "Tracks"),
        "music.playlists" => ("Playlisty", "Playlists"),
        "music.liked" => ("Polubione", "Liked"),
        "music.genres" => ("Gatunki", "Genres"),
        "profile.title" => ("Profil", "Profile"),
        "profile.change_avatar" => ("Zmień awatar", "Change avatar"),
        "profile.remove_avatar" => ("Usuń awatar", "Remove avatar"),
        "profile.avatar_hint" => (
            "JPEG, PNG, WebP lub GIF, do 10 MB. Awatar widać też w panelu WWW.",
            "JPEG, PNG, WebP or GIF, up to 10 MB. The avatar also shows in the web panel.",
        ),
        "profile.avatar_too_large" => (
            "Obraz jest większy niż 10 MB.",
            "The picture is larger than 10 MB.",
        ),
        "profile.avatar_bad_type" => (
            "To nie jest obraz JPEG, PNG, WebP ani GIF.",
            "This is not a JPEG, PNG, WebP or GIF picture.",
        ),
        "settings.ui_language" => ("Język interfejsu", "Interface language"),
        "settings.ui_language_auto" => ("Automatycznie", "Automatic"),
        "settings.ui_language_hint" => (
            "Automatycznie: język konta na serwerze, a bez logowania język systemu. Wybrany język zapisuje się też na koncie.",
            "Automatic: the account's language on the server, or the system language when not signed in. A chosen language is also saved to the account.",
        ),
        "music.new_playlist" => ("Nowa playlista", "New playlist"),
        "music.playlist_name" => ("Nazwa playlisty", "Playlist name"),
        "music.create" => ("Utwórz", "Create"),
        "music.rename" => ("Zmień nazwę", "Rename"),
        "music.delete_playlist" => ("Usuń playlistę", "Delete playlist"),
        "music.delete_playlist_confirm" => ("Na pewno usunąć?", "Delete it for good?"),
        "music.playlist_empty" => (
            "Playlista jest pusta. Dodaj utwory przyciskiem + przy utworze.",
            "The playlist is empty. Add tracks with the + button next to a track.",
        ),
        "music.add_to_playlist" => ("Dodaj do playlisty", "Add to playlist"),
        "music.added_to" => ("Dodano do playlisty", "Added to playlist"),
        "music.repeat_off" => ("Powtarzanie: wyłączone", "Repeat: off"),
        "music.repeat_all" => ("Powtarzanie: wszystko", "Repeat: all"),
        "music.repeat_one" => ("Powtarzanie: jeden utwór", "Repeat: one track"),
        "downloads.title" => ("Pobrane", "Downloads"),
        "downloads.download" => ("Pobierz", "Download"),
        "downloads.downloaded" => ("Pobrane", "Downloaded"),
        "downloads.downloading" => ("Pobieranie…", "Downloading…"),
        "downloads.season" => ("Pobierz sezon", "Download season"),
        "downloads.open_folder" => ("Otwórz folder", "Open folder"),
        "downloads.folder" => ("Folder:", "Folder:"),
        "downloads.empty" => (
            "Nic tu jeszcze nie ma. Pobierz film albo odcinek przyciskiem „Pobierz” na jego stronie, a obejrzysz go bez połączenia z serwerem.",
            "Nothing here yet. Download a film or an episode with the Download button on its page to watch it without the server.",
        ),
        "downloads.failed" => ("Przerwane", "Interrupted"),
        "downloads.paused" => ("Wstrzymane", "Paused"),
        "downloads.sign_in_to_resume" => {
            ("Aby wznowić, otwórz serwer", "To resume, open the server")
        }
        "downloads.pause" => ("Wstrzymaj", "Pause"),
        "downloads.resume" => ("Wznów", "Resume"),
        "music.play_all" => ("Odtwórz wszystko", "Play all"),
        "music.shuffle" => ("Losowo", "Shuffle"),
        "music.top_tracks" => ("Popularne utwory", "Top tracks"),
        "music.appears_on" => ("Występuje też na", "Appears on"),
        "music.albums_count" => ("albumów", "albums"),
        "music.tracks_count" => ("utworów", "tracks"),
        "music.empty" => ("Nic tu nie ma.", "Nothing here."),
        "music.filter" => ("Szukaj w bibliotece", "Search the library"),
        "music.queue" => ("Kolejka", "Queue"),
        "music.lyrics" => ("Tekst", "Lyrics"),
        "music.no_lyrics" => ("Brak tekstu dla tego utworu.", "No lyrics for this track."),
        "music.like" => ("Polub", "Like"),
        "music.add_to_queue" => ("Dodaj do kolejki", "Add to queue"),
        "music.now_playing" => ("Teraz gra", "Now playing"),
        "music.player_failed" => (
            "Nie udało się odtworzyć utworu:",
            "Could not play the track:",
        ),
        "nav.about" => ("O aplikacji", "About"),
        "about.version" => ("Wersja", "Version"),
        "about.privacy" => (
            "Aplikacja łączy się wyłącznie z wybranym serwerem i z GitHubem, by sprawdzać aktualizacje (można wyłączyć w ustawieniach). Brak telemetrii.",
            "The app connects only to the server you choose, and to GitHub to check for updates (can be turned off in the settings). No telemetry.",
        ),
        "about.check_updates" => ("Sprawdź aktualizacje", "Check for updates"),
        "about.updates_hint" => (
            "Sprawdza listę wydań na GitHubie.",
            "Looks at the list of releases on GitHub.",
        ),
        "about.updates_checking" => ("Sprawdzanie…", "Checking…"),
        "about.up_to_date" => ("Masz najnowszą wersję.", "You have the latest version."),
        "about.update_available" => ("Dostępna jest nowa wersja:", "A new version is available:"),
        "about.download_update" => (
            "Pobierz ze strony wydania",
            "Download from the release page",
        ),
        "about.install_update" => ("Pobierz i zainstaluj", "Download and install"),
        "about.update_downloading" => ("Pobieranie wersji", "Downloading version"),
        "about.update_ready" => (
            "Aktualizacja gotowa, zainstaluje się przy zamknięciu programu:",
            "Update ready, it installs when the app closes:",
        ),
        "about.restart_update" => ("Uruchom ponownie i zaktualizuj", "Restart and update"),
        "about.update_failed" => (
            "Nie udało się sprawdzić aktualizacji.",
            "Could not check for updates.",
        ),
        "about.player_checking" => ("Sprawdzanie odtwarzacza…", "Checking the player…"),
        "about.player_ok" => ("Odtwarzacz gotowy", "Player ready"),
        "about.player_missing" => (
            "Odtwarzacz wideo jest niedostępny. Przeglądanie działa, ale odtwarzanie nie.",
            "The video player is unavailable. Browsing works, playback does not.",
        ),
        "home.row_continue_listening" => ("Kontynuuj słuchanie", "Continue listening"),
        "home.row_continue_reading" => ("Kontynuuj czytanie", "Continue reading"),
        "books.filter_all" => ("Wszystkie", "All"),
        "books.filter_in_progress" => ("W trakcie", "In progress"),
        "books.filter_unheard" => ("Nieprzesłuchane", "Not heard"),
        "books.filter_heard" => ("Przesłuchane", "Heard"),
        "books.filter_unread" => ("Nieczytane", "Unread"),
        "books.filter_read" => ("Przeczytane", "Read"),
        "books.sort" => ("Sortuj", "Sort"),
        "books.sort_title" => ("Tytuł", "Title"),
        "books.sort_author" => ("Autor", "Author"),
        "books.sort_series" => ("Seria", "Series"),
        "books.sort_recent" => ("Ostatnio dodane", "Recently added"),
        "books.sort_listened" => ("Ostatnio słuchane", "Recently listened"),
        "books.sort_read" => ("Ostatnio czytane", "Recently read"),
        "books.search_audio" => (
            "Szukaj tytułu, autora, lektora",
            "Search title, author, narrator",
        ),
        "books.search_ebook" => (
            "Szukaj tytułu, autora, serii",
            "Search title, author, series",
        ),
        "books.empty_audio" => (
            "Ta biblioteka nie ma jeszcze audiobooków.",
            "This library has no audiobooks yet.",
        ),
        "books.empty_ebook" => (
            "Ta biblioteka nie ma jeszcze e-booków.",
            "This library has no e-books yet.",
        ),
        "books.no_results" => (
            "Nic nie pasuje do wybranych filtrów.",
            "Nothing matches the filters.",
        ),
        "books.author" => ("Autor", "Author"),
        "books.narrator" => ("Lektor", "Narrator"),
        "books.series" => ("Seria", "Series"),
        "books.year" => ("Rok", "Year"),
        "books.length" => ("Czas", "Length"),
        "books.position" => ("Miejsce", "Position"),
        "books.publisher" => ("Wydawca", "Publisher"),
        "books.progress" => ("Przeczytano", "Read"),
        "books.listen" => ("Słuchaj", "Listen"),
        "books.continue_listening" => ("Słuchaj dalej", "Continue listening"),
        "books.from_start" => ("Od początku", "From the start"),
        "books.mark_heard" => ("Oznacz jako przesłuchane", "Mark as heard"),
        "books.unmark_heard" => ("Oznacz jako nieprzesłuchane", "Mark as not heard"),
        "books.read" => ("Czytaj", "Read"),
        "books.continue_reading" => ("Czytaj dalej", "Continue reading"),
        "books.read_converted" => ("Czytaj (konwersja)", "Read (converted)"),
        "books.open_pdf" => ("Otwórz w przeglądarce PDF", "Open in the PDF viewer"),
        "books.mark_read" => ("Oznacz jako przeczytane", "Mark as read"),
        "books.unmark_read" => ("Oznacz jako nieprzeczytane", "Mark as unread"),
        "books.download" => ("Pobierz", "Download"),
        "books.saved" => ("Zapisano:", "Saved:"),
        "books.download_failed" => (
            "Nie udało się pobrać pliku:",
            "Could not download the file:",
        ),
        "books.formats" => ("Formaty", "Formats"),
        "books.chapters" => ("Rozdziały", "Chapters"),
        "books.no_chapters" => ("Brak rozdziałów.", "No chapters."),
        "books.bookmarks" => ("Zakładki", "Bookmarks"),
        "books.no_bookmarks" => ("Brak zakładek.", "No bookmarks."),
        "books.add_bookmark" => ("Zakładka w", "Bookmark at"),
        "books.no_files" => (
            "Ten audiobook nie ma plików.",
            "This audiobook has no files.",
        ),
        "reader.loading" => ("Wczytywanie książki…", "Loading the book…"),
        "reader.load_failed" => ("Nie udało się wczytać książki.", "Could not load the book."),
        "reader.page_failed" => ("Nie udało się wczytać strony:", "Could not load the page:"),
        "reader.chapter" => ("Rozdział", "Chapter"),
        "reader.toc" => ("Spis treści", "Contents"),
        "reader.previous_chapter" => ("Poprzedni rozdział", "Previous chapter"),
        "reader.next_chapter" => ("Następny rozdział", "Next chapter"),
        _ => (key, key),
    };
    match lang {
        Lang::Pl => pair.0,
        Lang::En => pair.1,
    }
}
