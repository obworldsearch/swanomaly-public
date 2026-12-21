#!/usr/bin/env bash
# Starts a devnet node, PostgreSQL, the indexer and the public API (no apps), runs tools/exchange-demo.mts against them and stops everything.
#   MSYS_NO_PATHCONV=1 tools/dev.sh bash tools/exchange-devnet.sh        (after the release builds of node, indexer and public API)
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${CARGO_TARGET_DIR:-/target}/release"
PGBIN="$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)"
WORK="$(mktemp -d)"; chown postgres "$WORK"; PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done; runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" stop -m immediate >/dev/null 2>&1; rm -rf "$WORK"; }
trap cleanup EXIT
wait_for() { for _ in $(seq 1 300); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; return 1; }
runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55436 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55436 explorer
DB="host=$WORK port=55436 user=postgres dbname=explorer"
"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38745 --grpc 127.0.0.1:38746 --block-time-ms 3000 >"$WORK/node.log" 2>&1 & PIDS+=($!)
wait_for "$WORK/node.log" "gRPC listening" || exit 1
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38746 --database "$DB" --poll-ms 300 >"$WORK/indexer.log" 2>&1 & PIDS+=($!)
wait_for "$WORK/indexer.log" "indexer following" || exit 1
"$BIN/swanomaly-public-api" --listen 127.0.0.1:38750 --database "$DB" --node http://127.0.0.1:38746 >"$WORK/api.log" 2>&1 & PIDS+=($!)
wait_for "$WORK/api.log" "public API listening" || exit 1
node "$ROOT/tools/exchange-demo.mts" http://127.0.0.1:38750 3
