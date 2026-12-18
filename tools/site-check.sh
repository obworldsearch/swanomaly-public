#!/usr/bin/env bash
# Builds the website the way it is deployed, starts it on a local port and runs tools/acceptance/site.mjs
# against it (status, h1, console, overflow at 320/768/1280, axe in both themes, dead links, real 404s).
# Run inside the dev image:   tools/dev.sh tools/site-check.sh [--shots <dir>]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PORT="${SITE_PORT:-3250}"
cd "$ROOT/apps/web"
node node_modules/next/dist/bin/next build
SWANOMALY_PUBLIC_API="${SWANOMALY_PUBLIC_API:-http://127.0.0.1:1}" SWANOMALY_API="${SWANOMALY_API:-http://127.0.0.1:1}" \
  node node_modules/next/dist/bin/next start -p "$PORT" -H 127.0.0.1 >/tmp/site-check.log 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null || true' EXIT
for _ in $(seq 1 60); do curl -fs "http://127.0.0.1:$PORT/about" >/dev/null 2>&1 && break; sleep 1; done
cd "$ROOT/tools/acceptance"
SITE_URL="http://127.0.0.1:$PORT" node site.mjs "$@"
