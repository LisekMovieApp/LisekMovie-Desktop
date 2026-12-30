# UI parity: web panel → desktop client

Inventory of the web panel (`LisekMovie-Frontend`, `LisekMovie-app@0493d9b`) and the plan for
each screen in the desktop client. Names, labels and flows follow the web panel; the UI
strings come from its i18n dictionaries (`src/lib/i18n/en.json`, `pl.json`, ~2 900 keys
each, MIT), reused by key in M1 so both clients say the same thing.

Status legend: **v0.1** planned for 0.1.0 (milestone in brackets) · **later** after 0.1.0 ·
**out** out of scope (admin, or no desktop sense) · **new** desktop-only.

## 1. Screens

| Web route | Screen | Main components | Endpoints | Desktop status |
|---|---|---|---|---|
| (none) | **Server list / add / edit** | n/a | `GET /api/health`, `GET /api/status` | **new**, v0.1 [M3] |
| `/login` | Login | logo, username/password form | `POST /api/auth/login` | v0.1 [M3], per server |
| `/change-password` | Forced password change | form | `POST /api/auth/password`, `GET /api/auth/me` | v0.1 [M3] |
| `/setup` | First-run wizard | DB form, admin account | `/api/setup/*` | **out** (show "finish setup in the web panel" when `setup_required`) |
| `/` | Home | `HeroBanner`, `ContinueRow`, `ContinueBooks`, `Top10Row`, `MediaRow`×n, skeletons, empty state | `GET /api/home`, `/api/me/list`, `/api/libraries`, `/api/audiobooks/continue`, `/api/ebooks/continue` | **done** [M4]; books rows (continue listening/reading) **done** [M7] |
| `/library/[id]` (movies, tv_shows) | Library | `LibraryTitle`, `MediaRow` (recent, popular, recommended, collections), `LibraryAllSection` (grid, sort, `AlphaPicker`, title filter, paging), `ShuffleButton` | `/api/libraries/{id}/items`, `/letters`, `/recent`, `/popular`, `/recommended`, `/collections`, `/random` | **done** [M4]: rows, grid, sort, letters, paging. Title filter and Shuffle: [M6] |
| `/library/[id]` (music) | Music library | `MusicView`, `AlbumGrid`, `TrackList` | `/api/music/{lib}/artists|albums|tracks|genres` | **done** [M6]: albums, artists, tracks, playlists, liked, text filter. Genres (list, albums and tracks of a genre): **done** in 0.3.0 |
| `/library/[id]` (audiobooks, ebooks) | Book libraries | `AudiobooksView`, `EbooksView` | `/api/audiobooks/{lib}/books`, `/api/ebooks/{lib}/books` | **done** [M7]: cover grid, filters (all, in progress, not started, finished), sort, search |
| `/library/[id]` (concerts) | Concerts | `ConcertsView`, `ConcertPanel` | `/api/concerts/*` | later |
| `/media/[id]` | Movie / series detail | backdrop + logo, `MediaActions` (play/resume/start over, watched, favourite, more), `StreamPicker` (audio/subs before play), `SeasonGrid`, `CastRow`, `ScenesRow` (chapters), collection row, details (genres, director, writers, studios, tags, rating, age) | `/api/media/{id}`, `/details`, `/people`, `/collection`, `/seasons`, `/season-cards`, `/state`, `/chapters/{n}/image`, `/next` | **done** [M4]: backdrop, logo, details, seasons, cast, collection row. Play and start over [M5]; watched/favourite toggles, season watched, chapters row [M6] |
| (none) | **Downloads** (offline) | web: "Download" in the detail page's more menu | `POST /api/media/{id}/download-ticket`, `GET /api/media/{id}/download?ticket=` (Range) | **done** in 0.3.0: Download button on film and episode pages, per episode and for a whole season; downloads page with progress, pause, resume (also after a restart), delete, open folder; plays downloaded files without a server and remembers the position. Files in `Videos/LisekMovie` (portable: `data/downloads`) |
| `/media/[id]/season/[season]` | Season page | `EpisodeList`, `EpisodeCard`, `EpisodeInfoModal` | `/seasons/{n}/episodes`, `/seasons/{n}/poster`, `/thumb`, `/seasons/{n}/state` | **done** [M4], inside the detail page (season chips + episode list) |
| `/collection/[id]` | Collection | poster grid, backdrop | `/api/collections/{id}` (+ poster/backdrop) | **done** [M4] |
| `/person/[id]` | Person | photo, bio, filmography grid | `/api/people/{id}`, `/image` | **done** [M6]: photo, facts, biography, filmography; opened from cast and search |
| (overlay) | Search | `SearchOverlay`, `SearchExtraCard`, grouped results | `GET /api/search` | **done** [M4] as a page (Ctrl+K): films, series, episodes, collections, people |
| `/my-list` | My list | `MediaCard` grid | `GET /api/me/list` | **done** [M6]: favourites grid |
| `/watch/[id]` | Video player | `Player`, `PlayerBar`, `Seekbar` (trickplay), `TrackMenu`, `VolumeControl`, `NextUp`, quality menu, keys | `POST /api/media/{id}/playback`, stream/HLS/subtitles, `POST /api/telemetry/playback-progress`, `DELETE /api/playback/{s}`, `/trickplay`, `/next` | **done** [M5]: libmpv, seek bar, ±10 s, volume/mute, audio and subtitle menus (embedded + external), next episode with countdown, fullscreen, keys, progress reports. Chapters menu [M6]; quality as a setting [M6]. Trickplay thumbnails on the seek bar and an in-player quality menu (new session at the same position): **done** in 0.3.0 |
| (bar) | Music player | queue, shuffle/repeat, lyrics, like, `AddToPlaylist` | `/api/music/tracks/{id}/stream`, `/lyrics`, `/like`, `/tracks/lookup`, playlists, `POST /api/activity/heartbeat` | **done** [M6]: play album/playlist/list, shuffle, queue, like, LRC lyrics, heartbeats. Repeat (off/all/one) and playlist editing (create, rename, delete, add tracks or a whole list, remove tracks): **done** in 0.3.0 |
| `/music/album/[id]`, `/music/artist/[id]`, `/music/playlist/[id]` | Album / artist / playlist | `TrackList`, `AlbumGrid` | `/api/music/albums/{id}`, `/artists/{id}`, `/playlists/{id}` | **done** [M6] |
| `/audiobook/[id]` | Audiobook player | chapters, bookmarks, speed | `/api/audiobooks/*` | **done** [M7]: detail, player bar (chapters, ±15/30 s, speed 0.75–2.5×, volume), bookmarks add/delete, progress every 30 s and on pause/close, mark finished |
| `/ebook/[id]`, `/ebook/[id]/read/[file]` | E-book detail / reader | epub.js, pdf.js readers | `/api/ebooks/*` | **done** [M7]: native reader for EPUB, FB2/HTML (server-cleaned), TXT and comics (server pages), table of contents, font size, progress with web-compatible locators. PDF opens in the system viewer; other formats download |
| `/settings/profile` | User settings | avatar, interface language, password change | `/api/auth/me`, `PUT /api/users/me/language`, `POST /api/auth/password`, avatar upload/delete | Password change **done** [M2]. Client settings **done** [M6]: audio/subtitle languages, subtitle mode, quality, hardware decoding, autoplay, renderer, update check. Interface language (automatic from the account, or Polski/English, saved to the account) and avatar (upload, remove, shown in the nav bar): **done** in 0.3.0 |
| `/about` | About | version, credits | static + `/api/health` | **done** [M6]: one screen with the client settings, version, player status and update check |
| `/live-tv`, `/live-tv/[channel]` | Live TV / own channels | guide, channel player | `/api/livetv/*`, `/api/tv/*` | done: channels, guide, player (`browse/live.rs`, `live.rs`) |
| `/together/[code]` | Watch together | `WatchTogetherModal`, syncplay socket | `/api/syncplay/*` | done: room from a film or episode page, join by code or link, shared play/pause/seek (`browse/together.rs`, `together.rs`) |
| `/games` | Games | | `/api/games` | **out** |
| `/admin/*` (users, libraries, playback, logs, stats, plugins, trickplay, notifications, tv studio, api keys, games, media fallback) | Administration | 19 admin components | `/api/admin/*` | "Administrator panel" in the account menu for administrators: opens the system browser, signed in with a one-time ticket (`POST /api/admin/panel-ticket`); `{base}/admin` on older servers. |

