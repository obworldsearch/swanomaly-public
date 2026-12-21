#!/usr/bin/env bash
# Builds the miners' link tool `swanomaly-link` (ADR 0147) for Linux and Windows, from the committed tree, offline, in the dev images.
# It writes unsigned binaries and a SHA256SUMS file. The engineer never signs: the founder signs SHA256SUMS with his release key
# before the files are handed out (an internal working paper).
#
#   tools/build-link-tool.sh <out-dir inside the repository, e.g. .work/link-tool>
#
# Windows runs only on a Windows machine: the check is `swanomaly-link.exe verify <claim.json>` (no secret).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:?usage: tools/build-link-tool.sh <out-dir inside the repository>}"
case "$OUT" in /*) ;; *) OUT="$ROOT/$OUT" ;; esac
case "$OUT" in "$ROOT"/*) ;; *) echo "FAIL: the out dir must be inside the repository" >&2; exit 1 ;; esac
REL="${OUT#"$ROOT"/}"
mkdir -p "$OUT/linux-x86_64" "$OUT/windows-x86_64"
COMMIT="$(git -C "$ROOT" rev-parse --short HEAD)"; DIRTY="$(git -C "$ROOT" status --porcelain | { grep -v "^??" || true; } | head -1)"
export MSYS_NO_PATHCONV=1
BUILD="cargo build --release --locked --offline -p swanomaly-desktop-core --bin swanomaly-link"
"$ROOT/tools/dev.sh" sh -c "$BUILD && cp /target/release/swanomaly-link /work/$REL/linux-x86_64/swanomaly-link"
SWANOMALY_DEV_IMAGE="${SWANOMALY_DEV_WIN_IMAGE:-swanomaly-dev-win:2}" "$ROOT/tools/dev.sh" sh -c \
  "$BUILD --target x86_64-pc-windows-gnu && cp /target/x86_64-pc-windows-gnu/release/swanomaly-link.exe /work/$REL/windows-x86_64/swanomaly-link.exe"
( cd "$OUT" && find linux-x86_64 windows-x86_64 -type f -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS && cat SHA256SUMS )
echo "built from commit $COMMIT${DIRTY:+ (WITH UNCOMMITTED CHANGES: do not hand these out)}; unsigned: the founder signs SHA256SUMS"
