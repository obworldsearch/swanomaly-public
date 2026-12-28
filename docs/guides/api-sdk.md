# API and SDK

## Public HTTP API

Read-mostly API over the explorer index, version 1. The complete description is served at `/v1/openapi.json` (source: `crates/public-api/openapi.json`).

| Path | Content |
| --- | --- |
| `GET /v1/status`, `/v1/network`, `/v1/network/history` | State of the chain and the network |
| `GET /v1/blocks`, `/v1/blocks/{id}`, `/v1/tx/{id}` | Blocks and transactions |
| `GET /v1/address/{address}` (`/txs`, `/rewards`) | An account |
| `GET /v1/addresses` | Every address the chain has shown, with its balance |
| `POST /v1/tx` | Submit a signed transaction |
| `GET /v1/supply`, `/v1/tables`, `/v1/proofs`, `/v1/contribution`, `/v1/sponsorships` | Supply, tables, proofs, contributions |
| `GET /v1/supply/{figure}` | One figure alone, in SWNM, as plain text: `circulating`, `total` or `max` |
| `GET /v1/ai`, `/v1/ai/history`, `/v1/ai/{table_id}/weights` | Models: versions, scores, weights |
| `POST /v1/graphql`, `GET /v1/stream` | GraphQL and the WebSocket block stream |

The history of model scores is what the API has read since it runs: the chain itself keeps only the last closed window.

## Node interfaces

- JSON-RPC (`--rpc`, described in [`../rpc/openrpc.json`](../rpc/openrpc.json)): `get_block`, `get_header`, `get_account`, `send_transaction`, `get_model`, `get_network_info`, `get_tokenomics` and others.
- gRPC (`--grpc`): work templates and submissions for miners and pools.
- Keep both on your own computer or private network. The admin calls need the token in the data folder.

## TypeScript

`packages/sdk` (typed API client and block stream) and `packages/wallet` (keys, hybrid addresses, transactions). They are part of this repository and are not published to a package registry.
