#!/usr/bin/env python3
"""Reads the chain from a public API or from your own node: no key, no transaction.

    python3 packages/sdk-python/examples/quickstart.py api http://127.0.0.1:38550
    python3 packages/sdk-python/examples/quickstart.py node http://127.0.0.1:9545
"""

import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

from swanomaly_sdk import NodeRpc, PublicApi, SwanomalyError, format_swnm  # noqa: E402


def from_api(url):
    api = PublicApi(url)
    status = api.status()
    print(f"height {status['height']}, tip {status['hash'][:16]}")
    latest = api.blocks(limit=1)[0]
    account = api.account(latest["miner"])
    print(f"block {latest['height']}: miner {latest['miner']}")
    print(f"balance {format_swnm(account['balance'])} SWNM, spendable {format_swnm(account['spendable'])} SWNM")
    print(f"supply {format_swnm(api.supply()['total_supply'])} SWNM")


def from_node(url):
    node = NodeRpc(url)
    info = node.network_info()
    print(f"network {info['network']}, height {info['height']}, {info['peers']} peers")
    draw = node.draw()
    print(f"table of the next block: {draw['table_id']} among {draw['active_tables']} active")
    print(f"total supply {format_swnm(node.tokenomics()['total_supply'])} SWNM")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("api", "node"):
        sys.exit(__doc__)
    try:
        (from_api if sys.argv[1] == "api" else from_node)(sys.argv[2])
    except SwanomalyError as error:
        sys.exit(f"error: {error}")
