#!/usr/bin/env bash
# Linux installers of the desktop app (ADR 0070): .deb and .rpm from the Tauri bundler, built in the
# dev image, copied to ${CARGO_TARGET_DIR:-target}/installers/<version>/. The AppImage stays off
# while the licence of embedding WebKitGTK (LGPL, ADR 0043) is reviewed. Nothing is signed here: sign the
# directory with tools/release/publish.mjs on the founder's computer, where the release key lives.
#
#   tools/dev.sh env SWANOMALY_WITH_NODE=/work/<network dir> tools/desktop-installers.sh
#
# With SWANOMALY_WITH_NODE=<network dir> (genesis.json, peers.txt, real-data/) the packages also carry the app's own node
# (/usr/bin/swanomaly-node), the command-line miner (/usr/bin/swanomaly-miner) and that network (/usr/share/swanomaly/network,
# with the engine packages of its packages/ folder), and they go to installers-with-node/ (installers-with-node-TEST/ for a test
# network of tools/test-network.sh). SWANOMALY_WITH_NODE=none builds without them: the app then mines on the remote node.
#
# With SWANOMALY_UPDATER=1 the app can check for signed updates (Cargo feature `updater`, ADR 0070). Off until its licence point
# is decided; latest.json of tools/release/publish.mjs must then be served at the address of tauri.conf.json:
#   tools/dev.sh env SWANOMALY_UPDATER=1 tools/desktop-installers.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
NET="${SWANOMALY_WITH_NODE:-}"
# The desktop app runs its own node by default: leaving the node out is a choice to make, not an omission.
[ -n "$NET" ] || { echo "set SWANOMALY_WITH_NODE=<network dir>, or SWANOMALY_WITH_NODE=none for installers that use the remote node only" >&2; exit 1; }
[ "$NET" != none ] || NET=""
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
VERSION="$(node -p "require('./apps/desktop/src-tauri/tauri.conf.json').version")"
OUT="$TARGET/installers/$VERSION"
NODE_FILES=""
UPDATER=()
if [ "${SWANOMALY_UPDATER:-}" = 1 ]; then export SWANOMALY_UPDATER; UPDATER=(--features updater); fi
. "$ROOT/tools/release/test-values-guard.sh" "$NET"
if [ -n "$NET" ]; then
    NET="$(realpath -- "$NET")"
    [ -f "$NET/genesis.json" ] && [ -d "$NET/real-data" ] || { echo "not a network directory (genesis.json, real-data/): $NET" >&2; exit 1; }
    OUT="$TARGET/installers-with-node${TEST:+-TEST}/$VERSION"
    cargo build --release --locked -p swanomaly-node --no-default-features
    cargo build --release --locked -p swanomaly-miner
    NODE_FILES=", \"/usr/bin/swanomaly-node\": \"$TARGET/release/swanomaly-node\", \"/usr/bin/swanomaly-miner\": \"$TARGET/release/swanomaly-miner\", \"/usr/share/swanomaly/network\": \"$NET\""
fi

# The application imports the generated style tokens: a fresh copy has to build them first.
pnpm --filter @swanomaly/design-tokens build
pnpm --filter @swanomaly/desktop build
# The licence and the third-party notices, generated from the locked dependencies of what the package holds.
NOTICES="$TARGET/notices/desktop"
node tools/third-party-notices.mjs "$NOTICES" --target x86_64-unknown-linux-gnu --cargo "swanomaly-desktop${NET:+,swanomaly-node,swanomaly-miner}" ${UPDATER:+--features swanomaly-desktop/updater} --npm apps/desktop
DOC=/usr/share/doc/swanomaly-desktop
FILES="{ \"$DOC/LICENSE\": \"$NOTICES/LICENSE\", \"$DOC/THIRD-PARTY-NOTICES.txt\": \"$NOTICES/THIRD-PARTY-NOTICES.txt\"$NODE_FILES }"
# The node asks for glibc 2.38 (the app and the miner for 2.34): packages that carry it say so, so that apt and dnf refuse an older
# system instead of installing a node that does not start. The bundler adds these to the libraries it lists itself.
DEB_DEPENDS="[]"; RPM_DEPENDS="[]"
[ -z "$NET" ] || { DEB_DEPENDS='["libc6 (>= 2.38)"]'; RPM_DEPENDS='["libc.so.6(GLIBC_2.38)(64bit)"]'; }
CONFIG=(--config "{ \"bundle\": { \"linux\": { \"deb\": { \"files\": $FILES, \"depends\": $DEB_DEPENDS }, \"rpm\": { \"files\": $FILES, \"depends\": $RPM_DEPENDS } } } }")
cd apps/desktop
# The bundler reads tauri.conf.json; --bundles narrows the targets to what Linux can build.
pnpm exec tauri build --bundles deb,rpm --ci "${UPDATER[@]}" "${CONFIG[@]}"
mkdir -p "$OUT"
find "$TARGET/release/bundle" \( -name '*.deb' -o -name '*.rpm' \) -newer src-tauri/tauri.conf.json -exec cp {} "$OUT/" \;
ls -l "$OUT"
for f in "$OUT"/*.deb; do
    dpkg-deb --info "$f" | sed -n '1,20p'
    [ "$(dpkg-deb --contents "$f" | grep -cE "${DOC#/}/(LICENSE|THIRD-PARTY-NOTICES\.txt)$")" = 2 ] || { echo "$f lacks its licence files" >&2; exit 1; }
done
for f in "$OUT"/*; do sha256sum "$f"; done
