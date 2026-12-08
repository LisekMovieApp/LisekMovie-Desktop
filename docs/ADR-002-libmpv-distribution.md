# ADR-002: Shipping libmpv

- Status: Accepted
- Date: 2026-12-07

## Context

The owner requires packages that run without installing anything (no mpv, FFmpeg or VC++
Redistributable), the repository is MIT, and builds must be reproducible. libmpv bundles
FFmpeg; a GPL build would force the whole distributed package under GPL terms.

## Decision

1. **LGPL builds only.** libmpv built with `-Dgpl=false` and FFmpeg without
   `--enable-gpl`/`--enable-nonfree`. Using a GPL build needs a new ADR and the owner's
   approval.
2. **Loaded at run time** from the application directory (`libloading`), not linked at
   build time. Consequences: no import library or headers are needed to compile, CI
   builds on every OS without libmpv, the user can replace the library (LGPL §6), and a
   missing library is a clear error message instead of a failed start.
3. **Windows:** `zhongfly/mpv-winbuild`, variant `mpv-dev-lgpl` (x86_64, aarch64),
   pinned in `scripts/libmpv-pins.json` with SHA-256. Verified in the DLL: `-Dgpl=false`,
   `-Drubberband=disabled`, no `--enable-gpl` in the FFmpeg configuration. Single
   self-contained `libmpv-2.dll` (~98 MB, FFmpeg and other libraries statically inside).
4. **Mirror:** upstream deletes releases after ~30 days, so the `mirror-deps` workflow
   copies the pinned archives into this repository's release `deps-libmpv-<date>`.
   `scripts/fetch-libmpv.ps1` tries the mirror first, then upstream; both must match the
   pinned SHA-256.
5. **macOS and Linux (M5/M6):** no maintained LGPL binary builds are known. Build script
   and workflow exist since M5 (`scripts/build-libmpv-unix.sh`,
   `.github/workflows/build-libmpv.yml`, sources in `scripts/libmpv-unix-pins.json`);
   the first run happens in pin mode (hashes printed, then committed). Plan: build
   libmpv + FFmpeg (LGPL configuration) in CI from pinned source tarballs with SHA-256,
   cache the result as a mirror release the same way, and bundle it (`.app/Contents/Frameworks`
   with `@rpath`, AppImage `usr/lib`). Distribution `libmpv` packages are not used for the
   bundles because Debian/Ubuntu build FFmpeg with `--enable-gpl`.
6. **Static CRT on Windows** (`.cargo/config.toml`: `+crt-static`), checked in CI with
   `dumpbin /dependents` (`scripts/package-windows.ps1`). The libmpv DLL is built with
   MinGW/clang against the system UCRT (`api-ms-win-crt-*` is part of Windows 10+).

## Consequences

- **`libmpv-2.dll` imports `vulkan-1.dll`** (the Khronos Vulkan loader). It is installed
  with every current GPU driver, but missing on some VMs and very old machines, where the
  DLL fails to load. All other imports are Windows system DLLs or the Universal CRT.
  See "Vulkan on Windows" below for how this is handled.

- The Windows package is ~110 MB unpacked, almost all libmpv. Acceptable for a video
  player; the app binary itself stays small (`docs/PERF.md`, M6).
- Upgrading libmpv = edit `libmpv-pins.json` (file names + SHA-256), push, re-verify the
  licence flags, update `THIRD_PARTY_LICENSES.md`.
- Building libmpv for macOS/Linux in CI is real work, scheduled with the player (M5) and
  packaging (M6). See "Linux and macOS builds" below for the caching rule.

## Vulkan on Windows (decided 2026-12-07)

Options considered:

| Option | Verdict |
|---|---|
| Use a libmpv build without Vulkan | Rejected for now. No maintained Windows LGPL build ships without it (zhongfly, shinchiro and the official builds all link libplacebo with Vulkan). Building our own MinGW toolchain for Windows is a lot of work to remove a ~1 MB dependency. |
| Delay-load `vulkan-1.dll` | Not possible: the import lives in `libmpv-2.dll`, not in our executable, and we do not relink it. |
| Bundle the Khronos loader and load it only when the system has none | **Chosen.** |
| Start without the player and explain why | **Chosen, in every case**, as the last line of defence. |

How it works:

1. libmpv is loaded at run time (`lisek-player::mpv_lib`, `libloading`), never linked.
   The app starts, browses and logs in without it.
2. Before loading libmpv, the client tries the system `vulkan-1.dll`
   (`LOAD_LIBRARY_SEARCH_SYSTEM32`). If that fails and `vulkan/vulkan-1.dll` exists next to
   libmpv, it loads that copy first. Windows then resolves libmpv's import to the module
   already in the process. The system loader always wins when present, so a newer driver
   loader is never shadowed.
3. The bundled loader is the Khronos Vulkan-Loader (Apache-2.0), built from a pinned tag by
   `scripts/build-vulkan-loader.ps1` (static CRT) and cached in CI by the hash of its pins and
   script. It ships as `vulkan/vulkan-1.dll` in the Windows package. Without a Vulkan driver
   it simply reports no devices; mpv on Windows renders with Direct3D 11 (`gpu-api=d3d11`)
   anyway. The `windows-2022` CI runner has no GPU driver and no system loader, so CI
   exercises exactly this path.
4. If libmpv still cannot be loaded, the player is reported as unavailable with the reason
   (file not found, or "a library it needs is missing (often vulkan-1.dll)"). Today this shows
   on the About screen; in M5 it shows where playback starts. `lisekmovie --check-player`
   prints the same result (exit code 2 = unavailable) and runs in CI on both Windows runners.

## Linux and macOS builds: caching rule

libmpv and its LGPL dependencies for Linux and macOS are built by a separate workflow, never
by the regular CI run:

- Input is the pins file (source tarball URLs + SHA-256). The workflow runs only when the
  pins change or by hand, like `mirror-deps.yml`.
- Output goes to a mirror release (`deps-libmpv-<platform>-<date>`) together with a
  `SHA256SUMS` file; the resulting archive hashes are written back into the pins file.
- CI and the packaging scripts download from the mirror and check the hash, exactly as
  `fetch-libmpv.ps1` does on Windows. A cache miss fails loudly instead of rebuilding.

