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
# 3. Faults planted in copies of the dump's lines, one per part of the comparison, must each be
#    reported, with the part named. The dump is read once, and each plant's file holds only
#    the lines it changed.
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
# each model of one of the fragments Core₀, Core₁, Core₂ₐ, Core₃ₐ or Coreₛ held to it by that
# fragment's local check (Deep/Local.lean, Local1, Local2, Local3, LocalS), with no exploration.
compile=./.lake/build/bin/deep-compile-check
"$compile" "$dump"

# The faults: each plant changes, in a copy of each line it applies to (the first, or every one),
# what a builder fault would, and writes those lines alone, with what its check must report. The
# dump is read once for all of them; a plant's changes are undone before the next one reads.
python3 -I - "$dump" "$work" <<'PY'
import json
import sys

dump, work = sys.argv[1], sys.argv[2]
raw = open(dump).readlines()
lines = [json.loads(line) for line in raw]


def restore(i):
    """Line `i` as the dump has it, after a plant changed it in place."""
    lines[i] = json.loads(raw[i])


def write(name, planted, info):
    """The planted lines, and what the check of them needs to know."""
    with open(f"{work}/{name}.jsonl", "w") as f:
        f.writelines(json.dumps(l) + "\n" for l in planted)
    with open(f"{work}/{name}.info", "w") as f:
        f.write(f"{info}\n")


def first(plant):
    """The first line `plant` applies to, changed, and what it returned."""
    for i, l in enumerate(lines):
        got = plant(l)
        if got:
            restore(i)
            return l, got
    return None, None


def every(plant):
    """Every line `plant` applies to, changed."""
    out = []
    for i, l in enumerate(lines):
        if plant(l):
            out.append(l)
            restore(i)
    return out


def rows(s):
    for rs in s:
        yield from rs


# Faults `deep-check` must report, one part of the comparison each, on the first line where
# each applies.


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


def plant_prop_verdict(l):
    """A property the engine finds holding reported broken."""
    if l["propHolds"]:
        l["propBroken"].append(l["propHolds"].pop())
        return "props"


for n, plant in enumerate([plant_initial, plant_state, plant_edge, plant_violated,
                             plant_prop_verdict]):
    l, part = first(plant)
    if l is None:
        sys.exit(f"check-lean-deep: no line to plant {plant.__name__} in")
    write(f"diff-{n}", [l], f"{plant.__name__}\t{part}")


# A fault planted in a built system of Core₀: an effect of an action dropped, as a builder that
# lost a write would.
def is_write(e):
    return isinstance(e, dict) and list(e)[0] in ("assign", "trans", "choose")


def plant_ts(l):
    m = l["model"]
    core0 = not m["splits"] and all(not e["keys"] for e in m["ents"])
    acts = [a for a in l["ts"]["acts"] if any(is_write(e) for e in a["effects"])]
    if core0 and acts:
        a = acts[0]
        a["effects"] = [e for e in a["effects"] if not is_write(e)]
        return True


# A fault planted in a built system of Core₁: the delete guard of D9 dropped from a delete of a
# parent, as a builder that forgot the children would.
def is_all(g):
    return isinstance(g, dict) and list(g)[0] == "all"


def plant_d9(l):
    m = l["model"]
    keyed = (not m["splits"] and any(e["keys"] for e in m["ents"])
             and all(a["other"] is None for a in m["acts"]))
    acts = [a for a in l["ts"]["acts"] if any(is_all(g) for g in a["guards"])]
    if keyed and acts:
        a = acts[0]
        a["guards"] = [g for g in a["guards"] if not is_all(g)]
        return True


# A fault planted in a built system of Core₁: a variation column of a pre-existing entity started
# at its base, as a builder that forgot the variation (D4, clause 2) would.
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


def plant_variation(l):
    vs = [v for v in l["ts"]["vars"]
          if v["kind"].get("column", {}).get("variation") and v["start"] == "any"]
    if core1(l["model"]) and not l["ts"].get("clock") and vs:
        vs[0]["start"] = "base"
        return True


