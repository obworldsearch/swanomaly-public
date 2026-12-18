#!/usr/bin/env bash
# Builds the desktop interface, serves it with the mock bridge and runs verify.mjs (screenshots, axe, keyboard, reduced motion).
# Inside the dev image:  bash tools/dev.sh bash apps/desktop/dev/run.sh [--ink] [--small] [screen-prefix ...]
set -euo pipefail
cd "$(dirname "$0")/.."
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
node dev/mock-bridge.mjs 5174 >/tmp/mock.log 2>&1 &
PIDS+=($!)
if [ -z "${SKIP_BUILD:-}" ]; then node_modules/.bin/vite build >/tmp/build.log 2>&1 || { tail -30 /tmp/build.log; exit 1; }; fi
node_modules/.bin/vite preview --host 127.0.0.1 --port 5173 --strictPort >/tmp/preview.log 2>&1 &
PIDS+=($!)
for _ in $(seq 1 60); do node -e "fetch(\"http://127.0.0.1:5173/\").then(r=>process.exit(r.ok?0:1)).catch(()=>process.exit(1))" && break; sleep 0.5; done
node dev/verify.mjs "$@"
