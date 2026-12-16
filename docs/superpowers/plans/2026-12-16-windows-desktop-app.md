# ReactionStudio Plan 3 — Windows desktop app (x64 and ARM64) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The Plan 2 desktop app builds, runs and is packaged on Windows x64 and Windows ARM64. Everything is verified in the lab-host Windows lab VM with test devices, and the app ships as a per-user installer and a portable ZIP, ready for the winarm-laptop hardware test.

**Architecture:** The same crates and UI as Plan 2. Platform code goes behind the interfaces that already exist:
- **Stage:** `Stage::attach` adds a child HWND that Rust paints with GDI (ADR-0005).
- **Camera:** libavdevice `dshow` (ADR-0006).
- **Microphone:** cpal's WASAPI host.
- **System queries:** free disk space and memory through Win32 calls.

FFmpeg + x264 for Windows is cross-built from the pinned sources on the Linux lab LXC with llvm-mingw, for both architectures, and linked from the MSVC Rust targets through import libraries. Task 0 proves this and records it in ADR-0007; the fallback is MSYS2 with `--toolchain=msvc` in the Windows VM. Linux behaviour must not change: every Linux gate from Plan 2 stays green.

**Tech Stack:**
- Plan 2 stack.
- Rust targets `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`.
- `windows-sys` for Win32 (MIT/Apache-2.0).
- llvm-mingw for the FFmpeg cross-build.
- Tauri's NSIS bundler.
- WebView2.
- tauri-driver with `msedgedriver`.

Exact versions are pinned in Task 0 and recorded in the ledger.

**Spec:** `docs/MASTER_PROMPT.md` (§1 platforms, §15 hardware acceleration, §21 distribution formats), `docs/plan/EXECUTION_PLAN.md`, ADR-0001/0005/0006, `docs/plan/plan1-decisions.md`, `docs/plan/plan2-decisions.md`.

**Out of scope (later plans):** the spec §14 editors (subtitles, PiP drag on export), hardware encoder probing (NVENC/QSV/AMF/MF), the 2-hour soak test, macOS, mobile, CI and release publication. Plan 4 takes the editors and reliability items, Plan 5 the remaining platforms and release.

## Where and how work runs

- **Branch:** `plan3-windows-desktop`.
- **Writing:** on the host share, then commit and push. The lab never runs `git stash`.
- **Linux lab LXC** `<linux-lab-env>` (`/work/ReactionStudio`):
  - runs the Linux gates;
  - cross-builds FFmpeg for Windows into `/work/win-ffmpeg/<arch>`, packed as `ffmpeg-win-<arch>.zip`.
- **Windows lab VM** `rs-win` (`windows` profile; 6 vCPU / 12 GiB; MSVC, Windows SDK, git, node, rust):
  - clones the repo to `C:\work\ReactionStudio` and builds and tests there;
  - FFmpeg is unpacked to `C:\work\ffmpeg\<arch>`;
  - commands go through `execute_powershell`; GUI checks use `desktop=true`.
  - Files move between the two environments as stored lab artefacts (`transfer_file`), never through the host share.
- **ARM64:** cross-compiled in the x64 VM. The lab has no ARM64 Windows, so ARM64 is built, packaged and checked statically (PE machine type, dependencies) only. It runs for the first time on winarm-laptop.
- **Laptops:** only after a functional build, with the owner's go-ahead. winarm-laptop is non-admin: no installs that need elevation.

## Global Constraints

- Every Plan 1 and Plan 2 global constraint still holds:
  - licence GPL-3.0-or-later, no nonfree;
  - never modify originals, never upscale, atomic writes;
  - 3 audio tracks with track 3 default; A/V sync < 40 ms;
  - raw frames never through IPC/JS/JSON (§3);
  - least-privilege capabilities;
  - visible REC indicator;
  - UI strings only in the en/es/ca/fr locale files.
