# Inside swanomaly-dev:11, the binaries already built (/tmp/target), the files on /data/<name>/<table>.rds (read-write).
set -euo pipefail
B=/tmp/target/release/examples
for f in /data/*/*.rds; do
  d=$(dirname "$f"); n=$(basename "$d")
  echo "harness $n $(date +%H:%M:%S)"
  REAL_PROTOCOL_FILE="$f" REAL_PROTOCOL_NAME="$n" REAL_PROTOCOL_PREDS="$d/preds.bin" $B/real_protocol - "$d/harness.md" > /dev/null
  $B/real_paired "$d/preds.bin" > "$d/paired.md"
  grep -o "Verdict of.*" "$d/harness.md" || true
done
$B/real_data_hash /data/T
for n in F0 V2; do if [ -d /data/$n ]; then $B/real_data_hash /data/$n; fi; done
