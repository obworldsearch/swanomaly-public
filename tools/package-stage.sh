#!/usr/bin/env bash
# Stage the twelve launch tables for signing (§9.12, B.8, ADR 0021, ADR 0135): builds the `swanomaly-pkg` tool, the engine
# libraries and the public manifests, and signs NOTHING. The signing runs elsewhere, with the release key, in
# deploy/scripts/sign-packages.sh, so that the key never comes near the build machine. Run inside the dev image.
#
#   tools/package-stage.sh [--mainnet] <stage dir> [<windows engines dir>]
#
# Without --mainnet the twelve tables of the testnet are staged. With --mainnet the six tables of the mainnet launch set (ADR 0157) are:
# ATM-03 v2 (ADR 0163), ATM-04, SWX-01 v2, SPA-06, FIN-01 v2, PHY-12 (the version 2 TDDs of SWX-01 and FIN-01 were signed by the founder on 2026-12-16; the version 1 folders
# stay in the repository and in the testnet list).
#
# The optional second argument is the output directory of tools/build-engines-windows.sh (<dir>/<code>/windows-x86_64[-avx2].dll):
# its libraries are added to each table's package, so Windows miners find an engine. Any other windows-x86_64*.dll next to them
# (the GPU engine windows-x86_64-cuda.dll, copied in by hand) is added too. Check them first on Windows with
# tools\check-engines-windows.ps1: a package signs whatever it is given.
#
# Layout written: <stage>/pkg (the tool), <stage>/tables/<code>/{manifest.public.toml,id,version,engines/<name>} per table,
# <stage>/MANIFEST (code, table id, version, one line per table).
set -euo pipefail

MAINNET=0
if [ "${1:-}" = "--mainnet" ]; then MAINNET=1; shift; fi
STAGE="${1:?usage: tools/package-stage.sh [--mainnet] <stage dir> [<windows engines dir>]}"
WINDOWS="${2:-}"
[ -z "$WINDOWS" ] || [ -d "$WINDOWS" ] || { echo "FAIL: $WINDOWS is not a directory" >&2; exit 1; }
BIN="${CARGO_TARGET_DIR:-/target}/release"
# The twelve launch tables (ADR 0135): ATM-11 plus the eleven of ADR 0112, at the versions the devnet packages them.
TABLES=(tables/atm-11/v1 tables/atm-03/v1 tables/atm-04/v1 tables/oce-01/v1 tables/swx-01/v1 tables/geo-08/v2 tables/ene-01/v1
        tables/cyb-01/v1 tables/spa-02/v1 tables/mth-02/v1 tables/fin-01/v1 tables/phy-12/v2)

if [ "$MAINNET" = 1 ]; then
    TABLES=(tables/atm-03/v2 tables/atm-04/v1 tables/swx-01/v2 tables/spa-06/v1 tables/fin-01/v2 tables/phy-12/v2)
fi

rm -rf "$STAGE"; mkdir -p "$STAGE/tables"
cargo build -q --release -p swanomaly-pkg
cp "$BIN/swanomaly-pkg" "$STAGE/pkg"
: >"$STAGE/MANIFEST"
for dir in "${TABLES[@]}"; do
    code="$(basename "$(dirname "$dir")")-$(basename "$dir")"
    id="$(grep -E '^id *=' "$dir/manifest.toml" | head -1 | sed -E 's/^id *= *([0-9]+).*/\1/')"
    version="$(grep -E '^version *=' "$dir/manifest.toml" | head -1 | sed -E 's/^version *= *([0-9]+).*/\1/')"
    echo "== $code (table $id v$version)"
    out="$STAGE/tables/$code"; mkdir -p "$out/engines"
    "$BIN/swanomaly-pkg" manifest --from "$dir/manifest.toml" --out "$out/manifest.public.toml" >/dev/null
    if [ "$code" = atm-11-v1 ]; then
        tools/build-engines.sh "$out/engines" >/dev/null
    else
        crate="engine-${code}"; lib="lib${crate//-/_}.so"
        cargo build -q --release -p "$crate"
        cp "$BIN/$lib" "$out/engines/linux-x86_64.so"
    fi
    if [ -n "$WINDOWS" ]; then
        found=0
        for f in "$WINDOWS/$code"/windows-x86_64*.dll; do
            [ -e "$f" ] || continue
            cp "$f" "$out/engines/$(basename "$f")"; found=1
        done
        [ "$found" = 1 ] || { echo "FAIL: no Windows engine for $code in $WINDOWS" >&2; exit 1; }
    fi
    echo "$id" >"$out/id"; echo "$version" >"$out/version"
    printf '%s %s %s\n' "$code" "$id" "$version" >>"$STAGE/MANIFEST"
    ls -1 "$out/engines" | sed 's/^/   engine /'
done
echo "staged $(wc -l <"$STAGE/MANIFEST") tables in $STAGE"
