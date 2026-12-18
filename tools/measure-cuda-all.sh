#!/usr/bin/env bash
# GPU bit-exactness on all golden vectors and warm throughput of each launch table on this machine's GPU (one table at a time; the GPU should be otherwise idle).
#   tools/measure-cuda-all.sh [name ...]     default: all eleven
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# name ns aux label count tile extra
run() { EXTRA="${7:-}" tools/test-cuda-table.sh "$1" "$2" "$3" "$4" "$5" "$6" 2>&1 | grep -E "GPU:|error|failed" || true; }
want=" ${*:-fin01 phy12 mth02 geo08 swx01 oce01 atm04 spa02 ene01 cyb01 atm03} "
[[ "$want" == *" fin01 "* ]] && run fin01 fin01 nullptr FIN-01 1000 640
[[ "$want" == *" phy12 "* ]] && run phy12 phy12 "swanomaly/v2/phy-12/counts" PHY-12 1000 32
[[ "$want" == *" mth02 "* ]] && run mth02 mth02 "swanomaly/mth-02/v1/state" MTH-02 1000 16
[[ "$want" == *" geo08 "* ]] && run geo08 geo08 nullptr GEO-08 1000 64 "-DTABLE_SCRATCH=65536 -DTABLE_MAXTHREADS=16384"
[[ "$want" == *" swx01 "* ]] && run swx01 swx01 nullptr SWX-01 1000 16
[[ "$want" == *" oce01 "* ]] && run oce01 oce01 nullptr OCE-01 200 80
[[ "$want" == *" atm04 "* ]] && run atm04 atm04 nullptr ATM-04 1000 16
[[ "$want" == *" spa02 "* ]] && run spa02 spa02 nullptr SPA-02 200 160
[[ "$want" == *" ene01 "* ]] && run ene01 ene01 nullptr ENE-01 1000 640
[[ "$want" == *" cyb01 "* ]] && run cyb01 cyb01 "swanomaly/v1/cyb-01/state" CYB-01 200 80 "-DTABLE_SCRATCH=1048576 -DTABLE_MAXTHREADS=1024"
[[ "$want" == *" atm03 "* ]] && run atm03 atm03 nullptr ATM-03 1000 1 "-DTABLE_SCRATCH=3145728 -DTABLE_MAXTHREADS=512"
exit 0
