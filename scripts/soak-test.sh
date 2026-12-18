#!/usr/bin/env bash
# Long-run (soak) test of a live recording: records with the barcode test camera and the test
# microphone for --duration seconds while sampling the recorder's memory, CPU and free disk, then
# renders the session and checks A/V sync. Simulated devices only (spec §20: not a hardware result).
#
# Usage: scripts/soak-test.sh [--out DIR] [--duration S] [--interval S] [--warmup S] [--source VIDEO]
#   --duration S   recording length (default 7200)
#   --interval S   seconds between samples (default 10)
#   --warmup S     the memory baseline is the RSS at this time (default 300)
#   --source VIDEO the video to react to (default: a barcode fixture made with rs-fixture)
# Writes soak.md (PASS / FAIL / NOT EXECUTED per check) and samples.csv
# (t,rss_mib,cpu_pct,free_disk_mib) into --out; exit 1 when any check fails.
# Needs RS_CLI=/path/to/reactionstudio (or reactionstudio on PATH) and RS_SYNC_CHECK (or
# rs-sync-check on PATH or next to the CLI). Lab jobs stop after an hour: run it detached
# (`setsid nohup scripts/soak-test.sh ... &`) and poll soak.md. Non-destructive: it writes only
# inside its own new --out folder.
set -uo pipefail

out="rs-soak-$(date +%Y%m%d-%H%M%S)"
duration=7200
interval=10
warmup=300
source=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out=$2; shift 2 ;;
    --duration) duration=$2; shift 2 ;;
    --interval) interval=$2; shift 2 ;;
    --warmup) warmup=$2; shift 2 ;;
    --source) source=$2; shift 2 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

cli=${RS_CLI:-$(command -v reactionstudio || true)}
[ -n "$cli" ] || { echo "reactionstudio not found: set RS_CLI" >&2; exit 2; }
sync=${RS_SYNC_CHECK:-$(command -v rs-sync-check || true)}
[ -n "$sync" ] || { [ -x "$(dirname "$cli")/rs-sync-check" ] && sync="$(dirname "$cli")/rs-sync-check"; }
if [ -e "$out" ] && [ -n "$(ls -A "$out" 2>/dev/null)" ]; then
  echo "$out exists and is not empty: choose another --out" >&2; exit 2
fi
mkdir -p "$out"
out=$(cd "$out" && pwd)
report="$out/soak.md"
csv="$out/samples.csv"
failed=0
MAX_GROWTH_MIB=64

result() { # status, check, detail
  printf '| %s | %s | %s |\n' "$1" "$2" "$3" >> "$report"
  printf '%-13s %s: %s\n' "$1" "$2" "$3"
  [ "$1" = FAIL ] && failed=1
  return 0
}
# json FILE EXPR: evaluates EXPR, a fixed expression written in this script (never input data),
# with d = the parsed JSON file
json() { python3 -c "import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))" "$@"; }
# num EXPR X...: evaluates EXPR, a fixed arithmetic expression written in this script, over
# a = [float(X), ...]; the data only ever enters as numbers
num() {
  python3 -c 'import sys; a = [float(x) for x in sys.argv[2:]]; print(eval(sys.argv[1], {"__builtins__": {}}, {"a": a, "round": round, "int": int, "max": max, "abs": abs}))' "$@"
}
# check EXPR X...: like num, exit status 0 when EXPR is true
check() {
  python3 -c 'import sys; a = [float(x) for x in sys.argv[2:]]; sys.exit(0 if eval(sys.argv[1], {"__builtins__": {}}, {"a": a, "abs": abs}) else 1)' "$@"
}

{
  echo "# ReactionStudio soak test"
  echo
  echo "- Date: $(date -Is)"
  echo "- Host: $(uname -srm), $(nproc) CPUs, $(awk '/MemTotal/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo) RAM"
  [ -r /etc/os-release ] && echo "- OS: $(. /etc/os-release; echo "$PRETTY_NAME")"
  echo "- CLI: $cli"
  echo "- Duration: ${duration} s, a sample every ${interval} s, memory baseline at ${warmup} s"
  echo "- Devices: barcode test camera and test microphone (simulated: not a hardware result, spec §20)"
  echo
  echo "| Result | Check | Detail |"
  echo "|---|---|---|"
} > "$report"

