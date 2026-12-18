#!/usr/bin/env bash
# Cross-builds the Windows CUDA engine libraries (windows-x86_64-cuda.dll) of the launch tables that have a GPU engine
# (ATM-11 has none), in the Windows cross-build image. The engines reach the GPU through the driver API (nvcuda.dll at run time),
# so nothing of the CUDA toolkit is needed here: the device code comes from the fat binaries of tools/build-cuda-fatbins.sh
# (crates/engine-cuda/out). Layout of <out-dir>: <table>-v<n>/windows-x86_64-cuda.dll, as the runbook expects.
#
#   SWANOMALY_DEV_IMAGE=swanomaly-dev-win:2 tools/dev.sh tools/build-cuda-engines-windows.sh /work/.cargo-target/win-cuda
set -euo pipefail

OUT="${1:?usage: tools/build-cuda-engines-windows.sh <out-dir>}"
TARGET="${CARGO_TARGET_DIR:-/target}"
TRIPLE=x86_64-pc-windows-gnu
TABLES=(atm-03/v1 atm-03/v2 atm-04/v1 oce-01/v1 swx-01/v1 swx-04/v1 spa-06/v1 ene-01/v1 cyb-01/v1 spa-02/v1 mth-02/v1 fin-01/v1 phy-12/v2 swx-01/v2 fin-01/v2)
export SWN_CUDA_DIR="${SWN_CUDA_DIR:-$PWD/crates/engine-cuda/out}"
dir="$TARGET/engines-win-cuda"
for t in "${TABLES[@]}"; do
    code="${t%/*}-${t#*/}"
    crate="engine-$code"
    lib="${crate//-/_}.dll"
    CARGO_TARGET_DIR="$dir" cargo build -q --release --target "$TRIPLE" -p "$crate" --features cuda
    mkdir -p "$OUT/$code"
    cp "$dir/$TRIPLE/release/$lib" "$OUT/$code/windows-x86_64-cuda.dll"
done
find "$OUT" -name windows-x86_64-cuda.dll | sort
