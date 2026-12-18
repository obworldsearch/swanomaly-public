#!/usr/bin/env bash
# Pilot on ATM-03, the final measurement (measurement plan): plain, AMS simple, AMS trees, AMS network, 200
# replicates each, levels 8 and 12 bits. Resumable by method and level: a result file already complete is kept.
# Usage (in the dev image): tools/pilot-run.sh <N> <k> [threads]
set -euo pipefail
EX="${CARGO_TARGET_DIR:-/target}/release/examples"
N="$1"
K="$2"
THREADS="${3:-22}"
D=".work/pilot"
M="$D/models"
REPS=200
if [ "$(grep -c '"kind":"plain"' "$D/plain.jsonl" 2>/dev/null || echo 0)" -lt $((REPS * 2)) ]; then
    "$EX/pilot_atm03" plain 8,12 "$REPS" 14 "$THREADS" pilot-plain-2026-12-01 >"$D/plain.jsonl"
fi
echo "plain done"
for B in 8 12; do
    if [ "$(grep -c "\"bits\":$B," "$D/ams-simple.jsonl" 2>/dev/null || echo 0)" -lt "$REPS" ]; then
        "$EX/pilot_atm03" ams-simple "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-simple-2026-12-01 >>"$D/ams-simple.jsonl"
    fi
    echo "simple $B done"
    if [ "$(grep -c "\"bits\":$B," "$D/ams-tree.jsonl" 2>/dev/null || echo 0)" -lt "$REPS" ]; then
        "$EX/pilot_atm03_learn" ams tree "$M/trees.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-tree-2026-12-01 >>"$D/ams-tree.jsonl"
    fi
    echo "tree $B done"
    if [ "$(grep -c "\"bits\":$B," "$D/ams-net.jsonl" 2>/dev/null || echo 0)" -lt "$REPS" ]; then
        "$EX/pilot_atm03_learn" ams net "$M/ensemble.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot-ams-net-2026-12-01 >>"$D/ams-net.jsonl"
    fi
    echo "net $B done"
done
echo "measurement done"
