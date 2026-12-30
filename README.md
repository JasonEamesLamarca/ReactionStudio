# ReactionStudio

Record your reaction to a video: the camera and microphone are captured while the video plays, every
play, pause, seek and speed change is journaled, and the result is exported as

- `reaction.mp4`: your camera and voice;
- `combined.mp4`: the video exactly as you watched it, your camera picture-in-picture, and three
  audio tracks (first and played by default: your voice with the video's sound kept in the
  background and lowered further while you speak; then the video's sound alone; then your voice
  alone), with optional subtitles from local Whisper transcription.

Also:
- one window with a menu bar (File, Edit, View, Record, Jobs, Options, Help) that opens on the last
  project, or on an empty video area; File › New… is a short wizard (video, camera and microphone
  check, create), File › Open recent lists the last projects; the panels Recording, Layout, Audio
  mix, Subtitles, Export and Jobs sit in a drawer under the video
  (`docs/adr/0010-one-window-native-menu.md`);
- an audio mixer: the original's level, your voice's level, how far the original drops while you
  speak and the mix's loudness, plus fades and the peak ceiling in advanced mode; **Listen** plays a
  few seconds of your latest recording with the current settings (mix, voice only or original only);
- your voice cleaned up when exporting (on by default, each step can be turned off): echo of the
  video removed using the sound the player actually played, background noise reduced, rumble
  filtered, the level evened out (automatic gain and a compressor), an optional EQ; the microphone
  recording itself is never changed. Clipping is shown while recording and reported in the export;
  if echo stays in the voice the app recommends headphones (`docs/adr/0011-audio-processing-offline.md`);
- transcription starts by itself when a recording stops (can be turned off);
- the app measures how fast the computer runs each speech model and recommends one; "Automatic" in
  Settings uses it, and `reactionstudio models` lists, recommends, installs (also from local files,
  for machines without internet) and removes models (`docs/cli.md`);
- layouts: picture-in-picture (rectangle, rounded or circle, with border, shadow, and camera zoom and
  pan; saved as presets), side by side and split screen;
- a subtitle editor: edit, split, merge and retime cues, find and replace, set the language and the
  style; export as a subtitle track, painted into the picture (for players that draw a track badly),
  SRT, VTT or ASS, and edits survive re-transcription; the language you speak can be set up front
  (new-project wizard, Settings) instead of being detected;
- by default the first hardware video encoder that works on the machine (NVENC, VAAPI, AMF, Media
  Foundation), else x264; x264 or a named encoder can be chosen;
- projects can be duplicated, archived to a zip (with or without the original video) and restored.

Licence: GPL-3.0-or-later, built with a GPL FFmpeg + x264 (`docs/adr/0001-licence-gpl3-with-x264.md`).
Status per platform: `PLATFORM_SUPPORT.md`. Command line: `docs/cli.md`.

## Build and run (Linux)

Needs Rust (see `rust-toolchain.toml`), Node 20 or newer, the Tauri Linux dependencies
(`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `libasound2-dev`, `pkg-config`, a C
toolchain), and our FFmpeg build:

```sh
scripts/build-ffmpeg.sh                 # GPL FFmpeg + x264 into /opt/rs-ffmpeg (pinned sources)
                                        # (VA-API is compiled against a pinned libva 2.20 in /opt/rs-libva)
export PKG_CONFIG_PATH=/opt/rs-ffmpeg/lib/pkgconfig LD_LIBRARY_PATH=/opt/rs-ffmpeg/lib

cargo test --workspace                  # engine, CLI and app back end
cargo run -p rs-cli -- --help           # the `reactionstudio` command line

cd apps/desktop && npm ci
npx tauri dev                           # the desktop app
npm test && npx playwright test         # UI unit and browser tests
```

Packages (`.deb` and `.AppImage`, with our FFmpeg libraries inside): `scripts/package-linux.sh`.
End-to-end test of the built app under Xvfb: `apps/desktop/e2e/README.md`.

## Build (Windows x64 and ARM64)

FFmpeg + x264 for Windows are cross-built on Linux with llvm-mingw
(`scripts/build-ffmpeg-windows.sh <x86_64|aarch64> <out>`, ADR-0007) and unpacked on the Windows
machine to `C:\work\ffmpeg\<x86_64|aarch64>`. The Windows machine needs Rust with the
`*-pc-windows-msvc` targets, Visual Studio Build Tools (MSVC, Windows SDK, and the ARM64 tools for
ARM64), LLVM (libclang; clang-cl and Ninja for ARM64), and Node 20 or newer. Then, in PowerShell:

```powershell
. .\scripts\windows\env.ps1 -Arch x86_64      # FFMPEG_DIR, libclang, the FFmpeg DLLs on PATH
cargo test --workspace
.\scripts\package-windows.ps1 -Arch x64        # or -Arch arm64
```

`package-windows.ps1` writes `ReactionStudio_<version>_<arch>-setup.exe` (installs for the current
user into `%LOCALAPPDATA%\ReactionStudio`, no administrator needed) and
`ReactionStudio_<version>_<arch>-portable.zip`, and fails unless every DLL the programs need is in
the package or part of Windows. The Visual C++ runtime is linked statically, so nothing else needs
installing. The packages are not code-signed: Windows SmartScreen warns on first start
("Windows protected your PC"); choose **More info → Run anyway**.

Test devices for development without a camera: `RS_TEST_DEVICES=1` lists a test-pattern camera and a
barcode camera (for sync checks) in the app; the CLI accepts `--camera test`.
