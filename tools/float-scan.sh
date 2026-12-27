#!/usr/bin/env bash
# §9.4: no floating point anywhere in deterministic code. Builds the deterministic crates as
# machine code (no LTO bitcode) and scans the objects for x86-64 floating-point instructions.
# Runs inside the swanomaly-dev image: tools/dev.sh tools/float-scan.sh
set -euo pipefail
CRATES=(swanomaly-primitives swanomaly-fixmath swanomaly-prng swanomaly-consensus swanomaly-state swanomaly-mempool swanomaly-tsf swanomaly-engines table-atm-11-v1 table-cli-04-v1 table-phy-06-v1 table-phy-07-v1 table-swx-03-v1 table-atm-03-v1 table-atm-03-v2 table-cli-05-v1 table-phy-02-v1 table-mat-09-v1 table-mat-03-v1 table-tel-06-v1 table-inf-08-v1 table-fin-04-v1 table-tel-01-v1 table-spa-05-v1 table-swx-04-v1 table-swx-01-v1 table-fin-01-v1 table-phy-12-v1 table-phy-12-v2 table-atm-04-v1 table-atm-06-v1 table-ind-02-v1 table-mth-01-v1 table-mth-04-v1 table-mth-05-v1 table-mth-08-v1 table-alf-03-v1 table-tel-04-v1 table-ais-06-v1 table-ais-03-v1 table-geo-10-v1 table-ind-01-v1 table-agr-03-v1 table-trn-06-v1 table-mth-07-v1 table-mth-10-v1 table-mth-06-v1 table-ins-01-v1 table-ins-02-v1 table-ais-04-v1 table-ind-03-v1 table-ind-06-v1 table-spa-06-v1 table-ais-01-v1)
# The public copy carries only some of the tables: scan those this copy holds, and say which are absent.
present=()
for crate in "${CRATES[@]}"; do
  if [[ "$crate" != table-* ]] || [ -d "tables/$(sed -E 's/^table-(.*)-(v[0-9]+)$/\1\/\2/' <<<"$crate")" ]; then present+=("$crate"); else echo "not in this copy, not scanned: $crate"; fi
done
CRATES=("${present[@]}")
SCAN_DIR="${CARGO_TARGET_DIR:-target}/float-scan"
CARGO_PROFILE_RELEASE_LTO=off RUSTFLAGS="-C embed-bitcode=no" CARGO_TARGET_DIR="$SCAN_DIR" \
  cargo build --release --quiet $(printf -- '-p %s ' "${CRATES[@]}") -p swanomaly-mined-train
PATTERN='\bv?(add|sub|mul|div|sqrt|min|max)(ss|sd|ps|pd)\b|\bv?cvt[a-z0-9]*(ss|sd|ps|pd)[a-z0-9]*\b|\bv?u?comis[sd]\b|\bf(add|sub|mul|div|ld|stp?|ild|istp|sqrt)\b'
status=0
for crate in "${CRATES[@]}"; do
  lib="lib${crate//-/_}"
  rlib=$(find "$SCAN_DIR/release" -name "${lib}-*.rlib" -printf '%T@ %p\n' | sort -nr | head -1 | cut -d' ' -f2)
  [ -n "$rlib" ] || { echo "float-scan: no rlib for $crate" >&2; exit 2; }
  asm=$(objdump -d --no-show-raw-insn "$rlib" 2>/dev/null || true)
  lines=$(printf '%s\n' "$asm" | wc -l)
  if [ "$lines" -lt 200 ]; then
    echo "FAIL $crate: only $lines disassembled lines, the scan would be vacuous" >&2
    status=1
    continue
  fi
  hits=$(printf '%s\n' "$asm" | grep -Ec "$PATTERN" || true)
  if [ "$hits" != "0" ]; then
    echo "FAIL $crate: $hits floating-point instruction(s)"
    printf '%s\n' "$asm" | grep -E "$PATTERN" | head -5
    status=1
  else
    echo "pass $crate: $lines lines disassembled, no floating-point instruction"
  fi
done
# ADR 0142: the consensus runs one training step per block (node train.rs -> swanomaly-mined-train chain/intnet/intagg/tables/task).
# That crate also holds float code for tooling (aggregate, tests), so it is scanned per function: only functions of the consensus
# modules must be free of floating-point instructions, and the sources of those modules (and of the node's train.rs) must not name f32/f64.
CONSENSUS_MODS='chain|intnet|intagg|tables|task|spa02_task|real'
rlib=$(find "$SCAN_DIR/release" -name "libswanomaly_mined_train-*.rlib" -printf '%T@ %p\n' | sort -nr | head -1 | cut -d' ' -f2)
[ -n "$rlib" ] || { echo "float-scan: no rlib for swanomaly-mined-train" >&2; exit 2; }
asm=$(objdump -dC --no-show-raw-insn "$rlib" 2>/dev/null || true)
fn_asm=$(printf '%s\n' "$asm" | awk -v mods="$CONSENSUS_MODS" '
  /^[0-9a-f]+ <.*>:$/ { keep = ($0 ~ ("<swanomaly_mined_train::(" mods ")::")) }
  keep { print }')
fn_lines=$(printf '%s\n' "$fn_asm" | wc -l)
if [ "$fn_lines" -lt 200 ]; then
  echo "FAIL swanomaly-mined-train (consensus modules): only $fn_lines disassembled lines, the scan would be vacuous" >&2
  status=1
else
  hits=$(printf '%s\n' "$fn_asm" | grep -Ec "$PATTERN" || true)
  if [ "$hits" != "0" ]; then
    echo "FAIL swanomaly-mined-train (consensus modules): $hits floating-point instruction(s)"
    printf '%s\n' "$fn_asm" | grep -E "$PATTERN" | head -5
    status=1
  else
    echo "pass swanomaly-mined-train (consensus modules $CONSENSUS_MODS): $fn_lines lines disassembled, no floating-point instruction"
  fi
fi
SRC_FILES=$(for m in chain intnet intagg tables task spa02_task real; do echo "crates/swanomaly-mined-train/src/$m.rs"; done; echo crates/swanomaly-node/src/train.rs)
# \b(f32|f64)\b in code or comments of those files is a failure: spell the integer format out instead.
if grep -nE '\b(f32|f64)\b' $SRC_FILES; then
  echo "FAIL: f32/f64 named in a consensus training source (listed above)"
  status=1
else
  echo "pass source scan: no f32/f64 in the consensus training modules or node train.rs"
fi
exit $status
