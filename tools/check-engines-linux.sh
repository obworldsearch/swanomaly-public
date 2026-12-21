#!/usr/bin/env bash
# The Linux counterpart of tools/check-engines-windows.ps1: runs every Linux engine library found under <dir> against the golden vectors of its table through the real
# engine loader (C ABI), with the miner's own `self-test --engine --table --version --golden --device` (ids read from the table manifests of this checkout). A CUDA library
# (`linux-x86_64-cuda.so`) runs on GPU 0 of the machine (device index 1) and refuses to start if the GPU does not reproduce the reference; the CPU libraries run on the CPU
# (the AVX2 and AVX-512 ones only when this CPU has the instructions, as the miner picks them at run time). Every line must end in 1000/1000 golden vectors.
#
# <dir> holds either <table>-v<n>/linux-x86_64*.so (the output of tools/build-cuda-engines-linux.sh) or the staged tree of tools/package-stage.sh
# (<stage>/tables/<table>-v<n>/engines/linux-x86_64*.so: that checks the very bytes that will be signed). Needs the GPU in the container for the CUDA libraries:
#
#   SWANOMALY_DEV_GPUS=1 tools/dev.sh tools/check-engines-linux.sh /work/.cargo-target/linux-cuda
#   SWANOMALY_DEV_GPUS=1 tools/dev.sh tools/check-engines-linux.sh /work/.cargo-target/stage/tables
#
# With --cuda-only only the CUDA libraries are run; with --speed <seconds> the attempts per second of each library follow its check (the same benchmark as the miner's
# `benchmark`; run it on a quiet machine). Exit status 1 when a library fails or when none is found.
set -euo pipefail

CUDA_ONLY=0
SPEED=0
while [ $# -gt 0 ]; do
    case "$1" in
        --cuda-only) CUDA_ONLY=1; shift ;;
        --speed) SPEED="${2:?--speed needs a number of seconds}"; shift 2 ;;
        *) break ;;
    esac
done
DIR="${1:?usage: tools/check-engines-linux.sh [--cuda-only] [--speed <seconds>] <dir>}"
[ -d "$DIR" ] || { echo "FAIL: $DIR is not a directory" >&2; exit 1; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${CARGO_TARGET_DIR:-/target}/release"
cargo build -q --release -p swanomaly-miner
MINER="$BIN/swanomaly-miner"
FLAGS="$(grep -m1 '^flags' /proc/cpuinfo 2>/dev/null || true)"
has_cpu() { case " $FLAGS " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
FAILED=0
RUN=0
SKIPPED=0
while IFS= read -r lib; do
    name="$(basename "$lib")"
    folder="$(basename "$(dirname "$lib")")"
    if [ "$folder" = engines ]; then folder="$(basename "$(dirname "$(dirname "$lib")")")"; fi
    device=0
    case "$name" in
        *-cuda.so) device=1 ;;
        *-avx512.so) has_cpu avx512f || { echo "skip $folder/$name: this CPU has no AVX-512"; SKIPPED=$((SKIPPED + 1)); continue; } ;;
        *-avx2.so) has_cpu avx2 || { echo "skip $folder/$name: this CPU has no AVX2"; SKIPPED=$((SKIPPED + 1)); continue; } ;;
    esac
    if [ "$CUDA_ONLY" = 1 ] && [ "$device" = 0 ]; then continue; fi
    version="${folder##*-v}"
    code="${folder%-v*}"
    tdir="$ROOT/tables/$code/v$version"
    if [ ! -f "$tdir/manifest.toml" ]; then echo "FAIL $folder/$name: no table $code v$version in this checkout" >&2; FAILED=$((FAILED + 1)); RUN=$((RUN + 1)); continue; fi
    id="$(grep -E '^id *=' "$tdir/manifest.toml" | head -1 | sed -E 's/^id *= *([0-9]+).*/\1/')"
    RUN=$((RUN + 1))
    if out="$("$MINER" self-test --engine "$lib" --table "$id" --version "$version" --golden "$tdir/golden/v$version.json" --device "$device" 2>&1 | tail -1)" \
        && [ -n "$out" ] && [[ "$out" == *"1000/1000 golden vectors" ]]; then
        echo "ok   $folder/$name: $out"
        if [ "$SPEED" != 0 ]; then
            "$MINER" benchmark --table "$id" --version "$version" --seconds "$SPEED" --engine "$lib" --device "$device" 2>&1 \
                | grep "attempts/s" | sed -E 's/^table [0-9]+ v[0-9]+ \(.*\): /     speed: /' || true
        fi
    else
        FAILED=$((FAILED + 1))
        echo "FAIL $folder/$name: ${out:-no output}"
    fi
done < <(find "$DIR" -name 'linux-x86_64*.so' | sort)
if [ "$RUN" -eq 0 ]; then echo "FAIL: no linux-x86_64*.so to check under $DIR" >&2; exit 1; fi
if [ "$FAILED" -ne 0 ]; then echo "$FAILED of $RUN engine libraries failed"; exit 1; fi
echo "all $RUN engine libraries pass ($SKIPPED skipped)"
