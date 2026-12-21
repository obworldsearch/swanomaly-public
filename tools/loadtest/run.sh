#!/usr/bin/env bash
# Load test of one devnet node with N simulated miners (mainnet blocker W2, an internal working paper).
# Run inside the dev image after `cargo build --release -p swanomaly-node --example loadtest`:
#
#   tools/dev.sh tools/loadtest/run.sh <clients> [seconds] [ips: distinct|one] [block-every] [replay-micros]
#
# Starts the node (examples/loadtest.rs `node`: stand-in engine, producer, lock probe), then the clients, then prints the two JSON reports.
# `ips=distinct` gives every client its own loopback address (the node rate-limits per source address: 200 burst, 50 a second);
# `ips=one` sends everything from one address, which is what the node sees behind the reverse proxy. A fresh data directory each time.
set -euo pipefail

CLIENTS="${1:?number of simulated miners}"
SECONDS_MEASURED="${2:-60}"
IPS="${3:-distinct}"
BLOCK_EVERY="${4:-10}"
REPLAY_MICROS="${5:-10000}"
BIN="${CARGO_TARGET_DIR:-/target}/release/examples/loadtest"
WORK="$(mktemp -d)"
trap 'kill "${NODE_PID:-}" 2>/dev/null || true; rm -rf "$WORK"' EXIT
ulimit -n 1048576 2>/dev/null || ulimit -n 65536 2>/dev/null || true

# Ramp (10 ms a client, 2 to 20 s), settling (5 s), the measurement, and a margin for the node's own summary.
RAMP=$(( CLIENTS * 10 / 1000 )); [ "$RAMP" -lt 2 ] && RAMP=2; [ "$RAMP" -gt 20 ] && RAMP=20
RUN_FOR=$(( RAMP + 5 + SECONDS_MEASURED + 8 ))

"$BIN" node --data-dir "$WORK/node" --run-for "$RUN_FOR" --block-every "$BLOCK_EVERY" --replay-micros "$REPLAY_MICROS" \
    --tips-file "$WORK/tips.txt" >"$WORK/node.out" 2>"$WORK/node.err" &
NODE_PID=$!
for _ in $(seq 1 100); do
    grep -q READY "$WORK/node.out" 2>/dev/null && break
    sleep 0.2
done
grep -q READY "$WORK/node.out" || { echo "FAIL: the node did not start"; cat "$WORK/node.err"; exit 1; }

"$BIN" clients --clients "$CLIENTS" --seconds "$SECONDS_MEASURED" --ips "$IPS" --tips-file "$WORK/tips.txt" 2>"$WORK/clients.err" >"$WORK/clients.out" || {
    echo "FAIL: clients"; tail -20 "$WORK/clients.err"; exit 1; }
wait "$NODE_PID" || true
echo "=== clients"; cat "$WORK/clients.out"
echo "=== node"; grep -v '^READY' "$WORK/node.out"
echo "=== node warnings (first 15)"; grep -E 'WARN|ERROR' "$WORK/node.err" | head -15 || true
