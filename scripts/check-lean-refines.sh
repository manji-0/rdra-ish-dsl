#!/usr/bin/env bash
# Hold `rdra-ish refines` (crates/rdra-ish-core/src/lifecycle/refines.rs) to the Lean checker of
# proofs/lean/RdraIsh/Deep/Refines.lean, whose soundness theorem `Refines.check_sound` makes a
# pair it accepts a refinement between the two models' deep transition systems
# (docs/theory/refinement.md, "The implementation").
#
#   scripts/check-lean-refines.sh [--profile PROFILE]
#
# PROFILE is the cargo profile the dump's test binary is built with (default: `test`).
# scripts/check-lean-certificates.sh runs this script after scripts/check-lean-deep.sh.
#
# 1. The ignored Rust test `dump_refinement_pairs` (lifecycle/tests/reference/refines.rs)
#    writes one line per model pair and bound: the hand-written pairs of
#    crates/rdra-ish-cli/tests/fixtures/refines and the sample, and pairs drawn from the random
#    models of the reference harness with faults planted in some, each with the Rust verdict,
#    whether (R-init) held, and the use cases with a failing step; and the transfer: the checks
#    of the high-level model its own search finds holding and broken, and those `refines`
#    reports as holding of the low-level model (`Pair::transfer`).
# 2. `lake build refines-check` builds the checker (RefinesCheckMain.lean), which explores
#    each low-level model by `Model.succ` and must decide the same three on every line. It
#    explores each high-level model too, decides its checks there, and holds the transfer to
#    them (`Refines.check_rule`, `Refines.check_after`); it also reads each transferred check
#    directly on the low-level model's explored states.
#    With a variant (the fixtures' `.variant(...)`, and `A.rf == r0` on the drawn pairs, or
#    `A.rf == r1`, which `RfStep` raises, in some), each line also carries the side conditions of
#    the liveness transfer, which Lean recomputes (`Refines.variantOk`, `Refines.imageMovesOk`,
#    `Refines.deadlockOk`), and the liveness properties transferred, which must be exactly
#    what `Refines.check_prop_leadsTo` and `Refines.check_prop_leadsTo_changing` license of
#    Lean's own verdicts on the high-level model's graph; each transferred under
#    `WF_vars(Next)` is also decided directly on the low-level model's graph, read through
#    `π`.
#    With an invariant (`refines(..).invariant(..)`: the fixtures inv_*.rdra and the sample, and
#    on the drawn pairs one every state meets, or `A.rf == r0`, which `RfStep` breaks, in
#    some), each line carries Rust's check by it at the bounds (`Pair::check_bounded`) and, on
#    some, with z3 for any number of rows (`Pair::prove_local`). Lean enumerates the states the
#    bounded check ranges over (`Refines.wfStates`) and requires its parts and verdict
#    (`Refines.checkInv`) to be Rust's; where z3 proves the invariant inductive, every state
#    Lean's search reaches must meet it, and where z3 establishes the refinement, Lean's search
#    (R6a) must agree.
#    Each line also carries what `verify` on the low-level model leaves to the refinement
#    (`lifecycle/refined.rs`): the checks Rust finds the same as one of the high-level model read
#    through the mapping, and those it decides. Lean recomputes the equivalence by renaming
#    (`Deep/RefinesSkip.lean`), requires every check left to the refinement to be one
#    `skip_rule` or `skip_prop` licenses, and decides each directly on the low-level model.
# 3. Faults planted in copies of the dump's lines, one per part of the comparison, must each be
#    reported, with the part named.
#
# Needs `lake` on PATH, as scripts/check-lean-proofs.sh does.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dump="$work/refines.jsonl"
profile=test
if [[ "${1:-}" == --profile ]]; then
  profile="$2"
fi

cd "$root"
RDRA_LEAN_REFINES="$dump" cargo test -q --profile "$profile" -p rdra-ish-core --lib \
  lifecycle::tests::reference::refines::dump_refinement_pairs -- --ignored --exact --nocapture

cd "$root/proofs/lean"
if ! lake build refines-check >"$work/lake.log" 2>&1; then
  grep -v 'ld64.lld: warning' "$work/lake.log" >&2
  echo "check-lean-refines: lake build failed" >&2
  exit 1
fi
check=./.lake/build/bin/refines-check
"$check" "$dump"

# The faults: each changes one line of the dump as a fault of the Rust checker, or of its
# mapping, would, and the checker must name the part it is in.
python3 -I - "$dump" "$work" <<'PY'
import json
import sys

dump, work = sys.argv[1], sys.argv[2]
lines = [json.loads(l) for l in open(dump)]


def first(pred):
    for l in lines:
        if pred(l):
            return json.loads(json.dumps(l))
    sys.exit("check-lean-refines: no line to plant in")


