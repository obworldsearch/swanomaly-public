#!/usr/bin/env bash
# Pre-testnet end-to-end run E: a soak of three devnet nodes and two real miners that compete, with node restarts.
#
# Node A produces every table except ATM-11, FIN-01 and PHY-12 v2, which it leaves to the real `swanomaly-miner` (ATM-11 built in, the other two
# from signed devnet packages). Two miners compete for them: M1 talks to node A, M2 to follower B, so blocks of both arrive through different
# nodes and some of them lose the race (side chain). Nodes B and C follow and replay every attempt, share and training step. Block timestamps follow
# the 120 s schedule (follower B too, since miner 2 gets its template from B: wall-clock stamps there would put the schedule-time producer beyond the 900 s future drift and stall it)
# (`--schedule-time`); nothing in consensus is changed. Restarts, each on the node's own data directory:
#   - 25 % of the run: follower B stops with SIGINT (the clean stop), is down 30 s, starts again (its miner M2 waits for it);
#   - 45 % : follower C is killed (SIGKILL, a crash), down 20 s;
#   - 65 % : the producer A is killed (SIGKILL), down 25 s.
# Every 50 blocks the sampler compares the header (hash and state root) at that height on all nodes, the tips and the model hashes whenever the nodes
# are at the same height, and counts the ERROR lines of the node logs. At the end the miners and the producer stop, the followers catch up and every
# header and every model is compared again.
#
#   tools/e2e-soak-devnet.sh [duration-seconds=5400]
#
# Environment: RUN_DIR (default /tmp/e2e-soak), OUT_DIR (optional copy of the logs and the report). Timings depend on the host load.
set -euo pipefail