for name, plant, what in [
    ("ts", plant_ts, "built system of Core₀ to plant a dropped write in"),
    ("d9", plant_d9, "built system of Core₁ to drop a delete guard from"),
    ("variation", plant_variation, "built system of Core₁ with a variation to start at base"),
]:
    l, _ = first(plant)
    if l is None:
        sys.exit(f"check-lean-deep: no {what}")
    write(f"planted-{name}", [l], l["name"])


# Faults planted in built systems of Core₂ₐ: a guard that reads the parent, a child, or the parent
# a create binds dropped, or a quantifier of a param read or of a read of another row, as a
# builder that forgot such a read would.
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


def plant_core2a(place):
    # The model read the plant needs, and the built guards it drops.
    want, kinds, drop = {
        "parent": ("parent", {"update", "delete"}, is_any),
        "child": ("child", {"create", "update", "delete"}, is_any),
        "create-parent": ("parent", {"create"}, lambda g: not is_any(g) and reads_param1(g)),
        "quantifier": (None, set(), None),
        "other-quantifier": (None, set(), None),
    }[place]

    def plant(l):
        m = l["model"]
        if not core2a(m) or l["ts"].get("clock"):
            return False
        if place in ("quantifier", "other-quantifier"):
            inside = place == "other-quantifier"
            names = {a["name"] for a in m["acts"] if a["kind"] != "create"
                     and any((r["place"] != "param") == inside and r["quants"] for r in a["guard"])}
            acts = [a for a in l["ts"]["acts"] if a["name"] in names and drop_quant(a["guards"], inside)]
            if acts:
                acts[0]["guards"] = drop_quant(acts[0]["guards"], inside)
                return True
            return False
        names = {a["name"] for a in m["acts"] if a["kind"] in kinds
                 and any(isinstance(r["place"], dict) and want in r["place"] for r in a["guard"])}
        acts = [a for a in l["ts"]["acts"] if a["name"] in names and any(drop(g) for g in a["guards"])]
        if acts:
            a = acts[0]
            a["guards"] = [g for g in a["guards"] if not drop(g)]
            return True
        return False
    return plant


for place in ["parent", "child", "create-parent", "quantifier", "other-quantifier"]:
    l, _ = first(plant_core2a(place))
    if l is None:
        sys.exit(f"check-lean-deep: no built system of Core₂ₐ to drop a {place} read from")
    write(f"planted-{place}", [l], l["name"])


# Faults planted in built systems of Core₃ₐ and Coreₛ, and of actions that copy, on every line
# where each applies.
def plant_two(l):
    """The assignment of a created child's owner from the parent it is created with dropped from
    a two-entity action."""
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and a["other"]["kind"] == "create" and "parentOf" in a["other"]["link"]}
    hit = False
    for b in l["ts"]["acts"]:
        owner = [e for e in b["effects"] if isinstance(e, dict) and "assign" in e
                 and "param" in e["assign"]["rhs"]]
        if b["name"] in names and owner:
            b["effects"] = [e for e in b["effects"] if e not in owner]
            hit = True
    return hit


def link(g):
    c = g.get("cmp") if isinstance(g, dict) else None
    return (c is not None and c["op"] == "eq" and "index" in c["r"]
            and "param" in c["r"]["index"]["at"] and "slot" in c["l"]
            and "param" in c["l"]["slot"]["at"])


def plant_link(l):
    """The guard that the updated child names the parent dropped from a two-entity action that
    updates both rows."""
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and a["other"]["kind"] == "update" and "parentOf" in a["other"]["link"]}
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] in names and any(link(g) for g in b["guards"]):
            b["guards"] = [g for g in b["guards"] if not link(g)]
            hit = True
    return hit


def plant_childguard(l):
    """The guard of a choice of the updated child's write dropped from a two-entity action."""
    m = l["model"]
    acts = {a["name"]: a for a in m["acts"] if a["other"] is not None
            and a["other"]["kind"] == "update"
            and any(c["guard"] for w in a["other"]["writes"] for c in w["choices"])}
    names = [e["name"] for e in l["ts"]["ents"]]
    hit = False
    for b in l["ts"]["acts"]:
        a = acts.get(b["name"])
        if a is None:
            continue
        cb = names.index(m["ents"][a["other"]["ent"]]["name"])
        pc = next(i for i, p in enumerate(b["params"]) if p["ent"] == cb)
        mark = json.dumps({"next": {"p": pc}})
        found = [g for g in b["guards"] if mark in json.dumps(g)]
        if found:
            b["guards"] = [g for g in b["guards"] if g is not found[0]]
            hit = True
    return hit


