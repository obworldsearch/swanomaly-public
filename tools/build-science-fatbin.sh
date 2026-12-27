#!/usr/bin/env bash
# Builds the graphics kernel of the optional scientific computing (crates/swanomaly-science/cuda/science.cu) with nvcc 13.0 in the official
# CUDA image, offline, into crates/swanomaly-science/cuda/out/science.fatbin. The crate embeds it at build time and loads it at run time through the
# CUDA driver API (no CUDA toolkit on the build or run machine). Run it BEFORE building the programs: without the file they compute science on the
# processor only. Same card generations as the table engines (tools/build-cuda-fatbins.sh).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
mkdir -p "$ROOT/crates/swanomaly-science/cuda/out"
docker run --rm --network none --memory 4g --cpus 4 -v "$ROOT/crates/swanomaly-science/cuda:/w" -w /w nvidia/cuda:13.0.1-devel-ubuntu22.04 \
    nvcc -O3 -std=c++17 -fatbin science.cu -o out/science.fatbin \
    -gencode arch=compute_75,code=sm_75 -gencode arch=compute_86,code=sm_86 -gencode arch=compute_89,code=sm_89 \
    -gencode arch=compute_90,code=sm_90 -gencode arch=compute_120,code=sm_120 -gencode arch=compute_120,code=compute_120
echo "built crates/swanomaly-science/cuda/out/science.fatbin"
