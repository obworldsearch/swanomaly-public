#!/usr/bin/env bash
# Pilot on ATM-03, final measurement, second pass: runs only the (method, level) pairs whose result file does not yet hold
# the 200 replicates, with a robust count (the first script skipped a stage when the result file did not exist yet).
# Usage (in the dev image): tools/pilot-run2.sh <N> <k> [threads]
set -euo pipefail
EX="${CARGO_TARGET_DIR:-/target}/release/examples"
N="$1"
K="$2"
THREADS="${3:-22}"
D=".work/pilot"
M="$D/models"
REPS=200
count() {
    local n
    n=$(grep -c "\"bits\":$2," "$1" 2>/dev/null || true)
    echo "${n:-0}"
}
touch "$D/ams-simple.jsonl" "$D/ams-tree.jsonl" "$D/ams-net.jsonl"
for B in 8 12; do
    if [ "$(count "$D/ams-simple.jsonl" "$B")" -lt "$REPS" ]; then
        "$EX/pilot_atm03" ams-simple "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-simple-2026-12-01 >>"$D/ams-simple.jsonl"
    fi
    echo "simple $B done"
    if [ "$(count "$D/ams-tree.jsonl" "$B")" -lt "$REPS" ]; then
        "$EX/pilot_atm03_learn" ams tree "$M/trees.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-tree-2026-12-01 >>"$D/ams-tree.jsonl"
    fi
    echo "tree $B done"
    if [ "$(count "$D/ams-net.jsonl" "$B")" -lt "$REPS" ]; then
        "$EX/pilot_atm03_learn" ams net "$M/ensemble.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-net-2026-12-01 >>"$D/ams-net.jsonl"
    fi
    echo "net $B done"
done
echo "measurement done"
