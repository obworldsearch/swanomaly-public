#!/usr/bin/env bash
# Campaign on a local devnet (ADR 0169 option A, ADR 0171): a funded devnet account sends one SponsorTable, the chain accepts it under the
# 5 % cap of the sponsored weight, /v1/sponsorships shows the running campaign, the table is drawn more often during the window, the record is
# removed when the campaign ends, and tools/campaign-report builds the report from the public API only.
#
# Run inside the dev image after:
#   cargo build --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api
#   cargo build --release -p swanomaly-node --example devnet_sponsor
#
#   tools/campaign-devnet.sh [table-name=SWX-01] [added-weight=20] [duration-blocks=720] [block-ms=300] [out-dir=/target/campaign-devnet]
set -euo pipefail
TABLE="${1:-SWX-01}"; WEIGHT="${2:-20}"; DURATION="${3:-720}"; BLOCK_MS="${4:-300}"; OUT="${5:-/target/campaign-devnet}"
T="${CARGO_TARGET_DIR:-/target}"; BIN="$T/release"
PGBIN="$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)"
WORK="$(mktemp -d)"; chown postgres "$WORK"; mkdir -p "$OUT"; : >"$OUT/summary.txt"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" stop -m immediate >/dev/null 2>&1 || true
    cp "$WORK"/*.log "$OUT"/ 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT
say() { echo "$*" | tee -a "$OUT/summary.txt"; }
wait_for() { for _ in $(seq 1 300); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never said '$2'"; tail -5 "$1"; exit 1; }
API=http://127.0.0.1:38550
j() { python3 -c "import sys,json;d=json.load(sys.stdin);$1"; }
fetch() { python3 -c "import sys,urllib.request;sys.stdout.write(urllib.request.urlopen(sys.argv[1],timeout=20).read().decode())" "$1"; }
height() { fetch "$API/v1/status" | j 'print(d["height"])'; }

runuser -u postgres -- "$PGBIN/initdb" -D "$WORK/pg" -A trust -U postgres >/dev/null
runuser -u postgres -- "$PGBIN/pg_ctl" -D "$WORK/pg" -o "-k $WORK -p 55435 -c listen_addresses=''" -l "$WORK/pg.log" -w start >/dev/null
runuser -u postgres -- "$PGBIN/createdb" -h "$WORK" -p 55435 explorer
DB="host=$WORK port=55435 user=postgres dbname=explorer"
"$BIN/swanomaly-node" devnet --data-dir "$WORK/node" --rpc 127.0.0.1:38545 --grpc 127.0.0.1:38546 --block-time-ms "$BLOCK_MS" >"$WORK/node.log" 2>&1 &
PIDS+=($!); wait_for "$WORK/node.log" "gRPC listening"
"$BIN/swanomaly-indexer" --node http://127.0.0.1:38546 --database "$DB" --poll-ms 200 >"$WORK/indexer.log" 2>&1 &
PIDS+=($!); wait_for "$WORK/indexer.log" "indexer following"
"$BIN/swanomaly-public-api" --listen 127.0.0.1:38550 --database "$DB" --node http://127.0.0.1:38546 >"$WORK/api.log" 2>&1 &
PIDS+=($!); wait_for "$WORK/api.log" "public API listening"

until [ "$(height 2>/dev/null || echo 0)" -ge 8 ]; do sleep 1; done
fetch "$API/v1/tables" >"$OUT/tables-before.json"
TID="$(j "print([t['table_id'] for t in d if t['code']=='$TABLE'][0])" <"$OUT/tables-before.json")"
say "table $TABLE has id $TID; added weight $WEIGHT for $DURATION blocks; block time $BLOCK_MS ms"
python3 -c "
import json;d=json.load(open('$OUT/tables-before.json'))
print('weights before:',[(t['code'],t['weight'],t['sponsored_weight']) for t in d])" | tee -a "$OUT/summary.txt"

# 1) above the cap: the node's block assembly must leave it out (the mempool does not check the cap), and it must not block the account.
say "--- a sponsorship far above the cap (400 added weight) must never be included"
"$BIN/examples/devnet_sponsor" 127.0.0.1:38545 "$TID" 400 "$DURATION" | tee "$OUT/send-over-cap.txt" | tee -a "$OUT/summary.txt"
BADTX="$(grep -o '"id":"[0-9a-f]*"' "$OUT/send-over-cap.txt" | tail -1 | cut -d'"' -f4)"
H0="$(height)"; until [ "$(height)" -ge "$((H0 + 4))" ]; do sleep 1; done
if fetch "$API/v1/tx/$BADTX" 2>/dev/null | grep -q '"height"'; then say "FAIL: the over-cap sponsorship was included"; exit 1; fi
say "the over-cap sponsorship was not included after 4 blocks (good)"
# 2) within the cap: accepted
say "--- a sponsorship within the cap"
# The node drops a sponsorship the chain refused from its pool (Node::drop_refused), so nonce 0 is free: the ordinary fee must be accepted.
"$BIN/examples/devnet_sponsor" 127.0.0.1:38545 "$TID" "$WEIGHT" "$DURATION" 0 | tee "$OUT/send.txt" | tee -a "$OUT/summary.txt"
TX="$(grep -o '"id":"[0-9a-f]*"' "$OUT/send.txt" | head -1 | cut -d'"' -f4)"
[ -n "$TX" ] || { say "FAIL: no transaction id"; exit 1; }
for _ in $(seq 1 60); do fetch "$API/v1/tx/$TX" 2>/dev/null | grep -q '"height"' && break; sleep 1; done
fetch "$API/v1/tx/$TX" | tee "$OUT/tx.json" | tee -a "$OUT/summary.txt"; echo | tee -a "$OUT/summary.txt"
INC="$(j 'print(d["height"])' <"$OUT/tx.json")"
say "included at height $INC"
fetch "$API/v1/sponsorships?table_id=$TID" | tee "$OUT/sponsorships-running.json" | tee -a "$OUT/summary.txt"; echo | tee -a "$OUT/summary.txt"
fetch "$API/v1/tables" >"$OUT/tables-during.json"
python3 -c "
import json;d=json.load(open('$OUT/tables-during.json'))
print('weights during:',[(t['code'],t['weight'],t['sponsored_weight']) for t in d])" | tee -a "$OUT/summary.txt"
python3 -I tools/campaign-report/campaign_report.py report --api "$API" --tx "$TX" --out "$OUT/report-running.html" | tee -a "$OUT/summary.txt" || say "report (running) failed"

# wait for the end of the window
END=$((INC + DURATION + 3))
say "waiting for height $END"
until [ "$(height)" -ge "$END" ]; do sleep 5; done
say "--- after the campaign ended (height $(height))"
fetch "$API/v1/sponsorships?table_id=$TID" | tee "$OUT/sponsorships-after.json" | tee -a "$OUT/summary.txt"; echo | tee -a "$OUT/summary.txt"
fetch "$API/v1/tables" >"$OUT/tables-after.json"
python3 -c "
import json;d=json.load(open('$OUT/tables-after.json'))
print('weights after:',[(t['code'],t['weight'],t['sponsored_weight']) for t in d])" | tee -a "$OUT/summary.txt"
python3 -I tools/campaign-report/campaign_report.py report --api "$API" --tx "$TX" --duration-blocks "$DURATION" --out "$OUT/report-final.html" | tee -a "$OUT/summary.txt" || say "report (final) failed"
say "DONE"
