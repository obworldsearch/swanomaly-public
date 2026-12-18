#!/usr/bin/env bash
# Founder addendum 2026-11-25 §0.2: verify the latest git bundle in ../swanomaly-backups/ and write
# an encrypted copy (GnuPG, symmetric AES-256, passphrase typed by the founder at the prompt, never
# stored) to a drive the founder plugs in. Run on the host, not in the dev image, so the USB drive
# is visible:   just backup-export E:/   (or tools/backup-export.sh E:/)
# Records the date of the last off-machine copy in ../swanomaly-backups/last-offsite.txt, which the
# weekly report reads to remind the founder when it is older than 7 days.
set -euo pipefail

DEST="${1:?usage: backup-export.sh <destination directory, e.g. E:/>}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKUPS="$ROOT/../swanomaly-backups"

[ -d "$DEST" ] || { echo "destination $DEST does not exist (is the drive plugged in?)" >&2; exit 1; }
command -v gpg >/dev/null || { echo "gpg not found (Git for Windows ships it)" >&2; exit 1; }

LATEST="$(ls -1t "$BACKUPS"/swanomaly-*.bundle 2>/dev/null | head -1 || true)"
[ -n "$LATEST" ] || { echo "no bundle in $BACKUPS: run the end-of-session bundle first" >&2; exit 1; }

echo "verifying $(basename "$LATEST") ..."
git -C "$ROOT" bundle verify "$LATEST" >/dev/null
echo "bundle is okay"

OUT="$DEST/$(basename "$LATEST").gpg"
[ -e "$OUT" ] && { echo "$OUT already exists: refusing to overwrite" >&2; exit 1; }

echo "gpg will now ask for a passphrase twice (it is not shown and never stored)."
gpg --symmetric --cipher-algo AES256 --s2k-digest-algo SHA512 --s2k-count 65011712 \
    --output "$OUT" "$LATEST"

# Check the copy decrypts and matches the bundle byte for byte before declaring success.
echo "checking the encrypted copy (enter the passphrase once more) ..."
if gpg --decrypt --quiet "$OUT" | cmp -s - "$LATEST"; then
  date -u +%Y-%m-%dT%H:%M:%SZ > "$BACKUPS/last-offsite.txt"
  echo "encrypted copy written and verified: $OUT"
  echo "to restore later:  gpg --decrypt --output swanomaly.bundle $(basename "$OUT") && git clone swanomaly.bundle swanomaly"
else
  echo "the encrypted copy does not match the bundle: do not rely on it" >&2
  exit 1
fi
