# Performance notes

Goal: the client must run well on weak hardware ("działa na tosterze"). This file records
measurements and the decisions taken from them. Re-measure when a milestone adds real
content (posters, lists, playback).

## Renderer: wgpu (GPU) by default, tiny-skia as fallback

Iced 0.14 is built with both renderers. wgpu is the GPU renderer, tiny-skia renders on the
CPU. The renderer is chosen at start-up:

| Setting | Effect |
|---|---|
| default ("automatic") | wgpu, falls back to tiny-skia if it cannot start (no GPU driver, VM, RDP); since 0.4.2 tiny-skia first on Linux without a DRM render node (or with `LIBGL_ALWAYS_SOFTWARE`) and on machines with 4 GB of RAM or less |
| `--renderer gpu` or `LISEK_RENDERER=gpu` | wgpu, falls back to tiny-skia |
| `--renderer software` or `LISEK_RENDERER=software` | tiny-skia, falls back to wgpu |
| `ICED_BACKEND=...` (only when neither of the above is set) | passed to Iced unchanged |

Since M6 the settings screen also chooses it (saved in `settings.json`, applied at the next start); the flag and the environment variable still win.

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
  backdrop up to 1920x800). At most 160 MiB of decoded pixels stay in memory (since 0.4.2;
  before, 400 images of any size), oldest loaded first out; the originals are cached on
  disk per server and revalidated with `If-None-Match` after 7 days.
- Cropping in the loader is also a workaround: iced_tiny_skia 0.14.1 draws a raster image
  over its whole computed bounds and ignores both `crop` and the clip of its container, so a
  `ContentFit::Cover` image spills over the content below it. Every image handed to the
  renderer already has its box's aspect ratio and is drawn with `ContentFit::Fill`; the hero
  takes its height from the window width (`width / 2.4`) for the same reason.
- Measured 2026-12-07, debug build, tiny-skia, home page of the test server maximised on a
  1920x1080 screen with all rows loaded: 56 MB working set, 37 MB private.

### Image decoding (2026-12-12)

Measured in the cloud test machine (4 vCPU, Xvfb, llvmpipe, release build) against
`tools/mock_server.py` extended to 3000 films, with full-size images (posters 1000x1500,
backdrops 3840x2160). Home page after sign-in, 15 s, ~90 images (70 posters, 21 backdrops):

| Build | Renderer | Disk cache | RSS | Peak |
|---|---|---|---|---|
| 0.3.1 (one thread per image) | software | full | 1234 MB | 1640 MB |
| 0.3.1 | GPU | full | 1397 MB | 1777 MB |
| 2 decoding threads | software | empty | 182 MB | 243 MB |
| 2 decoding threads | software | full | 190 MB | 258 MB |
| 2 decoding threads | GPU | full | 329 MB | 405 MB |

The decoded pictures themselves take ~45 MB. The rest was buffers of ~90 full-size decodes
running at once (a full disk cache made it worse: every file is ready at the same moment),
which the allocator then kept. Images now go through a queue served by at most
`DECODE_THREADS` (2) threads in `images.rs`, in request order, so the first rows still show
first (visible cards were drawn within ~3 s of sign-in with a full cache).

### Loading only cards near the screen, disk cache limit (2026-12-12)

Card pictures (`browse/cards.rs`, `picture`) are requested by a `sensor` around the placeholder,
once the card comes within `LOAD_AHEAD` (800 px) of the visible part of the page or of its
row. Home rows, "Continue watching" and the library grid and rows no longer request every
picture up front. Same test as above, first visit with an empty cache: home page 54 images
and 12.8 MB downloaded instead of 91 images and 21.6 MB (RSS 183 MB, peak 237 MB); the
Films library tab 12 posters instead of 120. Scrolling down or along a row loads the rest.

The disk cache of all servers together is kept under 500 MB: when the browser opens a
server, a background thread deletes the copies downloaded or revalidated longest ago until
400 MB are left (`images.rs`, `trim_disk_cache`).

### Failed images and parallel requests (2026-12-12)

An image that failed because of the network, a timeout or a server error may be loaded
again after `RETRY_AFTER` (30 s, `images.rs`): its card asks again the next time the page
is redrawn after a message while the card is near the screen. There is no timer, so an idle
page does not retry by itself. A `404` or an unreadable image stays failed until restart.

