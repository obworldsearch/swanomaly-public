#!/usr/bin/env bash
# Reads the chain of your test node (JSON-RPC, no other tool needed).
#
#   ./chain.sh height
#   ./chain.sh chain-id               1000001 for this kit (the mainnet is 1)
#   ./chain.sh account <address>      balance, spendable balance and nonce, in cygnets (100,000,000 cygnets = 1 SWNM)
#   ./chain.sh block <height>         the header of a block
set -euo pipefail
RPC="${KIT_RPC:-127.0.0.1:19545}"
call() {
    local body="{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}"
    exec 3<>"/dev/tcp/${RPC%:*}/${RPC##*:}"
    printf 'POST / HTTP/1.1\r\nHost: %s\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s' "$RPC" "${#body}" "$body" >&3
    sed '1,/^\r$/d' <&3
    exec 3>&-
    echo
}
case "${1:-}" in
    height) call get_network_info '{}' | grep -o '"height":[0-9]*' | cut -d: -f2 ;;
    chain-id) call get_network_info '{}' | grep -o '"chain_id":[0-9]*' | cut -d: -f2 ;;
    account) call get_account "{\"address\":\"${2:?address}\"}" ;;
    block) call get_header "{\"height\":${2:?height}}" ;;
    *) sed -n '2,7p' "${BASH_SOURCE[0]}"; exit 2 ;;
esac
