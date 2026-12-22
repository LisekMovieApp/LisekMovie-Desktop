# Status klientów: Faza 49-K, 2026-12-22

Dla autora zadania „Faza 49-K” (aplikacje Desktop, Android / Android TV i iOS). Ten sam plik leży w `docs/`
każdego z trzech repozytoriów.

**W skrócie:** punkty 1–6 i 8 zadania są zrobione we wszystkich aplikacjach, których dotyczą. Kod leży na gałęzi
`faza-49-k` w każdym repozytorium. Nic nie jest połączone z `main` ani wydane (wyjątek: Desktop, uwaga na końcu
części „Decyzje”). Punkt 7 czeka na zmiany po stronie serwera. **Nic nie było jeszcze sprawdzone na prawdziwych
urządzeniach.**

## 1. RĘCZNIE DO ZROBIENIA

Przemek nie ma teraz dostępu do laptopa, więc te rzeczy czekają. **Jeśli chcesz, możesz je zrobić sam** (Przemek
się na to zgadza). Potrzebujesz prawa zapisu do repozytoriów, a przy punkcie A także miejsca na klucze.
Napisz mu, co bierzesz, żebyście nie robili tego samego dwa razy.

**Kto co może sprawdzić.** Przemek ze swojej strony może sprawdzić tylko wygląd i działanie aplikacji na:
- swoim prywatnym smartfonie z Androidem,
- emulatorze telefonu z Androidem,
- emulatorze Android TV.

**Wersję na iPhone'a musisz sprawdzić Ty**, bo to Ty masz iPhone'a (punkt C). Prawdziwego telewizora z Android TV i
pilotem Przemek nie ma na tej liście, więc jeśli Ty masz taki sprzęt, próba na nim bardzo się przyda.

| | Co | Ile trwa | Kto może | Czy blokuje wydanie |
|---|---|---|---|---|
| A | Dwa klucze podpisu dla Desktopu | 20 min | ta osoba, która będzie podpisywać wydania | tak, Desktop |
| B | Próba na telefonie z Androidem i Android TV | 1 h | Przemek (telefon, emulatory); prawdziwy telewizor: Ty, jeśli go masz | zalecane przed `main` |
| C | Próba na iPhonie | 1–2 h | Ty (potrzebny też komputer) | zalecane przed `main` |
| D | Próba Desktopu na Windows | 30 min | Ty albo Przemek, gdy wróci do laptopa | zalecane przed `main` |
| E | Niezatwierdzone zmiany iOS na dysku | 15 min | osoba, która ma tę kopię | nie |
| F | Połączenie gałęzi z `main` | 10 min | po próbach B–D, za zgodą Przemka | tak |
| G | Wydania | 30 min | po F | – |

### A. Klucze podpisu aktualizacji Desktopu
Pełny opis: `docs/RELEASE_SIGNING.md` w repozytorium Desktop.
1. Zainstaluj minisign (Windows: `winget install jedisct1.minisign`).
2. W folderze **poza repozytorium**:
   ```
   minisign -G -p lisek-main.pub  -s lisek-main.key
   minisign -G -p lisek-spare.pub -s lisek-spare.key
   ```
   Przy każdym ustaw inne hasło i zapisz je w menedżerze haseł.
3. Na gałęzi `faza-49-k` podmień dwa pliki **publiczne** i zatwierdź je:
   `assets/update-keys/main.pub` i `assets/update-keys/spare.pub`.
4. Pliki `.key` nigdy nie trafiają na GitHuba ani na czat. Główny klucz zostaje u osoby, która podpisuje wydania,
   zapasowy na osobnym pendrivie w innym miejscu. Jeśli zrobisz je Ty, ustal z Przemkiem, kto trzyma który, i przekaż
   klucz osobiście, na zaszyfrowanym nośniku. Utrata obu odcina zainstalowane aplikacje od aktualizacji.
5. Wybór wariantu: polecam **A** (podpis na własnym komputerze: `scripts/sign-release.ps1` albo `.sh`). Wariant **B**
   (podpis na GitHubie) opisuje `docs/reczne-kroki/podpis-w-github-actions.md`; tam trzeba ręcznie dopisać krok
   do `ci.yml`. Pozostałe workflow są już na gałęziach i niczego nie trzeba kopiować.

Dopóki kluczy nie ma, zadanie wydania celowo zatrzymuje się z błędem.

