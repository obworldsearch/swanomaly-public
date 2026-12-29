# Release notes

The downloads, their checksums and their signatures are on https://swanomaly.org/download.

## 0.1.0-mainnet.6 (27 December 2026)

**Every node and miner must run this version or a later one.** An older program does not follow the chain past block 299.

- Protocol upgrade at block 300: the ticket alone decides the winner. Every attempt whose score is above zero counts and has the same chance, so a machine wins in proportion to the simulations it runs. A share is still 64 times easier than a block. Blocks 1 to 299 keep the rule they were mined under.
- Node: when a round has more shares than a block can list, the node keeps the lowest tickets.

## Reference pool, from source (29 December 2026)

For pool operators only. No node, miner or wallet has to be updated, and no rule of the chain changes.

- The pool takes every network share, whatever its `--pool-share-bits`. Since block 300 a value under 4 refused some of them.
- The default of `--pool-share-bits` is 10 instead of 4: small machines have their work counted more often.
- `docs/POOL-OPERATORS.md`, `crates/swanomaly-pool/PROTOCOL.md` and the example pool give the share thresholds in force since block 300. A pool written from the earlier text should compare again: a network share is 64 times easier than a block.

## On the chain since the launch

- Block 302: the Table Council withdrew the table ATM-03 (extreme rainfall). It is no longer drawn and its model is paused. Six tables remain in the draw, at equal weight. No program had to be updated for this.

## Mainnet launch (27 December 2026)

- Public-replay proof of work: every node replays winning attempts and paid shares; no committee.
- Seven mined tables at the genesis, with CPU and CUDA engines; signed packages.
- Eight small models trained in consensus on fixed real-data files.
- Hybrid Ed25519 and ML-DSA-65 addresses.
- Miner with pool mode and an optional local node; reference pool; wallets; explorer and public API.

Known limits are listed in section 12 of the [white paper](../whitepaper/WHITEPAPER.md).
