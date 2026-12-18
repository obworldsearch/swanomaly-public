#!/usr/bin/env bash
# HiveOS custom miner, step 3: reads the miner log and sets `khs` and `stats` for the Hive agent.
# The miner reports attempts per second (one attempt = one run of the table simulator); Hive shows them as kH/s.
cd "$(dirname "$0")" || exit 1
. ./h-manifest.conf
log="${CUSTOM_LOG_BASENAME}.log"
line=""
[[ -f $log ]] && line="$(sed -E 's/\x1b\[[0-9;]*m//g' "$log" | grep 'stats attempts_per_s=' | tail -n 1)"
field() { echo "$line" | grep -oE "$1=[0-9]+" | head -n 1 | cut -d= -f2; }
rate="$(field attempts_per_s)"; rate="${rate:-0}"
verified="$(field shares_verified)"; verified="${verified:-0}"
blocks="$(field blocks)"; blocks="${blocks:-0}"
# A miner that stopped logging for 60 s is reported as 0.
if [[ -f $log && $(( $(date +%s) - $(stat -c %Y "$log") )) -gt 60 ]]; then rate=0; fi
khs="$(awk -v r="$rate" 'BEGIN { printf "%.3f", r / 1000 }')"
uptime=0
pid="$(pgrep -f "$(pwd)/swanomaly-miner" | head -n 1)"
[[ -n $pid ]] && uptime="$(ps -o etimes= -p "$pid" | tr -d ' ')"
stats="$(printf '{"hs":[%s],"hs_units":"khs","algo":"useful-pow","ver":"%s","uptime":%s,"ar":[%s,0],"temp":[],"fan":[]}' \
    "$khs" "$CUSTOM_VERSION" "${uptime:-0}" "$(( verified + blocks ))")"
export khs stats
