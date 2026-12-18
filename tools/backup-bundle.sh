#!/usr/bin/env bash
# End-of-session backup (ADR 0023): a git bundle of every branch in ../swanomaly-backups/, verified,
# for the founder to copy to an encrypted external drive. Never pushes anywhere.
#
#   tools/backup-bundle.sh
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
if [ -n "$(git remote)" ]; then
    echo "refusing: this repository must have no remote (ADR 0023)" >&2
    exit 1
fi
OUT="../swanomaly-backups"
mkdir -p "$OUT"
NAME="swanomaly-$(date -u +%Y%m%dT%H%M%SZ)-$(git rev-parse --short HEAD).bundle"
git bundle create "$OUT/$NAME" --all
git bundle verify "$OUT/$NAME" >/dev/null
echo "bundle: $OUT/$NAME ($(du -h "$OUT/$NAME" | cut -f1)), $(git rev-list --all --count) commits"
