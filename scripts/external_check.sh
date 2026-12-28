#!/bin/bash
# external_check.sh ARCHIVE ORIGINAL [REPACORE]: restores ARCHIVE in a process with an empty environment that is
# never told where ORIGINAL is, then compares with sha256sum and cmp. Nothing is written to disk.
set -o pipefail
K=$(realpath "${3:-$(dirname "$0")/../target/release/repacore}"); A=$(realpath "$1"); O=$(realpath "$2")
before=$(stat -c '%s %Y %a' "$O")
exec 3< <(sha256sum < "$O")
got=$(cd / && env -i nice -n 12 "$K" decompress "$A" -o - --threads "${THREADS:-8}" | tee >(sha256sum | sed 's/^/restored  /' >&2) | cmp - "$O" 2>&1 && echo identical)
want=$(cat <&3)
echo "original  $want"; echo "cmp       ${got:-DIFFERENT}"
[ "$before" = "$(stat -c '%s %Y %a' "$O")" ] && echo "original  size, time and permissions unchanged" || echo "original  CHANGED"
[ "$got" = identical ]