- The FFmpeg build is the one in `scripts/ffmpeg-sources.sha256` (same versions and configure flags as Linux: `--enable-gpl`, libx264, no `--enable-nonfree`). Its source list ships in both packages.
- Builds need no paid signing certificate or developer account (§21). Packages are unsigned; README and the checklist explain the SmartScreen warning.
- The installer installs per user (no administrator rights), because winarm-laptop is non-admin. The portable ZIP runs without installing.
- Windows network paths (`\\server\share\…` and `\\?\UNC\…`) are refused for sources and projects with the message "network paths are not supported; copy the file to this computer first" (owner default, 2026-12-16).
- Linux behaviour does not change. Plan 2's Linux gates run unchanged at the end of every task that touches shared code.
- No physical camera or microphone in the lab: real-device behaviour is "simulated-tested" until winarm-laptop (§20).

## Review Focus

1. **Unicode and spaces in Windows paths** (`C:\Users\José Ñ\Vídeos\my clip.mp4`, the project under the same folder): probe, play, record and export all work, and file names keep their characters. Test in Task 4.
2. **A camera that cannot be opened** (absent, or busy in another app, which is common on Windows): the open fails within 10 s, the error names the device, and nothing hangs. Test in Task 2, with a device name that does not exist.
3. **Display scaling at 150 % and 200 %:** the stage fills its area in physical pixels, with the right aspect ratio and no blur from double scaling. Unit test of the rectangle maths in Task 3.
4. **Per-user install with no FFmpeg on `PATH` and no administrator rights:** the installed app and the CLI start, and diagnostics report our FFmpeg version. Package check in Task 5 runs them from the install folder with `PATH` reduced to `C:\Windows\System32`.
5. **Paths longer than 260 characters and network paths:** a network path gets the message above; a long local path either works or fails with a clear error, never a crash. Tests in Task 1 (path checks) and Task 4 (export into a long path).

---

### Task 0: Windows toolchain and FFmpeg for Windows (spike, ADR-0007)

**Files:**
- Create: `scripts/build-ffmpeg-windows.sh`, `scripts/lab/setup-windows.ps1`, `docs/adr/0007-windows-toolchain.md`
- Modify: `scripts/lab/setup-linux.sh` (llvm-mingw download with a pinned version and SHA-256)

**Interfaces:**
- Produces:
  - `scripts/build-ffmpeg-windows.sh <x86_64|aarch64> <out dir>`. It verifies every source tarball against `scripts/ffmpeg-sources.sha256` and builds x264 and FFmpeg shared with the Linux flags.
  - The result is `<out>/{bin/*.dll,bin/ffmpeg.exe,bin/ffprobe.exe,include/,lib/*.lib}`. The `.lib` files are MSVC import libraries made with `llvm-dlltool` from FFmpeg's `.def` files.
  - In the VM: `FFMPEG_DIR=C:\work\ffmpeg\<arch>`, plus `LIBCLANG_PATH` for bindgen.

- [ ] **Step 1:** Provision `rs-win`. Record the tool versions in the ledger:
  - `cl`, `link`, the Windows SDK;
  - `rustc`, `cargo`;
  - `node`, `npm`;
  - whether the MSVC ARM64 build tools are installed;
  - whether LLVM/libclang and CMake are present;
  - whether any audio endpoint exists (`Get-PnpDevice -Class AudioEndpoint`);
  - whether the desktop session helper works (`execute_powershell desktop=true` running `whoami`).

  Install what is missing (ARM64 build tools, LLVM, CMake) with `setup-windows.ps1`. Use only official installers or `winget` IDs that were checked with `winget show`; do not guess.
- [ ] **Step 2:** On the Linux LXC, run `build-ffmpeg-windows.sh x86_64` and `aarch64`. Expected:
  - the PE machine types are `x86-64` and `ARM64` (checked with `llvm-objdump -f`);
  - `ffmpeg.exe -version` under wine is optional. If wine is not in the image, mark it NOT EXECUTED; do not install it just for this.
