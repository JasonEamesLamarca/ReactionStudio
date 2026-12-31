#!/usr/bin/env bash
# Build the Linux packages (.deb and .AppImage) of the desktop app.
#
# The app and the `reactionstudio` CLI link our own GPL FFmpeg + x264 build (scripts/build-ffmpeg.sh,
# ADR-0001), whose library versions distributions do not ship. Both packages therefore carry those
# libraries in /usr/lib/reactionstudio, and the binaries find them through an rpath
# ($ORIGIN/../lib/reactionstudio). The .deb also installs the CLI as /usr/bin/reactionstudio.
#
# Usage: scripts/package-linux.sh            (FFMPEG_DIR defaults to /opt/rs-ffmpeg)
# Output: target/release/bundle/{deb,appimage}/…, plus a check that the unpacked .deb runs without
# LD_LIBRARY_PATH. Writes only under target/.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
ffmpeg=${FFMPEG_DIR:-/opt/rs-ffmpeg}
[ -d "$ffmpeg/lib" ] || { echo "no FFmpeg build in $ffmpeg (see scripts/build-ffmpeg.sh)" >&2; exit 1; }
export PKG_CONFIG_PATH="$ffmpeg/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
# linuxdeploy (AppImage) resolves libraries with ldd
export LD_LIBRARY_PATH="$ffmpeg/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
# shellcheck disable=SC2016 # $ORIGIN is for the dynamic linker, not the shell
export RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN/../lib/reactionstudio'

cd "$root"
cargo build --release -p rs-cli

# The libraries, copied under their sonames, find each other through $ORIGIN (a binary's rpath
# covers only its own direct dependencies, e.g. not libavcodec's libx264). The build in $ffmpeg is
# not modified.
command -v patchelf > /dev/null || { echo "patchelf is needed (apt install patchelf)" >&2; exit 1; }
stage=target/package/lib
rm -rf "$stage" && mkdir -p "$stage"
for f in "$ffmpeg"/lib/lib*.so.*; do
  name=$(basename "$f")
  [[ $name =~ ^lib[a-z0-9]+\.so\.[0-9]+$ ]] || continue   # sonames only: libavutil.so.61
  cp -L "$f" "$stage/$name"
  # shellcheck disable=SC2016
  patchelf --set-rpath '$ORIGIN' "$stage/$name"
done

# Package files: the libraries, the CLI, and the licence notes.
overlay=target/package/tauri.linux.json
python3 - "$root/$stage" "$root" > "$overlay" <<'EOF'
import json, os, sys
lib, root = sys.argv[1], sys.argv[2]
files = {f"/usr/lib/reactionstudio/{n}": os.path.join(lib, n) for n in sorted(os.listdir(lib))}
doc = "/usr/share/doc/reactionstudio"
files[f"{doc}/LICENSE"] = os.path.join(root, "LICENSE")
files[f"{doc}/ffmpeg-x264-sources.txt"] = os.path.join(root, "scripts", "ffmpeg-sources.sha256")
files[f"{doc}/THIRD-PARTY.md"] = os.path.join(root, "docs", "third-party.md")
appimage = dict(files)
files["/usr/bin/reactionstudio"] = os.path.join(root, "target", "release", "reactionstudio")
print(json.dumps({"bundle": {"linux": {
    "deb": {"files": files, "depends": ["libasound2t64 | libasound2", "liblzma5", "zlib1g", "libva2 (>= 2.20)", "libva-drm2 (>= 2.20)"]},
    "appimage": {"files": appimage},
}}}, indent=2))
EOF
echo "package files:"; grep -o '"/usr/[^"]*"' "$overlay" | sed 's/^/  /'

(cd apps/desktop && npx tauri build -c "$root/$overlay")

deb=$(ls -t target/release/bundle/deb/*.deb | head -1)
app=$(ls -t target/release/bundle/appimage/*.AppImage | head -1)

# The unpacked .deb must run with no help from this machine's FFmpeg.
check="$root/target/package/deb-root"
rm -rf "$check" && mkdir -p "$check"
dpkg-deb -x "$deb" "$check"
missing=$(env -u LD_LIBRARY_PATH ldd "$check/usr/bin/reactionstudio-app" "$check/usr/bin/reactionstudio" | grep 'not found' || true)
[ -z "$missing" ] || { echo "unresolved libraries in the .deb:"; echo "$missing"; exit 1; }
ours='lib(avcodec|avdevice|avfilter|avformat|avutil|swresample|swscale|x264)\.so'
for b in reactionstudio-app reactionstudio; do
  env -u LD_LIBRARY_PATH ldd "$check/usr/bin/$b" | grep -E "$ours" \
    | grep -v "=> $check/usr/bin/../lib/reactionstudio/" && { echo "$b loads FFmpeg from outside the package"; exit 1; }
done
env -u LD_LIBRARY_PATH "$check/usr/bin/reactionstudio" --json diagnostics > target/package/diagnostics.json
echo "unpacked .deb: libraries resolve inside the package; reactionstudio diagnostics ran"
# Nothing in the .deb may need a newer libva than its Depends line says (Ubuntu 24.04 has 2.20).
"$root/scripts/check-libva-symbols.sh" "$check/usr/bin" "$check/usr/lib/reactionstudio"
# Whisper must not be compiled for this machine's CPU (transcription would crash on older ones).
"$root/scripts/check-whisper-cpu.sh" "$root/target/release"

# The same for the AppImage (unpacked; running it needs FUSE).
rm -rf target/package/squashfs-root
(cd target/package && "$root/$app" --appimage-extract > /dev/null)
inner=$(find "$root/target/package/squashfs-root" -path '*/usr/bin/reactionstudio-app' | head -1)
[ -n "$inner" ] || { echo "no reactionstudio-app inside the AppImage"; exit 1; }
missing=$(env -u LD_LIBRARY_PATH ldd "$inner" | grep 'not found' || true)
[ -z "$missing" ] || { echo "unresolved libraries in the AppImage:"; echo "$missing"; exit 1; }
env -u LD_LIBRARY_PATH ldd "$inner" | grep -E "$ours" | grep -v "=> $root/target/package/squashfs-root/" \
  && { echo "the AppImage loads FFmpeg from outside itself"; exit 1; }
echo "unpacked AppImage: libraries resolve inside it"

echo "packages:"
for f in "$deb" "$app"; do
  printf '  %s  %s bytes  sha256 %s\n' "$f" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"
done
