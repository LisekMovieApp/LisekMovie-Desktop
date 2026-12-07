# Raport z fazy 1 (M0): rozpoznanie

Data: 2026-12-07. Serwer czytany z `LisekMovie-app@0493d9b` (2026-12-06, `1.0.0-beta`),
sklonowany obok repo tylko do odczytu. Serwer testowy odpowiada (`/api/health` = 200,
`1.0.0-beta`); wykonano wyłącznie GET na `/api/health`, `/api/status`, `/api/openapi.json`.
Bez logowania (zmienne `LISEK_TEST_*` nie są jeszcze ustawione).

## Co powstało

| Plik | Zawartość |
|---|---|
| `docs/SERVER_API.md` | Auth, sesje, playback, streaming, WebSocket + tabela ~110 endpointów użytkownika (generowana z OpenAPI) i lista 140 endpointów admina |
| `docs/server-openapi.json` | Snapshot OpenAPI serwera (247 ścieżek, 325 schematów) |
| `tools/gen_api_tables.py` | Generator tabel endpointów z OpenAPI |
| `docs/DESIGN_TOKENS.md` | Kolory (4 marki + paleta Tailwind w hex), typografia, odstępy, promienie, cienie, animacje, wymiary komponentów |
| `docs/UI_PARITY.md` | Ekran → komponenty → endpointy → status w kliencie; czego Iced nie odtworzy i obejścia |
| `docs/ADR-001-ui-framework.md` | Iced vs Slint vs egui vs Dioxus vs Tauri 2, decyzja Iced + libmpv, plan osadzenia wideo, TLS dla mpv, wariant hybrydowy (nie wdrażany), minimalne wersje systemów |
| `proposals/SERVER_TODO.md` | 11 propozycji zmian serwera (P1–P3) |
| `assets/` | Logo, ikony aplikacji, 60 ikon UI (SVG z `Icon.svelte`), informacja o licencji MIT |

## Jak działa serwer (najważniejsze dla klienta)

- Auth: `Authorization: LisekMovie Token=...`, token nieprzezroczysty, sesja 30 dni bez
  odświeżania. 401 `invalid_token` = pokazać logowanie do tego serwera. Konto z hasłem
  tymczasowym dostaje 403 `password_change_required` (trzeba ekranu zmiany hasła).
- Logowanie przyjmuje `client`, `device`, `device_id`; nieznane pola są ignorowane, więc
  `client_version` można wysyłać bezpiecznie (serwer go nie zapisuje).
- Wykrywanie serwera: tylko `/api/health` (wersja) i `/api/status` (setup). Brak UUID i
  nazwy serwera, więc tryb zgodności "API 0", kluczem jest znormalizowany adres.
- Odtwarzanie: `POST /api/media/{id}/playback` zwraca `stream_url` z biletem `?ticket=`
  (bez tokenu sesji w URL). Serwer sam wybiera direct play / remux (HLS) / transkodowanie
  na podstawie zgłoszonych możliwości klienta. libmpv obsłuży prawie wszystko, więc
  będziemy dostawać direct play z HTTP Range.
- Postęp: `POST /api/telemetry/playback-progress` z eventami play/pause/seek/heartbeat/stop;
  serwer podaje w odpowiedzi interwał kolejnego raportu.
- "Kontynuuj oglądanie" nie jest w `/api/home`; web składa go z `GET /api/me/list`.
- WebSocket `/api/notifications/socket`: token w pierwszej ramce, zdarzenia
  `library_changed` (odświeżanie widoków).
- Błędy: zwykle `{error_code, message}`, ale nie zawsze, więc klient patrzy najpierw na status.

## Paleta

Tło `#000000`, powierzchnie `#1a1a1a`, złoty `#bda24d`, hover/pressed `#8a7638`. Reszta to
domyślna paleta Tailwind 4: teksty neutral-100…500 (`#f5f5f5`…`#737373`), ramki
neutral-700 `#404040`, błąd `#ff6467`, sukces `#5ee9b5`, ostrzeżenie `#ffd230`. Font
systemowy (bez fontów webowych). Domyślny promień 6 px, fokus: złota obwódka 2 px.

## Plan (bez zmian względem briefu)

M1 workspace + tokeny + szkielet Iced + CI → M2 `lisek-core` (klient API, normalizacja URL,
auth, serwery, tryb zgodności, testy) → M3 ekran serwerów, logowanie per serwer, keyring →
M4 home, biblioteki, szczegóły, wyszukiwarka → M5 prototyp libmpv na 3 systemach, potem
odtwarzacz → M6 ustawienia, muzyka, PERF.md, paczki, 0.1.0 → M7 książki, integracje, arch. P2.

## Ryzyka

1. **Osadzenie libmpv w Iced** (największe). Iced nie ma widgetu wideo; plan: mpv render
   API (OpenGL) → tekstura wgpu, zapasowo okno potomne. Prototyp na 3 systemach w M5,
   zanim powstanie pełny odtwarzacz.
2. **TLS self-signed dla mpv**: mpv nie użyje naszego weryfikatora rustls. Plan: lokalny
   proxy na 127.0.0.1 przez klienta rustls z przypiętym odciskiem. Do sprawdzenia w M5.
3. **Iced przed 1.0**: zmiany API między wersjami; przypinamy dokładną wersję (0.14.x).
4. **Efekty z weba** (blur, obrys tekstu Top 10, gradient radialny): obejścia opisane w
   `UI_PARITY.md`, wygląd będzie bardzo zbliżony, nie piksel w piksel.
5. **Testy na Linux/macOS**: pracuję na Twoim Windowsie, więc Linux i macOS sprawdzi CI,
   a prototyp libmpv na macOS/Linux wymaga maszyny lub runnera GitHub.
6. **Zapisy na serwerze testowym**: raportowanie postępu i znaczniki obejrzane/ulubione
   zmieniają stan konta; potrzebne osobne konto testowe.

## Pytania do Ciebie

1. **Konto testowe**: czy `LISEK_TEST_USER` to osobne konto (nie admin), na którym mogę
   raportować postęp odtwarzania? Proszę ustawić `LISEK_TEST_URL/USER/PASS` w `.env`
   (repo go ignoruje) albo w zmiennych środowiskowych przed M2.
2. **libmpv na Windows (M5)**: potrzebuję gotowej kompilacji libmpv (`mpv-2.dll` + plik
   `.lib`/`.def`, ok. 30–40 MB, np. buildy shinchiro z GitHub). Mogę pobrać ją sam do
   katalogu poza repo, czy wolisz pobrać ją ręcznie?
3. **Push i CI**: commity robię lokalnie. Czy mam pushować na `main` w
   `LisekMovieApp/LisekMovie-Desktop`, czy pracować na gałęziach i otwierać PR-y?
   (`gh` nie jest zainstalowane; push przez git działa, jeśli masz zapisane dane logowania.)

Reszta decyzji jest ustalona w briefie; na nie nie czekam.