- [ ] **Step 3: Spike test.** In the VM, with x64 FFmpeg, run `cargo test -p rs-core -p rs-media --target x86_64-pc-windows-msvc`. Expected: rs-core all pass, and rs-media's probe tests pass using fixtures made by our `ffmpeg.exe`.
- [ ] **Step 4:** `cargo build -p rs-cli --target aarch64-pc-windows-msvc`. Expected: success, and `dumpbin /headers` shows machine `AA64`.
- [ ] **Step 5:** `cargo build -p rs-transcribe` (whisper-rs builds whisper.cpp with CMake) for both targets. If ARM64 fails after systematic debugging, record a ruling: whisper is disabled on ARM64 behind a feature, and the UI says so. Do not drop it silently.
- [ ] **Step 6:** Write ADR-0007: the decision, the fallback (MSYS2 `--toolchain=msvc` in the VM) and the evidence. If Steps 3–4 fail after systematic debugging, switch to the fallback and record a ruling.
- [ ] **Step 7:** Commit `build: Windows toolchain and FFmpeg cross-build (ADR-0007)`.

### Task 1: Portable core (disk, memory, paths, test mic)

**Files:**
- Create: `crates/rs-core/src/sys.rs` (platform queries), `crates/rs-core/src/paths.rs`, `crates/rs-capture/src/lavfi_mic.rs`
- Modify:
  - `crates/rs-session/src/live.rs`: `free_bytes` moves to `rs_core::sys`; a re-export stays.
  - `crates/rs-cli/src/cmd/diag.rs`, `crates/rs-cli/src/cmd/bench.rs`: memory through `rs_core::sys`.
  - `crates/rs-project/src/atomic.rs`: Windows replace semantics.
  - Tests that need the PulseAudio test mic: `#[cfg(target_os = "linux")]`, each listed in the ledger.
- Test: `crates/rs-core/tests/sys.rs`, `crates/rs-core/tests/paths.rs`, `crates/rs-capture/tests/lavfi_mic.rs`, `crates/rs-project/tests/atomic_replace.rs`

