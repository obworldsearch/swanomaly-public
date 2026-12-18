#!/usr/bin/env bash
# Every public app on one devnet, for trying them by hand on this computer (ADR 0040-0044):
# node, indexer, public API, device relay, explorer, website, web wallet, the desktop app's
# interface over its real core, a simulated rig and the mobile app's web preview. Run with
#   SWANOMALY_DEV_PORTS="3100 3200 3300 3400 5173 38550 38560" tools/dev.sh tools/demo-devnet.sh
# after the release builds (see `just demo-devnet`). Runs until stopped.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    pkill -f explorer-devnet.sh 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT
wait_for() { for _ in $(seq 1 300); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }

"$ROOT/tools/explorer-devnet.sh" 0 >"$WORK/devnet.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/devnet.log" "explorer ready"
mkdir -p "$WORK/desktop"
printf '{"network":"devnet","node":"http://127.0.0.1:38546","api":"http://127.0.0.1:38550"}\n' >"$WORK/desktop/config.json"
"$BIN/swanomaly-desktop-bridge" --data "$WORK/desktop" >"$WORK/bridge.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/bridge.log" "desktop bridge on"
(cd "$ROOT/apps/desktop" && node_modules/.bin/vite --host 0.0.0.0 --port 5173 --strictPort >"$WORK/vite.log" 2>&1) &
PIDS+=($!)
wait_for "$WORK/vite.log" "ready in"
"$BIN/swanomaly-device-relay" rig-sim --relay ws://127.0.0.1:38560 --advertise ws://localhost:38560 >/target/demo-rig.log 2>&1 &
PIDS+=($!)
wait_for /target/demo-rig.log "pairing code"
node "$ROOT/tools/mobile-web-serve.mjs" "$ROOT/apps/mobile/dist" 3400 http://127.0.0.1:38550 >"$WORK/mobile.log" 2>&1 &
PIDS+=($!)
wait_for "$WORK/mobile.log" "mobile web preview"
cat <<EOF
================ Swanomaly devnet ready ================
Website        http://localhost:3200
Explorer       http://localhost:3100
Web wallet     http://localhost:3300
Desktop app    http://127.0.0.1:5173   (use 127.0.0.1, not localhost)
Mobile app     http://localhost:3400
Public API     http://localhost:38550/v1/status
Rig pairing code (paste it in the mobile app, Rigs):
$(grep -o "swanomaly-pair:[^ ]*" /target/demo-rig.log)
Fund an address with devnet SWNM:
  docker exec -w /work <container> node tools/wallet-devnet-fund.mts <dswnm1... address> <SWNM>
=====================================================
EOF
wait
