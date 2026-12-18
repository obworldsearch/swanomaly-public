#!/usr/bin/env bash
# §20.4: model-checks the TLA+ models of tla/ with TLC on small configurations.
# Runs inside the swanomaly-dev image (TLA_TOOLS points at tla2tools.jar): tools/dev.sh tools/tla-check.sh
set -euo pipefail
cd "$(dirname "$0")/../tla"
# module  configuration  expectation
CHECKS=(
  "ForkChoice ForkChoice pass"
  "ForkChoice ForkChoiceGuardReachable violation"
  "PublicReplay PublicReplay pass"
  "PublicReplay PublicReplayNoRoundCheck violation"
  "PublicReplay PublicReplayNoUniqueCheck violation"
  "PublicReplay PublicReplayNoCapCheck violation"
)
status=0
for check in "${CHECKS[@]}"; do
  read -r module cfg expect <<<"$check"
  log=$(mktemp)
  set +e
  java -XX:+UseParallelGC -Xss16m -cp "$TLA_TOOLS" tlc2.TLC -workers auto -cleanup \
    -metadir "${CARGO_TARGET_DIR:-/tmp}/tlc-states/$cfg" -config "$cfg.cfg" "$module.tla" >"$log" 2>&1
  code=$?
  set -e
  states=$(grep -Eo '[0-9,]+ distinct states found' "$log" | tail -1 || true)
  if [ "$expect" = pass ] && [ $code -eq 0 ]; then
    echo "pass $cfg: ${states:-?}"
  elif [ "$expect" = violation ] && grep -q "is violated" "$log"; then
    echo "pass $cfg: violation found as expected ($(grep -m1 'is violated' "$log"))"
  else
    echo "FAIL $cfg (exit $code)"; tail -40 "$log"; status=1
  fi
  rm -f "$log"
done
exit $status
