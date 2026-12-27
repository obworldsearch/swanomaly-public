# Developer guide

## Build

Linux x86-64: `build-essential clang libclang-dev pkg-config git`, the Rust toolchain of `rust-toolchain.toml`, Node 22 or later and pnpm for the TypeScript packages.

```sh
cargo build --release --locked -p swanomaly-node --no-default-features   # node for a public network
cargo build --release --locked -p swanomaly-miner
cargo build --release --locked -p swanomaly-pool
cargo test --workspace     # also builds the desktop application (WebKitGTK 4.1, librsvg, AppIndicator, D-Bus)
pnpm install && pnpm -r test
```

Build the node alone: built together with other packages it can switch on its development feature.

## Layout

See [architecture](architecture.md).

## Rules that protect the chain

- Consensus code uses integers and fixed point only. A node, on any machine, must get the same bytes.
- A table engine must reproduce its golden vectors (`swanomaly-miner self-test`).
- Training is checked against golden vectors (`crates/swanomaly-mined-train/golden/`) and a second implementation in Python (`spec-exec/`).
- A change of consensus is a protocol upgrade, not a patch ([upgrades](upgrades.md)).
