#!/usr/bin/env bash
# Windows 64-bit downloads, cross-built on Linux with no Windows toolchain (MinGW-w64, target x86_64-pc-windows-gnu):
#   swanomaly-desktop-<version>-setup.exe   the desktop app, NSIS per-user installer (no administrator rights)
#   swanomaly-desktop.exe                    the same app, portable (needs WebView2Loader.dll beside it)
#   WebView2Loader.dll                       Microsoft's WebView2 loader, as shipped by the webview2-com-sys crate
#   swanomaly-miner-<version>-windows-x64.zip  the command-line miner and its README
#   README.txt                               the desktop README, with what the founder must still do to publish
# Run in the Windows cross-build image (tools/devcontainer/Dockerfile.windows, tag 2):
#
#   SWANOMALY_DEV_IMAGE=swanomaly-dev-win:2 tools/dev.sh env SWANOMALY_WITH_NODE=/work/<network dir> tools/windows-release-cross.sh /work/.cargo-target/win-installer
#
# Why the gnu target: it needs no Microsoft SDK (cargo-xwin downloads one, which is not done here). The price is that the
# MinGW build cannot link Microsoft's static WebView2 loader, so the app loads WebView2Loader.dll at start-up: the installer
# puts the DLL next to the program. The WebView2 runtime itself is part of Windows 11; the installer uses Tauri's default
# "downloadBootstrapper" mode, which fetches Microsoft's bootstrapper at install time only on a PC that lacks the runtime.
#
# With SWANOMALY_WITH_NODE=<network dir> (genesis.json, peers.txt, real-data/) the installer and the miner zip also carry the
# app's own node and that network. Give such a build its own output directory. SWANOMALY_WITH_NODE=none builds without them.
#
# Network use at build time (the Tauri bundler, once per cache): github.com/tauri-apps/binary-releases (the NSIS plugins
# nsis_tauri_utils.dll and NSIS-ApplicationID.dll), kept in $XDG_CACHE_HOME/tauri (inside the cargo target volume), plus the
# cargo and pnpm dependencies that are already in the image volumes. Nothing is signed and nothing is uploaded: the
# engine packages and the Windows code signature are the founder's (see README.txt, part B).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NET="${SWANOMALY_WITH_NODE:-}"
# The desktop app runs its own node by default: leaving the node out is a choice to make, not an omission.
[ -n "$NET" ] || { echo "set SWANOMALY_WITH_NODE=<network dir>, or SWANOMALY_WITH_NODE=none for installers that use the remote node only" >&2; exit 1; }
[ "$NET" != none ] || NET=""
. "$ROOT/tools/release/test-values-guard.sh" "$NET"
SUFFIX="${NET:+-with-node}${TEST:+-TEST}"
OUT="${1:-$ROOT/.cargo-target/win-installer$SUFFIX}"
if [ -n "$NET" ]; then
    NET="$(realpath -- "$NET")"
    [ -f "$NET/genesis.json" ] && [ -d "$NET/real-data" ] || { echo "not a network directory (genesis.json, real-data/): $NET" >&2; exit 1; }
fi
TARGET="${CARGO_TARGET_DIR:-/target}"
TRIPLE=x86_64-pc-windows-gnu
cd "$ROOT"

# SWANOMALY_UPDATER=1: the app can check for signed updates (Cargo feature `updater`, ADR 0070); the interface is built to match.
UPDATER_CARGO=(); UPDATER_TAURI=()
if [ "${SWANOMALY_UPDATER:-}" = 1 ]; then export SWANOMALY_UPDATER; UPDATER_CARGO=(--features swanomaly-desktop/updater); UPDATER_TAURI=(--features updater); fi

VERSION="$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' apps/desktop/src-tauri/tauri.conf.json | head -1)"
CARGO_VERSION="$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
[ -n "$VERSION" ] && [ "$VERSION" = "$CARGO_VERSION" ] || { echo "tauri.conf.json ($VERSION) and Cargo.toml ($CARGO_VERSION) disagree on the version" >&2; exit 1; }

