#!/usr/bin/env bash
# Builds the device-only fat binaries of the table engines (crates/engine-cuda/cuda/engine_<name>.cu) with nvcc 13.0 in the official CUDA image, offline, into
# crates/engine-cuda/out/<name>.fatbin. The engine libraries (tables/*/v*/engine, feature `cuda`, SWN_CUDA_DIR=<that directory>) EMBED the file and load it at run time through
# the CUDA *driver* API (nvcuda.dll on Windows, libcuda.so.1 on Linux): no CUDA toolkit and no nvcc on the build machine of the engine (so it can be cross-built to Windows) or on the
# run machine, only the NVIDIA driver. The stable ABI of the binaries (swn_kernel, swn_keys_kernel, swn_scratch_bytes, swn_max_threads) is in swn_launch.cuh.
# Fat binary: Turing to Blackwell (sm_75, 86, 89, 90, 120) plus PTX of sm_120 for newer cards. Only this step needs nvcc and the (already local) image; nothing is downloaded.
#
#   tools/build-cuda-fatbins.sh [name ...]      e.g. fin01 phy12   (default: every engine_*.cu)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
NAMES=("$@")
if [ ${#NAMES[@]} -eq 0 ]; then
    for f in "$ROOT"/crates/engine-cuda/cuda/engine_*.cu; do b="$(basename "$f" .cu)"; NAMES+=("${b#engine_}"); done
fi
mkdir -p "$ROOT/crates/engine-cuda/out"
docker run --rm -v "$ROOT/crates/engine-cuda:/w" -w /w nvidia/cuda:13.0.1-devel-ubuntu22.04 bash -c '
set -e
for n in '"${NAMES[*]}"'; do
    nvcc -O3 -std=c++17 -fatbin cuda/engine_$n.cu -o out/$n.fatbin \
        -gencode arch=compute_75,code=sm_75 -gencode arch=compute_86,code=sm_86 -gencode arch=compute_89,code=sm_89 \
        -gencode arch=compute_90,code=sm_90 -gencode arch=compute_120,code=sm_120 -gencode arch=compute_120,code=compute_120
    echo "built $n.fatbin"
done
'
