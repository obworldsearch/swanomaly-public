# Swanomaly pool operators guide

Reference pool: `crates/swanomaly-pool` (binary `swanomaly-pool`). Miner side: `swanomaly-miner --pool`.
To write your own pool instead: `crates/swanomaly-pool/PROTOCOL.md` (every message, byte layout and formula).
Basis: ADR 0139 (useful proof of work, no committee, every node replays winning attempts and paid shares).

## 1. What a pool is here

The chain pays a block winner and up to 128 paid shares per round to the **miner address inside the template**. A block lists
shares of its own round only (ADR 0177): each is worth 1/1,024 of the share pool, half for the miner of the share and half for the
builder of the block. A pool that builds a block therefore receives the winner reward, the builder's half of **every** share the
block lists, and the miner's half of its own listed shares. Once the share pool has filled, about 65 % of the miner portion goes to
block builders and about 35 % to share miners (measured on a development chain over 400 blocks: 65.1 % and 34.9 %; no gain is promised). A pool is
a gateway that puts ONE address (the pool address) in every template and splits what the chain pays that address among
the workers who sent it work. Nothing in the protocol knows about pools; the pool is an ordinary miner account.

```
workers (swanomaly-miner --pool)  --gRPC-->  swanomaly-pool  --gRPC-->  ONE upstream node
```

The pool keeps one `SubscribeWork` stream open to the upstream node for the pool address and fans every template
out to its workers. It serves only the miner-facing part of the node API (section 3), plus a small `Pool` service.

## 2. Quick start

What an operator needs: the source of the release (or its binaries), the genesis file of the network, the data files the genesis
names, the addresses of peers (or the built-in seeds), and a node of his own. Nothing has to be asked from anyone: a pool is an
ordinary miner account.

```sh
# 0. Build (Debian or Ubuntu: apt install build-essential clang libclang-dev pkg-config; Rust as in rust-toolchain.toml).
# Three commands, not one: the node is built WITHOUT its default `devnet` feature (a local block producer with known keys,
# for development only), and on its own so that nothing else in the same build can switch it on.
cargo build --release --locked -p swanomaly-node --no-default-features
cargo build --release --locked -p swanomaly-pool
cargo build --release --locked -p swanomaly-miner

# 0b. Your own node, with gRPC on a private address (the pool is its only client).
swanomaly-node init --data-dir /var/lib/swanomaly --genesis genesis.json
swanomaly-node run --data-dir /var/lib/swanomaly --real-data-dir /var/lib/swanomaly-data --grpc 127.0.0.1:18546 \
    --p2p /ip4/0.0.0.0/tcp/18600                 # --bootnode <peer multiaddress> where the network has no built-in seed
# The node hands out no work (Unavailable) until it is in step with its peers.

# 1. Pool key: 64 hex characters in a file, mode 0600. Generated here, never printed or logged.
#    The default is a HYBRID (quantum-resistant, address version 0x01) account: it also writes a 24-word
#    recovery phrase to /secure/pool.key.phrase (0600) and prints the hybrid pool ADDRESS (and the legacy
#    classical address of the same key). Use --classical for an Ed25519-only account (no phrase file).
swanomaly-pool keygen --out /secure/pool.key --network devnet     # same as --hybrid
swanomaly-pool keygen --out /secure/pool.key --network devnet --classical

# 2. Run the pool (listens on 127.0.0.1:28556 by default).
swanomaly-pool serve --upstream http://NODE_HOST:PORT --pool-address <POOL_ADDRESS> --data-dir /var/lib/swanomaly-pool \
    --pool-share-bits 10 --fee-bps 0

# 3. Workers (the worker address and the pool address may each be hybrid or classical)
swanomaly-miner --node http://POOL_HOST:28556 --payout <WORKER_ADDRESS> --pool <POOL_ADDRESS>
#    or in the miner config: [wallet] payout = "<WORKER_ADDRESS>", pool_address = "<POOL_ADDRESS>"

# 4. What is owed, and payouts
swanomaly-pool owed   --data-dir ... [--upstream ...]
swanomaly-pool payout --upstream ... --pool-address ... --data-dir ... --key-file /secure/pool.key --dry-run
swanomaly-pool payout --upstream ... --pool-address ... --data-dir ... --key-file /secure/pool.key
```

`serve` never needs the key. Only `payout` reads the key file, and only to sign transfers.

