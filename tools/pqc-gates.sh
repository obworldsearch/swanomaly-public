#!/usr/bin/env bash
# The four gates of ADR 0144 (decision D5) that must be green before the genesis is signed. One line per gate: PASS, FAIL or MANUAL.
#
#   gate 1  libcrux-ml-dsa is built without `simd128` or `simd256` (so every node verifies with the same portable code)   [automatic]
#   gate 2  latest upstream release and ownership of libcrux-ml-dsa, then the test plan again                            [MANUAL: needs a human and the network]
#   gate 3  the NIST external-interface vectors (ML-DSA-65) on the lockfile versions, and the differential test of
#           libcrux-ml-dsa against fips204 (random keys, messages, contexts; valid and corrupted signatures)           [automatic]
#   gate 4  a second reviewer reads swanomaly-crypto/src/mldsa.rs and auth.rs                                           [MANUAL: needs a human]
#
# The manual gates are listed, never ticked, by this script: their items are the check boxes of an internal working paper,
# and only a person ticks them. The script says how many are ticked; with --strict an unticked item is a failure.
#
# Usage (inside the developer image, or from the host: the script starts the image itself when cargo is not found):
#   tools/pqc-gates.sh                      all gates
#   tools/pqc-gates.sh --gate 1             only the named automatic gate (1 or 3), without the manual lines; --gate 1 --gate 3 for both
#   tools/pqc-gates.sh --cases 3000         random cases of the differential test (default 3000)
#   tools/pqc-gates.sh --strict             unticked manual items fail the run
# Works offline: cargo runs with --offline against the local registry cache. Exit status 1 when any gate FAILs.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if ! command -v cargo >/dev/null 2>&1; then
  if [ -z "${PQC_GATES_IN_DEV:-}" ] && [ -x "$ROOT/tools/dev.sh" ]; then
    exec bash "$ROOT/tools/dev.sh" env PQC_GATES_IN_DEV=1 bash tools/pqc-gates.sh "$@"
  fi
  echo "FAIL: cargo not found (run through tools/dev.sh)" >&2
  exit 1
fi

GATES=""; CASES=3000; STRICT=0; EXPLICIT=0
while [ $# -gt 0 ]; do
  case "$1" in
    --gate) GATES="$GATES $2"; EXPLICIT=1; shift 2 ;;
    --cases) CASES="$2"; shift 2 ;;
    --strict) STRICT=1; shift ;;
    -h|--help) sed -n '2,21p' "$0"; exit 0 ;;
    *) echo "unknown argument $1" >&2; exit 2 ;;
  esac