def plant_other_read(l):
    """The guard of a two-entity action that reads the other row dropped."""
    names = {a["name"] for a in l["model"]["acts"] if a["other"] is not None
             and any(rd["place"] == "other" for rd in a["guard"])}
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] in names and b["guards"]:
            b["guards"] = b["guards"][1:]
            hit = True
    return hit


def plant_move(l):
    """The assignment that moves a child to the parent row dropped."""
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
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] not in names:
            continue
        found = [x for x in b["effects"] if "assign" in x and "param" in x["assign"]["rhs"]]
        if found:
            b["effects"] = [x for x in b["effects"] if x is not found[0]]
            hit = True
    return hit


def plant_run(l):
    """The run guard of a split use case's second step dropped."""
    m = l["model"]
    if len(m["splits"]) != 1 or len(m["splits"][0]["steps"]) != 2:
        return False
    runs = [i for i, v in enumerate(l["ts"]["vars"]) if "run" in v["kind"]]
    second = m["splits"][0]["steps"][1]["name"]
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] != second:
            continue
        found = [g for g in b["guards"]
                 if g.get("cmp", {}).get("l", {}).get("slot", {}).get("var") in runs]
        if found:
            b["guards"] = [g for g in b["guards"] if g is not found[0]]
            hit = True
    return hit


def plant_split_read(l):
    """A guard of a split use case's first step that reads another row dropped."""
    m = l["model"]
    if len(m["splits"]) != 1:
        return False
    first_step = m["splits"][0]["steps"][0]["name"]
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] != first_step:
            continue
        found = [g for g in b["guards"] if isinstance(g, dict) and "any" in g]
        if found:
            b["guards"] = [g for g in b["guards"] if g is not found[0]]
            hit = True
    return hit


def plant_copy(l):
    """The guard that ties a copied column's successor to its source dropped."""
    names = {a["name"] for a in l["model"]["acts"]
             if any((c.get("copy") or {}).get("own") is not None
                    for w in a["writes"] for c in w["choices"])}
    hit = False
    for b in l["ts"]["acts"]:
        if b["name"] not in names:
            continue
        found = [g for g in b["guards"] if '"next"' in json.dumps(g)]
        if found:
            b["guards"] = [g for g in b["guards"] if g is not found[0]]
            hit = True
    return hit


for name, plant, what in [
    ("two", plant_two, "built two-entity action to drop an owner assignment from"),
    ("link", plant_link, "built two-entity action to drop a link from"),
    ("childguard", plant_childguard, "built two-entity action to drop a child's choice guard from"),
    ("other-read", plant_other_read, "built two-entity action whose guard reads the other row"),
    ("move", plant_move, "built step that moves a child to its parent row"),
    ("run", plant_run, "split use case's second step to drop the run guard from"),
    ("copy", plant_copy, "built action that copies from its own row"),
]:
    planted = every(plant)
    if not planted:
        sys.exit(f"check-lean-deep: no {what}")
    write(f"planted-{name}", planted, planted[0]["name"])
l, _ = first(plant_split_read)
if l is None:
    sys.exit("check-lean-deep: no split use case's first step with a read of another row to drop")
write("planted-split-read", [l], l["name"])


# A fault planted in the after assertions: the atoms of the row a guard's `.along` path joins
# negated, in an assertion the builder's run never breaks.
def plant_after(l):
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
            return True
    return False


planted = every(plant_after)
if len(planted) < 3:
    sys.exit(f"check-lean-deep: {len(planted)} after assertions to negate a joined read in")
write("planted-after", planted, len(planted))


# A fault planted in the guards' `.along` paths: the hop of a path's last linked node, a braced
# sibling on a branching path, moved to a key no row has. Branching paths first, then paths of
# two hops or more.
def branches(g):
    links = [n["link"][0] for n in g["nodes"] if n["link"]]
    return len(links) != len(set(links))


def hops(g):
    return sum(1 for n in g["nodes"] if n["link"])


