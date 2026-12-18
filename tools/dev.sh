#!/usr/bin/env bash
# Run any command inside the Swanomaly developer image (ADR 0003).
# Usage: tools/dev.sh cargo test --workspace
#        tools/dev.sh just test
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="${SWANOMALY_DEV_IMAGE:-swanomaly-dev:11}"

if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
  docker build -t "$IMAGE" "$ROOT/tools/devcontainer"
fi

# Git Bash on Windows rewrites POSIX paths; disable that for the docker arguments.
export MSYS_NO_PATHCONV=1

# SWANOMALY_DEV_PORTS="3100 38550" publishes those ports on the host's loopback only.
PORTS=()
for p in ${SWANOMALY_DEV_PORTS:-}; do PORTS+=(-p "127.0.0.1:$p:$p"); done

# Resource caps protect the host (Docker Desktop saturated once, 2026-11-24): 12 CPUs and 8 GB per
# container by default, changed with SWANOMALY_DEV_CPUS / SWANOMALY_DEV_MEMORY.
CAPS=(--cpus "${SWANOMALY_DEV_CPUS:-12}" --memory "${SWANOMALY_DEV_MEMORY:-8g}")

# SWANOMALY_DEV_GPUS=1 exposes the NVIDIA GPU (driver libraries injected by the container toolkit): CUDA engines and their tests (ADR 0122).
GPU_ARGS=()
if [ -n "${SWANOMALY_DEV_GPUS:-}" ]; then GPU_ARGS=(--gpus all); fi

exec docker run --rm -i \
  "${GPU_ARGS[@]}" \
  "${CAPS[@]}" \
  "${PORTS[@]}" \
  -v "$ROOT:/work" \
  -v swanomaly-cargo-registry:/usr/local/cargo/registry \
  -v swanomaly-cargo-git:/usr/local/cargo/git \
  -v swanomaly-target:/target \
  -w /work \
  "$IMAGE" "$@"
