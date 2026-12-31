# Building ReactionStudio from source

Most people should install a package from the
[releases page](https://github.com/JasonEamesLamarca/ReactionStudio/releases); see the
[user guide](user-guide.md). This page is for building it yourself.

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
