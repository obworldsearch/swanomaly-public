#!/usr/bin/env bash
# Attempts per second of every launch table's CPU engine and CUDA engine through the real engine libraries (C ABI), on this machine, one table at a time.
# Run it on a quiet machine: the numbers of a loaded one (the AI pilots, a build) are lower for the CPU and, on a laptop sharing its power budget, for the GPU too.
# Needs the engine libraries built by tools/package-devnet-tables.sh (CPU in $CARGO_TARGET_DIR/release, CUDA in $CARGO_TARGET_DIR_GPU/release) and the GPU in the container:
#   SWANOMALY_DEV_GPUS=1 tools/dev.sh env CARGO_TARGET_DIR=/target/devnet-e2e CARGO_TARGET_DIR_GPU=/target/devnet-gpu SWN_CUDA_DIR=/work/crates/engine-cuda/out tools/benchmark-engines.sh [seconds] [table-dir ...]
set -euo pipefail
BIN="${CARGO_TARGET_DIR:-/target}/release"
GPU="${CARGO_TARGET_DIR_GPU:-/target/devnet-gpu}/release"
SECONDS_EACH="${1:-8}"
shift || true
DEFAULT=(tables/atm-03/v1 tables/atm-04/v1 tables/oce-01/v1 tables/swx-01/v1 tables/swx-04/v1 tables/spa-06/v1 tables/ene-01/v1 tables/cyb-01/v1 tables/spa-02/v1 tables/mth-02/v1 tables/fin-01/v1 tables/phy-12/v2)
TABLES=("$@")
[ ${#TABLES[@]} -gt 0 ] || TABLES=("${DEFAULT[@]}")
cargo build -q --release -p swanomaly-miner
for dir in "${TABLES[@]}"; do
    code="$(basename "$(dirname "$dir")")-$(basename "$dir")"
    lib="libengine_${code//-/_}.so"
    id="$(grep -E '^id *=' "$dir/manifest.toml" | head -1 | sed -E 's/^id *= *([0-9]+).*/\1/')"
    version="$(grep -E '^version *=' "$dir/manifest.toml" | head -1 | sed -E 's/^version *= *([0-9]+).*/\1/')"
    echo "== $code (table $id v$version)"
    cargo build -q --release -p "engine-$code"
    if [ -n "${SWN_CUDA_DIR:-}" ]; then CARGO_TARGET_DIR="${CARGO_TARGET_DIR_GPU:-/target/devnet-gpu}" cargo build -q --release -p "engine-$code" --features cuda; fi
    "$BIN/swanomaly-miner" benchmark --table "$id" --version "$version" --seconds "$SECONDS_EACH" --engine "$BIN/$lib" --device 0 2>&1 | grep "attempts/s" | sed -E 's/^table [0-9]+ v[0-9]+ \(.*\): /  CPU: /'
    if [ -f "$GPU/$lib" ]; then
        "$BIN/swanomaly-miner" benchmark --table "$id" --version "$version" --seconds "$SECONDS_EACH" --engine "$GPU/$lib" --device 1 2>&1 | grep "attempts/s" | sed -E 's/^table [0-9]+ v[0-9]+ \(.*\): /  GPU: /'
    else
        echo "  GPU: no CUDA engine built"
    fi
done
