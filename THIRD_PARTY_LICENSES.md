# Third-party licenses

LisekMovie-Desktop itself is MIT-licensed (see `LICENSE`). Release packages also contain
the components below. This file is shipped inside every package.

## libmpv (bundled shared library)

| | |
|---|---|
| Component | libmpv (mpv client library), file `libmpv-2.dll` / `libmpv.2.dylib` / `libmpv.so.2` |
| License | **GNU Lesser General Public License v2.1 or later** (LGPL build: mpv configured with `-Dgpl=false`, GPL-only components disabled) |
| Windows build | zhongfly/mpv-winbuild, variant `mpv-dev-lgpl`, release `2026-12-07-afd386480c` |
| mpv source | <https://github.com/mpv-player/mpv/commit/afd386480c27e8556e9fdef503a9ca82ab754d4f> |
| Build scripts | <https://github.com/zhongfly/mpv-winbuild> (fork of <https://github.com/shinchiro/mpv-winbuild-cmake>) |
| License text | <https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html> |

libmpv is loaded as a separate shared library at run time. You may replace it with your
own build of a compatible libmpv (same file name, client API 2.x) without rebuilding the
application, as permitted by the LGPL. The exact corresponding source is available from
the links above; on request we provide the source of the bundled version (open an issue
in this repository).

The Windows `libmpv-2.dll` is statically linked with the libraries below, all under
LGPL-compatible licenses in this build:

| Library | License | Source |
|---|---|---|
| FFmpeg (libavcodec, libavformat, libavutil, libswresample, libswscale, libavfilter) | LGPL-2.1-or-later (built without `--enable-gpl` / `--enable-nonfree`) | <https://ffmpeg.org/download.html> |
| libass | ISC | <https://github.com/libass/libass> |
| FreeType | FreeType License (FTL) | <https://freetype.org> |
| HarfBuzz | MIT ("Old MIT") | <https://github.com/harfbuzz/harfbuzz> |
| FriBidi | LGPL-2.1-or-later | <https://github.com/fribidi/fribidi> |
| libplacebo | LGPL-2.1-or-later | <https://code.videolan.org/videolan/libplacebo> |
| libvpx | BSD-3-Clause | <https://chromium.googlesource.com/webm/libvpx> |
| libbluray | LGPL-2.1-or-later | <https://code.videolan.org/videolan/libbluray> |
| uchardet | MPL-1.1 / GPL-2.0+ / LGPL-2.1+ (used under LGPL/MPL) | <https://www.freedesktop.org/wiki/Software/uchardet/> |
| Little CMS (lcms2) | MIT | <https://www.littlecms.com> |
| dav1d | BSD-2-Clause | <https://code.videolan.org/videolan/dav1d> |
| zlib | zlib | <https://zlib.net> |
| Others listed by the build | see the build scripts | <https://github.com/zhongfly/mpv-winbuild> |

Verified in the pinned DLL: mpv built with `-Dgpl=false` and `-Drubberband=disabled`; the
embedded FFmpeg configuration has no `--enable-gpl`. The authoritative list of statically linked libraries is the build configuration of the
pinned release; this table is reviewed whenever the pin changes (`scripts/fetch-libmpv.ps1`).

macOS and Linux bundles: built from source by `.github/workflows/build-libmpv.yml` with the
same LGPL requirement (FFmpeg without `--enable-gpl`, mpv with `-Dgpl=false`). The exact
sources and versions are pinned in `scripts/libmpv-unix-pins.json` and listed in
`SOURCES.json` inside each archive: FFmpeg, dav1d, FreeType, FriBidi, HarfBuzz, libass,
libplacebo and mpv, under the licenses in the table above. Shipped in packages from M6.

## Keyboard libraries (Linux packages, `lib/`)

| Library | File | License | Source |
|---|---|---|---|
| libxkbcommon, libxkbcommon-x11 | `libxkbcommon.so.0`, `libxkbcommon-x11.so.0` | MIT | <https://github.com/xkbcommon/libxkbcommon> |
| libxcb-xkb (part of libxcb) | `libxcb-xkb.so.1` | MIT (X11) | <https://gitlab.freedesktop.org/xorg/lib/libxcb> |

Unmodified binaries from the Ubuntu 20.04 packages `libxkbcommon0`, `libxkbcommon-x11-0` and
`libxcb-xkb1`; their copyright files ship next to them (`lib/*.copyright`). They are loaded
only when the system has no copy of its own (`scripts/package-linux.sh`).

## Khronos Vulkan loader (Windows packages, `vulkan/vulkan-1.dll`)

- Project: <https://github.com/KhronosGroup/Vulkan-Loader>
- Version: tag `vulkan-sdk-1.4.363.0`, commit `fa218055ff4948b159f31d43f800c808a13d51df`
  (pinned in `scripts/vulkan-loader-pins.json`).
- License: Apache-2.0. The license text ships next to the DLL (`vulkan/LICENSE.txt`).
- Built unmodified from source by `scripts/build-vulkan-loader.ps1` (static CRT). It is
  loaded only when Windows has no `vulkan-1.dll` of its own (no GPU driver, e.g. in a
  virtual machine), so that `libmpv-2.dll` can start. See `docs/ADR-002-libmpv-distribution.md`.

## Rust crates

The application links many Rust crates (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 and
similar permissive licenses). Notable ones added in 0.2.0: `zip` and `flate2` (MIT,
EPUB reading and updates), `tar` and `sha2` (MIT/Apache-2.0, updates), `souvlaki` and
`zbus` (MIT, system media controls). Added in 0.3.0: `rfd` (MIT, the file dialog for
the avatar picture; XDG desktop portal on Linux, no GTK). A generated list with
every license text (`cargo about` → `licenses.html` in each package) is still to be
added to the release workflow.

## Assets

Logo and icons from the LisekMovie server repository, MIT: see `assets/README.md`.
