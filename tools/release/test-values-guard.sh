# Sourced by the packaging scripts. A test network goes with a test build and a real network with a real one, never mixed:
# sets TEST=1 and checks the SWANOMALY_TEST_* variables against the network directory ("" when none is shipped). Refuses a
# peers.txt with a peer in it: a shipped package depends on no single machine, only on the built-in DNS seeds.
if [ -n "${1:-}" ] && grep -qsvE '^[[:space:]]*(#.*)?\r?$' "$1/peers.txt"; then
    echo "$1/peers.txt has a peer line: a shipped network folder carries none (the built-in DNS seeds are used)" >&2
    exit 1
fi
TEST=""
[ -n "${1:-}" ] && [ -f "$1/TEST-NETWORK" ] && TEST=1
if [ -n "$TEST" ]; then
    [ -n "${SWANOMALY_TEST_RELEASE_KEY:-}" ] || { echo "a test network needs a test build: export the variables of its build.env" >&2; exit 1; }
elif [ -n "${SWANOMALY_TEST_RELEASE_KEY:-}${SWANOMALY_TEST_MAINNET_NODE:-}${SWANOMALY_TEST_MAINNET_NODES:-}${SWANOMALY_TEST_MAINNET_API:-}${SWANOMALY_TEST_MAINNET_PACKAGES:-}" ]; then
    echo "SWANOMALY_TEST_* is set but the network is not a test one: refusing to build a real download with test values" >&2
    exit 1
fi
