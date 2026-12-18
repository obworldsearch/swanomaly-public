#!/usr/bin/env bash
# Builds the ATM-11 engine library for each x86-64 level of B.8 (portable, AVX2, AVX-512),
# checks each against all 1,000 golden vectors through the C ABI (§12.4, §12.9), benchmarks it,
# and leaves the files ready for `swanomaly-pkg build`. Levels the host cannot run are built but
# not run. Run inside the dev image.
#
#   tools/build-engines.sh <out-dir>
set -euo pipefail

OUT="${1:?usage: tools/build-engines.sh <out-dir>}"
TARGET="${CARGO_TARGET_DIR:-/target}"
mkdir -p "$OUT"
cargo build -q --release -p swanomaly-miner

has() { grep -qw "$1" /proc/cpuinfo; }
for level in portable:x86-64:linux-x86_64.so avx2:x86-64-v3:linux-x86_64-avx2.so avx512:x86-64-v4:linux-x86_64-avx512.so; do
    IFS=: read -r name cpu file <<<"$level"
    dir="$TARGET/engines-$name"
    RUSTFLAGS="-C target-cpu=$cpu" CARGO_TARGET_DIR="$dir" cargo build -q --release -p engine-atm-11-v1
    cp "$dir/release/libengine_atm_11_v1.so" "$OUT/$file"
    case "$name" in
        avx2) has avx2 || { echo "$file: built, host lacks AVX2, not run"; continue; } ;;
        avx512) has avx512f || { echo "$file: built, host lacks AVX-512, not run"; continue; } ;;
    esac
    "$TARGET/release/swanomaly-miner" self-test --engine "$OUT/$file"
    "$TARGET/release/swanomaly-miner" benchmark --engine "$OUT/$file" --seconds 5
done
ls -la "$OUT"
