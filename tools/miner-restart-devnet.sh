#!/usr/bin/env bash
# Hardening item 13: a miner must survive a node restart. A devnet node leaves ATM-11 to real miners;
# swanomaly-miner mines BLOCKS blocks; the node is killed after the first block and restarted on the same
# data directory after PAUSE seconds. Pass: the miner finishes all its blocks and exits 0 without being restarted.
# Run inside the dev image after `cargo build --release -p swanomaly-node -p swanomaly-miner`.
#
#   tools/miner-restart-devnet.sh [blocks] [pause_seconds]
set -euo pipefail

BLOCKS="${1:-6}"
PAUSE="${2:-8}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
trap 'for p in ${NODE_PID:-} ${MINER_PID:-}; do kill "$p" 2>/dev/null || true; done; rm -rf "$WORK"' EXIT

"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"

start_node() {
    "$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
        --block-time-ms 200 --leave-to-miners 1011 >>"$WORK/node.log" 2>&1 &
    NODE_PID=$!
    for _ in $(seq 1 100); do
        grep -q "gRPC listening" "$WORK/node.log" && break
        sleep 0.2
    done
}

start_node
"$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --blocks "$BLOCKS" >"$WORK/miner.log" 2>&1 &
MINER_PID=$!

# Wait for the first mined block, then kill the node.
for _ in $(seq 1 600); do
    grep -q -i "block" "$WORK/miner.log" && break
    sleep 0.2
done
echo "first block seen; killing the node (pid $NODE_PID)"
kill -9 "$NODE_PID"
wait "$NODE_PID" 2>/dev/null || true
sleep "$PAUSE"
if ! kill -0 "$MINER_PID" 2>/dev/null; then
    echo "FAIL: the miner exited while the node was down"
    cat "$WORK/miner.log"
    exit 1
fi
echo "node down for ${PAUSE} s and the miner is still alive; restarting the node"
: >"$WORK/gen-marker"
start_node

# The miner has to finish by itself.
for _ in $(seq 1 1800); do
    kill -0 "$MINER_PID" 2>/dev/null || break
    sleep 0.2
done
if kill -0 "$MINER_PID" 2>/dev/null; then
    echo "FAIL: the miner did not finish after the node came back"
    grep -i -E "lost|reconnect|connected|block published" "$WORK/miner.log" | tail -12 || true
    tail -20 "$WORK/miner.log"
    exit 1
fi
echo "--- reconnection lines of the miner log"
grep -i -E "lost|reconnect|connected" "$WORK/miner.log" | head -8 || true
wait "$MINER_PID"
echo "PASS: the miner finished $BLOCKS blocks across a node restart"
tail -8 "$WORK/miner.log"
