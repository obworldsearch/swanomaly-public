#!/usr/bin/env bash
# Builds the GPU side of mined training (ADR 0129) with nvcc 13.0 in the official CUDA image, offline, into
# crates/engine-cuda/out/swn_train_spa02.fatbin: device code only, loaded by the miner through the CUDA driver API, so the same file serves Windows and
# Linux and a miner needs only the NVIDIA driver. Fat binary: Turing to Blackwell (sm_75, 86, 89, 90, 120) plus PTX of sm_120 for newer cards.
#
#   tools/build-train-gpu.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
mkdir -p "$ROOT/crates/engine-cuda/out"
docker run --rm -v "$ROOT/crates/engine-cuda:/w" -w /w nvidia/cuda:13.0.1-devel-ubuntu22.04 bash -c '
set -e
nvcc -O3 -std=c++17 -fatbin cuda/kernel_train_spa02.cu -o out/swn_train_spa02.fatbin \
    -gencode arch=compute_75,code=sm_75 -gencode arch=compute_86,code=sm_86 -gencode arch=compute_89,code=sm_89 \
    -gencode arch=compute_90,code=sm_90 -gencode arch=compute_120,code=sm_120 -gencode arch=compute_120,code=compute_120
echo "built swn_train_spa02.fatbin"
'
