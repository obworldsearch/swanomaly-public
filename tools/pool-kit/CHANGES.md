# What changed since the public code of 21 December 2026 (commit e084b98), for a pool

Compared file by file: the public commit and the version of this kit (see `VERSION`).

## Unchanged: the mining protocol

- Block, template, share and transaction encodings (`swanomaly-primitives`), hashes, the share and block targets, the lottery and
  reward rules (`swanomaly-consensus`), signatures (`swanomaly-crypto`), the table engines: no source line changed.
- Calls a pool serves and calls it makes: `GetTemplate`, `SubscribeWork`, `SubmitShare`, `SubmitBlock`, `GetNetworkInfo`,
  `GetTableRegistry`, `Pool.SubmitPoolShare`, `Pool.GetPoolInfo`. Same messages, same header `x-swanomaly-worker`.
- Template `version` is 1 and `flags` 0, the only ones a node of this version accepts. Check a share against the version and flags
  of the template your node served, not against a constant: your pool then keeps working when a later node changes them.

A pool that works with the official miner of the public commit needs no change to serve work and count shares.

## Changed in `node.proto` (additions only)

- New call `Node.GetModelWeights` (`ModelWeightsRequest`, `ModelWeightsReply`): reads a model and its weights. The miner does not
  call it on a pool; a pool may answer `Unimplemented`.
- New field `ModelInfo.training_only = 9`.

Code generated from the old file keeps working: unknown fields are skipped. A pool server generated from the new file has one more
method to implement.

## Changed node behaviour a pool sees

- **No work while the node is catching up.** `GetTemplate` and `SubscribeWork` answer `Unavailable` with the reason until the node
  is in step with its peers (and for up to 30 seconds after a start with peers to reach); a `SubscribeWork` stream ends with that
  error. Subscribe again after a short pause. The node option `--mine-while-behind` overrides it.
- **Training-only tables** (draw weight 0) are trained in every block and never drawn: no template names one, so a pool needs no
  engine for them.
- **Table Registry**: a transaction can no longer add or upgrade a table; new tables and versions arrive with a new release of the
  node, miner and pool.
- A node with no peer option uses the mainnet DNS seeds built into it. The kit starts its node with `--dns-seed none.invalid`, so
  that it contacts nothing.

## Node limits a pool meets

- One client address: 50 gRPC calls a second after a burst of 200, loopback included (`RESOURCE_EXHAUSTED` beyond).
- A node also limits how often it builds templates for a remote client. Keep one work stream per pool address and serve all your
  workers from it.
- A node bounds the work of checking shares. `SubmitShare` may answer `RESOURCE_EXHAUSTED` (`the node is busy checking shares`):
  send the share again for a few seconds. From another machine, an address whose shares fail the replay 5 times in 10 minutes, none
  accepted in between, is not checked for 10 minutes: replay a share yourself before you forward it (`docs/POOL-OPERATORS.md`).

## Changed in the official miner

- With `--node` and `--pool` (pool mining), as before.
- New option `--local-node`: the miner runs a node itself and mines solo on it. It cannot be combined with `--node` or `--pool`.
- On the mainnet, a miner given no package source and no release key takes the public ones. This kit gives both
  (`--package-source file://…`, `--release-key …`), so nothing is downloaded.

## Upgrades

A later protocol version (a new template version or a new kind of transaction) is an upgrade of the node; the pool software must be
upgraded with it, and the change will be announced with the release that carries it.
