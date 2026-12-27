#!/usr/bin/env bash
# The HiveOS scripts run as the Hive agent runs them (h-config.sh and h-stats.sh sourced, h-run.sh executed), with a stand-in miner in a
# temporary folder. No HiveOS, no rig, no network: it says nothing about a real rig. Linux with bash 4, procps and GNU date.
#
#   tools/test-hiveos-scripts.sh
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
pid=""
trap '[[ -n $pid ]] && kill "$pid" 2>/dev/null; rm -rf "$TMP"' EXIT
fails=0
check() { # <what> <expected> <got>
    if [[ $2 == "$3" ]]; then echo "ok    $1"; else echo "FAIL  $1: expected '$2', got '$3'"; fails=$((fails + 1)); fi
}

name=swanomaly-miner-hiveos
dir="$TMP/hive/miners/custom/$name"
mkdir -p "$dir"
cp "$ROOT"/tools/hiveos/h-*.sh "$ROOT/tools/hiveos/h-manifest.conf" "$dir/"
# the same placeholders as tools/hiveos-package.sh, and the two fixed HiveOS folders moved under the temporary one
sed -i "s|@VERSION@|9.9.9|g; s|@DEFAULT_NODE@|https://node.invalid|g; s|@DEFAULT_PACKAGES@|https://packages.invalid|g; s|@DEFAULT_RELEASE_KEY@|$(printf 'a%.0s' {1..64})|g" "$dir"/h-*
sed -i "s|=/hive/|=$TMP/hive/|; s|=/var/log/|=$TMP/log/|" "$dir/h-manifest.conf"
sed -i "s|\"/hive/miners/custom/|\"$TMP/hive/miners/custom/|" "$dir/h-config.sh"
args="$dir/miner.args"
log="$TMP/log/miner/custom/$name.log"

config() { # <pool url> <wallet> <extra>; prints the code h-config returns to the shell that sourced it
    (CUSTOM_URL="$1" CUSTOM_TEMPLATE="$2" CUSTOM_USER_CONFIG="$3"; . "$dir/h-manifest.conf"; . "$dir/h-config.sh" 2>/dev/null; echo "$?")
}
value() { grep -A1 -x -- "$1" "$args" | tail -n 1; }

check "an empty wallet is refused without ending the agent's shell" 1 "$(config "" "" "")"
check "and leaves no configuration" no "$([[ -e $args ]] && echo yes || echo no)"
check "a worker name alone is no wallet" 1 "$(config "" ".rig1" "")"
check "a wallet with a worker name is accepted" 0 "$(config "" "swnm1qtest.rig1" "--threads 12 --gpu")"
check "the worker name is removed" swnm1qtest "$(value --payout)"
check "no pool URL: the default node" https://node.invalid "$(value --node)"
check "extra arguments, one per line" 12 "$(value --threads)"
check "the last extra argument" --gpu "$(tail -n 1 "$args")"
check "a given node is used" 0 "$(config https://mine.invalid swnm1qtest "")"
check "with its address" https://mine.invalid "$(value --node)"

printf '#!/bin/sh\necho "miner started: $*"\n' >"$dir/swanomaly-miner"
chmod +x "$dir/swanomaly-miner"
bash "$dir/h-run.sh" >/dev/null 2>&1
check "h-run passes the arguments and writes the log h-stats reads" yes "$(grep -q 'miner started: --node https://mine.invalid --payout swnm1qtest' "$log" && echo yes || echo no)"
check "cards are numbered by PCI slot, as HiveOS numbers them" yes "$(grep -q '^export CUDA_DEVICE_ORDER=PCI_BUS_ID' "$(dirname "$0")/hiveos/h-run.sh" && echo yes || echo no)"
rm "$args"
mkdir "$TMP/bin"
printf '#!/bin/sh\nexit 0\n' >"$TMP/bin/sleep"
chmod +x "$TMP/bin/sleep"
PATH="$TMP/bin:$PATH" bash "$dir/h-run.sh" >/dev/null 2>&1
check "h-run without a configuration fails" 1 "$?"

stats() { # sources h-stats as the agent does; prints khs, the JSON, and whether a variable of the script leaked
    (khs="" stats=""; . "$dir/h-stats.sh"; echo "$khs"; echo "$stats"; echo "${dir_leak:-}${log_leak:-}${lines:-}${rate:-}${uptime:-}")
}
line() { # <seconds ago> <attempts per s> <attempts> <verified> <refused> <blocks>, in the miner's log format (coloured, as on a rig)
    printf '%s \033[32m INFO\033[0m swanomaly_miner: stats attempts_per_s=%s attempts=%s shares=0 shares_verified=%s shares_refused=%s blocks=%s devices=cpu:11,gpu0:22\n' \
        "$(date -u -d "-$1 seconds" +%Y-%m-%dT%H:%M:%S.000000Z)" "$2" "$3" "$4" "$5" "$6"
}

: >"$log"
check "no statistics yet: 0" 0.000 "$(stats 2>"$TMP/err" | sed -n 1p)"
check "and no error on the agent's console" "" "$(cat "$TMP/err")"
cp /bin/sleep "$dir/swanomaly-miner"
"$dir/swanomaly-miner" 60 &
pid=$!
# the last line reads 0 (a long graphics batch): the rate is the attempts between the first and the last line, 120000 in 20 s
{ line 30 5000 1000 1 0 0; line 10 0 121000 3 1 2; } >"$log"
out="$(stats)"
check "the rate is taken over the recent lines" 6.000 "$(sed -n 1p <<<"$out")"
check "accepted is verified shares plus blocks, refused beside it" yes "$(grep -q '"ar":\[5,1\]' <<<"$out" && echo yes || echo no)"
check "the version is the manifest's" yes "$(grep -q '"ver":"9.9.9"' <<<"$out" && echo yes || echo no)"
check "nothing leaks into the agent's shell" "" "$(sed -n 3p <<<"$out")"
touch -d '-5 minutes' "$log"
check "a silent miner is 0" 0.000 "$(stats | sed -n 1p)"
touch "$log"
kill "$pid" && wait "$pid" 2>/dev/null
pid=""
check "a stopped miner is 0" 0.000 "$(stats | sed -n 1p)"

# the contract with the miner: the message and the order of the fields h-stats.sh looks for
fields="$(grep -B10 '^ *"stats"$' "$ROOT/crates/swanomaly-miner/src/lib.rs" | grep -oE '^ *[a-z_]+' | tr -d ' ' | grep -v tracing | tr '\n' ' ')"
check "the miner still logs these fields" "attempts_per_s attempts shares shares_verified shares_refused shares_turned_away shares_recovered shares_lost blocks devices " "$fields"

echo "$fails failure(s)"
[[ $fails == 0 ]]
