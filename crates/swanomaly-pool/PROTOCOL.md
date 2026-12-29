# Miner to pool protocol

What `swanomaly-miner --pool` sends and expects, so that a pool can be written without the reference pool. The reference pool is
`crates/swanomaly-pool`; the operator guide is `docs/POOL-OPERATORS.md`. Protocol version 1.

This is **gRPC over HTTP/2**, not Stratum. The miner speaks no other protocol: a `stratum+tcp://` address does not work, and a
`wallet.worker` login is refused (the worker is identified by a bare address).

## 1. Transport

- Service definitions: `crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto` (package `swanomaly.node.v1`).
- A pool serves the service `Pool` (two methods) and five methods of the service `Node`.
- `http://host:port` is HTTP/2 without TLS (h2c). `https://host:port` is HTTP/2 with TLS (ALPN `h2`); the certificate is checked
  against the trust store of the miner's operating system. The reference pool binds plain h2c: put a TLS proxy in front of it.
- Miner command: `swanomaly-miner --node https://POOL_HOST:PORT --payout <worker address> --pool <pool address>`.
- Every call except `GetPoolInfo` carries the metadata `x-swanomaly-worker: <worker address>` (Bech32m, `swnm1...` on mainnet).
  It is a claim, not a proof: anyone can send any address. A pool refuses its own address as a worker (`InvalidArgument`).

## 2. Session, in the order the miner calls

| # | Call | The pool answers |
|---|---|---|
| 1 | `Node.GetNetworkInfo` | `chain_id`, `network` of its node (pass them through). The miner refuses a payout or pool address of another network. |
| 2 | `Pool.GetPoolInfo` | `pool_address` (must equal `--pool`, or the miner stops), `pool_share_bits` (0 to 16), `fee_bps`, `min_payout` (cygnets), `scheme` (free text, shown in the log). |
| 3 | `Node.SubscribeWork{miner = pool address}` | A stream of `TemplateReply`: the current one at once, a new one on every new tip and at least every 30 s. |
| 4 | `Node.GetTableRegistry` | The registry of its node, unchanged (the miner picks the engine of the drawn table from it, and checks the package hash). |
| 5 | `Pool.SubmitPoolShare{raw}` | One `SubmitReply` per share. |
| 6 | `Node.SubmitBlock{raw}` | One `SubmitReply` per block. |

`Node.SubmitShare` is not used in pool mode (the reference pool treats it as `SubmitPoolShare`).

The miner sends at most 20 shares a second. It reconnects (pause 2 s, doubling to 30 s) when the stream ends or fails, and when no
template arrives for 300 s. **A pool that cannot get fresh work must end the stream with an error**, not repeat an old template:
miners would otherwise work on a closed round.

The pool's own node gives no work while it is catching up with its peers: `GetTemplate` and `SubscribeWork` answer `UNAVAILABLE`
with the reason (and the stream ends). Subscribe again after a short pause; do not hand out the last template meanwhile.

## 3. Encoding

