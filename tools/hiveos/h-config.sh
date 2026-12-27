#!/usr/bin/env bash
# HiveOS custom miner, step 1: turns the flight-sheet fields into the miner's command line (one argument per line in miner.args).
# HiveOS SOURCES this file into its own shell: never "exit" here, and find the folder with BASH_SOURCE ($0 is the HiveOS script).
#   Pool URL    (CUSTOM_URL)          -> the node gRPC endpoint, e.g. https://node-us-central.swanomaly.org (empty: the default below)
#   Wallet      (CUSTOM_TEMPLATE)     -> your payout address (swnm1... on mainnet, tswnm1... on testnet, dswnm1... on devnet)
#   Extra config(CUSTOM_USER_CONFIG)  -> extra miner arguments, e.g. --mode cpu+gpu --gpu-device 0,1 --threads 12 --pool <pool address>
#                                        (--mode auto | cpu | gpu | cpu+gpu; without --gpu-device every NVIDIA card)
. "$(dirname "${BASH_SOURCE[0]}")/h-manifest.conf"
[[ -z $CUSTOM_URL ]] && CUSTOM_URL="@DEFAULT_NODE@"
# "address.worker" is the usual Hive template: an address has no dot, so what follows one is the worker name.
if [[ -z ${CUSTOM_TEMPLATE%%.*} ]]; then
    echo "Wallet is empty: put your Swanomaly payout address in the Wallet field of the flight sheet" >&2
    rm -f "$CUSTOM_CONFIG_FILENAME"
    return 1
fi
{
    printf '%s\n' --node "$CUSTOM_URL" --payout "${CUSTOM_TEMPLATE%%.*}" --packages-cache "/hive/miners/custom/$CUSTOM_NAME/cache" \
        --package-source "@DEFAULT_PACKAGES@" --release-key "@DEFAULT_RELEASE_KEY@"
    # Extra arguments: split on spaces, as the Hive text box gives them.
    for a in $CUSTOM_USER_CONFIG; do printf '%s\n' "$a"; done
} > "$CUSTOM_CONFIG_FILENAME"
