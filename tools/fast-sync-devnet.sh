#!/usr/bin/env bash
# Fast sync over P2P on a local devnet (§6.18, ADR 0020): node A produces blocks and writes a
# snapshot every 100 blocks; node B starts empty with a trusted checkpoint, downloads A's
# headers and snapshot, installs them and catches up by normal sync. Run inside the dev image
# after `cargo build --release -p swanomaly-node`.
#
#   tools/fast-sync-devnet.sh
set -euo pipefail

BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
cleanup() { local rc=$?; for p in ${A_PID:-} ${B_PID:-}; do kill "$p" 2>/dev/null || true; done; if [ $rc -ne 0 ]; then mkdir -p /tmp/fast-sync-logs; cp "$WORK"/*.log /tmp/fast-sync-logs/ 2>/dev/null || true; echo "logs kept in /tmp/fast-sync-logs"; fi; rm -rf "$WORK"; }
trap cleanup EXIT

rpc() { # port, body
    exec 3<>"/dev/tcp/127.0.0.1/$1"
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#2}" "$2" >&3
    cat <&3
    exec 3>&-
}
height() { rpc "$1" '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | cut -d: -f2; }

"$BIN/swanomaly-node" devnet --data-dir "$WORK/a" --rpc 127.0.0.1:28545 --p2p /ip4/127.0.0.1/tcp/28600 \
    --block-time-ms 100 --snapshot-interval 100 >"$WORK/a.log" 2>&1 &
A_PID=$!
until [ "$(height 28545 2>/dev/null || echo 0)" -ge 230 ]; do sleep 1; done
PEER="$(sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/a.log" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2)"
HASH="$(rpc 28545 '{"jsonrpc":"2.0","id":1,"method":"get_header","params":{"height":200}}' | grep -o '"hash":"[0-9a-f]*"' | head -1 | cut -d'"' -f4)"
echo "node A at height $(height 28545), snapshot files: $(ls "$WORK/a/snapshots" | tr '\n' ' ')"
echo "checkpoint 200:$HASH"

START=$(date +%s)
"$BIN/swanomaly-node" devnet --data-dir "$WORK/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 \
    --bootnode "/ip4/127.0.0.1/tcp/28600/p2p/$PEER" --no-produce --fast-sync "200:$HASH" >"$WORK/b.log" 2>&1 &
B_PID=$!
for _ in $(seq 1 120); do
    sleep 1
    HB="$(height 28555 2>/dev/null || echo 0)"
    HA="$(height 28545)"
    [ -n "$HB" ] && [ "$HB" -ge 200 ] && [ "$((HA - HB))" -le 2 ] && break
done
END=$(date +%s)
sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/b.log" | grep -E "fast sync|headers verified|downloading snapshot|snapshot installed|chain opened" || true

get_block() { rpc "$1" "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_block\",\"params\":{\"height\":$2}}"; }
B150="$(get_block 28555 150)"
B210="$(get_block 28555 210)"
[[ "$B150" == *'"error"'* ]] || { echo "FAIL: node B serves a body below the snapshot"; exit 1; }
[[ "$B210" == *'"header"'* ]] || { echo "FAIL: node B lacks a block after the snapshot"; exit 1; }
grep -q "snapshot installed" "$WORK/b.log" || { echo "FAIL: no snapshot installed"; exit 1; }
HA="$(height 28545)"; HB="$(height 28555)"
TA="$(rpc 28545 "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_header\",\"params\":{\"height\":$HB}}" | grep -o '"hash":"[0-9a-f]*"' | head -1)"
TB="$(rpc 28555 "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_header\",\"params\":{\"height\":$HB}}" | grep -o '"hash":"[0-9a-f]*"' | head -1)"
[ "$TA" = "$TB" ] || { echo "FAIL: nodes disagree at height $HB"; exit 1; }
echo "node A height $HA, node B height $HB, same block at $HB; fast sync and catch-up in $((END - START)) s"
echo "OK"
