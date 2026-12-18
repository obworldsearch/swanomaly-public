#!/usr/bin/env bash
# AI Pilot protocol 2: plain and AMS replicates at 16 bits (N = 1000, k = 100 as protocol 1), 200 each, new masters, frozen models.
# Resumable stage by stage (a stage already holding 200 replicates is skipped).
# Usage (in the dev image): tools/pilot2-run.sh [threads]
set -euo pipefail
EX="${CARGO_TARGET_DIR:-/target}/release/examples"
THREADS="${1:-22}"
N=1000
K=100
B=16
REPS=200
D=".work/pilot2"
M=".work/pilot/models"
mkdir -p "$D"
count() {
    local n
    n=$(grep -c "\"bits\":$2," "$1" 2>/dev/null || true)
    echo "${n:-0}"
}
touch "$D/plain.jsonl" "$D/ams-simple.jsonl" "$D/ams-tree.jsonl" "$D/ams-net.jsonl"
if [ "$(count "$D/plain.jsonl" $B)" -lt "$REPS" ]; then
    "$EX/pilot_atm03" plain "$B" "$REPS" 14 "$THREADS" pilot2-plain-2026-12-02 >>"$D/plain.jsonl"
fi
echo "plain done"
if [ "$(count "$D/ams-simple.jsonl" $B)" -lt "$REPS" ]; then
    "$EX/pilot_atm03" ams-simple "$B" "$REPS" "$N" "$K" "$THREADS" pilot2-ams-simple-2026-12-02 >>"$D/ams-simple.jsonl"
fi
echo "simple done"
if [ "$(count "$D/ams-tree.jsonl" $B)" -lt "$REPS" ]; then
    "$EX/pilot_atm03_learn" ams tree "$M/trees.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot2-ams-tree-2026-12-02 >>"$D/ams-tree.jsonl"
fi
echo "tree done"
if [ "$(count "$D/ams-net.jsonl" $B)" -lt "$REPS" ]; then
    "$EX/pilot_atm03_learn" ams net "$M/ensemble.json" 8 "$B" "$REPS" "$N" "$K" "$THREADS" pilot2-ams-net-2026-12-02 >>"$D/ams-net.jsonl"
fi
echo "net done"
echo "protocol 2 measurement done"
