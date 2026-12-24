# Próba aplikacji na komputerze

Główna próba jest na **Windows** (części A–F, ok. 45 min, plus godzina czekania w części E). Na macOS i Linuksie wystarczą
części A i B oraz krótka część G, jeśli masz taki komputer.

**Jak wypełniać.** W kolumnie „Wynik” wpisz jedno z trzech: **zaliczone**, **nie zaliczone** albo **pominięte**. Gdy coś
jest nie tak, dopisz w „Uwagi” numer kroku i jedno zdanie, co się stało. Na końcu jest krótki wzór do wklejenia na czat.
Zdjęcie ekranu bardzo pomaga. Błąd można też wysłać z aplikacji: Zgłoś problem.

## Przygotowanie

1. **Aplikacja próbna.** Na GitHubie w repozytorium LisekMovie-Desktop otwórz *Actions* → *CI* → najnowszy przebieg
   gałęzi `faza-49-k` → na dole *Artifacts*. Dla zwykłego komputera z Windows: `lisekmovie-x86_64-pc-windows-msvc`. W środku
   weź zip z dopiskiem **portable**, rozpakuj go do nowego folderu i uruchom `lisekmovie.exe`. Zainstalowana wersja zostaje
   nietknięta, ale obie używają tego samego zalogowania i ustawień.
2. Windows może ostrzec, że nie zna wydawcy („Więcej informacji” → „Uruchom mimo to”). To normalne przy wersji próbnej.
3. Komputer i serwer w tej samej sieci. Potrzebne: film, serial, kanał telewizji (jeśli serwer je ma), drugie konto do
   wspólnego oglądania i konto administratora do części C.

## A. Szukanie serwera i logowanie
| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| A1 | Wyloguj się i wejdź na dodawanie serwera. | Windows może zapytać o zgodę zapory: zaznacz **sieci prywatne** i zezwól. | | |
| A2 | Poczekaj do 10 sekund. | W „Znalezione w Twojej sieci” jest Twój serwer. | | |
| A3 | Wybierz go i zaloguj się (hasłem albo kodem). | Otwiera się strona główna. | | |
| A4 | Zablokuj aplikację w zaporze albo odmów zgody i spróbuj ponownie. | Lista jest pusta, ale adres da się wpisać ręcznie, np. `192.168.1.20`. | | |
| A5 | Włącz film, zamknij go w połowie, otwórz ponownie. | Wznawia się w tym samym miejscu. | | |

## B. Telewizja na żywo
Pomiń, jeśli serwer nie ma kanałów. Wtedy sprawdź tylko, że aplikacja pokazuje „Brak kanałów”.

| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| B1 | Otwórz „Telewizja na żywo”. | Widać kanały i aktualny program. | | |
| B2 | Włącz kanał. | Obraz pojawia się po kilku sekundach, jest znaczek NA ŻYWO. | | |
| B3 | Przełącz na następny i poprzedni kanał. | Działa bez wychodzenia z odtwarzacza. | | |
| B4 | Pełny ekran i z powrotem, pauza na minutę i wznowienie. | Kanał gra dalej. | | |

## C. Polecenia z panelu administratora
W przeglądarce na innym urządzeniu zaloguj się na konto administratora: **Panel administratora → Panel główny → Teraz
online**. Na liście powinno być widać testowane urządzenie. 

| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| C1 | Włącz film na urządzeniu. W panelu naciśnij **Pauza**. | Film staje w ciągu 1–2 sekund, panel pisze „Wykonano”. | | |
| C2 | **Wznów** | Film gra dalej od tego samego miejsca. | | |
| C3 | **+30 s**, potem **-30 s** | Film przeskakuje do przodu, potem wraca. | | |
| C4 | **Wiadomość**: tytuł, treść, czas 10 s, wyślij | Wiadomość pojawia się na filmie i znika sama po 10 sekundach. | | |
| C5 | **Wiadomość** z rodzajem „Ostrzeżenie”, „Do zamknięcia przez użytkownika” i „Wstrzymaj wideo na czas wiadomości” | Film staje, wiadomość czeka na OK. Po OK film gra dalej. | | |
| C6 | **Zatrzymaj** | Odtwarzacz się zamyka. Ponowne włączenie filmu proponuje to samo miejsce. | | |
| C7 | Otwórz dowolny film (samą stronę) i naciśnij **Do menu głównego** | Aplikacja wraca na stronę główną. | | |
| C8 | **Odśwież aplikację** | Strona wczytuje się od nowa, bez wylogowania. | | |
| C9 | Gdy nic nie gra, naciśnij **Pauza** (jeśli panel pozwala) | Nic złego się nie dzieje; panel mówi, że nic nie gra. | | |