The home page (4 requests), the library rows (3) and the item page extras (3) are now
requested at the same time instead of one after another, so each waits for its slowest
request, not for the sum. The gain was not measured; it grows with the latency to the server.

## Idle and minimized window (0.4.2, 2026-12-15)

Cloud machine (4 vCPU, no GPU, Xvfb with openbox, llvmpipe), release builds, home page of
`perf_mock.py` (3000 films, posters 1000x1500, backdrops 3840x1600) after sign-in. CPU is
the app's user + system time over the interval.

| Build | Renderer | Home RSS | Window shown, 30 s | Minimized, 45 s |
|---|---|---|---|---|
| 0.4.2 before | default (wgpu on llvmpipe) | 372 MB | 920 ms | 820 ms |
| 0.4.2 before | software | 228 MB | 540 ms | 320 ms |
| 0.4.2 | automatic (software: no GPU) | 231 MB | 470 ms | 10 ms |

- A minimized window no longer rotates the hero (every 9 s) and the video player drops
  its 500 ms tick (a next-episode countdown keeps it). Minimized is the 0 x 0 size on
  Windows, elsewhere `window::is_minimized` asked when the window loses focus.
- The CPU while shown is the hero rotating every 9 s; with it paused the app is idle.

## Package size (Windows x86_64)

| Item | Size |
|---|---|
| `lisekmovie.exe` (release, stripped) | 16 MB |
| `libmpv-2.dll` (LGPL build) | 98 MB |
| Portable zip | 49 MB |

## Video playback (M5)

- Video goes through mpv's software render API (`docs/ADR-003-video-output.md`): mpv draws
  each frame as RGB at the size of the window, the UI shows it as an image.
- Measured 2026-12-08 in a cloud container (4 vCPU, no GPU, Xvfb), release build,
  tiny-skia, 1280x800 window, 1280x720 H.264 at 25 fps from the mock server
  (`tools/mock_server.py`), no audio device: about 43 % of one CPU core for the whole
  app, 200 MB resident (the 50 MB test file sits fully in mpv's demuxer cache, which is
  capped at 150 MB ahead and 50 MB behind). Debug build: about 150 %.
- Since 0.4.2 the demuxer cache follows physical memory: 150 + 50 MiB above 8 GiB,
  96 + 32 MiB with 4-8 GiB, 64 + 16 MiB with 4 GiB or less. Music and audiobooks use
  24 + 8 MiB (`CacheSize` in `crates/lisek-player/src/mpv.rs`).
- The wgpu renderer also plays correctly (checked on Mesa llvmpipe, a software GPU, so its
  CPU figure says nothing about real GPUs).
- Not measured yet: 1080p/4K files, the wgpu renderer on a real GPU, hardware decoding,
  Windows and macOS. To do on the owner's PC.

## Music playback (M6)

Measured in the cloud test machine (Xvfb, llvmpipe, release build, default renderer),
with the mock server's music library and PulseAudio's null sink:

| State | RSS | CPU |
|---|---|---|
| Music page open, nothing playing | 188 MB | idle |
| Playing (audio-only libmpv, bar with progress) | 246 MB | ~8 % of one core |

The audio player is a second libmpv instance with `vo=null` and no render thread;
most of the CPU is the UI redrawing the progress bar under llvmpipe. Re-check on a
real GPU and on weak hardware before 1.0.

Fixed in 0.2.0: with the GPU renderer a playing video flickered (seen on Windows,
and as black frames in screenshots on llvmpipe: 26 of 40). Iced 0.14 uploads images
over 2 MB to the GPU on a worker thread, so a new frame's handle drew nothing until
its upload finished. The player now shows a frame only once `image::allocate` has
finished, and keeps the previous one on screen until then (0 of 40 black).

## Books (M7)

The reader shows one chapter at a time in a scrollable column of text blocks, so long
books cost only the open chapter's layout. EPUB images are size-limited when the file
is unpacked. The audiobook player is the same audio-only libmpv instance as music
(the two stop each other). The player bars use `style::container_card` (no shadow):
with tiny-skia a shadowed bar faded its text during partial redraws.
