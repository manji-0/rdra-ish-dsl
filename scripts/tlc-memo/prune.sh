#!/usr/bin/env bash
# Drop the entries of a TLC memo (RDRA_TLC_MEMO) that no run since the last prune asked for,
# and print how many stay. In CI, write `changed` to the step's outputs: whether over 5% of the
# entries were added or dropped. Two runs of one commit differ in about 1%, and
# each save takes up to 400 MB of the 10 GB the repository's caches share.
#
#   scripts/tlc-memo/prune.sh STORE
set -euo pipefail

store="${1:?usage: scripts/tlc-memo/prune.sh STORE}"
if [[ ! -d "$store/used" ]]; then
  echo "tlc-memo: no run used $store" >&2
  exit 1
fi
dropped=0
for entry in "$store"/*/; do
  name="$(basename "$entry")"
  [[ "$name" == used || ! -e "$entry" ]] && continue
  if [[ ! -e "$store/used/$name" ]]; then
    rm -rf "${store:?}/$name"
    dropped=$((dropped + 1))
  fi
done
new="$(find "$store/used" -type f -size +0 | wc -l | tr -d ' ')"
kept="$(find "$store/used" -type f | wc -l | tr -d ' ')"
rm -rf "${store:?}/used"
changed=false
if (((new + dropped) * 20 > kept)); then changed=true; fi
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then echo "changed=$changed" >>"$GITHUB_OUTPUT"; fi
echo "tlc-memo: kept $kept entries, $new of them new, dropped $dropped, $(du -sh "$store" | cut -f1)"
