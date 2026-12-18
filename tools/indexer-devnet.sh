#!/usr/bin/env bash
# Indexer and public API on a devnet (§18.1, ADR 0040, ADR 0139): a devnet node that leaves ATM-11 to a real miner, a
# throw-away Postgres, the indexer following the node and the public API over it. swanomaly-miner mines for the whole
# script (the producer waits for it on every ATM-11 draw). A devnet faucet transfer (tools/wallet-devnet-fund.mts) puts a
# transaction on the chain. Checks: the indexed chain matches the node, a real miner's block is indexed with its nonce and
# trace digest, the API serves blocks, the transaction and accounts and refuses junk (its schema passes the leak scanner in
# `just lint`). Run inside the dev image after
# `cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-miner`.
#
#   tools/indexer-devnet.sh [seconds]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SECS="${1:-15}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
PGBIN="$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)"
WORK="$(mktemp -d)"
chown postgres "$WORK"
PIDS=()
cleanup() {
    local rc=$?
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" stop -m immediate >/dev/null 2>&1 || true
    if [ $rc -ne 0 ]; then L="${CARGO_TARGET_DIR:-/target}/indexer-devnet-logs"; rm -rf "$L"; mkdir -p "$L"; cp "$WORK"/*.log "$L"/ 2>/dev/null || true; echo "logs kept in $L"; fi
    rm -rf "$WORK"
}
trap cleanup EXIT
runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55433 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55433 explorer
DB="host=$WORK port=55433 user=postgres dbname=explorer"
psql() { runuser -u postgres -- "$PGBIN/psql" -h "$WORK" -p 55433 -d explorer -tAc "$1"; }
rpc() {
    exec 3<>/dev/tcp/127.0.0.1/38545
    printf 'POST / HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#1}" "$1" >&3
    tail -1 <&3
    exec 3>&-
}
api() {  # api <method> <path> [body]: prints status line and body
    local body="${3:-}"
    exec 4<>/dev/tcp/127.0.0.1/38550
    printf '%s %s HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "$1" "$2" "${#body}" "$body" >&4
    cat <&4
    exec 4>&-
}
wait_for() { for _ in $(seq 1 100); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; exit 1; }

"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"
"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38545 --grpc 127.0.0.1:38546 --block-time-ms 150 \
    --leave-to-miners 1011 >"$WORK/node.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/node.log" "gRPC listening"
# The miner runs for the whole script: the producer leaves every ATM-11 draw to it and waits for it.
"$BIN/swanomaly-miner" --node http://127.0.0.1:38546 --payout "$PAYOUT" >"$WORK/miner.log" 2>&1 &
PIDS+=($!)
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38546 --database "$DB" --poll-ms 200 >"$WORK/indexer.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/indexer.log" "indexer following"
"$BIN/swanomaly-public-api" --listen 127.0.0.1:38550 --database "$DB" --node http://127.0.0.1:38546 >"$WORK/api.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/api.log" "public API listening"
sleep "$SECS"

# A transaction on the chain: a devnet faucet transfer (the same target as tools/acceptance.sh), signed in TypeScript and broadcast through the API.
TO=dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn
PAID="$(node "$ROOT/tools/wallet-devnet-fund.mts" "$TO" 5 http://127.0.0.1:38550)" || { echo "FAIL: faucet transfer: $PAID"; exit 1; }
TXID="$(grep -o 'tx [0-9a-f]*' <<<"$PAID" | cut -d' ' -f2)"
[ -n "$TXID" ] || { echo "FAIL: no transaction id in: $PAID"; exit 1; }
# Wait for a block of the real miner (ATM-11 is one draw in many).
for _ in $(seq 1 300); do
    [ "$(psql "SELECT count(*) FROM idx_block WHERE table_id = 1011 AND miner = '$PAYOUT'")" -ge 1 ] && break
    sleep 0.5
done
sleep 2

HEIGHT="$(rpc '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' | grep -o '"height":[0-9]*' | cut -d: -f2)"
for _ in $(seq 1 50); do [ "$(psql 'SELECT coalesce(max(height), 0) FROM idx_block')" -ge "$HEIGHT" ] && break; sleep 0.2; done
TIP="$(psql 'SELECT max(height) FROM idx_block')"
echo "node height $HEIGHT, indexed tip $TIP, blocks $(psql 'SELECT count(*) FROM idx_block'), transactions $(psql 'SELECT count(*) FROM idx_tx'), paid shares $(psql 'SELECT count(*) FROM idx_share')"
[ "$TIP" -ge "$HEIGHT" ] || { echo "FAIL: indexed tip $TIP, node height $HEIGHT"; exit 1; }
for h in 0 1 $((HEIGHT / 2)) "$HEIGHT"; do
    NODE_HASH="$(rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"get_header\",\"params\":{\"height\":$h}}" | grep -o '"hash":"[0-9a-f]*"' | head -1 | cut -d'"' -f4)"
    [ "$(psql "SELECT hash FROM idx_block WHERE height = $h")" = "$NODE_HASH" ] || { echo "FAIL: hash at height $h"; exit 1; }
done
[ "$(psql 'SELECT count(*) FROM idx_block b JOIN idx_block p ON p.height = b.height - 1 WHERE b.prev_hash <> p.hash')" = 0 ] \
    || { echo "FAIL: broken parent links"; exit 1; }
[ "$(psql "SELECT count(*) FROM idx_block WHERE table_id = 1011 AND miner = '$PAYOUT' AND nonce <> '' AND trace_digest <> ''")" -ge 1 ] \
    || { echo "FAIL: no indexed block of the real miner with a nonce and a trace digest"; exit 1; }
[ "$(psql "SELECT count(*) FROM idx_tx WHERE id = '$TXID'")" = 1 ] || { echo "FAIL: the faucet transaction is not indexed"; exit 1; }
echo "OK indexer"

grep -q '"height":' <<<"$(api GET /v1/status)" || { echo "FAIL: status"; exit 1; }
TX="$(api GET "/v1/tx/$TXID")"
grep -q '"kind":"transfer"' <<<"$TX" || { echo "FAIL: the faucet transaction is not served"; echo "$TX" | tail -1; exit 1; }
BLOCK="$(api GET "/v1/blocks/$HEIGHT")"
grep -q "\"height\":$HEIGHT" <<<"$BLOCK" || { echo "FAIL: block $HEIGHT"; exit 1; }
MINED="$(psql "SELECT min(height) FROM idx_block WHERE table_id = 1011 AND miner = '$PAYOUT'")"
MB="$(api GET "/v1/blocks/$MINED")"
grep -q '"nonce":"[0-9a-f][0-9a-f]*"' <<<"$MB" && grep -q '"trace_digest":"[0-9a-f][0-9a-f]*"' <<<"$MB" \
    || { echo "FAIL: block $MINED does not show its nonce and trace digest"; exit 1; }
grep -q '"balance":' <<<"$(api GET "/v1/address/$TO")" || { echo "FAIL: account"; exit 1; }
grep -q '^HTTP/1.1 400' <<<"$(api POST /v1/tx '{"raw":"00ff"}')" || { echo "FAIL: junk broadcast accepted"; exit 1; }
grep -q '"data"' <<<"$(api POST /v1/graphql '{"query":"{ status { height } }"}')" || { echo "FAIL: graphql"; exit 1; }
echo "public API: status, block $HEIGHT, real miner's block $MINED with nonce and trace digest, faucet transaction ${TXID:0:12}…, account, GraphQL"
echo "OK public api"
