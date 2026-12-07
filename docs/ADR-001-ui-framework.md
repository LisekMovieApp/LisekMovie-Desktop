# ADR-001: UI framework, video player and platform baseline

- Status: **Accepted** (decision given by the project owner; this record documents the comparison)
- Date: 2026-12-07
- Deciders: project owner

## Context

LisekMovie-Desktop is a thin native client for a self-hosted media server (Linux,
Windows, macOS). Requirements that drive the choice:

1. Light: small binary, low RAM, fast start, usable on weak hardware. No Electron.
2. Look and behave like the web panel (dark theme, poster carousels, hero, keyboard and
   D-pad focus navigation).
3. A video player that direct-plays almost any file (MKV, HEVC, AV1, DTS/TrueHD, ASS
   subtitles, HLS), with fullscreen, track selection and media keys.
4. Pure Rust where possible; the core (`lisek-core`) must be reusable by the Android repo.
5. Privacy: only talk to the selected server; per-server TLS pinning that also applies to
   the video engine.

## Options

| | **Iced 0.14** | **Slint 1.x** | **egui 0.3x** | **Dioxus 0.7** (desktop) | **Tauri 2** |
|---|---|---|---|---|---|
| Rendering | Own (wgpu, tiny-skia fallback) | Own (FemtoVG/Skia/software) | Immediate mode (wgpu/glow) | System webview (WebView2/WKWebView/WebKitGTK) or experimental native (Blitz) | System webview |
| Language for UI | Rust (Elm architecture) | `.slint` DSL + Rust | Rust | Rust + RSX (HTML/CSS) | HTML/CSS/JS (could reuse SvelteKit) |
| Binary / RAM | ~10–20 MB, ~60–120 MB RAM | small, low RAM | small, low RAM | small binary, RAM of a webview (150–300 MB) | small binary, webview RAM (150–300 MB) |
| Look of a media app (cards, gradients, rounded images, carousels) | Good; custom styling per widget; no blur/text-stroke | Good, declarative; animations built in | Looks like a tool, hard to make "VOD-like"; repaint-on-input model | CSS, 1:1 with web | 1:1 with web (could even load the panel) |
| Video embedding | No widget; libmpv render API → texture (shader/`wgpu` integration), or child window | Has OpenGL underlay/texture import examples; same libmpv work | Same libmpv work via texture | `<video>` in webview: codec support depends on the OS (no MKV/DTS/ASS on WebKitGTK/WKWebView); libmpv needs a native overlay | Same as Dioxus |
| Keyboard / D-pad focus | Focus exists but spatial navigation must be written | Focus handling built in | Manual | Browser focus + JS spatial nav (web panel already has it) | Same as web |
| Licence | MIT | GPLv3 / royalty-free with attribution / commercial | MIT/Apache | MIT/Apache | MIT/Apache |
| Maturity / API stability | Pre-1.0, breaking changes each minor; used by COSMIC desktop | 1.x stable API | Stable, very popular | Pre-1.0 | Stable 2.x |
| Android reuse | Core only (UI separate) | Slint supports Android | egui supports Android | Mobile support | Mobile support |
| Risks | Video integration is our own work; breaking upgrades | Licence choice; DSL learning curve; video same as Iced | Wrong UX paradigm for a 10-foot/VOD UI | Webview dependency, codec gaps, CSP/base-path issues | Webview dependency, codec gaps; not "pure Rust" |

## Decision

**Iced (0.14.x, pinned) + libmpv**, pure Rust UI without a webview.

- Iced fits the Elm-style state model we need for multi-server sessions, renders with
  wgpu (Vulkan/Metal/DX12, GL fallback) and has a CPU fallback (tiny-skia) for weak or
  broken GPUs.
- libmpv gives direct play of practically every container/codec/subtitle format the
  server can hold, native HLS, hardware decoding (`hwdec=auto-safe`), and HTTP options
  for headers and TLS. This is what makes the server send **direct play** instead of
  transcoding (see `SERVER_API.md` §6), which also reduces server load.
- The player sits behind a `Player` trait in `crates/lisek-player`, so the backend can be
  swapped (e.g. a different engine on Android) without touching the UI.

