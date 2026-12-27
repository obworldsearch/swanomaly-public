#!/usr/bin/env bash
# A local test network for trying the mobile APK on a real phone (an internal working paper): a devnet node, a throw-away
# Postgres, the indexer and the public API on port 38550. DEVNET ONLY: its coins are worth nothing and it forgets everything
# when it stops. Run inside the dev image, with binaries of the node (devnet build), the indexer and the public API:
#
#   SWANOMALY_BIN=<folder of the three binaries> tools/phone-test-network.sh [seconds]    (0 or nothing: until stopped)
set -euo pipefail
SECS="${1:-0}"
BIN="${SWANOMALY_BIN:-${CARGO_TARGET_DIR:-/target}/release}"
PGBIN="$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)"
WORK="$(mktemp -d)"
chown postgres "$WORK"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" stop -m immediate >/dev/null 2>&1 || true
    rm -rf "$WORK"
}
trap cleanup EXIT
trap 'exit 0' INT TERM
wait_for() { for _ in $(seq 1 600); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }
runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55434 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55434 explorer
DB="host=$WORK port=55434 user=postgres dbname=explorer"
"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38545 --grpc 127.0.0.1:38546 --block-time-ms 3000 >"$WORK/node.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/node.log" "gRPC listening"
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38546 --database "$DB" --poll-ms 300 >"$WORK/indexer.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/indexer.log" "indexer following"
"$BIN/swanomaly-public-api" --listen 0.0.0.0:38550 --database "$DB" --node http://127.0.0.1:38546 >"$WORK/api.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/api.log" "public API listening"
echo "test network ready: API on port 38550 (devnet). Fund a test wallet: node tools/wallet-devnet-fund.mts <dswnm1... address> <SWNM>"
if [ "$SECS" -gt 0 ]; then sleep "$SECS"; else wait "${PIDS[0]}"; fi
