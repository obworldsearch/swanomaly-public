# Running a node or a pool

The mainnet opens on 27 December 2026; its first block can be produced from 11:00 UTC.

## Machine and tools

Linux x86-64. On Debian or Ubuntu:

```
sudo apt-get install build-essential clang libclang-dev pkg-config git
```

Install Rust with rustup; `rust-toolchain.toml` in this folder pins the version, and rustup fetches it on the first `cargo` command.

## Build

```
cargo build --release --locked -p swanomaly-node --no-default-features
cargo build --release --locked -p swanomaly-miner
cargo build --release --locked -p swanomaly-pool
```

Run them one after the other, as written: in one common command the node can be built with its development-network feature.
The programs are in `target/release/`.

## Practise on a local development network

The development network runs on your computer only, with public test keys. It needs a node built WITH the default features; give
it its own target directory so that it never replaces the node you built for the mainnet.

```
CARGO_TARGET_DIR=target-devnet cargo build --release --locked -p swanomaly-node
target-devnet/release/swanomaly-node devnet --data-dir /tmp/swn-dev --grpc 127.0.0.1:28546 --block-time 10
```

In a second terminal you can then run a pool and miners against `http://127.0.0.1:28546`, following
[`docs/POOL-OPERATORS.md`](docs/POOL-OPERATORS.md). Development coins and addresses have nothing to do with the mainnet.

## Files of the launch release

They are on https://swanomaly.org/download, not in this repository:

- the genesis file of the mainnet (`swanomaly-genesis-mainnet.json`);
- the network file with the genesis hash and the first peers (`swanomaly-network-mainnet.txt`);
- the data files of the models (`swanomaly-real-data-2026-12.tar.gz`), whose hashes the genesis fixes;
- the released programs with `SHA256SUMS` and its signature.

The signed table packages are served at https://swanomaly.org/packages.

Check the genesis hash and the signature of the files before you use them. The download-signing public key of the mainnet is
`tools/release/keys/swanomaly-release-mainnet.pub`.

## Starting a node

```
swanomaly-node genesis check genesis.json --real-data-dir ./real-data     # prints the genesis hash: compare it
swanomaly-node init --data-dir ./node-data --genesis genesis.json
swanomaly-node run --data-dir ./node-data --real-data-dir ./real-data \
    --p2p /ip4/0.0.0.0/tcp/18600 --bootnode <published peer address> --grpc 127.0.0.1:28546
```

Keep the gRPC port on your own computer or private network. `swanomaly-node run --help` lists every option.

## Hardware

Every node recomputes the winning attempt of every block and one training step per model. No sizing figure for a long chain has been
measured yet.
