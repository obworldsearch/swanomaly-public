#!/usr/bin/env bash
# ADR 0142, stage 3: three devnet nodes and a real miner, past the first window close (block 1439), with the real trainer.
#
# Node A produces the blocks with the reference simulators and leaves ATM-11, FIN-01 and PHY-12 v2 to the real `swanomaly-miner` (ATM-11 built in,
# the other two from signed devnet packages, so the miner wins blocks on two AI tables and those blocks pass the training step on every node).
# Node B follows from the start; node C joins late (at LATE_HEIGHT) and syncs from genesis. Both replay every training step.
# Block timestamps follow the 120 s schedule (`--schedule-time`), so the ASERT difficulty stays at its floor however fast the devnet runs.
# Nothing in consensus is changed: 720 stays 720.
#
# Run inside the dev image (`docker run -d ... bash tools/train-window-devnet.sh`), after the node, miner, pkg and engine crates are built:
#
#   tools/train-window-devnet.sh [target-height=1445] [late-join-height=150]
#
# Environment: RUN_DIR (default /data/run) receives logs, genesis files and `samples.jsonl`; the report is printed and kept in `report.txt`.
set -euo pipefail

TARGET="${1:-1445}"
LATE="${2:-150}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
RUN="${RUN_DIR:-/data/run}"
mkdir -p "$RUN/cdn"
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

rpc() { # port, body
    exec 3<>"/dev/tcp/127.0.0.1/$1"
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#2}" "$2" >&3
    cat <&3 | tr -d '\r' | tail -1
    exec 3>&-
}
height() { rpc "$1" '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | head -1 | cut -d: -f2; }

cargo build -q --release -p swanomaly-node -p swanomaly-miner -p swanomaly-pkg -p engine-fin-01-v1 -p engine-phy-12-v2

# Packages for the two AI tables the real miner mines (devnet release key).
"$BIN/swanomaly-node" genesis export-devnet --out "$RUN/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$RUN/genesis.json" | tail -1 | tr -d '"')"
PKGS=()
for spec in "tables/fin-01/v1:engine_fin_01_v1:15001:1" "tables/phy-12/v2:engine_phy_12_v2:23012:2"; do
    IFS=: read -r dir lib id version <<<"$spec"
    name="$(basename "$(dirname "$dir")")-$(basename "$dir")"
    "$BIN/swanomaly-pkg" manifest --from "$dir/manifest.toml" --out "$RUN/$name.manifest.public.toml" >/dev/null
    OUT="$("$BIN/swanomaly-pkg" build --manifest "$RUN/$name.manifest.public.toml" --engine "linux-x86_64.so=$BIN/lib$lib.so" --devnet --out "$RUN/$name.aurpkg")"
    HASH="$(echo "$OUT" | grep '^package_hash' | cut -d' ' -f2)"
    mv "$RUN/$name.aurpkg" "$RUN/cdn/$HASH.aurpkg"
    "$BIN/swanomaly-pkg" verify "$RUN/cdn/$HASH.aurpkg" --release-key devnet --hash "$HASH" --table "$id" --version "$version"
    PKGS+=(--package "$RUN/cdn/$HASH.aurpkg")
done
"$BIN/swanomaly-node" genesis set-packages --genesis "$RUN/genesis.json" "${PKGS[@]}" --release-key devnet --out "$RUN/genesis-packages.json"
G="$RUN/genesis-packages.json"

# Node A: producer. 200 ms between ticks only matters while it waits for the miner on a table left to it.
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/a" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
    --p2p /ip4/127.0.0.1/tcp/28600 --block-time-ms 200 --schedule-time \
    --leave-to-miners 1011 --leave-to-miners 15001 --leave-to-miners 23012 >"$RUN/a.log" 2>&1 &
A_PID=$!; PIDS="$PIDS $A_PID"
for _ in $(seq 1 100); do grep -q "gRPC listening" "$RUN/a.log" && break; sleep 0.2; done
PEER="$(sed -E 's/\x1b\[[0-9;]*m//g' "$RUN/a.log" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2)"
[ -n "$PEER" ] || { echo "FAIL: node A has no peer id"; exit 1; }
BOOT="/ip4/127.0.0.1/tcp/28600/p2p/$PEER"

"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 \
    --bootnode "$BOOT" --no-produce >"$RUN/b.log" 2>&1 &