done
GATES="${GATES:-1 3}"
[[ "$CASES" =~ ^[0-9]+$ ]] || { echo "--cases wants a number" >&2; exit 2; }
want() { case " $GATES " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

DOC="docs/analysis/pqc-genesis-gates.md"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
FAILED=0
pass()   { printf 'PASS   %s\n' "$*"; }
fail()   { printf 'FAIL   %s\n' "$*"; FAILED=$((FAILED + 1)); }
manual() { printf 'MANUAL %s\n' "$*"; }
detail() { printf '         %s\n' "$*"; }

lock_version() { # <package> : the version in Cargo.lock
  awk -v p="$1" '$0 == "name = \"" p "\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock
}
pinned_version() { # <package> : the exact pin (=x.y.z) in the workspace manifest
  sed -n "s/^$1 = {.*version = \"=\([0-9.]*\)\".*/\1/p" Cargo.toml | head -1
}
# True (exit 0) when the text on stdin shows a simd128 or simd256 feature switched on.
has_simd() { grep -Eq 'feature "simd(128|256)"|"simd(128|256)"|simd(128|256) *='; }

# ------------------------------------------------------------------------------------------------------------------------------
gate1() {
  local name="gate 1 (no simd128/simd256 in libcrux-ml-dsa)" ok=1 version targets_ok=0 targets_skipped="" out t crate
  version="$(lock_version libcrux-ml-dsa)"
  # The detector must be able to fail: it sees a switched-on feature and does not see the one we use.
  if ! printf '└── libcrux-ml-dsa feature "simd256"\n' | has_simd || printf '└── libcrux-ml-dsa feature "mldsa65"\n' | has_simd; then
    fail "$name: the detector itself is broken"; return
  fi
  # 1. the manifests: no line naming a libcrux crate may ask for a simd feature.
  local manifests
  manifests="$(grep -rn 'libcrux' --include=Cargo.toml . 2>/dev/null | grep -v '/node_modules/' | grep -v '^\./target/' || true)"
  if printf '%s\n' "$manifests" | grep -E 'simd(128|256)' >/dev/null; then
    fail "$name: a manifest turns a simd feature on"; printf '%s\n' "$manifests" | grep -E 'simd(128|256)' | while read -r l; do detail "$l"; done; return
  fi
  # 2. the resolved features, for every target of the project that the local registry cache can resolve (cargo tree needs the
  #    package sources of the target; a target whose sources were never downloaded is skipped and said so).
  for t in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-unknown-linux-gnu aarch64-apple-darwin; do
    out="$TMP/tree-$t.txt"; : > "$out"
    for crate in libcrux-ml-dsa libcrux-sha3 libcrux-intrinsics; do
      if ! cargo tree --offline --color never --workspace --target "$t" -e features -i "$crate" >>"$out" 2>"$TMP/tree-err.txt"; then
        if grep -q 'failed to download\|offline' "$TMP/tree-err.txt"; then
          targets_skipped="$targets_skipped $t"; : > "$out"; break
        fi
        fail "$name: cargo tree failed for $crate on $t"; detail "$(head -2 "$TMP/tree-err.txt" | tr '\n' ' ')"; return
      fi
    done
    [ -s "$out" ] || continue
    # Not vacuous: the tree must show the one feature we do use.
    if ! grep -q 'libcrux-ml-dsa feature "mldsa65"' "$out"; then
      fail "$name: the tree for $t does not show libcrux-ml-dsa with mldsa65: the check would be vacuous"; return
    fi
    if has_simd <"$out"; then
      ok=0; fail "$name: a simd feature is on for $t"; grep -E 'simd(128|256)' "$out" | head -3 | while read -r l; do detail "$l"; done
    else
      targets_ok=$((targets_ok + 1))
    fi
  done
  [ "$ok" = 1 ] || return
  if [ "$targets_ok" -lt 1 ]; then fail "$name: no target could be resolved offline"; return; fi
  pass "$name: libcrux-ml-dsa $version has only the feature mldsa65 (checked libcrux-ml-dsa, libcrux-sha3 and libcrux-intrinsics on $targets_ok target(s))"
  [ -z "$targets_skipped" ] || detail "not resolvable offline here, so not checked:$targets_skipped"
}

# ------------------------------------------------------------------------------------------------------------------------------
# One run of the crypto crate's ML-DSA tests; $1 = label, $2 = differential seed (or empty for the test's own default).
run_crypto_tests() {
  local label="$1" seed="$2" log="$TMP/crypto-$1.log"
  if [ -n "$seed" ]; then export PQC_DIFF_SEED="$seed"; else unset PQC_DIFF_SEED; fi
  PQC_DIFF_CASES="$CASES" cargo test --release --offline -j4 -p swanomaly-crypto \
    --lib --test mldsa_acvp --test mldsa_canonical --test mldsa_fips204 --test mldsa_differential -- --nocapture --test-threads=2 >"$log" 2>&1
  local status=$?
  unset PQC_DIFF_SEED
  printf '%s\n' "$log:$status"
}

gate3() {
  local name="gate 3 (NIST vectors and libcrux vs fips204)"
  local lib_v fips_v lib_pin fips_pin
  lib_v="$(lock_version libcrux-ml-dsa)"; fips_v="$(lock_version fips204)"
  lib_pin="$(pinned_version libcrux-ml-dsa)"; fips_pin="$(pinned_version fips204)"
  if [ -z "$lib_v" ] || [ -z "$fips_v" ] || [ "$lib_v" != "$lib_pin" ] || [ "$fips_v" != "$fips_pin" ]; then
    fail "$name: Cargo.lock (libcrux-ml-dsa '$lib_v', fips204 '$fips_v') does not match the exact pins of Cargo.toml ('$lib_pin', '$fips_pin')"; return
  fi
  local fresh a b status log
  fresh="0x$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')"
  a="$(run_crypto_tests fixed "")"; b="$(run_crypto_tests fresh "$fresh")"
  for r in "$a" "$b"; do
    log="${r%:*}"; status="${r##*:}"
    if [ "$status" != 0 ]; then
      fail "$name: cargo test failed (exit $status), see below"; grep -E '^test .*(FAILED|failed)|panicked|DISAGREE|error(\[|:)' "$log" | head -8 | while read -r l; do detail "$l"; done; return
    fi
  done
  local must
  for must in 'test key_generation ... ok' 'test signature_generation ... ok' 'test signature_verification ... ok' \
              'test the_vector_file_is_the_one_that_was_checked ... ok' 'test the_two_implementations_agree ... ok' \
              'test the_two_implementations_give_the_same_verdicts ... ok'; do
    grep -qF "$must" "$TMP/crypto-fixed.log" || { fail "$name: expected '$must' in the output (the test did not run)"; return; }
  done
  local d1 d2
  d1="$(grep -h 'ml-dsa differential:' "$TMP/crypto-fixed.log" | head -1)"; d2="$(grep -h 'ml-dsa differential:' "$TMP/crypto-fresh.log" | head -1)"
  case "$d1$d2" in *"0 disagreements"*"0 disagreements"*) ;; *) fail "$name: no clean differential summary in the output"; return ;; esac
  local total
  total="$(awk '/^test result:/ { for (i = 1; i <= NF; i++) if ($i == "passed;") s += $(i - 1) } END { print s + 0 }' "$TMP/crypto-fixed.log")"
  pass "$name: libcrux-ml-dsa $lib_v and fips204 $fips_v (lockfile); NIST ACVP ML-DSA-65 external 25 keyGen + 30 sigGen + 15 sigVer, canonical-encoding, cross-implementation and differential tests green${total:+ ($total tests)}"
  detail "fixed seed : ${d1#ml-dsa differential: }"
  detail "fresh seed : ${d2#ml-dsa differential: }"
}

