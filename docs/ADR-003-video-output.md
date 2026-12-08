# ADR-003: Video output for the libmpv player

- Status: Accepted (first version); GPU path planned
- Date: 2026-12-08
- Related: ADR-001 (video embedding plan), ADR-002 (shipping libmpv)

## Context

ADR-001 lists three ways to show mpv's picture inside the Iced window: the render API
into a GPU texture (preferred), a native child window, and a software read-back as the
last resort. The app's default renderer is tiny-skia (CPU), chosen for its lower memory
use (`docs/PERF.md`), and must also run on machines without a working GPU driver.

M5 was built without access to the owner's PC, in a cloud container with no GPU. Only a
path that runs headless could be built and verified there.

## Decision

1. **First version: mpv's software render API** (`MPV_RENDER_API_TYPE_SW`, libmpv 0.34+).
   - `lisek-player::mpv::MpvPlayer` creates the handle with `vo=libmpv` and a render
     context of type `sw`.
   - A render thread waits for mpv's update callback, draws the frame as `rgb0` into a
     buffer at the size of the video area (mpv scales and letterboxes), sets alpha to 255
     and hands it to the UI as RGBA.
   - The UI shows it with an `image` widget, so it works the same with tiny-skia and wgpu.
   - Frames are capped at 3840x2160 pixels; larger windows get a scaled-down frame.
   - Decoding stays hardware-accelerated where possible (`hwdec=auto-copy-safe`).
2. **Next: GPU path behind the same API.** The render thread is the only part that knows
   how frames are drawn. A wgpu/OpenGL render context (ADR-001 option 1) replaces it when
   the wgpu renderer is active, and the software path stays as the fallback for
   tiny-skia and broken GPUs. This needs a GPU to develop and test, so it is scheduled
   for when the owner's PC (or a GPU CI runner) is available.
3. **Overlay:** controls, menus and the next-episode card are ordinary Iced widgets drawn
   over the picture. Subtitles are drawn by mpv into the frame; while the control bar is
   visible they are lifted with `sub-margin-y`.

## Consequences

- Works on every OS and renderer, including VMs without a GPU, with no extra dependency.
- CPU cost: every frame is converted to RGB by mpv and copied to the UI. Measured in the
  cloud container (no GPU, 4 vCPU, 1280x720 H.264 at 25 fps, window 1280x800, tiny-skia):
  see `docs/PERF.md`. Fine for 1080p on current CPUs; 4K at 60 fps needs the GPU path.
- HDR is tone-mapped to SDR by mpv; there is no HDR output until the GPU path.
- The integration tests in `crates/lisek-player/tests/mpv_playback.rs` exercise this path
  with the real libmpv (generated `lavfi` clip, `ao=null`).