# source video
if [ -z "$source" ]; then
  fixture=${RS_FIXTURE:-$(dirname "$cli")/rs-fixture}
  source="$out/source.mp4"
  # long enough to play through the whole recording
  if ! "$fixture" "$source" "$(num 'int(a[0]) + 30' "$duration")" > "$out/fixture.log" 2>&1; then
    result FAIL "source video" "rs-fixture failed (fixture.log)"
    exit 1
  fi
fi

proj="$out/project"
if ! "$cli" --json project create "$proj" --source "$source" --name Soak > "$out/create.json" 2> "$out/create.err"; then
  result FAIL "project" "project create failed (create.err)"
  exit 1
fi

# record in the background and sample the recorder
echo "t,rss_mib,cpu_pct,free_disk_mib" > "$csv"
# two 3 s pauses of the video (at 50 % and 90 %), so rs-sync-check has play and freeze segments
python3 - "$duration" > "$out/events.json" <<'PY'
import json, sys
d = float(sys.argv[1]); ns = lambda x: int(x * 1e9)
ev = [{"t": 0, "ev": {"Play": {"src": 0}}}]
for f in (0.5, 0.9):
    p = d * f
    ev += [{"t": ns(p), "ev": {"Pause": {"src": ns(p)}}}, {"t": ns(p + 3), "ev": {"Play": {"src": ns(p)}}}]
print(json.dumps({"end": ns(d), "events": ev}))
PY
RS_TEST_DEVICES=1 "$cli" --json session record "$proj" --live --camera test-barcode --mic test \
  --script "$out/events.json" --duration "$duration" > "$out/record.json" 2> "$out/record.err" &
pid=$!
hz=$(getconf CLK_TCK)
t0=$(date +%s.%N)
prev_ticks=""
prev_t=""
while kill -0 "$pid" 2> /dev/null; do
  now=$(date +%s.%N)
  rss_kib=$(awk '/^VmRSS:/ {print $2}' "/proc/$pid/status" 2> /dev/null)
  # utime + stime (fields 14 and 15; the name in field 2 has no spaces here)
  ticks=$(awk '{print $14 + $15}' "/proc/$pid/stat" 2> /dev/null)
  free_kib=$(df -Pk "$out" | awk 'NR == 2 {print $4}')
  if [ -n "$rss_kib" ] && [ -n "$ticks" ]; then
    cpu=0
    if [ -n "$prev_ticks" ]; then
      cpu=$(num 'round(100 * (a[0] - a[1]) / a[2] / max(a[3] - a[4], 1e-6), 1)' "$ticks" "$prev_ticks" "$hz" "$now" "$prev_t")
    fi
    printf '%s,%s,%s,%s\n' "$(num 'round(a[0] - a[1], 1)' "$now" "$t0")" "$(num 'round(a[0] / 1024, 1)' "$rss_kib")" \
      "$cpu" "$(num 'int(a[0] // 1024)' "$free_kib")" >> "$csv"
    prev_ticks=$ticks
    prev_t=$now
  fi
  sleep "$interval"
done
wait "$pid"
rec_rc=$?

# memory bounded: max RSS minus the RSS at the warm-up time
read -r base peak grow cpu_peak n <<< "$(python3 - "$csv" "$warmup" <<'PY'
import csv, sys
rows = [(float(r["t"]), float(r["rss_mib"]), float(r["cpu_pct"])) for r in csv.DictReader(open(sys.argv[1]))]
warm = float(sys.argv[2])
if not rows:
    print("nan nan nan nan 0")
