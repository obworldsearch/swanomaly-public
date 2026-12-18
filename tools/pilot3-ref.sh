#!/usr/bin/env bash
# AI Pilot protocol 3 on SPA-02 (an internal working paper): direct reference, 2^26 attempts in 1,024 slices of 2^16,
# the counts of attempts with at least n collisions for n = 20 ... 80. Resumable: a slice already in the result file is skipped.
# Run inside the dev image after `cargo build --release -p swanomaly-amplify --example pilot_spa02`:
#   tools/dev.sh tools/pilot3-ref.sh [first-slice] [last-slice] [threads]
set -euo pipefail
BIN="${CARGO_TARGET_DIR:-/target}/release/examples/pilot_spa02"
OUT=".work/pilot3/ref.jsonl"
FIRST="${1:-0}"
LAST="${2:-1023}"
THREADS="${3:-22}"
mkdir -p "$(dirname "$OUT")"
touch "$OUT"
for s in $(seq "$FIRST" "$LAST"); do
    if grep -q "\"slice\":$s,\"bits\":80," "$OUT"; then continue; fi
    TMP="$(mktemp)"
    "$BIN" ref "$s" 16 "$THREADS" pilot3-ref-2026-12-02 >"$TMP"
    cat "$TMP" >>"$OUT"
    rm -f "$TMP"
    if [ $((s % 32)) -eq 31 ]; then echo "slice $s done"; fi
done
echo "reference slices $FIRST to $LAST done"
