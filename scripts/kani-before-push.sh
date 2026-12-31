#!/usr/bin/env bash
# Prove the Kani harnesses before a push to main, when a file the push changes can reach one.
# CI proves them after the push, and main is red until a failure there is fixed. It takes about
# seven minutes and 20 GB here. A tree already proved is not proved again.
#
#   scripts/kani-before-push.sh [BASE]   the push's base; `origin/main` by default
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
base=${1:-origin/main}
if [[ $(git diff --name-only "$base" HEAD | scripts/kani-relevant.sh) != true ]]; then
  echo "kani: no changed file can reach a harness"
  exit 0
fi
if ! git diff --quiet HEAD; then
  echo "kani: commit first; the proof is of the files on disk, and the mark of HEAD's" >&2
  exit 1
fi
mark="$(git rev-parse --git-common-dir)/kani-proved/$(scripts/kani-relevant.sh --digest)"
if [[ -e $mark ]]; then
  echo "kani: proved already"
  exit 0
fi
log=target/kani-before-push.log
mkdir -p target "$(dirname "$mark")"
if ! python3 -I scripts/kani-shard.py --here 3 >"$log" 2>&1; then
  grep -E '^(Failed Checks|kani-shard|error)|VERIFICATION:- FAILED' "$log" >&2 || true
  echo "kani: a proof failed or did not finish; see $log" >&2
  exit 1
fi
touch "$mark"
echo "kani: every harness proved"
