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
if ! lake build deep-check deep-compile-check >"$work/lake.log" 2>&1; then
  grep -v 'ld64.lld: warning' "$work/lake.log" >&2
  echo "check-lean-deep: lake build failed" >&2
  exit 1
fi
check=./.lake/build/bin/deep-check
echo "dump: $(wc -l <"$dump" | tr -d ' ') models, $(wc -c <"$dump" | tr -d ' ') bytes"
"$check" "$dump"
# The built systems themselves: each replayed by the Lean model of the explorer's step, and
# each model of Core₀ or Core₁ held to it by the local check (Deep/Local.lean, Deep/Local1.lean),
# with no exploration.
compile=./.lake/build/bin/deep-compile-check
"$compile" "$dump"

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
# A fault planted in a built system of Core₀: an effect of an action dropped, as a builder that
# lost a write would. The local check must report it.
python3 -I - "$dump" "$work/planted-ts.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
for l in lines:
    m = l["model"]
    core0 = not m["splits"] and all(not e["keys"] for e in m["ents"])
    acts = [a for a in l["ts"]["acts"] if any(list(e)[0] in ("assign", "trans", "choose") for e in a["effects"] if isinstance(e, dict))]
    if core0 and acts:
        a = acts[0]
        a["effects"] = [e for e in a["effects"] if not (isinstance(e, dict) and list(e)[0] in ("assign", "trans", "choose"))]
        planted = l["name"]
        break
else:
    sys.exit("check-lean-deep: no built system of Core₀ to plant a dropped write in")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines)