PIDS="$PIDS $!"
"$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --package-source "file://$RUN/cdn" \
    --packages-cache "$RUN/cache" >"$RUN/miner.log" 2>&1 &
M_PID=$!; PIDS="$PIDS $M_PID"

# Watchdog: the miner floods a node with shares on a fast table, and a node's per-IP rate limit (§6.19) may then refuse its block ("candidate not
# published ... rate limited"); the miner does not retry and a producer waiting for it stalls. Restart the miner when that happened and the
# height has not moved for 150 s (seen once in 339 miner blocks, ADR 0142 stage 3).
(
    last=-1; lastchange=$(date +%s)
    while sleep 20; do
        h="$(height 28545 2>/dev/null || true)"; [ -n "$h" ] || exit 0
        now=$(date +%s)
        if [ "$h" != "$last" ]; then last="$h"; lastchange=$now; fi
        if [ "$h" -ge "$TARGET" ]; then exit 0; fi
        if [ $((now - lastchange)) -ge 150 ] && sed -E 's/\x1b\[[0-9;]*m//g' "$RUN/miner.log" | grep -v "stats attempts" | tail -1 | grep -q "not published"; then
            echo "$(date -u +%T) height $h stalled after a refused miner block: restarting the miner" | tee -a "$RUN/watchdog.log"
            pkill -f 'release/swanomaly-miner' || true; sleep 2
            "$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --package-source "file://$RUN/cdn" \
                --packages-cache "$RUN/cache" >>"$RUN/miner.log" 2>&1 &
            lastchange=$now
        fi
    done
) &
W_PID=$!; PIDS="$PIDS $W_PID"

# Sampler (also reads node C when it is up).
python3 tools/train_window_check.py sample --nodes A=28545 B=28555 C=28565 --samples "$RUN/samples.jsonl" \
    --target "$TARGET" --period 20 --payout "$PAYOUT" &
S_PID=$!
START=$(date +%s)
until [ "$(height 28545 2>/dev/null || echo 0)" -ge "$LATE" ]; do sleep 5; done
echo "node A at $(height 28545) after $(( $(date +%s) - START )) s: starting node C from genesis"
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/c" --rpc 127.0.0.1:28565 --p2p /ip4/127.0.0.1/tcp/28602 \
    --bootnode "$BOOT" --no-produce >"$RUN/c.log" 2>&1 &
PIDS="$PIDS $!"
wait "$S_PID"
END=$(date +%s)
echo "node A reached height $(height 28545) in $((END - START)) s ($(( ($(height 28545) * 60) / (END - START) )) blocks/min)"

# Stop everything, then restart the three nodes WITHOUT a producer on their own data directories (this also checks that each reopens
# its database and its state root): they converge on the last block and the final comparison runs on a chain that no longer moves.
kill "$M_PID" 2>/dev/null || true
pkill -f 'release/swanomaly-miner' || true
for p in $PIDS; do kill "$p" 2>/dev/null || true; done
sleep 8
PIDS=""
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/a" --rpc 127.0.0.1:28545 --p2p /ip4/127.0.0.1/tcp/28600 \
    --no-produce >"$RUN/a2.log" 2>&1 &
PIDS="$PIDS $!"
sleep 5
PEER="$(sed -E 's/\x1b\[[0-9;]*m//g' "$RUN/a2.log" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2)"
BOOT="/ip4/127.0.0.1/tcp/28600/p2p/$PEER"
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 \
    --bootnode "$BOOT" --no-produce >"$RUN/b2.log" 2>&1 &
PIDS="$PIDS $!"
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/c" --rpc 127.0.0.1:28565 --p2p /ip4/127.0.0.1/tcp/28602 \
    --bootnode "$BOOT" --no-produce >"$RUN/c2.log" 2>&1 &
PIDS="$PIDS $!"
sleep 10
{ python3 tools/train_window_check.py final --nodes A=28545 B=28555 C=28565 --samples "$RUN/samples.jsonl" || true; } 2>&1 | tee "$RUN/report.txt"
echo "--- errors in node logs:"; grep -ci "error" "$RUN/a.log" "$RUN/b.log" "$RUN/c.log" "$RUN/a2.log" "$RUN/b2.log" "$RUN/c2.log" || true
echo "--- miner log (blocks published):"; sed -E 's/\x1b\[[0-9;]*m//g' "$RUN/miner.log" | grep -c "block published" || true
