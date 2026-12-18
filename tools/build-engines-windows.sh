#!/usr/bin/env bash
# Cross-builds the Windows engine libraries of every launch table (B.8 layout: windows-x86_64.dll portable and
# windows-x86_64-avx2.dll) and the Windows miner, in the Windows cross-build image (tools/devcontainer/Dockerfile.windows).
# The libraries cannot run in the Linux container: check them on a Windows machine with tools\check-engines-windows.ps1
# (every library against its golden vectors through the C ABI, §12.4, §12.9), then package them with `swanomaly-pkg build`.
#
#   SWANOMALY_DEV_IMAGE=swanomaly-dev-win:1 tools/dev.sh tools/build-engines-windows.sh <out-dir>
set -euo pipefail

OUT="${1:?usage: tools/build-engines-windows.sh <out-dir>}"
TARGET="${CARGO_TARGET_DIR:-/target}"
TRIPLE=x86_64-pc-windows-gnu
TABLES=(atm-11/v1 atm-03/v1 atm-03/v2 atm-04/v1 oce-01/v1 swx-01/v1 swx-04/v1 spa-06/v1 ene-01/v1 cyb-01/v1 spa-02/v1 mth-02/v1 fin-01/v1 phy-12/v2 swx-01/v2 fin-01/v2)
mkdir -p "$OUT"
cargo build -q --release --target "$TRIPLE" -p swanomaly-miner
cp "$TARGET/$TRIPLE/release/swanomaly-miner.exe" "$OUT/"
for level in portable:x86-64:windows-x86_64.dll avx2:x86-64-v3:windows-x86_64-avx2.dll; do
    IFS=: read -r name cpu file <<<"$level"
    dir="$TARGET/engines-win-$name"
    for t in "${TABLES[@]}"; do
        code="${t%/*}-${t#*/}"
        crate="engine-$code"
        lib="${crate//-/_}.dll"
        RUSTFLAGS="-C target-cpu=$cpu" CARGO_TARGET_DIR="$dir" cargo build -q --release --target "$TRIPLE" -p "$crate"
        mkdir -p "$OUT/$code"
        cp "$dir/$TRIPLE/release/$lib" "$OUT/$code/$file"
    done
done
find "$OUT" -type f | sort
