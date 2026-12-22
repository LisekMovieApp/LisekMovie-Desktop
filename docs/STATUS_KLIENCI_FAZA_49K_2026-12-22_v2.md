# Status klientów: Faza 49-K, etap 2 (wersja 2, 2026-12-22)

Dla autora zadania „Faza 49-K”. Ten plik zastępuje wcześniejszy `STATUS_KLIENCI_FAZA_49K_2026-12-22.md` jako stan
bieżący; tamten zostaje jako opis pierwszego etapu. Ta sama treść leży w `docs/` każdego z trzech repozytoriów.

**W skrócie:** punkty 2a, 2b, 2c i 2d są zrobione. Punkt 2e czeka na Twój sygnał. Wszystko jest tylko na gałęzi
`faza-49-k`; nic nie jest połączone z `main` ani wydane, a pull requesty są szkicami. Desktop
przeszedł dwie częściowe próby na Windows, a Android trzy na emulatorach telefonu i telewizora; **prawdziwego telefonu,
telewizora i iPhone'a nadal nikt nie sprawdził**.

## 1. RĘCZNIE DO ZROBIENIA

| | Co | Stan | Na kim | Jak |
|---|---|---|---|---|
| A | Dwa klucze podpisu dla Desktopu (wariant A) | **zrobione** 22.12, publiczne części są w aplikacji; kopie zapasowe plików `.key` robi Przemek | Przemek (osoba wydająca) | niżej |
| B1 | Próba na telefonie z Androidem | **emulator: zrobiona** 22.12, trzy próby, błędy poprawione; prawdziwy telefon **czeka** na nowy serwer | Przemek | Android, `docs/TEST_ANDROID_TV.pl.md`, części A i B; wyniki: `docs/TEST_ANDROID_WYNIKI_2026-12-22.pl.md` |
| B2 | Próba na emulatorze Android TV | **zrobiona** 22.12, trzy próby, błędy poprawione; ostatnie drobiazgi (667fd85) do obejrzenia | Claude | te same wyniki |
| B3 | Próba na prawdziwym telewizorze z pilotem | **czeka**, nieobowiązkowa | kto ma taki sprzęt | ta sama lista, część D |
| C | Próba na iPhonie | **czeka** | Ty | iOS, `docs/TEST_IPHONE.pl.md` |
| D | Próba Desktopu na Windows | **częściowo zrobiona** 22.12, dwie próby, błędy aplikacji poprawione; zostają kroki A1–A4, B2–B4, C, D2–D4, E, F i sprawdzenie ostatnich poprawek (c81c1a2) | Przemek | wyniki: Desktop, `docs/TEST_DESKTOP_WYNIKI_2026-12-22.pl.md` |
| E | Niezatwierdzone zmiany iOS na dysku | **zrobione** 22.12: były tylko różnice końców linii, nic do zapisania | – | – |
| F | Połączenie gałęzi z `main` | **czeka** na B–D | tylko po zgodzie Przemka | niżej |
| G | Wydania | **czeka** na F | tylko po zgodzie Przemka | niżej |
| H | Zmiany w serwerze i plik `docs/ZMIANY_DLA_KLIENTOW_FAZA49.md` | **czeka** | Ty | `proposals/SERVER_TODO.md` w Desktopie. **Najpilniejsze: P1-8**, filmy z dźwiękiem E-AC-3 nie ruszają w niższej jakości |
| I | Nowszy FFmpeg w odtwarzaczu Desktopu dla Linuksa i macOS | **zrobione** 22.12 za zgodą Przemka: FFmpeg 9.1, mpv 0.42, paczka `deps-libmpv-unix-2026-12-22` | – | wyniki próby, punkt 12 |

Listy prób mają przy każdym kroku oczekiwany skutek i miejsce na wynik, a na końcu wzór do wklejenia na czat.

**A. Klucze** (w folderze poza repozytorium, każdy z innym hasłem):
```
winget install jedisct1.minisign
minisign -G -E -p lisek-main.pub  -s lisek-main.key
minisign -G -E -p lisek-spare.pub -s lisek-spare.key
```
Zawartość dwóch plików `.pub` trafia do `assets/update-keys/main.pub` i `assets/update-keys/spare.pub` na gałęzi
`faza-49-k`. Pliki `.key` nie trafiają nigdzie: ani na GitHuba, ani na czat. Całość: `docs/RELEASE_SIGNING.md`.
Zrobione 22.12: oba pliki publiczne są na gałęzi. Kluczami nie podpisano jeszcze żadnego wydania.

