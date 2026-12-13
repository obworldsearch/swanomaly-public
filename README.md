# Swanomaly

Swanomaly is a proof-of-work chain whose work is useful: miners run verified computations, and every
attempt can be re-checked by anyone. The public testnet is live.

| | |
| --- | --- |
| Website and downloads | https://swanomaly.org |
| Block explorer | https://explorer.swanomaly.org |
| Wallet | https://wallet.swanomaly.org |
| Public API | https://api.swanomaly.org/v1/status |

## What this repository contains

This repository publishes a first, small part of the project:

- `packages/sdk`: a typed client of the public API (types generated from `api/openapi.json`).
- `packages/seal`: the deterministic "wax seal" drawn from a block hash.
- `api/openapi.json`: the description of the public API.

Both packages are licensed under the Apache License 2.0 (see `LICENSE`). The node, the miner and the
rest of the project are not part of this repository.

## Downloads and how to verify them

The Windows installer and the miner archive are attached to the releases of this repository, with a
`SHA256SUMS` file. Check a download before running it:

```powershell
(Get-FileHash .\swanomaly-miner-0.1.0-windows-x64.zip -Algorithm SHA256).Hash
```

The hash must match the one in `SHA256SUMS`. The table packages that miners download are signed; the
release public key is published with each release and in the miner's configuration.

## Using the SDK

```ts
import { createClient } from "./packages/sdk/src/index.ts";

const api = createClient({ baseUrl: "https://api.swanomaly.org" });
console.log(await api.status());
```

Type check and tests (Node.js 22 or later, pnpm):

```sh
pnpm install
pnpm -r run typecheck
pnpm -r run test
```

## Status

This is a test network. Coins on the testnet have no value. Expect resets while the network is young.
