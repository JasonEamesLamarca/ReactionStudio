# Platform support

Status words: **implemented** (code exists), **lab-tested** (automated tests pass in a lab-host lab
environment), **hardware-tested** (run on a real device with real camera/microphone),
**not started**.

| Platform | Component | Status |
|---|---|---|
| Linux x86-64 | Headless engine + `reactionstudio` CLI | Implemented, lab-tested (Debian 13), **simulated devices only**. No real camera or microphone capture yet. |
| Linux x86-64 | Desktop app (Tauri) | Not started (Plan 2) |
| Windows x86-64 / ARM64 | Engine, CLI, app | Not started (Plan 3); the engine is written to be portable but has not been built on Windows |
| macOS | Engine, CLI, app | Not started; built only on GitHub Actions macOS runners, no hardware available |
| Android | App | Not started (Plan 4) |
| iOS | App | Not started (Plan 4); GPL-3.0 rules out App Store/TestFlight distribution (ADR-0001) |

Known platform-specific gaps in the CLI:
- `diagnostics` reports free disk space only on Unix and memory only on Linux (`null` elsewhere).
- The render benchmark (`cargo bench -p rs-cli --bench render`) measures peak RSS with `wait4`
  and runs on Unix only.

Spec §20: simulated tests are not proof of real-device behaviour. Real capture on the two test
laptops (Linux linux-laptop, Windows ARM64 winarm-laptop) happens once the desktop app records from devices.
