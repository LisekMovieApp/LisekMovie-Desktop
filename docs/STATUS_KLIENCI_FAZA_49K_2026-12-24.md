# Status klientów: Faza 49-K, wydanie (2026-12-24)

Dla autora zadania „Faza 49-K”. Ten plik zastępuje `STATUS_KLIENCI_FAZA_49K_2026-12-22_v2.md` jako stan bieżący. Ta sama
treść leży w `docs/` każdego z trzech repozytoriów.

**W skrócie:** wszystkie punkty zadania po stronie klientów są zrobione, także 2e. Desktop i Android (emulatory telefonu i
telewizora) przeszły próby na **nowym serwerze** z prawdziwymi filmami, a znalezione błędy aplikacji są poprawione. Przemek
24.12 polecił wydanie: Desktop 0.5.0, Android 0.5.0, iOS 0.2.0. **Prawdziwego telefonu, telewizora z pilotem i iPhone'a
nadal nikt nie sprawdził.** Dla Ciebie najpilniejszy jest błąd serwera P1-8.

## 1. RĘCZNIE DO ZROBIENIA

| | Co | Stan | Na kim | Jak |
|---|---|---|---|---|
| A | Dwa klucze podpisu dla Desktopu (wariant A) | **zrobione** 22.12, publiczne części są w aplikacji; kopie zapasowe plików `.key` robi Przemek | Przemek (osoba wydająca) | niżej |
| B1 | Próba na telefonie z Androidem | **emulator: zrobiona** 22.12 i 24.12 na nowym serwerze; prawdziwy telefon **czeka** | Przemek | Android, `docs/TEST_ANDROID_TV.pl.md`, części A i B; wyniki: `docs/TEST_ANDROID_WYNIKI_2026-12-24.pl.md` |
| B2 | Próba na emulatorze Android TV | **zrobiona** 22.12 i 24.12 na nowym serwerze | Claude | te same wyniki |
| B3 | Próba na prawdziwym telewizorze z pilotem | **czeka**, nieobowiązkowa | kto ma taki sprzęt | ta sama lista, część D |
| C | Próba na iPhonie | **czeka** | Ty | iOS, `docs/TEST_IPHONE.pl.md` |
| D | Próba Desktopu na Windows | **zrobiona** 24.12 na nowym serwerze w części, którą da się wykonać samemu; zostają A4, B2–B4, C, D2–D4, E, F | Przemek | wyniki: Desktop, `docs/TEST_DESKTOP_WYNIKI_2026-12-24.pl.md` |
| E | Niezatwierdzone zmiany iOS na dysku | **zrobione** 22.12: były tylko różnice końców linii, nic do zapisania | – | – |
| F | Połączenie gałęzi z `main` | po poleceniu Przemka z 24.12 | Claude | niżej |
| G | Wydania | tagi i podpis Desktopu robi Przemek | Przemek | niżej |
| H | Zmiany w serwerze | plik `docs/ZMIANY_DLA_KLIENTOW_FAZA49.md` przeczytany (2e). **Czeka: P1-8**, filmy z dźwiękiem E-AC-3 nie ruszają w niższej jakości, potwierdzone w logu nowego serwera 24.12 | Ty | `proposals/SERVER_TODO.md` w Desktopie |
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

**F, G.** Numery wersji i opisy zmian są już na gałęzi. Po połączeniu z `main` Przemek stawia tag (`v0.5.0`, iOS `v0.2.0`), a
GitHub buduje wydanie. Desktop powstaje jako szkic: trzeba go podpisać (`scripts/sign-release.ps1`) i nacisnąć „Publish release”.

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
| 2e | Dostosowanie do zmian serwera | zrobione 24.12, opis niżej |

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

**2e.** Klienty rozumieją `password_change_required` i mają na to osobny tekst. Desktop odświeża listę kanałów po wyjściu z
kanału, Android po powrocie na stronę, a iPhone co minutę. Reszta pliku nie wymagała zmian. Playlisty wideo i
`/api/me/continue` przejdą do następnego wydania (decyzja Przemka z 24.12).

**Po próbach na nowym serwerze** wszystkie trzy aplikacje: gdy serwer nie umie obniżyć jakości (limit 4K albo P1-8), grają
oryginał od tego samego miejsca i mówią o tym; wolny start i wolne przewinięcie nie obniżają już samoczynnie jakości.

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
| Desktop | CI, commit 2890d9f: format, clippy, testy, odtwarzacz, budowanie | [przebieg](https://github.com/LisekMovieApp/LisekMovie-Desktop/actions/runs/51584492043); połączenie z `main` tylko po zielonym wyniku |
| Android | CI, commit d731867: `./gradlew assembleDebug testDebugUnitTest lint` | zielone; [przebieg z plikiem .apk](https://github.com/LisekMovieApp/LisekMovie-Android/actions/runs/51584498673) |
| iOS | CI, commit 7cdfa2e: budowanie, testy w symulatorze, paczka `.ipa` | [przebieg na Macu Intel](https://github.com/LisekMovieApp/LisekMovie-iOS/actions/runs/51583980137); połączenie z `main` tylko po zielonym wyniku |
| wszystkie trzy | `scripts/check-secrets.sh --self-test`, `scripts/check-secrets.sh` | kod 0; brak kluczy w plikach i historii |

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
| Wszystkie: gdy niższa jakość nie działa, film gra w oryginale, a zapisany wybór zostaje dla innych filmów | Inaczej taki film nie ruszał wcale i nie ruszał też następnym razem |
| Wszystkie: czekanie po starcie i przewinięciu nie obniża jakości | To nie jest dowód wolnej sieci; na telefonie jakość spadła raz bez powodu |
| Desktop i Android: wybór jakości, która już gra, też się zapisuje | Po samoczynnym powrocie do oryginału nie dało się wrócić do niego na stałe |
| Desktop: wybrana jakość przechodzi na następny odcinek | Tak samo działa Android |

Decyzje z pierwszego etapu są w poprzednim pliku statusu, część 7.

## 6. Znane ograniczenia iOS
- Napisów z osobnych plików nie widać w małym oknie, na AirPlay ani w odtwarzaczu systemowym, bo rysuje je aplikacja.
- Pobrane filmy nie mają napisów z osobnych plików, tylko te zapisane w samym filmie.
- Obraz w obrazie nie działa z odtwarzaczem systemowym wybranym w ustawieniach.

## 7. Czego nie sprawdzono
- Żadnego prawdziwego urządzenia: Android TV z pilotem, telefonu z Androidem, iPhone'a.
- Desktopu ręcznie na macOS, Linuksie i ARM. Na Windows: poleceń z panelu, pokoju z drugą osobą, dwóch okien przez
  godzinę, połączenia przez WireGuard (adres http).
- Android na emulatorach: poleceń z panelu, wspólnego oglądania z drugą osobą, napisów ASS i PGS.
- Powrotu do oryginału przy dźwięku E-AC-3 na prawdziwym Androidzie i iPhonie (na Desktopie działa).
- Muzyki, książek i telewizji na nowym serwerze: używane konto nie miało ich w menu.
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
- Historia `main` i klucze prywatne: bez zmian i bez generowania. Tagi stawia Przemek.
