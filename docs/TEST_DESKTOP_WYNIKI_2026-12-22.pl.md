# Wyniki próby Desktopu na Windows, 22 grudnia 2026

Próbę przeprowadził Claude na laptopie Przemka: Windows, wersja 0.4.7 zbudowana z commita d258e03, prawdziwy serwer.
Numery kroków są z `docs/TEST_DESKTOP.pl.md`. Poprawki są na gałęzi `faza-49-k` i **nie były jeszcze sprawdzone na laptopie**;
sprawdzono je testami i na wersji uruchomionej w chmurze z zastępczym serwerem.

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

## Znalezione błędy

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
