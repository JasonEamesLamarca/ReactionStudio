# End-to-end test (Linux, Xvfb)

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
