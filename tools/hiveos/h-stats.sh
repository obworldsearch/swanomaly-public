#!/usr/bin/env bash
# HiveOS custom miner, step 3: sets `khs` and `stats` for the Hive agent.
# The agent SOURCES this file into its own shell: the work is done in a subshell, so that no variable, folder change or exit reaches the agent.
# The miner reports attempts per second (one attempt = one run of the table simulator); Hive shows them as kH/s.
swn_stats="$(
    dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    . "$dir/h-manifest.conf"
    log="${CUSTOM_LOG_BASENAME}.log"
    lines=()
    [[ -f $log ]] && mapfile -t lines < <(sed -E 's/\x1b\[[0-9;]*m//g' "$log" | grep ' stats attempts_per_s=' | tail -n 7)
    first="${lines[0]:-}"; line="${lines[*]: -1}"
    field() { echo "$2" | grep -oE "(^| )$1=[0-9]+" | head -n 1 | cut -d= -f2; }
    rate="$(field attempts_per_s "$line")"; verified="$(field shares_verified "$line")"; refused="$(field shares_refused "$line")"; blocks="$(field blocks "$line")"
    # The logged rate covers one second, and a graphics-card batch can last longer: it then reads 0 while the miner works. The rate shown
    # is the attempts done between the first and the last of the recent lines (about a minute).
    if (( ${#lines[@]} > 1 )); then
        t1="$(date -d "${first%% *}" +%s 2>/dev/null)"; t2="$(date -d "${line%% *}" +%s 2>/dev/null)"
        a1="$(field attempts "$first")"; a2="$(field attempts "$line")"
        if (( ${t2:-0} > ${t1:-0} && ${a2:-0} >= ${a1:-0} )); then rate=$(( (a2 - a1) / (t2 - t1) )); fi
    fi
    uptime=0
    pid="$(pgrep -f "^$dir/swanomaly-miner " | head -n 1)"
    [[ -n $pid ]] && uptime="$(ps -o etimes= -p "$pid" | tr -d ' ')"
    # A miner that is not running, or has logged nothing for 60 s, is reported as 0.
    if [[ -z $pid || ! -f $log ]] || (( $(date +%s) - $(stat -c %Y "$log") > 60 )); then rate=0; fi
    khs="$(awk -v r="${rate:-0}" 'BEGIN { printf "%.3f", r / 1000 }')"
    echo "$khs"
    printf '{"hs":[%s],"hs_units":"khs","algo":"useful-pow","ver":"%s","uptime":%s,"ar":[%s,%s],"temp":[],"fan":[]}\n' \
        "$khs" "$CUSTOM_VERSION" "${uptime:-0}" "$(( ${verified:-0} + ${blocks:-0} ))" "${refused:-0}"
)"
khs="$(sed -n 1p <<<"$swn_stats")"
stats="$(sed -n 2p <<<"$swn_stats")"
unset swn_stats
