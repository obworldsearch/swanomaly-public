#!/usr/bin/env bash
# Trying the mobile APK on a real phone, from the computer that builds it (an internal working paper). DEVNET ONLY.
#
#   tools/phone-test.sh start                     the test network, on port 38550 of this computer
#   tools/phone-test.sh fund <dswnm1...> [SWNM]   test coins for the address the app shows (5 if not said)
#   tools/phone-test.sh stop                      removes it; a test network keeps nothing
#
# The port is opened on this computer only (127.0.0.1): a phone on a USB cable reaches it with `adb reverse`. For a phone on the
# same Wi-Fi, SWANOMALY_PHONE_BIND=<address of this computer> opens it to the local network; that is a network change to decide,
# not a default. SWANOMALY_PHONE_BINS is the folder of the three binaries inside the swanomaly-target volume.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
NAME=swn-phone-test
BINS="${SWANOMALY_PHONE_BINS:-/target/phone-test}"
case "${1:-}" in
  start)
    docker run -d --name "$NAME" --memory 2g --cpus 2 -p "${SWANOMALY_PHONE_BIND:-127.0.0.1}:38550:38550" \
      -v "$ROOT:/work:ro" -v swanomaly-target:/target -e SWANOMALY_BIN="$BINS" swanomaly-dev:11 bash /work/tools/phone-test-network.sh >/dev/null
    for _ in $(seq 1 60); do
      docker logs "$NAME" 2>&1 | grep -q "test network ready" && { echo "test network ready on port 38550"; exit 0; }
      sleep 2
    done
    docker logs "$NAME" 2>&1 | tail -10
    exit 1
    ;;
  fund)
    ADDRESS="${2:?the dswnm1... address the app shows under Receive}"
    # The signing code and its two libraries are copied inside the container once; nothing is downloaded.
    docker exec "$NAME" bash -c 'set -e
      if [ ! -d /ext/node_modules ]; then
        mkdir -p /ext && tar -C /work --exclude=node_modules --exclude=target --exclude=.git --exclude=.next -cf - package.json pnpm-workspace.yaml pnpm-lock.yaml packages tools | tar -C /ext -xf -
        cd /ext && pnpm install --offline --frozen-lockfile --trust-lockfile --store-dir /target/pnpm-store --filter "@swanomaly/wallet..." >/dev/null
      fi
      cd /ext && node tools/wallet-devnet-fund.mts "$0" "$1"' "$ADDRESS" "${3:-5}"
    ;;
  stop)
    docker rm -f "$NAME" >/dev/null && echo "test network removed"
    ;;
  *)
    echo "usage: tools/phone-test.sh start | fund <dswnm1... address> [SWNM] | stop" >&2
    exit 2
    ;;
esac