else:
    after = [r for r in rows if r[0] >= warm] or rows[-1:]
    base = after[0][1]
    peak = max(r[1] for r in after)
    print(f"{base:.1f} {peak:.1f} {peak - base:.1f} {max(r[2] for r in rows):.1f} {len(rows)}")
PY
)"
if [ "$n" -lt 2 ]; then
  result FAIL "memory bounded" "only $n samples"
elif check 'a[0] < a[1]' "$grow" "$MAX_GROWTH_MIB"; then
  result PASS "memory bounded" "RSS ${base} MiB at ${warmup} s, peak ${peak} MiB (+${grow} MiB < ${MAX_GROWTH_MIB}), $n samples"
else
  result FAIL "memory bounded" "RSS ${base} MiB at ${warmup} s, peak ${peak} MiB (+${grow} MiB >= ${MAX_GROWTH_MIB}), $n samples"
fi
result INFO "peak CPU" "${cpu_peak} % of one core (recorder process)"

# frames
if [ "$rec_rc" -ne 0 ]; then
  result FAIL "recording" "exit $rec_rc (record.err)"
else
  frames=$(json "$out/record.json" 'd["camera_frames"]')
  dropped=$(json "$out/record.json" 'd["dropped_frames"]')
  warnings=$(json "$out/record.json" '"; ".join(d["warnings"])')
  rec_s=$(json "$out/record.json" 'd["duration_s"]')
  want=$(num 'int(30 * a[0])' "$rec_s")
  if [ -z "$warnings" ] && check 'a[0] >= 0.995 * a[1] and a[2] == 0' "$frames" "$want" "$dropped"; then
    result PASS "frames" "$frames of $want expected (30 fps x ${rec_s} s), 0 dropped, no warnings"
  else
    result FAIL "frames" "$frames of $want expected, $dropped dropped, warnings: ${warnings:-none}"
  fi
fi

# file durations and mic drift
sid=$(json "$out/record.json" 'd["session"]' 2> /dev/null || true)
sdir="$proj/sessions/$sid"
if ! command -v ffprobe > /dev/null; then
  result "NOT EXECUTED" "sizes" "no ffprobe"
elif [ -z "$sid" ] || [ ! -f "$sdir/camera.mkv" ] || [ ! -f "$sdir/mic.mkv" ]; then
  result FAIL "sizes" "session files missing ($sdir)"
else
  dur() { ffprobe -v error -show_entries format=duration -of csv=p=0 "$1"; }
  cam_s=$(dur "$sdir/camera.mkv")
  mic_s=$(dur "$sdir/mic.mkv")
  if check 'abs(a[0] - a[2]) <= 0.5 and abs(a[1] - a[2]) <= 0.5' "$cam_s" "$mic_s" "$rec_s"; then
    result PASS "sizes" "camera ${cam_s} s, mic ${mic_s} s for ${rec_s} s recorded"
  else
    result FAIL "sizes" "camera ${cam_s} s, mic ${mic_s} s for ${rec_s} s recorded (limit 0.5 s)"
  fi
  result INFO "mic drift" "$(num 'round((a[0] - a[1]) / a[1] * 1e6)' "$mic_s" "$rec_s") ppm (mic file duration against the recorded time)"
fi

# render and sync
if "$cli" --json render "$proj" --preset veryfast > "$out/render.json" 2> "$out/render.err"; then
  result PASS "render" "exports/combined.mp4 and exports/reaction.mp4"
  if [ -z "$sync" ]; then
    result "NOT EXECUTED" "sync" "rs-sync-check not found (set RS_SYNC_CHECK)"
  elif "$sync" "$sdir" "$proj/exports/combined.mp4" "$proj/exports/reaction.mp4" > "$out/sync.json" 2> "$out/sync.err"; then
    result PASS "sync" "rs-sync-check (sync.json)"
  else
    result FAIL "sync" "rs-sync-check failed (sync.json, sync.err)"
  fi
else
  result FAIL "render" "exit $? (render.err)"
  result "NOT EXECUTED" "sync" "no render"
fi

echo
echo "report: $report"
exit "$failed"
