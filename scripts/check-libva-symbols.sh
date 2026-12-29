#!/usr/bin/env bash
# Fail when a library or program uses a VA-API function that the pinned libva 2.20 (libva and
# libva-drm, scripts/build-libva.sh) does not have: such a file breaks at run time on systems
# with libva 2.20 (Ubuntu 24.04), and the dynamic linker only says so when the function is called.
# Usage: scripts/check-libva-symbols.sh <file-or-directory>...   (LIBVA_DIR defaults to /opt/rs-libva)
set -euo pipefail
libva=${LIBVA_DIR:-/opt/rs-libva}
[ -e "$libva/lib/libva.so.2" ] || { echo "no pinned libva in $libva (see scripts/build-libva.sh)" >&2; exit 1; }
[ $# -gt 0 ] || { echo "usage: $0 <file-or-directory>..." >&2; exit 2; }
have=$(nm -D --defined-only "$libva/lib/libva.so.2" "$libva/lib/libva-drm.so.2" | awk '$3 ~ /^va[A-Z]/ {print $3}' | sed 's/@.*//' | sort -u)
[ -n "$have" ] || { echo "no VA-API functions found in $libva" >&2; exit 1; }
bad=0; seen=0
while IFS= read -r f; do
  file -b "$f" | grep -q '^ELF' || continue
  seen=$((seen + 1))
  used=$(nm -D --undefined-only "$f" 2>/dev/null | awk '$2 ~ /^va[A-Z]/ {print $2}' | sed 's/@.*//' | sort -u)
  extra=$(comm -23 <(printf '%s\n' "$used" | sed '/^$/d') <(printf '%s\n' "$have"))
  if [ -n "$extra" ]; then
    echo "$f uses VA-API functions that libva 2.20 (libva, libva-drm) does not have: $(echo $extra)"
    bad=1
  fi
done < <(find "$@" -type f)
[ "$seen" -gt 0 ] || { echo "no ELF files in: $*" >&2; exit 1; }
[ "$bad" -eq 0 ] || exit 1
echo "VA-API: $seen files use only libva 2.20 functions"
