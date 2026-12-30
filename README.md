<p align="center">
  <img src="docs/assets/github/banner.webp" alt="LisekMovie Desktop" width="100%" />
</p>

<h1 align="center">LisekMovie Desktop</h1>

<p align="center">
  <strong>Your LisekMovie library, native on your computer.</strong><br />
  Desktop client for a self-hosted LisekMovie server: Rust · Iced · libmpv — for Windows, Linux and macOS
</p>

<p align="center">
  <a href="https://github.com/LisekMovieApp/LisekMovie-Desktop/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/LisekMovieApp/LisekMovie-Desktop?sort=semver&label=release&color=bda24d" /></a>
  <a href="https://github.com/LisekMovieApp/LisekMovie-Desktop/actions"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/LisekMovieApp/LisekMovie-Desktop/ci.yml?branch=main&label=CI" /></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-b7410e?logo=rust&logoColor=white" />
  <img alt="Iced" src="https://img.shields.io/badge/Iced-0.14-3645ff" />
  <img alt="libmpv" src="https://img.shields.io/badge/video-libmpv-555" />
  <img alt="Platforms" src="https://img.shields.io/badge/platform-Windows%20·%20Linux%20·%20macOS-555" />
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT-555" /></a>
</p>

<p align="center">
  <a href="#download-and-run">Download and run</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#license">License</a>
</p>

---

> [!NOTE]
> **Still in active development.** LisekMovie Desktop is a work in progress: things change between versions and bugs can happen.
> If something does not work, use **Settings → Report a problem** in the app (on servers that accept reports) or [open an issue](https://github.com/LisekMovieApp/LisekMovie-Desktop/issues).

Native desktop client for the [LisekMovie](https://github.com/LisekMovieApp/LisekMovie-app)
self-hosted media server, for Linux, Windows and macOS. Written in Rust with
[Iced](https://iced.rs); video through libmpv. Add your servers, pick one, sign in,
watch and listen.

**Status:** **0.5.1**: films, series, live TV, music, audiobooks and e-books of a LisekMovie server,
with a libmpv player, a built-in reader and system media keys. Administrators open the server's
panel from the account menu: it starts in the browser, already signed in.

## Download and run

Ready-to-run packages are published on
[GitHub Releases](https://github.com/LisekMovieApp/LisekMovie-Desktop/releases) from
version 0.2.0 on, each with a SHA-256 checksum. Nothing else has to be installed.

| System | Package | How to run |
|---|---|---|
| Windows 10/11 x64, ARM64 | `…-windows-<arch>-setup.msi` | Run the installer |
| Windows 10/11 x64, ARM64 | `…-windows-<arch>-portable.zip` | Unpack anywhere, start `lisekmovie.exe` |
| Linux x86_64, aarch64 (glibc 2.31+) | `…-linux-<arch>.AppImage` | `chmod +x` the file and run it |
| Debian/Ubuntu | `…_<arch>.deb` | `sudo apt install ./file.deb` |
| Linux, any | `…-linux-<arch>.tar.gz` | Unpack anywhere, run `lisekmovie` |
| macOS 11+ Intel, Apple Silicon | `…-macos-<arch>.dmg` | Open, drag LisekMovie to Applications |

The portable Windows zip keeps settings and caches in a `data` folder next to the
program (it contains a `lisekmovie.portable` marker file; delete it to use the user
profile instead). Settings are on the ⚙ screen; the renderer choice applies at the
next start.

**Updates:** the app checks GitHub Releases at start and every 6 hours. A new version
downloads in the background, is checked against the release's signed `SHA256SUMS`
([how releases are signed](docs/RELEASE_SIGNING.md)) and goes in place when the app closes
(or at once with **Restart and update**). The portable zip,
tar.gz, AppImage and macOS app replace their own files; the Windows installer and the
`.deb` run their installer after the app exits (`.deb` asks for the password through
`pkexec`). Both switches are on the ⚙ screen.

Development builds of every commit are available as GitHub Actions artifacts
(workflow **CI**, artifact `lisekmovie-<target>`).

**macOS without a signed build:** the first start is blocked by Gatekeeper. Right-click
the app → **Open** → **Open**, or run `xattr -dr com.apple.quarantine /Applications/LisekMovie.app`.

## Build from source

Requirements: Rust (pinned in `rust-toolchain.toml`; rustup installs it). On Windows: Visual Studio 2022
Build Tools with the C++ workload.

```sh
cargo build --release -p lisekmovie
./target/release/lisekmovie
```

Video playback needs libmpv (client API 2.x, mpv 0.35+). Release packages bundle it.
For a source build on Windows:

```powershell
pwsh scripts/fetch-libmpv.ps1 -Arch x86_64
```

On Linux the distribution's `libmpv2` package works for development; on macOS,
Homebrew's `mpv`. Bundled LGPL builds for both come from
`.github/workflows/build-libmpv.yml` (ADR-002).

Without a LisekMovie server at hand, `tools/mock_server.py --video <file>` serves one film
and one series with that file, a small music library with generated tones, an audiobook,
an EPUB, a text book and a comic (sign in with password `test`).

Packages: `scripts/package-windows.ps1` and `package-windows-msi.ps1` (Windows),
`scripts/package-linux.sh` (.deb, AppImage, tar.gz), `scripts/package-macos.sh` (.dmg).
Each bundles libmpv; `scripts/fetch-libmpv-unix.sh` fetches the pinned Linux/macOS build.

Useful flags: `--version`, `--smoke-test` (checks start-up without a window),
`--exit-after-ms <n>` and `--screenshot <file.png>` (GUI smoke test), `--screen add-server|settings`,
`--check-player` (loads libmpv and reports; exit code 2 = player unavailable).
Renderer: `--renderer software|gpu` or `LISEK_RENDERER` (default: gpu with software fallback, see [docs/PERF.md](docs/PERF.md)).
Logs: `LISEK_LOG=debug`. Language: `LISEK_LANG=pl|en` (default: system language).

## Repository layout

```
crates/lisek-core     platform-independent client core (shared with Android)
crates/lisek-player   player trait and the libmpv backend
crates/lisek-ui       Iced theme, design tokens, widgets
crates/lisek-storage  config directories, OS keyring
apps/desktop          the `lisekmovie` binary
docs/                 API notes, design tokens, ADRs, reports
proposals/            changes we would like in the server
scripts/              dependency fetching and packaging
```

## Documentation

- [Server API](docs/SERVER_API.md) as used by this client
- [Design tokens](docs/DESIGN_TOKENS.md)
- [UI parity with the web panel](docs/UI_PARITY.md)
- [ADR-001: UI framework](docs/ADR-001-ui-framework.md)
- [ADR-002: shipping libmpv](docs/ADR-002-libmpv-distribution.md)
- [ADR-003: video output](docs/ADR-003-video-output.md)
- [Performance notes](docs/PERF.md)
- [Release notes](docs/releases/)
- [Server change proposals](proposals/SERVER_TODO.md)

## Privacy

The client connects only to the servers you add and, unless turned off in the settings,
to GitHub Releases to look for updates (no data about you or your servers is sent). No
telemetry, analytics, external fonts or images.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT. See [LICENSE](LICENSE). Bundled third-party components: [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
