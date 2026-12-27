#!/usr/bin/env bash
# Prepares a private development chain for the tests of the miner's local node: the seven launch tables, their real-data files,
# and engine packages signed with the PUBLIC development key (never a release key). Run in the dev image.
#
#   tools/e2e-local-node-prepare.sh <bin dir> <stage tables dir> <real data dir> <out dir>
#
# The chain is the development one (the node with the devnet producer can extend it) with the table list of the launch template,
# which is made with THROW-AWAY founder keys, deleted at once. <bin dir> holds swanomaly-node-devnet (node with the default
# `devnet` feature), swanomaly-pkg and swanomaly-founder; <stage tables dir> is the
# `tables/` of tools/package-stage.sh. Writes <out dir>/net (the miner's network directory, without peers.txt) and <out dir>/cdn.
set -euo pipefail

BIN="${1:?bin dir}"
STAGE="${2:?stage tables dir}"
DATA="${3:?real data dir}"
OUT="${4:?out dir}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
node="$BIN/swanomaly-node-devnet"
pkg="$BIN/swanomaly-pkg"
rm -rf "$OUT"
mkdir -p "$OUT/cdn" "$OUT/net/real-data"

"$node" genesis export-devnet --out "$OUT/devnet.json" >/dev/null
keys="$(mktemp -d)"
trap 'rm -rf "$keys"' EXIT
for n in a1 b1 c1 a2 b2 c2; do "$BIN/swanomaly-founder" keygen --out "$keys/$n.seed" --network testnet >/dev/null; done
"$BIN/swanomaly-founder" founder-keys --dev-fund "$keys/a1.seed.pub" "$keys/b1.seed.pub" "$keys/c1.seed.pub" \
    --table-council "$keys/a2.seed.pub" "$keys/b2.seed.pub" "$keys/c2.seed.pub" --out "$keys/keys.json" --allow-open-permissions >/dev/null
"$node" genesis export-launch --network testnet --founder-keys "$keys/keys.json" --out "$OUT/template.json" >/dev/null
python3 - "$OUT" <<'PY'
import json, sys
out = sys.argv[1]
devnet, template = (json.load(open(f"{out}/{n}.json")) for n in ("devnet", "template"))
devnet["tables"] = template["tables"]
json.dump(devnet, open(f"{out}/g0.json", "w"), indent=2)
PY
for id in 1003 1004 8006 9001 9004 15001 23012; do cp "$DATA/$id.rds" "$OUT/net/real-data/"; done
"$node" genesis set-real-data --genesis "$OUT/g0.json" --real-data-dir "$OUT/net/real-data" \
    --profile "$ROOT/tools/real-data/profile-mainnet-2026-12.json" --out "$OUT/g1.json" | grep "models on"

args=()
for d in "$STAGE"/*/; do
    engines=()
    for e in "$d"engines/*; do engines+=(--engine "$(basename "$e")=$e"); done
    hash="$("$pkg" build --manifest "$d/manifest.public.toml" "${engines[@]}" --devnet --out "$OUT/cdn/build.tmp" |
        sed -n 's/^package_hash \([0-9a-f]*\).*/\1/p' | head -1)"
    mv "$OUT/cdn/build.tmp" "$OUT/cdn/$hash.aurpkg"
    args+=(--package "$OUT/cdn/$hash.aurpkg")
done
key="$("$pkg" devnet-release-key)"
"$node" genesis set-packages --genesis "$OUT/g1.json" "${args[@]}" --release-key "$key" --out "$OUT/g2.json" >/dev/null
"$node" genesis set-calibration --genesis "$OUT/g2.json" --out "$OUT/net/genesis.json" >/dev/null
"$node" genesis check "$OUT/net/genesis.json" --real-data-dir "$OUT/net/real-data" | tail -4
echo "release key of the packages (public development key): $key"
