# The local check of Core₂ₐ: guards on other rows

<!-- derived-from ../design/lean-deep-compile.md -->
<!-- derived-from ./local-check.md -->

This document describes main at `fe4f154c`.

This document proves, in prose, the soundness of the local check of the fragment `Core₂ₐ`
(`proofs/lean/RdraIsh/Deep/Local2.lean::check2`): when the check accepts a model of `Core₂ₐ` and
a built system, the built system's reachable graph is the model's under the encoding of
`Core₁`, actions matched by name, at the bound's number of slots and Int range, for any bound the check accepts. `Core₂ₐ` is `Core₁` with guards that
read the parent of the step's row, a child naming it, or a row no key joins, and with
quantifiers that count rows linked down to a row or every row. The proof reduces `Core₂ₐ` to
`Core₁`: it removes those reads from both sides, shows that what remains passes what `Core₁`'s
step lemmas read of the check, and shows that the removed reads hold on the two sides alike.

Code is cited as File.lean::name, relative to `proofs/lean/RdraIsh/Deep/`. Rust paths are relative to
`crates/rdra-ish-core/src/lifecycle/`, and a path that starts with `proofs/` is from the
repository root. The structure follows
[local-check.md](./local-check.md), the proof for `Core₀`. The results of `Core₁` are proved in
[local-check-keys.md](./local-check-keys.md) and cited here by their Lean names.

## The objects

