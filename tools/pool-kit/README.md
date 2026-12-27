# Swanomaly pool validation kit

A private test network with the rules of the mainnet (under its own chain id), on your own machine: a node, the official miner, the reference pool, a
conformance check and an example pool. It contacts nothing: no seed, no peer, no package server, no server of ours.

`VERSION` names the source commit and the genesis of this kit. `SHA256SUMS` covers every file (`sha256sum -c SHA256SUMS`).

## Read this first: not the mainnet

The kit runs **every rule of the mainnet** (difficulty, rewards, maturity, shares, the same code), with one difference: its
**chain id is 1000001**, the mainnet's is 1.

- A transaction signs its chain id. Nothing signed on the kit chain is valid on the mainnet, and nothing signed on the mainnet is
  valid on the kit chain.
- The programs in `bin/` are test builds for this chain id. They do not work on the mainnet: run the released programs there.
- Your pool software must take the chain id from its node (`GetNetworkInfo`, the template) and not assume 1. The released miner
  refuses the kit chain: mine with `./mine.sh`.
- Addresses look like mainnet addresses (`swnm1...`). Use accounts made for the test (`./address.sh`, `./start.sh --pools`). Never
  put a real key, key file or recovery phrase on a test machine, and never send value on the mainnet to a test address.

Its coins have no value. The test genesis was made with throw-away keys and holds no allocation; its packages are signed with a
throw-away release key (`net/release.pub`).

## What you need

- Linux x86_64 with glibc 2.41 or newer (Debian 13). Elsewhere, including Windows with WSL or Docker, run the kit in a
  `debian:trixie-slim` container (your pool in the same container or on the same Docker network).
- About 8 GB of memory and 2 GB of disk. No other package is needed for the node, miner, pools and check.
- For a GPU: an NVIDIA card with a recent driver. For the example pool: Python 3 with `grpcio`, `grpcio-tools` and `blake3`.

## Validate your pool

```bash
tar xzf swanomaly-pool-kit-*.tar.gz && cd swanomaly-pool-kit-*
sha256sum -c --quiet SHA256SUMS
./start.sh                      # your test node: gRPC 127.0.0.1:19546, JSON-RPC 127.0.0.1:19545
```

1. Make the account of your pool (`./address.sh mypool`, key in `run/keys/mypool.key`) or use one your pool makes for the test.
2. Start your pool with the node's gRPC as its upstream and that account as the pool address. To reach the node from another
   machine of your own private network, start it with `KIT_GRPC=0.0.0.0:19546 ./start.sh`; never expose it to the internet.
3. Point the official miner at your pool, as your miners will:
   `./mine.sh http://127.0.0.1:<port> <your pool address> $(./address.sh worker1)` (add `--gpu`, or `--gpu --gpu-only`, for a GPU;
   `https://` works with a certificate the system trusts).
4. Run the conformance check against your pool: `./check.sh http://127.0.0.1:<port>`. Every line must say `PASS`.
5. Let the chain advance 720 blocks past your first reward (`./chain.sh height`), then pay your miners with your own software and
   read their balances: `./chain.sh account <address>`.
6. Stop your node for two minutes (`./stop.sh`, then `./start.sh`) and check that your pool stops handing out the old work and
   recovers.

The exact protocol, message by message, is in `docs/PROTOCOL.md`; the pool guide in `docs/POOL-OPERATORS.md`; the protocol
definition in `proto/swanomaly/node/v1/node.proto`; what changed since the public code in `CHANGES.md`.

`example-pool/pool.py` is a small pool in Python written from the protocol page only: it counts shares and pays nothing. From the
kit folder:

```bash
pip install grpcio grpcio-tools blake3
python3 -m grpc_tools.protoc -I proto --python_out=. --grpc_python_out=. swanomaly/node/v1/node.proto
PYTHONPATH=. python3 example-pool/pool.py --node 127.0.0.1:19546 --pool-address $(./address.sh example) \
    --listen 127.0.0.1:19562 --share-check ./bin/share_check
```

## Compare with the reference pools

`./start.sh --pools` adds two instances of the reference pool:

| Pool | Address of the pool | Terms |
|---|---|---|
| `http://127.0.0.1:19560` | `run/keys/prop.txt` | proportional per round, fee 1 % |
| `http://127.0.0.1:19561` | `run/keys/solo.txt` | SOLO with loyalty, fee 2 %: 90.00 % of the block's value to its finder, the rest over the shares of the last 100 rounds |

`./payout.sh prop --owed` shows what each worker earned, what has matured and what was paid; `./payout.sh prop` pays. One run
pays at most 64 workers, those paid longest ago first: run it again once these payments are in a block. The reference pool's
limits for many miners behind one address, and what to do behind a proxy, are in `docs/POOL-OPERATORS.md`.

`./reference-run.sh` does the whole journey by itself (node, both pools, four miners, conformance check, 720 blocks, payments,
balances on chain) and ends with `REFERENCE-RUN PASS` or `FAIL`. It needs the machine for some time: the blocks are mined by its
four miners.

`audit.py` recomputes the books of the reference pools from the chain, to the cygnet, without their code: every credit of each pool
address, the split of each block by the rule of its scheme, what was paid, and the balances on chain. It needs Python 3 with the
`blake3` package and ends with `AUDIT PASS` or `FAIL`; its header shows the small file that names the pools.

## Your pool and your node

The node limits each client address to 50 gRPC calls a second (burst 200), loopback included, and your pool is one address. Do
not pass your workers' calls through to the node one for one: keep the answers of `GetNetworkInfo` and `GetTableRegistry` for a
few seconds, and retry `SubmitBlock` when the answer is `RESOURCE_EXHAUSTED`. The mempool takes at most 64 transactions of one
account that are not in a block yet: pay more workers than that over several blocks. The node keeps balances
(`GetBalanceAt`) for the last 1,440 blocks: book more often than that.

## Expected results

A worked example of each scheme, for one credit of 1,000,000,000 cygnets (10 SWNM) and pool shares `a` = 3, `b` = 1 (amounts in
cygnets; the same figures are a unit test of the reference pool):

| Scheme | Fee | `a` | `b` | finder `c` |
|---|---|---|---|---|
| PROP 1 % | 10,000,000 | 742,500,000 | 247,500,000 | (its shares only) |
| SOLO loyalty 2 %, `--fee-bps 200 --solo-finder-bps 9184` | 20,000,000 | 59,976,000 | 19,992,000 | 900,032,000 |

In the second row the finder's part is 91.84 % of what is left after the fee, which is 90.00 % of the credit; the shares of the
last rounds get 8 %. In every scheme the pay of a share paid inside a block follows the scheme: by the shares of the round (PROP),
or to its sender (SOLO). Your pool may use any rule of its own: the chain only pays the pool address, and the split is yours.

What the chain does, whatever the pool:

- A block found through a pool credits the pool address. A reward can be spent 720 blocks after the block that credits it.
- A share that was counted and is included in a later block pays the pool address too.
- A share for another address, a repeated share, a stale share or a forged one is refused by the pool (and by the node).

## The test network

The test genesis is dated 4 days before the kit was built. Its chain is therefore thousands of blocks behind its schedule, and the
difficulty starts at its minimum: blocks come quickly and rewards mature soon enough to test payments. The date does not expire.
After a few thousand blocks the chain reaches its schedule and settles at one block every two minutes; to start again, stop and
remove `run/` (your accounts are in `run/keys/`).

`./stop.sh` stops what `./start.sh` started. Logs: `run/*.log`.
