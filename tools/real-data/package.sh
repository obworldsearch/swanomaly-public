#!/usr/bin/env bash
# ADR 0146: the dataset files as a release artifact. Takes the directory of `<table id>.rds` files, refuses a directory that does not hold exactly the
# nine pinned files, and writes next to them what a node operator needs to fetch and verify: SHA256SUMS, MANIFEST.txt (table, size, SHA-256) and one
# archive. The AUTHORITATIVE check is the node's own: `swanomaly-node genesis check <genesis> --real-data-dir <dir>` and the start-up check compare the
# BLAKE3 hash pinned in the build (`swanomaly-mined-train::real::PINNED`); the SHA-256 here only detects a damaged download.
#
#   tools/real-data/package.sh <dir with the .rds files> <out dir> <label>
# The archive is signed with the release key like any other release file (an internal working paper); this script signs nothing.
set -euo pipefail
SRC="${1:?directory with the .rds files}"; OUT="${2:?output directory}"; LABEL="${3:?label, e.g. 2026-12}"
IDS="1003 1004 4001 8002 8006 9001 9004 15001 23012"
mkdir -p "$OUT"
for id in $IDS; do [ -s "$SRC/$id.rds" ] || { echo "missing $SRC/$id.rds" >&2; exit 1; }; done
n="$(ls "$SRC" | grep -c '\.rds$')"
[ "$n" = 9 ] || { echo "expected exactly 9 .rds files, found $n" >&2; exit 1; }
for id in $IDS; do head -c 4 "$SRC/$id.rds" | grep -q RDS1 || { echo "$id.rds is not an RDS1 file" >&2; exit 1; }; done
: >"$OUT/MANIFEST.txt"
for id in $IDS; do printf '%s\t%s\t%s\n' "$id" "$(stat -c %s "$SRC/$id.rds")" "$(sha256sum "$SRC/$id.rds" | cut -d' ' -f1)" >>"$OUT/MANIFEST.txt"; done
(cd "$SRC" && sha256sum $(for id in $IDS; do echo "$id.rds"; done)) >"$OUT/SHA256SUMS"
tar -C "$SRC" --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner -czf "$OUT/swanomaly-real-data-$LABEL.tar.gz" $(for id in $IDS; do echo "$id.rds"; done)
(cd "$OUT" && sha256sum "swanomaly-real-data-$LABEL.tar.gz" >"swanomaly-real-data-$LABEL.tar.gz.sha256")
cat "$OUT/MANIFEST.txt"; ls -l "$OUT"
