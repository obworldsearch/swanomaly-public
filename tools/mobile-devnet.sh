#!/usr/bin/env bash
# Mobile app (web preview) on a devnet (ADR 0044): the public-apps devnet (tools/explorer-devnet.sh,
# with the relay), a simulated rig, and the web export of apps/mobile served at :3400 with the API
# on the same origin. Run inside the dev image with
# `SWANOMALY_DEV_PORTS="3100 3200 3300 3400 38550 38560"` on tools/dev.sh, after
# `cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay`,
# `pnpm -r --filter "./apps/*" build` and `pnpm --filter @swanomaly/mobile export:web`.
# Prints the rig's pairing code. Stops after the given seconds (0 = never).
#
#   tools/mobile-devnet.sh [seconds]
set -euo pipefail
SECS="${1:-0}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    rm -rf "$WORK"
}
trap cleanup EXIT
wait_for() { for _ in $(seq 1 300); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }

"$ROOT/tools/explorer-devnet.sh" 0 >"$WORK/devnet.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/devnet.log" "explorer ready"
# The browser reaches the relay through the host's published port.
"$BIN/swanomaly-device-relay" rig-sim --relay ws://127.0.0.1:38560 --advertise ws://localhost:38560 >/target/devnet-rig.log 2>&1 &
PIDS+=($!)
wait_for /target/devnet-rig.log "pairing code"
node "$ROOT/tools/mobile-web-serve.mjs" "$ROOT/apps/mobile/dist" 3400 http://127.0.0.1:38550 >"$WORK/web.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/web.log" "mobile web preview"
echo "mobile ready: http://localhost:3400"
grep -o "swanomaly-pair:[^ ]*" /target/devnet-rig.log | sed 's/^/rig /'
if [ "$SECS" -gt 0 ]; then sleep "$SECS"; else wait; fi
