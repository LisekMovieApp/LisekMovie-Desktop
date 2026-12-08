# Assets

Copied from the LisekMovie server repository
(<https://github.com/LisekMovieApp/LisekMovie-app>, commit `0493d9b`, 2026-12-06).

| Path | Origin | Notes |
|---|---|---|
| `brand/logo_notext.svg` | `LisekMovie-Frontend/src/lib/assets/logo_notext.svg` | fox mark, gold `#bda24d` / `#8a7638` |
| `brand/logo_text.svg` | `LisekMovie-Frontend/src/lib/assets/logo_text.svg` | mark + wordmark (navbar) |
| `brand/favicon.svg` | `LisekMovie-Frontend/src/lib/assets/favicon.svg` | |
| `icons/app/*.png` | `LisekMovie-Frontend/static/icons/` | 32, 180 (apple-touch), 192, 512 px; maskable variants. Source for the Windows `.ico`, macOS `.icns` and Linux hicolor icons (generated in M1/M6). |
| `icons/app/lisekmovie.ico` | generated from `icon-512.png` (Pillow; 16–256 px) | Windows exe icon (`apps/desktop/build.rs`) and MSI shortcut |
| `icons/ui/*.svg` | `LisekMovie-Frontend/src/lib/components/Icon.svelte` | 60 UI icons, 24×24, stroke 2, `currentColor`. Extracted mechanically, paths unchanged. |

## License

The LisekMovie server repository, including these files, is released under the
**MIT License**, Copyright (c) 2026 plhappylemonpl. This repository is MIT as well
(see `../LICENSE`); the copyright notice of the original applies to the files above.

The "LisekMovie" name and fox logo identify the project. Use them only for this client
and LisekMovie-related work.

Not copied: the metadata provider logos (`src/lib/assets/providers/*`: TMDB, TheTVDB,
IMDb, AniDB, …). They are third-party trademarks with their own usage terms and are only
needed by the admin "fix match" UI, which is out of scope for v0.1.
