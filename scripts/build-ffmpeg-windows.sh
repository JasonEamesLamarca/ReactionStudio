#!/usr/bin/env bash
# Cross-build GPL FFmpeg 9.1 + x264 for Windows (ADR-0001, ADR-0007) on Linux with llvm-mingw.
# Same pinned sources and configure flags as scripts/build-ffmpeg.sh. Never --enable-nonfree.
# Usage: scripts/build-ffmpeg-windows.sh <x86_64|aarch64> <out dir>
# Needs llvm-mingw on PATH (scripts/lab/setup-linux.sh installs the pinned release).
# Result: <out>/bin/*.dll, ffmpeg.exe, ffprobe.exe; <out>/include; <out>/lib/*.lib (MSVC import
# libraries made by llvm-dlltool, for the *-pc-windows-msvc Rust targets).
set -euo pipefail
ARCH="${1:?arch: x86_64 or aarch64}"; OUT="${2:?out dir}"
case "$ARCH" in x86_64|aarch64) ;; *) echo "unknown arch $ARCH" >&2; exit 2 ;; esac
TRIPLE="$ARCH-w64-mingw32"
command -v "$TRIPLE-clang" >/dev/null || { echo "$TRIPLE-clang not on PATH (llvm-mingw)" >&2; exit 1; }
HERE="$(cd "$(dirname "$0")" && pwd)"
SUMS="$HERE/ffmpeg-sources.sha256"
X264_COMMIT="$(sed -n 's/^X264_COMMIT=//p' "$SUMS")"
WORK="${WORK:-/tmp/rs-ffmpeg-win-$ARCH}"; mkdir -p "$WORK" "$OUT"; cd "$WORK"
OUT="$(cd "$OUT" && pwd)"
JOBS="$(nproc)"

# x264 (pinned commit)
[ -d x264 ] || git clone -q https://code.videolan.org/videolan/x264.git
git -C x264 fetch -q origin "$X264_COMMIT" 2>/dev/null || true
git -C x264 checkout -q -f "$X264_COMMIT"
[ "$(git -C x264 rev-parse HEAD)" = "$X264_COMMIT" ] || { echo "x264 commit mismatch" >&2; exit 1; }
( cd x264 && git clean -qfdx && ./configure --prefix="$OUT" --host="$TRIPLE" --cross-prefix="$TRIPLE-" \
    --enable-shared --disable-cli && make -j"$JOBS" && make install )

# nv-codec-headers (pinned commit, MIT) into the prefix: ffnvcodec.pc + headers
NVCODEC_COMMIT="$(sed -n 's/^NVCODEC_COMMIT=//p' "$SUMS")"
[ -d nv-codec-headers ] || git clone -q https://github.com/FFmpeg/nv-codec-headers.git
git -C nv-codec-headers fetch -q origin 2>/dev/null || true
git -C nv-codec-headers checkout -q -f "$NVCODEC_COMMIT"
[ "$(git -C nv-codec-headers rev-parse HEAD)" = "$NVCODEC_COMMIT" ] || { echo "nv-codec-headers commit mismatch" >&2; exit 1; }
make -C nv-codec-headers PREFIX="$OUT" install >/dev/null

# AMD AMF headers (pinned commit, MIT): only amf/public/include, installed as <prefix>/include/AMF
AMF_COMMIT="$(sed -n 's/^AMF_COMMIT=//p' "$SUMS")"
if [ ! -d amf ]; then
  git clone -q --filter=blob:none --no-checkout https://github.com/GPUOpen-LibrariesAndSDKs/AMF.git amf
  git -C amf sparse-checkout set --no-cone amf/public/include
fi
git -C amf fetch -q --filter=blob:none origin "$AMF_COMMIT" 2>/dev/null || true
git -C amf checkout -q -f "$AMF_COMMIT"
[ "$(git -C amf rev-parse HEAD)" = "$AMF_COMMIT" ] || { echo "AMF commit mismatch" >&2; exit 1; }
rm -rf "$OUT/include/AMF" && mkdir -p "$OUT/include" && cp -r amf/amf/public/include "$OUT/include/AMF"

# FFmpeg (sha256-pinned tarball)
[ -f ffmpeg-9.1.tar.xz ] || curl -sSfLO https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
grep -E '^[0-9a-f]{64}  ffmpeg-9.1.tar.xz$' "$SUMS" | sha256sum -c -
rm -rf ffmpeg-9.1 && tar xf ffmpeg-9.1.tar.xz
cd ffmpeg-9.1
PKG_CONFIG_LIBDIR="$OUT/lib/pkgconfig" ./configure --prefix="$OUT" \
  --enable-cross-compile --target-os=mingw32 --arch="$ARCH" --cross-prefix="$TRIPLE-" \
  --cc="$TRIPLE-clang" --cxx="$TRIPLE-clang++" --pkg-config=pkg-config \
  --enable-gpl --enable-libx264 --enable-shared --disable-static --disable-doc --disable-debug \
  --extra-cflags="-I$OUT/include" --enable-ffnvcodec --enable-nvenc --enable-amf --enable-mediafoundation
grep -q 'CONFIG_NONFREE 0' config.h || { echo "nonfree enabled?!" >&2; exit 1; }
for e in H264_NVENC H264_AMF H264_MF; do
  grep -q "CONFIG_${e}_ENCODER 1" config_components.h || { echo "$e encoder not configured" >&2; exit 1; }
done
make -j"$JOBS" && make install

# llvm-mingw runtime DLLs that some of the binaries import (libc++, libunwind; Apache-2.0 WITH
# LLVM-exception, GPL-3.0 compatible)
RT="$(dirname "$(command -v "$TRIPLE-clang")")/../$TRIPLE/bin"
for dll in libc++.dll libunwind.dll; do cp -f "$RT/$dll" "$OUT/bin/"; done

# MSVC import libraries next to the headers (ffmpeg-sys reads FFMPEG_DIR/lib)
mkdir -p "$OUT/lib"
for lib in "$OUT"/bin/*.lib; do [ -e "$lib" ] && cp -f "$lib" "$OUT/lib/"; done
ls "$OUT"/lib/avcodec.lib >/dev/null || { echo "no MSVC import libraries were made" >&2; exit 1; }
cp "$SUMS" "$OUT/ffmpeg-x264-sources.txt"
echo "built FFmpeg 9.1 + x264 for $TRIPLE in $OUT"
