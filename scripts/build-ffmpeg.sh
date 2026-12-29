#!/usr/bin/env bash
# Build GPL FFmpeg 9.1 + x264 (ADR-0001) with NVENC and VA-API (ADR-0008). Never --enable-nonfree.
# VA-API is compiled against the pinned libva 2.20 (scripts/build-libva.sh, in LIBVA_DIR, default
# /opt/rs-libva), not the build system's newer libva-dev, so the libraries also run on Ubuntu 24.04.
# Usage: scripts/build-ffmpeg.sh [prefix]   (default /opt/rs-ffmpeg)
set -euo pipefail
PREFIX="${1:-/opt/rs-ffmpeg}"
HERE="$(cd "$(dirname "$0")" && pwd)"
SUMS="$HERE/ffmpeg-sources.sha256"
X264_COMMIT="$(sed -n 's/^X264_COMMIT=//p' "$SUMS")"
WORK="${WORK:-/tmp/rs-ffmpeg-build}"; mkdir -p "$WORK"; cd "$WORK"
JOBS="$(nproc)"
SUDO=""; [ "$(id -u)" -ne 0 ] && SUDO="sudo"
$SUDO mkdir -p "$PREFIX"; $SUDO chown "$(id -u):$(id -g)" "$PREFIX"
LIBVA="${LIBVA_DIR:-/opt/rs-libva}"

# libva 2.20.0 (pinned tarball) into its own prefix: compile-time only, never packaged
WORK="$WORK" "$HERE/build-libva.sh" "$LIBVA"

# x264 (pinned commit)
if [ ! -d x264 ]; then git clone -q https://code.videolan.org/videolan/x264.git; fi
git -C x264 fetch -q origin "$X264_COMMIT" 2>/dev/null || true
git -C x264 checkout -q "$X264_COMMIT"
[ "$(git -C x264 rev-parse HEAD)" = "$X264_COMMIT" ] || { echo "x264 commit mismatch" >&2; exit 1; }
( cd x264 && ./configure --prefix="$PREFIX" --enable-shared --enable-pic --disable-cli && make -j"$JOBS" && make install )

# nv-codec-headers (pinned commit, MIT) into the prefix: ffnvcodec.pc + headers
NVCODEC_COMMIT="$(sed -n 's/^NVCODEC_COMMIT=//p' "$SUMS")"
[ -d nv-codec-headers ] || git clone -q https://github.com/FFmpeg/nv-codec-headers.git
git -C nv-codec-headers fetch -q origin 2>/dev/null || true
git -C nv-codec-headers checkout -q -f "$NVCODEC_COMMIT"
[ "$(git -C nv-codec-headers rev-parse HEAD)" = "$NVCODEC_COMMIT" ] || { echo "nv-codec-headers commit mismatch" >&2; exit 1; }
make -C nv-codec-headers PREFIX="$PREFIX" install >/dev/null

# FFmpeg (sha256-pinned tarball)
[ -f ffmpeg-9.1.tar.xz ] || curl -sSfLO https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
grep -E '^[0-9a-f]{64}  ffmpeg-9.1.tar.xz$' "$SUMS" | sha256sum -c -
rm -rf ffmpeg-9.1 && tar xf ffmpeg-9.1.tar.xz
cd ffmpeg-9.1
# PKG_CONFIG_PATH is searched before the system directories, so libva and libva-drm come from $LIBVA
PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig:$LIBVA/lib/pkgconfig" ./configure --prefix="$PREFIX" \
  --enable-gpl --enable-libx264 --enable-shared --disable-static --disable-doc \
  --disable-debug --enable-pic --extra-ldflags="-Wl,-rpath,$PREFIX/lib" \
  --enable-ffnvcodec --enable-nvenc --enable-vaapi
grep -q 'CONFIG_NONFREE 0' config.h || { echo "nonfree enabled?!" >&2; exit 1; }
for e in H264_NVENC H264_VAAPI; do
  grep -q "CONFIG_${e}_ENCODER 1" config_components.h || { echo "$e encoder not configured" >&2; exit 1; }
done
grep -q -- "-I$LIBVA/include" ffbuild/config.mak || { echo "FFmpeg was not configured with libva from $LIBVA" >&2; exit 1; }
make -j"$JOBS" && make install
LIBVA_DIR="$LIBVA" "$HERE/check-libva-symbols.sh" "$PREFIX/lib"
echo "export PKG_CONFIG_PATH=$PREFIX/lib/pkgconfig\${PKG_CONFIG_PATH:+:\$PKG_CONFIG_PATH}
export LD_LIBRARY_PATH=$PREFIX/lib\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}
export PATH=$PREFIX/bin:\$PATH" | $SUDO tee /etc/profile.d/rs-ffmpeg.sh >/dev/null
"$PREFIX/bin/ffmpeg" -hide_banner -version | head -1
