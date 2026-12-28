# Running a node or a pool

The mainnet has been running since 27 December 2026. Nodes and miners must run release 0.1.0-mainnet.6 or a later one.
To use the released programs, start at "Files of the network". To build them yourself, read on.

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

## Files of the network

They are on https://swanomaly.org/download, not in this repository, and no substitute is valid:

- the genesis file `swanomaly-genesis-mainnet.json`; its hash is `d28a738007c60990625985d840052e65a9915be82bbbb453a897dfc8add9eeb1`;
- `swanomaly-network-mainnet.txt`: the genesis hash and the first peers;
- the data files of the models (`<table id>.rds`), whose hashes the genesis fixes;
- the released programs, with `SHA256SUMS` and its signature.

The miner downloads the signed table packages from `https://swanomaly.org/packages` by itself. The download-signing public key of the mainnet is
`tools/release/keys/swanomaly-release-mainnet.pub`. Check the signature of the files before you use them.

## Start a node

```
mkdir real-data && tar -xzf swanomaly-real-data-<label>.tar.gz -C real-data
swanomaly-node genesis check swanomaly-genesis-mainnet.json --real-data-dir ./real-data     # prints the genesis hash: compare it
swanomaly-node init --data-dir ./node-data --genesis swanomaly-genesis-mainnet.json
swanomaly-node run --data-dir ./node-data --real-data-dir ./real-data \
    --p2p /ip4/0.0.0.0/tcp/18600 --bootnode <first peer> --bootnode <second peer> --grpc 127.0.0.1:18546
```

Keep the gRPC port on your own computer or private network. `swanomaly-node run --help` lists every option, and
[`docs/guides/independent-node.md`](docs/guides/independent-node.md) says how to tell that the node is in step.

## Run a pool

Point the pool and your miners at your own node: [`docs/POOL-OPERATORS.md`](docs/POOL-OPERATORS.md).

## Hardware

Every node recomputes the winning attempt of every block and one training step per model. No sizing figure for a long chain has been
measured yet.
