#!/usr/bin/env bash
# Public apps on a devnet (§17.2, ADR 0040): a devnet node, a throw-away Postgres, the indexer, the
# public API, the device relay on Valkey (ws://localhost:38560), the explorer, the website and the web
# wallet (production builds). With
# `SWANOMALY_DEV_PORTS="3100 3200 3300 38550 38560"` on tools/dev.sh, open http://localhost:3100, :3200 and :3300 on the host. Stops after the given seconds (0 = never).
# Run inside the dev image after
# `cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay` and
# `pnpm -r --filter "./apps/*" build`.
#
#   tools/explorer-devnet.sh [seconds]
set -euo pipefail
SECS="${1:-0}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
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
wait_for() { for _ in $(seq 1 150); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }
runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55434 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55434 explorer
DB="host=$WORK port=55434 user=postgres dbname=explorer"

# SWANOMALY_APPS_API points the Next apps at another API origin (the acceptance proxy, ADR 0045).
# SWANOMALY_DEVNET_NODE_ARGS adds node flags, for example "--leave-to-miners 1011" (desktop-devnet).
# shellcheck disable=SC2086
"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38545 --grpc 127.0.0.1:38546 --block-time-ms 3000 ${SWANOMALY_DEVNET_NODE_ARGS:-} >"$WORK/node.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/node.log" "gRPC listening"
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38546 --database "$DB" --poll-ms 300 >"$WORK/indexer.log" 2>&1 &
PIDS+=($!)
# The indexer creates the schema first (two concurrent CREATE TABLE IF NOT EXISTS race in Postgres).
wait_for "$WORK/indexer.log" "indexer following"
# SWANOMALY_CONTRIBUTION_FILE publishes a contribution summary (ADR 0107); unset, none is published.
"$BIN/swanomaly-public-api" --listen 0.0.0.0:38550 --database "$DB" --node http://127.0.0.1:38546 ${SWANOMALY_CONTRIBUTION_FILE:+--contribution-file "$SWANOMALY_CONTRIBUTION_FILE"} >"$WORK/api.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/api.log" "public API listening"
# Device relay on Valkey (ADR 0042); notifications go to /target/devnet-push.log until APNs and FCM
# are wired.
valkey-server --port 56380 --bind 127.0.0.1 --save '' --appendonly no --dir "$WORK" >"$WORK/valkey.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/valkey.log" "Ready to accept connections"
: >/target/devnet-push.log
"$BIN/swanomaly-device-relay" serve --listen 0.0.0.0:38560 --public-host localhost:38560 --valkey redis://127.0.0.1:56380 \
    --api http://127.0.0.1:38550 --push-log /target/devnet-push.log >"$WORK/relay.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/relay.log" "device relay listening"
cd "$(dirname "$0")/../apps/explorer"
SWANOMALY_API="${SWANOMALY_APPS_API:-http://127.0.0.1:38550}" SWANOMALY_PUBLIC_API=http://localhost:38550 \
    node_modules/.bin/next start -p 3100 -H 0.0.0.0 >"$WORK/explorer.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/explorer.log" "Ready"
cd ../web
SWANOMALY_API="${SWANOMALY_APPS_API:-http://127.0.0.1:38550}" SWANOMALY_PUBLIC_API=http://localhost:38550 \
    node_modules/.bin/next start -p 3200 -H 0.0.0.0 >"$WORK/web.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/web.log" "Ready"
cd ../wallet-web
SWANOMALY_API="${SWANOMALY_APPS_API:-http://127.0.0.1:38550}" SWANOMALY_NETWORK=devnet SWANOMALY_EXPLORER=http://localhost:3100 \
    node_modules/.bin/next start -p 3300 -H 0.0.0.0 >"$WORK/wallet.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/wallet.log" "Ready"
echo "explorer ready: http://localhost:3100, website http://localhost:3200, wallet http://localhost:3300 (API http://localhost:38550, relay ws://localhost:38560)"
echo "fund a wallet: node tools/wallet-devnet-fund.mts <dswnm1... address> <SWNM>"
if [ "$SECS" -gt 0 ]; then sleep "$SECS"; else wait; fi
