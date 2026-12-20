# ReactionStudio — execution plan (prepared 2026-12-15)

Status of this document: **plan only**. Nothing below has been built or tested yet.

## 1. Readiness check (Phase 0, step "inspect the environment")

| Item | Finding | Evidence |
|---|---|---|
| Host | lab-host Proxmox host, Debian 13, 24 threads, 62 GiB RAM | `uname`, `free` (verified) |
| Rust / cargo / gcc / clang / cmake / pkg-config | **Missing on host** | `command -v` (verified) |
| FFmpeg / ffprobe | **Missing on host** | verified |
| Node / npm | v26.15.0 / 11.21.3 | verified |
| git / gh | 2.47.3 / 2.46.0, gh logged in as JasonEamesLamarca (repo, workflow scopes) | `gh auth status` (verified) |
| Target repo | `JasonEamesLamarca/ReactionStudio` does not exist | `gh repo view` → "Could not resolve" (verified) |
| Camera | None (`/dev/video*` absent); lab has no reservable devices | verified |
| Microphone | Host has ALC887 capture; lab guests have none | `arecord -l` (verified) |
| GPU / VA-API / NVENC | None detected on host | verified (no nvidia-smi / vainfo) |
| Lab capacity | All profiles fit now (27 GiB / 24 vCPU schedulable) | `get_resource_capacity` (verified) |
| Lab quota (default) | 16 GiB, 8 vCPU, 3 envs, 2 jobs per project | lab skill (inferred, check on create) |
| macOS / iOS | No Mac available → GitHub-hosted macOS runners only | inferred |
| Project folder | On CIFS share — slow for cargo/node builds | `mount` (verified) |

## 2. Where each workstream runs

| Workstream | Place |
|---|---|
| Rust core, CLI, FFmpeg pipeline, tests, Linux Tauri build | lab `linux` LXC (4 vCPU / 8 GiB) |
| Windows build + tests (MSVC, WiX/NSIS) | lab `windows` VM (12 GiB) — not concurrently with linux under the 16 GiB quota |
| Android (NDK, Tauri mobile, emulator) | lab `android` VM |
| UI tests (Playwright on the Tauri web layer) | lab `browser` VM |
| Security scans (trivy/grype/syft/semgrep, SBOM) | lab `security` VM (offline) |
| macOS / iOS build | GitHub Actions macOS runners (needs public repo or minutes) |
| Windows ARM64 build | lab `windows` VM cross-compiling to aarch64-pc-windows-msvc (not on winarm-laptop) |
| Real camera/mic/encoder validation | linux-laptop + winarm-laptop, **only once a functional build exists**; tests only, no development there |

## 3. Dependency graph (phases and tasks)

```
P0 Discovery & feasibility
  T0.1 lab project + linux env, install rustup/ffmpeg-dev/webkit2gtk deps (cache: cargo :8082, apt :3142)
  T0.2 version + licence review: Tauri 2, ffmpeg-next / FFmpeg 7.x, whisper-rs/whisper.cpp,
       webrtc-audio-processing, cpal, nokhwa / native capture, rusqlite      -> ADR-0001..0005
  T0.3 spike: synthetic fixtures (frame counter + tones) via FFmpeg lavfi
  T0.4 spike: 3-audio-stream MP4 mux with dispositions + mov_text subs, ffprobe check   (needs T0.1)
  T0.5 spike: playback + simulated camera (v4l2loopback not available in LXC -> file/test source)
       + mic capture; measure A/V offset with fixtures                                   (needs T0.3)
  T0.6 feasibility notes for Android (Tauri mobile + Kotlin CameraX plugin) and iOS     (desk research)
        |
P1 Desktop MVP (Linux first, Windows second)
  T1.1 workspace skeleton: crates core, media, capture-video, capture-audio, audio-dsp, sync,
       compositor, transcribe, subtitles, export, project, jobs, platform, diagnostics, cli; app (Tauri)
  T1.2 session event journal + timeline model (pure Rust, heavily tested)                  <- critical path
  T1.3 capture: camera (V4L2 / Media Foundation), mic (cpal), fragmented MP4/MKV recording
  T1.4 playback engine (FFmpeg decode -> GPU surface; no frames over IPC)
  T1.5 export: reaction.mp4, combined.mp4 (PiP via FFmpeg filter graph), 3 audio tracks
  T1.6 transcription (whisper.cpp, model download + SHA-256), SRT/VTT/mov_text
  T1.7 CLI commands from spec §17
  T1.8 minimal Tauri UI: load, record, stop, export
        |
P2 Ducking/AEC, project mgmt, crash recovery, PiP editor, subtitle editor, HW accel probing
P3 macOS, Android, iOS, ARM64
P4 Security/licence review, packaging, docs, i18n, accessibility, GitHub publication, release
```

