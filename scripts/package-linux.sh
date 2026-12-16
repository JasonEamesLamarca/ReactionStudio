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

# Package files: the shared libraries under their sonames, the CLI, and the licence notes.
mkdir -p target/package
overlay=target/package/tauri.linux.json
python3 - "$ffmpeg/lib" "$root" > "$overlay" <<'EOF'
import json, os, re, sys
lib, root = sys.argv[1], sys.argv[2]
files = {}
for name in sorted(os.listdir(lib)):
    # sonames only: libavutil.so.61, libx264.so.165 (not the .so dev links or full versions)
    if re.fullmatch(r"lib[a-z0-9]+\.so\.\d+", name):
        files[f"/usr/lib/reactionstudio/{name}"] = os.path.realpath(os.path.join(lib, name))
doc = "/usr/share/doc/reactionstudio"
files[f"{doc}/LICENSE"] = os.path.join(root, "LICENSE")
files[f"{doc}/ffmpeg-x264-sources.txt"] = os.path.join(root, "scripts", "ffmpeg-sources.sha256")
appimage = dict(files)
files["/usr/bin/reactionstudio"] = os.path.join(root, "target", "release", "reactionstudio")
print(json.dumps({"bundle": {"linux": {
    "deb": {"files": files, "depends": ["libasound2t64 | libasound2", "liblzma5", "zlib1g"]},
    "appimage": {"files": appimage},
}}}, indent=2))
EOF
echo "package files:"; grep -o '"/usr/[^"]*"' "$overlay" | sed 's/^/  /'

(cd apps/desktop && npx tauri build -c "$root/$overlay")

deb=$(ls -t target/release/bundle/deb/*.deb | head -1)
app=$(ls -t target/release/bundle/appimage/*.AppImage | head -1)

# The unpacked .deb must run with no help from this machine's FFmpeg.
check=target/package/deb-root
rm -rf "$check" && mkdir -p "$check"
dpkg-deb -x "$deb" "$check"
missing=$(env -u LD_LIBRARY_PATH ldd "$check/usr/bin/reactionstudio-app" "$check/usr/bin/reactionstudio" | grep 'not found' || true)
[ -z "$missing" ] || { echo "unresolved libraries in the .deb:"; echo "$missing"; exit 1; }
for b in reactionstudio-app reactionstudio; do
  env -u LD_LIBRARY_PATH ldd "$check/usr/bin/$b" | grep -E 'libav|libsw|x264' \
    | grep -v "$check/usr/lib/reactionstudio" && { echo "$b loads FFmpeg from outside the package"; exit 1; }
done
env -u LD_LIBRARY_PATH "$check/usr/bin/reactionstudio" --json diagnostics > target/package/diagnostics.json
echo "unpacked .deb: libraries resolve inside the package; reactionstudio diagnostics ran"

echo "packages:"
for f in "$deb" "$app"; do
  printf '  %s  %s bytes  sha256 %s\n' "$f" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"
done
