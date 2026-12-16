# Implementation status

Last updated: 2026-12-16 (Plan 3, Windows desktop app, branch `plan3-windows-desktop`; Plans 1 and 2 merged to `main`)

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
| Windows ARM64 | cross-built only; never run (no ARM64 Windows in the lab) |
| Windows hardware test (winarm-laptop) | PARTIALLY VALIDATED 2026-12-16, first run of the ARM64 build anywhere: portable ZIP over SSH (non-admin), camera and mic open from the SSH session. At `a887ef6`: FAIL, the mic stopped at once on a cpal `Xrun` notice (WASAPI data discontinuity), mic.mkv 593 bytes; fixed in `c920336` (xruns counted, not fatal; RED→GREEN). At `c920336`: live recording FAIL only on frame count, 1055 of ~1800 (the camera delivers ~17.5 fps at 1280x720 with 30 requested; plain ffmpeg dshow gets the same 17-18 fps in both pixel formats, bright image, so inferred a device/driver limit), no warnings, mic 59.8 s; other 8 checks PASS, A/V sync NOT EXECUTED. Mic level -72.8 dB mean: silent room or SSH-session silence, not determined. App session, edge cases, clap test: NOT EXECUTED |
| macOS, mobile | NOT EXECUTED (Plan 5) |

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
- Remaining owner actions: raise the lab quota (32 GiB requested). Before the repo goes public,
  scrub internal hostnames and IPs from the docs. Delete GitHub deploy keys <key-id> (Linux lab) and
  <key-id> (Windows VM) when those lab environments are destroyed.