## 2. Shared components (built once in `lisek-ui`)

| Web component | Desktop widget | Notes |
|---|---|---|
| `Navbar` (logo, libraries from `/api/libraries`, Home, My list, Live TV, search, `UserMenu`) | `navbar` | Same order and labels; mobile drawer → collapsed nav below 768 px window width. Adds server switcher in the user menu. |
| `UserMenu` (profile, admin panel, logout) | `user_menu` | + "Switch server", "Manage servers" |
| `PosterCard`, `MediaCard`, `SkeletonCard` | `poster_card`, `skeleton` | One widget with variants (poster 2:3, landscape 16:9, progress bar, badges) |
| `MediaRow`, `Carousel`, `Top10Row`, `ContinueRow` | `carousel_row` | Horizontal scrollable row with arrow buttons and keyboard focus; Top 10 variant draws the outlined numeral |
| `HeroBanner` | `hero` | Rotating hero with backdrop, gradient scrims, title logo |
| `EpisodeCard`, `EpisodeList`, `SeasonGrid` | `episode_card`, `season_grid` | |
| `CastRow`, `PersonCard` | `person_card` | |
| `ScenesRow` | `chapter_row` | |
| `AlphaPicker` | `alpha_picker` | |
| `ScrollTabs` | `scroll_tabs` | |
| `Modal`, `MoreMenu`, `Toaster` | `modal`, `menu`, `toast` | |
| `Icon` | `icon` | SVG from `assets/icons/ui` via Iced's `svg` widget, tinted with `currentColor` replaced at load |
| `Avatar` | `avatar` | Image or initial on gold |
| `StreamPicker`, `TrackMenu` | `track_menu` | Audio/subtitle choice |
| `ListError`, `ErrorFallback` | `error_state` | Retry button, same copy |
| Buttons, inputs, toggles | `button::primary/secondary/icon`, `text_input` styles | Styles only from tokens |
| `lib/spatial` (D-pad focus navigation) | `focus` module | Arrow-key focus movement across rows and grids, Enter/Escape; the basis for D-pad input |