def plant_path(want):
    def plant(l):
        m = l["model"]
        for g in m["paths"]:
            if g["step"] is not None or g["onWrite"] or not want(g):
                continue
            name = m["acts"][g["act"]]["name"]
            if not any(f != t and u == name for f, (u, t) in l["edges"]):
                continue
            node = [n for n in g["nodes"] if n["link"]][-1]
            (kind, hop), = node["link"][1].items()
            hop["key"] = 99
            return True
        return False
    return plant


planted, names, branched = [], set(), 0
for want, most in ((branches, 5), (lambda g: hops(g) >= 2, 10)):
    plant = plant_path(want)
    for i, l in enumerate(lines):
        if len(planted) >= most:
            break
        if l["name"] in names or not plant(l):
            continue
        planted.append(l)
        names.add(l["name"])
        branched += want is branches
        restore(i)
if branched < 3 or len(planted) < 6:
    sys.exit(f"check-lean-deep: {len(planted)} guard paths to break a hop in, {branched} branching")
write("planted-path", planted, len(planted))


# Faults planted in the new readings of paths: a path's node of the other row's parent, a created
# other row's parent bound for a path, and a write's `.when` along a path. Each plants on every
# line of the path models where it applies and whose run has a step of the action.
def stepped(l, name):
    return any(u == name for _, (u, _) in l["edges"])


def other_parent(n):
    b = n["row"].get("bound", {}).get("b")
    return b["otherParent"] if isinstance(b, dict) and "otherParent" in b else None


def alone(m, i, g):
    """Path `i` of `Model.paths`, `g`, is the one guard of the one choice of a write."""
    a = m["acts"][g["act"]]
    writes = a["writes"] + (a["other"]["writes"] if a["other"] else [])
    read = [{"place": {"along": {"i": i}}, "body": "tt", "quants": []}]
    return any(len(w["choices"]) == 1 and w["choices"][0]["guard"] == read for w in writes)


def blocking(l, i, g):
    """A path `g` of a use case the line's run steps, which, when it holds nowhere, leaves the
    use case no step: the use case's own, or the one guard of the one choice of a write."""
    m = l["model"]
    return (g["step"] is None and stepped(l, m["acts"][g["act"]]["name"])
            and (not g["onWrite"] or alone(m, i, g)))


def plant_other_parent(l):
    """The key a path node reads the other row's parent on moved to a key no row has, as a
    builder that read that parent through the wrong key would: the path holds nowhere, so the
    action has no step in Lean."""
    m = l["model"]
    for i, g in enumerate(m["paths"]):
        if not blocking(l, i, g):
            continue
        for n in g["nodes"]:
            if other_parent(n) is not None:
                other_parent(n)["key"] = 99
                return True
    return False


def plant_other_binds(l):
    """A path's node of the parent a created other row names on an `.optional()` key read as any
    present row of its entity instead, as a builder that left the key unlinked rather than bind
    the parent the path reads would: Lean's step then leaves it unlinked (`Model.succBound` has
    no step), and every step of the action reaches a state the builder's does not."""
    m = l["model"]
    for g in m["paths"]:
        if g["step"] is not None:
            continue
        a = m["acts"][g["act"]]
        o = a["other"]
        if o is None or o["kind"] != "create" or not stepped(l, a["name"]):
            continue
        keys = m["ents"][o["ent"]]["keys"]
        for n in g["nodes"]:
            op = other_parent(n)
            if op is not None and keys[op["key"]]["optional"]:
                # Every path of the use case that binds this parent reads it as a witness.
                for h in m["paths"]:
                    if h["act"] == g["act"] and h["step"] is None:
                        for x in h["nodes"]:
                            if other_parent(x) == op:
                                x["row"] = {"witness": {"ent": op["parent"]}}
                return True
    return False


def plant_write_path(l):
    """A hop of a write's `.when` path moved to a key no row has, on a write whose one choice
    that path guards, as a builder that joined the hop on the wrong key would: the write has no
    value to give, so the action has no step in Lean."""
    m = l["model"]
    for i, g in enumerate(m["paths"]):
        if not g["onWrite"] or not blocking(l, i, g):
            continue
        links = [n for n in g["nodes"] if n["link"]]
        if links:
            (_, hop), = links[-1]["link"][1].items()
            hop["key"] = 99
            return True
    return False


