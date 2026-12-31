# Implementation status

Last updated: 2026-12-20 (Plan 5, spec §9 audio processing, on branch `plan5-audio-processing`; Plans 1–4e merged to `main`)

| Area | Status |
|---|---|
| Phase 0: environment inspection | PASS (host, lab, both laptops checked; see EXECUTION_PLAN.md, REMOTE_TEST_ACCESS.md) |
| Phase 0: toolchain (lab) | PASS: Rust 1.100.1, GPL FFmpeg 9.1 + x264 at a pinned commit, `--enable-gpl`, no non-free |
| Phase 0: multi-track MP4 spike | PASS (simulated): 3 AAC tracks, titles, `default` on track 3 only, verified with ffprobe |
| Phase 0: A/V sync spike | PASS (simulated): worst measured offset 16.7 ms (60 s scripted session), 2.5 ms (29.97 fps / 44.1 kHz source) |
| Phase 0: real camera/mic capture | NOT EXECUTED: simulated capture only; real devices need the laptop test session (Plan 2) |
| Plan 1, Tasks 0–8 (core, media, session, timeline, recorder, audio DSP, 3 tracks, export) | PASS in the lab |
| Plan 1, Task 9 (local transcription, whisper `base`) | PASS in the lab (espeak-ng speech; see fragility note) |
| Plan 1, Task 10 (subtitles: cues, SRT/VTT, output-time mapping) | PASS in the lab |
| Plan 1, Task 11 (project format, atomic saves, validation, SQLite index) | PASS in the lab |
| Plan 1, Task 12 (`reactionstudio` CLI, subtitle tracks in exports) | PASS in the lab |
| Plan 1, Task 13 (benchmark, deny/advisories, final review) | PASS: benchmark recorded, `cargo deny check` all ok, review findings fixed (see below) |
| Plan 2, Tasks 1–4 (app shell, native video stage, player engine, live capture) | PASS in the lab |
| Plan 2, Task 5 (CLI: `devices list`, `session record --live`, `benchmark render`) | PASS in the lab (test camera, virtual microphone) |
| Plan 2, Task 6 (app back end: commands, jobs, events) | PASS in the lab |
| Plan 2, Task 7 (UI: views, i18n en/es/ca/fr, accessibility) | PASS in the lab: Vitest 34/34, Playwright 8/8 on 3 runs |
| Plan 2, Task 8 (WebDriver end-to-end, real app under Xvfb) | PASS in the lab: 3 of 3 runs; sync camera error ≤ 20.8 ms, source within 1 frame |
| Plan 2, Task 9 (packages, hardware test kit) | PASS in the lab: `.deb` and `.AppImage` built and checked; `hw-test-linux.sh --test-devices` against the installed `.deb`: 8 PASS, 2 NOT EXECUTED (ffprobe not installed in the lab; A/V sync is a manual step) |
| Plan 2 final review fix pass (C1, I1–I9) | PASS in the lab at `156f5b3`: workspace 146/146, clippy ×2, deny, fmt, svelte-check 0, vitest 34/34, Playwright 12/12, WebDriver 3/3 (camera sync error ≤ 6.7 ms), packages rebuilt and checked |
| Linux hardware test (linux-laptop) | PARTIALLY VALIDATED 2026-12-16: CLI part (step 2) over SSH with the real camera and microphone, `.deb` unpacked (not installed: no sudo over SSH). At `a887ef6`: 8 PASS, 1 NOT EXECUTED (A/V sync), 1777 of ~1800 frames, 0 dropped. At `c920336` (mic xrun fix): 8 PASS, 1 NOT EXECUTED, 1807 of ~1800 frames, 0 dropped, camera/mic start -0.04 s / 0.03 s, reaction audio -21.5 dB mean. App session, edge cases, export UI, clap test: NOT EXECUTED (need someone at the laptop) |
| Plan 3, Task 0 (FFmpeg + x264 cross-built for Windows with llvm-mingw; Windows VM toolchain) | PASS in the lab (ADR-0007) |
| Plan 3, Tasks 1–4 (portable core, dshow camera + test mic, Win32 native stage, app back end) | PASS in the lab (Windows 11 x64 VM): workspace 162/0, clippy ×2 |
| Plan 3, Task 5 (NSIS per-user installer, portable ZIP, static VC runtime) | PASS in the lab: x64 and ARM64 package checks; x64 installed, run and uninstalled as a standard user (`test-install.ps1`, 7/7) |
| Plan 3, Task 6 (WebDriver end-to-end on Windows) | PASS in the lab: 3 of 3 runs as a standard user; camera timing error ≤ 19.9 ms |
| Plan 3, Task 7 (winarm-laptop hardware test kit) | PASS in the lab: `hw-test-windows.ps1 -TestDevices` from the x64 portable folder: 8 PASS, 2 NOT EXECUTED (ffprobe not installed; A/V sync is manual); stub test reports a failed capture as FAIL, exit 1 |
| Plan 3 final review fix pass (fresh reviewer; I1–I4) | PASS in the lab at `a887ef6`: mapped drives, `\\.\UNC` and `-o` network outputs refused; mapper acquisition window (no chunk stamped after it was seen); Windows replace waits out a sharing lock; stage layout after a window resize checked (did not reproduce). Each with a test that failed first, except the resize check (it passed on the old code). I5 (dshow buffer and ids) deferred to the hardware test |
| Plan 4, Task 1 (hardware encoders: probe NVENC/VAAPI/AMF/Media Foundation, use the first that works, fall back to x264 mid-export) | PASS in the lab, probe and fallback only: no GPU in the lab, so every hardware encoder probes as unusable and x264 is used; the fallback is tested by fault injection (Linux and Windows) |
| Plan 4, Task 2 (PiP shape, border, shadow, zoom and pan, presets; side-by-side and split exports) | PASS in the lab (Linux and Windows workspace, Playwright) |
| Plan 4, Task 3 (subtitle editor, style, ASS, language tag; edits survive re-transcription) | PASS in the lab (Linux and Windows workspace, Playwright) |
| Plan 4, Task 4 (project duplicate, archive, restore) | PASS in the lab (Linux and Windows workspace, Playwright); restore rejects unsafe paths and checks the source's sha256 |
| Plan 4, Task 5 (two-hour soak) | Linux PASS (2 h, lab LXC). Windows (2 h, lab VM, at `092ea25`): memory, sizes, render and sync PASS (camera −7.0 ms at three points), frames FAIL: 3 of 216011 dropped, all at 0.23 s after the start (the camera filled its 8-frame queue while the writer was still opening x264); fixed in `f30514c` (writer opened before the camera is read), RED→GREEN, and `86c5b5d` (one-second camera queue). At `86c5b5d`: one run FAIL on frames only (585 dropped in 13 stalls of 0.2–6.4 s mid-run, none at the start; the evidence points to the VM stalling: inferred); the rerun on the same VM PASS on all 7 checks (0 dropped, camera −19.2 ms; a VM-freeze watcher logged nothing). The soak found that the camera reader leaked every frame (~10 MiB/s, real cameras included by the shared code): fixed in `9ceeb4a`, RED→GREEN. `docs/benchmarks/soak-2026-12.md` |
| Plan 4, Task 6 (packages, hardware checklists, hw-test encoder check) | Linux PASS at `8c39f8d` (fmt at `4091987`) and again at `86c5b5d`; Windows PARTIALLY VALIDATED at `86c5b5d`: clippy, workspace 250/0, hw-test stub, release builds and all four packages PASS; the desktop-session checks (stage selftest, standard-user install test, WebDriver) BLOCKED, the lab VM lost its signed-in desktop at a reboot (re-enabling it is an owner step) |
| Plan 4b (owner's first hardware tests: adaptive voice detection for quiet mics, default mix −6 dB / ducking 18 dB, track order mix-original-commentary with language tags (ADR-0009), auto transcription after recording, Windows Controlled Folder Access explained, one export job per file, Esc leaves full screen, quiet-mic warning, app log file, styled PiP in the preview) | PASS in the lab, 11 tasks each RED→GREEN (Linux and Windows workspace, Playwright); details in the plan's ledger |
| Plan 4c (one window with a native menu bar File/Edit/View/Record/Jobs/Options/Help, start page, tabs, dialogs; audio mixer panel; ADR-0010) | PASS in the lab on Linux: menu 8/8, vitest 47/47, Playwright 61/61, WebDriver, stage selftest with the menu bar, screenshots checked by eye. Windows at `86c5b5d`: build, clippy and workspace PASS; the menu bar on Windows (stage selftest, WebDriver) BLOCKED (no desktop session in the lab VM). Not tested on hardware |
| Final review of Plans 4/4b/4c (fresh reviewer) | 0 Critical, 5 Important: I-1 archive of a changed source, I-2 hardware encoder errors at receive time, I-3 preview rebuilt PiP layers per frame, I-4 zoom shrank the PiP — each fixed RED→GREEN (`0645fa7`); I-5 (macOS menu: no app menu, no Copy/Paste items) deferred to Plan 5. 13 minor items deferred (listed in the PR) |
| Plan 4d, Task 1 (exported camera showed a repeated / skipped frame about once a second: camera times truncated to whole ms straddled the output frame boundary) | PASS in the lab: camera times smoothed onto the nominal rate within 2 ms (`VideoCursor::set_cadence`), RED→GREEN `cursor_jitter` 2/2; `live_record_barcode_camera` 10/10 on Linux and Windows |
| Plan 4d, Tasks 2–3 (Layout A: video between the menu bar and one slim control bar; panels in a drawer, closed by default, resizable, remembered; View → Panels, View → Video only (V); ADR-0010) | PASS in the lab: Playwright 67/67 (6 new Layout A tests RED first), vitest 47/47, svelte-check 0/0; stage self-test (stage grows past half when the page asks for a 120 px bar) RED→GREEN on Linux (3/3, needed a GTK size-allocate split) and Windows (3/3); WebDriver 3/3 on Linux and on Windows. Not tested on hardware |
| Plan 4d, Task 4 (lab Windows desktop session restored for UI checks) | PASS: autologon user `gpx-ui` (standard user); stage self-test, WebDriver 3/3 and `test-install.ps1` (7/7) run there again — the Plan 4/4c Windows BLOCKED items are now covered |
| Plan 4d, Task 5 (why `h264_mf` fails on winarm-laptop) | Cause found on winarm-laptop with `RS_FFMPEG_LOG=verbose` (new switch): the Qualcomm hardware MFT takes NV12/P010 input only and we fed yuv420p ("format negotiation failed (1/0)"). Fixed: Media Foundation gets NV12 (RED→GREEN, ADR-0008). VERIFIED on winarm-laptop over SSH at `8e75afa` (ARM64 portable, no install): the probe reports `h264_mf` usable, and `hw-test-windows.ps1 -TestDevices -Duration 10` exported with `encoder auto` = h264_mf, all checks PASS (test camera/mic; A/V sync NOT EXECUTED) |
| Plan 4d, found by the gates (pre-existing, review C1 code): a recording started while the video plays could open its export on the source's first frame for a moment (the player state was journaled after the first camera frame; Windows lab, 1 in 5 runs) | Fixed: the session journals the player state at its start, before any device is read (`LiveOptions::initial`), RED→GREEN |
| Final review of Plan 4d (fresh reviewer) | 0 Critical, 3 Important, each fixed RED→GREEN: I1 (my race fix read the player before the session started, so a playing source would be anchored late; now read after start and wound back to the start time), I3 (that change also held the player lock across the start; reverted with I1), I2 (Windows did not follow a DPI change; the tick now reads the window's DPI). 4 minor items deferred (short-window scrolling of the whole page, Video only strip without the quiet-mic warning, Linux double allocation, ResizeObserver rate). Gates after the fixes at `4de1598`: Linux all PASS (workspace 262/0, Playwright 67, WebDriver, stage self-test, packages, hw-test); Windows clippy ×2, workspace 259/0, packages, the C1 test 10/10 |
| Plan 4e (owner, 2026-12-19: no start page. The last project reopens at launch, else an empty dark video area with the greyed control bar; File › New… is a 3-step wizard (video and name, camera and microphone check, create); File › Open… a folder picker; File › Open Recent a native submenu of up to 8 projects; File › Manage projects… the list with duplicate / archive / restore; ADR-0010) | PASS in the lab, RED first (Rust menu and commands tests did not compile, vitest 1 failed, Playwright 10/10 new tests failed on the old code). Linux at `80a6047`: fmt, clippy ×2, deny, workspace 267/0, svelte-check 0/0, vitest 48/48, Playwright 80/80 (a11y 12/12 on 3 extra runs: two earlier set-up timeouts were host load), stage self-test, WebDriver (wizard path, camera −10.9 ms), packages, `.deb` install, hw-test 11 PASS. Screenshots checked by eye: empty window (real app), the 3 wizard steps, the native File › Open recent submenu with `clip_2024 & co` shown literally. Windows at `80a6047`: clippy ×2, workspace 264/0, hw-test stub, release builds, x64 and ARM64 packages PASS; desktop session (`gpx-ui`): `test-install.ps1` 7/7 PASS, stage self-test PASS 3/3 (an earlier batch had 1 timeout on a cold first start), empty window checked by eye; WebDriver PASS 3/3 after a reboot of the lab VM (camera −18.9, −9.6, −25.4 ms). Before the reboot the VM was degraded: 3 of 11 runs passed, the others failed at the first screen (page not drawn within 20 s) or later (Pause, REC stop), and the pre-4e `main` (28d68c5) failed the same way there (0 of 3; `#pname` not there after 30 s). Not tested on hardware |
| Final review of Plan 4e (fresh reviewer) | 0 Critical, 3 Important, each fixed with a test that failed first (5 failed at `52aa7bb`): I1 (a menu command given while the last project reopened at launch could be undone by it, and the empty window flashed: now commands wait for the launch and the window says nothing meanwhile), I2 (a device that did not start showed "starting…" forever with the error hidden under the dialog: now shown in the wizard), I3 (a create that failed closed the wizard: now back to the video step with the reason, except a blocked folder, whose fix is in the window). Minor fixed: M1 focus to each step's heading, M2 blank names in Open Recent, M3 a failed submenu removal no longer loses track of items, M6 Cancel keeps a preview that was on, M7 unused key. M4 (underscores in GTK menus) checked: muda 0.19.3 escapes them, and the screenshot shows them. Deferred: M5 (no automated test of the native submenu rebuild; covered by the screenshot), M8 (two recent projects with the same name look alike), sentence built from fragments in the empty view |
| Plan 5 (spec §9 audio processing, ADR-0011) | PASS in the lab, RED first for every task. Your voice is cleaned up at export in pure Rust (high-pass 80 Hz, echo cancellation with the played original as reference: GCC-PHAT delay search + partitioned-block NLMS, 200 ms; STFT noise reduction; optional EQ; automatic gain; compressor), on by default, each step can be turned off; `mic.mkv` is never changed. Clipping shown while recording and counted at export; echo and clipping notes in the export report; headphones advice when echo stays. The mixer's **Listen** renders 8 s of the latest session with the current settings and plays it (mix, voice only, original only). Linux at `7c3a974`: fmt, clippy ×2, deny, workspace 304/0, svelte-check 0/0, vitest 52/52, Playwright 90/90, stage self-test, WebDriver (camera +3.8 ms), `.deb` and AppImage built and checked, `.deb` install, hw-test 10 PASS (first run FAIL: no microphone, because the gate script did not start PulseAudio for root; rerun after starting it). Windows at `7c3a974`: clippy ×2, workspace 301/0 (a first run had 4 timing failures in `rs-session` live tests while the Linux gate loaded the same host; alone they passed 13/13 twice, and the full rerun passed), release builds, x64 and ARM64 packages; after a reboot, desktop session `gpx-ui`: stage self-test 3/3, `test-install.ps1` 7/7, WebDriver 3/3 (camera −11.0, −0.1, −8.8 ms). Echo, noise and level results come from simulated signals only (spec §20): not tested on hardware, no listening test on real speech |
| Final review of Plan 5 (fresh reviewer) | 0 Critical, 3 Important, each fixed with a test that failed first: I1 (overlapping Listens or Stop during a render left audio playing, and a Listen could start into a new recording: generation counter, stale replies ignored), I2 (echo the canceller could not remove, ERLE under 6 dB, gave no headphones advice), I3 (the delay search missed inverted-polarity echo). 6 minors deferred: Listen stays armed after its 8 s; ADR-0011 mentions a residual-echo suppressor that was not built and says "bit for bit" for voice off (it is within 1e-6); reaction.mp4 skips echo cancellation silently if the original cannot be read; two extra full-length WAV scratch files per export; test gaps (AEC partial-block flush, a real pre-Plan-5 project.json through project_open); one already resolved by I1 |
| Linux packages on Ubuntu 24.04 / Pop!_OS 24.04 (found on test-pc, 2026-12-29) | The `.deb` built at `7c3a974` installed on test-pc (Pop!_OS 24.04, libva 2.20, Radeon RX 7600 class) but `reactionstudio diagnostics` stopped with `undefined symbol: vaMapBuffer2`: FFmpeg had been compiled against the lab's libva 2.22. Fix at `c4ad7cc`: FFmpeg's VA-API is compiled against a pinned libva 2.20.0 (`scripts/build-libva.sh`, DRM only), `scripts/check-libva-symbols.sh` runs in the FFmpeg build and the packaging (RED on the old build: `vaGetDisplay vaMapBuffer2`), the `.deb` asks for libva2 and libva-drm2 ≥ 2.20. Lab (Linux): FFmpeg rebuilt, check PASS, `.deb` and AppImage built and checked, workspace 304/0. Not rerun: fmt, clippy, deny, Playwright, WebDriver, stage self-test, hw-test, all Windows gates (no Rust, UI or Windows file changed). test-pc with the new `.deb` (sha256 `8ba7302d…5b1c72`): PARTIALLY VALIDATED, installed, `diagnostics` exit 0 with `h264_vaapi` usable on `/dev/dri/renderD128` (the 10-frame probe), `devices list` saw the UVC camera (run with the first package), the app stayed up 15 s on the COSMIC desktop. Recording, export and the UI on test-pc: NOT EXECUTED. linux-laptop still has an older `.deb` |
| Transcription on older processors (found on test-pc, 2026-12-30) | On test-pc (Intel i7-3770: AVX, no AVX2 or FMA) `reactionstudio transcribe` stopped with signal 4, "invalid opcode", for `tiny`, `base` and `small`: the Whisper engine had been compiled with ggml's default `-march=native` on the lab's Ryzen 5900X. Fix: `.cargo/config.toml` `[env]` turns `GGML_NATIVE`, `AVX2`, `FMA` and `BMI2` off (baseline SSE4.2 + AVX + F16C); `scripts/check-whisper-cpu.sh` runs in the Linux packaging (RED on the old build: `GGML_NATIVE is 'ON'`, `-march=native`). Linux lab at `19649b0`: packages built, all three package checks PASS, workspace 304/0. Cost on 60 s of synthetic speech in the lab, native then baseline, two runs each: `tiny` 4.4–5.2 s / 4.6–6.2 s, `base` 7.0–8.0 s / 7.9–8.0 s, `small` 19.6–19.8 s / 21.9–22.8 s; same text. Windows is left as it was (`scripts/windows/env.ps1` keeps `GGML_NATIVE=ON` for x64, where MSVC adds no instruction-set flags; ARM64 already had it off): at `8033e1f` x64 `rs-transcribe` tests 7/0 with an unchanged CMake cache, at `7b62362` the ARM64 `rs-cli` release cross-build exit 0 with an unchanged cache (a first attempt that pinned ARM64 too failed with `-mcpu=native`). Not rerun: fmt, clippy, deny, Playwright, WebDriver, stage self-test, hw-test, Windows workspace tests and packages. test-pc with the new `.deb` (sha256 `eebe9b83…c23697`): PARTIALLY VALIDATED, the six catalogue models installed and verified, an 8 s recording (test-pattern camera, real microphone, silent room) transcribed with exit 0 by `tiny` (2.5 s), `base` (5.3 s) and `small` (47 s). Transcription of real speech on test-pc, and from the app: NOT EXECUTED |
| Model selection and installation (owner, 2026-12-30; design `docs/superpowers/specs/2026-12-30-model-selection-design.md`) | `reactionstudio models list / recommend / install / remove`, `transcribe --model auto`, and in Settings "Automatic", the recommended model, Measure and Install. Rule: the most accurate model that transcribes at least 2× faster than the recording plays and fits in memory, else `tiny`. The speed is measured on the engine with no audio file: one encoder pass (E) and the median of 48 decoder steps (D); time for 30 s = 2·E + 450·D (`crates/rs-transcribe/src/bench.rs`). A first formula (1·E + 100·D) predicted `tiny` three times too fast and was replaced after an instrumented run. **Calibration, lab (Ryzen 5900X, 4 vCPU, host under load, 61 s of espeak-ng speech, time inside Whisper per 30 s):** `tiny` E 0.50–0.66 s, D 1.7–2.6 ms, predicted 1.8 s, real 1.9–2.3 s; `base` E 1.02–1.12 s, D 3.5–4.7 ms, predicted 3.8 s, real 3.9–4.9 s; `small` E 3.37–3.56 s, D 11.4–14.0 ms, predicted 12.8 s, real 10.9–11.5 s (within 15 %). **Check on other hardware, test-pc (i7-3770, 8 threads, `.deb` at `dcbb038`, sha256 `8c19b575…18d7e4`), predicted speed then real speed of the whole `transcribe` command on a 66 s session with the same speech:** `tiny` 7.5× / 10.2×, `base` 3.8× / 4.9×, `small` 1.15× / 1.55×: the prediction is 23–26 % low for all three, the order is right, and the pick (`base`) is the model the real times give. On test-pc also PASS: `models list`, `models install --recommended --from <cache folder>` into an empty folder (installed `tiny`, measured, installed `base`, exit 0), a wrong file refused (exit 4, nothing installed), `models remove`, `transcribe --model auto` (used `base`, 183 words). Linux lab at `dcbb038`: fmt, clippy (also with fault-inject), deny, workspace 328/0, svelte-check, vitest 52, Playwright 95, WebDriver 1/1, packaging with its three checks, package install, hw-test with test devices: PASS. Stage self-test: FAIL once inside the gate run (the web UI was not ready in time; the lab disk was at 100 % and the host load above 9), PASS 2 of 2 when rerun after freeing space; cause not determined. Limits: speech only from espeak-ng (no human voice measured); speech in many short phrases costs more encoder passes than the formula assumes; the Settings buttons are tested with a mocked back end (Playwright), not clicked in the built app; nothing measured on Windows hardware. Windows lab at `dcbb038`: clippy (also with fault-inject), hw-test stub, release CLI, x64 and ARM64 installers and portable zips: PASS. Workspace tests: the full run stopped at `rs-session` `live` with 2 failures in recording-timing tests this change does not touch (`live_records_and_exports`, `pause_resume_gap`; 264 passed before it, the new `models` CLI tests among them); rerun twice the `live` tests were 13/0 both times, and the crates the stopped run had skipped (`rs-subtitles`, `rs-testkit`, `rs-transcribe` with the speed measurement on `tiny`) were 44/0 |
| Transcription language and speed, painted subtitles, idle processor use, text size (owner, 2026-12-30, after the first end-to-end test on test-pc) | **Language**: `auto` detected the language on the first phrase only and kept it; a Catalan recording opening with "1, 2, 3, proves" came out as Spanish with `base` and `small`. Now detected on speech from the whole recording (up to three 30 s windows); the commentary language can also be set up front (new-project wizard, Settings, used by automatic transcription). **Speed**: Whisper ran one thread per logical processor; with a busy core that collapsed (test-pc, i7-3770 4c/8t, the owner's 171 s recording, app open: `base` 384 s with 8 threads, 58 s with 4, 65 s with 3; `small` 204 s with 4). Now one thread per core, at most 8. The busy core was ours: the Linux and Windows stages repainted every 16 ms with nothing new to show (test-pc: the app's main thread at 100 % for hours); they now repaint when a frame arrived or the size changed. **Subtitles**: the export can paint them into the picture (`rs_export::burn`, fontdue + a system font found with fontdb; Export panel, `render --burn-subtitles on`), because test-pc's GStreamer players show green frames while a subtitle track is drawn over graphics-card decoding (reproduced with the untouched source video too: not our file). **Text size**: 75 % of the system size by default, Settings › Text size. | Lab, the owner's real recording (`mic.mkv`, not in the repo): `auto` gives `ca` with `tiny`, `base` and `small` (was `es`). Unit tests for the detection windows, the thread rule, the painter (layout, wrapping, blending, export with and without painting) and the settings; Playwright for the wizard, Settings, auto-transcription language, text size and the export choice. **Not done / limits**: the model recommendation still weighs speed only (for Catalan `base` is poor and `small` is needed; `small` runs at about real time on test-pc); its speed estimate was not re-calibrated with the new thread count; painted subtitles have no complex shaping or right-to-left text; shortening Whisper's window per span made `small` 3× faster on test-pc but repeated and invented phrases, so it is not used; human speech tested on one recording, one speaker. |
| Beta 1 checks on linux-laptop (2026-12-31, Ryzen 7 8c/16t, Pop!_OS 26.04, `.deb` built at `7d3b98f`) | Installed with apt; installed program identical to the package; `diagnostics` exit 0; Whisper uses 8 threads. On a copy of an existing project (about 345 s recording), language `auto`: `base` 16.3 s and detected **Spanish (wrong)**; `small` 36.8 s and detected Catalan. `models recommend` showed `base` 8.2× and `small` 2.8×: the figure is for continuous speech, this recording ran about 3× faster than that. App with the camera preview live: 65 % of one core in total (main thread 25.5 %, camera thread 20 %, timing thread 7.6 %); the main thread is no longer at 100 %. | **Not checked**: processor use with no preview running; painted subtitles, text size and the language picker seen by a person; clap test. test-pc was off the network and has the previous build. In a lab container limited to 4 of the host's processors the thread rule gave 2 threads: fixed in `703a3ec` (cores are counted among the processors the program may use; 3 threads there now). |
| Windows ARM64 | cross-built and package-checked in the lab; run only on winarm-laptop (CLI, see below) |
| Windows hardware test (winarm-laptop) | PARTIALLY VALIDATED 2026-12-16, first run of the ARM64 build anywhere: portable ZIP over SSH (non-admin), camera and mic open from the SSH session. At `a887ef6`: FAIL, the mic stopped at once on a cpal `Xrun` notice (WASAPI data discontinuity), mic.mkv 593 bytes; fixed in `c920336` (xruns counted, not fatal; RED→GREEN). At `c920336`: live recording FAIL only on frame count, 1055 of ~1800 (the camera delivers ~17.5 fps at 1280x720 with 30 requested; plain ffmpeg dshow gets the same 17-18 fps in both pixel formats, bright image, so inferred a device/driver limit), no warnings, mic 59.8 s; other 8 checks PASS, A/V sync NOT EXECUTED. Mic level -72.8 dB mean: silent room or SSH-session silence, not determined. App session, edge cases, clap test: NOT EXECUTED |
| macOS, mobile | NOT EXECUTED (Plan 5). Before the first macOS build: an app menu and the predefined Edit items (Copy, Paste, Undo) are needed, or Cmd+C/V stop working in text fields (review I-5) |
| Spec gaps still open | §9 real-time monitoring of the voice while recording (Listen renders a short excerpt instead, ADR-0011), H.265/AV1, live transcription: a later plan (Plan 4d became Layout A); floating toolbox: separate follow-up (owner, 2026-12-19) |

## Plan 2 packages (lab build, Debian 13, release)

| File | Bytes | SHA-256 |
|---|---|---|
| `ReactionStudio_0.1.0_amd64.deb` (package `reaction-studio`) | 24250994 | `247fc808e93350712b916a3986eb5b67db46beb34ae40f0d647a9dcad023abc3` |
| `ReactionStudio_0.1.0_amd64.AppImage` | 111114744 | `e2de9a26d96e676a6abd4d32ab9977bc467455f9f48069f4baf5dd98b50274f9` |

Built by `scripts/package-linux.sh` at `156f5b3` (after the final-review fixes); both carry our FFmpeg + x264 libraries in
`/usr/lib/reactionstudio` (checked: nothing resolves outside the package without `LD_LIBRARY_PATH`).
They are lab artefacts, not published. Simulated devices only: no real camera or microphone yet.

## Plan 3 packages (lab build, Windows 11 VM, release)

| File | Bytes | SHA-256 |
|---|---|---|
| `ReactionStudio_0.1.0_x64-setup.exe` | 16444901 | `c7318479ffe0c174c7e5778b2c1d0102d22c1bbda6550769b9be1d8b8982b7b2` |
| `ReactionStudio_0.1.0_x64-portable.zip` | 22400255 | `9c94c21ebc94087d4abd69f134f77ef00fa6ae2754777c70780c58ca7bb0c5f8` |
| `ReactionStudio_0.1.0_arm64-setup.exe` | 14499185 | `742be4780ee5ecb85f32c3a700d92f05bd1db0400643d9c6f5db935dc80d417b` |
| `ReactionStudio_0.1.0_arm64-portable.zip` | 20760275 | `dc184a3f0d19b20e50836e654d183f5c37077ae2686d4796d635bde4827b1150` |

Built by `scripts/package-windows.ps1` at `a887ef6` (after the final-review fixes). Each carries our FFmpeg + x264 DLLs and links the
Visual C++ runtime statically; the package check (`dumpbin`) found every binary of the right
architecture and every imported DLL either in the package or a Windows system DLL. Not code-signed:
SmartScreen asks once ("More info → Run anyway"). Lab artefacts, not published.

The Linux packages were rebuilt at the same commit: `ReactionStudio_0.1.0_amd64.deb` 24275204 bytes,
`865f9781b2d42d15ff4ce391e97011d6d2a20806cfde5d0c56d48496687db1e9`; `ReactionStudio_0.1.0_amd64.AppImage`
111139320 bytes, `1512df354e7925c3a2dab4221a62be52790793823a7ef5757958ac826bad843d`.

Final gates at `a887ef6`:
- Windows x64 VM: workspace 165/0, clippy ×2, stage selftest 3/3 (with the resize check), WebDriver
  3/3 as a standard user (camera timing error 6.4 / −16.0 / 1.8 ms), install test 7/7, `hw-test-windows.ps1
  -TestDevices` from the portable ZIP 8 PASS 2 NOT EXECUTED, both packages checked.
- Linux LXC: fmt, clippy ×2, deny, workspace 167/0 twice, svelte-check 0/0, vitest 34/34, Playwright
  12/12, WebDriver 3/3 (−5.7 / −6.2 / −28.9 ms), stage selftest 3/3, packages rebuilt, `hw-test-linux.sh
  --test-devices` 8 PASS 2 NOT EXECUTED.
- `cargo deny` runs on Linux only (not installed in the Windows VM); the dependency graph is the same
  workspace lockfile.

## Plan 4 packages (lab builds, release)

| File | Bytes | SHA-256 |
|---|---|---|
| `ReactionStudio_0.1.0_amd64.deb` (package `reaction-studio`) | 25604468 | `f42d04680429fe381673019249bb6033316de3bacd4df13ec854e4a2154d276e` |
| `ReactionStudio_0.1.0_amd64.AppImage` | 112073208 | `72167637482ee036d7bce0d2fa39cb469277851a993b03fb3e5a79f1b944656a` |
| `ReactionStudio_0.1.0_x64-setup.exe` | 17185712 | `fd85f5352cf57af7ca2f2cdc1d3b05d843a32e49d64abcaf119d780723ff0d7f` |
| `ReactionStudio_0.1.0_x64-portable.zip` | 23478602 | `8667e8045bec6d50726458d416ecdceff92fe381dbd132f207ea65d5e0988d42` |
| `ReactionStudio_0.1.0_arm64-setup.exe` | 15182609 | `8795c537eb9c74e91563a76fc2bd90ef6cbcb1e1d19508ff4a5ad66243405305` |
| `ReactionStudio_0.1.0_arm64-portable.zip` | 21823479 | `dc66d06b448617df834ec62d22119216be50dbecbeda04b7927754aa9c94d218` |

All built at `86c5b5d` (Plans 4, 4b, 4c, the review fixes and the camera start-up fixes): Linux by
`scripts/package-linux.sh` (every library resolves inside the package), Windows by the Windows
packaging script in the lab VM. Lab artefacts, not published. The `.deb` is on linux-laptop in
`~/rs-hwtest-p4c` (hash checked there).

Final gates, Plan 4:
- Linux LXC at `8c39f8d` (`/work/logs/p4-final-linux.log`): clippy ×2, deny, workspace 217/0,
  hw-test and soak stub tests, svelte-check 0/0, vitest 34/34, Playwright 23/23, stage selftest 1/1,
  WebDriver 1/1 (camera −22.7 ms, source within 1 frame), packages built and checked, `.deb`
  installed and `hw-test-linux.sh --test-devices` 10 PASS, 1 INFO (encoders: only libx264 usable,
  no GPU), 1 NOT EXECUTED (clap test). fmt failed on the new CLI test only; rustfmt in `4091987`,
  then rc=0. The hw-test needs a running audio server in the lab (PulseAudio started by hand; the
  first try without it found no microphone).
- Linux LXC at `bff42c5` (Plans 4, 4b, 4c and every fix; `/work/logs/p4c-final-linux.log`, logs `p4ch-*`):
  fmt, clippy ×2, deny rc=0; workspace 252/0; hw-test and soak stub tests rc=0; svelte-check 0/0,
  vitest 47/47, Playwright 61/61; stage selftest 1/1 (with the menu bar); WebDriver 1/1 (camera
  −23.1 ms); packages built and checked; `.deb` installed; `hw-test-linux.sh --test-devices` 10 PASS,
  1 INFO (only libx264 usable, no GPU), 1 NOT EXECUTED (clap test). At `0645fa7` one hw-test run
  failed on frame count after the test camera started 3.1 s late (604 of ~696, 0 dropped); three
  reruns passed (602 of ~600); the slow start was not explained. WebDriver 3/3 at `3978687`.
- Linux LXC at `86c5b5d` (final; logs `p4ci-*`): fmt, clippy ×2, deny rc=0; workspace 253/0; stubs
  rc=0; svelte-check 0/0, vitest 47/47, Playwright 61/61; stage selftest 1/1; WebDriver 1/1 (camera
  −8.7 ms); packages built and checked; `.deb` installed; hw-test 10 PASS, 1 INFO, 1 NOT EXECUTED
  (live recording 602 of ~600, 0 dropped). `rs-cli --test cli` 5/5.
- Windows VM at `bff42c5` (`C:\work\p4c-wingates.log`): workspace 1 failure, rs-cli
  `live_record_barcode_camera` (1 camera frame dropped: the barcode test camera handed out a backlog
  at the start and overflowed the 8-frame queue). Fixed in `86c5b5d` (the queue holds one second of
  frames; `camera_backlog_at_start_is_not_dropped` RED 3/3 → GREEN 3/3). A first attempt (the test
  camera starting at its first read) was reverted in `47548a8`: it made the same test fail more often.
- Windows VM at `86c5b5d`: clippy ×2 rc=0, workspace 250/0, hw-test stub rc=0, release CLI and
  packages rc=0. `rs-cli --test cli` alone: 4 of 5 runs PASS; 1 FAIL "camera barcodes not increasing"
  (no frame dropped). **Open issue, not fixed:** the export picks the newest camera frame at or
  before each output frame with 0.5 ms slack, and camera.mkv stores millisecond times, so when the
  camera's first frame falls within about 1 ms of the output frame grid one frame can be shown twice
  and its neighbour skipped (inferred from the code; consistent with every run). It is pre-existing,
  touches A/V sync, and is left for Plan 4d. Desktop-session checks (stage selftest with the menu,
  install test as a standard user, WebDriver): BLOCKED, the VM has no signed-in desktop since a
  reboot on 2026-12-18 (automatic sign-in off, the `gpx-ui` account gone); re-enabling needs the
  owner (`C:\gpx\tools\gpx-desktop.ps1 -Action Enable`, a throwaway password). Last PASS of those
  checks on Windows: Plan 3 at `a887ef6`; none of them has run on Windows since Plans 4, 4b and 4c.

## Test results (lab env rs-dev, Debian 13 LXC)

- `cargo test --workspace` at `ac1b743` (all review fixes included): **exit 0, 70 passed, 0 failed**
  (log `/work/logs/fix-ws.log`; a second run, `/work/logs/fix-ws2.log`, also 70/0).
- Gates at the final tree `d2b8f90`: `cargo fmt --check` exit 0, `cargo clippy --workspace
  --all-targets -D warnings` exit 0 (verified on that tree before it was committed).
- Final check at `ed22fc6` (2026-12-16): `cargo test --workspace` **exit 0, 70 passed, 0 failed**
  (log `/work/logs/final-ws2.log`), `cargo fmt --all --check` exit 0, `cargo clippy --workspace
  --all-targets -D warnings` exit 0. An earlier attempt at `d2b8f90` was cut off by a lab
  control-plane restart before any test ran.
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.

New since Milestone A: rs-transcribe (4 + 2 download tests), rs-media audio_reader (2), rs-subtitles
(6), rs-project (6), rs-export source_quirks (2), rs-cli (5: end-to-end, JSON errors, SIGINT,
diagnostics, output guard).

**Simulated, not hardware.** Camera and microphone are simulated (`SimCamera`, `SimMic`) and the
source is a generated barcode clip. Per spec §20, these are not proof of real-device behaviour.

## Performance (docs/benchmarks/lab-linux-2026-12.md)

1080p30 source, default settings (x264 `medium`), 4 vCPU lab container, one run each:
render of reaction + combined took 28.3 s for 2 min (4.24x real time) and 133.7 s for 10 min
(4.49x). Peak RSS 531 MiB vs 543 MiB: memory bounded (ratio 1.02, limit 1.2).

## Final review (fresh reviewer, static)

No Critical findings. Fixed, each with a test that failed first: unbounded memory on audio timestamp
jumps; MPEG-TS start time ignored (frozen start, unreachable end); source channel layout lost
(PCM intermediates are now WAV/RF64); model download limited to 60 s total and not cancellable;
sub-millisecond subtitle cues failing the render; CLI `-o` able to overwrite the original video or
session captures. Deferred to Plan 2: rotation (display matrix) and non-square pixels in sources.
Other minor findings and every implementation decision are listed in `docs/plan/plan1-decisions.md`.
Plan 2 rulings, final-review fixes and deferred minor findings are listed in `docs/plan/plan2-decisions.md`.

## Notes

- Transcription test fragility: whisper `base` transcribes espeak-ng's "reaction studio test" as
  "This is a reaction to the O test."; tests assert on robust words only.
- Architecture decisions: ADR-0001 (GPL-3.0 + x264), ADR-0002 (licence allow-list, Unlicense),
  ADR-0003 (journal and timeline), ADR-0004 (capture containers), ADR-0005 (native video
  surface), ADR-0006 (capture backends), ADR-0007 (Windows toolchain).
- Licensing: GPL-3.0 rules out App Store/TestFlight distribution for iOS (ADR-0001).
- Known gaps: side-by-side, circle and styled PiP; real devices (linux-laptop, winarm-laptop hardware tests
  pending); macOS and mobile (Plan 5).
- Remaining owner actions: raise the lab quota (32 GiB requested). Internal host names and
  addresses were replaced by neutral labels on 2026-12-31 for the public release. Delete the two lab deploy keys on GitHub when the lab
  environments are destroyed.