# The mainnet addresses and the package key come from the one place the programs read them, so the READMEs cannot drift.
const() { sed -n "s/^pub const $1: &str = \"\(.*\)\";/\1/p" crates/swanomaly-miner/src/launch.rs | tr -d '\r'; }
NODE="$(const LAUNCH_NODE)"; RELEASE_KEY="$(const LAUNCH_RELEASE_KEY)"
if [ -n "$TEST" ]; then NODE="${SWANOMALY_TEST_MAINNET_NODE:-}"; RELEASE_KEY="$SWANOMALY_TEST_RELEASE_KEY"; fi
[ -n "$NODE" ] && [ "${#RELEASE_KEY}" = 64 ] || { echo "cannot read the mainnet constants" >&2; exit 1; }

# Sources are not leaked into the programs: Rust writes source paths (panic and log locations) into them.
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-/usr/local/cargo}=cargo${SEP}--remap-path-prefix=${RUSTUP_HOME:-/usr/local/rustup}=rustup${SEP}--remap-path-prefix=$ROOT=swanomaly"
export XDG_CACHE_HOME="$TARGET/cache"
mkdir -p "$OUT" "$XDG_CACHE_HOME"

# The graphics kernel of the optional scientific computing is embedded when it has been built (nvcc is not in this image).
if [ ! -f "${SWN_SCIENCE_FATBIN:-$ROOT/crates/swanomaly-science/cuda/out/science.fatbin}" ]; then
    echo "WARNING: no science.fatbin (run tools/build-science-fatbin.sh first): the app will compute science on the processor only" >&2
fi

echo "== front end"
pnpm --filter @swanomaly/design-tokens build >/dev/null
pnpm --filter @swanomaly/desktop build >/dev/null

echo "== miner and desktop app programs ($TRIPLE)"
cargo build --release --locked --target "$TRIPLE" -p swanomaly-miner -p swanomaly-science -p swanomaly-desktop "${UPDATER_CARGO[@]}"

# The WebView2 loader the gnu build links dynamically, from the crate the build used.
LOADER="$(python3 - "$TRIPLE" <<'PY'
import json, subprocess, sys, os
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", sys.argv[1]]))
for p in meta["packages"]:
    if p["name"] == "webview2-com-sys":
        print(os.path.join(os.path.dirname(p["manifest_path"]), "x64", "WebView2Loader.dll"))
        break
PY
)"
[ -f "$LOADER" ] || { echo "WebView2Loader.dll not found ($LOADER)" >&2; exit 1; }
NODE_RESOURCES=""
if [ -n "$NET" ]; then
    echo "== optional local node ($TRIPLE)"
    "$ROOT/tools/windows-node-cross.sh" "$TARGET/embedded-node-win"
    NODE_RESOURCES=", \"$TARGET/embedded-node-win/swanomaly-node.exe\": \"swanomaly-node.exe\", \"$NET/\": \"network/\""
fi
echo "== licence and third-party notices"
# Generated from the locked dependencies of exactly what each package holds: the installer and the portable app, and the miner archive.
node tools/third-party-notices.mjs "$TARGET/notices/app" --target "$TRIPLE" --cargo "swanomaly-desktop${NET:+,swanomaly-node}" "${UPDATER_CARGO[@]}" --npm apps/desktop
node tools/third-party-notices.mjs "$TARGET/notices/miner" --target "$TRIPLE" --cargo "swanomaly-miner,swanomaly-science${NET:+,swanomaly-node}"
NOTICE_RESOURCES=", \"$TARGET/notices/app/LICENSE\": \"LICENSE\", \"$TARGET/notices/app/THIRD-PARTY-NOTICES.txt\": \"THIRD-PARTY-NOTICES.txt\""
mkdir -p "$TARGET/webview2"
cp "$LOADER" "$TARGET/webview2/WebView2Loader.dll"
# Extra Tauri configuration (merged by --config): the loader goes in the install folder, beside the program.
cat >"$TARGET/webview2/tauri.windows-gnu.conf.json" <<JSON
{ "bundle": { "resources": { "$TARGET/webview2/WebView2Loader.dll": "WebView2Loader.dll"$NOTICE_RESOURCES$NODE_RESOURCES },
  "windows": { "webviewInstallMode": { "type": "downloadBootstrapper" }, "nsis": { "installMode": "currentUser" } } } }
