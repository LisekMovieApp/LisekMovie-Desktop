# Wyniki próby Desktopu na Windows, 22 grudnia 2026

Próby przeprowadził Claude na laptopie Przemka: Windows, wersja 0.4.7, prawdziwy serwer. Pierwsza próba: commit d258e03,
druga, po poprawkach: commit d13321b. Numery kroków są z `docs/TEST_DESKTOP.pl.md`. Poprawki są na gałęzi `faza-49-k`.

| Krok | Wynik | Uwagi |
|---|---|---|
| A1–A3 | pominięte | Konto było już zalogowane; bez wylogowywania. |
| A4 | pominięte | Bez zmian w zaporze. |
| A5 | **zaliczone** | Film zamknięty w 54:42 otworzył się w tym samym miejscu. |
| B1 | zaliczone częściowo | Jest jeden kanał, bez danych o programie. |
| B2, B4 | pominięte | Kanał nie działa też poza aplikacją (Przemek). Przyciski pauzy i pełnego ekranu reagują. |
| B3 | pominięte | Jest tylko jeden kanał. |
| C1–C9 | pominięte | Potrzebne konto administratora na drugim urządzeniu. |
| D1 | zaliczone częściowo | Kod i link są widoczne, przycisk potwierdza skopiowanie. Linku nie wklejano. |
| D2–D4 | pominięte | Potrzebne drugie konto i drugie urządzenie. |
| E, F, G | pominięte | Dwa okna przez godzinę, podpis aktualizacji, macOS i Linux. |

Poza listą działały: przewijanie, podgląd nad paskiem, ±10 s, pauza, głośność, pełny ekran, zmiana dźwięku i napisów.
Obejrzane strony: główna, filmy, seriale, anime, audiobooki, e-booki, moja lista, telewizja, szukanie, pobrane, ustawienia.
Dźwięku i płynności obrazu nie oceniano.

## Pierwsza próba: znalezione błędy

| | Co się działo | Stan |
|---|---|---|
| 1 | Po zerwaniu strumienia film zaczął się od początku i zniknął z „Oglądaj dalej” (raz, po szybkiej zmianie dźwięku i napisów) | **poprawione**: aplikacja zgłaszała wtedy pozycję 0. Dlaczego strumień się zerwał, nie wiadomo |
| 2 | „Połączenie wróciło” i „Łączę ponownie, próba 1” naraz | **poprawione**: komunikat pojawia się dopiero, gdy film gra, a próby liczą się dalej do 14 |
| 3 | Miniatura nad paskiem przewijania nie znikała | **poprawione** |
| 4 | Małe okno (480×360): brak części przycisków na stronie głównej, stronie filmu i w odtwarzaczu; ucięte górne menu | **poprawione** |
| 5 | Strona filmu pokazywała napisy „wył.”, a film startował z polskimi. „Wył.” to nazwa francuskiej ścieżki | **poprawione**: „Automatycznie” na liście i „Francuski – wył.” jako nazwa |
| 6 | Wybór „Wyłączone” na stronie filmu nie wyłączał napisów w pliku (znalezione przy poprawianiu punktu 5) | **poprawione** |
| 7 | „Director”, „Writer”, „Polish”, „pol” zamiast polskich nazw | **poprawione** |
| 8 | Długie tytuły ucięte bez „…”, strzałka przy rzędzie, który się mieści, przebijający tekst pod menu, nierówne wcięcie tytułów bibliotek | **poprawione** |

Bez zmian: „Koniec o” liczy całą długość filmu, tak samo jak strona WWW. Po starcie aplikacja pokazuje listę serwerów.
Audiobooki i e-booki nie miały okładek; nie sprawdzono, czy pliki je zawierają.

## Druga próba, po poprawkach

| Co sprawdzono | Wynik |
|---|---|
| Miniatura nad paskiem znika (5 na 5 prób) | **zaliczone** |
| „Wyłączone” i „Automatycznie” na liście napisów, polskie nazwy ścieżek | **zaliczone** |
| „Polski” albo „Angielski” wybrany na stronie filmu „Heartland” | **niezaliczone**: film nie ruszał, punkt 9 |
| Szybkie zmiany dźwięku i napisów | miejsce w filmie zostaje (**zaliczone**), ale jakość sama spadła do 720p i film stanął, punkty 9 i 10 |
| Małe okna, wszystkie rozmiary | **zaliczone**; w najmniejszym listy pokazują 1–2 wiersze |
| Polskie nazwy, wcięcia, strzałki, menu konta | **zaliczone** |
| „…” w tytułach audiobooków, tło górnego menu | **niezaliczone**, punkt 11 |

Komunikatów o ponownym łączeniu (punkt 2) nie sprawdzano osobno na laptopie, tylko w chmurze.

| | Co się działo | Stan |
|---|---|---|
| 9 | Film z dźwiękiem E-AC-3 nie rusza, gdy serwer musi go przygotować (niższa jakość, inny dźwięk, napisy z serwera) | **błąd serwera**, opis i propozycja: `proposals/SERVER_TODO.md`, P1-8. Aplikacja go omija przy „Oryginalnej” jakości: wybrany dźwięk i napisy bierze wprost z pliku. W 720p taki film nadal nie ruszy |
| 10 | Szybkie zmiany ścieżek liczyły się jako zacięcia i obniżały jakość | **poprawione**; gdy obniżona jakość nie działa, aplikacja wraca do wybranej |
| 11 | Długie tytuły audiobooków bez „…”, tekst widoczny pod górnym menu, Esc przy otwartym menu konta, napisy pod paskiem w najmniejszym oknie | **poprawione** |
| 12 | Linux (znalezione w chmurze, macOS prawdopodobnie tak samo): strumień przygotowany przez serwer nie rusza od środka filmu ani po przewinięciu | **poprawione**: znany błąd FFmpeg [#7359](https://trac.ffmpeg.org/ticket/7359) w wersji 7.1.1, z którą zbudowano nasz odtwarzacz. Teraz jest FFmpeg 9.1 i mpv 0.42 (2b19a56). Na Linuksie x86-64 gotowa paczka rusza od 0, 60 i 61,5 s; ręcznie na Macu i Linuksie nie sprawdzono. Windows ma osobny, nowszy odtwarzacz i nie miał tego błędu |

Poprawki 9–11 (commit c81c1a2) sprawdzono testami, a 9 i 10 także w aplikacji uruchomionej w chmurze z prawdziwym kodem
serwera. **Na laptopie jeszcze ich nie sprawdzano.**