### Video embedding plan (M5, prototype first on all three OSes)

1. **Preferred:** mpv render API (`mpv_render_context`, OpenGL) drawing into an offscreen
   FBO, shared or copied into a `wgpu` texture shown by an Iced shader widget. Works the
   same on all three OSes, lets the UI overlay (player bar, menus) be normal Iced widgets.
   Candidate crates: `libmpv2` (5.x, render API is OpenGL only) with our own GL↔wgpu
   bridge, or `mpv-engine` (has an Iced adapter: EGL side context, SW read-back or wgpu
   texture export). Both to be evaluated in the M5 prototype; pick by stability and
   copy cost at 4K.
2. **Fallback:** native child window (`wid` embedding) for the video surface with the
   overlay in a separate transparent top-level window. Simpler, zero-copy, but overlay
   z-order/focus problems (mpv docs advise against embedding with GUI toolkits).
3. **Last resort for weak GPUs:** software read-back (RGBA) at reduced resolution.

TLS for libmpv: mpv/ffmpeg cannot use our rustls verifier. For HTTPS servers with a pinned
self-signed certificate the client runs a **local loopback proxy** (127.0.0.1, random
port, per-session random path) that forwards to the server through our rustls client with
the pinned fingerprint; mpv only talks plain HTTP to loopback. This covers redirects and
HLS child URLs, and keeps the ticket out of mpv's own TLS stack. For plain `http://`
LAN/VPN servers mpv connects directly. To be validated in the M5 prototype.

### Hybrid alternative (documented, not adopted)

A native launcher (server list, login, keyring, TLS pinning) that opens the server's own
web panel in a webview after login, with libmpv only for playback.

- Pros: 1:1 UI parity for free, every new server feature appears immediately.
- Cons: webview dependency on every OS (WebKitGTK versions on Linux, WebView2 runtime on
  Windows); the panel assumes it is served at the origin root, so a base path such as
  `/lisek` breaks routing (server work needed); the panel keeps its token in a cookie and
  calls `/api` itself, so the client's per-server keyring/session model and TLS pinning
  would not apply to the webview's traffic; CSP and mixed-content rules for http LAN
  servers; ~150–300 MB more RAM; the panel's `<video>` can't play MKV/DTS/ASS in
  WKWebView/WebKitGTK, so a bridge to libmpv is required anyway.

**Not implemented without the owner's explicit approval.** Default remains native Iced.

## Platform baseline

| Priority | Targets | Minimum OS |
|---|---|---|
| 1 | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | Windows 10 (1809+) and 11 |
| 1 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | glibc **2.31+** (Ubuntu 20.04, Debian 11), X11 or Wayland, libmpv ≥ 0.35 (mpv client API 2.0) |
| 1 | `x86_64-apple-darwin`, `aarch64-apple-darwin` | macOS **11** Big Sur+ |
| 2 (later) | `i686-pc-windows-msvc`, `i686-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | same as above; wgpu GL backend / tiny-skia fallback expected |
| — | macOS 32-bit | dropped (not supported by macOS since 10.15) |

libmpv shipping: Windows and macOS bundle libmpv (`mpv-2.dll`, `libmpv.2.dylib`) inside the
package; Linux `.deb` depends on the distro's `libmpv2`/`libmpv1`, AppImage bundles it.

## Consequences

- We own the video integration and the spatial focus navigation; both get prototypes
  early (M1 skeleton for focus, M5 for video).
- Iced breaks API between minor versions: pin the exact version, upgrade deliberately.
- Some web effects need workarounds (blur, text stroke, radial gradients): see
  `UI_PARITY.md` §4.
- `lisek-core` stays UI-free (no Iced, no libmpv, no keyring) so Android can reuse it.

## References

- Iced: <https://github.com/iced-rs/iced> (0.14.0 latest on docs.rs at time of writing)
- libmpv2 crate: <https://docs.rs/libmpv2>
- mpv-engine crate: <https://docs.rs/crate/mpv-engine/0.1.0>
- mpv render API notes (`render.h`): embedding via window IDs is discouraged with GUI toolkits
