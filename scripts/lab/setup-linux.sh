#!/usr/bin/env bash
# Idempotent dev setup for a lab-host lab `linux` environment (Debian/Ubuntu).
# Package caches are configured by the lab at provision time (env vars / apt proxy); nothing is hard-coded here.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
SUDO=""; [ "$(id -u)" -ne 0 ] && SUDO="sudo"
$SUDO apt-get update -q
$SUDO apt-get install -y -q --no-install-recommends \
  build-essential clang libclang-dev cmake pkg-config nasm git curl ca-certificates xz-utils gnupg \
  libssl-dev espeak-ng
# Desktop app (Plan 2): Tauri build deps; virtual microphone for tests (private PulseAudio null
# sink via the ALSA pulse plugin); WebDriver end-to-end (webkit2gtk-driver, Xvfb, ImageMagick for
# screenshots); packaging (patchelf, file).
$SUDO apt-get install -y -q --no-install-recommends \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev libayatana-appindicator3-dev \
  libxdo-dev libasound2-dev \
  pulseaudio pulseaudio-utils alsa-utils libasound2-plugins \
  webkit2gtk-driver xvfb xauth imagemagick patchelf file
if ! command -v rustup >/dev/null 2>&1 && [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh
  sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain stable -c rustfmt,clippy
fi
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"  # lab images may install rustup system-wide
rustup show active-toolchain 2>/dev/null || true
rustup component add rustfmt clippy 2>/dev/null || true
cargo --version; clang --version | head -1; cmake --version | head -1
# Cargo tools used by the gates and the end-to-end test
for tool in cargo-deny tauri-driver; do
  command -v "$tool" >/dev/null 2>&1 || cargo install --locked "$tool"
done
# Node 20+ must already be installed (the lab image has v26). Then, in apps/desktop:
#   npm ci && npx playwright install --with-deps chromium
