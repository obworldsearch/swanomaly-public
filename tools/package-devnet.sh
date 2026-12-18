#!/usr/bin/env bash
# Table packages end to end on a devnet (§9.12, B.8, ADR 0021): build the ATM-11 engine library,
# package and sign it, record its package_hash in a devnet genesis, then mine ATM-11 blocks with
# swanomaly-miner using only the engine from the package (fetched from a file:// source, checked
# against the on-chain hash and the release signature). Run inside the dev image.
#
#   tools/package-devnet.sh
set -euo pipefail

BIN="${CARGO_TARGET_DIR:-/target}/release"
WORK="$(mktemp -d)"
cleanup() { local rc=$?; for p in ${NODE_PID:-}; do kill "$p" 2>/dev/null || true; done; if [ $rc -ne 0 ]; then mkdir -p /tmp/package-devnet-logs; cp "$WORK"/*.log /tmp/package-devnet-logs/ 2>/dev/null || true; echo "logs kept in /tmp/package-devnet-logs"; fi; rm -rf "$WORK"; }
trap cleanup EXIT
rpc() {
    exec 3<>/dev/tcp/127.0.0.1/28545
    printf 'POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "${#1}" "$1" >&3
    cat <&3
    exec 3>&-
}

mkdir -p "$WORK/cdn"
tools/build-engines.sh "$WORK/engines" >/dev/null
"$BIN/swanomaly-pkg" manifest --from tables/atm-11/v1/manifest.toml --out "$WORK/manifest.public.toml" >/dev/null
OUT="$("$BIN/swanomaly-pkg" build --manifest "$WORK/manifest.public.toml" \
    --engine "linux-x86_64.so=$WORK/engines/linux-x86_64.so" \
    --engine "linux-x86_64-avx2.so=$WORK/engines/linux-x86_64-avx2.so" \
    --engine "linux-x86_64-avx512.so=$WORK/engines/linux-x86_64-avx512.so" --devnet --out "$WORK/atm-11-v1.aurpkg")"
HASH="$(echo "$OUT" | grep '^package_hash' | cut -d' ' -f2)"
mv "$WORK/atm-11-v1.aurpkg" "$WORK/cdn/$HASH.aurpkg"
"$BIN/swanomaly-pkg" verify "$WORK/cdn/$HASH.aurpkg" --release-key devnet --hash "$HASH" --table 1011 --version 1
echo "package $HASH ($(stat -c %s "$WORK/cdn/$HASH.aurpkg") bytes)"

"$BIN/swanomaly-node" genesis export-devnet --out "$WORK/genesis.json" >/dev/null
"$BIN/swanomaly-node" genesis set-packages --genesis "$WORK/genesis.json" --package "$WORK/cdn/$HASH.aurpkg" \
    --release-key devnet --out "$WORK/genesis-packages.json"
PAYOUT="$(grep -o '"dswnm1[0-9a-z]*"' "$WORK/genesis.json" | tail -1 | tr -d '"')"

"$BIN/swanomaly-node" devnet --genesis "$WORK/genesis-packages.json" --data-dir "$WORK/node" \
    --rpc 127.0.0.1:28545 --grpc 127.0.0.1:28546 --block-time-ms 200 --leave-to-miners 1011 >"$WORK/node.log" 2>&1 &
NODE_PID=$!
for _ in $(seq 1 50); do grep -q "gRPC listening" "$WORK/node.log" && break; sleep 0.2; done

REGISTRY="$(rpc '{"jsonrpc":"2.0","id":1,"method":"get_table_registry","params":{}}')"
[[ "$REGISTRY" == *"$HASH"* ]] || { echo "FAIL: the registry does not record the package hash"; exit 1; }

"$BIN/swanomaly-miner" --node http://127.0.0.1:28546 --payout "$PAYOUT" --blocks 1 --no-builtin \
    --package-source "file://$WORK/cdn" --packages-cache "$WORK/cache" >"$WORK/miner.log" 2>&1
sed -E 's/\x1b\[[0-9;]*m//g' "$WORK/miner.log" | grep -E "package verified|engine loaded|golden vectors|block published" || true
grep -q "engine loaded from package" "$WORK/miner.log" || { echo "FAIL: the engine did not come from the package"; exit 1; }
grep -q "block published" "$WORK/miner.log" || { echo "FAIL: no block published"; exit 1; }
[ -f "$WORK/cache/$HASH.aurpkg" ] || { echo "FAIL: package not cached"; exit 1; }
echo "OK"
