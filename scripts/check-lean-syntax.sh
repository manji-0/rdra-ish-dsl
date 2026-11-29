#!/usr/bin/env bash
# Check that every system the samples, the domain samples and the engine corpus cases build
# (the walk of `every_cone_and_build_passes_its_certificate_on_the_whole_corpus`, at `Bounds::STATES` and
# `Bounds::VERIFY`), and every cone of it a run reads, restricted, is in the slot syntax the
# Lean proofs of proofs/lean assume, with the Lean checker of proofs/lean: `WF`, `Built` and
# `Hyp` of `RdraIsh/SymActions.lean` with the classes the system's own `Group::of` lets move,
# `WF` and `G1` of its predicates outside guards, and `Group::apply` on sampled states
# against the model's `act` (`RdraIsh/SymCheck.lean`).
#
#   scripts/check-lean-syntax.sh [--profile PROFILE]
#
# PROFILE is the cargo profile the dump's test binary is built with (default: `test`).
# scripts/check-lean-certificates.sh runs this script after its own checks.
#
# 1. The ignored Rust test `dump_syntax_certificates` writes one certificate per distinct
#    built system and cone (`build/syntax_dump.rs`): each action's params, guards and
#    effects, the classes, entities, columns and owners they name, the predicates outside
#    guards, the state's layout, and `Group::apply` on eight sampled pairs of a state and a
#    permutation.
# 2. `lake build` checks the proofs that the checker is sound (`SyntaxCheck.lean`,
#    `SymCheck.lean`), that leaving a class out keeps `Hyp` (`SymFix.lean`) and that the
#    quotient reaches each class at its least depth (`SymDepth.lean`), and builds the
#    checker `syntax-check`, which runs on the dump and must accept every certificate.
# 3. Faults planted in copies of the dump, one per clause, must each be rejected, with the
#    clause named.
#
# Needs `lake` on PATH, as scripts/check-lean-proofs.sh does.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
certs="$work/syntax.jsonl"
profile=test
if [[ "${1:-}" == --profile ]]; then
  profile="$2"
fi

cd "$root"
RDRA_LEAN_SYNTAX="$certs" cargo test -q --profile "$profile" -p rdra-ish-core --lib \
  lifecycle::tests::certify::dump_syntax_certificates -- --ignored --exact --nocapture

cd "$root/proofs/lean"
# The linker's warnings about libgmp's macOS version say nothing about the build, so the
# log is shown without them.
if ! lake build RdraIsh.SyntaxCheck RdraIsh.SymFix RdraIsh.SymCheck RdraIsh.SymDepth syntax-check \
  >"$work/lake.log" 2>&1; then
  grep -v 'ld64.lld: warning' "$work/lake.log" >&2
  echo "check-lean-syntax: lake build failed" >&2
  exit 1
fi
grep -v 'ld64.lld: warning' "$work/lake.log" | tail -1
check=./.lake/build/bin/syntax-check
echo "certificates: $(wc -l <"$certs" | tr -d ' ') lines, $(wc -c <"$certs" | tr -d ' ') bytes"
"$check" "$certs"

# Each plant changes one certificate of a copy of the dump so that it breaks one clause, and
# writes the name `syntax-check` must report for it. A plant takes the first certificate
# where its change applies.
python3 -I - "$certs" "$work" <<'PY'
import json
import sys

certs, work = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(certs)]


def preds(c):
    """Every guard of every action with its action, its position and the guard."""
    for a, gs in enumerate(c["guards"]):
        for i, g in enumerate(gs):
            yield a, i, g


def walk(p, ctx):
    """Every comparison of `p`, with the quantifiers' entities above it, innermost first."""
    tag = p[0]
    if tag == "cmp":
        yield p, ctx
    elif tag in ("not",):
        yield from walk(p[1], ctx)
    elif tag in ("and", "or"):
        yield from walk(p[1], ctx)
        yield from walk(p[2], ctx)
    elif tag in ("all", "any", "count"):
        yield from walk(p[2], [p[1]] + ctx)


