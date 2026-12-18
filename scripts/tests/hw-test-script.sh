#!/usr/bin/env bash
# Checks scripts/hw-test-linux.sh against a stub `reactionstudio`: a recording whose camera failed
# (warnings, few frames) must be reported as FAIL, not PASS (review I8); a render whose automatic
# encoder is not the first usable hardware encoder must be a FAIL too (Plan 4 Task 6).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
stub="$tmp/reactionstudio"
cat > "$stub" <<'STUB'
#!/usr/bin/env bash
# usage as the real CLI with --json first; canned answers
shift  # --json
case "$1 ${2:-}" in
  "diagnostics "*) echo '{"hw_encoders":[{"name":"h264_nvenc","kind":"Nvenc","usable":true,"detail":""},{"name":"h264_vaapi","kind":"Vaapi","usable":false,"detail":"no render node"},{"name":"libx264","kind":"Software","usable":true,"detail":""}]}' ;;
  "devices list") echo '{"cameras":[{"id":"/dev/video0"}],"mics":[{"id":"alsa:x"}],"warnings":[]}' ;;
  "project create") mkdir -p "$3"; echo '{}' ;;
  "session record") echo '{"session":"s1","duration_s":20.0,"live":true,"camera_frames":31,"dropped_frames":0,"warnings":["camera: unplugged"]}' ;;
  "render "*) echo "{\"session\":\"s1\",\"reaction\":\"$STUB_DIR/r.mp4\",\"combined\":\"$STUB_DIR/c.mp4\",\"subtitles\":false,\"encoder\":\"libx264\"}" ;;
  "media inspect")
    case "$3" in
      *c.mp4) echo '{"streams":[{"kind":"video","default":true},{"kind":"audio","default":true},{"kind":"audio","default":false},{"kind":"audio","default":false}]}' ;;
      *) echo '{"streams":[{"kind":"video","default":true},{"kind":"audio","default":true}]}' ;;
    esac ;;
  *) echo "stub: $*" >&2; exit 9 ;;
esac
STUB
chmod +x "$stub"
touch "$tmp/source.mp4"
set +e
STUB_DIR=$tmp RS_CLI=$stub PATH=/usr/bin:/bin "$here/../hw-test-linux.sh" --duration 20 \
  --source "$tmp/source.mp4" --out "$tmp/out" > "$tmp/log" 2>&1
rc=$?
set -e
cat "$tmp/log"
grep -q '| FAIL | live recording |' "$tmp/out/report.md" || { echo "FAIL: camera failure reported as PASS"; exit 1; }
[ "$rc" -ne 0 ] || { echo "FAIL: exit status 0 with a failed check"; exit 1; }
grep -q '| FAIL | encoder auto |' "$tmp/out/report.md" || { echo "FAIL: libx264 with nvenc usable not reported as FAIL"; exit 1; }
grep -q 'hardware encoders |.*usable: h264_nvenc' "$tmp/out/report.md" || { echo "FAIL: hardware encoders not reported"; exit 1; }
grep -q '| PASS | combined audio | 3 tracks, track 1 default' "$tmp/out/report.md" || { echo "FAIL: mixed track first and default not accepted"; exit 1; }
echo "PASS: failed capture reported as FAIL (exit $rc)"
