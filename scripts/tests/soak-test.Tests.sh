#!/usr/bin/env bash
# Checks scripts/soak-test.sh against a stub `reactionstudio` (Plan 4 Task 5): a recording process
# whose memory grows by about 1 MiB per sample must give `| FAIL | memory bounded |` and exit 1;
# the same stub with flat memory must give `| PASS | memory bounded |`.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
stub="$tmp/reactionstudio"
cat > "$stub" <<'STUB'
#!/usr/bin/env bash
# canned answers; `session record` becomes a python process that holds (and grows) memory
shift  # --json
case "$1 ${2:-}" in
  "project create") mkdir -p "$3"; echo '{"id":"p1"}' ;;
  "session record")
    exec python3 -c '
import json, os, sys, time
grow = os.environ.get("STUB_GROW") == "1"
end = time.time() + float(sys.argv[1])
hold = []
while time.time() < end:
    if grow:
        hold.append(bytearray(1024 * 1024))   # touched: counts in RSS
        for i in range(0, len(hold[-1]), 4096):
            hold[-1][i] = 1
    time.sleep(0.2)
print(json.dumps({"session": "s1", "duration_s": float(sys.argv[1]), "live": True,
                  "camera_frames": int(float(sys.argv[1]) * 30), "dropped_frames": 0, "warnings": []}))
' "$STUB_DURATION" ;;
  "render "*) echo '{"session":"s1","warnings":[]}' ;;
  *) echo "stub: $*" >&2; exit 9 ;;
esac
STUB
chmod +x "$stub"
cat > "$tmp/rs-sync-check" <<'STUB'
#!/usr/bin/env bash
echo '{"ok":true}'
STUB
chmod +x "$tmp/rs-sync-check"
touch "$tmp/source.mp4"

run() { # name grow
  set +e
  STUB_GROW=$2 STUB_DURATION=20 RS_CLI=$stub RS_SYNC_CHECK=$tmp/rs-sync-check \
    "$here/../soak-test.sh" --duration 20 --interval 0.2 --warmup 1 \
    --source "$tmp/source.mp4" --out "$tmp/$1" > "$tmp/$1.log" 2>&1
  rc=$?
  set -e
  cat "$tmp/$1.log"
}

run grow 1
grep -q '| FAIL | memory bounded |' "$tmp/grow/soak.md" || { echo "FAIL: growing memory not reported as FAIL"; exit 1; }
[ "$rc" -eq 1 ] || { echo "FAIL: exit status $rc, want 1"; exit 1; }
[ "$(head -1 "$tmp/grow/samples.csv")" = "t,rss_mib,cpu_pct,free_disk_mib" ] || { echo "FAIL: samples.csv header"; exit 1; }
[ "$(wc -l < "$tmp/grow/samples.csv")" -ge 20 ] || { echo "FAIL: too few samples"; exit 1; }

run flat 0
grep -q '| PASS | memory bounded |' "$tmp/flat/soak.md" || { echo "FAIL: flat memory not reported as PASS"; exit 1; }
echo "PASS: growing memory is a FAIL (exit 1), flat memory is a PASS"
