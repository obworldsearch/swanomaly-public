#!/usr/bin/env bash
# The whole journey with the reference pools, to compare your pool with: a node, a PROP 1 % pool and a SOLO loyalty 2 % pool,
# two official miners on each, the conformance check on both, 720 blocks of maturity, the payments, and each worker's balance on
# the chain against what its pool says it paid. Ends with REFERENCE-RUN PASS or FAIL. Uses its own directory (run-reference).
#
#   ./reference-run.sh [threads per miner, default 1]
set -uo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export KIT_RUN="${KIT_RUN:-$K/run-reference}"
THREADS="${1:-1}"
RUN="$KIT_RUN"
if [ -e "$RUN" ]; then
    echo "$RUN exists from an earlier run: move it away (or give another KIT_RUN)" >&2
    exit 2
fi
mkdir -p "$RUN"
start_time=$(date +%s)
say() { printf '%5ss %s\n' "$(($(date +%s) - start_time))" "$*"; }
FAIL=0
fail() {
    say "FAIL: $*"
    FAIL=1
}
MINERS=()
cleanup() {
    for p in "${MINERS[@]}"; do kill "$p" 2>/dev/null; done
    "$K/stop.sh" >/dev/null 2>&1
}
trap cleanup EXIT
height() { "$K/chain.sh" height; }
wait_height() { # height seconds
    local limit=$(($(date +%s) + $2))
    while [ "$(height)" -lt "$1" ]; do
        [ "$(date +%s)" -lt "$limit" ] || return 1
        sleep 5
    done
}

"$K/start.sh" --pools || exit 1
PROP=$(grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/prop.txt" | head -1)
SOLO=$(grep -oE 'swnm1[0-9a-z]+' "$RUN/keys/solo.txt" | head -1)
declare -a W
for i in 1 2 3 4; do W[$i]=$("$K/address.sh" "worker$i"); done
miner() { # number url pool
    "$K/mine.sh" "$2" "$3" "${W[$1]}" --threads "$THREADS" >"$RUN/miner$1.log" 2>&1 &
    MINERS+=($!)
}
miner 1 http://127.0.0.1:19560 "$PROP"
miner 2 http://127.0.0.1:19560 "$PROP"
miner 3 http://127.0.0.1:19561 "$SOLO"
miner 4 http://127.0.0.1:19561 "$SOLO"
say "four miners started"

wait_height 20 1200 || { fail "no 20 blocks after 20 minutes: see $RUN/miner1.log and $RUN/node.log"; echo "REFERENCE-RUN FAIL"; exit 1; }
say "height $(height)"
for pool in prop:19560 solo:19561; do
    "$K/check.sh" "http://127.0.0.1:${pool#*:}" >"$RUN/check-${pool%:*}.log" 2>&1 || fail "conformance check of the ${pool%:*} pool"
    say "check ${pool%:*}: $(grep -c '^PASS' "$RUN/check-${pool%:*}.log") pass, $(grep -c '^FAIL' "$RUN/check-${pool%:*}.log") fail"
done

# Maturity: the first credits are booked in the first blocks, so 760 blocks after the 20th they can be paid.
target=$(($(height) + 760))
last=$(date +%s)
while [ "$(height)" -lt "$target" ]; do
    [ $(($(date +%s) - start_time)) -lt 14400 ] || { fail "height $target not reached in 4 hours"; break; }
    if [ $(($(date +%s) - last)) -ge 300 ]; then
        say "height $(height) of $target"
        last=$(date +%s)
    fi
    sleep 10
done
say "height $(height): paying"

for pool in prop solo; do
    "$K/payout.sh" "$pool" --dry-run >"$RUN/dry-$pool.log" 2>&1 || fail "dry run of $pool"
    "$K/payout.sh" "$pool" >"$RUN/payout-$pool.log" 2>&1 || fail "payout of $pool"
    say "payout $pool: $(tail -1 "$RUN/payout-$pool.log")"
done
wait_height $(($(height) + 40)) 1200 || fail "the payments were not followed by blocks"

for pair in "prop 1 2" "solo 3 4"; do
    read -r pool a b <<<"$pair"
    "$K/payout.sh" "$pool" --owed >"$RUN/owed-$pool.log" 2>&1 || fail "owed of $pool"
    for i in "$a" "$b"; do
        paid=$(awk -v w="${W[$i]}" '$1 == w { print $4 }' "$RUN/owed-$pool.log")
        balance=$("$K/chain.sh" account "${W[$i]}" | grep -oE '"balance":"?[0-9]+' | grep -oE '[0-9]+$')
        if [ "${paid:-0}" -gt 0 ] && [ "${balance:-0}" = "$paid" ]; then
            say "$pool worker$i: paid $paid cygnets, balance on chain $balance"
        else
            fail "$pool worker$i: the pool says paid ${paid:-0}, the chain says ${balance:-0}"
        fi
    done
    say "$pool: $(grep '^kept by the pool' "$RUN/owed-$pool.log")"
done

say "height $(height); logs and books in $RUN"
if [ "$FAIL" = 0 ]; then echo "REFERENCE-RUN PASS"; else echo "REFERENCE-RUN FAIL"; fi
exit "$FAIL"