print(planted)
PY
if out=$("$compile" "$work/planted-ts.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped write in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₀ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped write was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped write): $(grep -m1 'local check' <<<"$out" | cut -c1-160)"
# A fault planted in a built system of Core₁: the delete guard of D9 dropped from a delete of a
# parent, as a builder that forgot the children would. The local check of Core₁ must report it.
python3 -I - "$dump" "$work/planted-d9.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
for l in lines:
    m = l["model"]
    keyed = not m["splits"] and any(e["keys"] for e in m["ents"]) and all(a["other"] is None for a in m["acts"])
    acts = [a for a in l["ts"]["acts"] if any(isinstance(g, dict) and list(g)[0] == "all" for g in a["guards"])]
    if keyed and acts:
        a = acts[0]
        a["guards"] = [g for g in a["guards"] if not (isinstance(g, dict) and list(g)[0] == "all")]
        planted = l["name"]
        break
else:
    sys.exit("check-lean-deep: no built system of Core₁ to drop a delete guard from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines)
print(planted)
PY
if out=$("$compile" "$work/planted-d9.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped delete guard in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₁ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped delete guard was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped delete guard): $(grep -m1 'local check of Core₁' <<<"$out" | cut -c1-160)"
# A fault planted in a built system of Core₁: a variation column of a pre-existing entity started
# at its base, as a builder that forgot the variation (D4, clause 2) would. The local check of
# Core₁ must report it.
python3 -I - "$dump" "$work/planted-variation.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]


def core1(m):
    """`Model.core1` (Deep/Local1.lean), as far as the dump shows it."""
    def local(g):
        return all(r["place"] == "param" and not r["quants"] for r in g or [])
    return (not m["splits"]
            and all(k["parent"] != i and k["parent"] < len(m["ents"])
                    for i, e in enumerate(m["ents"]) for k in e["keys"])
            and all(len({k["parent"] for k in e["keys"]}) == len(e["keys"]) for e in m["ents"])
            and all(a["other"] is None and local(a["guard"])
                    and all(c["copy"] is None and local(c["guard"])
                            for w in a["writes"] for c in w["choices"])
                    for a in m["acts"]))


for l in lines:
    vs = [v for v in l["ts"]["vars"]
          if v["kind"].get("column", {}).get("variation") and v["start"] == "any"]
    if core1(l["model"]) and not l["ts"].get("clock") and vs:
        vs[0]["start"] = "base"
        planted = l["name"]
        break
else:
    sys.exit("check-lean-deep: no built system of Core₁ with a variation to start at base")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines)
print(planted)
PY
if out=$("$compile" "$work/planted-variation.jsonl" 2>&1); then
  echo "check-lean-deep: a variation started at base in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core' <<<"$out" || {
  echo "check-lean-deep: the variation started at base was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a variation started at base): $(grep -m1 'local check of Core' <<<"$out" | cut -c1-160)"
# Faults planted in built systems of Core₂ₐ: a guard that reads the parent, a child, or the parent
# a create binds dropped, or a quantifier of a param read or of a read of another row, as a
# builder that forgot such a read would. The local check of Core₂ₐ must report each.
for place in parent child create-parent quantifier other-quantifier; do
python3 -I - "$dump" "$work/planted-$place.jsonl" "$place" <<'PY'
import json
import sys

src, out, place = sys.argv[1], sys.argv[2], sys.argv[3]
lines = [json.loads(line) for line in open(src)]


def core2a(m):
    """`Model.core2a` (Deep/Local2.lean), as far as the dump shows it."""
    def read_ok(a, r):
        pl = r["place"]
        if pl == "other":
            return False
        if any(isinstance(q["linked"], dict) and "up" in q["linked"] for q in r["quants"]):
            return False
        if pl == "param" or "child" in pl or "free" in pl or a["kind"] != "create":
            return True
        keys = m["ents"][a["ent"]]["keys"]
        k = pl["parent"]["key"]
        return k < len(keys) and not keys[k]["optional"]

    def choice_ok(c):
        g = c["guard"] or []
        return c["copy"] is None and all(r["place"] == "param" and not r["quants"] for r in g)

    return (not m["splits"]
            and all(k["parent"] != i and k["parent"] < len(m["ents"])
                    for i, e in enumerate(m["ents"]) for k in e["keys"])
            and all(len({k["parent"] for k in e["keys"]}) == len(e["keys"]) for e in m["ents"])
            and all(a["other"] is None and all(read_ok(a, r) for r in a["guard"])
                    and all(choice_ok(c) for w in a["writes"] for c in w["choices"])
                    for a in m["acts"]))


def reads_param1(g):
    """`Built.Pred.readsParam1`: a term reads a param past the step's row."""
    if isinstance(g, dict):
        if "param" in g and isinstance(g["param"], dict) and g["param"].get("p", 0) > 0:
            return True
        return any(reads_param1(v) for v in g.values())
    if isinstance(g, list):
        return any(reads_param1(v) for v in g)
    return False


def is_any(g):
    return isinstance(g, dict) and list(g)[0] == "any"


def is_quant(g):
    return isinstance(g, dict) and list(g)[0] in ("any", "all", "count")


def drop_quant(guards, inside_any=False):
    """The guards with the first quantifier left out: of a param read's guard, or of the body of a
    read of another row (`inside_any`)."""
    for i, g in enumerate(guards):
        if inside_any:
            if not is_any(g) or list(g["any"]["body"])[0] != "and":
                continue
            ps = g["any"]["body"]["and"]["ps"]
            wrap = lambda qs: {"any": {"body": {"and": {"ps": qs}}, "ent": g["any"]["ent"]}}
        elif isinstance(g, dict) and list(g)[0] == "and":
            ps = g["and"]["ps"]
            wrap = lambda qs: {"and": {"ps": qs}}
        else:
            continue
        for j, p in enumerate(ps):
            if is_quant(p):
                return guards[:i] + [wrap(ps[:j] + ps[j + 1:])] + guards[i + 1:]
    return None


# The model read the plant needs, and the built guards it drops.
want, kinds, drop = {
    "parent": ("parent", {"update", "delete"}, is_any),
    "child": ("child", {"create", "update", "delete"}, is_any),
    "create-parent": ("parent", {"create"}, lambda g: not is_any(g) and reads_param1(g)),
    "quantifier": (None, set(), None),
    "other-quantifier": (None, set(), None),
}[place]
for l in lines:
    m = l["model"]
    if not core2a(m) or l["ts"].get("clock"):
        continue
    if place in ("quantifier", "other-quantifier"):
        inside = place == "other-quantifier"
        names = {a["name"] for a in m["acts"] if a["kind"] != "create"
                 and any((r["place"] != "param") == inside and r["quants"] for r in a["guard"])}
        acts = [a for a in l["ts"]["acts"] if a["name"] in names and drop_quant(a["guards"], inside)]
        if acts:
            acts[0]["guards"] = drop_quant(acts[0]["guards"], inside)
            planted = l["name"]
            break
        continue
    names = {a["name"] for a in m["acts"] if a["kind"] in kinds
             and any(isinstance(r["place"], dict) and want in r["place"] for r in a["guard"])}
    acts = [a for a in l["ts"]["acts"] if a["name"] in names and any(drop(g) for g in a["guards"])]
    if acts:
        a = acts[0]
        a["guards"] = [g for g in a["guards"] if not drop(g)]
        planted = l["name"]
        break
else:
    sys.exit(f"check-lean-deep: no built system of Core₂ₐ to drop a {place} read from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines)
print(planted)
PY
if out=$("$compile" "$work/planted-$place.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped $place read in a built system was accepted" >&2
  exit 1
fi
grep -q 'fails' <<<"$out" || {
  echo "check-lean-deep: the dropped $place read was not reported by a local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped $place read): $(grep -m1 'fails' <<<"$out" | cut -c1-160)"
done
# A fault planted in built systems of Core₃ₐ: the assignment of a created child's owner from the
# parent it is created with dropped from a two-entity action, as a builder that forgot the link
# would. The local check of Core₃ₐ must report it.
python3 -I - "$dump" "$work/planted-two.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and a["other"]["kind"] == "create" and "parentOf" in a["other"]["link"]}
    for b in l["ts"]["acts"]:
        owner = [e for e in b["effects"] if isinstance(e, dict) and "assign" in e
                 and "param" in e["assign"]["rhs"]]
        if b["name"] in names and owner:
            b["effects"] = [e for e in b["effects"] if e not in owner]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built two-entity action to drop an owner assignment from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-two.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped owner assignment in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₃ₐ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped owner assignment was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped owner assignment): $(grep -m1 'local check of Core₃ₐ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Core₃ₐ: the guard that the updated child names the parent
# dropped from a two-entity action that updates both rows, as a builder that forgot the link would.
# The local check of Core₃ₐ must report it.
python3 -I - "$dump" "$work/planted-link.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []


def link(g):
    c = g.get("cmp") if isinstance(g, dict) else None
    return (c is not None and c["op"] == "eq" and "index" in c["r"]
            and "param" in c["r"]["index"]["at"] and "slot" in c["l"]
            and "param" in c["l"]["slot"]["at"])


for l in lines:
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and a["other"]["kind"] == "update" and "parentOf" in a["other"]["link"]}
    for b in l["ts"]["acts"]:
        if b["name"] in names and any(link(g) for g in b["guards"]):
            b["guards"] = [g for g in b["guards"] if not link(g)]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built two-entity action to drop a link from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-link.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped link in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₃ₐ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped link was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped link): $(grep -m1 'local check of Core₃ₐ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Core₃ₐ: the guard of a choice of the updated child's write
# dropped from a two-entity action, as a builder that forgot the `.when` would. The local check of
# Core₃ₐ must report it.
python3 -I - "$dump" "$work/planted-childguard.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    m = l["model"]
    acts = {a["name"]: a for a in m["acts"] if a["other"] is not None
            and a["other"]["kind"] == "update"
            and any(c["guard"] for w in a["other"]["writes"] for c in w["choices"])}
    names = [e["name"] for e in l["ts"]["ents"]]
    for b in l["ts"]["acts"]:
        a = acts.get(b["name"])
        if a is None:
            continue
        cb = names.index(m["ents"][a["other"]["ent"]]["name"])
        pc = next(i for i, p in enumerate(b["params"]) if p["ent"] == cb)
        mark = json.dumps({"next": {"p": pc}})
        hit = [g for g in b["guards"] if mark in json.dumps(g)]
        if hit:
            b["guards"] = [g for g in b["guards"] if g is not hit[0]]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built two-entity action to drop a child's choice guard from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-childguard.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped choice guard of a child in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₃ₐ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped choice guard of a child was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped choice guard of a child): $(grep -m1 'local check of Core₃ₐ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Core₃ₐ: the guard of a two-entity action that reads the other
# row dropped, as a builder that lost the use case's condition on the child would. The local check
# of Core₃ₐ, which gives that read to the child's part, must report it.
python3 -I - "$dump" "$work/planted-other-read.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and any(rd["place"] == "other" for rd in a["guard"])}
    for b in l["ts"]["acts"]:
        if b["name"] in names and b["guards"]:
            b["guards"] = b["guards"][1:]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built two-entity action whose guard reads the other row")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-other-read.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped read of the other row in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₃ₐ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped read of the other row was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped read of the other row): $(grep -m1 'local check of Core₃ₐ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Core₃ₐ: the assignment that moves a child to the parent row
# dropped, as a builder that forgot to re-parent an existing child beside a created parent, or to
# link a child created on an `.optional()` key, would. The local check of Core₃ₐ must report it.
python3 -I - "$dump" "$work/planted-move.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    m = l["model"]

    def moves(a):
        o = a["other"]
        if o is None:
            return False
        if a["kind"] == "create" and o["kind"] == "update":
            return True
        if o["kind"] == "create" and "parentOf" in o["link"]:
            return m["ents"][o["ent"]]["keys"][o["link"]["parentOf"]["key"]]["optional"]
        return False

    names = {a["name"] for a in m["acts"] if moves(a)}
    for b in l["ts"]["acts"]:
        if b["name"] not in names:
            continue
        hit = [x for x in b["effects"] if "assign" in x and "param" in x["assign"]["rhs"]]
        if hit:
            b["effects"] = [x for x in b["effects"] if x is not hit[0]]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built step that moves a child to its parent row")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-move.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped move of a child in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core₃ₐ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped move of a child was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped move of a child): $(grep -m1 'local check of Core₃ₐ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Coreₛ: the run guard of a split use case's second step
# dropped, as a builder that bound an earlier row whatever its run mark would. The local check of
# Coreₛ must report it.
python3 -I - "$dump" "$work/planted-run.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    m = l["model"]
    if len(m["splits"]) != 1 or len(m["splits"][0]["steps"]) != 2:
        continue
    runs = [i for i, v in enumerate(l["ts"]["vars"]) if "run" in v["kind"]]
    second = m["splits"][0]["steps"][1]["name"]
    for b in l["ts"]["acts"]:
        if b["name"] != second:
            continue
        hit = [g for g in b["guards"]
               if g.get("cmp", {}).get("l", {}).get("slot", {}).get("var") in runs]
        if hit:
            b["guards"] = [g for g in b["guards"] if g is not hit[0]]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no split use case's second step to drop the run guard from")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-run.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped run guard in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Coreₛ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped run guard was not reported by the local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped run guard): $(grep -m1 'local check of Coreₛ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems of Coreₛ: a guard of a split use case's first step that reads
# another row dropped, as a builder that lost the use case's condition on a parent or a child
# would. The local check of Coreₛ must report it.
python3 -I - "$dump" "$work/planted-split-read.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    m = l["model"]
    if len(m["splits"]) != 1 or planted:
        continue
    first = m["splits"][0]["steps"][0]["name"]
    for b in l["ts"]["acts"]:
        if b["name"] != first:
            continue
        hit = [g for g in b["guards"] if isinstance(g, dict) and "any" in g]
        if hit:
            b["guards"] = [g for g in b["guards"] if g is not hit[0]]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no split use case's first step with a read of another row to drop")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-split-read.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped read of another row in a split step was accepted" >&2
  exit 1
fi
grep -q 'local check of Coreₛ fails' <<<"$out" || {
  echo "check-lean-deep: the dropped read of another row in a split step was not reported:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped read in a split step): $(grep -m1 'local check of Coreₛ' <<<"$out" | cut -c1-160)"
# A fault planted in built systems whose actions copy from their own row: the guard that ties a
# copied column's successor to its source dropped, as a builder that forgot the copy's source would.
# The local check of the model's fragment must report it.
python3 -I - "$dump" "$work/planted-copy.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    names = {a["name"] for a in l["model"]["acts"]
             if any((c.get("copy") or {}).get("own") is not None
                    for w in a["writes"] for c in w["choices"])}
    for b in l["ts"]["acts"]:
        if b["name"] not in names:
            continue
        hit = [g for g in b["guards"] if '"next"' in json.dumps(g)]
        if hit:
            b["guards"] = [g for g in b["guards"] if g is not hit[0]]
            planted.append(l["name"])
if not planted:
    sys.exit("check-lean-deep: no built action that copies from its own row")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(planted[0])
PY
if out=$("$compile" "$work/planted-copy.jsonl" 2>&1); then
  echo "check-lean-deep: a dropped copy guard in a built system was accepted" >&2
  exit 1
fi
grep -q 'local check of Core.* fails' <<<"$out" || {
  echo "check-lean-deep: the dropped copy guard was not reported by a local check:" >&2
  echo "$out" >&2
  exit 1
}
echo "planted (a dropped copy guard): $(grep -m1 'local check of Core' <<<"$out" | cut -c1-160)"
# A fault planted in the after assertions: the atoms of the row a guard's `.along` path joins
# negated, in an assertion the builder's run never breaks, as a builder that read the joined row
# wrongly would. Each path follows keys `up` only, so it names one row; no read is of every row,
# so none holds vacuously; and the use case's step changes the state somewhere, so the negated
# assertion breaks: `deep-check` must report the
# violated assertions on every line planted in.
python3 -I - "$dump" "$work/planted-after.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]
planted = []
for l in lines:
    m = l["model"]
    for a in m["afters"]:
        if a["name"] in l["violated"] or "act" not in a["anchor"]:
            continue
        name = m["acts"][a["anchor"]["act"]["i"]]["name"]
        if not any(f != t and u == name for f, (u, t) in l["edges"]):
            continue
        along = [r["along"] for r in a["reads"] if "along" in r]
        vacuous = any("every" in r for r in a["reads"])
        if along and not vacuous and all("up" in h for r in along for h, _ in r["hops"]):
            hop = along[0]["hops"][-1]
            hop[1] = {"not": {"e": hop[1]}}
            planted.append(l["name"])
            break
if len(planted) < 3:
    sys.exit(f"check-lean-deep: {len(planted)} after assertions to negate a joined read in")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(len(planted))
PY
planted=$(wc -l <"$work/planted-after.jsonl" | tr -d ' ')
if out=$("$check" "$work/planted-after.jsonl" 2>&1); then
  echo "check-lean-deep: a negated joined read in an after assertion was accepted" >&2
  exit 1
fi
reported=$(grep -c '^differs: .*\[violated: ' <<<"$out" || true)
if [[ "$reported" != "$planted" ]]; then
  echo "check-lean-deep: $reported of $planted negated joined reads reported as violated:" >&2
  echo "$out" >&2
  exit 1
fi
echo "planted (a negated joined read, $planted lines): $(grep -m1 '^differs: ' <<<"$out" | cut -c1-160)"
# A fault planted in the guards' `.along` paths: the hop of a path's last linked node, a braced
# sibling on a branching path, moved to a key no row has, as a builder that joined the hop on
# the wrong key would. The path then holds nowhere, so the action has no step in Lean, and on a
# line whose run has a step of that action that changes the state, `deep-check` must report it.
# Branching paths first, then paths of two hops or more.
python3 -I - "$dump" "$work/planted-path.jsonl" <<'PY'
import json
import sys

src, out = sys.argv[1], sys.argv[2]
lines = [json.loads(line) for line in open(src)]


def branches(g):
    links = [n["link"][0] for n in g["nodes"] if n["link"]]
    return len(links) != len(set(links))


def hops(g):
    return sum(1 for n in g["nodes"] if n["link"])


planted, branched = [], 0
for want in (branches, lambda g: hops(g) >= 2):
    for l in lines:
        m = l["model"]
        if l["name"] in planted:
            continue
        for g in m["paths"]:
            if g["step"] is not None or not want(g):
                continue
            name = m["acts"][g["act"]]["name"]
            if not any(f != t and u == name for f, (u, t) in l["edges"]):
                continue
            node = [n for n in g["nodes"] if n["link"]][-1]
            (kind, hop), = node["link"][1].items()
            hop["key"] = 99
            planted.append(l["name"])
            branched += want is branches
            break
        if len(planted) >= 5 * (1 + (want is not branches)):
            break
if branched < 3 or len(planted) < 6:
    sys.exit(f"check-lean-deep: {len(planted)} guard paths to break a hop in, {branched} branching")
with open(out, "w") as f:
    f.writelines(json.dumps(l) + "\n" for l in lines if l["name"] in planted)
print(len(planted))
PY
planted=$(wc -l <"$work/planted-path.jsonl" | tr -d ' ')
if out=$("$check" "$work/planted-path.jsonl" 2>&1); then
  echo "check-lean-deep: a broken hop of a guard's path was accepted" >&2
  exit 1
fi
reported=$(grep -c '^differs: ' <<<"$out" || true)
if [[ "$reported" != "$planted" ]]; then
  echo "check-lean-deep: $reported of $planted broken hops of a guard's path reported:" >&2
  echo "$out" >&2
  exit 1
fi
echo "planted (a broken hop of a guard's path, $planted lines): $(grep -m1 '^differs: ' <<<"$out" | cut -c1-160)"
echo "check-lean-deep: every model agrees, every planted fault reported"
