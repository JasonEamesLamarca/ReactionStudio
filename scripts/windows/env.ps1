# Build environment for ReactionStudio on Windows (lab VM and local builds).
# Usage: . scripts\windows\env.ps1 -Arch x86_64|aarch64 [-FfmpegRoot C:\work\ffmpeg]
# FFmpeg comes from scripts/build-ffmpeg-windows.sh, unpacked to <FfmpegRoot>\<arch>.
param(
  [ValidateSet('x86_64', 'aarch64')][string]$Arch = 'x86_64',
  [string]$FfmpegRoot = 'C:\work\ffmpeg'
)
$ff = Join-Path $FfmpegRoot $Arch
if (-not (Test-Path (Join-Path $ff 'lib\avcodec.lib'))) { throw "no FFmpeg build for $Arch in $ff" }
$env:FFMPEG_DIR = $ff
$llvm = 'C:\Program Files\LLVM\bin'
if (-not (Test-Path (Join-Path $llvm 'libclang.dll'))) { throw "LLVM (libclang for bindgen) not found in $llvm" }
$env:LIBCLANG_PATH = $llvm
# tests and the CLI run against the x64 FFmpeg DLLs (the lab cannot run ARM64)
$env:PATH = (Join-Path $FfmpegRoot 'x86_64\bin') + ';' + $llvm + ';' + $env:PATH
# test-only tools: eSpeak NG synthesises speech for the transcription tests
$espeak = 'C:\Program Files\eSpeak NG'
if (Test-Path (Join-Path $espeak 'espeak-ng.exe')) { $env:PATH = $espeak + ';' + $env:PATH }
# C/C++ dependencies use the static C runtime, like the Rust code (.cargo/config.toml, +crt-static).
# whisper-rs-sys passes CMAKE_* variables to CMake as -D definitions. whisper.cpp asks for CMake
# 3.5, which would leave CMP0091 OLD and ignore CMAKE_MSVC_RUNTIME_LIBRARY; and in debug builds it
# builds the Release configuration while the cmake crate puts -MT only in the RelWithDebInfo
# flags, so without these the objects use /MD and the link fails (LNK2019 __imp_*).
$env:CMAKE_POLICY_DEFAULT_CMP0091 = 'NEW'
$env:CMAKE_MSVC_RUNTIME_LIBRARY = 'MultiThreaded'
# ARM64 C/C++ dependencies (whisper.cpp) build with clang-cl and Ninja; x64 keeps MSVC
$env:CMAKE_TOOLCHAIN_FILE_aarch64_pc_windows_msvc = (Join-Path $PSScriptRoot 'clang-cl-arm64.cmake')
$env:CMAKE_GENERATOR_aarch64_pc_windows_msvc = 'Ninja'
# Whisper (ggml) CPU options: keep the Windows builds as they have always been. .cargo/config.toml
# [env] turns GGML_NATIVE off and picks an SSE4.2 + AVX + F16C baseline, which the Linux packages
# need (there NATIVE means -march=native). With MSVC, NATIVE=ON adds no instruction-set flags at
# all (x64: plain SSE2; checked in the lab VM, CMakeCache GGML_AVX, AVX2, SSE42, BMI2 all OFF), so
# nothing has to change here, and a variable already set wins over [env]. Moving Windows x64 to
# the AVX baseline would be faster but is a separate decision (it raises the minimum processor).
# x64 only: the ARM64 cross-build has always had NATIVE off (ggml turns it off when cross-compiling),
# which is what [env] gives; ON there adds -mcpu=native and the build fails.
if ($Arch -eq 'x86_64') { $env:GGML_NATIVE = 'ON' } else { Remove-Item Env:\GGML_NATIVE -ErrorAction SilentlyContinue }
$env:RS_TARGET = if ($Arch -eq 'aarch64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
