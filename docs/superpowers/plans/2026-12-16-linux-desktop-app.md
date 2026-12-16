# ReactionStudio Plan 2 — Linux desktop app (playback, real capture, Tauri UI) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Linux desktop app on Tauri 2. A user opens a video and watches it with full playback controls. At the same time the app records their real camera and microphone. The user can pause, seek and change speed, then export `reaction.mp4` and `combined.mp4` (PiP, 3 audio tracks, subtitles) from the same engine as Plan 1. Everything is verified in the lab-host lab with test devices, and the app ships as a build ready for the linux-laptop hardware test.

**Architecture:** A Rust playback engine (`rs-player`) decodes with FFmpeg and runs on an audio-master clock. Video frames go into a shared "latest frame" slot. Rust paints that slot onto a **native GTK drawing area** in the Tauri window. The webview never sees a frame (§3); it only receives small JSON status events. Real capture (`rs-capture`) implements Plan 1's `VideoCapture` / `AudioCapture` traits: the camera through FFmpeg `libavdevice` (v4l2; lavfi as the lab test device), the microphone through `cpal` (ALSA). A new `LiveSession` in `rs-session` records the captures and writes the player's events to the journal on the session clock. Export, transcription and subtitles are reused unchanged. Windows, the laptop runs and the full Phase 2 editors are Plan 3.

