#!/usr/bin/env bash
# A TEMPORARY TEST network with the parameters and tables of the real one, to build and try release candidates before the real
# genesis exists. Network id mainnet, the launch tables, the real-data files, the work offsets and the steps of the release
# runbook, but THROW-AWAY keys everywhere: founder keys, payout address and release key are made here and deleted (the release
# key's public half stays). No allocations, and a made-up anchoring block. It is never the launch file. Run in the dev image.
#
#   tools/test-network.sh <bin dir> <stage tables dir> <real data dir> <out dir> [<real data of the training-only table>]
#
# <bin dir> holds swanomaly-node (release build), swanomaly-pkg and swanomaly-founder; <stage tables dir> is the `tables/`
# of tools/package-stage.sh with the engines to ship. Writes <out dir>/net, the miner's network directory (without peers: add
# the line of a seed node to <out dir>/net/peers.txt). <out dir>/build.env holds the values a test build of the programs takes.
set -euo pipefail

BIN="${1:?bin dir}"
STAGE="${2:?stage tables dir}"
DATA="${3:?real data dir}"
OUT="${4:?out dir}"
TESS="${5:-}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
node="$BIN/swanomaly-node"
pkg="$BIN/swanomaly-pkg"
rm -rf "$OUT"
mkdir -p "$OUT/work" "$OUT/net/real-data" "$OUT/net/packages"
tmp="$(mktemp -d)"
chmod 700 "$tmp"
trap 'rm -rf "$tmp"' EXIT

for n in a1 b1 c1 a2 b2 c2 payout; do "$BIN/swanomaly-founder" keygen --out "$tmp/$n.seed" --network mainnet >"$tmp/$n.txt"; done
"$BIN/swanomaly-founder" founder-keys --dev-fund "$tmp/a1.seed.pub" "$tmp/b1.seed.pub" "$tmp/c1.seed.pub" \
    --table-council "$tmp/a2.seed.pub" "$tmp/b2.seed.pub" "$tmp/c2.seed.pub" --out "$tmp/keys.json" --allow-open-permissions >/dev/null
payout="$(grep -oE 'swnm1[0-9a-z]+' "$tmp/payout.txt" | head -1)"
[ -n "$payout" ] || { echo "no payout address from keygen" >&2; exit 1; }
W="$OUT/work"
"$node" genesis export-launch --network mainnet --founder-keys "$tmp/keys.json" --out "$W/01.json" >/dev/null
"$node" genesis set-founder-payout --genesis "$W/01.json" --address "$payout" --out "$W/02.json" >/dev/null
for f in "$DATA"/*.rds; do
    case "$(basename "$f" .rds)" in 1003 | 1004 | 8006 | 9001 | 9004 | 15001 | 23012) cp "$f" "$OUT/net/real-data/" ;; esac
done
"$node" genesis set-real-data --genesis "$W/02.json" --real-data-dir "$OUT/net/real-data" \
    --profile "$ROOT/tools/real-data/profile-mainnet-2026-12.json" --out "$W/03.json" | grep "models on"

stage="$tmp/stage"
mkdir -p "$stage"
cp -r "$STAGE" "$stage/tables"
: >"$stage/MANIFEST"
for d in "$stage"/tables/*/; do
    code="$(basename "$d")"
    echo "$code $(cat "$d/id") $(cat "$d/version")" >>"$stage/MANIFEST"
done
bash "$ROOT/deploy/scripts/sign-packages.sh" --stage "$stage" --bin "$BIN" --key "$tmp/release.key" --genesis "$W/03.json" \
    --out "$W/signed" --make-key | grep -E "signature verified|release public key|PACKAGES-DONE"
cp "$W"/signed/cdn/*.aurpkg "$OUT/net/packages/"
key="$(sed -n 's/^release public key: //p' "$W/signed/packages.txt")"

echo '[]' >"$W/allocations-empty.json"
"$node" genesis set-allocations --genesis "$W/signed/genesis-packages.json" --allocations "$W/allocations-empty.json" --out "$W/04.json" >/dev/null
node "$ROOT/deploy/scripts/set-work-offsets.mjs" --in "$W/04.json" --out "$W/05.json" >/dev/null
last="$W/05.json"
if [ -n "$TESS" ]; then
    "$node" genesis add-tess-table --genesis "$W/05.json" --real-data-file "$TESS" --out "$W/06.json" >/dev/null
    cp "$TESS" "$OUT/net/real-data/"
    last="$W/06.json"
fi
# The test genesis is dated four days back, so that rewards pass their 720-block maturity in hours and receiving and transferring
# can be tried. Until the chain catches up with the clock, the difficulty sits at its floor and blocks come much faster than
# every 120 s: the cadence of that period says nothing about the real network. TEST_GENESIS_AGE_MINUTES=0 dates it now.
bash "$ROOT/deploy/scripts/genesis-launch.sh" --node "$node" --genesis "$last" --out "$OUT/net/genesis.json" \
    --delay-minutes "-${TEST_GENESIS_AGE_MINUTES:-5760}" \
    --block-hash "$(printf 'ee%.0s' $(seq 32))" --block-time "$(date -u +%s)" | tail -1
check="$("$node" genesis check "$OUT/net/genesis.json" --real-data-dir "$OUT/net/real-data")"
printf '%s\n' "$check" | tail -6
printf '%s\n' "$check" | sed -n 's/^genesis \([0-9a-f]\{64\}\) valid.*/\1/p' >"$OUT/net/genesis.hash"
cat >"$OUT/net/TEST-NETWORK" <<TXT
TEMPORARY TEST NETWORK. Not the Swanomaly mainnet. Its coins have no value.
Genesis $(cat "$OUT/net/genesis.hash"), made with throw-away keys and no allocations.
Engine packages are signed with the throw-away release key $key
TXT
printf '# Peers of the test network: one /p2p address per line.\n' >"$OUT/net/peers.txt"
cat >"$OUT/build.env" <<TXT
SWANOMALY_TEST_MAINNET_NODE=http://127.0.0.1:18546
SWANOMALY_TEST_MAINNET_API=http://127.0.0.1:18550
SWANOMALY_TEST_MAINNET_PACKAGES=https://packages.invalid
SWANOMALY_TEST_RELEASE_KEY=$key
TXT
rm -rf "$W/signed/cdn"
echo "TEST-NETWORK-DONE $(cat "$OUT/net/genesis.hash")"
