#!/usr/bin/env bash
# Bit-exactness test of one table's GPU simulation on this machine's GPU against the golden vectors of the Rust reference, and its speed.
#   tools/test-cuda-table.sh <name> <ns> <aux-tag|nullptr> <label> [count=1000] [tile=1]
#   e.g. tools/test-cuda-table.sh fin01 fin01 nullptr FIN-01 1000 640
# Needs crates/engine-cuda/cuda/<name>.cuh (namespace <ns>, function run) and golden/<name>.txt (tools/gen-cuda-golden.cjs). Docker CUDA image, local, offline.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
NAME="$1"; NS="$2"; AUX="$3"; LABEL="$4"; COUNT="${5:-1000}"; TILE="${6:-1}"
if [ "$AUX" != "nullptr" ]; then AUX="\\\"$AUX\\\""; fi
docker run --rm --gpus all -v "$ROOT/crates/engine-cuda:/w" -w /w nvidia/cuda:13.0.1-devel-ubuntu22.04 bash -c "
set -e
nvcc -O3 -std=c++17 -arch=sm_120 -DTABLE_HEADER='\"$NAME.cuh\"' -DTABLE_RUN=$NS::run -DTABLE_AUX=$AUX ${EXTRA:-} -DTABLE_NAME='\"$LABEL\"' -o /tmp/t cuda/test_table.cu
/tmp/t cuda/golden/$NAME.txt $COUNT 0 $TILE
" 2>&1 | grep -v -E "^(==|$|CUDA Version|Container image|This container|By pulling|https://docs|A copy of|WARNING|   Use the)" 