`raw`, `template`, `transactions` and `share_payouts` are [Borsh](https://borsh.io): integers little-endian, fixed arrays as bytes,
a vector as `u32` count then the items. An address is 21 bytes (version byte 0x00 or 0x01, then 20 bytes).

`Template`, 201 bytes, in this order:

| Offset | Field | Type |
|---|---|---|
| 0 | `version` (the node's; 1 at launch) | u32 |
| 4 | `chain_id` | u32 |
| 8 | `height` | u64 |
| 16 | `prev_hash` | 32 bytes |
| 48 | `timestamp` | u64 |
| 56 | `table_id` | u32 |
| 60 | `table_version` | u32 |
| 64 | `difficulty_bits` (L) | i64 |
| 72 | `rarity_bits` (b) | i64 |
| 80 | `flags` (the node's; 0 at launch) | u32 |
| 84 | `tx_root` | 32 bytes |
| 116 | `share_root` | 32 bytes |
| 148 | `state_root` | 32 bytes |
| 180 | `miner` | 21 bytes |

`ShareLeaf` (the `raw` of `SubmitPoolShare`), 297 bytes: `template` (201), `nonce` (32), `trace_digest` (32), `ticket` (32).

`Block` (the `raw` of `SubmitBlock`): the header, which is the 201 template bytes then `trace_digest` (32) and `nonce` (32); then
`transactions` (vector of signed transactions) and `share_payouts` (vector of `ShareLeaf`), both exactly as the template reply gave
them. A pool forwards a block to its node unchanged; it only needs the first 265 bytes to check it.

## 4. `TemplateReply`

The miner reads `template` (9), `template_hash` (8), `transactions` (10) and `share_payouts` (12), and checks that the hash matches
the template and that `template.miner` is the pool address. **It stops on a template that pays another address.** A pool gets all
four fields from its own node (`SubscribeWork` with `miner` = pool address) and passes them on unchanged. It must not build them.

## 5. Hashes and the share rule

`H(tag, data)` is BLAKE3 in key-derivation mode with `tag` as the context string.

```text
template_hash = H("swanomaly/v1/template", template bytes)
seed          = H("swanomaly/v1/seed",     template_hash || nonce)
trace_digest  = H("swanomaly/v1/trace",    checkpoint bytes of the simulation run from seed)
ticket        = H("swanomaly/v1/ticket",   trace_digest || template_hash)        read as a 256-bit big-endian integer
```

The target of a level `h` (in units of 1/65,536 bit):

```text
if h <= 0: T = 2^256 - 1
e = 256*65536 - h ;  if e < 0: T = 0
shift = e >> 16 ;  f = e & 0xFFFF
factor = 65536 + ((195766423245049*f + 971821376*f*f + 5127*f*f*f + 2^47) >> 48)
T = min(2^256 - 1, (factor << shift) >> 16)
```

With `L` = `difficulty_bits`, `b` = `rarity_bits`, `k` = `pool_share_bits`:

| Attempt | Ticket below | Score of the simulation |
|---|---|---|
| block | `T(L - b)` | at least the calibrated level of rarity `b` |
| network share (paid by the chain), `b = 0` | `T(L - 6*65536)` | above zero |
| network share, `b > 0` | `T(L - b - 2*65536)` | at least the level of `b - 4*65536` |
| pool share | `T(L - b - 2*65536 - k*65536)`, **or a network share** | the same as a network share |

**On mainnet `b` is 0 from block 300 on** (the open lottery): only the ticket is compared, and an attempt counts when its replay says
so (`wins_block`, `wins_share`). A network share is then 64 times easier than a block (6 bits), not 4 times (2 bits). Two rules follow:

- forward to the node every share under `T(L - 6*65536)`. A pool that still compares with `T(L - 2*65536)` forwards one network share out
  of 16, and the chain cannot pay the others;
- accept every network share, whatever `k` is. The official miner sends them all.

With `b = 0` a pool share is `2^(2+k)` times easier than a block: `k` from 0 to 4 gives the network shares alone, and each bit above 4
doubles their number (`k = 10`: 64 times more shares than the network's). Read `b` from each template, never from a constant.

A pool that only checks the ticket can be cheated for free: a `trace_digest` can be invented until its ticket is low enough. **Every
share must be replayed**: run the simulation of the drawn table from `seed`, compare the digest, check the score. The simulation and
the calibration are not described here; use the published code:

```rust
use swanomaly_state::replay::AttemptReplay;
let out = swanomaly_node::replay::ReferenceReplay.replay(table_id, table_version, &seed, rarity_bits)?;
// out.trace_digest must equal the digest sent; out.wins_share must be true.
```

`cargo run --release -p swanomaly-pool --example share_check` wraps this for a pool written in another language: one share per line
on standard input (hex of the `ShareLeaf`), one answer per line.

## 6. What to do with a share or a block

For a share, in this order (the cheap checks first):

1. Same round as the node: `height`, `prev_hash`, `table_id`, `table_version`, `difficulty_bits`, `rarity_bits`; else `stale`.
2. `miner` is the pool address, `version` and `flags` are those of the template the node serves (never a constant of the pool: the node
   applies an upgrade at its height), `ticket` recomputed, ticket under the pool target.
3. Not seen before, keyed by `seed` (the same nonce on the same template is the same attempt); else `already_known`.
4. Replay.
5. If the ticket is under the network share target, forward the same bytes to `Node.SubmitShare` of the node.

`SubmitReply.status`: the miner counts `pool_share` and `kept` as accepted; `already_known`, `stale` and `round_full` are normal.
A share the pool rejects is answered with an error status (`INVALID_ARGUMENT`), which the miner logs.

For a block: check `miner`, forward to `Node.SubmitBlock`, return the node's status (`extended`, `reorganised`, `side_chain`,
`already_known`, `orphan`). The miner sends the block again (after 250 ms to 8 s) when the answer is `RESOURCE_EXHAUSTED`,
`UNAVAILABLE`, `DEADLINE_EXCEEDED` or `ABORTED`. The block is not sent to `SubmitPoolShare` as well: if the pool wants its finder to
have a share for it, it counts one itself, once the node answers `extended` or `reorganised`.

## 7. Rewards

The chain knows nothing about pools. It pays the winner reward and the paid shares to the address in the template, the pool's. A
block lists and pays at most 128 shares of its own round, and its builder keeps a part of each; the shares of a closed round are no
longer paid. Rewards can be spent 720 blocks after their block. How the pool divides them is its own rule.

## 8. Checking a pool

```sh
cargo run --release -p swanomaly-pool --example pool_probe -- http://POOL_HOST:PORT <worker address>
```

It plays one worker: a good share, the same again, a forged one, an invented digest, a stale one, a misdirected one. It exits with
1 when a check fails. Run it against a test pool.

`crates/swanomaly-pool/example-pool/pool.py` is a small pool written from this page only (Python, no code of the reference pool).
It is an example to read, not a pool to run with value.
