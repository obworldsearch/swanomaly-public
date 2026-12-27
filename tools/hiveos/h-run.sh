#!/usr/bin/env bash
# HiveOS custom miner, step 2: runs the miner; its log goes where h-stats.sh reads it. HiveOS executes this file.
DIR="$(cd "$(dirname "$0")" && pwd)" || exit 1
cd "$DIR" || exit 1
. ./h-manifest.conf
if [[ ! -s $CUSTOM_CONFIG_FILENAME ]]; then
    echo "No configuration: set the wallet in the flight sheet" >&2
    sleep 30
    exit 1
fi
mkdir -p "$(dirname "$CUSTOM_LOG_BASENAME")"
args=()
while IFS= read -r line; do args+=("$line"); done < "$CUSTOM_CONFIG_FILENAME"
# The card indices of --gpu-device are then those of the PCI slots, as HiveOS numbers them.
export CUDA_DEVICE_ORDER=PCI_BUS_ID
# The full path: h-stats.sh finds the running miner by it.
exec "$DIR/swanomaly-miner" "${args[@]}" 2>&1 | tee "${CUSTOM_LOG_BASENAME}.log"
