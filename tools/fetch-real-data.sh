#!/usr/bin/env bash
# Download openly licensed real datasets for the launch tables (founder's accord of 2026-12-04, FQ-287).
# Usage: tools/fetch-real-data.sh <manifest.tsv>
# Manifest: one line per file, tab separated: TABLE <tab> URL <tab> relative-file-name <tab> optional (1 = a failure is not an error)
# Files go to ../swanomaly-data/<TABLE>/ (outside the repository). Resumable (curl -C -). Every file is logged to
# ../swanomaly-data/inventory.tsv with date, size, SHA-256 and URL. No account, no login, no terms acceptance: only plain GETs.
set -uo pipefail
MANIFEST="${1:?manifest}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)/../swanomaly-data"
mkdir -p "$ROOT"
INV="$ROOT/inventory.tsv"
touch "$INV"
UA="Mozilla/5.0 (Windows NT 10.0; Win64; x64) research-download"
while IFS=$'\t' read -r table url name optional; do
    [ -n "${table:-}" ] || continue
    case "$table" in \#*) continue ;; esac
    dir="$ROOT/$table"
    mkdir -p "$dir"
    dest="$dir/$name"
    if grep -qF "$(printf '%s\t%s\t' "$table" "$name")" "$INV" && [ -s "$dest" ]; then
        echo "skip (logged) $table/$name"
        continue
    fi
    echo "get $table/$name"
    if curl -L -sS --fail --retry 3 --retry-delay 5 -C - -A "$UA" -o "$dest" "$url"; then
        size=$(stat -c %s "$dest")
        sum=$(sha256sum "$dest" | cut -d' ' -f1)
        printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$table" "$name" "$(date +%F)" "$size" "$sum" "$url" >>"$INV"
        echo "ok   $table/$name $size bytes"
    else
        echo "FAIL $table/$name $url"
        [ "${optional:-0}" = "1" ] || rm -f "$dest.failed"
        printf '%s\t%s\t%s\tFAILED\t-\t%s\n' "$table" "$name" "$(date +%F)" "$url" >>"$ROOT/failures.tsv"
    fi
done <"$MANIFEST"
echo "manifest done"