def refining(l):
    return l["rust"]["refines"]


def step_failing(l):
    return l["rust"]["init"] and l["rust"]["failing"]


plants = []
# The Rust checker accepts a pair whose step fails.
l = first(step_failing)
l["rust"]["refines"], l["rust"]["failing"] = True, []
plants.append(("verdict", l))
# It finds (R-init) broken where it holds.
l = first(step_failing)
l["rust"]["init"] = False
plants.append(("R-init", l))
# It misses one of the use cases whose step fails.
l = first(lambda l: len(l["rust"]["failing"]) >= 2)
l["rust"]["failing"].pop()
plants.append(("failing use cases", l))
# The mapping sends a stutter of a refining pair to a use case of the high-level model, which
# the Rust checker would have to find failing.
l = first(lambda l: refining(l) and any(h is None for _, h in l["acts"])
          and any(h is not None for _, h in l["acts"]))
target = next(h for _, h in l["acts"] if h is not None)
l["acts"] = [[n, target if h is None else h] for n, h in l["acts"]]
plants.append(("verdict", l))
# The transfer. `refines` reports a check transferred that the high-level model breaks: the
# rule of the fixture transfer.rdra's refined model that a confirmed order breaks, which the
# low-level model's images break too, so Lean's direct reading on them fails as well.
l = first(lambda l: l["name"].startswith("transfer.rdra") and "Forbidden_Order_0" in l["rust"]["broken"])
l["rust"]["transferred"].append("Forbidden_Order_0")
plants.append(("transferred", l))
plants.append(("direct", l))
# It reports a transfer for a pair that does not refine.
l = first(lambda l: not refining(l) and l["rust"]["holds"])
l["rust"]["transferred"] = list(l["rust"]["holds"])
plants.append(("transferred", l))
# It drops a check that transfers.
l = first(lambda l: l["rust"]["transferred"])
l["rust"]["transferred"].pop()
plants.append(("transferred", l))
# Its search of the high-level model finds a check broken that holds.
l = first(lambda l: l["rust"]["holds"])
l["rust"]["broken"].append(l["rust"]["holds"].pop())
plants.append(("H verdict", l))
# The liveness side. Rust accepts a variant that a stutter step does not lower.
l = first(lambda l: l["rust"]["variantOk"] is False)
l["rust"]["variantOk"] = True
plants.append(("variant", l))
# The variant of a line Rust accepts is made one that every stutter step raises, as if Rust
# had read another condition: Lean's variant check fails where Rust's held.
l = first(lambda l: refining(l) and l["rust"]["variantOk"] is True and l["name"].startswith("random"))
l["variant"] = [[e, {"not": {"e": x}}] for e, x in l["variant"]]
plants.append(("variant", l))
# It misses a mapped step that leaves the image unchanged.
l = first(lambda l: l["rust"]["imageMoves"] is False)
l["rust"]["imageMoves"] = True
plants.append(("image moves", l))
# It misses a state that stops where the high-level model moves.
l = first(lambda l: l["rust"]["deadlockFree"] is False and l["rust"]["liveChanging"])
l["rust"]["deadlockFree"] = True
plants.append(("deadlock", l))
# It reports a liveness transfer when the variant failed.
l = first(lambda l: l["rust"]["variantOk"] is False and l["rust"]["liveHolds"])
l["rust"]["live"] = list(l["rust"]["liveHolds"])
plants.append(("live transferred", l))
# It transfers under WF_vars(Next) a property that holds only of the behaviours that never
# stop.
l = first(lambda l: l["rust"]["liveChanging"])
l["rust"]["live"], l["rust"]["liveChanging"] = l["rust"]["liveChanging"], []
plants.append(("live transferred", l))
# The high-level model's properties, which Lean decides itself. Rust's search finds a liveness
# property broken that holds.
l = first(lambda l: l["rust"]["liveHolds"])
l["rust"]["liveBroken"].append(l["rust"]["liveHolds"].pop())
plants.append(("H liveness", l))
# It finds an `always`, `stable`, `unchanged` or `precedes` broken that holds.
l = first(lambda l: l["rust"]["propHolds"])
l["rust"]["propBroken"].append(l["rust"]["propHolds"].pop())
plants.append(("H properties", l))
# `refines` transfers one the high-level model breaks.
l = first(lambda l: refining(l) and l["rust"]["propBroken"])
l["rust"]["propTransferred"].append(l["rust"]["propBroken"][0])
plants.append(("properties transferred", l))
# It drops one that transfers.
l = first(lambda l: l["rust"]["propTransferred"])
l["rust"]["propTransferred"].pop()
plants.append(("properties transferred", l))
# The invariant (`refines(..).invariant(..)`). Rust's bounded check accepts an invariant a step
# leaves, as a check that skipped its closure would.
def bounded(l):
    return l["rust"]["inv"] and l["rust"]["inv"]["bounded"]


