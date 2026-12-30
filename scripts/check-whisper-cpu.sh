#!/usr/bin/env bash
# Fail when the Whisper engine (whisper.cpp / ggml) in a cargo target directory was compiled for
# more than the x86-64 baseline the packages promise (SSE4.2 + AVX + F16C, .cargo/config.toml):
# -march=native, AVX2, FMA or BMI2 make transcription stop with "illegal instruction" on older CPUs.
# It reads the CMake cache and compiler flags of the newest whisper-rs-sys build.
# Usage: scripts/check-whisper-cpu.sh [target/release]
set -euo pipefail
dir=${1:-target/release}
cache=$(find "$dir/build" -name CMakeCache.txt -path '*whisper-rs-sys*' -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)
[ -n "$cache" ] || { echo "no whisper-rs-sys build under $dir/build" >&2; exit 1; }
bad=0
want() { # option value
  got=$(sed -n "s/^$1:[A-Z]*=//p" "$cache")
  [ "$got" = "$2" ] || { echo "$1 is '${got:-unset}', expected $2 ($cache)"; bad=1; }
}
want GGML_NATIVE OFF; want GGML_AVX2 OFF; want GGML_FMA OFF; want GGML_BMI2 OFF
flags=$(find "$(dirname "$cache")" -name flags.make -exec cat {} + | grep -o -E -- '-march=native|-mavx2|-mfma|-mbmi2|-mavx512[a-z0-9]*' | sort -u || true)
[ -z "$flags" ] || { echo "Whisper was compiled with: $(echo $flags) ($(dirname "$cache"))"; bad=1; }
[ "$bad" -eq 0 ] || exit 1
echo "Whisper: built for the x86-64 baseline (no -march=native, AVX2, FMA or BMI2)"
