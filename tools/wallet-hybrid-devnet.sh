#!/usr/bin/env bash
# Hybrid-by-default wallet on a devnet (ADR 0144 D4): a throw-away wallet (tools/wallet-hybrid-devnet.mts, @swanomaly/wallet) whose
# PRIMARY address is the hybrid (version 0x01) address of its recovery phrase. A real miner mines to that address, then the wallet
# SENDS from it: the node must accept the 5.4 KB hybrid payment and a block must include it. The classical (version 0x00) account of
# the same phrase must still work: it receives, signs with Ed25519 and sweeps back into the hybrid address. An Ed25519-only payment
# from the hybrid address must be refused. Same stack as tools/indexer-devnet.sh (node, miner, throw-away Postgres, indexer, public API).
#
# Run inside the dev image (binaries from `cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-miner`,
# or copied to BIN):
#
#   BIN=/target/release tools/wallet-hybrid-devnet.sh [seconds to wait for a mined reward to mature, default 0: it takes 720 blocks]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MATURITY_WAIT="${1:-0}"
BIN="${BIN:-${CARGO_TARGET_DIR:-/target}/release}"
PGBIN="$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)"
WORK="$(mktemp -d)"
chown postgres "$WORK"
PIDS=()
cleanup() {
    local rc=$?
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" stop -m immediate >/dev/null 2>&1 || true
    if [ $rc -ne 0 ]; then L="${CARGO_TARGET_DIR:-/target}/wallet-hybrid-devnet-logs"; rm -rf "$L"; mkdir -p "$L"; cp "$WORK"/*.log "$L"/ 2>/dev/null || true; echo "logs kept in $L"; fi
    rm -rf "$WORK"   # the throw-away recovery phrase goes with it
}
trap cleanup EXIT
runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55434 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55434 explorer
DB="host=$WORK port=55434 user=postgres dbname=explorer"
psql() { runuser -u postgres -- "$PGBIN/psql" -h "$WORK" -p 55434 -d explorer -tAc "$1"; }
wait_for() { for _ in $(seq 1 100); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; exit 1; }
W() { node "$ROOT/tools/wallet-hybrid-devnet.mts" "$@"; }
API=http://127.0.0.1:38551

INIT="$(W init "$WORK")"
HYBRID="$(grep '^hybrid=' <<<"$INIT" | cut -d= -f2)"
CLASSICAL="$(grep '^classical=' <<<"$INIT" | cut -d= -f2)"
echo "wallet: primary (hybrid) $HYBRID, classical $CLASSICAL"
[ "${HYBRID:0:7}" = "dswnm1q" ] && [ "$HYBRID" != "$CLASSICAL" ] || { echo "FAIL: addresses"; exit 1; }

"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38547 --grpc 127.0.0.1:38548 --block-time-ms 150 \
    --leave-to-miners 1011 >"$WORK/node.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/node.log" "gRPC listening"
# The miner pays the wallet's HYBRID address.
"$BIN/swanomaly-miner" --node http://127.0.0.1:38548 --payout "$HYBRID" >"$WORK/miner.log" 2>&1 &
PIDS+=($!)
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38548 --database "$DB" --poll-ms 200 >"$WORK/indexer.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/indexer.log" "indexer following"
"$BIN/swanomaly-public-api" --listen 127.0.0.1:38551 --database "$DB" --node http://127.0.0.1:38548 >"$WORK/api.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/api.log" "public API listening"

# 1. The hybrid address receives a mined reward.
for _ in $(seq 1 600); do
    [ "$(psql "SELECT count(*) FROM idx_block WHERE miner = '$HYBRID' AND nonce <> ''")" -ge 1 ] && break
    sleep 0.5
done
MINED="$(psql "SELECT min(height) FROM idx_block WHERE miner = '$HYBRID' AND nonce <> ''")"
[ -n "$MINED" ] || { echo "FAIL: no block of the real miner paid the hybrid address"; exit 1; }
sleep 1
BAL="$(W balance "$WORK" "$API" | grep '^hybrid')"
echo "mined block $MINED pays the hybrid address: $BAL"
[ "$(sed -n 's/.*balance=\([0-9]*\).*/\1/p' <<<"$BAL")" -gt 0 ] || { echo "FAIL: the hybrid account shows no reward"; exit 1; }
echo "OK hybrid address received a mined reward"

# 2. The hybrid account SENDS. It is funded by the devnet faucet so the payment does not wait for the reward to mature.
node "$ROOT/tools/wallet-devnet-fund.mts" "$HYBRID" 5 "$API" >"$WORK/fund1.out"
ID="$(grep -o 'tx [0-9a-f]*' "$WORK/fund1.out" | cut -d' ' -f2)"
W wait "$API" "$ID" 120 >/dev/null
SENT="$(W send "$WORK" "$API" hybrid classical 1)"
echo "$SENT"
grep -q 'scheme=hybrid' <<<"$SENT" || { echo "FAIL: not a hybrid payment"; exit 1; }
SID="$(sed -n 's/.* id=\([0-9a-f]*\)$/\1/p' <<<"$SENT")"
echo "hybrid payment $(W wait "$API" "$SID" 120)"
[ "$(psql "SELECT count(*) FROM idx_tx WHERE id = '$SID' AND sender = '$HYBRID' AND recipient = '$CLASSICAL'")" = 1 ] || { echo "FAIL: the hybrid payment is not indexed"; exit 1; }
echo "OK hybrid account sent a payment and a block confirmed it"

# 3. The classical account of the same phrase still works: it received 1 SWNM above, signs with Ed25519, and sweeps back.
CL="$(W balance "$WORK" "$API" | grep '^classical')"
echo "$CL"
[ "$(sed -n 's/.*spendable=\([0-9]*\).*/\1/p' <<<"$CL")" -ge 100000000 ] || { echo "FAIL: the classical account did not receive 1 SWNM"; exit 1; }
SWEPT="$(W send "$WORK" "$API" classical hybrid all)"
echo "$SWEPT"
grep -q 'scheme=ed25519' <<<"$SWEPT" || { echo "FAIL: the classical payment is not Ed25519"; exit 1; }
CID="$(sed -n 's/.* id=\([0-9a-f]*\)$/\1/p' <<<"$SWEPT")"
echo "classical payment $(W wait "$API" "$CID" 120)"
echo "OK classical (version 0x00) account still receives and sends"

# 4. An Ed25519-only payment from the hybrid address is refused.
FORGED="$(W forged "$WORK" "$API")"
echo "$FORGED"
echo "OK Ed25519-only payment from a hybrid address refused"

# 5. Spend the MINED reward itself once it has matured (720 blocks): the spendable balance grows beyond what the faucet gave.
spendable() { W balance "$WORK" "$API" | sed -n 's/^hybrid .*spendable=\([0-9]*\).*/\1/p'; }
BASE="$(spendable)"
echo "hybrid spendable after the first payment: $BASE; waiting up to ${MATURITY_WAIT} s for a mined reward to mature..."
for _ in $(seq 1 "$MATURITY_WAIT"); do
    [ "$(spendable)" -gt "$BASE" ] && break
    sleep 1
done
if [ "$(spendable)" -gt "$BASE" ]; then
    ALL="$(W send "$WORK" "$API" hybrid classical all)"
    echo "$ALL"
    AID="$(sed -n 's/.* id=\([0-9a-f]*\)$/\1/p' <<<"$ALL")"
    echo "payment of the mined reward $(W wait "$API" "$AID" 120)"
    echo "OK hybrid account spent a matured mined reward"
else
    echo "NOTE: no mined reward matured within ${MATURITY_WAIT} s (720 blocks); the payments above used faucet funds"
fi
echo "OK wallet-hybrid-devnet"
