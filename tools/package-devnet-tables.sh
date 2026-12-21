#!/usr/bin/env bash
# Table packages end to end on a devnet for the launch tables (§9.12, B.8, ADR 0021; generalises tools/package-devnet.sh, which does ATM-11):
# for each table, build its engine library, package and sign it with the PUBLIC DEVNET key, record its package_hash in a devnet genesis
# (a table whose package says version 2 is registered at version 2), start a devnet node that leaves the table to real miners, and mine one
# block with swanomaly-miner using only the engine from the package. Run inside the dev image. Devnet only: nothing here touches a real key.
#
#   tools/package-devnet-tables.sh [table-dir ...]      e.g. tables/phy-12/v2 tables/swx-01/v1 (default: the eleven launch tables)
#
# GPU (ADR 0122): with SWN_CUDA_DIR=<crates/engine-cuda/out> (fat binaries built by tools/build-cuda-fatbins.sh, embedded in the engine and loaded through the NVIDIA driver) a table whose engine crate has the `cuda` feature also gets its CUDA engine
# in the package (`linux-x86_64-cuda.so`, built into $CARGO_TARGET_DIR_GPU, default /target/devnet-gpu); with SWN_GPU_MINE=1 the miner then mines on GPU 0 and the run checks
# that it did; SWN_LINUX_CUDA_DIR=<output of tools/build-cuda-engines-linux.sh> packages those prebuilt libraries instead of building them (the container needs the GPU: SWANOMALY_DEV_GPUS=1 tools/dev.sh env SWN_CUDA_DIR=/work/crates/engine-cuda/out SWN_GPU_MINE=1 tools/package-devnet-tables.sh ...).
set -euo pipefail