DURATION="${1:-5400}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
RUN="${RUN_DIR:-/tmp/e2e-soak}"
rm -rf "$RUN"; mkdir -p "$RUN/cdn"
PIDS=""
finish() {
    for p in $PIDS; do kill "$p" 2>/dev/null || true; done
    pkill -f 'release/swanomaly-node' 2>/dev/null || true
    pkill -f 'release/swanomaly-miner' 2>/dev/null || true
    if [ -n "${OUT_DIR:-}" ]; then mkdir -p "$OUT_DIR"; cp "$RUN"/*.log "$RUN"/*.out "$RUN"/report.txt "$RUN"/samples.jsonl* "$RUN"/genesis-packages.json "$OUT_DIR"/ 2>/dev/null || true; fi
}
trap finish EXIT
strip() { sed -E 's/\x1b\[[0-9;]*m//g'; }
rpc() { # port, body
    exec 3<>"/dev/tcp/127.0.0.1/$1"
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#2}" "$2" >&3
    cat <&3 | tr -d '\r' | tail -1
    exec 3>&-
}
height() { rpc "$1" '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | head -1 | cut -d: -f2; }
say() { echo "$(date -u +%T) $*" | tee -a "$RUN/events.out"; }

[ -x "$BIN/swanomaly-node" ] || cargo build -q --release -p swanomaly-node -p swanomaly-miner -p swanomaly-pkg -p engine-fin-01-v1 -p engine-phy-12-v2 -p engine-atm-11-v1

"$BIN/swanomaly-node" genesis export-devnet --out "$RUN/genesis.json" >/dev/null
P1="$(grep -o '"dswnm1[0-9a-z]*"' "$RUN/genesis.json" | tail -1 | tr -d '"')"; P2="$P1"   # the devnet genesis lists one address; both miners are paid to it (the miner logs tell their blocks apart)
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

start_a() {
    "$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/a" --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 \
        --p2p /ip4/127.0.0.1/tcp/28600 --block-time-ms "${BLOCK_TIME_MS:-5000}" --schedule-time \
        --leave-to-miners 1011 --leave-to-miners 15001 --leave-to-miners 23012 >>"$RUN/a.log" 2>&1 &
    A_PID=$!
}
start_b() {
    "$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/b" --rpc 127.0.0.1:28555 --grpc 127.0.0.1:28556 --p2p /ip4/127.0.0.1/tcp/28601 \
        --bootnode "$BOOT_A" --no-produce --schedule-time >>"$RUN/b.log" 2>&1 &
    B_PID=$!
}
start_c() {
    "$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/c" --rpc 127.0.0.1:28565 --p2p /ip4/127.0.0.1/tcp/28602 \
        --bootnode "$BOOT_A" --bootnode "$BOOT_B" --no-produce >>"$RUN/c.log" 2>&1 &
    C_PID=$!
}
peer_of() { strip <"$1" | grep -o 'peer_id=[0-9A-Za-z]*' | head -1 | cut -d= -f2; }
start_miner() { # name node-grpc payout
    "$BIN/swanomaly-miner" --node "$2" --payout "$3" --package-source "file://$RUN/cdn" --packages-cache "$RUN/cache-$1" >>"$RUN/miner-$1.log" 2>&1 &
    echo $!
}

start_a; PIDS="$PIDS $A_PID"
for _ in $(seq 1 100); do grep -q "gRPC listening" "$RUN/a.log" && break; sleep 0.2; done
BOOT_A="/ip4/127.0.0.1/tcp/28600/p2p/$(peer_of "$RUN/a.log")"
start_b; PIDS="$PIDS $B_PID"
for _ in $(seq 1 100); do grep -q "gRPC listening" "$RUN/b.log" && break; sleep 0.2; done
BOOT_B="/ip4/127.0.0.1/tcp/28601/p2p/$(peer_of "$RUN/b.log")"
start_c; PIDS="$PIDS $C_PID"
M1_PID="$(start_miner 1 http://127.0.0.1:28546 "$P1")"; M2_PID="$(start_miner 2 http://127.0.0.1:28556 "$P2")"
PIDS="$PIDS $M1_PID $M2_PID"
say "started: producer A, followers B and C, miner 1 (to A, payout $P1) and miner 2 (to B, payout $P2)"

# A miner whose block is refused ("rate limited") never retries it and a producer that waits for it stalls (ADR 0142 stage 3): restart the miner then.
watch_miner() { # name node-grpc payout rpc-port
    local last=-1 lastchange; lastchange=$(date +%s)
    while sleep 20; do
        h="$(height "$4" 2>/dev/null || true)"; [ -n "$h" ] || continue
        now=$(date +%s)
        if [ "$h" != "$last" ]; then last="$h"; lastchange=$now; fi
        if [ $((now - lastchange)) -ge 150 ] && strip <"$RUN/miner-$1.log" | grep -v "stats attempts" | tail -1 | grep -q "not published"; then
            say "height $h stalled after a refused block of miner $1: restarting it"
            pkill -f "packages-cache $RUN/cache-$1" || true; sleep 2
            start_miner "$1" "$2" "$3" >/dev/null
            lastchange=$now
        fi
    done
}
watch_miner 1 http://127.0.0.1:28546 "$P1" 28545 & PIDS="$PIDS $!"
watch_miner 2 http://127.0.0.1:28556 "$P2" 28555 & PIDS="$PIDS $!"

# Restarts.
(
    sleep $((DURATION * 25 / 100))
    say "restart 1: follower B, SIGINT; height A=$(height 28545 || true) B=$(height 28555 || true)"
    kill -INT "$B_PID"; sleep 30
    start_b; echo "$B_PID" >"$RUN/b.pid"; say "follower B started again"
    sleep $((DURATION * 20 / 100 - 30))
    say "restart 2: follower C, SIGKILL; height A=$(height 28545 || true) C=$(height 28565 || true)"
    kill -KILL "$C_PID"; sleep 20
    start_c; say "follower C started again"
    sleep $((DURATION * 20 / 100 - 20))
    say "restart 3: producer A, SIGKILL; height A=$(height 28545 || true) B=$(height 28555 || true)"
    kill -KILL "$A_PID"; sleep 25
    start_a; say "producer A started again"
) &
PIDS="$PIDS $!"

START=$(date +%s)
python3 tools/e2e_devnet_check.py sample --nodes A=28545 B=28555 C=28565 --samples "$RUN/samples.jsonl" --period 1 \
    --check-every 50 --max-seconds "$DURATION" --payout "$P1" --logs "$RUN/a.log" "$RUN/b.log" "$RUN/c.log" | tee "$RUN/sample.out"
END=$(date +%s)
say "sampler done: node A at height $(height 28545 || true) after $((END - START)) s"

# Stop the miners and every node, then restart all three without a producer on their own directories and compare everything on a chain that no longer moves.
pkill -f 'release/swanomaly-miner' || true
sleep 2
pkill -f 'release/swanomaly-node' || true
sleep 8
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/a" --rpc 127.0.0.1:28545 --p2p /ip4/127.0.0.1/tcp/28600 --no-produce >"$RUN/a2.log" 2>&1 &
sleep 4
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/b" --rpc 127.0.0.1:28555 --p2p /ip4/127.0.0.1/tcp/28601 --bootnode "$BOOT_A" --no-produce >"$RUN/b2.log" 2>&1 &
"$BIN/swanomaly-node" devnet --genesis "$G" --data-dir "$RUN/c" --rpc 127.0.0.1:28565 --p2p /ip4/127.0.0.1/tcp/28602 --bootnode "$BOOT_A" --no-produce >"$RUN/c2.log" 2>&1 &
sleep 10
{ python3 tools/e2e_devnet_check.py final --nodes A=28545 B=28555 C=28565 --samples "$RUN/samples.jsonl" --payout "$P1" || true; } 2>&1 | tee "$RUN/report.txt"
echo "--- ERROR lines per log (a b c a2 b2 c2):"; for f in a b c a2 b2 c2; do printf '%s: ' "$f"; strip <"$RUN/$f.log" | grep -c '\bERROR\b' || true; done
echo "--- first ERROR lines:"; for f in a b c; do strip <"$RUN/$f.log" | grep '\bERROR\b' | head -3 | cut -c1-220; done
echo "--- WARN lines per log:"; for f in a b c; do printf '%s: ' "$f"; strip <"$RUN/$f.log" | grep -c '\bWARN\b' || true; done
echo "--- reorganisations seen (node logs):"; for f in a b c; do printf '%s: ' "$f"; strip <"$RUN/$f.log" | grep -c 'chain reorganised' || true; done
echo "--- miners: blocks published / not published:"
for m in 1 2; do printf 'miner %s: ' "$m"; strip <"$RUN/miner-$m.log" | grep -c "block published" || true; strip <"$RUN/miner-$m.log" | grep -c "not published" || true; done
cat "$RUN/miner-1.log" "$RUN/miner-2.log" | strip | grep -o "status=[a-z_]*" | sort | uniq -c || true