## 3. Flows to keep identical

- Login → (temporary password? → change password) → home.
- Expired/revoked session (401 `invalid_token`) → that server's login screen, other servers
  untouched.
- Detail → Play (resume from `position_seconds`) / Start over; stream picker before play.
- Player: next-up card near the end of an episode (`/api/media/{id}/next`), progress
  reports per §6 of `SERVER_API.md`, final report on exit.
- Keyboard shortcuts (from `lib/player/keys.ts`): Space/K play-pause, J/L ±10 s, M mute, F fullscreen, C subtitles, Esc back, media keys
  (play/pause/stop/next/previous/rewind/fast-forward). Arrows move focus in the player bar
  (spatial navigation), as on the web; the desktop adds ←/→ seek and ↑/↓ volume while the bar is hidden.

## 4. What Iced cannot reproduce 1:1, and the workaround

| Web feature | Problem in Iced 0.14 | Workaround |
|---|---|---|
| `backdrop-filter: blur` (badges, drawer, overlays) | No backdrop blur | Opaque/semi-opaque fill one step darker (`black/85` instead of `black/70` + blur). Visually close on dark UI. |
| Multiple box shadows, `drop-shadow` on text/logo | One shadow per container, no text shadow | Single shadow from the token; text over images gets a gradient scrim (already present in the web design) |
| `-webkit-text-stroke` (Top 10 outlined numerals) | No text stroke | Pre-rendered SVG numerals 1–10 (outline path, gold stroke) |
| CSS transitions (hover zoom 1.05, fades) | No implicit transitions | Small animation helper driven by `window::frames()` for hover scale/opacity; disabled with "reduce motion" |
| Radial gradient (hero gold glow) | Only linear gradients | Pre-rendered radial glow image (PNG/SVG) layered under the hero |
| `object-fit: cover` + image zoom on hover | `image` supports `ContentFit::Cover`; scaling via `Scale` widget is limited | Cover fit; hover zoom implemented by cropping/scaling the handle, or dropped if too costly (low priority) |
| Responsive breakpoints (`sm/md/lg`) | No media queries | `responsive` widget / window-size state with the same breakpoints |
| HTML/rich text (overviews, bios) | Plain text only | Server sends plain text; links rendered as buttons |
| E-book readers (epub.js, pdf.js) | No HTML/PDF engine | [M7] A small native reader: EPUB/HTML turned into headings, paragraphs, quotes and images (no CSS layout); comics from `pages/{n}`; PDF in the system viewer. `pdfium-render` for in-app PDF: later |
| Video inside the page (`<video>`, hls.js) | No video widget | libmpv render API → texture in Iced (see ADR-001) |
| Card shadow behind forms (login, add server) | tiny-skia damage redraws repaint the translucent shadow over text, so text fades while a cursor blinks | Form cards have no shadow (`style::container_card`); the border and raised fill keep the card readable. See `PERF.md` |
| `font-medium` (500) on buttons | System font lookup for weight 500 picked a symbol font on Windows (Segoe UI has no Medium face) | Regular (400) for buttons; semibold (600) for headings works. Revisit if a bundled font is ever added |
| Emoji / font fallback | cosmic-text uses system fonts; colour emoji depends on OS fonts | System fonts only, as the web |

None of these justifies the hybrid (webview) approach; ADR-001 records it as a fallback.
