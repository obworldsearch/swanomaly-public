#!/usr/bin/env bash
# Checks the files the Tauri bundler downloaded for the Windows installer against pinned SHA-256 values (review 2026-12-19: they were used with no
# pin of ours). Every file in the cache must be listed here; a file that is not, or whose hash differs, stops the build.
#
#   tools/check-tauri-cache.sh <cache-dir>      (a missing or empty directory is fine: nothing was downloaded yet)
#
# The pin below is the file as the bundler fetched it on 2026-12-11 from github.com/tauri-apps/binary-releases over TLS and as it has stayed in the
# build cache since: it pins what we have been using, it is not a value taken from the publisher. A new bundler version that needs another
# plugin or another build of this one stops the build until someone looks at it and updates this list.
set -euo pipefail
DIR="${1:?usage: tools/check-tauri-cache.sh <cache-dir>}"
[ -d "$DIR" ] || exit 0
declare -A PIN=(
  ["NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll"]="5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709"
)
bad=0
while IFS= read -r -d '' f; do
  rel="${f#"$DIR"/}"
  want="${PIN[$rel]:-}"
  if [ -z "$want" ]; then
    echo "check-tauri-cache: $rel is not pinned: look at it, then add its SHA-256 to tools/check-tauri-cache.sh" >&2; bad=1; continue
  fi
  have="$(sha256sum "$f" | awk '{print $1}')"
  if [ "$have" != "$want" ]; then
    echo "check-tauri-cache: $rel has SHA-256 $have, pinned $want" >&2; bad=1
  fi
done < <(find "$DIR" -type f -print0)
[ "$bad" = 0 ] || exit 1