**B, C. Skąd wziąć aplikację próbną.** GitHub → Actions → CI → najnowszy zielony przebieg gałęzi `faza-49-k` →
Artifacts: `LisekMovie-android-test` (Android) albo `LisekMovie-unsigned-ipa` (iPhone, instalacja przez Sideloadly).
Pliki są tam przez 14 dni.

**D. Desktop:**
```
git switch faza-49-k
git pull
cargo run -p lisekmovie
```

**F, G.** Szkic pull requesta w każdym repozytorium: „Ready for review”, zielone CI, połączenie. Potem podniesienie wersji,
tag, a dla Desktopu podpis szkicu wydania (`scripts/sign-release.ps1`) i „Publish release”.

## 2. Co doszło w tym etapie

| Punkt | Co | Stan |
|---|---|---|
| 2a | Listy prób po polsku: Android i Android TV, Desktop, iPhone | zrobione |
| 2b | Ochrona przed wyciekiem klucza w trzech repozytoriach | zrobione, sprawdzone |
| 2c | iOS: powód, dla którego filmu nie da się pobrać | zrobione, testy w symulatorze |
| 2d-1 | iOS: znaczniki stanu pliku | zrobione, testy w symulatorze |
| 2d-2 | iOS: obraz w obrazie | zrobione, testy w symulatorze |
| 2d-3 | iOS: napisy z osobnych plików, wybór ścieżek | zrobione, testy w symulatorze |
| 2d-4 | iOS: wspólne oglądanie | zrobione, testy w symulatorze |
| 2e | Dostosowanie do zmian serwera | czeka na Twój sygnał |

**2b.** `.gitignore` obejmuje klucze minisign. Skrypt `scripts/check-secrets.sh` szuka kluczy prywatnych po treści i po
nazwie, w plikach i w całej historii gałęzi; CI uruchamia go jako osobne zadanie „no private keys” i kończy się błędem,
gdy coś znajdzie. Skrypt najpierw sprawdza sam siebie na podrzuconym pliku. Historia trzech repozytoriów jest czysta.
Desktop ma testy, że uszkodzony albo obcy klucz publiczny nie przepuszcza aktualizacji.

**2c.** Przy okazji test ekranu wykrył błąd z pierwszego etapu: **przycisk pobierania na iPhonie w ogóle się nie
pokazywał**. Naprawione; test pilnuje, żeby nie wróciło. Przy MKV, AVI i podobnych zamiast pobierania jest przekreślony telefon i tekst „Nie można pobrać: ten format nie
otworzy się na iPhonie (MKV)”, po angielsku odpowiednik.

**2d-1.** „Niedostępne” i „Zreuploadowano” na okładkach, przy odcinkach i na stronie filmu. Brakującego filmu nie da się
włączyć ani pobrać. Stan odświeża się co 5 minut i przy otwarciu ekranu, tylko gdy serwer ma `file_status`.

**2d-2.** Przycisk w odtwarzaczu i samoczynne przejście do małego okna po wyjściu z aplikacji. Powrót otwiera to samo
miejsce. Włączenie muzyki albo innego filmu zamyka małe okno.

**2d-3.** Napisy tekstowe z serwera rysuje aplikacja, bez przerywania filmu. Wybrany język jest pamiętany. Gdy napisy są
wyłączone, włączają się same tylko wymuszone w języku dźwięku. Napisy obrazkowe (PGS, VobSub) działają po wybraniu, ale
serwer wypala je w obrazie.

**2d-4.** „Oglądaj z innymi” na stronie filmu (przy odcinku po przytrzymaniu), kod i link do wysłania, dołączanie kodem
albo linkiem z ikony na stronie głównej. Zasady jak na Androidzie: wspólna pauza i przewijanie, wyrównywanie przy różnicy
ponad 2,5 s, ponowne łączenie. Bez pokoju odtwarzacz działa jak wcześniej: kod pokoju w ogóle się nie uruchamia.
Funkcja jest widoczna tylko z flagą `syncplay`.

