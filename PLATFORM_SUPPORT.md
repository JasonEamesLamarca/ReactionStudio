# Platform support

Status words: **implemented** (code exists), **lab-tested** (automated tests pass in a lab-host lab
environment), **hardware-tested** (run on a real device with real camera/microphone),
**not started**.

| Platform | Component | Status |
|---|---|---|
| Linux x86-64 | Headless engine + `reactionstudio` CLI | Implemented, lab-tested (Debian 13). Live capture (`session record --live`, `devices list`) is implemented; lab tests use the test-pattern camera and a virtual microphone. **Not hardware-tested.** |
| Linux x86-64 | Desktop app (Tauri) | Implemented, lab-tested (Debian 13, Xvfb): back-end command tests, UI unit and browser tests, and a WebDriver end-to-end session (record with player actions, export, sync check) with test devices. `.deb` and `.AppImage` packages carry our FFmpeg + x264 libraries. **Not hardware-tested** (linux-laptop checklist: `docs/testing/hardware-test-linux.md`). |
| Windows x86-64 | Engine, CLI, app | Implemented, lab-tested (Windows 11 VM): workspace tests, app command tests, the native video stage self-test. Per-user NSIS installer and portable ZIP (FFmpeg + x264 DLLs inside, static Visual C++ runtime) installed, run and uninstalled as a standard user. **Not hardware-tested.** |
| Windows ARM64 | Engine, CLI, app | Implemented, cross-built only: the installer and portable ZIP pass the static package check (every binary ARM64, every DLL present). **Never run**: the lab has no ARM64 Windows machine; first run on winarm-laptop. |
| macOS | Engine, CLI, app | Not started; built only on GitHub Actions macOS runners, no hardware available |
| Android | App | Not started (Plan 4) |
| iOS | App | Not started (Plan 4); GPL-3.0 rules out App Store/TestFlight distribution (ADR-0001) |

Known platform-specific gaps in the CLI:
- `diagnostics` reports free disk space only on Unix and memory only on Linux (`null` elsewhere).
- The render benchmark (`reactionstudio benchmark render`) measures peak RSS with `wait4`
  and runs on Unix only.

Known gaps in the Linux app:
- Side-by-side layout is previewed as picture-in-picture and not exported yet (exit 3 in the CLI).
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
- The preview stage is a native child window above the WebView2 (ADR-0005); tested in a VM with no
  GPU and no camera.
