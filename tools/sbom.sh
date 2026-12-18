#!/usr/bin/env bash
# CycloneDX software bills of materials (ADR 0058), written to the directory given (default
# target/sbom): rust/<crate>.cdx.json for every Rust workspace crate (cargo-cyclonedx, dev image
# version 11) and js/<package>.cdx.json for every pnpm workspace package (pnpm's built-in
# `pnpm sbom`). Run in the dev image: tools/dev.sh just sbom.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:-$ROOT/target/sbom}"
case "$OUT" in /*) ;; *) OUT="$ROOT/$OUT" ;; esac
rm -rf "$OUT"
mkdir -p "$OUT/rust" "$OUT/js"
cd "$ROOT"

# cargo-cyclonedx writes <crate>.cdx.json next to each Cargo.toml: move them out of the tree.
cargo cyclonedx --format json --spec-version 1.6 --describe crate >/dev/null
while IFS= read -r -d '' f; do
    mv "$f" "$OUT/rust/"
done < <(find crates tables tests apps -name '*.cdx.json' -not -path '*/node_modules/*' -print0)

# One SBOM per workspace package from the lockfile (no network).
pnpm -r --silent sbom --sbom-format cyclonedx --sbom-type application --sbom-spec-version 1.6 --lockfile-only --split \
    --out "$OUT/js/%s.cdx.json" >/dev/null

rust="$(find "$OUT/rust" -name '*.cdx.json' | wc -l)"
js="$(find "$OUT/js" -name '*.cdx.json' | wc -l)"
[ "$rust" -gt 0 ] && [ "$js" -gt 0 ] || { echo "sbom: missing output (rust $rust, js $js)" >&2; exit 1; }
echo "sbom: $rust Rust and $js JavaScript CycloneDX documents in $OUT"
