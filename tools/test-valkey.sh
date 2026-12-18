#!/usr/bin/env bash
# Device relay tests against a throw-away Valkey in the dev image (ADR 0042, SWANOMALY_TEST_VALKEY).
set -euo pipefail
DIR="$(mktemp -d)"
valkey-server --port 56379 --bind 127.0.0.1 --save '' --appendonly no --dir "$DIR" --daemonize yes --pidfile "$DIR/valkey.pid" >/dev/null
trap 'kill "$(cat "$DIR/valkey.pid")" 2>/dev/null || true; rm -rf "$DIR"' EXIT
for _ in $(seq 1 50); do valkey-cli -p 56379 ping >/dev/null 2>&1 && break; sleep 0.1; done
export SWANOMALY_TEST_VALKEY="redis://127.0.0.1:56379"
cargo test --color never -p swanomaly-device-relay "$@"
