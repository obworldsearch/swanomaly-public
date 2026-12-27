# Stratum-style gateway: messages, programs and conditions for integration

Status: **technically prepared, not authorised for production.** Nothing here is released. Production use needs the release owner's
decision after the conditions below are met. Version 1 of the messages is a proposal to be reviewed with a pool operator.
The native protocol (`crates/swanomaly-pool/PROTOCOL.md`, gRPC) stays the one the official miner and the reference pool speak.

## What it is, and what it is not

A line-based JSON protocol over TCP, in the shape pool operators know (`mining.subscribe`, `mining.authorize`, `mining.notify`,
`mining.submit`). It is **our own dialect**. No existing miner or firmware can compute this work, so it does not let third-party
mining software, ASIC, FPGA or rented hashing power mine. It serves an operator whose front end speaks lines of JSON.

Two programs, both in this folder, no change to the node, the pool, the miner or the consensus:

```text
official miner --gRPC (localhost)--> bridge.py ==JSON lines, TLS==> gateway.py --gRPC--> pool --gRPC--> node
```

- `gateway.py` runs beside the pool. It speaks the messages below to rigs and the native protocol to any pool.
- `bridge.py` runs on the rig. It serves the native protocol on localhost, so the official miner is used unchanged.
  Both use `wire.py`.

An operator with his own front end implements the server side of the messages himself; `gateway.py` is then a reference.

## Transport

- UTF-8, one JSON object per line, ended by `\n`. A line of a client is at most 4,096 bytes, a line of the server at most
  2,097,152 bytes. A longer or unreadable line closes the connection.
- TLS outside the local machine. The gateway refuses to listen on a non-loopback address without a certificate: over plain TCP,
  anyone on the path could replace the work.
- One connection per worker address. The client sends `mining.ping` at least every 60 s; the gateway closes a connection that has
  been silent for 180 s.

A request is `{"id": 1, "method": "...", "params": {...}}`. The answer carries the same `id` and either `result` or
`error` (`{"code": 5, "message": "..."}`). A notification has a `method` and `params`, and no `id`.

## Messages

| Method | Sent by | Params | Result |
|---|---|---|---|
| `mining.subscribe` | rig | `version` (1), `agent` | `version`, `pool_address`, `pool_share_bits`, `fee_bps`, `min_payout`, `scheme`, `network_info` |
| `mining.authorize` | rig | `worker`: a payout address, or `address.rig` | `worker` (the address) |
| `mining.registry` | rig | | `registry` |
| `mining.notify` | server | `job_id`, `template`, `template_hash`, `height`, `table_id`, `table_version`, `difficulty_bits`, `rarity_bits`, `pool_share_bits`, `clean` | |
| `mining.submit` | rig | `job_id`, `type` (`share` or `block`), `nonce`, `trace_digest`, and `ticket` for a share | `status`, `hash` |
| `mining.ping` | rig | | `{}` |

- `network_info` and `registry` are the bytes of the `NetworkInfoReply` and `RegistryReply` messages of
  `crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto`, in base64. The registry names the table packages and their hashes; the
  rig fetches the packages from the release sources and checks them, **never through the pool**.
- `template` is the whole 201-byte template in hex, `template_hash`, `nonce`, `trace_digest` and `ticket` are 32 bytes in hex.
  The layout, the hashes, the targets and the share rule are those of the native protocol. A rig must read the pool address out of
  the template itself and refuse a template that pays another address.
- A new `mining.notify` comes on every new tip and at least every 30 s. `clean: true` opens a new round: jobs of earlier rounds are
  forgotten, and a submission for one is answered `stale`.
- `worker` is a claim, not a proof, as in the native protocol. The `rig` part is a name for the logs.
- `status` of a share: `pool_share`, `kept`, `already_known`, `stale`, `round_full`. Of a block: `extended`, `reorganised`,
  `side_chain`, `already_known`, `orphan`, `stale`.
- For a block the server puts the block together: the template, `trace_digest`, `nonce`, then the transactions and the paid shares
  it received from its node with that job. The rig sends neither.

