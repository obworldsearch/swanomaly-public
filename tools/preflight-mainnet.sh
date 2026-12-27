#!/usr/bin/env bash
# Preflight of the MAINNET launch (an internal working paper): the offline checks of tools/preflight-testnet.sh with the mainnet's
# chain id, prefix, ports, keys and the mainnet-only checks (bootnodes, real-data files, alert channel, no miner). No server is contacted.
#
#   tools/preflight-mainnet.sh [--inventory <dir>] [--genesis <file>] [--packages-dir <dir>] ...   (same options as preflight-testnet.sh)
#
# Default inventory: the LOCAL one, .work/launch/inventory-mainnet (made by deploy/scripts/make-mainnet-inventory.mjs).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ARGS=("$@")
case " $* " in
  *" --inventory "*|*" --help "*|*" -h "*) ;;
  *) ARGS=(--inventory "$ROOT/.work/launch/inventory-mainnet" "${ARGS[@]}") ;;
esac
exec bash "$ROOT/tools/preflight-testnet.sh" --network mainnet --profile public-testnet "${ARGS[@]}"