def moves(c, k):
    return c["moves"][k]


def pcls(c, o):
    return c["cls"][c["par"][o]]


def plant_guard_wf(c):
    """WF.guards: a column read at a param moved to a column of another entity."""
    for a, i, g in preds(c):
        for p, _ in walk(g, []):
            for t in (p[1], p[3]):
                if t[0] == "col" and t[2][0] == "p":
                    other = next((x for x, e in enumerate(c["cent"]) if e != c["cent"][t[1]]), None)
                    if other is not None:
                        t[1] = other
                        return "WF.guards"


def plant_bound_order(c):
    """WF.guards: a column read at an outer quantifier read at the innermost one, of another
    entity, as reading `At::Bound` outermost first would."""
    for a, i, g in preds(c):
        for p, ctx in walk(g, []):
            for t in (p[1], p[3]):
                if t[0] == "col" and t[2][0] == "b" and len(ctx) >= 2:
                    j = t[2][1]
                    flip = len(ctx) - 1 - j
                    if flip != j and ctx[flip] != c["cent"][t[1]]:
                        t[2][1] = flip
                        return "WF.guards"


def plant_effect_wf(c):
    """WF.effs: a column written at a param moved to a column of another entity."""
    for a, es in enumerate(c["effs"]):
        for x in es:
            if x[0] in ("setCol", "chooseCol", "trans"):
                other = next((y for y, e in enumerate(c["cent"]) if e != c["cent"][x[1]]), None)
                if other is not None:
                    x[1] = other
                    return "WF.effs"


def plant_new_create(c):
    """Built.new_create: a New param's create dropped."""
    for a, ps in enumerate(c["params"]):
        for p, (_, role) in enumerate(ps):
            if role == "new" and ["create", p] in c["effs"][a]:
                c["effs"][a].remove(["create", p])
                return "Built.new_create"


def plant_earlier_mark(c):
    """Built.earlier_mark: an Earlier param's run mark compared with the mark's base."""
    for a, ps in enumerate(c["params"]):
        for p, (e, role) in enumerate(ps):
            if isinstance(role, list) and role[0] == "earlier":
                marks = [g for g in c["guards"][a] if g[0] == "cmp" and g[1][0] == "col"
                         and g[1][2] == ["p", p] and g[2] == "eq" and g[3][0] == "lit"
                         and c["cent"][g[1][1]] == e and c["cbase"][g[1][1]] != g[3][1]]
                if marks:
                    for g in marks:
                        g[3][1] = c["cbase"][g[1][1]]
                    return "Built.earlier_mark"


def plant_g1(c):
    """Hyp.g1: an owner of a class that moves compared by `<`."""
    for a, i, g in preds(c):
        for p, _ in walk(g, []):
            x = p[1]
            if x[0] == "own" and moves(c, pcls(c, x[1])):
                p[2] = "lt"
                return "Hyp.g1"


def plant_g2(c):
    """Hyp.g2: an owner of a class that moves written from a literal row."""
    for a, es in enumerate(c["effs"]):
        for k, x in enumerate(es):
            if x[0] == "setOwn" and moves(c, pcls(c, x[1])):
                es[k] = ["setOwnLit", x[1], x[2], 0]
                return "Hyp.g2"


def plant_g3(c):
    """Hyp.g3: an owner whose parent's class moves started at the child's own slot, across
    two classes."""
    for o in range(len(c["child"])):
        if moves(c, pcls(c, o)) and c["cls"][c["child"][o]] != pcls(c, o):
            c["ostart"][o] = "identity"
            return "Hyp.g3"


def plant_g4(c):
    """Hyp.g4: a create's writes of an owner whose parent's class moves dropped."""
    for a, es in enumerate(c["effs"]):
        for x in es:
            if x[0] != "create":
                continue
            e = c["params"][a][x[1]][0]
            for o in range(len(c["child"])):
                if c["child"][o] != e or not moves(c, pcls(c, o)):
                    continue
                if c["opt"][o] and c["obase"][o] is None:
                    continue
                writes = [y for y in es if y[0] in ("setOwn", "chooseOwn") and y[1] == o
                          and y[2] == x[1]]
                if writes:
                    for y in writes:
                        es.remove(y)
                    return "Hyp.g4"