# ------------------------------------------------------------------------------------------------------------------------------
# Manual gates: how many items of the section are ticked in the document. This script never ticks anything.
manual_gate() { # <n> <title>
  local n="$1" title="$2" done_n total_n body
  if [ ! -f "$DOC" ]; then fail "gate $n ($title): $DOC is missing"; return; fi
  body="$(sed -n "/<!-- gate$n:begin -->/,/<!-- gate$n:end -->/p" "$DOC")"
  total_n="$(printf '%s\n' "$body" | grep -cE '^- \[[ xX]\]' || true)"
  done_n="$(printf '%s\n' "$body" | grep -cE '^- \[[xX]\]' || true)"
  if [ "$total_n" = 0 ]; then fail "gate $n ($title): no check list found in $DOC"; return; fi
  manual "gate $n ($title): $done_n of $total_n items ticked in $DOC. A person does this; nothing here ticks it."
  printf '%s\n' "$body" | grep -E '^- \[ \]' | sed 's/^- \[ \] /         todo: /' | head -6
  if [ "$STRICT" = 1 ] && [ "$done_n" != "$total_n" ]; then FAILED=$((FAILED + 1)); detail "--strict: unticked items fail the run"; fi
}

echo "ADR 0144 D5 gates (before the genesis is signed), $(date -u +%FT%TZ)"
want 1 && gate1
[ "$EXPLICIT" = 1 ] || manual_gate 2 "latest upstream release and ownership of libcrux-ml-dsa, then the test plan again"
want 3 && gate3
[ "$EXPLICIT" = 1 ] || manual_gate 4 "second reviewer reads swanomaly-crypto/src/mldsa.rs and auth.rs"
echo
if [ "$FAILED" -gt 0 ]; then echo "PQC GATES: $FAILED FAILED"; exit 1; fi
echo "PQC GATES: automatic gates green; the MANUAL gates are not done until a person ticks them in $DOC"
