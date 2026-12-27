#!/usr/bin/env bash
# Rebuilds the pool validation kit from a committed version and tests it as an operator gets it: from the archive alone, in a
# container with no network. Run on the build machine (needs git, docker, the dev image). Publishes and sends nothing.
#
#   tools/pool-kit/regenerate.sh <git ref> <out dir> <real data dir> <training-only data file> [<linux cuda engines dir>]
#
# <git ref> is the frozen version. Give absolute paths. KIT_COMMIT names the version in the kit (default: the commit of the ref).
# KIT_SMOKE_ONLY=1 stops after the short test. KIT_REFERENCE_ONLY=1 builds nothing and runs the long reference run (720 blocks)
# on the archive already in <out dir>/kit, at low priority. KIT_TARGET_DIR and KIT_STAGE_TABLES: see build-kit.sh.
set -euo pipefail
export MSYS_NO_PATHCONV=1

REF="${1:?git ref of the version}"
OUT="${2:?out dir}"
DATA="${3:?real data dir}"
TESS="${4:?data file of the training-only table}"
CUDA="${5:-}"
ROOT="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
# SHA is what is built; COMMIT is only the name it takes in the kit.
SHA="$(git -C "$ROOT" rev-parse "$REF^{commit}")"
COMMIT="${KIT_COMMIT:-${SHA:0:12}}"
ARCHIVE="swanomaly-pool-kit-$COMMIT.tar.gz"

if [ "${KIT_REFERENCE_ONLY:-0}" != 1 ]; then
mkdir -p "$OUT"
rm -rf "$OUT/src" "$OUT/kit"
git clone -q --no-hardlinks "$ROOT" "$OUT/src"
git -C "$OUT/src" checkout -q "$SHA"
[ -f "$OUT/src/tools/pool-kit/build-kit.sh" ] || { echo "FAIL: $REF has no tools/pool-kit: merge it into the version first" >&2; exit 1; }
mkdir -p "$OUT/kit" "$OUT/tess"
cp "$TESS" "$OUT/tess/"

cuda_mount=() cuda_arg=()
if [ -n "$CUDA" ]; then cuda_mount=(-v "$CUDA:/cuda:ro") cuda_arg=(/cuda); fi
stage_mount=()
if [ -n "${KIT_STAGE_TABLES:-}" ]; then stage_mount=(-v "$KIT_STAGE_TABLES:/stage-tables:ro" -e KIT_STAGE_TABLES=/stage-tables); fi
timeout 3600 docker run --rm --name pool-kit-build --memory=6g -e CARGO_BUILD_JOBS=8 -e KIT_COMMIT="$COMMIT" \
    -v "$OUT/src:/work" -v "$DATA:/data:ro" -v "$OUT/tess:/tess:ro" -v "$OUT/kit:/out" \
    -e KIT_TARGET_DIR="${KIT_TARGET_DIR:-/target/pool-kit}" "${stage_mount[@]}" "${cuda_mount[@]}" -v swanomaly-cargo-registry:/usr/local/cargo/registry -v swanomaly-cargo-git:/usr/local/cargo/git \
    -v swanomaly-target:/target -w /work swanomaly-dev:11 \
    tools/pool-kit/build-kit.sh /data "/tess/$(basename "$TESS")" /out "${cuda_arg[@]}"
fi

test_kit() { # image script seconds [docker options...]
    timeout "$3" docker run --rm --name pool-kit-test --memory=6g "${@:4}" --network none -v "$OUT/kit/$ARCHIVE:/kit.tar.gz:ro" "$1" bash -c "
        set -euo pipefail
        mkdir /op && cd /op && tar xzf /kit.tar.gz && cd swanomaly-pool-kit-*
        sha256sum -c --quiet SHA256SUMS
        $2"
}
if [ "${KIT_REFERENCE_ONLY:-0}" != 1 ]; then
# The smallest system the README names: start, the conformance check on both reference pools, a miner that finds blocks.
test_kit debian:trixie-slim '
    if ./bin/swanomaly-node devnet --help >/dev/null 2>&1; then echo "FAIL: devnet node"; exit 1; fi
    ./start.sh --pools
    echo "chain id $(./chain.sh chain-id)"
    [ "$(./chain.sh chain-id)" = 1000001 ]
    ./check.sh http://127.0.0.1:19560
    ./check.sh http://127.0.0.1:19561
    w=$(./address.sh smoke)
    ./mine.sh http://127.0.0.1:19560 "$(grep -oE "swnm1[0-9a-z]+" run/keys/prop.txt | head -1)" "$w" --threads 2 >miner.log 2>&1 &
    for _ in $(seq 1 90); do [ "$(./chain.sh height)" -ge 3 ] && break; sleep 2; done
    echo "height $(./chain.sh height)"; tail -5 miner.log
    [ "$(./chain.sh height)" -ge 3 ]
    ./stop.sh
    echo KIT-SMOKE-PASS' 900
fi
if [ "${KIT_SMOKE_ONLY:-0}" != 1 ]; then
    # Long and not urgent: a share of the processors only, and after everything else on the machine.
    test_kit debian:trixie-slim './reference-run.sh 2 || { tail -n 25 run-reference/*.log; exit 1; }' 16000 \
        --cpus "${KIT_REF_CPUS:-6}" --cpu-shares 128
fi
echo "KIT-READY $OUT/kit/$ARCHIVE"
