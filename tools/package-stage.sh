#!/usr/bin/env bash
# Stage the launch tables for signing (the twelve of the testnet, or the seven of the mainnet with --mainnet; §9.12, B.8, ADR 0021, ADR 0135, ADR 0157, ADR 0166): builds the `swanomaly-pkg` tool, the engine
# libraries and the public manifests, and signs NOTHING. The signing runs elsewhere, with the release key, in
# deploy/scripts/sign-packages.sh, so that the key never comes near the build machine. Run inside the dev image.
#
#   tools/package-stage.sh [--mainnet] <stage dir> [<windows engines dir> [<linux cuda engines dir>]]
#
# Without --mainnet the twelve tables of the testnet are staged. With --mainnet the seven tables of the mainnet launch set (ADR 0157 and ADR 0166) are:
# ATM-03 v2 (ADR 0163), ATM-04, SWX-01 v2, SWX-04 (ADR 0166, the host of the Kepler task), SPA-06, FIN-01 v2, PHY-12 (the version 2 TDDs of SWX-01 and FIN-01 were signed by the founder on 2026-12-16; the version 1 folders
# stay in the repository and in the testnet list).
#
# The optional second argument is the output directory of tools/build-engines-windows.sh (<dir>/<code>/windows-x86_64[-avx2].dll):
# its libraries are added to each table's package, so Windows miners find an engine. Any other windows-x86_64*.dll next to them
# (the GPU engine windows-x86_64-cuda.dll, copied in by hand) is added too. Check them first on Windows with
# tools\check-engines-windows.ps1: a package signs whatever it is given.
#
# The optional third argument (or the environment variable SWN_LINUX_CUDA_DIR; give "" as the second argument to skip the Windows engines) is the output directory of
# tools/build-cuda-engines-linux.sh (<dir>/<code>/linux-x86_64-cuda.so): the Linux CUDA engine of every table that has one is added as engines/linux-x86_64-cuda.so, so a Linux miner
# started with --gpu finds it in the package (without it the miner says "the package has no CUDA engine for this host" and mines on the CPU). A table whose engine crate has no `cuda`
# feature (ATM-11) takes none; a table that has the feature but no library in that directory stops the script. Check the libraries first, on a machine with an NVIDIA GPU, with
# tools/check-engines-linux.sh (it can also be run on <stage>/tables afterwards, to check the very bytes that will be signed). Without the argument nothing changes.
#
# Layout written: <stage>/pkg (the tool), <stage>/tables/<code>/{manifest.public.toml,id,version,engines/<name>} per table,
# <stage>/MANIFEST (code, table id, version, one line per table).
set -euo pipefail

MAINNET=0
if [ "${1:-}" = "--mainnet" ]; then MAINNET=1; shift; fi
STAGE="${1:?usage: tools/package-stage.sh [--mainnet] <stage dir> [<windows engines dir> [<linux cuda engines dir>]]}"
WINDOWS="${2:-}"
[ -z "$WINDOWS" ] || [ -d "$WINDOWS" ] || { echo "FAIL: $WINDOWS is not a directory" >&2; exit 1; }
LINUX_CUDA="${3:-${SWN_LINUX_CUDA_DIR:-}}"
[ -z "$LINUX_CUDA" ] || [ -d "$LINUX_CUDA" ] || { echo "FAIL: $LINUX_CUDA is not a directory" >&2; exit 1; }
BIN="${CARGO_TARGET_DIR:-/target}/release"
# The twelve tables of the testnet (ADR 0135): ATM-11 plus the eleven of ADR 0112, at the versions the devnet packages them.
TABLES=(tables/atm-11/v1 tables/atm-03/v1 tables/atm-04/v1 tables/oce-01/v1 tables/swx-01/v1 tables/geo-08/v2 tables/ene-01/v1
        tables/cyb-01/v1 tables/spa-02/v1 tables/mth-02/v1 tables/fin-01/v1 tables/phy-12/v2)

if [ "$MAINNET" = 1 ]; then
    TABLES=(tables/atm-03/v2 tables/atm-04/v1 tables/swx-01/v2 tables/swx-04/v1 tables/spa-06/v1 tables/fin-01/v2 tables/phy-12/v2)
fi

# The stage directory is emptied before it is filled. It is the operator's argument, so a typo must not empty another directory (review
# 2026-12-19, S-5): it must not be the root, a home or a parent of the current directory, and an existing non-empty one must be a stage (it
# holds the MANIFEST this script writes).
STAGE_ABS="$(realpath -m -- "$STAGE")" || { echo "FAIL: cannot resolve $STAGE" >&2; exit 1; }
case "$STAGE_ABS" in
  /|/usr|/etc|/var|/home|/mnt|/tmp|"$HOME"|"$(pwd)"|"$(dirname "$(pwd)")")
    echo "FAIL: refusing to empty $STAGE (not a directory made for staging)" >&2; exit 1 ;;
esac
if [ -d "$STAGE" ] && [ -n "$(ls -A "$STAGE" 2>/dev/null)" ] && [ ! -e "$STAGE/MANIFEST" ]; then
    echo "FAIL: refusing to empty $STAGE: it is not empty and is not a stage directory of this script (no MANIFEST)" >&2; exit 1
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
        bash tools/build-engines.sh "$out/engines" >/dev/null
    else
        crate="engine-${code}"; lib="lib${crate//-/_}.so"
        cargo build -q --release -p "$crate"
        cp "$BIN/$lib" "$out/engines/linux-x86_64.so"
    fi
    if [ -n "$LINUX_CUDA" ]; then
        if grep -q '^cuda = ' "$dir/engine/Cargo.toml"; then
            [ -f "$LINUX_CUDA/$code/linux-x86_64-cuda.so" ] || { echo "FAIL: no Linux CUDA engine for $code in $LINUX_CUDA" >&2; exit 1; }
            cp "$LINUX_CUDA/$code/linux-x86_64-cuda.so" "$out/engines/linux-x86_64-cuda.so"
        else
            echo "   no CUDA engine for $code (the table has none)"
        fi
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
