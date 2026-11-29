#!/usr/bin/env bash
# Hold the Rust builder to the Lean deep embedding (proofs/lean/RdraIsh/Deep/): for every
# corpus case and formal-verification sample in the semantic reference's subset, at the
# bounds the corpus comparison uses, and for random models of the reference harness, the
# builder's whole run must be the transition system `Model.inits` and `Model.succ` give the
# model, with the violated rules `Model.ruleHolds` finds (docs/design/lean-deep-embedding.md,
# "Comparing with the Rust builder").
#
#   scripts/check-lean-deep.sh [--profile PROFILE]
#
# PROFILE is the cargo profile the dump's test binary is built with (default: `test`).
# scripts/check-lean-certificates.sh runs this script after its own checks.
#
# 1. The ignored Rust test `dump_deep_models` (lifecycle/tests/reference/deep.rs) writes one
#    line per model and bound: the model as a `Deep.Model` (semref/interp/deep.rs), and the
#    builder's run decoded to deep states: initial states, states, labelled edges, violated
#    rules.
# 2. `lake build deep-check` builds the checker (DeepCheckMain.lean), which must agree on
#    every line.
# 3. Faults planted in copies of the dump, one per part of the comparison, must each be
#    reported, with the part named.
#
# Needs `lake` on PATH, as scripts/check-lean-proofs.sh does.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dump="$work/deep.jsonl"
profile=test
if [[ "${1:-}" == --profile ]]; then
  profile="$2"
fi

cd "$root"
RDRA_LEAN_DEEP="$dump" cargo test -q --profile "$profile" -p rdra-ish-core --lib \
  lifecycle::tests::reference::deep::dump_deep_models -- --ignored --exact --nocapture

cd "$root/proofs/lean"
# The linker's warnings about libgmp's macOS version say nothing about the build, so the
# log is shown without them.
if ! lake build deep-check >"$work/lake.log" 2>&1; then
  grep -v 'ld64.lld: warning' "$work/lake.log" >&2
  echo "check-lean-deep: lake build failed" >&2
  exit 1
fi
check=./.lake/build/bin/deep-check
echo "dump: $(wc -l <"$dump" | tr -d ' ') models, $(wc -c <"$dump" | tr -d ' ') bytes"
"$check" "$dump"

# Each plant changes the first line where its change applies, as a builder fault would, and
# writes the part of the comparison `deep-check` must report for it.
python3 -I - "$dump" "$work" <<'PY'
import json
import sys

dump, work = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(dump)]


def rows(s):
    for rs in s:
        yield from rs


def plant_initial(l):
    """An initial state dropped."""
    if len(l["initial"]) > 1:
        l["initial"].pop()
        return "initial states"


def plant_state(l):
    """A value of a reachable state that no initial state holds changed, as a builder whose
    step writes a wrong value would reach it."""
    for s in l["states"]:
        if s in l["initial"]:
            continue
        for r in rows(s):
            for k, v in enumerate(r["vals"]):
                if isinstance(v, dict) and "int" in v:
                    v["int"]["n"] += 100
                    return "a state Model.succ reaches"


def plant_edge(l):
    """An edge relabelled with another use case."""
    names = sorted({a for _, (a, _) in l["edges"]})
    if len(names) > 1:
        e = l["edges"][0]
        e[1][0] = next(n for n in names if n != e[1][0])
        return "edges"


def plant_violated(l):
    """A violated rule left out."""
    if l["violated"]:
        l["violated"].pop()
        return "violated"


plants = [plant_initial, plant_state, plant_edge, plant_violated]
for n, plant in enumerate(plants):
    planted = [json.loads(json.dumps(l)) for l in lines]
    part = next((p for p in map(plant, planted) if p is not None), None)
    if part is None:
        sys.exit(f"check-lean-deep: no line to plant {plant.__name__} in")
    with open(f"{work}/planted-{n}.jsonl", "w") as f:
        f.writelines(json.dumps(l) + "\n" for l in planted)
    with open(f"{work}/planted-{n}.part", "w") as f:
        f.write(f"{plant.__name__}\t{part}\n")
PY
for planted in "$work"/planted-*.jsonl; do
  IFS=$'\t' read -r name part <"${planted%.jsonl}.part"
  if out=$("$check" "$planted" 2>&1); then
    echo "check-lean-deep: a planted fault ($name) was accepted" >&2
    exit 1
  fi
  differs=$(grep '^differs: ' <<<"$out" || true)
  if [[ $(wc -l <<<"$differs") != 1 || "$differs" != *"[$part"* ]]; then
    echo "check-lean-deep: the planted fault ($name, $part) was not the one difference:" >&2
    echo "$out" >&2
    exit 1
  fi
  echo "planted ($name): ${differs:0:160}"
done
echo "check-lean-deep: every model agrees, every planted fault reported"