**Tech Stack:** Plan 1 stack, plus Tauri 2 (Rust crate `tauri`, CLI `@tauri-apps/cli`), gtk 0.18 (the version Tauri's Linux backend uses), cpal (latest), Svelte 5 + Vite + TypeScript for the UI, Vitest, Playwright, and tauri-driver + WebKitWebDriver for end-to-end tests. Exact versions are pinned in Task 0 and recorded in the ledger.

**Spec:** `docs/MASTER_PROMPT.md` (§N), `docs/plan/EXECUTION_PLAN.md`, `docs/adr/`, Plan 1 decisions in `docs/plan/plan1-decisions.md`.

## Where and how work runs

- Same as Plan 1: write on the host share, commit, then push branch `plan2-linux-desktop`. The lab env `<linux-lab-env>` (`/work/ReactionStudio`) pulls with `--ff-only`, builds, tests and pushes fmt/lockfile commits. The host pulls them back. Never `git stash` in the lab.
- In the lab, run `. /etc/profile.d/rs-ffmpeg.sh` before every cargo command. GUI tests run under `xvfb-run -a`.
- npm uses the lab cache `http://<lab-cache>:4873`. Keep `node_modules/` and `target/` in the lab only.

## Global Constraints

- Every Plan 1 global constraint still holds (licence GPL-3.0-or-later, no nonfree, never modify originals, never upscale, atomic writes, Matroska captures, 3 audio tracks with track 3 default, A/V sync < 40 ms).
- Raw video frames never go through Tauri IPC, JS or JSON (§3). IPC carries commands, status and text only.
- Tauri capabilities: least privilege (§18). No shell plugin, no `fs` scope wider than the user's chosen files, no remote URLs in the webview, strict CSP.
- The UI clearly shows when the camera or microphone is recording (§6): a red REC indicator plus the elapsed time, visible whenever capture is running.
- Recording integrity before preview (§19): a slow preview drops preview frames; it never blocks capture or the writer.
- UI strings live in locale files `en`, `es`, `ca`, `fr` (§16). No string literals in components except keys.
- Original-source paths: local paths only. Windows network paths (`\\server\share`) are refused (owner default, 2026-12-16; enforced in Plan 3 with the Windows build).
- No physical camera exists in the lab. Real-hardware behaviour is reported as "simulated-tested" until the linux-laptop run (§20).

## Review Focus

1. **Seeking near the end and while paused:** a seek to `duration − 0.1 s` while paused shows the last frames and stays paused. The journal gets `Seek` and no `Play`. Test in Task 2.
2. **Camera disappears mid-recording:** the camera files written so far stay readable, the journal ends with `Stop`, and the UI shows an actionable error instead of hanging. Test in Task 4 (capture returns an error) and Task 7 (UI message).
3. **Disk nearly full:** recording stops cleanly when free space falls under the threshold (default 500 MiB), and the files written stay valid. Test in Task 4 with an injected free-space probe.
4. **Source with no audio:** the player runs on the monotonic clock and recording still works. Test in Task 2.
5. **Very fast user input:** 50 play/pause/seek commands within 1 s keep the journal ordered and the player responsive. Test in Task 2 (player) and Task 4 (journal through `LiveSession`).

---

### Task 0: Native video surface spike and ADR-0005

**Files:**
- Create: `apps/desktop/src-tauri/` (Tauri 2 app crate `rs-app`, binary `reactionstudio-app`), `apps/desktop/ui/` (Vite + Svelte 5 + TS skeleton), `apps/desktop/src-tauri/src/stage/linux.rs`, `docs/adr/0005-native-video-surface.md`
- Modify: root `Cargo.toml` (members += `apps/desktop/src-tauri`), `deny.toml` (only if new licences appear; each new one gets a line in ADR-0002)

**Interfaces:**
- Produces: `rs_app::stage::Stage` with `Stage::attach(window: &tauri::WebviewWindow) -> Result<Stage>`, `Stage::slot(&self) -> Arc<FrameSlot>`; `FrameSlot { fn put(&self, f: RgbaFrame); fn take_latest(&self) -> Option<RgbaFrame> }`, `RgbaFrame { width: u32, height: u32, stride: usize, data: Vec<u8>, pts: Ns }` (in `rs-player`, Task 2 — the spike defines it locally and Task 2 moves it).

- [ ] **Step 1:** Scaffold with the official `create-tauri-app` template for Svelte + TS (check `npm create tauri-app@latest -- --help` for the exact flags; do not guess). Move the files to the paths above and pin versions in `Cargo.lock` / `package-lock.json`.
- [ ] **Step 2: Spike test** `apps/desktop/src-tauri/tests/stage_paints.rs`, ignored by default (needs X). It starts the app with `RS_STAGE_SELFTEST=1`. In that mode the app pushes a moving colour-bar `RgbaFrame` at 60 Hz for 3 s, writes `stage-selftest.json` (`{"painted": n, "first_ms": t}`), then exits. The test asserts `painted >= 150` (≥ 50 fps over 3 s) and that the window has a webview child next to the drawing area: the selftest records `webview_visible: true` from a JS `ready` event.
- [ ] **Step 3:** Implement the Linux stage. Pack a `gtk::DrawingArea` into `WebviewWindow::default_vbox()` above the webview, and size the webview with `set_size`/expand so both are visible. Paint in the `draw` signal: take the slot's latest frame, wrap it in a cairo `ImageSurface` (ARGB32, BGRA order), scale it to the widget keeping the aspect ratio, and fill the bars with black. Wake the widget from a `glib` timeout at the frame rate. Never block the GTK main thread on decoding.
- [ ] **Step 4:** Run `xvfb-run -a cargo test -p rs-app --test stage_paints -- --ignored`. Expected: PASS. Also take an `import -window root` (ImageMagick) or `xwd` screenshot and check that its centre pixel is not black.
- [ ] **Step 5:** Write ADR-0005 with the measured fps, and the fallback if the embedded area cannot work. The fallback is a separate native stage window (a `tauri::Window` with no webview, painted the same way). Commit.

Expected decision: embedded GTK drawing area on Linux. Plan 3 adds Windows (a child HWND) and macOS (an NSView) behind the same `Stage` interface. If Step 4 fails after systematic debugging, switch to the fallback and record a ruling.

### Task 1: Display transform (rotation, non-square pixels)

**Files:**
- Create: `crates/rs-media/src/display.rs`, `crates/rs-media/tests/display.rs`
- Modify: `crates/rs-media/src/lib.rs`, `crates/rs-media/src/probe.rs` (StreamInfo gains `rotation: u16`, `sar: (u32, u32)`), `crates/rs-export/src/video.rs` (VideoCursor outputs display-oriented frames), `crates/rs-testkit/src/fixtures.rs` (fixtures with rotation and SAR)

**Interfaces:**
- Produces: `rs_media::display::DisplayTransform { rotation: u16 /* 0|90|180|270, clockwise */, sar: (u32, u32) }`, `DisplayTransform::from_stream(&ff::format::stream::Stream) -> DisplayTransform`, `fn display_size(&self, w: u32, h: u32) -> (u32, u32)` (SAR applied to the width, then rotation; even sizes; never larger than the coded pixel count in either axis after the SAR — width-stretching SAR > 1 reduces height instead of upscaling), `fn apply(&self, src: &ff::frame::Video, out_w: u32, out_h: u32) -> Result<ff::frame::Video>` (YUV420P out).

- [ ] **Step 1: Failing tests** in `crates/rs-media/tests/display.rs`:
  - `rotation_90_fixture`: a 320×180 barcode fixture with a display-matrix rotation of 90° gives `display_size == (180, 320)`. After `apply`, the barcode reads correctly from the rotated frame (testkit `barcode::read` on the rotated picture).
  - `sar_2_1_fixture`: a 320×180 fixture with SAR 2:1 gives `display_size == (320, 90)`. That is "never upscale": the height is halved rather than the width doubled.
  - `plain_fixture_unchanged`: rotation 0, SAR 1:1, `apply` is the identity (byte-equal planes).
  - In `crates/rs-export/tests/source_quirks.rs`, `rotated_source_exports_upright`: export_reaction/combined of the 90° fixture produces 180×320 output, with the source barcode readable.
- [ ] **Step 2:** Run `cargo test -p rs-media --test display` and `cargo test -p rs-export --test source_quirks`. Expected: FAIL to compile (no `display` module).
- [ ] **Step 3:** Implement. Read the rotation from the stream's display-matrix side data (`AV_PKT_DATA_DISPLAYMATRIX` in codecpar coded side data, through `ff::ffi`; angle from `av_display_rotation_get`, rounded to a multiple of 90; others become 0 with a warning). Read SAR from `codecpar.sample_aspect_ratio`, falling back to the stream SAR. Do the rotation with swscale plus manual plane transposition for 90/270 (no filter graph needed). Testkit fixtures set the display matrix with `av_display_rotation_set` on the output stream's coded side data.
- [ ] **Step 4:** Run the same commands. Expected: PASS, and the whole workspace stays green.
- [ ] **Step 5:** Commit. Note in the ledger that the Plan 1 deferred finding is closed.

### Task 2: Playback engine `rs-player`

**Files:**
- Create: `crates/rs-player/{Cargo.toml,src/lib.rs,src/clock.rs,src/decode.rs,src/output.rs,src/slot.rs,src/subs.rs}`, `crates/rs-player/tests/player.rs`

**Interfaces:**
- Consumes: `MediaSource`, `probe`, `AudioReader`/`Tempo` (rs-media), `DisplayTransform` (Task 1), `rs_session::journal::Event`, `rs_session::clock::Clock`.
- Produces:
  - `Player::open(src: &MediaSource, out: Box<dyn AudioOutput>, opts: PlayerOptions) -> Result<Player>`
  - `PlayerOptions { video_size: Option<(u32, u32)> /* max size of frames put in the slot */, audio_track: Option<usize>, subtitle_track: Option<usize> }`
  - Methods: `play()`, `pause()`, `seek(to: Ns)`, `set_rate(r: f64)` (0.25–4.0), `step(frames: i32)` (pauses first), `set_volume(v: f32)` (0–2), `select_audio(idx: Option<usize>)`, `select_subtitle(idx: Option<usize>)`, `position() -> Ns`, `state() -> PlayerState { playing, rate, position, duration, ended }`, `slot() -> Arc<FrameSlot>`, `subtitle_text() -> Option<String>`, `set_listener(f: Box<dyn FnMut(PlayerEvent) + Send>)`, `media() -> &MediaInfo`
  - `PlayerEvent { at: Ns /* listener clock */, ev: rs_session::journal::Event }`: emitted for Play/Pause/Seek/Rate with the source position actually reached.
  - `trait AudioOutput: Send { fn rate(&self) -> u32; fn channels(&self) -> u16; fn write(&mut self, interleaved_f32: &[f32]) -> Result<()>; fn played(&self) -> u64 /* frames actually played */; fn clear(&mut self); }`
  - `CpalOutput::open_default() -> Result<CpalOutput>`, plus `NullOutput::new(rate, channels, clock: Arc<dyn Clock>)` (consumes in real time on the given clock; used by tests and headless recording).
  - `FrameSlot`, `RgbaFrame` (moved from the Task 0 spike).

- [ ] **Step 1: Failing tests** in `crates/rs-player/tests/player.rs`, all with `NullOutput` on a `VirtualClock` advanced in 10 ms steps by the test (deterministic). The fixture is testkit's 30 fps barcode video with a 1 kHz tone, 10 s long.
  - `plays_in_sync`: after play and 3.000 s of clock, the slot's frame barcode = frame 90 ± 1, and `position()` is within 40 ms of 3.0 s.
  - `pause_freezes`: pausing at 2 s, then 1 s more of clock: the position and slot frame don't change and the audio output receives no samples.
  - `seek_accuracy`: `seek(7.5 s)` while paused leads to slot frame 225 ± 1, with the state still paused. The listener gets exactly one `Seek{from, to≈7.5 s}` and no Play.
  - `seek_near_end_paused` (Review Focus 1): a seek to duration − 0.1 s while paused shows frame 297 ± 1 and doesn't play; playing then reaches `ended` after ≈ 0.1 s.
  - `rate_2x`: at rate 2.0, 2 s of clock moves the position 4 s ± 40 ms; the listener got `Rate{2.0}`.
  - `step_frames`: `step(+5)` from frame 30 gives 35; `step(-5)` gives 30.
  - `no_audio_source` (Review Focus 4): a video-only fixture plays on the clock alone; `plays_in_sync` assertions hold.
  - `audio_track_switch`: with a 2-audio-track fixture (tone 440 Hz track 0, 880 Hz track 1), `select_audio(Some(1))` makes the output tone 880 Hz within 100 ms.
  - `source_subtitles`: an MKV fixture with an SRT stream ("hello" 1–2 s) gives `subtitle_text() == Some("hello")` at 1.5 s and `None` at 2.5 s after `select_subtitle(Some(i))`.
  - `rapid_commands` (Review Focus 5): 50 random play/pause/seek calls within 1 s of clock: no panic or deadlock, listener events in nondecreasing `at`, and the final state matches the last command.
  - `bounded_memory`: playing a 10-minute fixture at rate 4 keeps the decoded-frame queue ≤ 8 frames and audio buffering ≤ 1 s (checked through `Player::debug_stats()`).
- [ ] **Step 2:** Run `cargo test -p rs-player`. Expected: FAIL (crate missing).
- [ ] **Step 3:** Implement. One demux/decode thread feeds bounded queues (video ≤ 8 frames, audio ≤ 1 s). The audio thread pulls samples, applies `Tempo` for rate ≠ 1 (pitch kept) and volume, and writes to `AudioOutput`. The **master clock** = `played()` frames / rate mapped to source position (audio present), otherwise the injected `Clock`. The video presenter thread puts the last frame with pts ≤ clock into the slot, after `DisplayTransform` and scaling to `video_size`. Seeks flush the queues and decode forward to the exact target frame. Commands go through a channel, and the listener gets events after the state change took effect, with the reached position.
- [ ] **Step 4:** Run `cargo test -p rs-player`. Expected: PASS. Then run the workspace gates (test, clippy, fmt).
- [ ] **Step 5:** Commit.

### Task 3: Real capture `rs-capture`

**Files:**
- Create: `crates/rs-capture/{Cargo.toml,src/lib.rs,src/camera.rs,src/mic.rs,src/devices.rs,src/timing.rs}`, `crates/rs-capture/tests/{camera.rs,mic.rs}`, `crates/rs-capture/tests/alsa/asound-test.conf`
- Modify: workspace `Cargo.toml` (ffmpeg-next gains feature `device`; add `cpal`)

**Interfaces:**
- Consumes: `VideoCapture`, `AudioCapture`, `CapturedFrame`, `CapturedAudio`, `VideoFormat`, `AudioFormat`, `Clock` (rs-session).
- Produces:
  - `list_cameras() -> Result<Vec<CameraInfo { id: String, name: String, formats: Vec<VideoFormat> }>>` (v4l2 on Linux).
  - `list_mics() -> Result<Vec<MicInfo { id: String, name: String, default: bool, rates: Vec<u32>, channels: Vec<u16> }>>`.
  - `CameraCapture::open(spec: &CameraSpec, clock: Arc<dyn Clock>) -> Result<CameraCapture>` (impl `VideoCapture`). Here `CameraSpec { backend: CameraBackend::{V4l2 { device: String }, TestPattern /* lavfi testsrc2 */}, want: VideoFormat }`.
  - `CameraCapture::preview(&self) -> Arc<rs_player::FrameSlot>` (latest frame, RGBA, best effort).
  - `MicCapture::open(spec: &MicSpec, clock: Arc<dyn Clock>) -> Result<MicCapture>` (impl `AudioCapture`), with `MicSpec { device: Option<String>, want: AudioFormat, gain_db: f32 }`.
  - `MicCapture::meter(&self) -> Arc<Meter>`, where `Meter { fn peak_db(&self) -> f32; fn rms_db(&self) -> f32 }`.
  - `fn drift_ppm(&self) -> f64` on both, comparing samples or frames to the session clock.
  - `timing::Mapper`: maps a device timestamp (µs, any epoch) to the session clock using the first-sample offset. It re-anchors when |drift| > 20 ms and reports `drift_ppm`.

- [ ] **Step 1: Failing tests:**
  - `camera.rs::test_pattern_delivers_frames`: `TestPattern` at 640×360 at 30 fps for 2 s of real time gives 60 ± 3 frames. Timestamps are strictly increasing on the session clock, the spacing averages 33.3 ms ± 2, and every frame is YUV420P 640×360.
  - `camera.rs::v4l2_missing_device_errors`: `V4l2{device:"/dev/video99"}` returns `Error::Unsupported` or `Error::Io`, never a panic or hang (timeout 5 s).
  - `camera.rs::lists_cameras_without_devices`: `list_cameras()` returns `Ok(vec![])` in the lab.
  - `camera.rs::preview_never_blocks_capture`: with nobody reading the preview slot, capture keeps 30 fps.
  - `mic.rs::alsa_file_device_records_tone`: run with `ALSA_CONFIG_PATH` set to the test config. It keeps the system `alsa.conf` and adds a `pcm.rs_test` of type `file` (null slave, `infile` = a raw 48 kHz s16 1 kHz tone made by the test). `MicCapture` on `rs_test` for 2 s returns ≥ 1.9 s of samples with a 1 kHz tone (testkit `tone_amplitude` > 0.1), and timestamps are continuous (gaps < 25 ms).
  - `mic.rs::gain_applies`: gain +6 dB doubles the amplitude (± 5 %), with clipping counted, not wrapped.
  - `mic.rs::meter_reports_level`: `peak_db` within 1 dB of the tone level.
  - `mic.rs::mapper_drift`: unit test of `Mapper` with a device clock 1000 ppm fast. The reported drift is 1000 ± 50 ppm and the mapped timestamps stay within 20 ms of the session clock over 60 s of simulated time.
- [ ] **Step 2:** Run `cargo test -p rs-capture`. Expected: FAIL (crate missing).
- [ ] **Step 3:** Implement the camera with `libavdevice`: format `video4linux2` (options `video_size`, `framerate`, `input_format` mjpeg/yuyv422 as listed), or `lavfi` with `testsrc2=size=WxH:rate=N` for TestPattern. Decode MJPEG if needed and swscale to YUV420P. Map packet pts (µs) through `Mapper`. A reader thread pushes into a 4-frame queue; when it is full the oldest frame is dropped and counted (`dropped()`). The mic uses `cpal`: input stream at the wanted rate/channels (fallback to the device default plus `swr` resampling to the wanted format). The callback copies into a lock-free ring (≥ 2 s). Timestamps come from `StreamInstant` mapped through `Mapper`, and `next_chunk` returns s16 interleaved frames. If `ALSA_CONFIG_PATH` is not honoured by the ALSA library in use, rule on the alternative (an `~/.asoundrc` in a temp `HOME`) and record it.
- [ ] **Step 4:** Run `cargo test -p rs-capture`. Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 4: Live recording session

**Files:**
- Create: `crates/rs-session/src/live.rs`, `crates/rs-session/src/recover.rs`, `crates/rs-session/tests/live.rs`
- Modify: `crates/rs-session/src/record.rs` (writer functions `pub(crate)` and reused; `record()` for simulated scripts stays and gains no new behaviour), `crates/rs-session/src/lib.rs`

**Interfaces:**
- Consumes: Task 3 captures through the traits, and `PlayerEvent` (Task 2) mapped to `Event` by the caller.
- Produces:
  - `LiveSession::start(dir: &Path, source: &MediaSource, camera: Box<dyn VideoCapture>, mic: Box<dyn AudioCapture>, clock: Arc<dyn Clock>, opts: LiveOptions) -> Result<LiveSession>`
  - `LiveOptions { min_free_bytes: u64 /* default 500 MiB */, free_space: Box<dyn Fn(&Path) -> Result<u64> + Send> /* default statvfs */ }`
  - Methods: `event(ev: Event) -> Result<()>` (timestamped with the session clock), `pause()`, `resume()`, `stop() -> Result<SessionDir>`, `cancel() -> Result<()>` (deletes the session dir), `status() -> LiveStatus`
  - `LiveStatus { state: Recording|Paused|Stopped|Failed(String), elapsed: Ns, camera_frames: u64, dropped_frames: u64, mic_peak_db: f32, free_bytes: u64, camera_ok: bool, mic_ok: bool }`
  - `recover(dir: &Path) -> Result<SessionDir>`: for a session dir with a journal and captures but no `session.json` or no `Stop`. It appends `Stop` at the last capture time, writes `session.json` from the files' first timestamps, and returns a session that `reconstruct` and the exports accept.
  - "Restart" is `cancel()` followed by a new `start()`. The UI does that; no extra API.

- [ ] **Step 1: Failing tests** in `crates/rs-session/tests/live.rs` (real `MonotonicClock`; `SimCamera`/`SimMic` wrapped in a real-time pacing adapter `Paced<T>` in the test file):
  - `live_records_and_exports`: 4 s live session with events Play@0.5, Pause@1.5, Seek@2.0, Play@2.2. Then `stop()`. `reconstruct` gives the matching segments, and `export_combined` succeeds with 3 audio tracks (ffprobe).
  - `pause_resume_gap`: a session pause of 1 s doesn't appear in the output timeline, and the camera file has a 1 s timestamp gap.
  - `camera_failure_finalises` (Review Focus 2): the camera returns `Err` at 2 s. `status().state` becomes `Failed("camera…")`, the mic keeps recording until `stop()`, `camera.mkv` is readable to 2 s ± 0.1, and the journal ends with `Stop`.
  - `low_disk_stops` (Review Focus 3): an injected free-space probe returns 400 MiB after 1.5 s. The session stops by itself within 1 s, with state `Failed("disk…")`, and the files stay valid.
  - `rapid_events_ordered` (Review Focus 5): 50 `event()` calls from 2 threads give a journal readable by `read_journal`, nondecreasing.
  - `recover_after_kill`: a child process (`std::process::Command` on a test helper bin `live-child`) records for 2 s and gets SIGKILL. `recover()` then gives a session that `export_reaction` turns into a valid MP4 of ≥ 1.5 s.
  - `cancel_removes_dir`.
- [ ] **Step 2:** Run `cargo test -p rs-session --test live`. Expected: FAIL (no `live` module).
- [ ] **Step 3:** Implement on top of the existing writer threads (bounded channels 8/32). A supervisor thread polls the captures' health and free space every 250 ms. The journal sits behind a `Mutex<JournalWriter>`, with the time taken under the lock so order and time agree.
- [ ] **Step 4:** Run `cargo test -p rs-session`. Expected: PASS, with Plan 1 tests unchanged.
- [ ] **Step 5:** Commit.

### Task 5: CLI — `devices list`, live recording, `benchmark`

**Files:**
- Modify: `crates/rs-cli/src/main.rs`, `crates/rs-cli/src/cmd/{mod.rs,project.rs,diag.rs}`, `crates/rs-cli/tests/cli.rs`, `docs/cli.md` (also fix the Plan 1 deferred doc error about `render` updating the index)

**Interfaces:**
- `reactionstudio devices list [--json]` → `{"cameras":[CameraInfo], "mics":[MicInfo]}`.
- `reactionstudio session record <project> --live --duration <s> [--camera <id>|--camera test] [--mic <id>|--mic default] [--script <events.json>]`. Headless: the player runs with `NullOutput` on the session clock and a null slot. Script events (same format as Plan 1 `Script`) are fed to the player at their times; without a script it simply plays. This is the entry point for the linux-laptop hardware test.
- `reactionstudio benchmark render [--minutes 2]` → the Plan 1 bench logic moved into the CLI. Output is JSON `{realtime_factor, peak_rss_mib, ...}`.

- [ ] **Step 1: Failing tests** in `crates/rs-cli/tests/cli.rs`: `devices_list_json` (valid JSON, arrays present); `live_record_test_devices` (`--live --duration 3 --camera test --mic rs_test` with the ALSA test config, followed by `render`: both MP4s exist and combined has 3 audio tracks); `benchmark_small` (`--minutes 0.1` prints JSON with `realtime_factor > 0`).
- [ ] **Step 2:** Run `cargo test -p rs-cli`. Expected: FAIL.
- [ ] **Step 3:** Implement. Ctrl-C stops a live recording cleanly (stop, not cancel).
- [ ] **Step 4:** Run `cargo test -p rs-cli`. Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 6: App backend — commands, events, stage composition

**Files:**
- Create: `apps/desktop/src-tauri/src/{lib.rs,state.rs,commands/{project.rs,player.rs,record.rs,export.rs,devices.rs,settings.rs},jobs.rs,stage/mod.rs}`, `apps/desktop/src-tauri/capabilities/main.json`, `apps/desktop/src-tauri/tests/commands.rs`
- Modify: `apps/desktop/src-tauri/tauri.conf.json` (CSP, no remote URLs, bundle targets deb + AppImage)

**Interfaces (Tauri commands; all return `Result<T, ApiError { code: "invalid"|"io"|"processing"|"cancelled"|"busy", message }>`):**
- Project: `project_list`, `project_create { source_path, name }`, `project_open { path }`, `project_settings_set { export: ExportSettings }`.
- Media: `media_inspect { path }` → `MediaInfo`.
- Player: `player_open { project }`, `player_cmd { cmd: Play|Pause|Seek{to_ms}|Rate{r}|Step{n}|Volume{v}|Audio{idx}|Subtitle{idx} }`.
- Devices: `devices_list`, `preview_start { camera, mic }`, `preview_stop`.
- Recording: `record_start { camera, mic, mirror }`, `record_pause`, `record_resume`, `record_stop` → session id, `record_cancel`. While recording, every player event is also passed to `LiveSession::event`.
- Jobs: `export_start { kind: Reaction|Combined|AudioTracks|Subtitles{format}, session, out_dir }` → job id, `transcribe_start { session, model, language }` → job id, `job_cancel { id }`.
- Settings: `settings_get` / `settings_set` (theme, language, models dir, simple/advanced mode), stored atomically in the app config dir.
- Events (Rust → UI, JSON, ≤ 10 Hz): `player://state` (`PlayerState` + subtitle text), `record://status` (`LiveStatus`), `job://progress {id, fraction, stage}`, `job://done {id, outputs}`, `job://failed {id, error}`.
- Stage: composes source and preview in Rust. While previewing or recording, the camera preview is drawn as PiP in the current layout over the player frame (Rust, reusing `rs_export::layout::pip_rect`), with mirroring applied to the preview only (recordings stay unmirrored; mirroring is a stored export setting).

- [ ] **Step 1: Failing tests** in `apps/desktop/src-tauri/tests/commands.rs`, calling the command functions directly (they take `&AppState`, not Tauri types, so they test without a window). Cases: create/open project; player_open + Seek updates state; record_start with test camera and `rs_test` mic, then events, record_stop leading to a session in the project; export_start Combined finishing with `job://done` and 3 audio tracks; job_cancel stopping an export with "cancelled"; `project_create` on a missing file giving `ApiError{code:"invalid"}`; `capabilities_are_minimal` (parse `capabilities/main.json`: no `shell:*`, no `fs:*` broader than dialog-chosen paths, no `http:*`).
- [ ] **Step 2:** Run `cargo test -p rs-app --test commands`. Expected: FAIL.
- [ ] **Step 3:** Implement. Commands are thin wrappers over `AppState` methods. Long work runs on a job thread pool (max 2 concurrent; the rest queued), each job with a `CancelToken`.
- [ ] **Step 4:** Run `cargo test -p rs-app`. Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 7: UI (Svelte 5 + TS)

**Files:**
- Create: `apps/desktop/ui/src/{App.svelte,lib/api.ts,lib/i18n.ts,lib/shortcuts.ts,lib/stores.ts}`, `apps/desktop/ui/src/views/{Projects.svelte,Studio.svelte,Export.svelte,Settings.svelte}`, `apps/desktop/ui/src/components/{Transport.svelte,RecordPanel.svelte,DevicePicker.svelte,PipEditor.svelte,JobQueue.svelte,Meter.svelte,ErrorBanner.svelte}`, `apps/desktop/ui/src/locales/{en,es,ca,fr}.json`, `apps/desktop/ui/tests/unit/*.test.ts` (Vitest), `apps/desktop/ui/tests/e2e/*.spec.ts` (Playwright against `vite preview` with `@tauri-apps/api/mocks`)

**Screens and behaviour:**
- **Projects:** list, create from a dropped or chosen file (Tauri dialog), open.
- **Studio:** the stage area is the native drawing area; the webview holds the controls below it.
  - Transport: play/pause, seek bar, time, speed menu (0.25–2×), volume, audio track and subtitle menus, ±1 frame buttons, fullscreen (window fullscreen).
  - RecordPanel: camera and mic pickers, mirror toggle, gain slider, level meter, REC indicator with elapsed time, dropped frames, free disk, and start / pause / resume / stop / cancel / restart.
  - Simple mode hides gain, frame step and track menus.
- **PiP editor:** corner buttons, size slider (5–100 % via `width_frac`), margin and opacity, plus drag-to-position on a scaled schematic (writes `PipPos::Custom`). Layout choices: PiP, reaction-only, original-only. Side-by-side is shown disabled with the tooltip "coming in Plan 3", since the export does not implement it yet.
- **Export wizard:** pick the session, outputs (reaction, combined, audio tracks, SRT/VTT), quality preset, max height and subtitles on/off; then the job queue with progress and cancel.
- **Settings:** theme (dark / light / system), language (en / es / ca / fr), simple or advanced mode, models folder, model download consent.
- Errors appear in an `ErrorBanner` with an action, e.g. "Camera disconnected — choose another camera". The raw error stays in a details fold.
- Keyboard: Space play/pause, ←/→ 5 s, `,`/`.` frame step, R record/stop, P session pause, F fullscreen. All controls are reachable by Tab, and every control has an accessible name.

- [ ] **Step 1: Failing tests:**
  - Vitest: `i18n.test.ts` checks that all four locales have the same key set and no empty values; `shortcuts.test.ts` checks the key-to-command mapping; `api.test.ts` maps `ApiError` codes to messages.
  - Playwright with mocked IPC:
    - `record-flow.spec.ts`: start shows REC with elapsed time ticking from mocked `record://status`; stop hides REC.
    - `camera-lost.spec.ts`: a mocked `Failed("camera disconnected")` shows the banner with the action.
    - `export-flow.spec.ts`: the progress bar follows `job://progress`; cancel calls `job_cancel`.
    - `a11y.spec.ts`: an axe-core scan of each view has no serious or critical violations.
    - `locale.spec.ts`: switching to `ca` changes the visible labels.
- [ ] **Step 2:** Run `npm test` and `npx playwright test` (in `apps/desktop/ui`). Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same commands. Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 8: End-to-end app test on Linux (Xvfb)

**Files:**
- Create: `apps/desktop/e2e/{wdio.conf.ts,specs/full-session.spec.ts}` (WebdriverIO + tauri-driver, as in the official Tauri WebDriver guide; check the guide for package names and config before writing), `apps/desktop/e2e/README.md`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (env `RS_TEST_DEVICES=1` adds the `test` camera and lets the mic list include `rs_test`; this is never enabled in release builds unless the env var is set, and it adds devices but never replaces real ones)

- [ ] **Step 1: Failing test** `full-session.spec.ts`. It launches the built app under Xvfb with `RS_TEST_DEVICES=1` and the ALSA test config, then goes through the UI:
  - creates a project from a 20 s barcode + tone fixture;
  - opens the Studio, picks the test camera and mic, starts recording;
  - plays 3 s, pauses 2 s, seeks back to 1 s, sets speed 2×, plays 3 s, then stops;
  - exports Combined.
  It then asserts:
  - the job finishes and `combined.mp4` has 3 audio tracks with track 3 default (ffprobe);
  - the stage was painted with source content: a screenshot crop of the stage area is not uniform;
  - the journal has the Play/Pause/Seek/Rate entries in order;
  - **sync:** at 3 points in `combined.mp4`, the source barcode matches the frame expected from the journal ± 1 frame, and the camera's testsrc2 frame timestamps line up with the session clock within 40 ms. Use the `Paced` SimCamera barcode backend if testsrc2 carries no readable time: rule and record.
- [ ] **Step 2:** Run `xvfb-run -a npx wdio run e2e/wdio.conf.ts` after `npx tauri build --debug --no-bundle`. Expected: FAIL (spec written before the hooks exist).
- [ ] **Step 3:** Fix whatever the run exposes, through systematic debugging (no retries to hide flakiness).
- [ ] **Step 4:** Run it 3 times in a row. Expected: 3 PASS.
- [ ] **Step 5:** Commit.

### Task 9: Packaging, hardware test kit, docs

**Files:**
- Create: `docs/testing/hardware-test-linux.md` (step-by-step checklist: install the .deb, `reactionstudio devices list`, a 60 s CLI live recording, a 10-minute UI session with pauses, seeks and a 2× section, export, sync check, then the report template), `scripts/hw-test-linux.sh` (non-destructive: runs the CLI checks and writes a report folder with JSON outputs and ffprobe results; never deletes anything outside its own output folder), `docs/adr/0006-capture-backends.md` (libavdevice camera, cpal mic: why, and what Windows and macOS use in Plan 3)
- Modify: `PLATFORM_SUPPORT.md`, `docs/plan/STATUS.md`, `README.md` (build-and-run section for the Linux app)

- [ ] **Step 1:** Run `npx tauri build` in the lab. Expected: `.deb` and `.AppImage` exist. Record their sizes and SHA-256.
- [ ] **Step 2:** Run `scripts/hw-test-linux.sh` in the lab with `--test-devices`. Expected: report folder with all checks PASS. This checks the script itself, not hardware.
- [ ] **Step 3:** Commit and push the docs and scripts. Do not copy builds to the laptops: the linux-laptop run needs the owner's go-ahead (CLAUDE.md, laptops are test-only).

## After the last task

- Full gates: `cargo test --workspace`, clippy `-D warnings`, `cargo fmt --check`, `cargo deny check`, `npm test`, Playwright, and the e2e spec. Each is run and its output read.
- Final whole-branch review by a fresh reviewer, then one fix pass, then open a PR to `main`.
- Then stop once and ask the owner two things together: may the PR be merged (merging needs their word each time), and may the linux-laptop hardware test go ahead.
