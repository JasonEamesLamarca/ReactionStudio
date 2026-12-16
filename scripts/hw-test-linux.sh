#!/usr/bin/env bash
# Hardware test of the Linux build, CLI part (docs/testing/hardware-test-legion5.md runs it as step 2).
#
# Non-destructive: it writes only inside its own new report folder and never deletes anything.
# Each check is PASS, FAIL or NOT EXECUTED in report.md; the JSON outputs sit next to it.
#
# Usage: scripts/hw-test-linux.sh [--out DIR] [--duration S] [--camera ID] [--mic ID]
#                                 [--source VIDEO] [--test-devices]
#   --test-devices   use the test-pattern camera and the first listed microphone (lab check of the
#                    script itself; proves nothing about hardware)
#   --source VIDEO   the video to react to (default: a 2-minute test video made with ffmpeg)
# Needs `reactionstudio` on PATH (the .deb installs it) or RS_CLI=/path/to/reactionstudio.
set -uo pipefail

out="rs-hwtest-$(date +%Y%m%d-%H%M%S)"
duration=60
camera=""
mic=""
source=""
test_devices=0
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out=$2; shift 2 ;;
    --duration) duration=$2; shift 2 ;;
    --camera) camera=$2; shift 2 ;;
    --mic) mic=$2; shift 2 ;;
    --source) source=$2; shift 2 ;;
    --test-devices) test_devices=1; shift ;;
    -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

cli=${RS_CLI:-$(command -v reactionstudio || true)}
[ -n "$cli" ] || { echo "reactionstudio not found: install the .deb or set RS_CLI" >&2; exit 2; }
if [ -e "$out" ] && [ -n "$(ls -A "$out" 2>/dev/null)" ]; then
  echo "$out exists and is not empty: choose another --out" >&2; exit 2
fi
mkdir -p "$out"
out=$(cd "$out" && pwd)
report="$out/report.md"
failed=0

result() { # status, check, detail
  printf '| %s | %s | %s |\n' "$1" "$2" "$3" >> "$report"
  printf '%-13s %s: %s\n' "$1" "$2" "$3"
  [ "$1" = FAIL ] && failed=1
  return 0
}
# json FILE EXPR: evaluates EXPR, a fixed expression written in this script (never input data),
# with d = the parsed JSON file
json() { python3 -c "import json,sys; d=json.load(open(sys.argv[1])); print(eval(sys.argv[2]))" "$@"; }

{
  echo "# ReactionStudio hardware test (CLI)"
  echo
  echo "- Date: $(date -Is)"
  echo "- Host: $(uname -srm)"
  [ -r /etc/os-release ] && echo "- OS: $(. /etc/os-release; echo "$PRETTY_NAME")"
  echo "- CLI: $cli"
  echo "- Test devices: $([ $test_devices = 1 ] && echo "yes (script check only, not a hardware result)" || echo no)"
  echo
  echo "| Result | Check | Detail |"
  echo "|---|---|---|"
} > "$report"

# 1. diagnostics, with the video encoders the build can use here
first_hw=libx264
if "$cli" --json diagnostics > "$out/diagnostics.json" 2> "$out/diagnostics.err"; then
  result PASS diagnostics "diagnostics.json"
  encs=$(json "$out/diagnostics.json" '"usable: %s; not usable: %s" % (", ".join(e["name"] for e in d.get("hw_encoders", []) if e["usable"]) or "none", ", ".join("%s (%s)" % (e["name"], e["detail"]) for e in d.get("hw_encoders", []) if not e["usable"]) or "none")')
  first_hw=$(json "$out/diagnostics.json" 'next((e["name"] for e in d.get("hw_encoders", []) if e["usable"] and e["kind"] != "Software"), "libx264")')
  result INFO "hardware encoders" "$encs"
else
  result FAIL diagnostics "exit $? (diagnostics.err)"
fi

# 2. devices
if "$cli" --json devices list > "$out/devices.json" 2> "$out/devices.err"; then
  ncam=$(json "$out/devices.json" 'len(d["cameras"])')
  nmic=$(json "$out/devices.json" 'len(d["mics"])')
  if [ $test_devices = 1 ]; then
    camera=${camera:-test}
    mic=${mic:-$(json "$out/devices.json" 'd["mics"][0]["id"] if d["mics"] else ""')}
    result PASS devices "$ncam camera(s), $nmic microphone(s); test camera used"
  elif [ "$ncam" -ge 1 ] && [ "$nmic" -ge 1 ]; then
    result PASS devices "$ncam camera(s), $nmic microphone(s)"
  else
    result FAIL devices "$ncam camera(s), $nmic microphone(s): need at least one of each"
  fi
else
  result FAIL devices "exit $? (devices.err)"
fi

# 3. source video
if [ -z "$source" ]; then
  if command -v ffmpeg > /dev/null; then
    source="$out/source.mp4"
    if ffmpeg -nostdin -loglevel error -f lavfi -i "testsrc2=size=1280x720:rate=30" \
        -f lavfi -i "sine=frequency=440:sample_rate=48000" -t 120 \
        -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$source" 2> "$out/source.err"; then
      result PASS "source video" "120 s test video made with ffmpeg"
    else
      result FAIL "source video" "ffmpeg failed (source.err)"; source=""
    fi
  else
    result FAIL "source video" "no --source given and no ffmpeg to make one"
  fi
