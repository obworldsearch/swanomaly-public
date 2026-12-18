#!/usr/bin/env bash
# HiveOS custom miner, step 1: turns the flight-sheet fields into the miner's command line (one argument per line in miner.args).
#   Pool URL    (CUSTOM_URL)          -> the node gRPC endpoint, e.g. https://node-us-central.swanomaly.org (empty: the default below)
#   Wallet      (CUSTOM_TEMPLATE)     -> your payout address (swnm1... on mainnet, tswnm1... on testnet, dswnm1... on devnet)
#   Extra config(CUSTOM_USER_CONFIG)  -> extra miner arguments, e.g. --threads 12 --gpu --pool <pool address>
[[ -z $CUSTOM_URL ]] && CUSTOM_URL="@DEFAULT_NODE@"
if [[ -z $CUSTOM_TEMPLATE ]]; then
    echo "Wallet is empty: put your Swanomaly payout address in the Wallet field of the flight sheet" >&2
    exit 1
fi
. "$(dirname "$0")/h-manifest.conf"
{
    printf '%s\n' --node "$CUSTOM_URL" --payout "$CUSTOM_TEMPLATE" --packages-cache "/hive/miners/custom/$CUSTOM_NAME/cache" \
        --package-source "@DEFAULT_PACKAGES@" --release-key "@DEFAULT_RELEASE_KEY@"
    # Extra arguments: split on spaces, as the Hive text box gives them.
    for a in $CUSTOM_USER_CONFIG; do printf '%s\n' "$a"; done
} > "$CUSTOM_CONFIG_FILENAME"