**Hybrid by default.** A hybrid account signs with two keys at once, Ed25519 and the quantum-resistant ML-DSA-65, and
both must be valid. The price is size: a hybrid payout transaction is about 5.4 KB, so its network fee (10 cygnets per
byte, the consensus rule) is about 0.00054 SWNM per payment (a classical payment is about 30 times smaller); the
pool pays that fee on top of each amount. To open the pool account in a wallet, import the 24 words of
`/secure/pool.key.phrase` (the wallets show the hybrid address as the primary account and the classical address of the
same phrase as an advanced account), then store the phrase offline and delete the file from the host. `keygen`
makes the key of a mainnet pool from the phrase on the mainnet derivation path, so the same phrase opens it in a wallet.
Workers can use either address version as their payout address, and the pool address may be either.
`--start-height` sets where booking starts on a first run (default: the current tip, so history is not booked).

**After a long outage.** A node keeps the balance history of the last 1,440 blocks (about two days). A pool that was down longer
may meet a block it can no longer read: it says so and books nothing more until it is started again with `--start-height` past
that height. The rewards of the blocks skipped stay in the pool account, for the operator to divide by hand.

**The node's limit.** A node allows one client address 50 gRPC calls a second after a burst of 200, on the same machine too, and
the pool is one address: forwarded shares, blocks and booking share that budget. The pool answers its workers' `GetNetworkInfo`
and `GetTableRegistry` from a copy a few seconds old, so that they do not spend it. Pools on the same machine as their node share one budget.

**Many miners behind one address** (a farm, or a proxy without `--trusted-proxy`) count as one client: 32 work streams
(`--max-streams-per-address`), 100 calls a second (`--rate-per-second`; a share costs 4) and half the replay slots. Shares over
that are refused, not queued. Behind a proxy, `--trusted-proxy` is not optional: without it all your workers are that one client,
and five bad shares from one of them shut out all of them for ten minutes.

**TLS.** The pool binds plain HTTP/2. For workers over the internet, put a TLS proxy that speaks HTTP/2 to them (ALPN `h2`)
and h2c to the pool, and give `--trusted-proxy <proxy address>` so that the rate limit stays per client. Workers then use
`--node https://POOL_HOST:PORT`. Example (Caddy):

```text
pool.example.org:443 {
    reverse_proxy h2c://127.0.0.1:28556
}
```

**Two sets of terms** (for instance a proportional port and a solo port): run two pools, each with its own key, address, data
directory and `--listen`, on one node.

**Stale work.** When the node stops sending templates (it is catching up, or the link is dead) for 90 s, the pool drops its work
and ends the workers' streams with an error: miners reconnect and wait instead of mining a closed round.

## 3. Calls a worker can make

| Call | Behaviour |
|---|---|
| `Node.SubscribeWork` | Required `miner` = the pool address. Streams the shared template (always paying the pool). |
| `Node.GetTemplate` | Same, one shot. |
| `Node.SubmitBlock` | The block must pay the pool; forwarded upstream. If the node extends or reorganises, the finder gets a pool share for it. |
| `Node.SubmitShare` | Treated like `Pool.SubmitPoolShare`. |
| `Node.GetNetworkInfo`, `GetTableRegistry` | Forwarded read-only. |
| `Pool.SubmitPoolShare` | Pool share (section 5). Costs 4 rate-limit tokens. |
| `Pool.GetPoolInfo` | Terms: pool address, `pool_share_bits`, `fee_bps`, `min_payout`, scheme name. |
| everything else | `UNIMPLEMENTED`. The pool is not a general node proxy. |

Every call (except `GetPoolInfo`) must carry the gRPC metadata `x-swanomaly-worker: <payout address>`. A call without
it gets `UNAUTHENTICATED`; a worker may not claim to be the pool. There is a per-client rate limit
(`--rate-per-second`), a worker cap (`--max-workers`) and a bound on concurrent replays.

## 4. The worker rule (what the miner enforces)

- With `--pool <addr>`: the miner asks `GetPoolInfo`, refuses a pool whose address differs from `<addr>`, and **refuses
  every template whose miner is not exactly `<addr>`**. Refusal is fatal (no reconnect loop): it is a configuration or
  trust problem, not a network drop.
- Without `--pool`: the miner refuses any template whose miner is not its own `--payout` address, with a clear error. A
  solo miner can therefore never be tricked into mining for someone else's address.
- So a pool cannot make a worker mine for a different address than the one the worker configured. It can only stop
  paying the worker afterwards (section 8).

## 5. Pool shares

On mainnet the lottery is open from block 300 on (`rarity_bits` = 0): the ticket alone decides, and every attempt that counts has the
same chance. A **network share**, which the chain may pay, is 64 times easier than a block: ticket below `T_hash(L-6 bits)`. A **pool
share** is `2^(2+k)` times easier than a block, with `k = pool_share_bits` (default 10, maximum 16): ticket below `T_hash(L-2-k bits)`.
Every network share is also a pool share, whatever `k` is: the pool counts it and forwards it upstream. The formulas, with those of
a chain where `rarity_bits` is above 0, are in `crates/swanomaly-pool/PROTOCOL.md`, section 5.