## 3. Funkcje po zmianach

| Funkcja serwera | Desktop | Android / Android TV | iOS |
|---|---|---|---|
| `/api/client/hello`, nagłówki | tak | tak | tak |
| Logowanie kodem / QR, refresh tokeny | tak | tak | tak |
| Obrazy `?w=`, trickplay | tak | tak | tak |
| Muzyka, audiobooki, e-booki | tak | tak | tak |
| Pobieranie offline | tak | tak | tak, MP4, M4V i MOV; przy innych widać powód |
| Telewizja na żywo | tak | tak | tak |
| Zdalne sterowanie | tak | tak | tak, gdy aplikacja jest na ekranie |
| Napisy z osobnych plików | tak | tak | **tak** |
| Obraz w obrazie | – | tak | **tak** |
| Stan pliku | tak | tak | **tak** |
| SyncPlay | tak | tak | **tak** |
| mDNS | tak | tak | tak |
| Gry | odnośnik | odnośnik (telefon) | odnośnik |

Pogrubione: doszło w etapie 2. „Tak” znaczy: napisane i sprawdzone testami, nie na urządzeniu.

## 4. Wyniki testów

| | Co uruchomiono | Wynik |
|---|---|---|
| Desktop | CI, commit 2b19a56: format, clippy, testy, odtwarzacz, budowanie | zielone na 5 z 6 platform, nowy odtwarzacz sprawdzony na Linuksie (x86-64, ARM) i macOS Intel. macOS ARM nie dostał maszyny od GitHuba, więc nowego odtwarzacza na nim nie sprawdzono |
| Android | CI, commit 667fd85: `./gradlew assembleDebug testDebugUnitTest lint`; [przebieg z plikiem .apk](https://github.com/LisekMovieApp/LisekMovie-Android/actions/runs/51164292663) | kod 0 |
| iOS | CI, commit 1c7a3ab: budowanie, testy w symulatorze, paczka `.ipa`; [przebieg z plikiem .ipa](https://github.com/LisekMovieApp/LisekMovie-iOS/actions/runs/51102964938) | kod 0; 85 testów przeszło |
| wszystkie trzy | `scripts/check-secrets.sh --self-test`, `scripts/check-secrets.sh` | kod 0; brak kluczy w plikach i historii |

Na iOS osobne zielone przebiegi mają: powód przy pobieraniu i znaczniki (07b8452), obraz w obrazie (c62cfff). Napisy i
wspólne oglądanie są razem w ostatnim (1c7a3ab), bo w przebiegu samych napisów jeden niezwiązany test strony książki nie
zdążył na wolnej maszynie; dostał dłuższy limit.

Przebiegi iOS przypięte do pull requesta bywają czerwone z opisem „not acquired by Runner”: GitHubowi brakuje maszyn Mac z
procesorem ARM. To nie jest błąd kodu; ten sam commit przeszedł na maszynie Intel uruchomionej ręcznie.

## 5. Decyzje podjęte samodzielnie

| Decyzja | Dlaczego |
|---|---|
| Android: wersja próbna ma osobną nazwę „LisekMovie (test)” i instaluje się obok zwykłej | Nie trzeba odinstalowywać wydanej wersji, więc logowanie i pobrane pliki zostają |
| Android: CI dołącza próbny plik `.apk` do przebiegu na 14 dni | Próbę da się zrobić bez laptopa i Android Studio |
| Szukanie kluczy obejmuje całą historię, nie tylko ostatni commit | Klucz usunięty w następnym commicie nadal byłby publiczny |
| iOS: format filmu aplikacja poznaje z biletu pobierania, gdy otwierasz stronę filmu | Serwer nie podaje rozszerzenia nigdzie indziej |
| iOS: dodany wybór ścieżki dźwięku dla filmów z serwera | Potrzebny do „wyboru ścieżek”, a wcześniej go nie było; zmiana języka zaczyna strumień od tego samego miejsca |
| iOS: pokój zawsze otwiera się we własnym odtwarzaczu | Systemowy nie mówi aplikacji, kiedy widz przewija |
| iOS: wyjście z aplikacji w pokoju nie zatrzymuje pozostałych osób | Tak samo działa Android |
| iOS: link do pokoju wkleja się w aplikacji, sam jej nie otwiera | Otwieranie aplikacji z linku wymaga pliku na serwerze i płatnego konta Apple |
| iOS: testy dźwięku i ekranów czekają na skutek, a nie stały czas | Maszyny GitHuba bywają wielokrotnie wolniejsze |
| Desktop: na liście napisów jest „Automatycznie” | Bez wyboru decydują ustawienia odtwarzacza, a strona pokazywała ścieżkę, która wcale się nie włączała |
| Desktop: w wąskim oknie odtwarzacz chowa ±10 s, suwak głośności i godzinę końca | Inaczej nie mieszczą się napisy, ustawienia i pełny ekran; klawisze działają dalej |
| Desktop: wybrany dźwięk i napisy odtwarzacz bierze wprost z pliku, gdy film idzie w oryginalnej jakości | Serwer nie musi wtedy przygotowywać strumienia; omija to też błąd P1-8 |
| Desktop: gdy samoczynnie obniżona jakość dwa razy nie ruszy, aplikacja wraca do wybranej | Inaczej film stawał, choć w wybranej jakości działał |
| Desktop i iOS: przed pierwszym obrazem zgłaszana jest ostatnia znana pozycja, nie 0 | Zerwany strumień albo szybkie zamknięcie kasowało zapisane miejsce |
| Android TV: zaznaczenie wraca na kartę, z której otwarto stronę; Wstecz na dole strony głównej najpierw wraca na górę | Przy pilocie zaznaczenie jest jedynym wskaźnikiem, gdzie się jest |
| Android: buforowanie po starcie, przewinięciu i zmianie ścieżki nie liczy się jako zacięcie | Statystyki pokazywały zacięcie, choć obraz się nie zaciął |
| Desktop: odtwarzacz dla Linuksa i macOS ma FFmpeg 9.1, nie 8.1 | 8.1 rusza od środka, ale po przewinięciu przeskakuje do 4 s za daleko |

Decyzje z pierwszego etapu są w poprzednim pliku statusu, część 7.

## 6. Znane ograniczenia iOS
- Napisów z osobnych plików nie widać w małym oknie, na AirPlay ani w odtwarzaczu systemowym, bo rysuje je aplikacja.
- Pobrane filmy nie mają napisów z osobnych plików, tylko te zapisane w samym filmie.
- Obraz w obrazie nie działa z odtwarzaczem systemowym wybranym w ustawieniach.

## 7. Czego nie sprawdzono
- Żadnego prawdziwego urządzenia: Android TV z pilotem, telefonu z Androidem, iPhone'a.
- Desktopu ręcznie na macOS, Linuksie i ARM. Na Windows: logowania, poleceń z panelu, pokoju z drugą osobą, dwóch okien
  przez godzinę oraz ostatnich poprawek (c81c1a2).
- Android na emulatorach: poleceń z panelu, wspólnego oglądania, prawdziwej konwersji w nowych poprawkach (druga i
  trzecia próba szły na udawanym serwerze, bo prawdziwy się przenosi).
- Filmów z dźwiękiem E-AC-3 w niższej jakości na prawdziwym Androidzie i iPhonie; błąd P1-8 powinien dotyczyć także ich.
- mDNS w domowej sieci; zdalnych poleceń z prawdziwego panelu na telefonie, telewizorze i iPhonie.
- Telewizji z prawdziwym sygnałem w nowych odtwarzaczach.
- iPhone: obraz w obrazie (symulator go nie ma), napisy z osobnych plików i wspólne oglądanie z prawdziwym serwerem,
  pobieranie w tle, AirPlay, ekran blokady, wygląd strony w czytniku książek.
- Prawdziwego wydania z podpisem, wariantu B i skryptu `sign-release.ps1` na Windows.

Punkt znika z tej listy dopiero po wyniku od osoby testującej.

## 8. Czego nie robiłem, zgodnie z Twoją decyzją
- P1-3, P1-7, P2-8, P2-9, P2-10 i `signed_out` po odnowie tokenu: tylko propozycje w `proposals/SERVER_TODO.md`.
- `exported` w ArtworkProvider bez zmian. Odnośnik do gier nadal zależy od `image_variants`; gdy serwer doda flagę
  `games`, przełączę warunek.
- Wersje, tagi, historia `main`, klucze prywatne: bez zmian i bez generowania.
