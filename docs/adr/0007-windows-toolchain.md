# ADR-0007: Windows builds: FFmpeg cross-built with llvm-mingw, app built with MSVC

- Status: Accepted (2026-12-16)

## Context
Plan 3 builds the app for Windows x64 and ARM64 (spec §1, §21). The app links our GPL FFmpeg 9.1
+ x264 build (ADR-0001) through `ffmpeg-next`. The lab has a Windows x64 VM (MSVC Build Tools,
Windows SDK 10.0.26100) and a Linux LXC that already builds FFmpeg from pinned sources. There is
no ARM64 Windows machine in the lab.

## Decision
- **FFmpeg + x264** are cross-built on the Linux LXC with llvm-mingw (release 20261215, UCRT,
  SHA-256 checked) by `scripts/build-ffmpeg-windows.sh <x86_64|aarch64>`. The script uses the same
  pinned sources (`scripts/ffmpeg-sources.sha256`) and configure flags as Linux (`--enable-gpl`,
  libx264, shared, no `--enable-nonfree`).
  - FFmpeg's own build writes MSVC import libraries (`avcodec.lib` and the rest) with llvm-dlltool.
  - The DLLs import only Windows system DLLs, the UCRT (`api-ms-win-crt-*`), each other, and, for
    `avfilter` only, llvm-mingw's `libc++.dll` and `libunwind.dll`. The script ships those two
    (Apache-2.0 WITH LLVM-exception).
- **The Rust app and CLI** build with the MSVC targets `x86_64-pc-windows-msvc` and
  `aarch64-pc-windows-msvc` in the Windows VM.
  - They link FFmpeg through those import libraries (`FFMPEG_DIR`) and generate bindings with the
    VM's LLVM libclang.
  - ARM64 is cross-compiled from the x64 VM with the MSVC ARM64 build tools.
  - The environment is set by `scripts/windows/env.ps1`.
- **whisper.cpp on ARM64** refuses MSVC ("MSVC is not supported for ARM, use clang", in ggml). For
  `aarch64-pc-windows-msvc` only:
  - C and C++ dependencies build with clang-cl through `scripts/windows/clang-cl-arm64.cmake` and
    Ninja, selected with the target-scoped `CMAKE_TOOLCHAIN_FILE_*` and `CMAKE_GENERATOR_*`
    variables that the cmake crate reads;
  - `/EHsc` is added there because the cmake crate's flags replace CMake's MSVC default.
  - x64 keeps MSVC.
- **Fallback** (not needed): MSYS2 with FFmpeg's `--toolchain=msvc` inside the VM.

## Consequences
- One place (the Linux LXC) builds FFmpeg for Linux and both Windows architectures from the same
  pinned sources. The Windows VM needs no MSYS2.
- MSVC-built binaries would import `VCRUNTIME140.dll` and, through whisper.cpp, `MSVCP140.dll`.
  Instead the C/C++ runtime is linked statically (`.cargo/config.toml`, `+crt-static` for both
  Windows targets; the cmake and cc crates follow it), so the packages need no Visual C++
  Redistributable, which a per-user install could not install without administrator rights.
  `scripts/package-windows.ps1` fails if any binary still imports them.
- ARM64 binaries are built and checked statically only; they first run on winarm-laptop.

## Evidence (lab, 2026-12-16)
- FFmpeg cross-builds for x86_64 and aarch64: exit 0. `llvm-objdump -f` gives `coff-x86-64` and
  `coff-arm64`, and the import lists were checked.
- Windows x64 VM:
  - `cargo test -p rs-core -p rs-media` passes;
  - `linked_ffmpeg_matches_bindings` passes, so the DLLs loaded at run time match the bindings;
  - `cargo build -p rs-transcribe` (whisper.cpp with MSVC) exit 0.
- ARM64 cross-build of `rs-cli` and `rs-transcribe`: exit 0. `dumpbin /headers` gives
  `AA64 machine (ARM64)`.
