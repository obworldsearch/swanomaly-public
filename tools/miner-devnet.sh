#!/usr/bin/env bash
# Real mining on a local devnet (gate G2): a devnet node whose simulated miner leaves ATM-11 to
# real miners, and swanomaly-miner mining ATM-11 blocks with the reference engine. Run inside the
# dev image after `cargo build --release -p swanomaly-node -p swanomaly-miner`.
#
#   tools/miner-devnet.sh [blocks] [threads]
#
# The devnet genesis is dated 2026-11-21 00:00 UTC. While the fast producer stays behind the
# 120 s schedule, L stays at L_MIN (12 bits) and an ATM-11 block takes about a second on 16
# threads; once it overtakes the schedule, ASERT (half-life 1 h) adds about one bit of L per
# hour of lead and each block takes longer (ADR 0019, measures).
set -euo pipefail

BLOCKS="${1:-2}"
THREADS="${2:-auto}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
trap 'for p in ${NODE_PID:-}; do kill "$p" 2>/dev/null || true; done; rm -rf "$WORK"' EXIT

"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
# Pay the miner to the devnet faucet address, so its blocks are easy to tell apart.
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"

"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
    --block-time-ms 200 --leave-to-miners 1011 >"$WORK/node.log" 2>&1 &
NODE_PID=$!
for _ in $(seq 1 50); do
    grep -q "gRPC listening" "$WORK/node.log" && break
    sleep 0.2
done

THREAD_ARGS=()
[ "$THREADS" != "auto" ] && THREAD_ARGS=(--threads "$THREADS")
START=$(date +%s)
"$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --blocks "$BLOCKS" "${THREAD_ARGS[@]}"
END=$(date +%s)

# JSON-RPC over bash /dev/tcp (no curl in the dev image).
rpc() {
    exec 3<>/dev/tcp/127.0.0.1/28545
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#1}" "$1" >&3
    cat <&3
    exec 3>&-
}
HEIGHT="$(rpc '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | cut -d: -f2)"
MINED=0
for h in $(seq 1 "$HEIGHT"); do
    # The node rate-limits each IP (§6.19): wait and retry when a call is refused.
    while :; do
        HEADER="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_header\",\"params\":{\"height\":$h}}")"
        [[ "$HEADER" == *'"code":-32005'* ]] || break
        sleep 0.2
    done
    # Pattern matching, not `echo | grep -q`: with pipefail, grep -q closing early fails the pipe.
    if [[ "$HEADER" == *'"table_id":1011'* ]]; then
        [[ "$HEADER" == *"\"miner\":\"$PAYOUT\""* ]] || { echo "FAIL: ATM-11 block $h not paid to the real miner"; exit 1; }
        MINED=$((MINED + 1))
        echo "height $h: ATM-11 block mined by swanomaly-miner"
    fi
done
echo "chain height $HEIGHT, $MINED ATM-11 blocks from swanomaly-miner, $((END - START)) s"
[ "$MINED" -ge "$BLOCKS" ] || { echo "FAIL: expected $BLOCKS ATM-11 blocks"; exit 1; }
echo "OK"
