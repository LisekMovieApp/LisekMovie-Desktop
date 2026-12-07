# Performance notes

Goal: the client must run well on weak hardware ("działa na tosterze"). This file records
measurements and the decisions taken from them. Re-measure when a milestone adds real
content (posters, lists, playback).

## Renderer: wgpu (GPU) by default, tiny-skia as fallback

Iced 0.14 is built with both renderers. wgpu is the GPU renderer, tiny-skia renders on the
CPU. The renderer is chosen at start-up:

| Setting | Effect |
|---|---|
| default | wgpu, falls back to tiny-skia if it cannot start (no GPU driver, VM, RDP) |
| `--renderer gpu` or `LISEK_RENDERER=gpu` | wgpu, falls back to tiny-skia |
| `--renderer software` or `LISEK_RENDERER=software` | tiny-skia, falls back to wgpu |
| `ICED_BACKEND=...` (only when neither of the above is set) | passed to Iced unchanged |

A settings option replaces the environment variable in M6.

### Measurement (2026-12-07, M1 UI: servers screen)

Machine: Windows 11 Home, NVIDIA GeForce RTX 4060 Laptop GPU, 16 GB RAM.
Release build (`fat LTO`, `opt-level 3`), 1280×800 window, three runs each, first run cold.

| Renderer | Window shown (warm) | Working set | Private memory | CPU while idle (3 s) |
|---|---|---|---|---|
| tiny-skia | 54–80 ms (cold ~150–220 ms) | **25–26 MB** | **14 MB** | 0 ms |
| wgpu (Vulkan/DX12) | 59–98 ms (cold ~145–285 ms) | 164–171 MB | 207–211 MB | 0–78 ms |

"Window shown" is the time until the process has a main window handle, not until the first
frame is painted. Measured with `Process.WorkingSet64` and `PrivateMemorySize64` after 2 s.

Decision in M1 (superseded in M4, see below): **tiny-skia is the default.** It uses about 6× less memory, starts as fast, does
not depend on GPU drivers (no Vulkan/DX12 needed, works in VMs and over RDP) and is idle at
rest. The video itself is rendered by libmpv into its own surface, so the UI renderer does not
affect playback.

### Decision revised in M4 (2026-12-07): wgpu by default

With real content (a home page of poster rows, a hero backdrop, a poster grid) tiny-skia
repaints the whole window on every scroll step on the CPU, and scrolling visibly stutters on
the same RTX 4060 laptop (owner's test of the M4 build). It also has two rendering bugs met
in M3/M4 (text fading under translucent shadows, images drawn past their bounds; both worked
around, see below). wgpu scrolls smoothly and renders both cases correctly. Smooth browsing
matters more than ~140 MB of RAM on any machine with a working GPU driver, so **wgpu is now
the default** and tiny-skia stays as the automatic fallback and as `--renderer software` for
machines without usable GPU drivers. To re-measure in M6 on weak hardware (integrated GPU,
old CPU): memory and scroll smoothness of both renderers on the home page.

### Known risks, to re-check in M4 and M6

- Software rendering cost grows with the number of pixels. Scrolling a poster grid in a
  maximised 4K or HiDPI window has not been measured yet. If it drops frames on a weak CPU,
  the default may become "wgpu on capable GPUs, tiny-skia otherwise".
- Linux and macOS are not measured yet. CI runs the GUI smoke test on all six targets with the
  default renderer (Linux under Xvfb with Mesa).
- tiny-skia partial redraws (iced_tiny_skia 0.14.1) fade or erase text inside a container
  with a translucent shadow while a text cursor blinks (found in M3 on the login form; wgpu
  is fine). Workaround: form cards use `style::container_card`, which has no shadow. Any
  new shadowed container with live content must be checked on tiny-skia.

## Images (M4)

- Posters, stills, backdrops and logos are decoded, cropped to the shape they are shown in
  and scaled down on a worker thread (`apps/desktop/src/images.rs`). The UI thread never
  decodes a JPEG, and memory holds display-sized RGBA only (poster 260x390, still 440x248,
  backdrop up to 1920x800). At most 400 images stay in memory; the originals are cached on
  disk per server and revalidated with `If-None-Match` after 7 days.
- Cropping in the loader is also a workaround: iced_tiny_skia 0.14.1 draws a raster image
  over its whole computed bounds and ignores both `crop` and the clip of its container, so a
  `ContentFit::Cover` image spills over the content below it. Every image handed to the
  renderer already has its box's aspect ratio and is drawn with `ContentFit::Fill`; the hero
  takes its height from the window width (`width / 2.4`) for the same reason.
- Measured 2026-12-07, debug build, tiny-skia, home page of the test server maximised on a
  1920x1080 screen with all rows loaded: 56 MB working set, 37 MB private.

## Package size (Windows x86_64)

| Item | Size |
|---|---|
| `lisekmovie.exe` (release, stripped) | 16 MB |
| `libmpv-2.dll` (LGPL build) | 98 MB |
| Portable zip | 49 MB |
