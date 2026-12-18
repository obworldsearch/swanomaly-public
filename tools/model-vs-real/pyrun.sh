#!/usr/bin/env bash
# Run a Python script in the dev image with the readers unpacked in .work/pylib, the real data mounted read-only and no network.
# Usage: tools/model-vs-real/pyrun.sh script.py [args]   (script path relative to the repository)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MSYS_NO_PATHCONV=1 docker run --rm --network none --cpus "${PY_CPUS:-2}" --memory 6g \
  -v "$ROOT:/work" -v "$ROOT/../swanomaly-data:/data:ro" -e PYTHONPATH=/work/.work/pylib -w /work \
  "${SWANOMALY_DEV_IMAGE:-swanomaly-dev:11}" python3 "$@"
