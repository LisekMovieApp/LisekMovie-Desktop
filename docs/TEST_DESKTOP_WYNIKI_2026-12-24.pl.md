# Wyniki próby Desktopu na nowym serwerze, 24 grudnia 2026

Próby przeprowadził Claude na laptopie Przemka: Windows, gałąź `faza-49-k`, **nowy serwer** 1.1.0-beta przez adres
https, prawdziwe filmy. Commity: c03141f, f9153ee, 0f995e4, b88f5e0 i na koniec
2890d9f (0.5.0). Wcześniejsze próby:
`docs/TEST_DESKTOP_WYNIKI_2026-12-22.pl.md`.

| Co sprawdzono | Wynik |
|---|---|
| Logowanie kodem | **zaliczone** |
| Start filmu, przewijanie, powrót do zapisanego miejsca | **zaliczone** |
| Jakość 720p przy filmie z dźwiękiem AAC (serwer go przygotowuje) | **zaliczone** |
| Zmiana dźwięku i napisów, następny odcinek | **zaliczone** |
| Szukanie, pobranie filmu, statystyki odtwarzacza | **zaliczone** |
| Obniżona jakość filmu 4K i filmu z dźwiękiem E-AC-3 | c03141f: **niezaliczone**, punkty 1 i 2; f9153ee: **zaliczone** |

## Znalezione błędy

| | Co się działo | Stan |
|---|---|---|
| 1 | Film 4K w 720p: „Brak uprawnień”. Serwer odmówił konwersji (`403 transcode_limit_exceeded`, domyślnie do 1920 pikseli szerokości) | **poprawione i sprawdzone**: aplikacja gra oryginał od tego samego miejsca i mówi o tym |
| 2 | Film z dźwiękiem E-AC-3 w 720p nie ruszał i aplikacja próbowała 14 razy. W oryginalnej jakości działał | błąd serwera, `proposals/SERVER_TODO.md`, P1-8, potwierdzony w jego logu. **Aplikacja poprawiona i sprawdzona**: po dwóch nieudanych startach gra oryginał |
| 3 | Obniżona jakość zostawała zapisana, więc taki film nie ruszał także następnym razem | **poprawione i sprawdzone**: zapisany wybór zostaje dla innych filmów, a ten gra w oryginale |
| 4 | Wybrana jakość ginęła przy następnym odcinku | **poprawione i sprawdzone** |
| 5 | Zegar pokazywał 0 podczas ładowania; brak „S1:E1” przy odcinku | **poprawione i sprawdzone**, poza podpisem przy starcie z „Oglądaj dalej” |
| 6 | „Utracono połączenie” w czasie dwóch nieudanych startów z punktu 2 | **poprawione i sprawdzone**: teraz „Ładowanie…” |
| 7 | Po samoczynnym powrocie do oryginału wybór „Oryginalna” nie był zapisywany, więc następny film znów zaczynał w 720p | **poprawione i sprawdzone** (2890d9f) |
| 8 | Wolne przewinięcie mogło samo obniżyć jakość (znalezione na telefonie, ten sam mechanizm) | **poprawione**, test automatyczny |

**Odnowienie logowania:** po godzinie sesja odnowiła się sama (log, 13:37:29), po ponownym otwarciu aplikacji nie trzeba się
logować. **Wersja 0.5.0:** pięć szybkich przewinięć, dalekie przewinięcie, 720p i powrót, wznowienie w tym samym miejscu:
**zaliczone**.

Drobiazgi bez zmian: Esc przy otwartej liście ścieżek na stronie filmu zamyka całą stronę; jeden film w „Oglądaj dalej”
nie ma obrazka; raz strona główna pokazywała stary postęp filmu do przejścia na inną stronę.

## Czego nie sprawdzono
- Połączenia przez WireGuard (adres http).
- Muzyki, książek i telewizji: to konto nie ma ich w menu na nowym serwerze.
- Kroków A4, B, C, D, E, F i G z listy `docs/TEST_DESKTOP.pl.md`: zapora, telewizja, polecenia z panelu, pokój z drugą
  osobą, dwa okna przez godzinę, podpis aktualizacji, macOS i Linux.
