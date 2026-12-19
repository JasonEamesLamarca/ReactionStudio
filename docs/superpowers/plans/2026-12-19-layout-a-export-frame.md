# Plan 4d: export frame fix, Layout A, Windows lab desktop, h264_mf Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** fix the export's duplicated camera frame, give the video most of the window (Layout A), and look into
Windows hardware encoding on ARM64.

**Architecture:** the export's camera cursor smooths ms-truncated camera timestamps onto the camera's own cadence before
picking frames. The window keeps the native stage on top (ADR-0005); the webview below it shrinks to a slim control bar
plus an optional drawer, and tells Rust its height so the stage takes the rest.

**Tech stack:** Rust (ffmpeg-next, GTK 3, Win32/WebView2), Tauri 2, Svelte 5, vitest, Playwright.

**Spec:** `docs/MASTER_PROMPT.md`; owner decisions 2026-12-18/19 (this conversation): Layout A with a slim bar holding
record/play/position, mic level + quiet warning, quick PiP picker; panels in a drawer whose panel and height are
remembered; View → Video only (F); floating toolbox later (not in this plan); merge when lab gates are green.

## Global Constraints
- Raw video frames never go through the Tauri JS IPC (spec §3).
- Original media files are never modified (spec §14).
- GPL-3.0-or-later; no new non-allowlisted dependencies (ADR-0002).
- All builds and tests in lab-host lab environments; laptops only for short hardware checks.

## Review Focus
- A window too short for bar + drawer: the stage keeps a minimum height (180 px) and the drawer scrolls.
- HiDPI (Windows 150 %): the webview height sent from JS (CSS px) is converted to physical px on Windows only.
- Dialogs and the start page still hide the stage and give the webview the whole window.
- Recording with the drawer closed: REC state, timer and quiet-mic warning stay visible in the bar.
- A camera slower than its nominal rate (winarm-laptop ~21 fps at 30 nominal): smoothing must fall back to raw times.

---

### Task 1: export picks each camera frame once (dejitter)
**Files:** `crates/rs-media/src/cursor.rs`, `crates/rs-export/src/lib.rs`, test `crates/rs-media/tests/cursor_jitter.rs`
**Produces:** `VideoCursor::set_dejitter(&mut self, on: bool)`.
- [ ] Test `ms_truncated_camera_times_pick_each_frame_once`: mkv, 90 frames at exact 30 fps, pts = floor(j·1000/30) ms;
  for phase offsets −2.0..+2.0 ms (0.1 ms steps) call `frame_at(k/30 + o)` for k in 0..80 with dejitter on; the
  `current_time()` sequence strictly increases by one frame each step. RED without the fix.
- [ ] Implement: with dejitter on and a known fps, a decoded frame whose raw time is within 2 ms of
  `previous_smoothed + 1/fps` gets that predicted time; otherwise its raw time. Reset on seek.
- [ ] Export turns it on for the camera cursor (both export paths). `live_record_barcode_camera` 10/10 on Linux and Windows.

### Task 2: the stage takes what the webview does not need
**Files:** `apps/desktop/src-tauri/src/stage/{geometry,mod,linux,windows}.rs`, a `stage_set_panel_height` command.
- [ ] Test `geometry::split(client_h, panel_h)`: stage = client − panel, panel clamped so the stage keeps ≥ 180 px;
  panel 0 means the old half-and-half split.
- [ ] Linux: the webview widget stops expanding and gets the requested height; Windows: `layout()` uses `split`, the
  timer re-lays out when the requested height changes; JS height × scale factor on Windows.

### Task 3: Layout A in the webview
**Files:** `apps/desktop/src/lib/views/Workspace.svelte`, new `ControlBar.svelte`, `Drawer` state in `stores.ts`,
`menu-table.json` (View → Video only, F; View → Panels drawer toggle), i18n, Playwright + vitest tests.
- [ ] Bar: record/stop + pause, play/pause, seek + time, mic meter + quiet warning + REC timer, quick PiP picker.
- [ ] Drawer: tabs + panel; open state, panel and height saved in settings; closed by default.
- [ ] Video only hides the bar (webview height 0 apart from a 1-px strip); F or the menu brings it back.
- [ ] The webview reports its height (bar + drawer) through `stage_set_panel_height` whenever it changes.

### Task 4: Windows lab desktop and UI gates
- [ ] gpx-ui autologon (done 2026-12-19, verified session 1). Run the stage self-test, install test and WebDriver run.

### Task 5: h264_mf on ARM64 (winarm-laptop, over SSH, short runs)
- [ ] Probe with the CLI's FFmpeg; find the failing option; fix only if the cause is clear, else record it.

### Task 6: gates, packages, docs, PR, merge, laptops
- [ ] Linux and Windows gates; packages; STATUS/ADR-0010 update; checklists 4f/5e; PR; merge when green; copy to laptops.
