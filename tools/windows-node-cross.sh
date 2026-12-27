#!/usr/bin/env bash
# Cross-builds swanomaly-node.exe (the node a Windows miner can run beside itself) into <out dir>. Run in the Windows
# cross-build image; tools/windows-release-cross.sh calls it when a node is to be shipped.
#
#   SWANOMALY_DEV_IMAGE=swanomaly-dev-win:2 tools/dev.sh tools/windows-node-cross.sh /work/.cargo-target/embedded-node/win
#
# RocksDB needs the POSIX thread model of MinGW, and the program must link the C++ runtime statically
# (crates/swanomaly-node/build.rs); the script checks the result, because the other form builds and then crashes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:?usage: tools/windows-node-cross.sh <out dir>}"
TARGET="${CARGO_TARGET_DIR:-/target}/win-node"
TRIPLE=x86_64-pc-windows-gnu
cd "$ROOT"

export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix
export CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++-posix
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static${SEP}--remap-path-prefix=${CARGO_HOME:-/usr/local/cargo}=cargo${SEP}--remap-path-prefix=${RUSTUP_HOME:-/usr/local/rustup}=rustup${SEP}--remap-path-prefix=$ROOT=swanomaly"
CARGO_TARGET_DIR="$TARGET" cargo build --release --locked --target "$TRIPLE" -p swanomaly-node --no-default-features

EXE="$TARGET/$TRIPLE/release/swanomaly-node.exe"
if x86_64-w64-mingw32-objdump -p "$EXE" | grep "DLL Name" | grep -qiE "libstdc|libgcc|libwinpthread"; then
    echo "FAIL: swanomaly-node.exe needs a MinGW runtime DLL; it would crash when it opens its database" >&2
    exit 1
fi
mkdir -p "$OUT"
cp "$EXE" "$OUT/"
ls -l "$OUT/swanomaly-node.exe"
