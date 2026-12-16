# End-to-end test (Linux under Xvfb; Windows)

`specs/full-session.spec.ts` drives the built app through
[tauri-driver](https://tauri.app/develop/tests/webdriver/) and WebKitWebDriver: it creates a
project from a 20 s barcode + tone source, records with the barcode test camera and the virtual
microphone while playing, pausing, seeking and changing speed, exports reaction + combined, and
checks the journal, the audio tracks of `combined.mp4`, that the stage showed the video, and sync
(`rs-sync-check`).

It touches nothing of the user's: HOME and the XDG folders point to a fresh temporary directory,
and the test devices exist only because `RS_TEST_DEVICES=1` is set.

## Needs

- Debian/Ubuntu packages: `webkit2gtk-driver xvfb imagemagick pulseaudio pulseaudio-utils libasound2-plugins alsa-utils`
- `cargo install tauri-driver --locked` (or set `TAURI_DRIVER` to its path)
- `npm ci` in `apps/desktop`

## Run (from `apps/desktop`)

```sh
cargo build -p rs-e2e -p rs-cli          # rs-fixture, rs-test-mic, rs-sync-check, reactionstudio
npx tauri build --debug --no-bundle      # target/debug/reactionstudio-app
xvfb-run -a npx wdio run e2e/wdio.conf.ts
```

## Windows (x64)

The same spec runs on Windows through `tauri-driver` and Microsoft Edge WebDriver, in an
interactive desktop session (the stage check grabs the screen).

- `msedgedriver.exe` of **exactly** the installed WebView2 Runtime version (a mismatch makes the
  session hang), from Microsoft's Edge WebDriver download; set `MSEDGEDRIVER` to its path.
  The WebView2 version is the `pv` value under
  `HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`.
- `cargo install tauri-driver --locked` (or set `TAURI_DRIVER`).
- The FFmpeg DLLs on `PATH` (`. .\scripts\windows\env.ps1 -Arch x86_64`).

```powershell
cargo build -p rs-e2e -p rs-cli          # rs-fixture, rs-sync-check, rs-screen-contrast, reactionstudio
npx tauri build --debug --no-bundle
npx wdio run e2e/wdio.conf.ts
```

Differences from Linux: the microphone is the software test microphone (`test`, listed with
`RS_TEST_DEVICES=1`), and the stage check uses `rs-screen-contrast` (GDI) instead of ImageMagick.
Only the project index is redirected to the temporary folder (`LOCALAPPDATA`): the app's settings,
its WebView2 data and its projects (`Videos\ReactionStudio`) follow the Windows known folders,
which no environment variable redirects. Run it as a throwaway user. The run's own project
(`E2E-<random>`) is deleted afterwards (keep it with `RS_E2E_KEEP=1`).