else
  result PASS "source video" "$source"
fi

# 4. project, 5. live recording, 6. render, 7. outputs
project="$out/project"
if [ -n "$source" ] && "$cli" --json project create "$project" --source "$source" --name "hw-test" \
    > "$out/project.json" 2> "$out/project.err"; then
  result PASS "project create" "$project"
  args=(--json session record "$project" --live --duration "$duration")
  [ -n "$camera" ] && args+=(--camera "$camera")
  [ -n "$mic" ] && args+=(--mic "$mic")
  if "$cli" "${args[@]}" > "$out/record.json" 2> "$out/record.err"; then
    rec=$(json "$out/record.json" '"%.1f s, %d frames, %d dropped" % (d["duration_s"], d["camera_frames"], d["dropped_frames"])')
    sid=$(json "$out/record.json" 'd["session"]')
    meta="$project/sessions/$sid/session.json"
    warnings=$(json "$out/record.json" '"; ".join(d.get("warnings") or [])')
    if [ -n "$warnings" ]; then
      result FAIL "live recording" "$rec; capture failed: $warnings"
    elif [ ! -f "$meta" ]; then
      result FAIL "live recording" "$rec; no session.json"
    else
      cp "$meta" "$out/session.json"
      cp "$project/sessions/$sid/journal.jsonl" "$out/journal.jsonl" 2>/dev/null
      # frames expected from the recorded time and the camera's rate; device start lags after
      # SessionStart (the first journal entry)
      check=$(python3 - "$out/record.json" "$meta" "$out/journal.jsonl" <<'PY'
import json, sys
rec, meta = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
first = json.loads(open(sys.argv[3]).readline())["t"]
w, h, num, den = meta["camera"]
want = rec["duration_s"] * num / den
ok = rec["camera_frames"] >= 0.9 * want and rec["dropped_frames"] == 0
print("ok" if ok else "bad", "%d of ~%d frames expected; camera started %.2f s, mic %.2f s after SessionStart"
      % (rec["camera_frames"], want, (meta["camera_start"] - first) / 1e9, (meta["mic_start"] - first) / 1e9))
PY
)
      if [ "${check%% *}" = ok ]; then result PASS "live recording" "$rec; ${check#* }"
      else result FAIL "live recording" "$rec; ${check#* }"; fi
    fi
    start=$(date +%s)
    if "$cli" --json render "$project" --encoder auto > "$out/render.json" 2> "$out/render.err"; then
      result PASS render "$(( $(date +%s) - start )) s"
      # the automatic choice is the first usable hardware encoder (libx264 when there is none)
      used=$(json "$out/render.json" 'd.get("encoder", "")')
      rwarn=$(json "$out/render.json" '"; ".join(d.get("warnings") or [])')
      if [ "$used" = "$first_hw" ]; then
        result PASS "encoder auto" "$used${rwarn:+; warnings: $rwarn}"
      else
        result FAIL "encoder auto" "used ${used:-none reported}, expected $first_hw${rwarn:+; warnings: $rwarn}"
      fi
      combined=$(json "$out/render.json" 'd["combined"]')
      reaction=$(json "$out/render.json" 'd["reaction"]')
      "$cli" --json media inspect "$combined" > "$out/combined.json" 2>&1
      "$cli" --json media inspect "$reaction" > "$out/reaction.json" 2>&1
      tracks=$(json "$out/combined.json" '[s["default"] for s in d["streams"] if s["kind"]=="audio"]')
      if [ "$tracks" = "[False, False, True]" ]; then
        result PASS "combined audio" "3 tracks, track 3 default"
      else
        result FAIL "combined audio" "audio default flags $tracks (want [False, False, True])"
      fi
      kinds=$(json "$out/reaction.json" 'sorted(s["kind"] for s in d["streams"])')
      case "$kinds" in
        *audio*video*) result PASS "reaction streams" "$kinds" ;;
        *) result FAIL "reaction streams" "$kinds" ;;
      esac
      if command -v ffprobe > /dev/null; then
        probe_ok=1
        for f in "$combined" "$reaction"; do
          ffprobe -v error -show_format -show_streams -of json "$f" > "$out/ffprobe-$(basename "$f").json" 2>&1 \
            || probe_ok=0
        done
        if [ $probe_ok = 1 ]; then result PASS ffprobe "ffprobe-*.json"
        else result FAIL ffprobe "ffprobe could not read an output (ffprobe-*.json)"; fi
      else
        result "NOT EXECUTED" ffprobe "ffprobe not installed; media inspect outputs kept"
      fi
    else
      result FAIL render "exit $? (render.err)"
    fi
  else
    result FAIL "live recording" "exit $? (record.err)"
  fi
else
  [ -n "$source" ] && result FAIL "project create" "project.err"
fi

result "NOT EXECUTED" "A/V sync" "manual clap test in the UI (hardware-test-legion5.md, step 6)"
echo
echo "report: $report"
exit $failed