for name, plant, least in [
    ("other-parent", plant_other_parent, 5),
    ("other-binds", plant_other_binds, 5),
    ("write-path", plant_write_path, 5),
]:
    planted = every(plant)
    if len(planted) < least:
        sys.exit(f"check-lean-deep: {len(planted)} lines to plant {name} in")
    write(f"planted-{name}", planted, len(planted))


# Faults planted in the reading of a property's bindings (D18, D21), each on every property it
# applies to: the link of an `.along(..)` dropped, as a reader that bound every pair of rows; an
# atom read on another binder's row; `.present()` flipped on a goal. Each line keeps the
# engine's verdicts, so `deep-check` must report the lines where the misread changes Lean's.
def plant_unlinked(l):
    hit = False
    for p in l["model"]["props"]:
        if p["links"]:
            p["links"] = []
            hit = True
    return hit


def other_binder(e, n):
    """`e` with its first atom moved to another of `n` binders."""
    if not isinstance(e, dict):
        return False
    (k, v), = e.items()
    if k == "atom":
        v["binder"] = (v["binder"] + 1) % n
        return True
    return any(other_binder(x, n) for x in v.values())


def plant_binder(l):
    hit = False
    for p in l["model"]["props"]:
        n = len(p["binders"])
        if n >= 2 and any(other_binder(x, n) for x in p["kind"][list(p["kind"])[0]].values()
                          if isinstance(x, dict)):
            # The column the moved atom reads must exist on its new binder's entity; a reading
            # past it is `null` and still a misread.
            hit = True
    return hit


def plant_present(l):
    hit = False
    for p in l["model"]["props"]:
        if list(p["kind"])[0] in ("eventually", "leadsTo"):
            p["present"] = not p["present"]
            hit = True
    return hit


for name, plant in [("unlinked", plant_unlinked), ("binder", plant_binder),
                    ("present", plant_present)]:
    planted = every(plant)
    if len(planted) < 10:
        sys.exit(f"check-lean-deep: {len(planted)} lines to plant a misread binding ({name}) in")
    write(f"planted-prop-{name}", planted, len(planted))
PY
for planted in "$work"/diff-*.jsonl; do
  IFS=$'\t' read -r name part <"${planted%.jsonl}.info"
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
# The faults planted in built systems, each of which the local check of the model's fragment
# must report: `compile_plant FILE WHAT PATTERN` runs `deep-compile-check` on the planted lines of
# FILE and requires the report to match PATTERN.
compile_plant() {
  local file="$work/planted-$1.jsonl" what="$2" pattern="$3" out
  echo "$(cat "$work/planted-$1.info")"
  if out=$("$compile" "$file" 2>&1); then
    echo "check-lean-deep: $what in a built system was accepted" >&2
    exit 1
  fi
  grep -q "$pattern" <<<"$out" || {
    echo "check-lean-deep: $what was not reported by the local check:" >&2
    echo "$out" >&2
    exit 1
  }
  echo "planted ($what): $(grep -m1 "$pattern" <<<"$out" | cut -c1-160)"
}
# Core₀: an effect of an action dropped, as a builder that lost a write would.
compile_plant ts "a dropped write" 'local check of Core₀ fails'
# Core₁: the delete guard of D9 dropped from a delete of a parent, as a builder that forgot the
# children would.
compile_plant d9 "a dropped delete guard" 'local check of Core₁ fails'
# Core₁: a variation column of a pre-existing entity started at its base, as a builder that forgot
# the variation (D4, clause 2) would.
compile_plant variation "a variation started at base" 'local check of Core'
# Core₂ₐ: a guard that reads the parent, a child, or the parent a create binds dropped, or a
# quantifier of a param read or of a read of another row, as a builder that forgot such a read
# would.
for place in parent child create-parent quantifier other-quantifier; do
  compile_plant "$place" "a dropped $place read" 'fails'
