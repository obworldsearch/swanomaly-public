#!/usr/bin/env bash
# AI Pilot protocol 2 (an internal working paper): direct reference of 2^24 attempts in 256 slices
# of 2^16, hits at 16 and 20 bits in one pass, new master. Resumable: a slice already in the result file is skipped.
# Run inside the dev image after `cargo build --release -p swanomaly-amplify --example pilot_atm03`:
#   tools/dev.sh tools/pilot2-ref.sh [first-slice] [last-slice] [threads]
set -euo pipefail
BIN="${CARGO_TARGET_DIR:-/target}/release/examples/pilot_atm03"
OUT=".work/pilot2/ref.jsonl"
FIRST="${1:-0}"
LAST="${2:-255}"
THREADS="${3:-22}"
mkdir -p "$(dirname "$OUT")"
touch "$OUT"
for s in $(seq "$FIRST" "$LAST"); do
    if grep -q "\"slice\":$s,\"bits\":20," "$OUT"; then continue; fi
    TMP="$(mktemp)"
    "$BIN" ref "$s" 16 "$THREADS" pilot2-ref-2026-12-02 16,20 >"$TMP"
    cat "$TMP" >>"$OUT"
    rm -f "$TMP"
    echo "slice $s done"
done
echo "reference slices $FIRST to $LAST done"
