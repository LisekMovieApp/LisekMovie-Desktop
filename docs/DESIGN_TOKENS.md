# Design tokens

Extracted from the web panel (`LisekMovie-Frontend`, SvelteKit 5 + Tailwind CSS 4) at
`LisekMovie-app@0493d9b`. The panel defines only four brand colours of its own
(`src/routes/layout.css`, `@theme`); everything else is Tailwind 4's default theme. The
Tailwind values below were converted from `oklch()` (Tailwind 4.3 `theme.css`) to sRGB hex
so they can be used in Iced.

Usage counts are from the non-admin `.svelte` files and show what matters most.

This file is the spec. In M1 these values become one Rust module
(`crates/lisek-ui/src/theme/tokens.rs`); views never hard-code a colour, size or radius.

## 1. Colours

### Brand (`@theme` in `layout.css`)

| Token | Hex | Role (author's comment) | Tailwind name |
|---|---|---|---|
| `color.base` | `#000000` | page background | `bg-base` |
| `color.surface` | `#1a1a1a` | cards, panels, nav menu, containers | `bg-surface` |
| `color.gold` | `#bda24d` | primary accent: CTAs, buttons, active state, focus ring | `gold` |
| `color.gold_dim` | `#8a7638` | hover/pressed state, secondary accent | `gold-dim` |

Common alpha variants: `gold/15` and `gold/10` (selected/active backgrounds),
`gold/40` (badge ring), `surface/60`, `base/95` (sticky bars).

### Text (Tailwind `neutral`)

| Token | Hex | Uses | Role |
|---|---|---|---|
| `text.primary` | `#f5f5f5` (neutral-100) | 160 | titles, primary text, body default |
| `text.strong` | `#fafafa` (neutral-50) | 10 | text on highlighted controls |
| `text.secondary` | `#e5e5e5` (neutral-200) | 112 | secondary emphasis |
| `text.body` | `#d4d4d4` (neutral-300) | 176 | body copy, overviews |
| `text.muted` | `#a1a1a1` (neutral-400) | 275 | metadata, labels, hints |
| `text.subtle` | `#737373` (neutral-500) | 172 | year, counters, disabled-ish |
| `text.disabled` | `#525252` (neutral-600) | 13 | disabled |
| `text.on_gold` | `#000000` | | text on gold buttons/badges |
| `text.accent` | `#bda24d` (gold) | 194 | active nav, links, focus title |

### Lines and neutral surfaces

| Token | Hex | Role |
|---|---|---|
| `border.default` | `#404040` (neutral-700, 103 uses) | inputs, outlined buttons, dividers |
| `border.strong` | `#525252` (neutral-600) | |
| `border.accent` | `#bda24d` / hover `#8a7638` | focused/active inputs and chips |
| `surface.raised` | `#171717` (neutral-900) | menus, modals |
| `surface.sunken` | `#0a0a0a` (neutral-950) | drawer, player bars (`/90`, `/95`) |
| `overlay.white_5/10/15/20/25` | `#ffffff` at 5/10/15/20/25 % | hover fills on dark (10 % is the standard hover), progress track (25 %) |
| `overlay.black_30…85` | `#000000` at 30/50/60/70/75/80/85 % | scrims, gradients over art, badge backgrounds |

### States

| Token | Hex | Role |
|---|---|---|
| `state.error` | `#ff6467` (red-400) | error text (55 uses) |
| `state.error_soft` | `#ffa2a2` (red-300), `#ffc9c9` (red-200) | error text on tinted bg |
| `state.error_fill` | `#fb2c36` (red-500), `#e7000b` (red-600) | destructive buttons; `red-500/10` tint |
| `state.success` | `#5ee9b5` (emerald-300), `#00d492` (emerald-400) | success text; `emerald-500/15` tint (`#00bc7d`) |
| `state.warning` | `#ffd230` (amber-300), `#fee685` (amber-200) | warnings |
| `state.info` | `#74d4ff` (sky-300) | info text; `sky-500/15..20` tint (`#00a6f4`) |
| `focus.ring` | `#bda24d`, 2 px outline, 2 px offset (`:focus-visible`), cards use `ring-[3px]` | required for keyboard/D-pad |

Scrollbars: 11 px, thumb `gold_dim`, hover/active `gold`, transparent track, fully
rounded, min 32 px.

## 2. Typography

- Font: Tailwind `font-sans` = `ui-sans-serif, system-ui, sans-serif` + emoji fonts. No web
  fonts are loaded. On each OS this resolves to the system UI font: **Segoe UI**
  (Windows), **San Francisco** / Apple system font (macOS), and on Linux the fontconfig
  `sans-serif` (typically **Noto Sans**, Cantarell, DejaVu Sans or **Roboto**). Desktop
  fallback chain: `Segoe UI` → system (Apple) → `Roboto` → `Noto Sans` → `Arial` → any sans.
  No fonts are bundled or downloaded at runtime (privacy rule); a font may be bundled
  later only if the system lookup proves unreliable on Linux.
- `font-mono` only in admin/log views.

| Token | Size / line height | Uses | Typical role |
|---|---|---|---|
| `text.xs` | 12 / 16 px | 317 | badges, metadata, captions |
| `text.sm` | 14 / 20 px | 557 | **default UI text**, buttons, card titles |
| `text.base` | 16 / 24 px | 9 | |
| `text.lg` | 18 / 28 px | 58 | row headings (`font-semibold`) |
| `text.xl` | 20 / 28 px | 18 | row headings on md+ |
| `text.2xl` | 24 / 32 px | 19 | page titles |
| `text.3xl` | 30 / 36 px | 12 | detail titles |
| `text.4xl` | 36 / 40 px | 9 | hero title (mobile) |
| `text.6xl` | 60 / 60 px | 2 | hero title (desktop), `font-extrabold`, tracking tight, leading 1.05 |
| `text.badge` | 0.6 rem (9.6 px) → 12 px on sm+ | | poster badges |
| Top 10 numerals | 104 / 136 / 160 px, `font-black`, outline 3 px gold, transparent fill | | |

Weights: `semibold` 600 (151), `medium` 500 (94), `normal` 400, `bold` 700, `extrabold`
800 (hero), `black` 900 (Top 10).

## 3. Spacing

Tailwind base unit `0.25rem` = **4 px** (1 rem = 16 px). Scale used: 2, 4, 6, 8, 12, 16,
24, 32 px (`gap-1` … `px-8`). Most common: `gap-2` (8), `py-2` (8), `px-3` (12),
`px-4` (16), `gap-1` (4), `gap-3` (12), `py-1.5` (6).

| Token | px | Role |
|---|---|---|
| `space.page_x` | 16 (mobile) / 32 (md) / 48 (lg) | page and row side padding |
| `space.row_gap` | 24 / 36 (md) | vertical gap between home rows |
| `space.card_gap` | 8 | gap between cards in a carousel |
| `space.control_x` / `control_y` | 16 / 8 | buttons (`px-4 py-2`) |
| `space.input_x` / `input_y` | 12 / 8 | inputs |

## 4. Radii

| Token | px | Uses | Role |
|---|---|---|---|
| `radius.sm` | 4 (`rounded`) | 86 | badges, small chips |
| `radius.md` | 6 | 231 | **default**: buttons, inputs, cards, posters |
| `radius.lg` | 8 | 69 | panels, menus |
| `radius.xl` | 12 | 15 | modals |
| `radius.2xl` | 16 | 6 | large dialogs |
| `radius.full` | 9999 | 103 | icon buttons, avatars, pills, progress |

## 5. Elevation and effects

| Token | Value | Role |
|---|---|---|
| `shadow.sm` (`shadow`) | `0 1px 3px rgb(0 0 0/.1), 0 1px 2px -1px rgb(0 0 0/.1)` | default |
| `shadow.lg` | `0 10px 15px -3px rgb(0 0 0/.1), 0 4px 6px -4px …` | menus |
| `shadow.xl` | `0 20px 25px -5px rgb(0 0 0/.1), 0 8px 10px -6px …` | |
| `shadow.2xl` | `0 25px 50px -12px rgb(0 0 0/.25)` | modals, drawer |
| `shadow.card_hover` | `0 10px 30px rgb(0 0 0/.6)` (focus `.7`) | poster hover/focus |
| `blur` | `backdrop-blur` 8 px (sm 4, md 12, xl 24) | badges, overlays |

Iced has a single drop shadow per container and no backdrop blur: blur is replaced by a
more opaque fill (see `UI_PARITY.md` §4).

## 6. Motion

| Token | Value |
|---|---|
| `motion.fast` | 150 ms (Tailwind default transition) |
| `motion.normal` | 200 ms (card transform/shadow) |
| `motion.slow` | 300 ms (image zoom, hero) |
| `easing.standard` | `cubic-bezier(0.4, 0, 0.2, 1)` |
| `easing.out` | `cubic-bezier(0, 0, 0.2, 1)` (carousel) |
| Hover scale | poster image 1.05, Top 10 card 1.04, focus 1.05–1.07 |

## 7. Component metrics

| Component | Metrics |
|---|---|
| Poster card | aspect 2:3, radius 6, `surface` placeholder, title `text.sm medium` 8 px below, year `text.xs subtle`; hover: shadow + image scale 1.05; focus: scale 1.05, gold ring, gold title |
| Top 10 card | width 127 / 168 / 192 px, aspect 2:3, outlined gold numeral overlapping left |
| Episode / continue card | 16:9, width 220 / 260 / 300 px, radius 6, bottom gradient black 85 % → transparent, progress bar 4 px (`white/25` track, `gold` fill) |
| Badge | radius 4, padding 6×2, `text.badge semibold`; gold fill + black text, or black/75 with gold text + `gold/40` ring |
| Carousel | gap 8, side padding 16/32, arrow buttons 32 px icons, hover scale 1.25 |
| Navbar | logo height 36 / 44 px, icon buttons 40 / 44 px round, hover `white/10` + gold icon, mobile drawer 288 px `neutral-950` |
| Hero | height 78 vh (min 460, max 900), gradients: top black/75, left black/85→35→0, bottom `base`; title logo max-height 80 / 144 px; radial gold glow 14 % |
| Primary button | `gold` fill, black text, `text.sm medium`, radius 6, `px-4 py-2`; hover `gold_dim` |
| Secondary button | 1 px `border.default`, `text.body`; hover border `gold_dim` |
| Icons | 24×24 grid, 2 px stroke, round caps/joins, `currentColor` (see `assets/icons/ui`) |
| Breakpoints (web) | sm 640, md 768, lg 1024, xl 1280 px. The desktop client uses the same breakpoints on window width. |

## 8. Assets

See [`../assets/README.md`](../assets/README.md): brand logos, app icons and the 60 UI icons
(extracted from `Icon.svelte` into standalone SVG files).
