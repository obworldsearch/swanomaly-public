#!/usr/bin/env bash
# HiveOS custom miner, step 2: runs the miner; its log goes where h-stats.sh reads it.
cd "$(dirname "$0")" || exit 1
. ./h-manifest.conf
mkdir -p "$(dirname "$CUSTOM_LOG_BASENAME")"
args=()
while IFS= read -r line; do args+=("$line"); done < "$CUSTOM_CONFIG_FILENAME"
exec ./swanomaly-miner "${args[@]}" 2>&1 | tee "${CUSTOM_LOG_BASENAME}.log"
