# Protocol upgrades

The founder decided on 24 December 2026 that consensus rules may change after genesis by an announced, coordinated upgrade that keeps the genesis, the history and the balances. An upgrade is a release whose new rule applies from a stated block height. No upgrade is scheduled at the moment.

## Upgrades made

| Height | Release | What changed |
| --- | --- | --- |
| 300 | 0.1.0-mainnet.6 | The ticket alone decides the winner: every attempt whose score is above zero has the same chance. Treated as urgent, in the first day of the chain, with a shorter notice than those below |

## What never changes (commitment)

20,000,000 SWNM at most; the emission schedule; the split of the subsidy; the burns; the testnet program limits; no seizure or edit of balances. This is a written promise backed by code and tests, not a technical impossibility.

## Notice

- Ordinary upgrade: at least 30 days, counted both in blocks (21,600) and in time.
- Emergency, for a flaw that could create coins, take balances, forge signatures, split or stop the chain: at least 72 hours (never below 24 hours while blocks are produced), with a public report within 14 days.

Every announcement states the rules changed, the activation height, the release with checksums and signature, and what happens to a node that does not upgrade.

## For operators

Nothing updates itself. Read the announcement, check the signature, install before the activation height. A node whose build does not match the table registry stops with `TABLE BUILD MISMATCH` instead of following: install the matching release.
