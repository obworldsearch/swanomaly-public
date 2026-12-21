#!/usr/bin/env bash
# Test of tools/check-tauri-cache.sh on throw-away directories.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
mkdir -p "$T/empty" "$T/other/NSIS"
tools/check-tauri-cache.sh "$T/none"
tools/check-tauri-cache.sh "$T/empty"
# A file that is not pinned stops the build.
echo x > "$T/other/NSIS/extra.dll"
if tools/check-tauri-cache.sh "$T/other" 2>/dev/null; then echo "FAIL: an unpinned file passed" >&2; exit 1; fi
# A pinned name with other content stops it too.
mkdir -p "$T/bad/NSIS/Plugins/x86-unicode/additional"
echo tampered > "$T/bad/NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll"
if tools/check-tauri-cache.sh "$T/bad" 2>/dev/null; then echo "FAIL: a tampered plugin passed" >&2; exit 1; fi
echo "check-tauri-cache tests: OK"
