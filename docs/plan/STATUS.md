# Implementation status

Last updated: 2026-12-16 (Milestone A, branch `plan1-engine-cli`)

| Area | Status |
|---|---|
| Phase 0: environment inspection | PASS (host, lab, both laptops checked; see EXECUTION_PLAN.md, REMOTE_TEST_ACCESS.md) |
| Phase 0: toolchain (lab) | PASS: Rust 1.100.1, GPL FFmpeg 9.1 + x264 at a pinned commit, `--enable-gpl`, no non-free |
| Phase 0: multi-track MP4 spike | PASS (simulated): 3 AAC tracks, titles, `default` on track 3 only, verified with ffprobe |
| Phase 0: A/V sync spike | PASS (simulated): worst measured offset 16.7 ms (60 s scripted session), 2.5 ms (29.97 fps / 44.1 kHz source) |
| Phase 0: real camera/mic capture | NOT EXECUTED: simulated capture only; real devices need the laptop test session (Plan 2) |
| Plan 1, Tasks 0–8 (core, media, session, timeline, recorder, audio DSP, 3 tracks, export) | PASS in the lab (see below) |
| Plan 1, Tasks 9–13 (transcription, subtitles, project store, CLI, benchmarks) | NOT EXECUTED |
| Phases 2–4 (UI, platforms, mobile) | NOT EXECUTED |

## Test results (lab env rs-dev, Debian 13 LXC, `cargo test --workspace`, 2026-12-16)

Log: `/work/logs/t8-test.log` in the lab environment. Exit 0.

| Suite | Result |
|---|---|
| rs-core `core` | 3 passed |
| rs-testkit `roundtrip` | 3 passed |
| rs-media `probe` | 5 passed |
| rs-session `timeline` | 11 passed |
| rs-session `record_sim` | 3 passed |
| rs-audio `dsp` | 6 passed |
| rs-export `audio_tracks` | 3 passed |
| rs-export `export` | 9 passed (three tracks, sync < 40 ms, no upscale, source untouched, cancel leaves no output, no-audio source, mixed rates, degenerate sessions, reaction file) |

Gates: `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings` (rc 0), `cargo deny check licenses` ("licenses ok").

**Simulated, not hardware.** Camera and microphone are simulated (`SimCamera`, `SimMic`) and the
source is a generated barcode clip. Per spec §20, these are not proof of real-device behaviour.

## Notes

- Performance measurements: none yet (Task 13).
- Architecture decisions: ADR-0001 (GPL-3.0 + x264), ADR-0002 (licence allow-list, Unlicense),
  ADR-0003 (journal and timeline), ADR-0004 (capture containers).
- Licensing: GPL-3.0 rules out App Store/TestFlight distribution for iOS (ADR-0001).
- Known gaps: subtitles are not muxed yet (Task 10/12); side-by-side, circle and styled PiP are Plan 2.
- Remaining owner actions: raise the lab quota (32 GiB requested; only the owner can do it). Before
  the repo goes public, scrub internal hostnames and IPs from the docs.