def plant_g6(c):
    """Hyp.g6: a guard reading an owner of a New param's row in the pre-state."""
    for a, ps in enumerate(c["params"]):
        for p, (e, role) in enumerate(ps):
            if role != "new":
                continue
            for o in range(len(c["child"])):
                if c["child"][o] == e:
                    c["guards"][a].append(["cmp", ["own", o, ["p", p]], "eq", ["null"]])
                    return "Hyp.g6"


def plant_apply(c):
    """act: an owner byte of a Group::apply image that is not act's, as an apply that
    relabelled an owner it should keep, or kept one it should relabel, would write."""
    for perm, st, out in c["samples"]:
        if c["ooff"]:
            out[c["ooff"][0]] += 1
            return "act"


def plant_layout(c):
    """layout: two entities' existences read at one offset."""
    if len(c["exoff"]) > 1:
        c["exoff"][1] = c["exoff"][0]
        return "layout"


def plant_check_wf(c):
    """checks.wf: a column a check reads at one of its rows moved to a column of another
    entity."""
    for ps, g in c["checks"]:
        for p, _ in walk(g, []):
            for t in (p[1], p[3]):
                if t[0] == "col" and t[2][0] == "p":
                    other = next((x for x, e in enumerate(c["cent"]) if e != c["cent"][t[1]]), None)
                    if other is not None:
                        t[1] = other
                        return "checks.wf"


def plant_check_g1(c):
    """checks.g1: a check compares an owner of a class that moves by `<`."""
    for ps, g in c["checks"]:
        for p, _ in walk(g, []):
            x = p[1]
            if x[0] == "own" and moves(c, pcls(c, x[1])):
                p[2] = "lt"
                return "checks.g1"


def plant_range(c):
    """A param of an entity past the last."""
    for ps in c["params"]:
        if ps:
            ps[0][0] = len(c["cls"])
            return "well-formed"


def plant_outside(c):
    """Something the syntax has no form for."""
    c["outside"].append("planted")
    return "syntax"


plants = [plant_guard_wf, plant_bound_order, plant_effect_wf, plant_new_create,
          plant_earlier_mark, plant_g1, plant_g2, plant_g3, plant_g4, plant_g6, plant_apply,
          plant_layout, plant_check_wf, plant_check_g1, plant_range, plant_outside]
for n, plant in enumerate(plants):
    planted = [json.loads(json.dumps(c)) for c in lines]
    part = None
    for c in planted:
        part = plant(c)
        if part is not None:
            break
    if part is None:
        sys.exit(f"check-lean-syntax: no certificate to plant {plant.__name__} in")
    with open(f"{work}/planted-{n}.jsonl", "w") as f:
        f.writelines(json.dumps(c) + "\n" for c in planted)
    with open(f"{work}/planted-{n}.part", "w") as f:
        f.write(f"{plant.__name__}\t{part}\n")
PY
for planted in "$work"/planted-*.jsonl; do
  IFS=$'\t' read -r name part <"${planted%.jsonl}.part"
  if out=$("$check" "$planted" 2>&1); then
    echo "check-lean-syntax: a planted fault ($name, $part) was accepted" >&2
    exit 1
  fi
  rejected=$(grep 'rejected: \[' <<<"$out" || true)
  if [[ $(wc -l <<<"$rejected") != 1 || "$rejected" != *"[$part"* && "$rejected" != *", $part"* ]]; then
    echo "check-lean-syntax: the planted fault ($name, $part) was not the one rejection:" >&2
    echo "$out" >&2
    exit 1
  fi
  echo "planted ($name): $rejected"
done
echo "check-lean-syntax: every certificate accepted, every planted fault rejected"
