#!/usr/bin/env bash
# Stops what start.sh started (by the process ids it wrote).
set -euo pipefail
K="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN="${KIT_RUN:-$K/run}"
for name in prop solo node; do
    [ -f "$RUN/$name.pid" ] || continue
    kill "$(cat "$RUN/$name.pid")" 2>/dev/null && echo "stopped $name"
    rm -f "$RUN/$name.pid"
done
