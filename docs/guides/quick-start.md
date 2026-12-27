# Quick start

The mainnet opens on 27 December 2026; its first block can be produced from 11:00 UTC.

## Just look

- Explorer: https://explorer.swanomaly.org
- Website: https://swanomaly.org (downloads: https://swanomaly.org/download)

## Try it on your computer (Linux x86-64)

Install `build-essential clang libclang-dev pkg-config git` and Rust with rustup (`rust-toolchain.toml` pins the version).

```sh
CARGO_TARGET_DIR=target-devnet cargo build --release --locked -p swanomaly-node
target-devnet/release/swanomaly-node devnet --data-dir /tmp/swn-dev --grpc 127.0.0.1:28546 --block-time 10
```

The development network runs on your computer only, with public test keys. Keep its build directory separate: a node built with the development feature must never be used on a public network.

## On the mainnet

1. Make a wallet and write down its 24 words ([wallets](wallets.md)).
2. Download the miner and check its checksum and signature.
3. Mine ([CPU](cpu-miner.md), [NVIDIA](nvidia-miner.md)), or run a node ([guide](independent-node.md)).