**Interfaces:**
- Produces:
  - `rs_core::sys::free_bytes(p: &Path) -> Result<u64>`: statvfs on Unix, `GetDiskFreeSpaceExW` on Windows.
  - `rs_core::sys::memory() -> Option<Memory { total: u64, available: u64 }>`: `/proc/meminfo`, or `GlobalMemoryStatusEx`.
  - `rs_core::sys::peak_rss() -> Option<u64>`.
  - `rs_core::paths::check_local(p: &Path) -> Result<()>`: refuses UNC and `\\?\UNC\` paths with `Error::InvalidInput`, using the exact message from Global Constraints. It is a no-op on Unix.
  - `rs_capture::lavfi_mic::LavfiMic::open(clock: Arc<dyn Clock>, freq_hz: u32) -> Result<LavfiMic>` implements `AudioCapture`: a 48 kHz mono sine from lavfi, paced to real time like the test-pattern camera. Mic id `test`, listed only when test devices are on.

- [ ] **Step 1: Failing tests:**
  - `free_bytes_of_temp_dir_is_positive`;
  - `memory_reports_total_above_available`;
  - `unc_paths_are_refused` (`\\server\share\a.mp4` and `\\?\UNC\server\share\a.mp4` are Err with the exact message; `C:\x\a.mp4` is Ok; Windows only);
  - `long_local_path_is_accepted` (a 300-character path under the temp dir is Ok);
  - `atomic_replace_over_existing_file` (replacing a file that is open for reading by another handle either succeeds or returns an Err; it never leaves a partial file. This is the Windows sharing-violation case);
  - `lavfi_mic_delivers_paced_tone` (2 s of capture yields 2 s ± 0.1 s of audio, with its peak frequency within 5 Hz of 1000).
- [ ] **Step 2:** Run them on Linux and Windows. Expected: compile-RED (missing items).
- [ ] **Step 3:** Implement. Use `windows-sys` with only the needed features (`Win32_Storage_FileSystem`, `Win32_System_SystemInformation`, `Win32_System_ProcessStatus`). On Windows, the atomic replace uses `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` and retries for up to 1 s on a sharing violation. Call `check_local` in `rs-media::probe`, project create and project open.
- [ ] **Step 4:** Run `cargo test --workspace` on Windows x64. Expected: all pass, except the Linux-only gated tests, which must each be listed by name in the ledger. Linux gates unchanged.
- [ ] **Step 5:** Commit `feat: portable system queries, network path refusal, lavfi test microphone`.

### Task 2: Windows capture (dshow camera, WASAPI microphone)

**Files:**
- Create: `crates/rs-capture/src/devices/windows.rs`. Move the V4L2 code to `crates/rs-capture/src/devices/linux.rs`; `devices.rs` becomes `devices/mod.rs`.
- Modify: `crates/rs-capture/src/camera.rs` (dshow input options), `docs/adr/0006-capture-backends.md` (Windows section: what is tested and what is not)
- Test: `crates/rs-capture/tests/windows_devices.rs` (Windows only)

**Interfaces:**
- Produces:
  - `list_cameras()` on Windows: cameras from `avdevice_list_input_sources("dshow")`, with ids `dshow:<friendly name>`.
  - Formats from Media Foundation (`MFEnumDeviceSources`, then each source reader's native media types: size, rate, subtype). If Media Foundation fails, the list has the name only and the default format.
  - `camera_spec("dshow:<name>")` opens `video=<name>` with `video_size`, `framerate` and, when offered, `vcodec=mjpeg` or `pixel_format=yuyv422` (the same rule as `v4l2_input_format`).
  - `list_mics()` on Windows: the cpal default host (WASAPI), same `MicInfo` shape.
  - Unchanged public signatures.

- [ ] **Step 1: Failing tests (Windows):**
  - `missing_dshow_camera_fails_fast_with_its_name`: `CameraCapture::open` of `dshow:No Such Camera` returns Err within 10 s, and the message contains "No Such Camera" (Review Focus 2);
  - `listing_without_devices_is_empty_not_an_error`: the lab VM has no camera, so `list_cameras()` is `Ok(vec![])`;
  - `mic_listing_does_not_fail_without_endpoints`.
- [ ] **Step 2:** Run. Expected: FAIL (dshow is not handled yet; the listing reads `/dev`).
- [ ] **Step 3:** Implement. Media Foundation uses `windows-sys` features `Win32_Media_MediaFoundation` and `Win32_System_Com`, with `CoInitializeEx` on the calling thread.
- [ ] **Step 4:** Windows: `cargo test -p rs-capture -p rs-session`. Linux: the Plan 2 capture tests. Expected: all pass.
- [ ] **Step 5:** Commit `feat: Windows camera (dshow) and microphone (WASAPI) capture`.

### Task 3: Windows stage (child HWND, GDI)

**Files:**
- Create: `apps/desktop/src-tauri/src/stage/windows.rs`, `apps/desktop/src-tauri/src/stage/geometry.rs`
- Modify: `apps/desktop/src-tauri/src/stage/mod.rs`, `apps/desktop/src-tauri/src/stage/linux.rs` (use `geometry`), `docs/adr/0005-native-video-surface.md` (Windows result)
- Test: `apps/desktop/src-tauri/src/stage/geometry.rs` (unit tests), the selftest (feature `selftest`) in the VM desktop session

**Interfaces:**
- Consumes: `Stage`, `compose`, `FrameSlot` (Plan 2).
- Produces:
  - `geometry::fit(frame: (u32, u32), area_px: (i32, i32)) -> (i32, i32, i32, i32)`: letterboxed rectangle in physical pixels.
  - `geometry::area_px(logical: (f64, f64), scale: f64) -> (i32, i32)`.
  - The Windows `attach` creates a child window of the Tauri HWND (`raw-window-handle` from `WebviewWindow::hwnd()`). It places the window with the same layout rule as Linux and paints the latest composed frame with `StretchDIBits` on a 16 ms timer. Only new frames are painted.

- [ ] **Step 1: Failing unit tests:**
  - `fit_letterboxes_wide_into_tall`;
  - `fit_pillarboxes_tall_into_wide`;
  - `area_at_150_and_200_percent_is_physical`: logical 800x450 at scale 1.5 gives (1200, 675), and at 2.0 gives (1600, 900) (Review Focus 3).
- [ ] **Step 2:** Run. Expected: compile-RED.
- [ ] **Step 3:** Implement `geometry`, switch Linux to it, and implement `windows.rs`. The selftest reads the centre pixel back with `GetPixel` on the stage DC.
- [ ] **Step 4:** In the VM desktop session, run the app with `RS_STAGE_SELFTEST`, 3 times. Expected:
  - `painted >= 150`;
  - the centre pixel matches the colour bar it was given;
  - the webview is visible.

  If the child HWND fails after systematic debugging, use ADR-0005's fallback (a separate stage window) and record a ruling. Linux: the selftest under Xvfb is unchanged.
- [ ] **Step 5:** Commit `feat: Windows video stage (child HWND)`.

### Task 4: App on Windows (commands, paths, exit)

**Files:**
- Modify:
  - `apps/desktop/src-tauri/src/commands/*.rs`: `check_local` on every path argument.
  - `apps/desktop/src-tauri/tests/commands.rs`: tests that use the PulseAudio mic switch to the `test` mic on all platforms. Do not delete them.
  - `apps/desktop/src-tauri/tauri.conf.json`: Windows bundle settings.
- Test: `apps/desktop/src-tauri/tests/commands.rs`

**Interfaces:**
- Consumes: Task 1 `check_local` and `LavfiMic`; Task 2 listing.
- Produces: the `test` mic id accepted by `preview_start` and `record_start` when test devices are on.

- [ ] **Step 1: Failing tests:**
  - `unicode_paths_round_trip`: source and project under a temp folder named `José Ñ/Vídeos`; create, record 1.5 s, export both, and the files exist with those names (Review Focus 1);
  - `network_source_is_refused` (Windows only): the exact message;
  - `export_into_long_path`: a project folder whose export path exceeds 260 characters gives either both files or an `ApiError` with code `invalid` or `io`, and no panic (Review Focus 5).
- [ ] **Step 2:** Run on Windows. Expected: FAIL.
- [ ] **Step 3:** Implement. Do not loosen any test.
- [ ] **Step 4:** Windows: `cargo test --workspace`, both clippy runs with `-D warnings` for the x64 target, and `cargo deny check`. Linux: all Plan 2 gates. Expected: all pass.
- [ ] **Step 5:** Commit `feat: app commands on Windows; path checks`.

### Task 5: Windows packages (per-user NSIS installer and portable ZIP, x64 and ARM64)

**Files:**
- Create: `scripts/package-windows.ps1`
- Modify: `apps/desktop/src-tauri/tauri.conf.json` (`bundle.windows.nsis.installMode = "currentUser"`, resources: FFmpeg DLLs, LICENSE, `ffmpeg-x264-sources.txt`, the CLI), `README.md` (Windows build and SmartScreen note), `PLATFORM_SUPPORT.md`

**Interfaces:**
- Produces:
  - `scripts/package-windows.ps1 -Arch x64|arm64` builds the release app and CLI and stages the FFmpeg DLLs next to `reactionstudio-app.exe`.
  - It writes `ReactionStudio_0.1.0_<arch>-setup.exe` (NSIS, per user) and `ReactionStudio_0.1.0_<arch>-portable.zip`.
  - Then it runs the checks below and prints sizes and SHA-256.

- [ ] **Step 1: Write the package check first** (inside the script, failing until packaging is right):
  - every DLL that each `.exe` and `.dll` in the package imports (`dumpbin /dependents`, recursive) is in the package folder or is a Windows system or API-set DLL;
  - every PE has the machine type of `-Arch`;
  - no `.dll` from `C:\work\ffmpeg` or `PATH` is needed.
- [ ] **Step 2:** Run it before the staging exists. Expected: FAIL naming the missing FFmpeg DLLs.
- [ ] **Step 3:** Implement staging and the NSIS settings.
- [ ] **Step 4:** x64 in the VM:
  - install the setup as the non-admin test user `rstest` (created by `setup-windows.ps1`);
  - with `PATH=C:\Windows\System32`, run the installed `reactionstudio.exe diagnostics --json` and the portable ZIP's copy;
  - uninstall.

  Expected: diagnostics show our FFmpeg version, and no administrator prompt appears (Review Focus 4). ARM64: static checks only.
- [ ] **Step 5:** Commit `build: Windows installer and portable ZIP (x64, ARM64)`.

### Task 6: Windows end-to-end (WebDriver, real app)

**Files:**
- Modify: `apps/desktop/e2e/wdio.conf.ts` (Windows: `msedgedriver` that matches the installed WebView2 version, the `test` mic instead of `rs-test-mic`, a temporary `APPDATA`/`LOCALAPPDATA`), `apps/desktop/e2e/README.md`
- Test: `apps/desktop/e2e/specs/full-session.spec.ts` (unchanged flow)

- [ ] **Step 1:** Run the unchanged spec in the VM desktop session against a debug build. Expected: FAIL (driver and mic setup missing).
- [ ] **Step 2:** Implement the Windows setup. Get `msedgedriver` from Microsoft's official download for the exact WebView2 version; record the version in the ledger.
- [ ] **Step 3:** 3 runs. Expected: 3/3 pass, `rs-sync-check` ok, camera error ≤ 40 ms.
- [ ] **Step 4:** Linux: WebDriver 3/3 unchanged.
- [ ] **Step 5:** Commit `test: Windows end-to-end session`.

### Task 7: winarm-laptop hardware test kit and docs

**Files:**
- Create: `scripts/hw-test-windows.ps1`, `docs/testing/hardware-test-windows.md`
- Modify: `docs/plan/STATUS.md`, `PLATFORM_SUPPORT.md`, `docs/plan/EXECUTION_PLAN.md` (plan list), `scripts/lab/setup-windows.ps1` (final)
- Test: `scripts/tests/hw-test-windows.Tests.ps1` (a stub CLI that reports a capture warning must produce FAIL and exit 1; the same idea as `hw-test-script.sh`)

- [ ] **Step 1:** Write the failing script test, then run it. Expected: FAIL (no script).
- [ ] **Step 2:** Write `hw-test-windows.ps1`, the PowerShell equivalent of `hw-test-linux.sh`:
  - it runs from the portable ZIP, so no install is needed;
  - it is non-destructive and needs no admin;
  - checks: diagnostics, devices, project create, a 60 s live recording with the default camera and mic, render, media inspect (3 tracks, track 3 default), and the frame-count and start-lag check from the Plan 2 fix pass;
  - A/V sync is a manual clap test;
  - it writes `report.md` and exits 1 on any FAIL.
- [ ] **Step 3:** The test passes. The script also runs in the VM with `-TestDevices`. Expected: every check PASS or NOT EXECUTED with a reason.
- [ ] **Step 4:** Write the checklist: download the ARM64 ZIP; the SmartScreen "More info → Run anyway" step; Windows camera and microphone privacy settings ("Let desktop apps access your camera"); the Plan 2 edge cases (mid-play 2×, cold start, device change, discard, close while recording); the report template.
- [ ] **Step 5:** Update STATUS (package hashes, gates), PLATFORM_SUPPORT (Windows rows: simulated-tested) and the execution plan. Commit `docs: Windows hardware test kit and status`.

---

## Final checks (after Task 7)

- Windows x64 (VM):
  - `cargo test --workspace`;
  - clippy (both feature sets) `-D warnings`;
  - `cargo deny check`;
  - the stage selftest 3×;
  - WebDriver 3×;
  - packages rebuilt with their checks passing.
- Windows ARM64: release build and both packages, with static checks passing.
- Linux (LXC): every Plan 2 gate (workspace, clippy ×2, fmt, deny, svelte-check, vitest, Playwright, WebDriver 3×, `package-linux.sh`, `hw-test-linux.sh --test-devices`).
- Then the whole-branch review by a fresh reviewer, one fix pass, and a PR to `main`.
