#!/usr/bin/env bash
# Build the pinned libva 2.20.0 (MIT) into its own prefix, for FFmpeg to compile against.
#
# Why: FFmpeg picks VA-API calls from the libva headers it is compiled with. With the build
# system's libva 2.22 it calls vaMapBuffer2 (new in 2.21), and the packaged libavutil then fails
# on Ubuntu 24.04 / Pop!_OS 24.04 (libva 2.20) with "undefined symbol: vaMapBuffer2". Built against
# 2.20 it uses only calls every later libva 2.x also has. This copy is for compiling and linking
# only: it is not packaged, and at run time the system's libva.so.2 is loaded. DRM only (the app
# opens /dev/dri render nodes), so no libva-x11 or libva-wayland.
# Needs libdrm-dev (scripts/lab/setup-linux.sh).
# Usage: scripts/build-libva.sh [prefix]   (default /opt/rs-libva)
set -euo pipefail
PREFIX="${1:-/opt/rs-libva}"
HERE="$(cd "$(dirname "$0")" && pwd)"
SUMS="$HERE/ffmpeg-sources.sha256"
WORK="${WORK:-/tmp/rs-ffmpeg-build}"; mkdir -p "$WORK"; cd "$WORK"
SUDO=""; [ "$(id -u)" -ne 0 ] && SUDO="sudo"
$SUDO mkdir -p "$PREFIX"; $SUDO chown "$(id -u):$(id -g)" "$PREFIX"

[ -f libva-2.20.0.tar.bz2 ] || curl -sSfLO https://github.com/intel/libva/releases/download/2.20.0/libva-2.20.0.tar.bz2
grep -E '^[0-9a-f]{64}  libva-2.20.0.tar.bz2$' "$SUMS" | sha256sum -c -
rm -rf libva-2.20.0 && tar xf libva-2.20.0.tar.bz2
( cd libva-2.20.0 \
  && ./configure --prefix="$PREFIX" --enable-drm --disable-x11 --disable-glx --disable-wayland \
       --disable-static --disable-docs \
  && make -j"$(nproc)" && make install ) > "$WORK/libva-build.log" 2>&1 \
  || { tail -30 "$WORK/libva-build.log" >&2; exit 1; }
PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" pkg-config --exact-version=1.20.0 libva \
  || { echo "libva in $PREFIX is not VA-API 1.20.0" >&2; exit 1; }
echo "libva 2.20.0 (VA-API $(PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" pkg-config --modversion libva)) in $PREFIX"
