#!/usr/bin/env bash
# Lab helper: pull the branch, load the FFmpeg env, run a command, keep the full log.
# Usage: scripts/lab/run.sh <log-name> <command...>
set -uo pipefail
NAME="$1"; shift
cd "$(dirname "$0")/../.."
. /etc/profile.d/rs-ffmpeg.sh
git pull -q --ff-only || { echo "git pull failed"; exit 90; }
mkdir -p /work/logs
LOG="/work/logs/$NAME.log"
echo "HEAD $(git rev-parse --short HEAD) :: $*" > "$LOG"
"$@" >> "$LOG" 2>&1
rc=$?
echo "exit=$rc" >> "$LOG"
tail -n "${TAIL:-40}" "$LOG"
exit $rc