def z3(l):
    return l["rust"]["inv"] and l["rust"]["inv"]["z3"]


l = first(lambda l: bounded(l) and bounded(l)["leaves"])
b = bounded(l)
b["leaves"] = []
b["refines"] = b["init"] and not b["initOutside"] and not b["failing"]
plants.append(("steps that leave the invariant", l))
# It misses an initial state outside the invariant.
l = first(lambda l: bounded(l) and bounded(l)["initOutside"])
bounded(l)["initOutside"] = False
plants.append(("an initial state outside the invariant", l))
# It misses a step that fails Definition P on a state of the invariant that no search reaches:
# the weak invariant of the fixture inv_weak.rdra, where the search passes.
l = first(lambda l: refining(l) and bounded(l) and bounded(l)["failing"])
bounded(l)["failing"] = []
plants.append(("bounded: failing use cases", l))
# The invariant read otherwise than Lean reads it: each condition negated, on a line the
# bounded check accepts.
l = first(lambda l: bounded(l) and bounded(l)["refines"] and l["name"].startswith("inv_ok"))
l["invariant"] = [[e, {"not": {"e": x}}] for e, x in l["invariant"]]
plants.append(("bounded", l))
# z3 establishes, for any number of rows, a refinement the search refutes.
l = first(lambda l: not refining(l) and bounded(l))
l["rust"]["inv"]["z3"] = {"refines": True, "proved": True}
plants.append(("z3: the refinement is established", l))
# z3 proves an invariant inductive that a reachable state breaks.
l = first(lambda l: z3(l) and not z3(l)["proved"] and l["name"].startswith("inv_open"))
z3(l)["proved"] = True
plants.append(("z3: the invariant is proved inductive", l))
# What `verify` leaves to the refinement. Rust finds the same, on swap.rdra, whose columns are
# mapped crosswise, the rule written with the refined model's column names, which is another
# rule there, as a comparison by name would.
l = first(lambda l: l["name"].startswith("swap.rdra"))
l["rust"]["same"].append({"low": "Forbidden_Order_0", "high": "Forbidden_Order_0", "form": "rule"})
plants.append(("same", l))
# It leaves that rule to the refinement too: the low-level model breaks it.
l = json.loads(json.dumps(l))
l["rust"]["decided"].append("Forbidden_Order_0")
plants.append(("decided: direct", l))
# It leaves checks to a refinement that does not hold.
l = first(lambda l: not refining(l) and l["rust"]["same"])
l["rust"]["decided"] = [x["low"] for x in l["rust"]["same"]]
plants.append(("skip_rule does not license", l))
for n, (part, line) in enumerate(plants):
    with open(f"{work}/planted-{n}.jsonl", "w") as f:
        f.write(json.dumps(line) + "\n")
    with open(f"{work}/planted-{n}.part", "w") as f:
        f.write(part)
PY
for planted in "$work"/planted-*.jsonl; do
  part=$(cat "${planted%.jsonl}.part")
  if out=$("$check" "$planted" 2>&1); then
    echo "check-lean-refines: a planted fault ($part) was accepted" >&2
    exit 1
  fi
  if ! grep -q "^differs: .*$part" <<<"$out"; then
    echo "check-lean-refines: the planted fault ($part) was not reported as such:" >&2
    echo "$out" >&2
    exit 1
  fi
  echo "planted ($part): $(grep '^differs: ' <<<"$out")"
done
# A binding misread: `.present()` flipped on every `eventually` and `leads_to` of the high-level
# models, with Rust's verdicts kept. Lean must find the verdict of some line changed (few
# high-level models have a goal its base values meet; `check-lean-deep.sh` plants the misreads
# on many more).
python3 -I - "$dump" "$work/misread.jsonl" <<'PY'
import json
import sys

out = []
for raw in open(sys.argv[1]):
    l = json.loads(raw)
    hit = False
    for p in l["high"]["props"]:
        if list(p["kind"])[0] in ("eventually", "leadsTo"):
            p["present"] = not p["present"]
            hit = True
    if hit:
        out.append(l)
with open(sys.argv[2], "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in out)
PY
if out=$("$check" "$work/misread.jsonl" 2>&1); then
  echo "check-lean-refines: a misread .present() was accepted" >&2
  exit 1
fi
reported=$(grep -c '^differs: .*H liveness' <<<"$out" || true)
if (( reported < 1 )); then
  echo "check-lean-refines: $reported lines with a misread .present() reported:" >&2
  echo "$out" >&2
  exit 1
fi
echo "planted (a misread .present(), $(wc -l <"$work/misread.jsonl" | tr -d ' ') lines): $reported differ"
echo "check-lean-refines: every pair agrees, every planted fault reported"
