#!/usr/bin/env bash
# ADR 0146: the dataset files as a release artifact. Takes a directory of `<table id>.rds` files, packs those of the tables of the launch genesis
# (IDS below: the tables of profile-mainnet-2026-12.json and the training-only table 8010; other files are left out), and writes next to them what a node
# operator needs to fetch and verify: SHA256SUMS, MANIFEST.txt (table, size, SHA-256) and one archive. The AUTHORITATIVE check is the node's own:
# `swanomaly-node genesis check <genesis> --real-data-dir <dir>` and the start-up check compare the
# BLAKE3 hash pinned in the build (`swanomaly-mined-train::real::PINNED`); the SHA-256 here only detects a damaged download.
#
#   tools/real-data/package.sh <dir with the .rds files> <out dir> <label>
# The archive is signed with the release key like any other release file (an internal working paper); this script signs nothing.
set -euo pipefail
SRC="${1:?directory with the .rds files}"; OUT="${2:?output directory}"; LABEL="${3:?label, e.g. 2026-12}"
IDS="1003 1004 8006 8010 9001 9004 15001 23012"
mkdir -p "$OUT"
for id in $IDS; do [ -s "$SRC/$id.rds" ] || { echo "missing $SRC/$id.rds" >&2; exit 1; }; done
for id in $IDS; do head -c 4 "$SRC/$id.rds" | grep -q RDS1 || { echo "$id.rds is not an RDS1 file" >&2; exit 1; }; done
# The providers' credits travel with the files (the node reads only the .rds files).
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
for id in $IDS; do cp "$SRC/$id.rds" "$STAGE/"; done
cat >"$STAGE/CREDITS.txt" <<'CREDITS'
Data files of the models. Each file is derived from public data of these providers. None of them endorses Swanomaly or these tables.
1003: NOAA GHCN-Daily daily precipitation records.
1004: NOAA National Hurricane Center, HURDAT2.
8006: TESS Objects of Interest catalogue of Guerrero et al. (2021), ApJS 254, 39, arXiv:2103.12538, CC BY 4.0, and our measurements on
      TESS light curves from MAST. Modified: rows selected, derived columns computed. No TESS Input Catalog value is used.
9004: catalogue of Kepler candidates of Lissauer et al. (2024), Planetary Science Journal 5, 152, arXiv:2311.00238, CC BY 4.0.
      Modified: ten columns selected and transformed.
8010: light curves of the TESS mission from MAST (STScI, operated by AURA under NASA contract NAS5-26555; TESS is funded by NASA's Science
      Mission Directorate), modified (features and folded views computed); labels from Guerrero et al. (2021), arXiv:2103.12538, CC BY 4.0.
9001: NASA OMNI2 solar-wind records and the GFZ Potsdam Kp index, CC BY 4.0, modified.
15001: European Central Bank euro foreign exchange reference rates, modified (daily changes and labels computed from the rates).
23012: CMS open data of 2012, CERN Open Data portal, CC0.
No legal certification of these rights has been obtained. That the CC BY 4.0 licence of an arXiv article also covers its data table or ancillary file is our reading, not a statement of its authors.
CREDITS
: >"$OUT/MANIFEST.txt"
for id in $IDS; do printf '%s\t%s\t%s\n' "$id" "$(stat -c %s "$SRC/$id.rds")" "$(sha256sum "$SRC/$id.rds" | cut -d' ' -f1)" >>"$OUT/MANIFEST.txt"; done
(cd "$SRC" && sha256sum $(for id in $IDS; do echo "$id.rds"; done)) >"$OUT/SHA256SUMS"
tar -C "$STAGE" --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner -czf "$OUT/swanomaly-real-data-$LABEL.tar.gz" CREDITS.txt $(for id in $IDS; do echo "$id.rds"; done)
(cd "$OUT" && sha256sum "swanomaly-real-data-$LABEL.tar.gz" >"swanomaly-real-data-$LABEL.tar.gz.sha256")
cat "$OUT/MANIFEST.txt"; ls -l "$OUT"
