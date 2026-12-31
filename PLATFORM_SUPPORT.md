# Platform support

Status words: **implemented** (code exists), **lab-tested** (automated tests pass in a lab
environment), **hardware-tested** (run on a real device with real camera/microphone),
**not started**.

| Platform | Component | Status |
|---|---|---|
| Linux x86-64 | Headless engine + `reactionstudio` CLI | Implemented, lab-tested (Debian 13). Live capture (`session record --live`, `devices list`) is implemented; lab tests use the test-pattern camera and a virtual microphone. **Not hardware-tested.** |
| Linux x86-64 | Desktop app (Tauri) | Implemented, lab-tested (Debian 13, Xvfb): back-end command tests, UI unit and browser tests, and a WebDriver end-to-end session (record with player actions, export, sync check) with test devices. `.deb` and `.AppImage` packages carry our FFmpeg + x264 libraries. **Partially hardware-tested**: the CLI part of the linux-laptop checklist passed with the real camera and microphone (2026-12-16); the app session, clap test and the Plan 4 steps (hardware encoders, styled PiP, subtitle editor, archives) are pending (`docs/testing/hardware-test-linux.md`). |
| Windows x86-64 | Engine, CLI, app | Implemented, lab-tested (Windows 11 VM): workspace tests, app command tests, the native video stage self-test (last run before the Plan 4c menu bar). Per-user NSIS installer and portable ZIP (FFmpeg + x264 DLLs inside, static Visual C++ runtime) installed, run and uninstalled as a standard user. Two-hour soak with test devices: PASS at `86c5b5d` (one earlier run at the same commit lost 585 frames in mid-run stalls, inferred to be the VM stalling) (`docs/benchmarks/soak-2026-12.md`). **Not hardware-tested** (no x64 Windows laptop). |
| Windows ARM64 | Engine, CLI, app | Implemented, cross-built only: the installer and portable ZIP pass the static package check (every binary ARM64, every DLL present). The lab has no ARM64 Windows machine. **Partially hardware-tested** on winarm-laptop (2026-12-16): the CLI part of the checklist ran from the portable ZIP with the real camera and microphone (the camera delivered ~17.5 of 30 fps at 1280x720); the app session, clap test, installer and Plan 4 steps are pending. |
| macOS | Engine, CLI, app | Not started; built only on GitHub Actions macOS runners, no hardware available |
| Android | App | Not started (Plan 4) |
| iOS | App | Not started (Plan 4); GPL-3.0 rules out App Store/TestFlight distribution (ADR-0001) |

Processor (x86-64): transcription needs SSE4.2, AVX and F16C (Intel Ivy Bridge 2012, AMD Piledriver
2012, or newer). The Whisper engine is compiled for that baseline, not for the build machine
(`.cargo/config.toml`), since 2026-12-30: before, Linux packages built in the lab stopped with
"illegal instruction" in transcription on an Intel i7-3770 (AVX, no AVX2). Cost in the lab (Ryzen
5900X, 4 vCPU, 60 s of synthetic speech, two runs each, host under load): `tiny` 4.4–5.2 s native
and 4.6–6.2 s baseline, `base` 7.0–8.0 s and 7.9–8.0 s, `small` 19.6–19.8 s and 21.9–22.8 s. On a
processor without AVX transcription still stops; the app does not check for it. The Windows
builds are unchanged: with MSVC the engine was never compiled for the build machine (x64 uses no
instruction set beyond SSE2, so it runs anywhere but is slower than it could be).

Which Whisper model: the app measures the installed models on the computer and recommends the most
accurate one that transcribes at least twice as fast as the recording plays and fits in memory
(`reactionstudio models recommend`, Settings › Transcription model › Automatic). The default stays
`base` until Automatic is chosen. The measurement is an estimate (see `docs/cli.md`, Models).

Whisper runs one thread per processor core (at most 8), not per logical processor: with more
threads than free cores whisper.cpp becomes many times slower (i7-3770, 4 cores/8 threads, one core
busy: 384 s with 8 threads, 58 s with 4, for a 171 s recording). Core counts come from sysfs on
Linux; elsewhere an x86 machine is taken to have two threads per core.

Subtitle track and green frames on Linux players: on a machine with an AMD graphics card (Radeon RX
7600, Pop!_OS 24.04, GStreamer `vah264dec`), players built on GStreamer (COSMIC Player) show green
frames while a subtitle is on screen when they decode on the graphics card. It happens with any
H.264 video with subtitles there, not only with our exports, and not with software decoding. The
export option "Painted into the picture" avoids it (and any other player's handling of subtitle
tracks); turning subtitles off in the player does too.

Known platform-specific gaps in the CLI:
- `diagnostics` reports free disk space only on Unix and memory only on Linux (`null` elsewhere).
- The render benchmark (`reactionstudio benchmark render`) measures peak RSS with `wait4`
  and runs on Unix only.

Known gaps in the Linux app:
- In the lab the microphone's first audio arrived up to 1.8 s after the first camera frame; exports
  stay in sync, but the start of the commentary can be silent (ADR-0006). To be measured on hardware.
- The app's preview stage is a GTK drawing area above the webview (ADR-0005); tested under Xvfb with
  software rendering only.

Spec §20: simulated tests are not proof of real-device behaviour. Real capture on the two test
laptops (Linux linux-laptop, Windows ARM64 winarm-laptop) happens with the owner, using
`docs/testing/hardware-test-linux.md` and `docs/testing/hardware-test-windows.md`.

Known gaps in the Windows app:
- Camera through dshow only: no Media Foundation, and two cameras with the same name cannot be told
  apart (ADR-0006).
- Not code-signed: SmartScreen asks on first start ("More info → Run anyway").
- Windows Security's Controlled folder access (ransomware protection), when on, blocks unknown
  programs from writing to Videos and Documents, where new projects go by default (seen on
  winarm-laptop, 2026-12-17). The app explains this when it happens, with the steps to allow it, and
  lets you choose another projects folder (also in Settings). An allowance is per program file, so
  a new build has to be allowed again.
- The preview stage is a native child window above the WebView2 (ADR-0005); tested in a VM with no
  GPU and no camera.
- The one-window layout with the native menu bar (Plan 4c, ADR-0010) builds and passes the workspace
  tests on Windows, but its desktop checks (stage self-test with the menu bar, WebDriver, install
  test as a standard user) have not run on Windows yet: the lab VM had no signed-in desktop
  (2026-12-18). It is checked on winarm-laptop with the hardware checklist.

Hardware video encoders (Plan 4): NVENC, VAAPI (Linux), AMF and Media Foundation (Windows) are probed
at start-up and used only when a test encode works; otherwise x264. The lab has no GPU, so in the lab
only the probe and the fallback are tested (libx264 is always chosen there). Which encoders work on
linux-laptop (NVIDIA, AMD) and winarm-laptop (Media Foundation on ARM64) is a step of their checklists.
