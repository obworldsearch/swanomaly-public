#!/usr/bin/env bash
# Makes the release key that signs the table packages, on the founder's own computer, and prints ONLY its public half.
#   bash tools/make-release-key.sh [key file]        default: $HOME/.swanomaly/release-mainnet/release.key
# The key file is 64 hex characters (32 random bytes), written with mode 600 and never printed. It refuses to overwrite an
# existing file. The public half is the 64-hex string the apps and the genesis need (an internal working paper): it is not a secret.
set -euo pipefail
KEY="${1:-$HOME/.swanomaly/release-mainnet/release.key}"
[ ! -e "$KEY" ] || { echo "FAIL: $KEY already exists, nothing was changed." >&2; exit 1; }
command -v openssl >/dev/null || { echo "FAIL: openssl not found." >&2; exit 1; }
hex2bin() { if command -v xxd >/dev/null 2>&1; then xxd -r -p; else python3 -c 'import sys;sys.stdout.buffer.write(bytes.fromhex(sys.stdin.read().strip()))'; fi; }
mkdir -p "$(dirname "$KEY")"
( umask 077; head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' >"$KEY" )
[ "$(wc -c <"$KEY" | tr -d ' ')" = 64 ] || { rm -f "$KEY"; echo "FAIL: the key file is not 64 hex characters, removed." >&2; exit 1; }
PUB="$(printf '302e020100300506032b657004220420%s' "$(cat "$KEY")" | hex2bin | openssl pkey -inform DER -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')"
[ "${#PUB}" = 64 ] || { rm -f "$KEY"; echo "FAIL: no public key, key file removed." >&2; exit 1; }
echo "Key file created at $KEY (its content is not shown)."
echo "Back it up now (slot C, docs/runbooks/key-recovery.md). Without it nothing new can be signed, and it cannot be recovered."
echo "Public half (safe to share):"
echo "$PUB"
