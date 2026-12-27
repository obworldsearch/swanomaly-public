#!/usr/bin/env bash
# Conformance check of a pool (yours, or a reference pool of ./start.sh --pools): one worker, a good share, then forged, repeated,
# stale and misdirected ones. Each line says PASS or FAIL; exit code 1 when one fails.
#
#   ./check.sh <pool url> [<worker address>]
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ $# -ge 1 ] || { sed -n '2,6p' "${BASH_SOURCE[0]}"; exit 2; }
WORKER="${2:-$("$K/address.sh" check)}"
exec "$K/bin/pool_probe" "$1" "$WORKER"
