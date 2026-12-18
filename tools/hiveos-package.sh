#!/usr/bin/env bash
# Builds the HiveOS custom-miner archive: swanomaly-miner-<version>-hiveos.tar.gz holding swanomaly/{h-*.sh,h-manifest.conf,README.txt,swanomaly-miner}.
# The miner is the Linux x86-64 release build (glibc of the dev image; HiveOS is Ubuntu 20.04+ based: build with `cargo build --release -p swanomaly-miner`
# in the dev image, then run this script in it). Nothing is signed or uploaded: sign the archive with tools/release/publish.mjs.
#
#   tools/hiveos-package.sh <out-dir> <node-endpoint> <package-source> <release-key-hex>
set -euo pipefail
OUT="${1:?usage: tools/hiveos-package.sh <out-dir> <node-endpoint> <package-source> <release-key-hex>}"
NODE="${2:?node endpoint}"; SOURCE="${3:?package source}"; KEY="${4:?release key (hex)}"
[[ $KEY =~ ^[0-9a-f]{64}$ ]] || { echo "release key must be 64 hex characters" >&2; exit 1; }
BIN="${CARGO_TARGET_DIR:-/target}/release/swanomaly-miner"
[ -x "$BIN" ] || { echo "build the miner first: cargo build --release -p swanomaly-miner" >&2; exit 1; }
VERSION="$("$BIN" --version | awk '{print $NF}')"
STAGE="$(mktemp -d)/swanomaly"
mkdir -p "$STAGE" "$OUT"
cp tools/hiveos/h-*.sh tools/hiveos/h-manifest.conf tools/hiveos/README.txt "$STAGE/"
cp "$BIN" "$STAGE/"
sed -i "s|@VERSION@|$VERSION|g; s|@DEFAULT_NODE@|$NODE|g; s|@DEFAULT_PACKAGES@|$SOURCE|g; s|@DEFAULT_RELEASE_KEY@|$KEY|g" "$STAGE"/h-* "$STAGE/README.txt"
chmod +x "$STAGE"/h-*.sh "$STAGE/swanomaly-miner"
tar -C "$(dirname "$STAGE")" -czf "$OUT/swanomaly-miner-$VERSION-hiveos.tar.gz" swanomaly
(cd "$OUT" && sha256sum "swanomaly-miner-$VERSION-hiveos.tar.gz" | tee "swanomaly-miner-$VERSION-hiveos.tar.gz.sha256")
