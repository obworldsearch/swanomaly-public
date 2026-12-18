#!/usr/bin/env bash
# Desktop app on a devnet (ADR 0043): the public-apps devnet (tools/explorer-devnet.sh), then the
# development bridge over swanomaly-desktop-core and the Vite server of apps/desktop, so the screens can
# be driven in a browser at http://127.0.0.1:5173 against the real Rust core. Run inside the dev
# image with `SWANOMALY_DEV_PORTS="3100 3200 3300 5173 38550 38560"` on tools/dev.sh, after
# `cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay -p swanomaly-desktop-core`
# and `pnpm -r --filter "./apps/*" build`. Stops after the given seconds (0 = never).
#
#   tools/desktop-devnet.sh [seconds]
set -euo pipefail
SECS="${1:-0}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${CARGO_TARGET_DIR:-/target}/release"
DATA="$(mktemp -d)"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    rm -rf "$DATA"
}
trap cleanup EXIT
wait_for() { for _ in $(seq 1 300); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }

# ATM-11 blocks are left to miners, so the desktop app (built-in ATM-11 engine) finds blocks.
SWANOMALY_DEVNET_NODE_ARGS="--leave-to-miners 1011" "$ROOT/tools/explorer-devnet.sh" 0 >"$DATA/devnet.log" 2>&1 &
PIDS+=($!)
wait_for "$DATA/devnet.log" "explorer ready"
# The devnet node of explorer-devnet listens on 38546 (gRPC); the public API on 38550.
mkdir -p "$DATA/app"
printf '{"network":"devnet","node":"http://127.0.0.1:38546","api":"http://127.0.0.1:38550"}\n' >"$DATA/app/config.json"
"$BIN/swanomaly-desktop-bridge" --data "$DATA/app" >"$DATA/bridge.log" 2>&1 &
PIDS+=($!)
wait_for "$DATA/bridge.log" "desktop bridge on"
cd "$ROOT/apps/desktop"
node_modules/.bin/vite --host 0.0.0.0 --port 5173 --strictPort >"$DATA/vite.log" 2>&1 &
PIDS+=($!)
wait_for "$DATA/vite.log" "ready in"
echo "desktop ready: http://127.0.0.1:5173 (bridge 127.0.0.1:5174, data $DATA/app)"
echo "fund the wallet: node tools/wallet-devnet-fund.mts <dswnm1... address> <SWNM>"
if [ "$SECS" -gt 0 ]; then sleep "$SECS"; else wait; fi
