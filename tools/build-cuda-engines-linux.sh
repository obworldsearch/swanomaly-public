#!/usr/bin/env bash
# Builds the Linux CUDA engine libraries (linux-x86_64-cuda.so) of the launch tables that have a GPU engine (a table whose engine crate has the `cuda` feature;
# ATM-11 has none), the Linux counterpart of tools/build-cuda-engines-windows.sh. The engines reach the GPU through the driver API (libcuda.so.1 at run time), so
# neither nvcc nor the CUDA toolkit is needed to BUILD them: the device code comes from the fat binaries of tools/build-cuda-fatbins.sh (crates/engine-cuda/out), which
# is the only step that needs nvcc (it runs in the local CUDA image, on the host). Run this script inside the dev image; no GPU is needed to build.
# Layout of <out-dir>: <table>-v<n>/linux-x86_64-cuda.so, the same folder names as the Windows engines, so tools/package-stage.sh takes them the same way.
#
#   tools/build-cuda-fatbins.sh                                   (host, once; offline; about a minute per table)
#   tools/dev.sh tools/build-cuda-engines-linux.sh /work/.cargo-target/linux-cuda [table-dir ...]
#
# Without table directories every table of the testnet list and of the mainnet list of tools/package-stage.sh that has the `cuda` feature is built (a directory that
# does not exist in this checkout is skipped). Check the result on a machine with an NVIDIA GPU before packaging it (a package signs whatever it is given):
#
#   SWANOMALY_DEV_GPUS=1 tools/dev.sh tools/check-engines-linux.sh /work/.cargo-target/linux-cuda
set -euo pipefail

OUT="${1:?usage: tools/build-cuda-engines-linux.sh <out-dir> [table-dir ...]}"
shift
TARGET="${CARGO_TARGET_DIR_GPU:-${CARGO_TARGET_DIR:-/target}/cuda-linux}"
export SWN_CUDA_DIR="${SWN_CUDA_DIR:-$PWD/crates/engine-cuda/out}"
TABLES=("$@")
if [ ${#TABLES[@]} -eq 0 ]; then
    # The union of the two lists of tools/package-stage.sh.
    TABLES=(tables/atm-11/v1 tables/atm-03/v1 tables/atm-03/v2 tables/atm-04/v1 tables/oce-01/v1 tables/swx-01/v1 tables/swx-01/v2 tables/swx-04/v1
            tables/geo-08/v2 tables/ene-01/v1 tables/cyb-01/v1 tables/spa-02/v1 tables/spa-06/v1 tables/mth-02/v1 tables/fin-01/v1 tables/fin-01/v2 tables/phy-12/v2)
fi
BUILT=0
FAILED=0
for dir in "${TABLES[@]}"; do
    code="$(basename "$(dirname "$dir")")-$(basename "$dir")"
    crate="engine-$code"
    lib="${crate//-/_}"
    if [ ! -f "$dir/engine/Cargo.toml" ]; then echo "skip $code: no engine crate in this checkout"; continue; fi
    if ! grep -q '^cuda = ' "$dir/engine/Cargo.toml"; then echo "skip $code: no CUDA engine for this table"; continue; fi
    # The fat binary this engine embeds: cuda_driver_backend!("<name>") in its lib.rs, <name>.fatbin in SWN_CUDA_DIR.
    name="$(grep -o 'cuda_driver_backend!("[a-z0-9]*")' "$dir/engine/src/lib.rs" | head -1 | sed -E 's/.*\("([a-z0-9]+)"\)/\1/')"
    if [ -z "$name" ] || [ ! -f "$SWN_CUDA_DIR/$name.fatbin" ]; then
        echo "FAIL $code: no fat binary ${name:-?}.fatbin in $SWN_CUDA_DIR (run tools/build-cuda-fatbins.sh on the host first)" >&2
        FAILED=$((FAILED + 1)); continue
    fi
    if CARGO_TARGET_DIR="$TARGET" cargo build -q --release -p "$crate" --features cuda; then
        mkdir -p "$OUT/$code"
        cp "$TARGET/release/lib$lib.so" "$OUT/$code/linux-x86_64-cuda.so"
        echo "built $code ($name.fatbin)"
        BUILT=$((BUILT + 1))
    else
        echo "FAIL $code: the CUDA engine did not build" >&2
        FAILED=$((FAILED + 1))
    fi
done
find "$OUT" -name linux-x86_64-cuda.so 2>/dev/null | sort
echo "$BUILT CUDA engine libraries built, $FAILED failed"
[ "$FAILED" -eq 0 ] && [ "$BUILT" -gt 0 ]