| Error code | Meaning | What the rig does |
|---|---|---|
| 1 | unreadable request | fix the client |
| 2 | unknown method | fix the client |
| 3 | not authorized, or a worker the pool refuses | stop and show the message |
| 5 | share or block refused | log it |
| 6 | the pool is busy | a block is sent again; a share may be dropped |
| 7 | the pool or its node cannot be reached | reconnect |

When the server cannot get fresh work it closes the connection, so that no rig works on a closed round.

## Running the two programs

```sh
pip install grpcio grpcio-tools
mkdir -p gen/swanomaly/node/v1
cp crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto gen/swanomaly/node/v1/
python -m grpc_tools.protoc -I gen --python_out=gen --grpc_python_out=gen swanomaly/node/v1/node.proto

# beside the pool
PYTHONPATH=gen python tools/stratum-gateway/gateway.py --pool 127.0.0.1:28556 --listen 0.0.0.0:28600 --cert fullchain.pem --key privkey.pem
# on the rig (Windows: set PYTHONPATH=gen first)
PYTHONPATH=gen python tools/stratum-gateway/bridge.py --gateway POOL_HOST:28600 --tls --listen 127.0.0.1:28700
swanomaly-miner --node http://127.0.0.1:28700 --payout <worker address> --pool <pool address>
```

## What has been tested

| Test | How | Result |
|---|---|---|
| Messages, errors, stale jobs, refusals, lost work | `test_gateway.py`, a stand-in pool, plain and TLS | pass |
| 800 submissions crossing new jobs on one TLS link | `test_gateway.py` | pass |
| Conformance probe of the native protocol through both programs | local test network, reference pool, TLS | 11 of 11 |
| Official miner, unchanged, through both programs | the same, one CPU rig, about two minutes | shares and blocks accepted, none refused |
| `test_gateway.py` natively on Windows (Python 3.12) | stand-in pool, plain and TLS | pass |
| 60 rigs on 60 addresses behind one gateway | reference pool on a local test network | with `--trusted-proxy` all 60 receive work; without it, 32 |
| Gateway killed and restarted; pool killed and restarted | the same | the miner kept running and its shares were accepted again |

On the candidate with the 30 % builder share (26/12, Linux, loopback): `test_gateway.py` 18 pass, 1 skipped by design; `pool_probe` through
both programs 0 failed; unchanged miner, 4 threads: 4 blocks accepted at 9f2d6994, one of them listing 31 shares; 3 blocks accepted at
eb6834a4 (closing of silent connections), none of which listed a share. The Python stubs of that run were
written from the compiled node protocol, not by `grpcio-tools`; `package.py` was not run.

Not tested: a real certificate or a real network between rig and gateway, many rigs mining at once (load), a long run, a GPU rig, a Windows or
HiveOS rig end to end, any pool software other than the reference pool.

## Release archives

`package.py` builds `swanomaly-gateway-<commit>.tar.gz` and `.zip` from the committed tree, with the generated modules, and a
`SHA256SUMS` file. They are unsigned: whoever signs the releases signs `SHA256SUMS`, as for the other programs. A rig or a server
needs Python 3.10 or newer and `pip install -r requirements.txt`; the archives hold no Python and no third-party code.

## Conditions before an operator relies on it

1. **Review of the messages with a named operator**: field names, difficulty changes, error codes, rig names, reconnection. The
   version number stays 1 only if nothing changes.
2. **Client addresses**: every rig behind the gateway reaches the pool from the gateway's address, and the reference pool limits
   replays, streams and refusals per address. Start the reference pool with `--trusted-proxy <gateway address>`: the gateway sends
   each rig's address in `x-forwarded-for`. Without it the rigs share one limit, and one rig sending bad shares gets all of them
   refused.
3. **Tests still to run** (see above): a load test with the operator's expected number of rigs mining at once; TLS with a
   real certificate over a real network; a Windows rig and a HiveOS rig end to end; a node restart; a long run.
4. **Distribution**: the bridge is one more program on each rig and needs Python there. Shipping it inside the miner packages,
   or writing the messages into the miner itself, means new binaries and installers, built and signed as a release.
5. **Payouts stay the pool's**: the gateway keeps no account and no money.
6. **A security review** of the listening side before it faces the internet.

It makes no claim of compatibility with any pool software.
