#!/usr/bin/env bash
# Everything after the download: build the files, run the harness, apply the pass lines. No network.
#   run.sh <download folder> <new out folder>        (absolute paths; from Git Bash)
set -euo pipefail
export MSYS_NO_PATHCONV=1
ROOT="$(cd "$(dirname "$0")/../../.." && pwd -W 2>/dev/null || pwd)"
MODEL="$ROOT/../swanomaly-discovery-model"
IN="$1"; OUT="$2"
mkdir -p "$OUT"
[ -z "$(ls -A "$OUT")" ] || { echo "out folder not empty" >&2; exit 1; }
py() { docker run --rm --network none --cpus 4 --memory 2g -v "$ROOT:/repo:ro" -v "$MODEL:/model:ro" -v "$IN:/in:ro" -v "$OUT:/data" swanomaly-discovery:1 python -B "$@"; }
dev() { docker run --rm --network none --cpus 4 --memory 3g -v "$ROOT:/work:ro" -v swanomaly-cargo-registry:/usr/local/cargo/registry:ro -v d3-target:/tmp/target -e CARGO_TARGET_DIR=/tmp/target -v "$OUT:/data" -w /work swanomaly-dev:11 "$@"; }
py /repo/tools/real-data/solution_a/build_catalogue.py /in /data
py /repo/tools/real-data/solution_a/build_tess_lc.py /model /in /data
dev cargo build --release --offline --locked -q -p swanomaly-mined-train --examples
dev bash tools/real-data/solution_a/harness.sh
py /repo/tools/real-data/solution_a/evaluate.py /model /data
