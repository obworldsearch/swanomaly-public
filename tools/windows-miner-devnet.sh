#!/usr/bin/env bash
# Devnet node for a Windows miner run (B.8, ADR 0021): packages ATM-11 with its Linux engine and the Windows .dll
# (portable and AVX2) built by tools/build-engines-windows.sh, signs the package with the PUBLIC DEVNET key, records its
# hash in a devnet genesis, and runs a node that leaves ATM-11 to real miners. The node listens on 0.0.0.0:28546 inside the
# container; publish it on the host loopback with SWANOMALY_DEV_PORTS=28546. Then, on Windows:
#
#   swanomaly-miner.exe --node http://127.0.0.1:28546 --payout <printed address> --blocks 3 --no-builtin ^
#       --package-source file:///<repo>/.cargo-target/winpkg/cdn --packages-cache <empty dir>
#
# Devnet only: nothing here touches a real key. Stop with Ctrl-C (or kill the container).
#
#   SWANOMALY_DEV_PORTS=28546 tools/dev.sh tools/windows-miner-devnet.sh /work/.cargo-target/winpkg
set -euo pipefail

DIR="${1:?usage: tools/windows-miner-devnet.sh <dir from build-engines-windows.sh>}"
BIN="${CARGO_TARGET_DIR:-/target}/release"
cargo build -q --release -p swanomaly-pkg
cargo build -q --release -p swanomaly-node --features devnet
cargo build -q --release -p engine-atm-11-v1
mkdir -p "$DIR/cdn" "$DIR/node-data"
rm -rf "$DIR/node-data"/* "$DIR/cdn"/*
"$BIN/swanomaly-node" genesis export-devnet --out "$DIR/genesis.json" >/dev/null
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$DIR/genesis.json" | tail -1 | tr -d '"')"
"$BIN/swanomaly-pkg" manifest --from tables/atm-11/v1/manifest.toml --out "$DIR/manifest.public.toml" >/dev/null
OUT="$("$BIN/swanomaly-pkg" build --manifest "$DIR/manifest.public.toml" \
    --engine "linux-x86_64.so=$BIN/libengine_atm_11_v1.so" \
    --engine "windows-x86_64.dll=$DIR/atm-11-v1/windows-x86_64.dll" \
    --engine "windows-x86_64-avx2.dll=$DIR/atm-11-v1/windows-x86_64-avx2.dll" \
    --devnet --out "$DIR/pkg.aurpkg")"
HASH="$(echo "$OUT" | grep '^package_hash' | cut -d' ' -f2)"
mv "$DIR/pkg.aurpkg" "$DIR/cdn/$HASH.aurpkg"
"$BIN/swanomaly-pkg" verify "$DIR/cdn/$HASH.aurpkg" --release-key devnet --hash "$HASH" --table 1011 --version 1
"$BIN/swanomaly-node" genesis set-packages --genesis "$DIR/genesis.json" --package "$DIR/cdn/$HASH.aurpkg" \
    --release-key devnet --out "$DIR/genesis-packages.json"
echo "payout address: $PAYOUT"
echo "package hash:   $HASH"
exec "$BIN/swanomaly-node" devnet --genesis "$DIR/genesis-packages.json" --data-dir "$DIR/node-data" \
    --rpc 0.0.0.0:28545 --grpc 0.0.0.0:28546 --block-time-ms 50 --leave-to-miners 1011
