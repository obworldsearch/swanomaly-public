#!/usr/bin/env bash
# Builds the HiveOS custom-miner archive: swanomaly-miner-hiveos-<version>.tar.gz holding swanomaly-miner-hiveos/{h-*.sh,h-manifest.conf,README.txt,swanomaly-miner,swanomaly-science}.
# swanomaly-science (voluntary scientific computing, off unless a person starts it) is built here; run tools/build-science-fatbin.sh before for its GPU kernel.
# The miner is the Linux x86-64 release build: build it with `cargo build --release -p swanomaly-miner` in the dev image, then run this script
# in it. Built there it needs glibc 2.34, so a HiveOS image based on Ubuntu 22.04 or later (20.04 has glibc 2.31 and cannot run it).
# The archive also holds the licence and the third-party notices. Nothing is signed or uploaded: sign it with tools/release/publish.mjs.
#
#   tools/hiveos-package.sh <out-dir> <node-endpoint> <package-source> <release-key-hex>
set -euo pipefail
OUT="${1:?usage: tools/hiveos-package.sh <out-dir> <node-endpoint> <package-source> <release-key-hex>}"
NODE="${2:?node endpoint}"; SOURCE="${3:?package source}"; KEY="${4:?release key (hex)}"
[[ $KEY =~ ^[0-9a-f]{64}$ ]] || { echo "release key must be 64 hex characters" >&2; exit 1; }
BIN="${CARGO_TARGET_DIR:-/target}/release/swanomaly-miner"
[ -x "$BIN" ] || { echo "build the miner first: cargo build --release -p swanomaly-miner" >&2; exit 1; }
[ -f "${SWN_SCIENCE_FATBIN:-crates/swanomaly-science/cuda/out/science.fatbin}" ] || echo "WARNING: no science.fatbin (run tools/build-science-fatbin.sh first): swanomaly-science will use the processor only" >&2
cargo build --release --locked -p swanomaly-science
VERSION="$("$BIN" --version | awk '{print $NF}')"
# A build with test values is named as such, so that it is never taken for a download.
SUFFIX=""
if [ -n "${SWANOMALY_TEST_RELEASE_KEY:-}" ]; then
    [ "$KEY" = "$SWANOMALY_TEST_RELEASE_KEY" ] || { echo "the test variables are set but the release key is not the test key" >&2; exit 1; }
    SUFFIX=_TEST
fi
# HiveOS takes what follows the last "-" of the archive name as the version, and the rest as the folder and miner name.
MINER=swanomaly-miner-hiveos
STAGE="$(mktemp -d)/$MINER"
mkdir -p "$STAGE" "$OUT"
cp tools/hiveos/h-*.sh tools/hiveos/h-manifest.conf tools/hiveos/README.txt "$STAGE/"
cp "$BIN" "${BIN%-miner}-science" "$STAGE/"
node tools/third-party-notices.mjs "$STAGE" --target x86_64-unknown-linux-gnu --cargo swanomaly-miner,swanomaly-science
# The values go into sed replacements: a "|", "&" or "\" in them would change the command, and a newline would end it (review 2026-12-19).
for v in "$VERSION" "$NODE" "$SOURCE"; do
  case "$v" in *$'\n'* | *$'\r'*) echo "a value has a line break: refused" >&2; exit 1 ;; esac
done
esc() { printf '%s' "$1" | sed -e 's/[\\|&]/\\&/g'; }
sed -i "s|@VERSION@|$(esc "$VERSION")|g; s|@DEFAULT_NODE@|$(esc "$NODE")|g; s|@DEFAULT_PACKAGES@|$(esc "$SOURCE")|g; s|@DEFAULT_RELEASE_KEY@|$KEY|g" "$STAGE"/h-* "$STAGE/README.txt"
chmod +x "$STAGE"/h-*.sh "$STAGE/swanomaly-miner" "$STAGE/swanomaly-science"
NAME="$MINER-${VERSION//-/_}$SUFFIX.tar.gz"
tar -C "$(dirname "$STAGE")" -czf "$OUT/$NAME" "$MINER"
[ "$(tar -tzf "$OUT/$NAME" | grep -cxE "$MINER"'/(swanomaly-miner|swanomaly-science|h-manifest\.conf|h-config\.sh|h-run\.sh|h-stats\.sh|README\.txt|LICENSE|THIRD-PARTY-NOTICES\.txt)')" = 9 ] || { echo "the archive is incomplete" >&2; exit 1; }
(cd "$OUT" && sha256sum "$NAME" | tee "$NAME.sha256")
