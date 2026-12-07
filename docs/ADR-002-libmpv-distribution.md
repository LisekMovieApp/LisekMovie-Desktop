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
5. **macOS and Linux (M5/M6):** no maintained LGPL binary builds are known. Plan: build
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
  DLL would fail to load. M5 decides between bundling the loader (Apache-2.0,
  redistributable) next to `libmpv-2.dll` and a build without the Vulkan dependency.
  All other imports are Windows system DLLs or the Universal CRT.

- The Windows package is ~110 MB unpacked, almost all libmpv. Acceptable for a video
  player; the app binary itself stays small (`docs/PERF.md`, M6).
- Upgrading libmpv = edit `libmpv-pins.json` (file names + SHA-256), push, re-verify the
  licence flags, update `THIRD_PARTY_LICENSES.md`.
- Building libmpv for macOS/Linux in CI is real work, scheduled with the player (M5) and
  packaging (M6).
