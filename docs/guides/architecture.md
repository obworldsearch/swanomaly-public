# Architecture

## Parts

| Part | Where | Role |
| --- | --- | --- |
| Node | `crates/swanomaly-node` | Checks every block (by replaying it), keeps the chain and the state, gossips, serves RPC and gRPC |
| Consensus and state | `crates/swanomaly-consensus`, `-state`, `-primitives` | Block validity, difficulty, table draw, rewards, transactions |
| Tables | `tables/`, `crates/swanomaly-engines`, `-fixmath`, `-prng`, `engine-*` | Deterministic fixed-point simulators (CPU and CUDA engines) and their golden vectors |
| Miner | `crates/swanomaly-miner`, `miner-core` | Runs attempts, publishes blocks and shares; can start a node beside itself |
| Pool | `crates/swanomaly-pool` | One payout address in templates, accounting and payouts off chain |
| Model training | `crates/swanomaly-mined-train` | Integer training steps that every node computes |
| Explorer back end | `crates/indexer`, `crates/public-api` | PostgreSQL index and the public HTTP/WebSocket API |
| Applications | `apps/`, `packages/` | Website, explorer, web wallet, desktop, mobile, TypeScript SDK and wallet libraries |

```
miner  --gRPC: template, block, shares-->  node  <--libp2p-->  other nodes
wallet --HTTP-->  public API  <--  indexer  <--  node
```

## Life of a block

1. A node draws the table of the next block from the chain and hands out a template that names the miner's payout address.
2. The miner picks a nonce; the seed is derived from the template and the nonce; the table's simulator runs from the seed.
3. If the simulated event is rare enough and the ticket is under the target, the miner publishes the block, with its nonce and the digest of its trace.
4. Every node runs the same attempt again (and every paid share) and accepts the block only if it gets the same digest, rarity and ticket. No committee signs anything.
5. While applying the block, every node takes one training step of the model of the drawn table (and of each training-only model).

## Two different computations

| | Mining work | Model training |
| --- | --- | --- |
| What | Simulation attempts | One small gradient step on a fixed data file |
| Who | Miners (and nodes, which replay the winners) | Full nodes only |
| Grows with more miners | Yes, difficulty follows | No |

The data a model learns from are not produced by mining.

## Deeper reading

The [white paper](../whitepaper/WHITEPAPER.md) is the full public description.
