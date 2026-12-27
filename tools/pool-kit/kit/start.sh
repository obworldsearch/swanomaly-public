#!/usr/bin/env bash
# Starts your own node of the test network. Point your pool at its gRPC (printed at the end). Nothing outside this machine is
# contacted: no DNS seed, no peer, no package server.
#
#   ./start.sh            the node only
#   ./start.sh --pools    also the two reference pools, to compare with yours (PROP 1 %, SOLO loyalty 2 %)
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN="${KIT_RUN:-$K/run}"
GRPC="${KIT_GRPC:-127.0.0.1:19546}"
RPC="${KIT_RPC:-127.0.0.1:19545}"
P2P="${KIT_P2P:-/ip4/127.0.0.1/tcp/19600}"
mkdir -p "$RUN"
log() { printf '%s\n' "$*"; }
running() { [ -f "$RUN/$1.pid" ] && kill -0 "$(cat "$RUN/$1.pid")" 2>/dev/null; }
wait_port() {
    for _ in $(seq 1 600); do
        (exec 3<>"/dev/tcp/${1%:*}/${1##*:}") 2>/dev/null && return 0
        sleep 0.2
    done
    log "nothing listens on $1: see $RUN/*.log"
    return 1
}

if ! running node; then
    [ -d "$RUN/node" ] || "$K/bin/swanomaly-node" init --data-dir "$RUN/node" --genesis "$K/net/genesis.json" >"$RUN/init.log" 2>&1
    nohup "$K/bin/swanomaly-node" run --data-dir "$RUN/node" --real-data-dir "$K/net/real-data" --grpc "$GRPC" --rpc "$RPC" \
        --p2p "$P2P" --dns-seed none.invalid >>"$RUN/node.log" 2>&1 &
    echo $! >"$RUN/node.pid"
fi
wait_port "$GRPC"
log "node of the test network (genesis $(cat "$K/net/genesis.hash")): gRPC http://$GRPC, JSON-RPC http://$RPC"

if [ "${1:-}" = "--pools" ]; then
    mkdir -p "$RUN/keys"
    for pool in prop solo; do
        [ -f "$RUN/keys/$pool.key" ] || "$K/bin/swanomaly-pool" keygen --out "$RUN/keys/$pool.key" --network mainnet >"$RUN/keys/$pool.txt"
    done
    start_pool() { # name listen args...
        local name=$1 listen=$2
        shift 2
        running "$name" && return 0
        nohup "$K/bin/swanomaly-pool" serve --upstream "http://$GRPC" --pool-address "$(grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/$name.txt" | head -1)" \
            --data-dir "$RUN/pool-$name" --listen "$listen" --start-height 0 "$@" >>"$RUN/pool-$name.log" 2>&1 &
        echo $! >"$RUN/$name.pid"
        wait_port "$listen"
        log "reference pool $name: http://$listen, address $(grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/$name.txt" | head -1)"
    }
    start_pool prop 127.0.0.1:19560 --fee-bps 100
    start_pool solo 127.0.0.1:19561 --fee-bps 200 --scheme solo --solo-finder-bps 9184 --solo-loyalty-rounds 100
fi