JSON

echo "== NSIS installer"
# What the bundler downloads is checked against our pins before it is used (a cache from an earlier run) and after it was fetched (review 2026-12-19).
"$ROOT/tools/check-tauri-cache.sh" "$XDG_CACHE_HOME/tauri"
(cd apps/desktop && pnpm exec tauri build --runner cargo --target "$TRIPLE" --bundles nsis --ci "${UPDATER_TAURI[@]}" \
    --config "$TARGET/webview2/tauri.windows-gnu.conf.json" -- --locked)
"$ROOT/tools/check-tauri-cache.sh" "$XDG_CACHE_HOME/tauri"
SETUP="$(find "$TARGET/$TRIPLE/release/bundle/nsis" -name '*-setup.exe' -newer "$TARGET/webview2/tauri.windows-gnu.conf.json" | head -1)"
[ -f "$SETUP" ] || { echo "the bundler wrote no setup .exe" >&2; exit 1; }
echo "files the bundler cached (downloaded once):"; find "$XDG_CACHE_HOME/tauri" -type f 2>/dev/null | sort || true

echo "== collect"
INSTALLER="swanomaly-desktop-$VERSION$SUFFIX-setup.exe"
cp "$SETUP" "$OUT/$INSTALLER"
cp "$TARGET/$TRIPLE/release/swanomaly-desktop.exe" "$OUT/swanomaly-desktop.exe"
cp "$LOADER" "$OUT/WebView2Loader.dll"
cp "$TARGET/notices/app/LICENSE" "$TARGET/notices/app/THIRD-PARTY-NOTICES.txt" "$OUT/"
notice() {
    [ -z "$TEST" ] || { sed 's/$/\r/' "$NET/TEST-NETWORK"; printf '\r\n'; }
}
{ notice; sed "s/@VERSION@/$VERSION/g" tools/windows/desktop-README.txt | sed 's/$/\r/'; } >"$OUT/README.txt"

NAME="swanomaly-miner-$VERSION$SUFFIX-windows-x64"
STAGE="$(mktemp -d)"
mkdir "$STAGE/$NAME"
cp "$TARGET/$TRIPLE/release/swanomaly-miner.exe" "$TARGET/$TRIPLE/release/swanomaly-science.exe" "$STAGE/$NAME/"
cp "$TARGET/notices/miner/LICENSE" "$TARGET/notices/miner/THIRD-PARTY-NOTICES.txt" "$STAGE/$NAME/"
{ notice; sed -e "s/@VERSION@/$VERSION/g" -e "s|@NODE@|$NODE|g" -e "s|@RELEASE_KEY@|$RELEASE_KEY|g" \
    tools/windows/miner-README.txt | sed 's/$/\r/'; } >"$STAGE/$NAME/README.txt"
if [ -n "$NET" ]; then
    cp "$TARGET/embedded-node-win/swanomaly-node.exe" "$STAGE/$NAME/"
    cp -r "$NET" "$STAGE/$NAME/network"
    sed 's/$/\r/' tools/release/local-node-README.txt >"$STAGE/$NAME/LOCAL-NODE.txt"
fi
rm -f "$OUT/$NAME.zip"
(cd "$STAGE" && zip -q -r -X "$OUT/$NAME.zip" "$NAME")
[ "$(zip -sf "$OUT/$NAME.zip" | grep -cE "^ +$NAME/(LICENSE|THIRD-PARTY-NOTICES\.txt)$")" = 2 ] || { echo "the miner archive lacks its licence files" >&2; exit 1; }
rm -rf "$STAGE"

echo "== SHA-256"
(cd "$OUT" && sha256sum "$INSTALLER" "swanomaly-desktop.exe" "WebView2Loader.dll" "$NAME.zip" && ls -l "$INSTALLER" "$NAME.zip")