### B. Telefon z Androidem i Android TV
Emulator wystarczy do wyglądu, obsługi pilotem i zwykłego odtwarzania. Wyszukiwania serwera w sieci (krok 2) emulator
zwykle nie pokaże, bo działa za własną siecią; to trzeba sprawdzić na prawdziwym urządzeniu.

1. Wydanie próbne: `git checkout faza-49-k`, potem `./gradlew installDebug` przy podłączonym urządzeniu.
   Jeśli na urządzeniu jest wydana wersja, trzeba ją najpierw odinstalować (inny podpis). Znika wtedy zalogowanie i
   pobrane pliki, więc najlepiej użyć innego urządzenia albo emulatora.
2. Dodaj serwer: powinien sam pojawić się na liście znalezionych w sieci.
3. W panelu administratora włącz odtwarzanie na TV i wyślij każde polecenie z tabeli w części 4. Wiadomość ma się
   zamykać przyciskiem OK na pilocie.
4. Sprawdź, czy na ekranie głównym telewizora „Oglądaj dalej” nadal pokazuje plakaty (zmieniły się nazwy plików).
   Jeśli tak, można osobno spróbować `exported="false"` przy `ArtworkProvider` i sprawdzić to samo. Bez tej próby nie
   ruszałem `exported`.
5. Wspólne oglądanie: pokój na telefonie i na komputerze, pauza i przewijanie z obu stron.
6. Zostaw aplikację na ponad godzinę i na noc: ma pozostać zalogowana.

### C. iPhone (Ty)
1. Pobierz plik `.ipa` z ostatniego udanego przebiegu CI gałęzi `faza-49-k` (Actions → przebieg → Artifacts).
2. Zainstaluj go przez Sideloadly (opis w `README.md`, „Install on an iPhone”).
3. Przejdź listę `docs/TEST_IPHONE.pl.md` w repozytorium iOS.

### D. Desktop
1. `cargo run -p lisekmovie` na gałęzi `faza-49-k` albo paczka z przebiegu CI.
2. Sprawdź: wyszukiwanie serwera (zapora Windows może zapytać o zgodę), telewizję, zdalne polecenia, wspólne
   oglądanie, dwa okna aplikacji naraz przez ponad godzinę.

### E. Niezatwierdzone zmiany iOS
Audyt mówi o 10 zmienionych plikach w lokalnej kopii. Pracowałem z GitHuba i ich **nie widziałem**. W tej kopii uruchom
`git diff --ignore-space-at-eol --stat`. Pusty wynik oznacza same końce linii i nie ma czego ratować. Jeśli coś jest,
zapisz to na osobnej gałęzi (`git switch -c ios-lokalne`, potem commit). `RemoteImage.swift` i `PlaybackController.swift`
mocno się zmieniły, więc łączyć trzeba ręcznie.

### F. Połączenie z `main`
W każdym repozytorium czeka szkic pull requesta „Faza 49-K” z `faza-49-k` do `main`. Oznacz go jako gotowy, poczekaj na
zielone CI i połącz. Kolejność
dowolna, repozytoria od siebie nie zależą. Zrób to dopiero, gdy Przemek potwierdzi.

### G. Wydania
Desktop: po punkcie A nowa wersja, tag, podpis szkicu, „Publish release”. Android i iOS: jak dotychczas, wersja i tag.
Wersji nie podnosiłem i tagów nie tworzyłem.

### Po stronie serwera (dla Ciebie)
Propozycje z uzasadnieniem są w `proposals/SERVER_TODO.md` w repozytorium Desktop. Najważniejsze:
1. **P1-7:** 30–60 s tolerancji dla zużytego refresh tokenu. Dziś zgubiona odpowiedź kasuje sesję i trzeba się logować.
2. Wszystko z punktu 7 Twojego zadania.
3. **P1-3 nie jest zrobione:** `/api/me/list` i `/api/media/{id}/state` mają w OpenAPI nadal ogólny `Value`.
4. **P2-8:** pobieranie w MP4, bo iPhone nie otwiera MKV. **P2-9:** `ETag` przy pobieraniu. **P2-10:** Ogg Vorbis i
   Opus są oznaczane jako `native`, a iPhone nie gra plików Ogg.
5. Po zwykłej odnowie tokenu serwer wysyła na gnieździe powiadomień `signed_out`. Klienci to obchodzą
   (pytają `/api/auth/me` i łączą się ponownie), ale lepiej byłoby odróżniać odnowę od wylogowania.

