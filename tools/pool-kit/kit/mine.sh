#!/usr/bin/env bash
# The official miner against a pool of the test network, with the engine packages of this kit.
#
#   ./mine.sh <pool url> <pool address> <worker address> [miner options]
#
# CPU by default. NVIDIA: add --gpu (the log says "mining on the GPU"); add --gpu-only to make sure the processor does not take over.
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN="${KIT_RUN:-$K/run}"
[ $# -ge 3 ] || { sed -n '2,7p' "${BASH_SOURCE[0]}"; exit 2; }
URL=$1 POOL=$2 WORKER=$3
shift 3
exec "$K/bin/swanomaly-miner" --node "$URL" --pool "$POOL" --payout "$WORKER" \
    --package-source "file://$K/net/packages" --release-key "$(cat "$K/net/release.pub")" --packages-cache "$RUN/cache" "$@"
