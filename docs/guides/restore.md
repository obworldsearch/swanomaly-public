# Backup and restore

| What | Back up | Restore |
| --- | --- | --- |
| Wallet | The 24 words, on paper | "Restore" in any Swanomaly wallet; check the address |
| Solo miner | Nothing but the configuration: it holds no key | Download the miner again |
| Pool | The 24-word phrase file and key file, and the pool data directory (the ledger of what is owed) | Restore the key file and the data directory together, then `swanomaly-pool owed` before any payout |
| Node | Nothing is required: the chain can be downloaded again | `init` with the same genesis, then sync (from the start, or `--fast-sync` at a trusted block) |

Never copy a node data folder to a second machine that runs at the same time: it holds the node's identity. Check a state snapshot with `swanomaly-node snapshot-verify <file>`.

If your words are lost and your device too, the coins are lost. If someone else has your words, move the coins to a new wallet at once.
