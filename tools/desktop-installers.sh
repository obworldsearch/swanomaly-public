#!/usr/bin/env bash
# Linux installers of the desktop app (ADR 0070): .deb and .rpm from the Tauri bundler, built in the
# dev image, copied to ${CARGO_TARGET_DIR:-target}/installers/<version>/. The AppImage stays off
# while the licence of embedding WebKitGTK (LGPL, ADR 0043) is reviewed. Nothing is signed here: sign the
# directory with tools/release/publish.mjs on the founder's computer, where the release key lives.
#
#   tools/dev.sh tools/desktop-installers.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
VERSION="$(node -p "require('./apps/desktop/src-tauri/tauri.conf.json').version")"
OUT="$TARGET/installers/$VERSION"

pnpm --filter @swanomaly/desktop build
cd apps/desktop
# The bundler reads tauri.conf.json; --bundles narrows the targets to what Linux can build.
pnpm exec tauri build --bundles deb,rpm --ci
mkdir -p "$OUT"
find "$TARGET/release/bundle" \( -name '*.deb' -o -name '*.rpm' \) -newer src-tauri/tauri.conf.json -exec cp {} "$OUT/" \;
ls -l "$OUT"
for f in "$OUT"/*.deb; do dpkg-deb --info "$f" | sed -n '1,20p'; done
for f in "$OUT"/*; do sha256sum "$f"; done
