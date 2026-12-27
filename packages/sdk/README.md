# @swanomaly/sdk: the public API from TypeScript

The public API serves public chain data only: blocks, transactions, paid shares, accounts, supply, tables and AI models. Its
description is `crates/public-api/openapi.json`, also served at `/v1/openapi.json`; the types of this package are generated from it.
Amounts are cygnets (1 SWNM = 100,000,000 cygnets).

## Try it on your machine

No public server and no key is needed: a local development chain (network `dswnm`, chain id 3) runs on one machine. You need Rust
(the version of `rust-toolchain.toml`), Node 24 or later, pnpm and PostgreSQL; `tools/dev.sh` gives a container that has them.

```sh
pnpm install --frozen-lockfile
cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api
bash tools/exchange-devnet.sh     # node, database, indexer and API, then a deposit, a sweep and a withdrawal; stops everything after
```

`tools/exchange-devnet.sh` is meant to run as root inside the container. The node needs the `devnet` subcommand, which the default
build has and the release build of the miners' packages does not.

With an API running (port 38550 unless you chose another):

```sh
node packages/sdk/examples/quickstart.ts http://127.0.0.1:38550   # reads every route and one message of the block stream
node tools/api-contract-check.mjs http://127.0.0.1:38550          # compares every answer with the description
node tools/exchange-demo.mts http://127.0.0.1:38550 3             # devnet only: sends transactions from the public faucet key
```

A development chain mines on the CPU: a block can take a few seconds or a few minutes.

Without TypeScript, `docs/integrations/examples/read_api.py` reads the same API with the Python standard library.

## Use the client

The package is not published to a registry: use it from a checkout of the repository (in the workspace, add
`"@swanomaly/sdk": "workspace:*"` to your dependencies). It is TypeScript source, which Node runs directly, but not from inside a
`node_modules` folder that holds a copy.

```ts
import { ApiError, createClient, parseStreamMessage } from "@swanomaly/sdk";

const client = createClient({ baseUrl: "http://127.0.0.1:38550" });
const { height } = await client.status();
const { block, transactions } = await client.block(height);
const account = await client.account(block.miner);
```

| Call | Route |
|---|---|
| `status()` | `GET /v1/status` |
| `blocks({ before, limit })`, `block(heightOrHash)` | `GET /v1/blocks`, `GET /v1/blocks/{id}` |
| `transaction(id)`, `broadcast(hex)` | `GET /v1/tx/{id}`, `POST /v1/tx` |
| `account(address)`, `addressTransactions(address, limit)`, `rewards(address, page)` | `GET /v1/address/{address}`, `…/txs`, `…/rewards` |
| `network()`, `supply()`, `tables()`, `sponsorships(tableId?)`, `contribution()` | the routes of the same names |
| `ai()`, `aiWeights(tableId, height?)` | `GET /v1/ai`, `GET /v1/ai/{table_id}/weights` |
| `proofs(from, limit)` | `GET /v1/proofs` |
| `streamUrl(from?)`, `parseStreamMessage(text)` | WebSocket `/v1/stream` |
| `networkHistory(baseUrl)`, `fetchAiHistory(baseUrl)` (from `@swanomaly/sdk/ai-history`) | `GET /v1/network/history`, `GET /v1/ai/history` |

Building and signing a transaction is the wallet library (`packages/wallet`, `@swanomaly/wallet`); it signs offline and the SDK only
sends the bytes. `tools/exchange-demo.mts` shows the whole path, with the fee rule and the refusals.

## Errors and limits

A refused request answers `{"error": "..."}`; the client throws `ApiError` with the HTTP status.

| Status | Meaning |
|---|---|
| 400 | A parameter or the body cannot be read; an address of another network |
| 404 | No such block, transaction, model or route |
| 413 | A transaction over 128 KiB |
| 422 | The node refused the transaction, with its reason |
| 429 | Too many requests from your address: a burst of 120, then 30 a second (the operator can change both); 8 open streams per address |
| 500, 503 | The server cannot answer now; try again later |

- Lists return at most 100 items; `proofs` at most 25 blocks a call. Older pages: `before`.
- `addressTransactions` and `rewards` return empty lists for a text that is not an address: validate it first (`decodeAddress` of the
  wallet library).
- A pending transaction cannot be looked up: `transaction(id)` answers once it is in a block.
- The stream replays at most 1,000 blocks and sends `{"reorg": height}` when the chain rolled back: rescan from that height.
- A web page on another origin can read the API, but cannot send `POST /v1/tx` or GraphQL from the browser (no preflight answer):
  send from your own server.
- A node also has a JSON-RPC interface, described in `docs/rpc/openrpc.json`.
- Version: the routes are under `/v1`; fields can be added to answers, so ignore the ones you do not know.