## 2. Punkt po punkcie

„Sprawdzone” znaczy: testy automatyczne i CI. „Z serwerem” znaczy: także z prawdziwym serwerem zbudowanym w chmurze.

| Punkt | Desktop | Android / TV | iOS |
|---|---|---|---|
| 1a Kody błędów, odliczanie, zmiana hasła, brak pliku | sprawdzone | sprawdzone | sprawdzone |
| 1b Testy reguły http | – | sprawdzone | sprawdzone |
| 1c ArtworkProvider | – | sprawdzone, launcher TV nie | – |
| 1d Actions, SECURITY.md, SERVER_TODO | zrobione | zrobione | zrobione |
| 2 Odnawianie logowania | z serwerem | z serwerem | sprawdzone |
| 3 Zdalne sterowanie | sprawdzone | sprawdzone | sprawdzone |
| 4 Podpis aktualizacji | sprawdzone kluczami testowymi; czeka na klucze | – | – |
| 5 mDNS | sprawdzone | sprawdzone | sprawdzone (6.9) |
| 5 Stan pliku | sprawdzone | sprawdzone | nie ruszone (zadanie: Android i Desktop) |
| 6.1 `?w=` | było | było | sprawdzone |
| 6.2 Kod i QR | było | było | sprawdzone |
| 6.3 Trickplay | było | było | sprawdzone |
| 6.4 Muzyka | było | było | sprawdzone, dźwięk w symulatorze |
| 6.5 Audiobooki | było | było | sprawdzone |
| 6.6 E-booki | było | było | sprawdzone |
| 6.7 Pobieranie | było | było | sprawdzone; tylko MP4, M4V, MOV |
| 6.8 Telewizja | zrobione w 8 | było | sprawdzone |
| 7 Po zmianach serwera | czeka na serwer | czeka na serwer | czeka na serwer |
| 8 Telewizja, wspólne oglądanie | sprawdzone, wspólne z serwerem | wspólne sprawdzone | – |
| 8 Gry (odnośnik do `/games`) | zrobione | zrobione, telefon | zrobione |

Z punktu 7 gotowe jest zawczasu to, co się dało: 403 i 404 przy kanale dają komunikat zamiast błędu, a krótsza lista
kanałów niczego nie psuje. Dotychczasowe treści żądań `PUT …/progress` zostały bez zmian.

## 3. Funkcje po zmianach (jak tabela 2.3 audytu)

| Funkcja serwera | Desktop | Android / Android TV | iOS |
|---|---|---|---|
| `/api/client/hello`, nagłówki | tak | tak | tak |
| Logowanie kodem / QR | tak | tak | **tak** |
| Refresh tokeny | **tak** | **tak** | **tak** |
| Obrazy `?w=` | tak | tak | **tak** |
| Token mediów `media-token` | nie (nagłówki) | nie (nagłówki) | nie (nagłówki, bilety) |
| Muzyka / audiobooki / e-booki | tak | tak | **tak** |
| Trickplay | tak | tak | **tak** |
| Pobieranie offline | tak | tak | **tak, MP4 i MOV** |
| Telewizja i Live TV | **tak** | tak | **tak** |
| Zdalne sterowanie | **tak** | **tak** | **tak** |
| Gry | **odnośnik** | **odnośnik** (telefon) | **odnośnik** |
| SyncPlay | **tak** | **tak** | nie |
| Stan pliku | **tak** | **tak** | nie (jest komunikat o braku pliku) |
| mDNS | **tak** | **tak** | **tak** |

Pogrubione: doszło w tej fazie.

## 4. Polecenia zdalne

| Polecenie | Desktop | Android TV | Android, telefon | iOS |
|---|---|---|---|---|
| pause, resume, stop | tak | tak | tak | tak |
| seek | tak, bez telewizji | tak, bez telewizji | tak, bez telewizji | tak, bez telewizji |
| goto_home | tak | tak | tak | tak |
| message | tak | tak, OK zamyka | tak | tak |
| reload | tak | tak | tak | tak |

Polecenia przychodzą tylko przez zalogowane gniazdo własnej sesji. Nieznane są odrzucane, powtórzone pomijane, treść
wiadomości to zwykły tekst z limitem. Android i iOS trzymają połączenie tylko wtedy, gdy aplikacja jest na ekranie.

