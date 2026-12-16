# Implementation status

Last updated: 2026-12-16 (Plan 2, Linux desktop app, branch `plan2-linux-desktop`; Plan 1 merged to `main`)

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
| Plan 2, Task 9 (packages, hardware test kit) | PASS in the lab: `.deb` and `.AppImage` built and checked; `hw-test-linux.sh --test-devices` all PASS against the installed `.deb` |
| Linux hardware test (legion5) | NOT EXECUTED: needs the owner's go-ahead (`docs/testing/hardware-test-legion5.md`) |
| Phases 3–4 (Windows/macOS, mobile) | NOT EXECUTED |

## Plan 2 packages (lab build, Debian 13, release)

| File | Bytes | SHA-256 |
|---|---|---|
| `ReactionStudio_0.1.0_amd64.deb` (package `reaction-studio`) | 24242902 | `9a38e3643178c8132c433f8459eb21d0ab718df47678aefbf616a97988f3d696` |
| `ReactionStudio_0.1.0_amd64.AppImage` | 111110648 | `c9749f2cfcfce432f3ee1d46c85aeed6157fb17b494e0141ce3d21965ac3214c` |

Built by `scripts/package-linux.sh` at `50b0bcd`; both carry our FFmpeg + x264 libraries in
`/usr/lib/reactionstudio` (checked: nothing resolves outside the package without `LD_LIBRARY_PATH`).
They are lab artefacts, not published. Simulated devices only: no real camera or microphone yet.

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

## Notes

- Transcription test fragility: whisper `base` transcribes espeak-ng's "reaction studio test" as
  "This is a reaction to the O test."; tests assert on robust words only.
- Architecture decisions: ADR-0001 (GPL-3.0 + x264), ADR-0002 (licence allow-list, Unlicense),
  ADR-0003 (journal and timeline), ADR-0004 (capture containers).
- Licensing: GPL-3.0 rules out App Store/TestFlight distribution for iOS (ADR-0001).
- Known gaps: side-by-side, circle and styled PiP (Plan 2); real devices (Plan 2); Windows/macOS
  builds (Plan 3); rotation/SAR handling (Plan 2).
- Remaining owner actions: raise the lab quota (32 GiB requested). Before the repo goes public,
  scrub internal hostnames and IPs from the docs. Delete GitHub deploy key 173372476 when the lab
  environment is destroyed.
