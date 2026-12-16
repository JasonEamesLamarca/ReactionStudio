# ADR-0005: Video is painted by Rust on a native surface beside the webview

- Status: Accepted (2026-12-16)

## Context
Spec §3: raw video frames must not pass through JavaScript or JSON IPC, and Tauri must be replaced by
native surfaces where it cannot render video well. The webview's own `<video>` element was rejected:
WebView2 and WebKitGTK do not play MKV, AVI or MPEG-TS reliably (§5 lists them), and the journal needs
the exact frame the engine shows, which only our own decoder knows.

## Decision
- The engine puts decoded frames (cairo ARGB32 / BGRA bytes) into `rs_media::slot::FrameSlot`, a
  latest-frame hand-off that never blocks the producer; unpainted frames are dropped and counted.
- **Linux:** a `gtk::DrawingArea` is packed above the webview in Tauri's `WebviewWindow::default_vbox()`
  and painted with cairo on a 16 ms GLib timer (aspect kept, black bars). Tauri 2.11.6, gtk 0.18.2.
- **Windows / macOS (Plan 3):** the same `Stage` interface over a child HWND and an NSView.
- **Fallback** if an embedded surface fails on a platform: a separate native stage window (a Tauri
  `Window` without a webview) painted the same way.
- The web UI receives only state and text (positions, levels, subtitle text) as small JSON events.

## Evidence (lab, Xvfb 1280×1024, software rendering, debug build)
`apps/desktop/src-tauri/tests/stage_paints.rs`, 3 runs: 180 frames pushed at 60 Hz in 3 s, 170 painted
(≈ 57 fps), first paint 183 ms after start, drawing area 490 px high next to a live webview, centre
pixel read back from the screen = the expected colour bar.

## Consequences
Video and controls sit in separate areas (video above, web controls below); HTML cannot overlay the
video, so overlays drawn on the video (PiP preview, REC border) are painted in Rust. CPU painting
(cairo) is enough for 1080p preview scaled to the widget; a GPU path can replace it behind the same
interface if profiling on hardware asks for it.