## 5. Sprostowania do audytu i zadania
- Audyt (tabela 2.3) podawał, że klienci mają refresh tokeny. Nie miał ich żaden, tak jak zauważa Twoje zadanie.
- Zmiana hasła to na serwerze `POST /api/auth/password`, nie `PUT`.
- P1-3 (typy w OpenAPI) nie jest zrobione, patrz część 1.
- Pobieranie oddaje zawsze plik oryginalny, więc na iPhonie działa tylko dla formatów, które iOS umie otworzyć.
- SHA akcji GitHub dało się sprawdzić przez API, więc są przypięte.

## 6. Wyniki testów

| | Komenda | Wynik |
|---|---|---|
| Desktop | `cargo test --workspace` | kod 0; 221 testów przeszło, 1 pominięty (wymaga internetu) |
| Desktop | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt` | kod 0 |
| Desktop | CI, 6 platform (commit 5419030) | wszystkie zadania zielone, także macOS ARM (trzecia próba, wcześniej GitHub nie miał maszyn) |
| Android | CI: testy jednostkowe (104), lint, build debug (commit 8036c7d) | kod 0 |
| iOS | CI: build, testy w symulatorze, paczka `.ipa` (commit c456e55) | kod 0; 61 testów przeszło |

Pliki każdej gałęzi: `git diff --stat main...faza-49-k`. Commity są małe, po jednym na funkcję, z opisem po angielsku.

## 7. Decyzje podjęte samodzielnie
- **iOS, własny odtwarzacz.** Systemowy nie pokazuje miniatur na pasku, więc aplikacja ma swoje przyciski. W
  ustawieniach można wrócić do systemowego.
- **iOS, muzyka** idzie przez własny moduł wczytywania, żeby token sesji był w nagłówku, a nie w adresie.
- **iOS, książki:** skrypty z książki są wyłączone i nic nie jest ładowane spoza niej. MOBI i podobne otwierają się
  tylko wtedy, gdy serwer umie je zamienić na EPUB.
- **Desktop:** token, refresh token i czas ważności to jeden wpis w pęku kluczy; stare sesje przechodzą bez
  wylogowania. Odnowę między oknami pilnuje blokada pliku.
- **Wydania Desktopu** powstają jako szkice, dopóki nie zostaną podpisane.
- **mDNS** jest tylko podpowiedzią: adresy publiczne są odrzucane, a serwer musi potwierdzić się przez
  `/api/client/hello`.
- **Gry** nie mają własnej flagi, więc odnośnik pokazuje się na serwerach z `image_variants` (nowszych niż gry). W
  przeglądarce trzeba zalogować się osobno.
- **Desktop, `main`:** pierwsza część (odnawianie logowania, komunikaty, Actions; commity 8ce8864, 7d6846a, 23507a1)
  trafiła na `main` przed ustaleniem, że praca idzie na gałąź. Nie jest wydana. Reszta jest tylko na `faza-49-k`.

Niezamówione: rysowane testy ekranów iOS i ręczne uruchamianie CI iOS na maszynach Intel
(`runner: macos-15-intel`), przydatne, gdy na GitHubie brakuje maszyn ARM.

## 8. Czego nie sprawdzono
- Żadnego prawdziwego urządzenia: Android TV z pilotem, telefonu, iPhone'a.
- Desktopu ręcznie na Windows, macOS i ARM (tylko budowanie i testy w CI).
- Prawdziwego mDNS w domowej sieci oraz zdalnych poleceń z prawdziwego panelu na telefonie i iPhonie.
- Telewizji z prawdziwym sygnałem w nowych odtwarzaczach.
- Wyglądu strony książki w czytniku iOS: test potwierdza tekst, kolory, miejsce i wyłączone skrypty, ale symulator na
  GitHubie nie rysuje stron WWW, więc na obrazku jest czarna plansza. Zacznij próbę na iPhonie od tego.
- Pobierania w tle na iPhonie, AirPlay, ekranu blokady.
- Prawdziwego wydania z podpisem i wariantu B podpisywania.
- Skryptu `sign-release.ps1` na Windows.

## 9. Co dalej
1. Próby B–D, poprawki, klucze, połączenie z `main`, wydania.
2. Po zmianach serwera: punkt 7.
3. iOS, jeśli będzie potrzebne: oznaczenia stanu pliku, wspólne oglądanie, obraz w obrazie, napisy z osobnych plików.