**Choosing `k`.** More bits give each worker more shares, so a steadier count of small machines, and give the pool more replays.
With 120-second blocks a pool that holds a part `p` of the network receives about `p * 2^(2+k) / 120` shares a second:

| `k` | Shares per block of a pool with 10 % of the network | Replays a second |
|---|---|---|
| 0 to 4 | 6 (the network shares alone) | 0.05 |
| 8 | 102 | 0.9 |
| 10 (default) | 410 | 3.4 |
| 12 | 1,638 | 14 |

One replay takes at most about 10 ms of one processor core. The setting changes how often work is counted, not what the chain pays.

Changed on 29 December 2026: the default was 4, and a value under 4 refused some network shares since block 300. The
meaning of `k` is the same as before, so a pool that states its own value keeps it. The reference pool is built from source: update
the source, build `swanomaly-pool` again and restart it. The node and the miners need no update.

The pool replays every share with the same reference simulator a node uses (`ReferenceReplay`) before it counts it:
template fields (chain, height, previous hash, table, difficulty, rarity, flags), miner = pool address, ticket
recomputed from the trace digest and template hash, then the replay itself. Pure rule, unit-tested:
`miner-core::ticket_wins_pool_share` and `swanomaly-pool/src/rule.rs`. Statuses returned: `pool_share`, `kept`
(network share accepted upstream), `already_known` (duplicate, not counted twice), `stale` (another round, not an error).

## 6. Accounting (code: `split.rs`, `ledger.rs`, `settle.rs`)

**Scheme** (`--scheme`, stated to workers by `GetPoolInfo`):

- `prop` (default), proportional per round. For round h, each worker gets `net * own_shares / total_shares`, with
  `net = credit - fee`.
- `solo`. The winner reward of a block goes to the worker who sent the winning attempt; the pay of each paid share goes to
  the worker who sent that share. `--solo-finder-bps` (default 10000) gives the finder that part of the net winner reward and
  splits the rest by the pool shares of the round, or of the last `--solo-loyalty-rounds N` rounds (up to 720): a worker who
  stays earns a part of every block the pool finds. A reward whose finder or sender the pool did not record stays with the
  pool and is logged.

Both bases are after the fee. Example, "2 % fee, 90 % of the block to the finder, 8 % to loyal workers" (both stated on the
gross reward): `--fee-bps 200 --scheme solo --solo-finder-bps 9184 --solo-loyalty-rounds 100`, because 90 is 91.84 % of the 98
left after the fee.

**Another rule** needs a change of the source, in one place: add a variant (or fields) to `Scheme` in `split.rs`, split in
`settle_block`, and keep the test that fee, parts and remainder add up to what the chain credited. The loyalty window above is
the worked example (`split.rs`, `ledger.rs::counts_between`, and the test `solo_loyalty_splits_...` in
`tests/settle_payout.rs`).

Integer arithmetic: the fee is floored, each worker part is floored, and every remainder stays with the pool and is logged
(never silently rounded to a worker).

- **Credits** are read from the chain, not computed from a model: balance of the pool at block c minus at c-1
  (`GetBalanceAt`), adjusted for the pool's own transfers out and incoming transfers read from the block body.
  A block lists shares of its own round, so the winner reward, the builder's half of the listed shares and the pool's own share
  pay of block h all book to round h.
  When one block holds both, the winner part comes from the consensus formulas and the rest is the share pay; if the
  split is not exact it is booked as "unattributed" and kept by the pool.
- **Fee**: `--fee-bps`, default 0, **hard cap 1000 (10 %)**. The tool refuses a higher value. The fee is stated by
  `GetPoolInfo` but is informational: the chain does not enforce it (section 8).
- **Maturity**: a credit becomes payable 720 blocks after its block (`REWARD_MATURITY_BLOCKS`). Unmatured credit is never paid.
- **Reorganisations**: booked credits not yet mature are checked against the canonical chain each run. If a block was
  replaced, its bookings are voided and booked again from the new chain.
- **Lag**: booking runs one block behind the tip.
- Files in `--data-dir`: `ledger.jsonl` (money: settled, void, paid, cursor; fsynced on every write), `shares.jsonl`
  (pool shares; fsynced about once a second, so a crash can lose at most the last second of shares), `payout.lock`.
  No database. A torn last line after a crash is ignored.

