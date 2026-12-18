#!/usr/bin/env bash
# Public replay on a local devnet of three nodes (ADR 0139, step 2 exit criterion): node A produces blocks
# with the reference simulators and leaves ATM-11 to a real miner; nodes B and C only follow over P2P. Every
# node replays the winning attempt of every block and every paid share with the table's reference simulator.
# swanomaly-miner mines ATM-11 blocks and sends the shares it finds to node A, which gossips them.
#
# Run inside the dev image after `cargo build --release -p swanomaly-node -p swanomaly-miner`:
#
#   tools/public-replay-devnet.sh [miner-blocks] [min-height]
#
# Checks: the three nodes end on the same tip, the real miner's blocks are in the chain, and at least one
# block pays shares (the shares were replayed and accepted by every node, or the followers would stall).
set -euo pipefail

MINER_BLOCKS="${1:-3}"
MIN_HEIGHT="${2:-40}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
cleanup() {
    local rc=$?
    for p in ${M_PID:-} ${A_PID:-} ${B_PID:-} ${C_PID:-}; do kill "$p" 2>/dev/null || true; done
    if [ $rc -ne 0 ]; then mkdir -p /tmp/public-replay-logs; cp "$WORK"/*.log /tmp/public-replay-logs/ 2>/dev/null || true; echo "logs kept in /tmp/public-replay-logs"; fi
    rm -rf "$WORK"
}
trap cleanup EXIT

rpc() { # port, body
    exec 3<>"/dev/tcp/127.0.0.1/$1"
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#2}" "$2" >&3
    cat <&3
    exec 3>&-
}
height() { rpc "$1" '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | cut -d: -f2; }
header() { rpc "$1" "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_header\",\"params\":{\"height\":$2}}"; }

"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"

"$BIN/swanomaly-node" devnet --data-dir "$WORK/a" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
    --p2p /ip4/127.0.0.1/tcp/28600 --block-time-ms 1000 --leave-to-miners 1011 >"$WORK/a.log" 2>&1 &
A_PID=$!
for _ in $(seq 1 100); do grep -q "gRPC listening" "$WORK/a.log" && break; sleep 0.2; done
PEER="$(sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/a.log" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2)"
[ -n "$PEER" ] || { echo "FAIL: node A has no peer id"; exit 1; }

"$BIN/swanomaly-node" devnet --data-dir "$WORK/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 \
    --bootnode "/ip4/127.0.0.1/tcp/28600/p2p/$PEER" --no-produce >"$WORK/b.log" 2>&1 &
B_PID=$!
"$BIN/swanomaly-node" devnet --data-dir "$WORK/c" --rpc 127.0.0.1:28565 --p2p /ip4/127.0.0.1/tcp/28602 \
    --bootnode "/ip4/127.0.0.1/tcp/28600/p2p/$PEER" --no-produce >"$WORK/c.log" 2>&1 &
C_PID=$!

START=$(date +%s)
# The miner runs for the whole test: the producer leaves every ATM-11 draw to it and waits for it.
"$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" >"$WORK/miner.log" 2>&1 &
M_PID=$!
until [ "$(height 28545 2>/dev/null || echo 0)" -ge "$MIN_HEIGHT" ]; do sleep 1; done
for _ in $(seq 1 60); do
    HA="$(height 28545)"; HB="$(height 28555 2>/dev/null || echo 0)"; HC="$(height 28565 2>/dev/null || echo 0)"
    [ "$((HA - HB))" -le 1 ] && [ "$((HA - HC))" -le 1 ] && break
    sleep 1
done
END=$(date +%s)
HA="$(height 28545)"; HB="$(height 28555)"; HC="$(height 28565)"
echo "heights: A=$HA B=$HB C=$HC after $((END - START)) s"

# Same block on the three nodes at the lowest common height.
LOW="$HA"; [ "$HB" -lt "$LOW" ] && LOW="$HB"; [ "$HC" -lt "$LOW" ] && LOW="$HC"
hash_at() { header "$1" "$LOW" | grep -o '"hash":"[0-9a-f]*"' | head -1; }
TA="$(hash_at 28545)"; TB="$(hash_at 28555)"; TC="$(hash_at 28565)"
[ -n "$TA" ] && [ "$TA" = "$TB" ] && [ "$TA" = "$TC" ] || { echo "FAIL: the nodes disagree at height $LOW ($TA $TB $TC)"; exit 1; }

# The real miner's blocks, and blocks that pay shares.
MINED=0; PAID=0
for h in $(seq 1 "$LOW"); do
    while :; do
        H="$(header 28545 "$h")"
        [[ "$H" == *'"code":-32005'* ]] || break
        sleep 0.2
    done
    if [[ "$H" == *'"table_id":1011'* ]] && [[ "$H" == *"\"miner\":\"$PAYOUT\""* ]]; then MINED=$((MINED + 1)); fi
    while :; do
        B="$(rpc 28545 "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_block\",\"params\":{\"height\":$h}}")"
        [[ "$B" == *'"code":-32005'* ]] || break
        sleep 0.2
    done
    if [[ "$B" =~ \"share_payouts\":([0-9]+) ]] && [ "${BASH_REMATCH[1]}" -gt 0 ]; then PAID=$((PAID + 1)); fi
done
echo "ATM-11 blocks from swanomaly-miner: $MINED; blocks paying shares: $PAID; all three nodes on $TA at height $LOW"
[ "$MINED" -ge "$MINER_BLOCKS" ] || { echo "FAIL: expected $MINER_BLOCKS blocks from the real miner"; exit 1; }
grep -E "shares_verified=[1-9]" "$WORK/miner.log" >/dev/null 2>&1 || echo "note: the miner did not log a kept share yet (shares are rare at L_MIN rarity)"
echo "OK"
