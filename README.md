# ReactionStudio

Record your reaction to a video: the camera and microphone are captured while the video plays, every
play, pause, seek and speed change is journaled, and the result is exported as

- `reaction.mp4`: your camera and voice;
- `combined.mp4`: the video exactly as you watched it, your camera picture-in-picture, and three
  audio tracks (video, commentary, both mixed with the video ducked under your voice; track 3 plays
  by default), with optional subtitles from local Whisper transcription.

Licence: GPL-3.0-or-later, built with a GPL FFmpeg + x264 (`docs/adr/0001-licence-gpl3-with-x264.md`).
Status per platform: `PLATFORM_SUPPORT.md`. Command line: `docs/cli.md`.

## Build and run (Linux)

Needs Rust (see `rust-toolchain.toml`), Node 20 or newer, the Tauri Linux dependencies
(`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `libasound2-dev`, `pkg-config`, a C
toolchain), and our FFmpeg build:

```sh
scripts/build-ffmpeg.sh                 # GPL FFmpeg + x264 into /opt/rs-ffmpeg (pinned sources)
export PKG_CONFIG_PATH=/opt/rs-ffmpeg/lib/pkgconfig LD_LIBRARY_PATH=/opt/rs-ffmpeg/lib

cargo test --workspace                  # engine, CLI and app back end
cargo run -p rs-cli -- --help           # the `reactionstudio` command line

cd apps/desktop && npm ci
npx tauri dev                           # the desktop app
npm test && npx playwright test         # UI unit and browser tests
```

Packages (`.deb` and `.AppImage`, with our FFmpeg libraries inside): `scripts/package-linux.sh`.
End-to-end test of the built app under Xvfb: `apps/desktop/e2e/README.md`.

Test devices for development without a camera: `RS_TEST_DEVICES=1` lists a test-pattern camera and a
barcode camera (for sync checks) in the app; the CLI accepts `--camera test`.