BIN="${CARGO_TARGET_DIR:-/target}/release"
DEFAULT=(tables/atm-03/v1 tables/atm-04/v1 tables/oce-01/v1 tables/swx-01/v1 tables/geo-08/v2 tables/ene-01/v1 tables/cyb-01/v1 tables/spa-02/v1 tables/mth-02/v1 tables/fin-01/v1 tables/phy-12/v2)
TABLES=("$@")
[ ${#TABLES[@]} -gt 0 ] || TABLES=("${DEFAULT[@]}")
WORK="$(mktemp -d)"
NODE_PID=""
cleanup() { if [ -n "$NODE_PID" ]; then kill "$NODE_PID" 2>/dev/null || true; fi; }
trap cleanup EXIT
rpc() {
    exec 3<>/dev/tcp/127.0.0.1/28545
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#1}" "$1" >&3
    cat <&3
    exec 3>&-
}

cargo build -q --release -p swanomaly-miner -p swanomaly-pkg
cargo build -q --release -p swanomaly-node --features devnet
"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"
PASS=0
FAIL=0
for dir in "${TABLES[@]}"; do
    code="$(basename "$(dirname "$dir")")-$(basename "$dir")"
    crate="engine-${code}"
    lib="lib${crate//-/_}.so"
    id="$(grep -E '^id *=' "$dir/manifest.toml" | head -1 | sed -E 's/^id *= *([0-9]+).*/\1/')"
    version="$(grep -E '^version *=' "$dir/manifest.toml" | head -1 | sed -E 's/^version *= *([0-9]+).*/\1/')"
    echo "== $code (table $id v$version)"
    mkdir -p "$WORK/$code/cdn"
    cargo build -q --release -p "$crate"
    GPU_ARGS=()
    GPU_MINE=()
    if [ -n "${SWN_LINUX_CUDA_DIR:-}" ] && grep -q '^cuda = ' "$dir/engine/Cargo.toml"; then
        # The library built and checked by tools/build-cuda-engines-linux.sh and tools/check-engines-linux.sh, the very file that tools/package-stage.sh stages.
        [ -f "$SWN_LINUX_CUDA_DIR/$code/linux-x86_64-cuda.so" ] || { echo "FAIL $code: no CUDA engine in $SWN_LINUX_CUDA_DIR" >&2; exit 1; }
        GPU_ARGS=(--engine "linux-x86_64-cuda.so=$SWN_LINUX_CUDA_DIR/$code/linux-x86_64-cuda.so")
        if [ -n "${SWN_GPU_MINE:-}" ]; then GPU_MINE=(--gpu); fi
    elif [ -n "${SWN_CUDA_DIR:-}" ] && grep -q '^cuda = ' "$dir/engine/Cargo.toml"; then
        GPU_TARGET="${CARGO_TARGET_DIR_GPU:-/target/devnet-gpu}"
        if CARGO_TARGET_DIR="$GPU_TARGET" cargo build -q --release -p "$crate" --features cuda; then
            GPU_ARGS=(--engine "linux-x86_64-cuda.so=$GPU_TARGET/release/$lib")
            if [ -n "${SWN_GPU_MINE:-}" ]; then GPU_MINE=(--gpu); fi
        else
            echo "note: the CUDA engine of $code did not build (is its fatbin in SWN_CUDA_DIR?); CPU only"
        fi
    fi
    "$BIN/swanomaly-pkg" manifest --from "$dir/manifest.toml" --out "$WORK/$code/manifest.public.toml" >/dev/null
    OUT="$("$BIN/swanomaly-pkg" build --manifest "$WORK/$code/manifest.public.toml" \
        --engine "linux-x86_64.so=$BIN/$lib" "${GPU_ARGS[@]}" --devnet --out "$WORK/$code/pkg.aurpkg")"
    HASH="$(echo "$OUT" | grep '^package_hash' | cut -d' ' -f2)"
    mv "$WORK/$code/pkg.aurpkg" "$WORK/$code/cdn/$HASH.aurpkg"
    "$BIN/swanomaly-pkg" verify "$WORK/$code/cdn/$HASH.aurpkg" --release-key devnet --hash "$HASH" --table "$id" --version "$version"
    "$BIN/swanomaly-node" genesis set-packages --genesis "$WORK/genesis.json" --package "$WORK/$code/cdn/$HASH.aurpkg" \
        --release-key devnet --out "$WORK/$code/genesis-packages.json"
    rm -rf "$WORK/$code/node"
    "$BIN/swanomaly-node" devnet --genesis "$WORK/$code/genesis-packages.json" --data-dir "$WORK/$code/node" \
        --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 --block-time-ms 50 --leave-to-miners "$id" >"$WORK/$code/node.log" 2>&1 &
    NODE_PID=$!
    for _ in $(seq 1 100); do grep -q "gRPC listening" "$WORK/$code/node.log" && break; sleep 0.2; done
    REGISTRY="$(rpc '{"jsonrpc":"2.0","id":1,"method":"get_table_registry","params":{}}')"
    if [[ "$REGISTRY" != *"$HASH"* ]]; then
        echo "FAIL $code: the registry does not record the package hash"
        FAIL=$((FAIL + 1))
        kill "$NODE_PID" 2>/dev/null || true; NODE_PID=""; continue
    fi
    if timeout 600 "$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --blocks 1 --no-builtin \
        --package-source "file://$WORK/$code/cdn" --packages-cache "$WORK/$code/cache" "${GPU_MINE[@]}" >"$WORK/$code/miner.log" 2>&1 \
        && grep -q "engine loaded from package" "$WORK/$code/miner.log" && grep -q "block published" "$WORK/$code/miner.log" \
        && { [ "${#GPU_MINE[@]}" -eq 0 ] || grep -q "mining on the GPU" "$WORK/$code/miner.log" || grep -q "CPU engine is faster" "$WORK/$code/miner.log"; }; then
        if [ "${#GPU_MINE[@]}" -eq 0 ]; then
            echo "OK $code: the engine came from the package and a block was mined"
        elif grep -q "mining on the GPU" "$WORK/$code/miner.log"; then
            echo "OK $code: the CUDA engine came from the package and a block was mined on the GPU"
        else
            echo "OK $code: the CUDA engine loaded, but the CPU engine measured faster for this table: the block was mined on the CPU"
        fi
        PASS=$((PASS + 1))
    else
        echo "FAIL $code: see the miner log"
        sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/$code/miner.log" | tail -8
        FAIL=$((FAIL + 1))
    fi
    if [ "${#GPU_MINE[@]}" -gt 0 ]; then
        sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/$code/miner.log" | grep -E "attempts_per_s|CPU engine is faster|mining on the GPU" | sed -E 's/^[^ ]+ +//' | cut -c1-230 || true
    fi
    kill "$NODE_PID" 2>/dev/null || true
    wait "$NODE_PID" 2>/dev/null || true
    NODE_PID=""
done
echo "devnet packaging: $PASS ok, $FAIL failed"
[ "$FAIL" -eq 0 ]