Parallelism (spec §24): after T1.1 fixes the crate interfaces, T1.2/T1.3/T1.5/T1.6 can proceed in
parallel in separate git worktrees (≤4 agents at once, within the session's medium workflow guideline).
UI (T1.8) waits until the core API is stable.

## 4. Realistic scope statement

The master prompt describes a multi-platform product equivalent to many person-months of work.
Within this environment, what can be **verified**: Rust core, CLI, export pipeline, timeline
reconstruction, audio DSP, transcription, Linux and Windows builds, Android build + emulator run,
macOS/iOS **compile** via CI. What **cannot** be verified here: real camera capture, real mic
latency/AEC on hardware, hardware encoders, iOS on device, macOS runtime. These will be reported as
"implemented, not hardware-tested" in PLATFORM_SUPPORT.md, as the spec requires.

## 5. Owner decisions (2026-12-15)

- **D1 — decided:** GPL FFmpeg build with x264; project licence GPL-3.0-or-later. See `docs/adr/0001-licence-gpl3-with-x264.md`
  (consequence: iOS App Store/TestFlight distribution is effectively ruled out).
- **D2 — decided:** GitHub repo created **private** on 2026-12-15 (verified: `gh repo view` → PRIVATE);
  owner makes it public at the very end. Private repos get limited free Actions minutes and macOS minutes
  count 10×, so Linux CI runs on the lab-host runner broker and macOS/iOS CI is used sparingly.
- **D3 — open (owner action):** quota raise to 32 GiB for lab project `reactionstudio`. The project was created
  with quota 16 GiB / 8 vCPU (verified). Manifests can only lower quotas; the raise is owner-only
  (`PUT /projects/reactionstudio/quota`, available in the lab web UI). Suggest also vCPU 8 → 12
  (Windows 6 + Linux 4 vCPU = 10).
- **D4 — decided, access open:** hardware test machines
  - `linux-laptop`: Pop!_OS 26.04, x86-64 Ryzen 7 250, NVIDIA RTX 5060 Laptop (NVENC) + Radeon 780M (VA-API),
    15 GB RAM (only ~3 GB free when measured), integrated webcam → Linux x86-64 + NVENC/VA-API validation.
  - `winarm-laptop`: Windows 11 ARM64, Snapdragon X Elite, Adreno X1-85, 32 GB RAM, integrated webcam →
    Windows ARM64 + Media Foundation validation.
  - Both resolve over Tailscale, but port 22 was closed on both (checked 2026-12-15). Hardware runs need SSH
    enabled, or the owner runs the provided test scripts and returns the reports.
- **D5 — open:** no Mac; macOS/iOS limited to CI compile until a Mac and Apple account are available.

## 6. Implementation plans (as executed)

The phases above were cut into implementation plans under `docs/superpowers/plans/`:

| Plan | File | Scope | State |
|---|---|---|---|
| 1 | `2026-12-15-engine-and-cli.md` | Rust engine and `reactionstudio` CLI (P0, T1.1–T1.7) | merged to `main` (PR #1) |
| 2 | `2026-12-16-linux-desktop-app.md` | Linux desktop app: native stage, live capture, UI, `.deb`/AppImage, linux-laptop kit (T1.8) | merged to `main` (PR #2); linux-laptop CLI hardware test PASS 2026-12-16, app session pending |
| 3 | `2026-12-16-windows-desktop-app.md` | Windows desktop app, x64 and ARM64: FFmpeg cross-build, dshow camera, Win32 stage, NSIS installer and portable ZIP, winarm-laptop kit | merged to `main` (PR #3, mic fix PR #4); winarm-laptop CLI hardware test run 2026-12-16 (camera ~17.5 fps), app session pending |
| 4, 4b, 4c | `2026-12-16-editors-hwenc-soak.md`, `2026-12-17-hardware-feedback-fixes.md`, `2026-12-18-single-window-menus.md` | PiP styling and side-by-side/split, subtitle editor + styling + ASS, project duplicate/archive/restore, probed hardware encoders with fallback, 2-hour soak (P2); owner's first hardware-test fixes; one window with a native menu, audio mixer | merged to `main` (PR #5) |
| 4d | `2026-12-19-layout-a-export-frame.md` | Layout A (video with a slim bar, panels in a drawer), exported camera frame fix, `h264_mf` on ARM64 | merged to `main` (PR #6) |
| 4e | `2026-12-20-no-start-page.md` | No start page: reopen the last project, empty video area, File › New wizard, Open folder, Open recent, Manage projects | merged (PR #7) |
| 5 | `2026-12-20-audio-processing.md` | §9 audio processing: echo cancellation with the played original as reference, noise reduction, high-pass, EQ, AGC, compressor, clipping detection, headphone advice, Listen preview in the mixer | PASS in the lab; PR from `plan5-audio-processing` |
| later | not written | burned-in subtitles (libass), H.265/AV1, live transcription, floating toolbox | — |
| 6 | not written | macOS, Android, iOS, CI, release and publication (P3, P4) | — |

Plan 1's own roadmap called its later plans "Plan 3 — project features and reliability" and
"Plan 4 — platforms"; Plan 2 moved Windows into Plan 3, so those became Plans 4 and 5.
