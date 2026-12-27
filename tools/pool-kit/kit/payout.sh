#!/usr/bin/env bash
# What a reference pool of ./start.sh --pools owes, and its payments. A reward can be paid 720 blocks after the block that
# credits it.
#
#   ./payout.sh prop|solo [--dry-run]     pays the matured balances of at least 0.1 SWNM
#   ./payout.sh prop|solo --owed          earned, matured and paid per worker, in cygnets
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN="${KIT_RUN:-$K/run}"
UPSTREAM="http://${KIT_GRPC:-127.0.0.1:19546}"
POOL="${1:?prop or solo}"
ADDRESS="$(grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/$POOL.txt" | head -1)"
if [ "${2:-}" = "--owed" ]; then
    exec "$K/bin/swanomaly-pool" owed --data-dir "$RUN/pool-$POOL" --upstream "$UPSTREAM"
fi
exec "$K/bin/swanomaly-pool" payout --upstream "$UPSTREAM" --pool-address "$ADDRESS" --data-dir "$RUN/pool-$POOL" \
    --key-file "$RUN/keys/$POOL.key" ${2:+"$2"}
