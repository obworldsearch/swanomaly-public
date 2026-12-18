# Swanomaly

Swanomaly is a proof-of-work chain whose work is useful: miners run verified scientific simulations, and every
winning attempt is public and can be replayed by anyone. Coin: SWNM, 20,000,000 maximum.

| | |
| --- | --- |
| Website and downloads | https://swanomaly.org |
| Block explorer | https://explorer.swanomaly.org |
| Wallet | https://wallet.swanomaly.org |
| Public API | https://api.swanomaly.org/v1/status |

## What this repository contains

- `crates/`: the node, the miner, the consensus rules, the state and genesis, the networking, the wallet core, the public API and the indexer.
- `tables/`: the simulators of the mining tables, their engines (CPU and CUDA sources) and their golden test vectors.
- `packages/`, `apps/`: the TypeScript SDK and wallet libraries, and the desktop, mobile, web, explorer and wallet applications.
- `spec-exec/`, `tla/`, `ml/`: the executable specification checks, the TLA+ models and the analysis code.

Design documents and operations material are not part of this repository.

Some table READMEs and manifests mention the table conformance and calibration tools and the design documents they follow. Those are not part of this repository; the table sources, their golden vectors and the signed package hashes are.

## Build and test

```
cargo build --release
cargo test --workspace
```

The Rust toolchain is pinned in `rust-toolchain.toml`. The TypeScript packages use pnpm (`pnpm install`, then `pnpm -r test`).

## Verify what you download

Releases carry a `SHA256SUMS` file and the table packages are signed; the release public key is published with each release and in the
miner's configuration. Check a download against `SHA256SUMS` before you run it.

## License

Apache License 2.0 (see `LICENSE`). Swanomaly is not endorsed by CERN or any other institution.