done
# Core₃ₐ: the assignment of a created child's owner from the parent it is created with dropped
# from a two-entity action, as a builder that forgot the link would.
compile_plant two "a dropped owner assignment" 'local check of Core₃ₐ fails'
# Core₃ₐ: the guard that the updated child names the parent dropped from a two-entity action
# that updates both rows, as a builder that forgot the link would.
compile_plant link "a dropped link" 'local check of Core₃ₐ fails'
# Core₃ₐ: the guard of a choice of the updated child's write dropped from a two-entity action, as
# a builder that forgot the `.when` would.
compile_plant childguard "a dropped choice guard of a child" 'local check of Core₃ₐ fails'
# Core₃ₐ: the guard of a two-entity action that reads the other row dropped, as a builder that
# lost the use case's condition on the child would; the local check gives that read to the
# child's part.
compile_plant other-read "a dropped read of the other row" 'local check of Core₃ₐ fails'
# Core₃ₐ: the assignment that moves a child to the parent row dropped, as a builder that forgot
# to re-parent an existing child beside a created parent, or to link a child created on an
# `.optional()` key, would.
compile_plant move "a dropped move of a child" 'local check of Core₃ₐ fails'
# Coreₛ: the run guard of a split use case's second step dropped, as a builder that bound an
# earlier row whatever its run mark would.
compile_plant run "a dropped run guard" 'local check of Coreₛ fails'
# Coreₛ: a guard of a split use case's first step that reads another row dropped, as a builder
# that lost the use case's condition on a parent or a child would.
compile_plant split-read "a dropped read in a split step" 'local check of Coreₛ fails'
# Actions that copy from their own row: the guard that ties a copied column's successor to its
# source dropped, as a builder that forgot the copy's source would.
compile_plant copy "a dropped copy guard" 'local check of Core.* fails'
# The after assertions: the atoms of the row a guard's `.along` path joins negated, in an
# assertion the builder's run never breaks, as a builder that read the joined row wrongly would.
# Each path follows keys `up` only, so it names one row; no read is of every row, so none holds
# vacuously; and the use case's step changes the state somewhere, so the negated assertion
# breaks: `deep-check` must report the violated assertions on every line planted in.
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
# The guards' `.along` paths: the hop of a path's last linked node, a braced sibling on a
# branching path, moved to a key no row has, as a builder that joined the hop on the wrong key
# would. The path then holds nowhere, so the action has no step in Lean, and on a line whose run
# has a step of that action that changes the state, `deep-check` must report it.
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
# The new readings of paths, each broken on every line of the path models where it applies and
# whose run has a step of the action (see the plants above): the key a node reads the other
# row's parent on, a created other row's parent on an `.optional()` key read as any row, and a
# hop of a write's `.when` path. `deep-check` must report every line.
for name in other-parent other-binds write-path; do
  planted=$(wc -l <"$work/planted-$name.jsonl" | tr -d ' ')
  if out=$("$check" "$work/planted-$name.jsonl" 2>&1); then
    echo "check-lean-deep: a broken reading ($name) was accepted" >&2
    exit 1
  fi
  reported=$(grep -c '^differs: ' <<<"$out" || true)
  if [[ "$reported" != "$planted" ]]; then
    echo "check-lean-deep: $reported of $planted broken readings ($name) reported:" >&2
    echo "$out" >&2
    exit 1
  fi
  echo "planted (a broken reading, $name, $planted lines): $(grep -m1 '^differs: ' <<<"$out" | cut -c1-160)"
done
# The misread bindings of properties: on every line with a property it applies to, the link
# dropped, an atom moved to another binder, `.present()` flipped. A misread that leaves a
# verdict as it was is no fault Lean can see, so at least a few lines, not all, must differ in
# their property verdicts.
for name in unlinked binder present; do
  planted=$(wc -l <"$work/planted-prop-$name.jsonl" | tr -d ' ')
  if out=$("$check" "$work/planted-prop-$name.jsonl" 2>&1); then
    echo "check-lean-deep: a misread binding ($name) was accepted on all $planted lines" >&2
    exit 1
  fi
  reported=$(grep '^differs: ' <<<"$out" | grep -c '\[props: ' || true)
  if (( reported < 3 )); then
    echo "check-lean-deep: $reported of $planted lines with a misread binding ($name) reported:" >&2
    echo "$out" >&2
    exit 1
  fi
  echo "planted (a misread binding, $name): $reported of $planted lines differ: $(grep -m1 '\[props: ' <<<"$out" | cut -c1-140)"
done
echo "check-lean-deep: every model agrees, every planted fault reported"
