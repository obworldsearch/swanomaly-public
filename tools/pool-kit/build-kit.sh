#!/usr/bin/env bash
# Builds the validation kit for pool operators from the committed tree it sits in: the node, miner and pool of that commit, a
# throw-away test network with the mainnet rules (tools/test-network.sh), signed test engine packages, the data files, the scripts
# and the documents, in one archive. Run it in the dev image from a clean checkout of the version to validate. Publishes nothing.
#
#   tools/pool-kit/build-kit.sh <real data dir> <real data of the training-only table> <out dir> [<linux cuda engines dir>]
#
# Optional, to shorten a rebuild on the same machine: KIT_TARGET_DIR (build folder, default /target/pool-kit; only the kit and pool
# tests may share it) and KIT_STAGE_TABLES (the tables/ folder tools/package-stage.sh already made from the same table sources: its
# Linux engines are reused and no engine is built).
#
# The test genesis is dated 4 days before the build on purpose (genesis set-launch; genesis-launch.sh dates a genesis from the clock):
# the chain is 2,880 blocks behind its schedule, so its difficulty stays at the minimum and rewards mature (720 blocks) in minutes
# instead of a day. The date never expires: the longer a kit waits, the further behind its chain is.
set -euo pipefail

DATA="${1:?real data dir}"
TESS="${2:?data file of the training-only table}"
OUT="${3:?out dir}"
CUDA="${4:-}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
# A build folder of its own: the programs of the kit (another chain id, below) must never land among release builds.
export CARGO_TARGET_DIR="${KIT_TARGET_DIR:-/target/pool-kit}"
BIN="$CARGO_TARGET_DIR/release"
KIT_CHAIN_ID=1000001
# The commit: from git, or given by the caller where git is not available.
COMMIT="${KIT_COMMIT:-$(git -C "$ROOT" rev-parse --short=12 HEAD)}"
NAME="swanomaly-pool-kit-$COMMIT"
KIT="$OUT/$NAME"
rm -rf "$KIT" "$OUT/stage" "$OUT/net-work"
mkdir -p "$KIT/bin" "$KIT/proto/swanomaly/node/v1" "$KIT/docs" "$KIT/example-pool" "$OUT"

# The kit chain must not share the mainnet's chain id: a transaction signs its chain id, so with another one nothing signed here
# is valid on the mainnet, nor the reverse. Every rule stays the mainnet's (they are chosen by network, not by number): only the
# id of `Network::Mainnet` changes, in the two lines that hold it, for this build only. The file is put back on exit.
ADDR=crates/swanomaly-primitives/src/address.rs
cp "$ADDR" "$OUT/address.rs.orig"
trap 'cp "$OUT/address.rs.orig" "$ROOT/$ADDR"' EXIT
sed -i -e '/pub const fn chain_id(self)/,/^    }/ s/Network::Mainnet => 1,/Network::Mainnet => 1_000_001,/' \
    -e '/pub const fn from_chain_id(/,/^    }/ s/^\( *\)1 => Some(Network::Mainnet),/\11_000_001 => Some(Network::Mainnet),/' "$ADDR"
[ "$(grep -c 1_000_001 "$ADDR")" = 2 ] || { echo "FAIL: the chain id lines of $ADDR have changed: adapt this script" >&2; exit 1; }

# The node on its own and without its default `devnet` feature (the local producer and its known keys), as the release builds it.
cargo build --release --locked -p swanomaly-node --no-default-features
for p in swanomaly-miner swanomaly-pool swanomaly-pkg swanomaly-founder; do cargo build --release --locked -p "$p"; done
cargo build --release --locked -p swanomaly-pool --examples

if [ -n "${KIT_STAGE_TABLES:-}" ]; then
    mkdir -p "$OUT/stage"
    cp -r "$KIT_STAGE_TABLES" "$OUT/stage/tables"
    find "$OUT/stage/tables" -name 'windows-*' -delete
else
    bash tools/package-stage.sh --mainnet "$OUT/stage" "" "$CUDA"
fi
bash tools/test-network.sh "$BIN" "$OUT/stage/tables" "$DATA" "$OUT/net-work" "$TESS"

G="$OUT/net-work/net/genesis.json"
"$BIN/swanomaly-node" genesis set-launch --genesis "$G" --timestamp "$(($(date -u +%s) - 4 * 86400))" \
    --bitcoin-block-hash "$(printf 'ee%.0s' $(seq 32))" --out "$OUT/net-work/genesis.json" >/dev/null
CHECK="$("$BIN/swanomaly-node" genesis check "$OUT/net-work/genesis.json" --real-data-dir "$OUT/net-work/net/real-data")"
HASH="$(printf '%s\n' "$CHECK" | sed -n 's/^genesis \([0-9a-f]\{64\}\) valid.*/\1/p')"
[ -n "$HASH" ] || { printf '%s\n' "$CHECK"; echo "FAIL: the test genesis is not valid" >&2; exit 1; }

mkdir -p "$KIT/net"
cp "$OUT/net-work/genesis.json" "$KIT/net/genesis.json"
cp -r "$OUT/net-work/net/real-data" "$OUT/net-work/net/packages" "$KIT/net/"
sed -n 's/^SWANOMALY_TEST_RELEASE_KEY=//p' "$OUT/net-work/build.env" >"$KIT/net/release.pub"
printf '%s\n' "$HASH" >"$KIT/net/genesis.hash"

# Never ship a node that can run a development network: checked on the very file that goes into the kit, after every build above.
for b in swanomaly-node swanomaly-miner swanomaly-pool; do cp "$BIN/$b" "$KIT/bin/"; done
"$KIT/bin/swanomaly-node" run --help >/dev/null
if "$KIT/bin/swanomaly-node" devnet --help >/dev/null 2>&1 || "$KIT/bin/swanomaly-node" genesis export-devnet --help >/dev/null 2>&1; then
    echo "FAIL: the node of the kit was built with the devnet feature" >&2
    exit 1
fi
for b in pool_probe share_check; do cp "$BIN/examples/$b" "$KIT/bin/"; done
cp tools/pool-kit/kit/*.sh tools/pool-kit/audit.py "$KIT/"
cp tools/pool-kit/README.md tools/pool-kit/CHANGES.md "$KIT/"
cp crates/swanomaly-pool/PROTOCOL.md docs/POOL-OPERATORS.md "$KIT/docs/"
# Under its package path: the stubs generated from it are imported as `swanomaly.node.v1`.
cp crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto "$KIT/proto/swanomaly/node/v1/"
cp crates/swanomaly-pool/example-pool/pool.py "$KIT/example-pool/"
chmod +x "$KIT"/*.sh "$KIT"/bin/*
printf 'commit %s\nchain id %s (mainnet: 1)\ngenesis %s\nbuilt %s\n' "$COMMIT" "$KIT_CHAIN_ID" "$HASH" "$(date -u +%Y-%m-%dT%H:%MZ)" >"$KIT/VERSION"
(cd "$KIT" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS)
tar -C "$OUT" -czf "$OUT/$NAME.tar.gz" "$NAME"
ls -l "$OUT/$NAME.tar.gz"
sha256sum "$OUT/$NAME.tar.gz"
echo "POOL-KIT-DONE $NAME genesis $HASH"
