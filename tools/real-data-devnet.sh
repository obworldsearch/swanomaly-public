#!/usr/bin/env bash
# ADR 0146: a local devnet whose genesis puts tables on their real-data files, past the first window close (block 1439).
#
# Builds a devnet genesis, moves the tables of a profile onto their files (`genesis set-real-data --profile`), checks it
# (`genesis check --real-data-dir`), then runs node A (producer) and node B (follower, from genesis) on loopback, both with the files.
# Both replay every training step; `tools/train_window_check.py final` compares every header and state root, every final model
# and the frozen window. Nothing here touches a testnet or a mainnet: the keys are the devnet's, the ports are 127.0.0.1.
#
#   tools/real-data-devnet.sh <real-data-dir> <profile.json> [target-height=1445]
# Environment: RUN_DIR (default /data/real-run) receives logs, genesis files and samples.jsonl. Run inside the dev image after
# `cargo build --release -p swanomaly-node --features devnet`.
set -euo pipefail

DIR="${1:?usage: real-data-devnet.sh <real-data-dir> <profile.json> [target-height]}"
PROFILE="${2:?profile}"
TARGET="${3:-1445}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
RUN="${RUN_DIR:-/data/real-run}"
mkdir -p "$RUN"
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

"$BIN/swanomaly-node" genesis export-devnet --out "$RUN/genesis.json" >/dev/null
"$BIN/swanomaly-node" genesis set-real-data --genesis "$RUN/genesis.json" --real-data-dir "$DIR" --profile "$PROFILE" --out "$RUN/genesis-real.json"
"$BIN/swanomaly-node" genesis check "$RUN/genesis-real.json" --real-data-dir "$DIR" | grep -i "real data\|genesis "
G="$RUN/genesis-real.json"

"$BIN/swanomaly-node" devnet --genesis "$G" --real-data-dir "$DIR" --data-dir "$RUN/a" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
    --p2p /ip4/127.0.0.1/tcp/28600 --block-time-ms 200 --schedule-time >"$RUN/a.log" 2>&1 &
PIDS="$PIDS $!"
for _ in $(seq 1 100); do grep -q "gRPC listening" "$RUN/a.log" && break; sleep 0.2; done
PEER="$(sed -E 's/\x1b\[[0-9;]*m//g' "$RUN/a.log" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2)"
[ -n "$PEER" ] || { echo "FAIL: node A has no peer id"; tail -5 "$RUN/a.log"; exit 1; }
"$BIN/swanomaly-node" devnet --genesis "$G" --real-data-dir "$DIR" --data-dir "$RUN/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 \
    --bootnode "/ip4/127.0.0.1/tcp/28600/p2p/$PEER" --no-produce >"$RUN/b.log" 2>&1 &
PIDS="$PIDS $!"
python3 tools/train_window_check.py sample --nodes A=28545 B=28555 --samples "$RUN/samples.jsonl" --target "$TARGET" --period 20
sleep 15
{ python3 tools/train_window_check.py final --nodes A=28545 B=28555 --samples "$RUN/samples.jsonl" || true; } 2>&1 | tee "$RUN/report.txt"
echo "--- model records of the genesis (task version, layout, K, rate):"
python3 - "$G" <<'PY'
import json, sys
for m in json.load(open(sys.argv[1]))["training"]["models"]:
    print(m["table_id"], "task", m["task_version"], "hidden", m["hidden"], "k", m["k"], "lr_q16", m["lr_q16"])
PY
echo "--- errors in node logs:"; grep -ci "error" "$RUN/a.log" "$RUN/b.log" || true