## D. Wspólne oglądanie
| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| D1 | Na stronie filmu naciśnij „Oglądaj z innymi”, potem „Kopiuj link”. | Widać kod pokoju; link jest w schowku. | | |
| D2 | Na drugim urządzeniu, na drugim koncie, wybierz „Dołącz do pokoju” i wpisz kod. | Otwiera się ten sam film. | | |
| D3 | „Zacznij oglądać”, potem pauza i przewijanie raz z jednej, raz z drugiej strony. | Oba urządzenia robią to samo; widać, kto to zrobił. | | |
| D4 | Rozłącz na chwilę sieć na jednym urządzeniu. | Po powrocie sieci wraca do pokoju i do wspólnego miejsca. | | |

## E. Dwa okna przez ponad godzinę
Sprawdza, czy odnawianie logowania w jednym oknie nie wylogowuje drugiego.

| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| E1 | Uruchom aplikację dwa razy, na tym samym koncie. | Oba okna są zalogowane. | | |
| E2 | Zostaw oba włączone na **co najmniej 70 minut**. | Żadne nie wraca do logowania. | | |
| E3 | W obu oknach otwórz film i bibliotekę. | Wszystko się wczytuje. | | |
| E4 | Zamknij oba okna i uruchom jedno. | Nadal zalogowane. | | |
| E5 | Zostaw komputer na noc (także uśpiony) i otwórz aplikację rano. | Nadal zalogowana. | | |

## F. Podpis aktualizacji
Tę część robi osoba, która trzyma klucze podpisu, dopiero po ich utworzeniu (`docs/RELEASE_SIGNING.md`). Do tego czasu wpisz
„pominięte”. Klucz prywatny (`.key`) nigdy nie trafia do repozytorium ani na czat. Kroki F1–F3 niczego nie wydają.

| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| F1 | Pobierz plik `SHA256SUMS` z wydania v0.4.7 do `C:\Temp`. W folderze repozytorium uruchom: `powershell -ExecutionPolicy Bypass -File scripts\sign-release.ps1 -Tag v0.4.7 -Key D:\Keys\lisek-main.key -SumsFile C:\Temp\SHA256SUMS` | Skrypt pyta o hasło klucza i na końcu pisze, że podpis pasuje do `main.pub`. Nic nie jest wysyłane na GitHuba. | | |
| F2 | To samo z zapasowym kluczem `lisek-spare.key`. | Podpis pasuje do `spare.pub`. | | |
| F3 | To samo z `-Tag v0.4.6` i plikiem z v0.4.7. | Skrypt odmawia, bo wersja w pliku się nie zgadza. | | |
| F4 | Po pierwszym podpisanym wydaniu: w starszej wersji naciśnij „Sprawdź aktualizacje”. | Nowa wersja pobiera się i instaluje przy zamknięciu programu. | | |
| F5 | Przed podpisaniem kolejnego wydania (szkic) naciśnij „Sprawdź aktualizacje”. | Aplikacja nie widzi niepodpisanego szkicu. | | |

## G. macOS i Linux (jeśli masz)
Paczki dla macOS i Linuksa (`package-…`) są tylko w przebiegach uruchomionych ręcznie i przy wydaniach.

| Krok | Zrób | Powinno się stać | Wynik | Uwagi |
|---|---|---|---|---|
| G1 | macOS: otwórz `.dmg`, przeciągnij aplikację, uruchom (za pierwszym razem prawy przycisk → Otwórz). | Uruchamia się. System może zapytać o dostęp do sieci lokalnej: zezwól. | | |
| G2 | Linux: uruchom `.AppImage` albo zainstaluj `.deb`. | Uruchamia się bez doinstalowywania czegokolwiek. | | |
| G3 | Kroki A1–A5 i B1–B2. | Jak w częściach A i B. | | |
| G4 | Uruchom aplikację drugi raz po restarcie komputera. | Nadal zalogowana. | | |

## Wzór wyników do wklejenia na czat

Skopiuj, uzupełnij i wklej. Wystarczy wpisać „zaliczone” przy całej części, a szczegóły tylko przy tym, co nie wyszło.

```
PRÓBA: Desktop
Data:
Urządzenie i wersja systemu:
Wersja aplikacji (numer przebiegu CI albo commit):
Serwer (wersja):

Część                             | Wynik (zaliczone / nie zaliczone / pominięte)
----------------------------------|----------------------------------------------
A serwer i logowanie              | 
B telewizja na żywo               | 
C polecenia z panelu              | 
D wspólne oglądanie               | 
E dwa okna ponad godzinę          | 
F podpis aktualizacji             | 
G macOS / Linux                   | 

Co nie wyszło (krok, co zrobiłem, co się stało, czy powtarza się za każdym razem):
1.
2.

Inne uwagi (wygląd, szybkość, niejasne teksty):
```