**The model and the built system.** `M`, `β`, `m = β.intMax`, `T`, `ι`, `ν`, `getV` and the
two transition systems are as in [local-check.md](./local-check.md#the-objects). A state of
the model gives each row its existence, its values, and one owner per key (`Core₁`).

**Reads.** A guard of an action is a list of reads, all of which must hold
(`Semantics.lean::Model.guardHolds`). A read `ρ` has a place, a body `φ` (an expression on one
row) and a list of quantifiers `Qs`. Let `s` be the pre-state, `a` an action on entity `i`, `k`
the slot of its row, and `x₀` the row its guard reads: the pre-state row `s.row i k` for an
update or a delete, the created row for a create. For a row `x` at slot `j`, write

  `ok_ρ(j, x)`  :=  `φ(x)` and, for every `q ∈ Qs`, `Count.ok(q.count, N_q(j, x))`,

where `N_q(j, x)` is `State.linkedCount s q j x` (`Semantics.lean::State.linkedCount`): the
number of present rows `y` of entity `q.ent` in `s` with `q.body(y)` that are linked, which is
`y.owners[kk] = some j` for `q.linked = down kk` and always for `q.linked = every`
(`State.linkedCount` also has `up kk`, which compares the reading row's owner with `y`'s slot;
R1 leaves it out of `Core₂ₐ`). `Count.ok`
(`Semantics.lean::Count.ok`) tests at least one (`has`), zero (`none`), or a bound
(`atLeast n`, `atMost n`, `exactly n`). `Model.readHolds` (`Semantics.lean::Model.readHolds`)
reads `ρ` at the places `Core₂ₐ` admits as follows (it also reads `other` and `.along(...)`,
which R1 leaves out) ([semantics.md, D5 and D6](./semantics.md#d5)):

- `param`: `ok_ρ(k, x₀)`;
- `parent kk`: the owner `o = x₀.owners[kk]`; false if `o = none`; if `o = some p`, the row
  `y = s.row π p` of the parent entity `π` of key `kk` is present and `ok_ρ(p, y)`;
- `child c kk`: some `j < |s.rows c|` has `y = s.row c j` present, `y.owners[kk] = some k`, and
  `ok_ρ(j, y)`;
- `free c`: some `j < |s.rows c|` has `y = s.row c j` present and `ok_ρ(j, y)`.

Every row and every count other than `x₀` is read on the pre-state `s`.

**The fragment.** `M` is in `Core₂ₐ` (`Local2.lean::Model.core2a`; `Local2Sound.lean::Core2a` unpacks all
but its key clauses, which reach the proof as `Core₁` of `M₂`, `Local2Rows.lean::core1_M2`): no splits; every action writes one row (`other = none`); no key of
an entity names the entity itself, every key's parent is an entity, and an entity's keys name
distinct parents; every read of an action's guard is at `param`, `parent`, `child` or `free`;
a create reads a parent only on a mandatory key; no quantifier is linked up; every choice guard
reads only `param`, with no quantifier; every copy reads a column of the step's own row; and
no guard reads an `.along(...)` path (`Semantics.lean::Model.pathFree`).

**The built guards.** The build writes each `holds` body as one built guard
(`build/preds/guards.rs::condition_guards`). It puts every atom of the body inside one `any`
per row the body reads that the action does not bind, so a body that reads the step's row and
another row, or two other rows, is one guard, not one per read. A body that reads only one
other row gives one of these guards: a read of the parent of an update's or a delete's row, of
a child, or of a row no key joins, over the present slots of the other entity, through
`TS.eval`'s `any` (`Local2.lean::isParentRead`, `isChildRead`, `isFreeRead`); or a create's
parent read on the param that binds the parent.
Write `ov` for an owner var, `rest` for a list of built predicates, and `[q]` for the slot the
term `index q` names:

- a parent read of an update or a delete: `any pb (and (ov@param 0 == [bound 0] :: rest))`;
- a child read: `any cb (and (ov@bound 0 == [param 0] :: rest))`, or with `next 0` in place of
  `param 0` on a create, which names the same slot;
- a free read: `any fb (and rest)`, of neither shape above;
- a parent read of a create: a guard with a term `slot v (param q)`, `q ≥ 1`, outside its
  quantifiers (`Built.Pred.readsParam1`), which reads the parent the create binds at that param.

A guard of any of these four kinds is an *other-row guard* (`Local2.lean::isOtherRead`). A
quantifier is a built predicate `any`, `all` or `count` (`Local2.lean::isQuantPred`). A param
read with quantifiers is one built guard `and (body ++ quantifiers)`; a read of another row
carries its quantifiers in `rest`.

## What the check establishes

`check2 M T β = true` gives the following facts (R1–R8).

- **R1 (fragment).** `M` is in `Core₂ₐ` and `T` has no clock (`Model.core2a`, `T.clock = false`).
- **R2 (the rest, as Core₁).** Every fact `Core₁`'s step lemmas read of `check1`, for the model without its reads of other rows and without the quantifiers of its reads, and the built actions without their
  other-row guards and quantifiers (`Local2Rows.lean::base_of_check2`; the next section).
- **R3 (parent reads of an update or a delete).** For an action `a` on entity `i` that does not
  create, with built action `b`: the parent reads of `a` and the built guards of `b` of the
  first shape cover each other (`Local2.lean::parentOk`). A read `ρ` at `parent kk` covers the
  guard `any pb (and (ov@param 0 == [bound 0] :: rest))` when (`readsParentAs`): `pb = ι(π)`
  for the parent `π` of key `kk`; `ov` is the owner var of `ι(i)` on `pb`
  (`Local1.lean::ownerVar`); the quantifier-free part of `rest` reads only vars of `pb` at
  binder 0 (`Local2.lean::Built.Pred.boundAt`); the quantifiers in `rest` pair with `ρ`'s at binder 1, linked
  to `bound 0` (R7); and for every value `vals` of `rowVals(π)`, the quantifier-free part of
  `rest`, evaluated on `oneRow` of the present row with values `vals` at binder `[0]`, equals
  `φ` on that row. A create has no guard of this shape.
- **R4 (parent reads of a create).** For a create, its parent reads and the built guards that
  read a param past the row cover each other (`createParentOk`). A read at `parent kk` covers
  a guard `g` when (`readsCreateParentAs`): key `kk` is mandatory; the quantifier-free part of
  `g` (`Built.Pred.split1`) reads only vars of `pb` at param `q_kk`
  (`Built.Pred.paramLocal`), where `q_kk` is one more than the number of mandatory keys before
  `kk` (`Local2.lean::parentParam`); the quantifiers of `g` (`Built.Pred.split2`) pair with
  `ρ`'s at binder 0, linked to `param q_kk` (R7); and for every value of `rowVals(π)`, that part
  evaluated on `oneRow` with every param at slot 0 equals `φ`. An update or a delete has no
  such guard.
- **R5 (child reads).** The child reads of `a` and the built guards of the child shape cover
  each other (`childReadsOk`). A read at `child c kk` covers
  `any cb (and (ov@bound 0 == [ix] :: rest))` when (`readsChildAs`): `cb = ι(c)`; `ov` is the
  owner var of `cb` on `ι` of the parent of key `kk` of `c`; and `rest` is as in R3, read on
  rows of `c`.
- **R6 (free reads).** The free reads of `a` and the built guards of the free shape cover
  each other (`freeReadsOk`). A read at `free c` covers `any fb (and rest)` when
  (`readsFreeAs`): `fb = ι(c)` and `rest` is as in R3, read on rows of `c`.
- **R7 (quantifiers).** `quantsPair(d, tgt, Qs, gs)` asks that the model quantifiers `Qs` and
  the built quantifiers `gs` cover each other under `readsQuantAs(d, tgt)`
  (`Local2.lean::quantsPair`), and have equal lengths. A model quantifier `q` covers a built
  `g` when (`readsQuantAs`): `g` has one of the shapes of `quantShape`, an `any`, an `all` or a
  `count` over `ι(q.ent)` with a link and a body `rest`; its kind tests what `q.count` tests
  (`countAs`: `has` an `any`, `none` an `all`, `atLeast n` a `count ≥ n`, `atMost n` a
  `count ≤ n`, `exactly n` a `count = n`); its link is none for `every`, and for `down kk` the
  comparison `ov@bound d == [tgt]` with `ov` the owner var of `ι(q.ent)` on the parent of key
  `kk`; `rest` reads only vars of `ι(q.ent)` at binder `d`; and on every value of a present row
  `rest` agrees with `q.body`, evaluated on `oneRow` with binders `d + 1` zeros. For the param
  reads, the model's quantifiers pair with the quantifiers (`split2`) of the built guards that
  are not other-row guards, at binder 0, linked to `param 0` or to `next 0` (`quantsOk`).
- **R8 (names).** `M` and `T` have the same number of actions; every built action has a model
  action of its name and every model action a built action of its name, which `actOk2`
  accepts; the built action names are distinct (`check2`, `Local1.lean::namesOk1`).

Here `rowVals(π)` (`Local.lean::rowVals`) is as in `Core₀`: per column, the values of its
domain at `m` if it has a var, else its base value; `oneRow` (`Local.lean::oneRow`) is the built
state with every slot at base but slot 0 of one entity, which holds the encoding of a row.

## The reduction

**Definitions.** `paramAct(a)` (`Local2.lean::paramAct`) is `a` with its reads of other rows
left out and the quantifiers of its param reads emptied. `M₂ = M2 M`
(`Local2Rows.lean::M2`) is `M` with every action `a` replaced by `paramAct(a)`. For a built
action `b`, `dropPR(b)` (`Local2Rows.lean::dropPR`) is `b` with its other-row guards left out
and each other guard `g` replaced by `split1(g)`: for `g = and ps`, `and` of the `ps` that are
not quantifiers; otherwise `g`. `split2(g)` is the quantifiers of `ps` for `g = and ps`, and
none otherwise.

**Lemma B (base).** If `check2 M T β = true`, then `Base1(M₂, T, β)`: `M₂` is in `Core₁`
(`Local2Rows.lean::core1_M2`); the names, entity, var and initial-value facts of `check1` hold
for `M₂` and `T`; and every action `paramAct(a)` of `M₂` has the built action `dropPR(b)` with
`actOk1(M₂, T, m, paramAct(a), dropPR(b))` (`Local2Sound.lean::actOk1_of_actOk2`).

*Proof.* `paramAct` keeps the param reads and drops their quantifiers, so every read of `M₂`
is at `param` without quantifiers; the other clauses of `Model.core1` are clauses of
`Model.core2a` (R1). `M₂` differs from `M` only in guards; the facts `check1` reads of
entities, vars and initial values do not read guards: `initOk1` reads which entities an action
creates, which `paramAct` keeps (`Local2Rows.lean::created_M2`, `initOk1_M2`), and `enc1`, `Inv1`, `varsOk1`,
`keyOk` and `actOk` are unchanged by the passage to `M₂` (`enc1_M2`, `Inv1_M2`). For the actions:
`actOk1` is `keyOk` and `actOk` of `strip`. `keyOk` reads the params, the owner assignments
and the D9 guards (`Local1.lean::isD9`); `dropPR` keeps the params and the effects, and an
other-row guard is never a D9 guard, nor is `split1(g)` unless `g` is (`Local2Rows.lean::isD9_other`,
`isD9_split1`), so `keyOk` of `dropPR(b)` is `keyOk` of `b` (`keyOk_dropPR`). And
`strip(dropPR(b)) = strip2(b)` (`strip_dropPR`), the action `actOk2` passes to `actOk`. ∎

**Lemma G (guard split).** For every built action `b`, binding `P`, pre-state `S` and
successor `t`, all guards of `b` hold iff (i) its other-row guards hold, (ii) the guards of
`dropPR(b)` hold, and (iii) the quantifiers `split2(g)` of its guards `g` that are not other-row
guards hold.

*Proof.* Partition the guards by `isOtherRead` (`Local2Rows.lean::all_partition`). For each
other guard `g`, `g` holds iff `split1(g)` and every member of `split2(g)` hold: for
`g = and ps`, `TS.eval` takes the conjunction of `ps`, which splits into its non-quantifiers
and its quantifiers; otherwise `split2(g)` is empty (`eval_split`, `all_split`). ∎

## The encoding and the invariant

The encoding is `Core₁`'s `enc₁` (`Local1Sound.lean::enc1`): `enc(s)` of `Core₀`, with each
owner var `ov` of child entity `ι(i)` on parent `ι(π)` holding at slot `j` the encoded owner
`encOwner(key, o)` of the owner `o` of row `j` on that key (`Local1Sound.lean::encOwner`,
`ownerAt`): on a mandatory key `some p` as `p`; on an `.optional()` key `none` as `0` and
`some p` as `p + 1`. The built system reads an owner value `v` back as a slot through
`Dom.slotOf` (`Built.lean::Dom.slotOf`): on an optional key `0` as none and `v` as `v - 1`, on a
mandatory key `v` as `v`.

The invariant is `Core₁`'s `Inv₁` (`Local1Sound.lean::Inv1`): for every model entity `i` with
built entity `ι(i)`, `s` has a row list for `i` with one row per slot of `ι(i)`, and every row has no run marks, one
owner per key, a mandatory owner linked, an encoding (`Local.lean::encRow` is defined), values in
`rowVals(i)` when present, base values when not present, and base owners when absent. Neither
`enc₁` nor `Inv₁` reads guards, so they are the same for `M` and `M₂`.

**Lemma O (owner).** Let `Inv₁(s)`, `i` a model entity with built entity `bi`, key `kk` of `i`
with parent `π`, `pb = ι(π)`, `ov` the owner var of `bi` on `pb`, and `j` a slot of `bi`. Then
`ov` has domain `inst pb key.optional`, and for every slot `q`:
`slotOf(getV(enc₁ s, ov, j)) = some q` iff `(s.row i j).owners[kk] = some q`.

*Proof.* The initial-value check of `Core₁` gives `ov` that domain (`initOk1_key`). The value of
`ov` at `j` is `encOwner(key, o)` for the owner `o` of row `j` on the key whose parent is `pb`;
that key is `kk`, as the parents of `i`'s keys are distinct (R1) and the model's entity names
are distinct (`keyIdx_of`), and a row has an owner per key (`Inv₁`). `slotOf ∘ encOwner` is the
identity on `some q`, and maps `none` to none on an optional key; a mandatory owner is never
`none` (`Inv₁`) (`Local1Sound.lean::slotOf_encOwner`). ∎

**Lemma P (present).** Under `Inv₁(s)`, slot `j` of `bi` is present in `enc₁ s` iff
`(s.row i j).ex = present` (`Local2Rows.lean::present_enc1`).

*Proof.* The built test reads the existence var at `j`, which `enc₁` leaves as `enc` sets it,
`encEx` of the row's existence; `encEx` maps present, and only present, to `1`. ∎

## One row of another entity

**Lemma R (one row).** Let `Inv₁(s)`, `i` a model entity with built entity `bi`, `rest` a list
of built predicates that read only vars of `bi` at binder `d`, and suppose that for every
`vals ∈ rowVals(i)`, `rest` evaluated on `oneRow` of the present row `x = (present, vals)`, with
binders `d + 1` zeros, equals `φ(x)`. Then for every binding `P`, successor `t`, binders `B`
of length `d`, and slot `j` of `bi` whose row `y = s.row i j` is present: `rest` holds on
`(enc₁ s, t)` under `P` and binders `B ++ [j]` iff `φ(y)` (`Local2Rows.lean::rest_iff`).

*Proof.* A predicate that reads only vars of `bi` at binder `d` takes the same value on any two
states that agree on those vars at the slots the two binder lists put at `d`, whatever the
binding and the successor (`eval_bound`, by induction on the predicate as Lemma L1 of
`Core₀`). Binder `d` is `j` in `B ++ [j]` and `0` in the list of zeros. The row vars of
`enc₁ s` at `j` are those of `enc s` (`Local1Sound.lean::getV_enc1_row`), and those agree with `oneRow` of
`encRow(y)` at 0 (`LocalSound.lean::enc_agree_oneRow`); `encRow(y)` is defined and
`y.vals ∈ rowVals(i)` by `Inv₁`, as `y` is present. So `rest` on `enc₁ s` is `rest` on that
`oneRow`, which is `φ(present, y.vals)` by hypothesis, and `φ` reads only a row's values
(`Semantics.lean::Expr.eval_vals`), so that is `φ(y)`. ∎

## Quantifiers

**Lemma Q1 (built count).** Let `g` have shape `quantShape(g) = (kind, qb, link, rest)`. For
every `S`, `t`, `P`, `B`, let `c` be the number of slots `j` of `qb` that are present in `S`,
satisfy the link (none: always; `(ov, d, tgt)`: `ov@bound d == [tgt]` under binders `B ++ [j]`)
and satisfy `rest` under `B ++ [j]`. Then `g` holds iff `c ≥ 1` for `any`, `c = 0` for `all`,
and `c op n` for `count op n` (`Local2Quant.lean::quantShape_eval`).

*Proof.* By the six shapes. `any qb (and [L, and rest])` holds iff some present slot satisfies
`L` and `rest`, i.e. `c ≥ 1`. `all qb (not (and rest))` and
`all qb (or [not L, not (and rest)])` hold iff no present slot satisfies the link and
`rest`, i.e. `c = 0`. `count qb (and [L, and rest]) op n` compares exactly that number with `n`
(`TS.eval`). The link `L` is `tt` for every row and `and [ov@bound d == [tgt]]` otherwise. ∎

**Lemma Q2 (one quantifier).** Let `Inv₁(s)`, `readsQuantAs(d, tgt, q, g)`, binders `B` of
length `d`, and `k` the slot `tgt` names under `P` and `B ++ [j]` for every `j`. Then for every
row `x`, `g` holds on `(enc₁ s, t)` under `P` and `B` iff `Count.ok(q.count, N_q(k, x))`
(`Local2Quant.lean::quant_eval`).

*Proof.* By Q1, `g` tests `c` as its kind does. The slots of `ι(q.ent)` are the rows of `q.ent`
(`Inv₁`). Slot by slot (`count_congr`), `j` counts on the built side iff it counts in
`N_q(k, x)`: it is present iff its row is (P); the link holds iff the row is linked to `k`: for
`every` both sides are true, and for `down kk` the built comparison is
`slotOf(ov at j) = some k`, which by Lemma O is `owners[kk] = some k`; and `rest` holds at a
present slot iff `q.body` does on its row (Lemma R, with the agreement R7 asks). The two counts
are therefore equal. `N_q(k, x)` does not read `x`, since `q` is not linked up. `countAs` makes
the kind test what `Count.ok` tests: `c ≥ 1` for `has`, `c = 0` for `none`, `c ≥ n`, `c ≤ n`,
`c = n` for the bounds. ∎

**Lemma Q3 (all quantifiers).** If `quantsPair(d, tgt, Qs, gs)`, then under the hypotheses of
Q2, every `g ∈ gs` holds iff every `q ∈ Qs` has `Count.ok(q.count, N_q(k, x))`
(`Local2Quant.lean::quants_all`).

*Proof.* Each `q` covers some `g` and each `g` is covered by some `q` (R7); apply Q2 to each
pair, in each direction. ∎

## Reads of other rows

In this section `Inv₁(s)` holds, `a` is an action of `M` on entity `i` with built entity `bi`
and built action `b`, `actOk2(a, b)` holds, and `bd` is a binding whose first slot is `k`.

**Lemma RS (rest of a read).** Let `rest` satisfy the conditions R3 puts on it for read `ρ`
on rows of entity `c` (built `cb`). For a present slot `j` of `cb`, `rest` holds on
`(enc₁ s, t)` under `bd` and binders `[j]` iff `ok_ρ(j, s.row c j)`
(`Local2Reads.lean::rest_split`).

*Proof.* Split `rest` into its quantifier-free part and its quantifiers. The first is `φ` by
Lemma R with `d = 0`; the second, at binder 1 linked to `bound 0`, which names `j`, is the
quantifiers of `ρ` counted from `j` by Lemma Q3. ∎

**Lemma RP (parent read).** If `a` does not create, `k` is a slot of `a`'s entity in `s`, and `ρ` at `parent kk` covers the built guard
`g` (R3), then `g` holds on `(enc₁ s, t)` under `bd` iff `Model.readHolds` holds of `ρ` at slot
`k` with `x₀ = s.row i k` (`Local2Reads.lean::parent_read_eval`).

*Proof.* The built guard holds iff some slot `j` of `pb` is present, has
`slotOf(ov at k) = some j`, and satisfies `rest` at `[j]`. By Lemma O the middle condition is
`o = some j` for the owner `o = x₀.owners[kk]`. If `o = none`, no `j` qualifies and the model's
read is false. If `o = some p`, only `j = p` qualifies; by P and RS the built guard holds iff
`p` is a slot of `pb`, row `p` is present, and `ok_ρ(p, s.row π p)`. That is the model's read:
when `p` is past the slots, `s.row π p` is the absent default row and the model's read is
false too. ∎

**Lemma RC (child read).** If `ρ` at `child c kk` covers the built guard `g` (R5), then for every
`x₀`, `g` holds on `(enc₁ s, t)` under `bd` iff `Model.readHolds` holds of `ρ` at slot `k`
(`Local2Reads.lean::child_read_eval`).

*Proof.* Both sides are a disjunction over `j < |s.rows c|`, the slots of `cb` (`Inv₁`). Slot by
slot: present iff present (P); `ov@bound 0 == [ix]`, where `ix` (`param 0` or `next 0`) names
`k`, iff `(s.row c j).owners[kk] = some k` (O); and `rest` iff `ok_ρ(j, s.row c j)` on a
present row (RS). The model's read does not read `x₀`. ∎

**Lemma RF (free read).** If `ρ` at `free c` covers `g` (R6), then for every `x₀`, `g` holds on
`(enc₁ s, t)` under `bd` iff `Model.readHolds` holds of `ρ` (`Local2Reads.lean::free_read_eval`).

*Proof.* As RC, without the owner test. ∎

**Lemma RK (parent read of a create).** Let `a` create, `ρ` at `parent kk` cover the built
guard `g` (R4), `ps ∈ parentChoices(e, s)` (`Local2Rows.lean::parentChoices`: one present slot
of the parent per mandatory key, in key order), and `x₀` a row whose owners are
`fillOwners(e.keys, ps)` (`Local1Sound.lean::fillOwners`: the slots `ps` on the mandatory keys,
in order, and none on the optional ones). Then `g` holds on `(enc₁ s, t)` under `k :: ps` iff
`Model.readHolds` holds of `ρ` at slot `k` with that `x₀` (`Local2Reads.lean::create_parent_eval`).

*Proof.* Key `kk` is mandatory (R4), so its owner in `fillOwners(e.keys, ps)` is `some p` with
`p` the member of `ps` at the index of `kk` among the mandatory keys, a present slot of `π`
(`Local2Rows.lean::fill_param`). That index plus one is `q_kk`, so param `q_kk` of `k :: ps` is
`p`. The model's read is then `ok_ρ(p, s.row π p)`, as row `p` is present. The built guard is
`split1(g)` and `split2(g)` (Lemma G's split, on one guard). `split1(g)` reads only vars of `pb`
at param `q_kk`, so it takes the same value on `enc₁ s` under `k :: ps` as on the `oneRow` of
row `p` with every param at 0 (`eval_param`, as Lemma R), which is `φ(s.row π p)` (R4,
`Expr.eval_vals`). `split2(g)`, at binder 0 linked to `param q_kk`, which names `p`, holds iff
the quantifiers of `ρ` hold counted from `p` (Q3). ∎

For an action `a`, a slot `k` and owners `os`, define (`Local2Sound.lean::nowOf`, `otherCond`,
`quantCond`, `parentCond`, `ownersOf`):

- `now(a, k, os)`: the row `(present, [], os)` if `a` creates, else `s.row i k`;
- `otherCond(a, k, os)`: every read of `a` not at `param` holds of `now(a, k, os)` at slot `k`;
- `quantCond(a, k, x)`: every quantifier `q` of a param read of `a` has
  `Count.ok(q.count, N_q(k, x))`;
- `parentCond(a, k, os)`: `otherCond(a, k, os)` and `quantCond(a, k, now(a, k, os))`;
- `owners(a, e, ps)`: `fillOwners(e.keys, ps)` if `a` creates, else the base owners of `e`.

**Lemma OG (other-row guards).** Let `k < |s.rows i|`, and `ps ∈ parentChoices(e, s)` if `a`
creates. Then the other-row guards of `b` all hold on `(enc₁ s, t)` under `k :: ps` iff
`otherCond(a, k, owners(a, e, ps))` (`Local2Sound.lean::other_guards`).

*Proof.* By R1, every read of `a` not at `param` is at `parent`, `child` or `free`. If every
other-row guard holds: a parent read of an update or a delete is covered by a guard of the
parent shape (R3), whose value is the read's by RP, `now` being `s.row i k`; a parent read of a
create by a guard that reads a param past the row (R4), whose value is the read's by RK, `now`
having owners `fillOwners(e.keys, ps)`; a child read by RC and a free read by RF. Conversely,
an other-row guard is of one of the four kinds; R3–R6 give it a model read it covers, of the
matching place (and a create has no guard of the parent shape, an update or a delete none
reading a param past the row), and the same lemmas equate the two values. ∎

**Lemma QG (quantifiers of param reads).** If `bd` starts with `k`, then for every row `x`, the
quantifiers `split2(g)` of the guards `g` of `b` that are not other-row guards all hold on
`(enc₁ s, t)` under `bd` iff `quantCond(a, k, x)` (`Local2Sound.lean::quant_guards`).

*Proof.* R7 (`quantsOk`) pairs them at binder 0 linked to `param 0` or `next 0`; both name
`bd[0] = k`. Apply Q3. ∎

## The steps of the model

**Lemma V1 (param reads).** A list of reads at `param` holds of `x` at slot `k` iff the same
reads with their quantifiers dropped hold and every quantifier `q` of them has
`Count.ok(q.count, N_q(k, x))` (`Local2Sound.lean::param_split`).

*Proof.* `Model.readHolds` of a param read is `φ(x)` and its quantifiers. ∎

**Lemma V2 (what other reads see of the row).** A quantifier not linked up does not read the
row it counts from: `N_q(k, x) = N_q(k, x')` (`Local2Sound.lean::linkedCount_row`). A read
neither at `param` nor on an `.along(...)` path reads of `x₀` only its owners
(`readHolds_owners`).

*Proof.* By the definitions in [The objects](#the-objects): the link `down kk` reads the counted
row's owners and `every` reads nothing; `parent` reads `x₀.owners`, `child` reads the slot `k` and
rows of `s`, and `free` reads rows of `s`
only; and `other` reads only the other row it is given (`Semantics.lean::Model.readHolds`). ∎

**Lemma V3 (post split).** For an action `a` of `M` on an entity `e`, a slot `k`, owners `os`,
and any copy reader: the rows `Act.post` leaves for `a` from `s.row i k`, with `holds` the
model's guard at slot `k`, are those it leaves for `paramAct(a)` if `parentCond(a, k, os)`,
and none otherwise (`Local2Sound.lean::post_split`).

*Proof.* `Act.post` (`Semantics.lean::Act.post`) tests the action's guard once per candidate
row on the row the guard reads: the pre-state row for an update or a delete, the post-state
row for a create, whose owners are `os` (only values change in a pick). The choice guards are
the same in `a` and `paramAct(a)`. For such a row `x`, `a`'s guard holds iff `paramAct(a)`'s does
and `parentCond(a, k, os)`: split the reads into param reads and the others; the param reads
split by V1 into `paramAct(a)`'s guard and the quantifiers, which by V2 hold iff
`quantCond(a, k, now(a, k, os))`; the others, by V2, read `x` only through its owners, which
are those of `now(a, k, os)`, so they hold iff `otherCond(a, k, os)`. `parentCond` does not
depend on the candidate, so it factors out of the filter: every candidate passes or none
does. ∎

**Lemma V4.** In V3 the guard and the copy reader may be taken as `Core₀`'s: the rows are those
of `paramAct(a)` with `rowHolds` and no copy reader, if `parentCond(a, k, os)`, and none
otherwise (`Local2Sound.lean::post_core2a`).

*Proof.* Every read of `paramAct(a)`'s guard and of its choice guards is at `param` with no
quantifier (R1), where the model's guard is `rowHolds` (`LocalSound.lean::guardHolds_row`); every
copy reads the step's own row, so the parent's copy reader is not called (`post_parent_congr`,
under `OwnCopies`). ∎

**Lemma S1 (Core₂ₐ).** For `s`, `t` and an action index `j`: `s` has a successor `t` by a step
labelled with action `j` iff, for `a = M.acts[j]` on entity `i` of `e`, there are a slot
`k ∈ a.slots s`, with `Model.deleteOk(s, i, k)` if `a` deletes, owners
`os ∈ paramAct(a).ownerChoices(e, s)` with `parentCond(a, k, os)`, and a row `r` of
`Act.post` for `paramAct(a)` with `rowHolds` from `s.row i k`, with `t = s.put i k r`
(`Local2Sound.lean::succ_core2a_label`).

*Proof.* `M` has no splits and no paths (R1), so `Model.succ` is `Model.succActs`
(`Semantics.lean::Model.succ_pathFree`); `a.other = none`, so its steps
are the slots, owner choices and rows of `Act.post` with the model's guard, which V4 rewrites.
The owner choices of `a` and `paramAct(a)` are the same: they differ only when, on a create, an
`.optional()` key's parent is read (`Semantics.lean::Act.readsParent`, `Act.ownerChoices`); a create reads a
parent only on a mandatory key (R1), so its guard has no read of a parent on an optional key,
and `paramAct` changes only the guard, so `Act.readsParent` agrees on every optional key
(`Local2Sound.lean::readsParent_paramAct`). ∎

In particular every step of `M` is a step of `M₂` with the same label (`paramAct(a)` is
`M₂.acts[j]`).

## One action

**Lemma A1 (a step with a condition).** (`Local2Sound.lean::act_step1Q`.) Let `Base1(M', T, β)`,
`Inv₁(s)`, `a'` an action of `M'` on `e` with `actOk1(a', b')`, `Q` a condition on a built
successor and a binding, and `Q'` a condition on a slot and owners, such that
`Q(t, k :: ps) = Q'(k, owners(a', e, ps))` for every `t`, every `k ∈ a'.slots s`, and every
`ps` in `parentChoices(e, s)` if `a'` creates, `ps = []` if not. Then the successors of `b'` from
`enc₁ s` on which `b'`'s guards and `Q` hold are exactly the states `enc₁(s.put i k r)` for
`k ∈ a'.slots s` (with `deleteOk` on a delete), `os ∈ a'.ownerChoices(e, s)` with `Q'(k, os)`,
and `r` a row of `Act.post` for `a'` with owners `os`.

*Proof.* The bindings of `b'` are `k :: ps` for `k` a candidate of the row param, which are the
slots `a'.slots s` (`Local1Sound.lean::candidates_row`), and, on a create, `ps` one candidate per
parent param, the present slots of each mandatory key's parent in key order
(`keyOk_create`, `candidates_parent`): `ps ∈ parentChoices(e, s)`; an update or a delete has
no param past its row. On the model side the owner choices of a create are
`fillOwners(e.keys, ps)` for `ps ∈ parentChoices(e, s)` (`ownerChoices_create`), and the base
owners otherwise, which is `owners(a', e, ps)` in both cases. For one binding, `Core₁`'s
`Local1Sound.lean::bind_step1` equates the built successors passing `b'`'s guards with the
model's rows (and the D9 condition). `Q` is `Q'` at that binding by hypothesis, so filtering
both sides by it keeps the correspondence. ∎

**Lemma A2 (one action of Core₂ₐ).** Let `Inv₁(s)`, `a ∈ M.acts` and `actOk2(a, b)`. Then the
successors of `b` from `enc₁ s` (all guards holding) are exactly the states
`enc₁(s.put i k r)` for `k ∈ a.slots s` (with `deleteOk` on a delete),
`os ∈ paramAct(a).ownerChoices(e, s)` with `parentCond(a, k, os)`, and `r` a row of `Act.post`
for `paramAct(a)` with `rowHolds` and owners `os` (`Local2Sound.lean::act_step2`).

*Proof.* `dropPR(b)` has `b`'s params and effects, and by Lemma G `b`'s guards hold iff
`dropPR(b)`'s do and `Q` does, where `Q` is the conjunction of the other-row guards and of the
quantifiers of the other guards. Apply A1 to `M' = M₂`, `a' = paramAct(a)`, `b' = dropPR(b)`
(Lemma B gives `Base1` and `actOk1`) with `Q' = parentCond(a, ·, ·)`. Its hypothesis holds: at
`k ∈ a.slots s` (so `k < |s.rows i|`) and an admitted `ps`, `Q(t, k :: ps)` is
`otherCond(a, k, owners(a, e, ps))` by OG and `quantCond(a, k, now(a, k, owners(a, e, ps)))` by
QG, which is `parentCond(a, k, owners(a, e, ps))`. `M₂`'s `deleteOk` is `M`'s. ∎

## The theorem

**Theorem.** If `check2 M T β = true`, then

1. a built state is reachable in `T` iff it is `enc₁ s` for a state `s` reachable in
   `Model.lts M β`;
2. for every reachable `s`, every action name `n` and every built state `t`: `enc₁ s` has a
   step to `t` by the built action named `n` iff `s` has a step by the model action named `n`
   to some `t₀` with `t = enc₁ t₀`;
3. `enc₁` is injective on the reachable states of `Model.lts M β`.

Points 1 and 2 are `Local2Sound.lean::check2_sound`, stated over `builtLts T`, `Model.lts M β`
(reachability) and `namedLts M β` (each step labelled by its action's name); point 3 completes
`Local2Inj.lean::check2_iso`. So the reachable graphs are isomorphic under `enc₁`, actions
matched by name, at the bound's number of slots and Int range.

*Proof of the step (`Local2Sound.lean::succ_enc2`).* Let `Inv₁(s)`. A built step by action `j` named `n` is a
successor of `b = T.acts[j]` from `enc₁ s`. By R8 `b` is the built action `actOk2` accepts for
the model action `a` of name `n`, as the built names are distinct. By A2 its successors are
the `enc₁(s.put i k r)` with `k`, `os`, `r` as there, and by S1 these `s.put i k r` are exactly
the successors of `s` by `a`. Conversely, a model step by `a` is, by S1, such a `k`, `os`, `r`,
and A2 gives the built step by the built action of `a`'s name (R8). ∎

*Proof of the invariant (`inv_succ2`).* By S1, every step of `M` is a step of `M₂`, and `Core₁`'s
`Local1Sound.lean::inv_succ1` keeps `Inv₁` along steps of `M₂` under `Base1(M₂)` (Lemma B).
`Inv₁` holds of the initial states (`Local1Init.lean::inv_init1`), as `M₂` has the initial
states of `M` (`Local2Sound.lean::inits_M2`: `paramAct` keeps which entities are created, and the starts read
nothing else). So `Inv₁` holds of every reachable state (`inv_reach2`). ∎

*Proof of 1 and 2.* The built initial states are the encodings of the initial states of `M₂`
(`Local1Init.lean::inits_enc1_of`, under Lemma B), which are those of `M`. Point 2 is the step
above at a reachable `s`, where `Inv₁(s)` holds. Point 1 follows by induction on reachability
in each direction: a built initial state is `enc₁` of a model one; a built step from `enc₁ s`
is `enc₁` of a model step from `s` (2); and a model step from a reachable `s` by action `a`
gives the built step by the action of `a`'s name. ∎

*Proof of 3.* `Core₁`'s `Local1Inj.lean::enc1_inj` gives injectivity on states satisfying
`Inv₁` with one row list per model entity, under `Base1`; it reads nothing of the guards, so
`Base1(M₂)` serves. Reachable states satisfy `Inv₁` (above) and have one row list per entity:
the initial ones (`Local1Init.lean::length_init`), and `State.put` keeps the length
(`Local2Inj.lean::length_reach2`). ∎

## The Lean proof

`Local2Sound.lean::check2_sound` proves points 1 and 2 of the theorem and
`Local2Inj.lean::check2_iso` adds point 3, without `sorry` and on Lean's standard axioms
(`proofs/lean/CheckAxioms.lean`). The lemmas map to Lean as follows.

| Prose | Lean |
|---|---|
| R1 | `Local2Sound.lean::Core2a`, `Core2a.of`, `Local2Inj.lean::core2a_of_check2` |
| R2, Lemma B | `Local2Rows.lean::base_of_check2`, `core1_M2`, `keyOk_dropPR`, `strip_dropPR`, `initOk1_M2`, `Local2Sound.lean::actOk1_of_actOk2` |
| R3–R8 | `Local2.lean::parentOk`, `createParentOk`, `childReadsOk`, `freeReadsOk`, `quantsOk`, `quantsPair`, `readsQuantAs`, `check2`; unpacked in `Local2Sound.lean::check2_parts`, `act_step2`, `other_guards` |
| Lemma G | `Local2Rows.lean::eval_split`, `all_split`, `all_partition` |
| Lemma O | `Local2Rows.lean::owner_cmp`, with `Local1Sound.lean::slotOf_encOwner` |
| Lemma P | `Local2Rows.lean::present_enc1` |
| Lemma R | `Local2Rows.lean::rest_iff`, `eval_bound` |
| Q1 | `Local2Quant.lean::quantShape_eval` |
| Q2 | `Local2Quant.lean::quant_eval`, `count_congr` |
| Q3 | `Local2Quant.lean::quants_all` |
| RS | `Local2Reads.lean::rest_split` |
| RP | `Local2Reads.lean::parent_read_eval` |
| RC | `Local2Reads.lean::child_read_eval` |
| RF | `Local2Reads.lean::free_read_eval` |
| RK | `Local2Reads.lean::create_parent_eval`, `Local2Rows.lean::fill_param`, `eval_param` |
| OG | `Local2Sound.lean::other_guards` |
| QG | `Local2Sound.lean::quant_guards` |
| V1 | `Local2Sound.lean::param_split` |
| V2 | `Local2Sound.lean::linkedCount_row`, `readHolds_owners` |
| V3 | `Local2Sound.lean::post_split` |
| V4 | `Local2Sound.lean::post_core2a` |
| S1 | `Local2Sound.lean::succ_core2a_label`, `readsParent_paramAct` |
| A1 | `Local2Sound.lean::act_step1Q`, with `Local1Sound.lean::bind_step1` |
| A2 | `Local2Sound.lean::act_step2` |
| The step | `Local2Sound.lean::succ_enc2` |
| The invariant | `Local2Sound.lean::inv_succ2`, `inv_reach2`, `inits_M2`, with `Local1Sound.lean::inv_succ1`, `Local1Init.lean::inv_init1` |
| The theorem, 1 and 2 | `Local2Sound.lean::check2_sound`, with `Local1Init.lean::inits_enc1_of` |
| The theorem, 3 | `Local2Inj.lean::check2_iso`, `length_reach2`, with `Local1Inj.lean::enc1_inj` |

`Base1` (`Local1Sound.lean::Base1`) is what `Core₁`'s step lemmas read of `check1`: `check1`'s
facts without the lookup of the built action by name, without a model action of each built
action's name, and without the facts that `T` has no clock and as many actions as `M`. The reduction rests on it: `Core₂ₐ`
proves no row step of its own, and every lemma of `Core₁` it calls that reads `Base1`
(among them `bind_step1`, `candidates_row`, `inv_succ1`, `Local1Init.lean::inits_enc1_of`,
`Local1Inj.lean::enc1_inj`) is called on `M₂`.

## What the proof assumes

- **The model of the step.** As for `Core₀` ([local-check.md](./local-check.md#what-the-proof-assumes)):
  the theorem is about `TS.succ`, `TS.eval` and `TS.inits`, the Lean model of the explorer's step
  and initial states. That a
  built quantifier ranges over the slots present in the pre-state, appending the slot as the
  next binder, is that model's reading (`Built.lean::TS.eval`), tested by `deep-compile-check`,
  not proved of the Rust code.
- **The dump.** As for `Core₀`.
- **Cover, not bijection.** The check calls the pairing of reads and built guards, and of
  quantifiers, one for one; it tests equal lengths and that each side covers the other. The
  proof reads only the covering: a guard is a conjunction, so a read covered twice, or a
  built guard covering two equal reads, changes nothing. The length test is not used.
- **The key of a child read or of a quantifier.** `readsChildAs` and `readsQuantAs` take the
  owner var of the named key, and do not check that the key's parent is the entity of the row
  the read is linked to. Both sides compare the same owner with the same slot number (Lemmas
  O, RC, Q2), so they agree whatever that parent is; the front end makes the key name the
  entity of that row (D6), and the proof does not need it.
- **Reads on the pre-state.** Every read of another row and every count is evaluated on the
  pre-state, as the model's semantics gives it (D6) and as `TS.eval` reads quantifier bodies
  that read only bound slots (`Built.Pred.boundAt`). A guard that compared another row with
  the successor would fail R3–R7, which ask for bound or param reads alone.
- **Out of scope.** Choice guards and copies on other rows (a copy from the parent's column), a create's read of an `.optional()`
  parent, and quantifiers linked up are outside `Core₂ₐ` (R1); `Model.core2a` rejects them.
