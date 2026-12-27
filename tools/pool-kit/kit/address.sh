#!/usr/bin/env bash
# A new account for the test network (a worker, or a pool): writes its key under run/keys and prints its address. Test keys: never
# send real value to them, and never put a real key in this kit.
#
#   ./address.sh <name>
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN="${KIT_RUN:-$K/run}"
NAME="${1:?name of the account}"
mkdir -p "$RUN/keys"
[ -f "$RUN/keys/$NAME.key" ] || "$K/bin/swanomaly-pool" keygen --out "$RUN/keys/$NAME.key" --network mainnet --classical >"$RUN/keys/$NAME.txt"
grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/$NAME.txt" | head -1
