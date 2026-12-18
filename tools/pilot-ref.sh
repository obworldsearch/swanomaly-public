#!/usr/bin/env bash
# Pilot on ATM-03, direct reference (an internal working paper): 2^24 attempts
# in 256 independent slices of 2^16, counting hits at 8 and 12 bits in one pass. Resumable: a slice already
# in the result file is skipped, so the script can be stopped and started again at any time.
# Run inside the dev image after `cargo build --release -p swanomaly-amplify --example pilot_atm03`:
#   tools/dev.sh tools/pilot-ref.sh [first-slice] [last-slice] [threads]
set -euo pipefail
BIN="${CARGO_TARGET_DIR:-/target}/release/examples/pilot_atm03"
OUT=".work/pilot/ref.jsonl"
FIRST="${1:-0}"
LAST="${2:-255}"
THREADS="${3:-10}"
mkdir -p "$(dirname "$OUT")"
touch "$OUT"
for s in $(seq "$FIRST" "$LAST"); do
    if grep -q "\"slice\":$s,\"bits\":12," "$OUT"; then continue; fi
    TMP="$(mktemp)"
    "$BIN" ref "$s" 16 "$THREADS" pilot-ref-2026-12-01 8,12 >"$TMP"
    cat "$TMP" >>"$OUT"
    rm -f "$TMP"
    echo "slice $s done"
done
echo "reference slices $FIRST to $LAST done"
