#!/usr/bin/env bash
# Run every `// expect` line of every sample root in samples.txt (as scripts/verify-samples.sh
# reads them, a root with no line for `check` or `verify` running it once without flags) twice,
# with the symbolic engine off (RDRA_ISH_SYMBOLIC=0) and on (the default), and compare the two
# runs' stdout, stderr and exit status byte for byte. The symbolic engine decides a cone only when its output is explicit BFS's
# (docs/design/symbolic-engine.md), but for the counterexample of a violated rule or assert or a
# deadlock it traces itself (stage 4, owner decision 4): such a pair may differ in the trace and
# the state it names, and a reader checks by hand that only those lines differ.
# Usage: scripts/symbolic-diff.sh [--corpus] <rdra-ish binary> [root ...]
# --corpus runs each case of crates/rdra-ish-cli/tests/engine_corpus instead, at its `// flags:`
# line, as `verify --prove` and, unless the flags name --instance-count, at 1 and 3 instances,
# as engine_corpus runs them.
# Lines that ask for --with-tlc are skipped: TLC's output varies between runs. Both runs set
# RDRA_ISH_SYMBOLIC_STATS. The engine-on run's `symbolic:` and `symbolic-partition:` lines go to
# <work>/<n>.stats, out of the comparison, and the script prints how many cones the engine decided and why the others
# fell back. An engine-off run that prints such a line counts as a difference: the opt-out
# did not leave every cone to explicit BFS.
set -uo pipefail

corpus=false
if [[ "${1:-}" == --corpus ]]; then
  corpus=true
  shift
fi
bin="${1:?usage: scripts/symbolic-diff.sh [--corpus] <rdra-ish binary> [root ...]}"
shift
[[ "$bin" == /* ]] || bin="$PWD/$bin"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root" || exit 2

roots=("$@")
if [[ ${#roots[@]} -eq 0 ]] && $corpus; then
  while IFS= read -r r; do
    [[ -z "$r" || "$r" == \#* ]] && continue
    roots+=("crates/rdra-ish-cli/tests/engine_corpus/$r.rdra")
  done <crates/rdra-ish-cli/tests/engine_corpus/CASES
elif [[ ${#roots[@]} -eq 0 ]]; then
  while IFS= read -r r; do
    [[ -z "$r" || "$r" == \#* ]] && continue
    roots+=("$r")
  done <samples.txt
fi

work="$(mktemp -d)"
echo "symbolic-diff: outputs in $work"
run_path="$(tr ':' '\n' <<<"$PATH" | while IFS= read -r d; do
  [[ -n "$d" && ! -e "$d/tlc" && ! -e "$d/tlc2" ]] && printf '%s\n' "$d"
done | paste -sd: -)"

header_re='^// expect (check|verify|refines)( [^:]*)?: (.*)$'
runs=0
mismatches=0
for root in "${roots[@]}"; do
  lines=()
  if $corpus; then
    flags="$(sed -nE 's|^// flags: (.*)$|\1|p' "$root" | head -n 1)"
    lines=("verify|--prove $flags")
    if [[ " $flags " != *" --instance-count "* ]]; then
      lines+=("verify|--no-prove $flags --instance-count 1" "verify|--no-prove $flags --instance-count 3")
    fi
  else
    "$bin" files "$root" >"$work/files" || exit 2
    first="$(head -n 1 "$work/files")"
    while IFS= read -r line; do
      [[ "$line" =~ $header_re ]] || continue
      lines+=("${BASH_REMATCH[1]}|${BASH_REMATCH[2]# }")
    done < <(grep '^// expect' "$first")
    for cmd in check verify; do
      found=false
      for l in ${lines[@]+"${lines[@]}"}; do
        [[ "${l%%|*}" == "$cmd" ]] && found=true
      done
      $found || lines+=("$cmd|")
    done
  fi
  for l in "${lines[@]}"; do
    cmd="${l%%|*}"
    flags="${l#*|}"
    if [[ " $flags " == *" --with-tlc "* ]]; then
      printf '%-8s %-56s %s\n' skip "$root" "$cmd $flags"
      continue
    fi
    runs=$((runs + 1))
    n="$runs"
    # shellcheck disable=SC2086 # the flags are words
    PATH="$run_path" RDRA_ISH_SYMBOLIC=0 RDRA_ISH_SYMBOLIC_STATS=1 \
      "$bin" "$cmd" $flags "$root" >"$work/$n.off.out" 2>"$work/$n.off.err"
    off=$?
    # shellcheck disable=SC2086
    PATH="$run_path" RDRA_ISH_SYMBOLIC_STATS=1 env -u RDRA_ISH_SYMBOLIC \
      "$bin" "$cmd" $flags "$root" >"$work/$n.on.out" 2>"$work/$n.on.raw"
    on=$?
    grep -E '^symbolic(-partition)?: ' "$work/$n.on.raw" >"$work/$n.stats"
    grep -Ev '^symbolic(-partition)?: ' "$work/$n.on.raw" >"$work/$n.on.err"
    if [[ $off -eq $on ]] && ! grep -Eq '^symbolic(-partition)?: ' "$work/$n.off.err" && cmp -s "$work/$n.off.out" "$work/$n.on.out" &&
      cmp -s "$work/$n.off.err" "$work/$n.on.err"; then
      verdict=same
    else
      verdict=DIFFER
      mismatches=$((mismatches + 1))
    fi
    decided="$(grep -c '^symbolic: decided' "$work/$n.stats")"
    reasons="$(sed -nE 's/^symbolic: fallback=([a-z_]+).*/\1/p' "$work/$n.stats" | sort | uniq -c |
      awk '{printf "%s%s=%s", sep, $2, $1; sep=","}')"
    printf '%-8s %-56s %-40s decided=%s %s\n' "$verdict" "$root" "$cmd $flags" \
      "$decided" "${reasons:-}"
  done
done
echo "symbolic-diff: $runs runs, $mismatches differ"
[[ $mismatches -eq 0 ]]