**Known weaknesses of this scheme (read before running a public pool):**
- *Pool hopping*: proportional-per-round pays the same per share early and late in a round, so a worker can join
  only when the round is "long" and leave after, at the expense of loyal workers. Mitigation (not built): score-based or PPLNS schemes.
- *Block withholding*: a worker can send pool shares and never send a block it finds; the pool loses the block
  but still pays the worker's shares. No defence is built; rely on trusted or KYC'd workers.
- *Worker identity is not authenticated.* The header is an address, not a proof. Anyone who can reach the port can
  submit work as any address. Run the pool on a private network or behind a TLS terminating proxy; the pool binds plain
  gRPC and warns when `--listen` is not loopback. Shares are paid to the address in the header, so a stolen address
  does not let an attacker redirect payments, but it lets them waste the victim's counted shares.
- *Journal growth*: no compaction. Rounds older than the reorganisation window are kept on disk.
- *Chain history limit*: reorg detection and balance deltas use `GetBalanceAt`, which only reaches back as far as the node's undo window.
  Run booking regularly (the server does it every `--settle-interval-secs`, default 30).

## 7. Payouts (`payout`)

- Builds one Transfer per worker whose matured, unpaid balance is at least `--min-payout` (default 10,000,000 cygnets
  = 0.1 SWNM; 100,000,000 cygnets per SWNM), signs it, and sends it through the upstream `SendTransaction`.
- **Signature**: decided from the pool address and the account's real state, not from "has a policy". The key file must
  correspond to the pool address (its hybrid address or its classical address); otherwise the tool refuses.
  - Hybrid address (version 0x01): the hybrid key signs alone; no policy is needed (an account with a policy is refused).
  - Classical address (version 0x00): no policy, Ed25519 signs; a finished in-place conversion (a 1-of-1 policy over the
    hybrid key of the same seed, `GetAccount.multisig_policy`), the hybrid key signs; the 2-of-2 step of the conversion
    is refused with a message (neither key alone can move funds: finish the conversion in a wallet first).
- **Older books pay nothing**: if the account has used a nonce that the books never wrote (a restored backup, a copy taken before the
  last payout, a transfer made from a wallet), `payout` refuses. Bring the books up to date; `accept-nonce --nonce N` is only for
  transactions you made yourself.
- **Record before send**: the `Paid` entry is written and fsynced before the transaction goes out. A crash can leave a
  recorded payment that was never sent, never an unrecorded payment.
- **Unconfirmed payments**: payments with a nonce at or above the account nonce are sent again; no new payment is made
  until they confirm. Two payout runs cannot overlap (`payout.lock`).
- **64 payments a run**: the node's mempool takes no more from one account at a time. The workers paid longest ago go first and
  the others are reported as left for the next run: with more than 64 workers, run `payout` again once the payments are in a
  block (a few minutes), or more often from cron.
- **Spendable cap**: the total is limited to the pool account's spendable balance; a worker that cannot be funded is
  skipped and reported (`unfunded`), not partially paid.
- `--dry-run` prints the plan and writes nothing.
- The pool account is operated only through this tool. If you also spend from it by hand, the credit math (balance
  deltas) still works because the pool's own transfers are subtracted, but unconfirmed-payment tracking will not see them.

## 8. What a pool cannot do, and what it still can

Cannot: change what the chain pays; change a template's miner without workers noticing (they refuse it); forge a share
(every node replays winning attempts); touch worker keys (workers hold their own).

Can: keep the money. A pool operator controls the pool account. The scheme, fee and `owed` numbers are the
operator's statement; the chain proves only what was credited to the pool address and what was paid out. Workers
should compare payments with `GetPoolInfo` terms and the pool's `owed` output.

## 9. Keys and secrets

- The key is read from a file path passed to `payout --key-file`. Never embedded, never logged (the key type's
  `Debug` is redacted). On Unix the tool refuses a file readable by group or others (`chmod 600`).
- `keygen` creates the key file (and, for a hybrid key, the `.phrase` file) with `create_new` (never overwrites, and
  writes neither if one exists) and mode 0600, and prints only the addresses, never the secret or the phrase.
- Do not put keys in a config, an environment variable, or a note. Back the file up offline.
- Reference-only: this code has not been audited. Do not run it with real value before review.

## 10. Operating checklist

1. Devnet first: a node, `serve`, two workers, `cargo run --release -p swanomaly-pool --example pool_probe -- <url> <address>`,
   `payout --dry-run`.
2. Keep the pool on loopback or a private network unless a TLS proxy fronts it.
3. Watch the log lines: stats every 60 s (pool shares, stale, invalid, rate-limited), booking errors, retries.
4. Run `payout` from cron or by hand; check `owed` first.
5. Back up `--data-dir` (it is the only record of what workers earned).
