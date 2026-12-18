#!/usr/bin/env bash
# Pilot on ATM-03, tuning of N and k (measurement plan): 8 replicates of AMS with the simple score at 8 bits for
# N in 250, 500, 1000 (k = N/10), on the seeds tagged `pilot-tune`, results in .work/pilot/tune.jsonl.
# Usage (in the dev image): tools/pilot-tune.sh [threads]
set -euo pipefail
BIN="${CARGO_TARGET_DIR:-/target}/release/examples/pilot_atm03"
THREADS="${1:-22}"
OUT=".work/pilot/tune.jsonl"
: >"$OUT"
for N in 250 500 1000; do
    K=$((N / 10))
    "$BIN" ams-simple 8 8 "$N" "$K" "$THREADS" pilot-tune-2026-12-01 | sed "s/^{/{\"N\":$N,\"k\":$K,/" >>"$OUT"
    echo "N=$N done"
done
echo "tuning done"
