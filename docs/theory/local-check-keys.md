# The local check of Core₁: a built system with keys has its model's transitions

<!-- derived-from ../design/lean-deep-compile.md -->
<!-- derived-from ./local-check.md -->

This document describes main at `9206ab02`.

This document proves, in prose, the soundness of the local check of the fragment `Core₁`
(`Local1.lean::check1`), which [lean-deep-compile.md](../design/lean-deep-compile.md) states in
its section "Core₁: keys". It is the next chapter of
[local-check.md](./local-check.md), the proof for `Core₀`. It reuses that proof for the row
part of each action and adds the parts that keys bring: an owner per child row, a parent bound
on a create (D7), owners kept by an update or a delete (D8), and the delete guard of D9. A
citation such as "Core₀'s L3" names a lemma of local-check.md. The Lean proof follows this one
lemma by lemma.

Code is cited as File.lean::name, relative to `proofs/lean/RdraIsh/Deep/`; a path that starts
with `proofs/` is from the repository root.

## Contents

1. [The objects](#the-objects)
2. [What the check establishes](#what-the-check-establishes)
3. [The encoding](#the-encoding)
4. [The invariant](#the-invariant)
5. [The steps of the model](#the-steps-of-the-model)
6. [An action and its row part](#an-action-and-its-row-part)
7. [The delete guard](#the-delete-guard)
8. [The owners after a step](#the-owners-after-a-step)
9. [One binding, one action](#one-binding-one-action)
10. [The initial states](#the-initial-states)
11. [The theorem](#the-theorem)
12. [The Lean proof](#the-lean-proof)
13. [What the proof assumes](#what-the-proof-assumes)

## The objects

The model `M`, the bound `β`, the built system `T`, its states, `getV` and `setV`, and the
maps `ι(i)` and `ν(i, c)` are as in [Core₀'s objects](./local-check.md#the-objects). `m` is
`β.intMax`. `E(i)` are the row vars of entity `i`: the existence var of `ι(i)` and its column
vars.

**Keys.** Entity `i` has keys `κ_0, …, κ_{n-1}` (`e.keys`, in declaration order). Key `κ_q`
names a parent entity `π(κ_q)` and carries the flags `optional`, `restricts`, `unique` and
`minOne`. A model row `r` has one owner per key, `r.ow[q]`: `none` (unlinked) or `some p`, a
slot of the parent. The base owner of a key (D3, `Key.base`) is `none` under `.optional()` and
`some 0` otherwise; `baseOw(i)` is the list of base owners (`Ent.baseOwners`). A key is
*mandatory* when it is not `.optional()`. `mand(i)` is the list of mandatory keys of `i` in key
order, and `rank(q)` is the number of mandatory keys before `κ_q` (`Local1Sound.lean::rank`),
so a mandatory `κ_q` is entry `rank(q)` of `mand(i)`.

**Owner vars.** A built var of kind `owner c p` holds, at slot `k` of the child built entity
`c`, the owner of that slot on its key to built entity `p`. `ω(i, q)` is the owner var of
`ι(i)` on its key to `ι(π(κ_q))` (`Local1.lean::ownerVar`). Its domain is `inst p o` for a
parent built entity `p` and a flag `o`; `slotOf` reads a value `v` of it as the parent slot `v`
when `o` is false, and as `none` for `0` and slot `v − 1` otherwise (`Built.lean::Dom.slotOf`).

**The D9 guard.** For a child built entity `c` and an owner var `w`, `D9(c, w)` is the built
guard `all c (not (slot w (bound 0) == index (param 0)))`: every present slot `j` of `c`
holds in `w` a value whose `slotOf` is not the slot of param 0 (`Local1.lean::isD9` recognises
it).

**Stripping.** For a built action `b`, its *row part* `b°` (`Local1.lean::strip`) keeps the
first param, the guards that are not of the D9 shape, and the effects that are not owner
assignments. An *owner assignment* (`isOwnerAssign`) is an effect `assign v 0 (param q)` or
`assign v 0 (lit 0)` whose var `v` is an owner var.

## What the check establishes

`check1 M T β = true` gives the following facts (K1–K8). `Local1Sound.lean::Checked1.of`
unpacks them.

- **K1 (fragment).** `M` is in `Core₁` (`Model.core1`): no splits; every action on one entity;
  every guard and choice guard reads only the step's row, with no quantifier; a copy reads only
  a column of the step's own row; no guard reads an `.along(...)` path (`Model.pathFree`). No key
  goes from an entity to itself, every key's parent is an entity, and an entity has at most one
  key to a given parent. `T` has no clock.
- **K2 (names and vars).** `namesOk` holds as in Core₀'s C2–C6, and there is at most one owner
  var per pair (child, parent) (`namesOk1`). The model's entity names and each entity's column
  names are distinct. Every built var is an existence var or a column var as in Core₀'s C4,
  or an owner var `owner c p` whose child's model entity has a key whose parent has `p`'s name
  (`varsOk1`). So `ι` is a bijection, and `ω(i, q)`, when it exists, is the one owner var of
  its pair. As an entity has at most one key per parent (K1), distinct keys of `i` have
  distinct owner vars.
- **K3 (initial values).** For every entity `i`: `ι(i)` has `β.slots i` slots and is
  pre-existing iff no action creates `i`; the base values of `i` are a row of `V(i)`; and the
  columns are as Core₀'s C5, except that a variation column may lack a var only on a created
  entity (`initOk1`). For each key `κ_q` (`ownerStartOk`), `ω(i, q)` exists, has domain
  `inst ι(π(κ_q)) κ_q.optional`, and starts
  - at base with base value `0` when `i` is created, or `κ_q` is optional and its parent is
    created;
  - otherwise at `identity` when `κ_q` is `unique` or `minOne`;
  - otherwise at `any`.

  A column var starts at base, except the var of a variation column of a pre-existing entity,
  which starts at `any`, and whose domain's values are the encodings of the variation's values,
  in order (`varStartOk`: `encVal` maps the list of values onto `0, …, size − 1`). Every other
  var starts at base.
- **K4 (actions).** Core₀'s C6: actions correspond one to one by name.
- **K5 (row part).** For each action `a` on `i` with built action `b`, Core₀'s check
  `actOk` accepts `a` and `b°` (`Local1.lean::actOk1`). So `b°` satisfies Core₀'s C7 (one
  param, of `ι(i)`, role `new` on a create and `existing` otherwise; row-local guards and
  effects on `E(i)`), C8 (rows agree) and C9 (closure).
- **K6 (key part of a create).** If `a` creates (`keyOk`): `b` has `1 + |mand(i)|` params;
  param `j + 1` is `⟨ι(π(κ)), parent⟩` for the `j`-th key `κ` of `mand(i)`; the owner
  assignments of `b` from a param are, in order, exactly `assign ω(i, q_j) 0 (param (j + 1))`
  for the `j`-th mandatory key `κ_{q_j}`; every other owner assignment is
  `assign ω(i, q) 0 (lit 0)` for an optional `κ_q`, and appears once.
- **K7 (key part of an update or a delete).** Otherwise `b` has no param past the first and
  no owner assignment. With K5 this means no effect of `b` names an owner var: an effect `b°`
  keeps names only vars of `E(i)`.
- **K8 (D9 guards).** Let `R(a)` be the pairs `(c, q)` of an entity `c` and a key `κ_q` of `c`
  with parent `a.ent` that restricts, when `a` deletes, and empty otherwise. Then each pair of
  `R(a)` has a built child `ι(c)` and an owner var `ω(c, q)`, and the guards of `b` of the D9
  shape are, as a set and in number, the guards `D9(ι(c), ω(c, q))` for `(c, q) ∈ R(a)`.

## The encoding

**Owners.** For a key `κ` and an owner `o`, `encOwner_κ(o)` (`Local1Sound.lean::encOwner`) is
`0` for `none`, and for `some p` it is `p` on a mandatory key and `p + 1` on an optional one.
This is how the built domain `inst _ κ.optional` holds a parent slot.

**Lemma O1 (owner read).** Let `w` have domain `inst p κ.optional` and `o` an owner, linked
if `κ` is mandatory. Then `slotOf(encOwner_κ(o)) = some j` iff `o = some j`.

*Proof.* Optional: `none` encodes to `0`, which `slotOf` reads as `none`, and `some p` to
`p + 1`, read as `some p`. Mandatory: `o = some p` encodes to `p`, read as `some p`. ∎
(`Local1Sound.lean::slotOf_encOwner`. On a mandatory key `none` would encode to `0` and read
as slot 0, which is why the invariant asks a mandatory owner to be linked.)

**States.** For a model state `s`, `enc1(s)` (`Local1Sound.lean::enc1`) is `enc(s)` (Core₀'s
`enc`, which gives every owner var its base value) with each owner var replaced, at each
slot `k` of its child, by the owner of that row: `ω(i, q)` at slot `k` holds
`encOwner_{κ_q}((s.row i k).ow[q])` (`ownerAt`). An owner var whose child has no key to its
parent keeps its base value; K2 leaves none. Write `Ov_s` for this overlay
(`zmap (ownerCols s)`), so `enc1(s) = Ov_s(enc(s))`.

Two facts about `Ov_s` are used throughout. It leaves every row var as it is, at every slot
(`ownerCols_row`, `getV_enc1_row`). And it commutes with setting a row var: setting an
existence or column var and then overlaying gives the same state as overlaying and then
setting it (`rowComm_ovl`).

## The invariant

`Inv1(s)` (`Local1Sound.lean::Inv1`): for every model entity `i` with key list `κ`, `s` has a
row list for `i` with `β.slots i` rows, and each row `r` of it

1. has no run marks and one owner per key;
2. has a linked owner `r.ow[q]` on every mandatory key `κ_q`;
3. has an encoding (Core₀'s `encRow`, which reads the existence and the values);
4. holds values of `V(i)` when present, and the base values when not present;
5. holds the base owners `baseOw(i)` when absent.

Clauses 3 and 4 are Core₀'s `Inv`. Clause 2 makes O1 apply to every owner var. Clause 5 is
what a create reads of the row it fills: the owners of an optional key it leaves alone.
I0 and I1₁ below show that `Inv1` holds on every reachable state.

## The steps of the model

**Lemma R1 (owners apart from the row).** For an action `a` of `M` on `i` with entity `e`, a
row `r` and owners `os`,
`Act.post a m e rowHolds _ os r` is the list `Act.post a m e rowHolds _ [] ⟨r.ex, r.vals⟩` with
each row's owners set to `os` and its run marks to `[]` when `a` creates, and to `r`'s owners
and run marks otherwise.

*Proof.* `rowHolds` reads a row's values only (`rowHolds_vals`), and so do `Write.options` and
the variation forks, and an own copy reads a column of the row (K1). The parent reader is never
called, as no copy reads a parent. So the rows `Act.post` computes do not depend on the owners
it starts from. A create starts from `⟨present, baseVals, os⟩`; an update starts from `r` and
keeps its owners and marks; a delete returns `⟨deleted, baseVals, r.owners, r.runs⟩`. ∎
(`Local1Sound.lean::post_owners`.)

**Lemma S1₁.** `(l, t) ∈ Model.succ M m s` with `l.act = j` iff, for `a` the `j`-th action, on
entity `i`, there are a slot `k ∈ Act.slots a s`, the condition `Model.deleteOk s i k` when `a`
deletes, an owner choice `os ∈ Act.ownerChoices a e s`, and a row
`r ∈ Act.post a m e rowHolds _ os (s.row i k)` with `t = s.put i k r`.

*Proof.* As Core₀'s S1: no splits and no other row (K1), so only `Model.succActs` contributes;
a read of a guard is at `place = param` with no quantifier, so `Model.guardHolds` is
`rowHolds`; the copy reader is never called. What changes is that `deleteOk` and the owner
choices are no longer trivial; they are kept as they are. ∎
(`Local1Sound.lean::succ_core1_label`.)

**Lemma S2₁ (owner choices).** For a create, `Act.ownerChoices a e s` is the list of
`fill(ps)` for `ps` in the product, over the keys `κ` of `mand(i)` in order, of the present
slots of `π(κ)`. Here `fill(ps)` (`fillOwners`) gives the `j`-th mandatory key `some ps[j]` and
every optional key `none`. For an update or a delete it is `[baseOw(i)]`.

*Proof.* `Act.ownerChoices` of a create is the product over all keys of: `[none]` on an
optional key the action does not read the parent of, and the present parent slots otherwise. In
`Core₁` no action reads a parent: every read is at `param`, and every copy reads the step's own
row (`readsParent_core1`). A product whose factor at each optional key is `[none]` is the product
over the mandatory keys, each element padded with `none` at the optional positions; this is an
induction on the key list (`cartesian_fill`). ∎ (`ownerChoices_create`.)

For an update or a delete the owner choice is not read: by R1 the successors keep the row's
owners.

## An action and its row part

Fix an action `a` on `i` with built action `b` (K4), and let `O` be the owner assignments of
`b`, in order. For a binding `bd` and a slot `k`, `set_O(bd, k)` (`setOwners`) applies them in
order to a built state: `assign v 0 rhs` sets `v` at slot `k` to `x` for `rhs = lit x`, and to
`bd[q]` for `rhs = param q`, plus one when `v`'s domain is `inst _ true`. This is what
`TS.effStep` writes for that effect when `bd[0] = k`.

**Lemma B1 (owners after the row).** For every built state `S` and binding `bd` with `bd[0] = k`,
`TS.effects b bd S = [set_O(bd, k)(t) | t ← TS.effects b° [k] S]`.

*Proof.* `TS.effects` folds the effects over `(t, del, ch)` from `(S, [], [])`, then applies the
deletes, then one state per pick of the choices. Every effect of `b` is an owner assignment or
an effect of `b°`, which is row-local on param 0 (K5, Core₀'s C7). An owner assignment names an
owner var, which is neither an existence nor a column var (K2; `ownerEff_of`). We show by
induction on the effect list that folding `b`'s effects from `(set_P(t), del, ch)`, for a prefix
`P` of owner assignments already met, gives `set_{P ++ P'}` of the fold of `b°`'s effects, with
the same `del` and `ch`, where `P'` are the owner assignments of the rest.

- An owner assignment writes a var no row effect writes, at slot `k`; it appends nothing to
  `del` or `ch`. So it moves into the deferred list (`fold_owners`).
- A row effect of `b` steps as the same effect of `b°` under `[k]`: both bind param 0 to `k`
  (`effStep_strip`). It writes a row var of `E(i)`, and a transition reads the pre-state `S`,
  not the accumulator. So it commutes with setting an owner var (`effStep_setV`,
  `effStep_setOwners`).

The deletes set the existence var and the column vars of `ι(i)` at `k` (`delStep`), and each
pick sets a column var of `ι(i)` at `k` (Core₀'s C7, `fold_inv`). Neither touches an owner var,
so both commute with `set_O(bd, k)` (`delStep_setOwners`, `applyPick_setOwners`). ∎
(`Local1Sound.lean::effects_owners`.)

**Lemma B2 (the overlay commutes).** Let `F` map built states to built states, commute with
setting any existence or column var, and leave their values as they are. Then for a row-local
action, in particular `b°`, `TS.effects b° bd (F S) = [F(t) | t ← TS.effects b° bd S]`.

*Proof.* Every write of a row-local effect, of a delete and of a pick is a `setV` of a row var,
and every read (the source of a transition) is a `getV` of a row var of the pre-state. Under
`F` both are unchanged, so the fold, the deletes and the picks commute with `F` step by step
(`effStep_comm`, `fold_comm`, `delStep_comm`, `applyPick_comm`). ∎
(`Local1Sound.lean::effects_comm`.)

With `F = Ov_s`, B1 and B2 give, for every binding `k :: ps`:
`TS.effects b (k :: ps) (enc1 s) = [set_O(k :: ps, k)(Ov_s(t₀)) | t₀ ← TS.effects b° [k] (enc s)]`.

## The delete guard

**Lemma G1 (one D9 guard).** Let `Inv1(s)`, and let `κ_q` be a key of entity `c` with parent
`p`, `w = ω(c, q)`. For every successor `t` and binding `bd` with `bd[0] = k`,
`D9(ι(c), w)` holds on `(enc1 s, t)` iff every row `r` of `c` in `s` is not present or has
`r.ow[q] ≠ some k`.

*Proof.* `TS.eval` reads `all ι(c) body` as: for every slot `j < slots(ι(c))`, `j` is not present
or `body` holds with `j` bound. By `Inv1`, `c` has `slots(ι(c))` rows. Slot `j` is present in
`enc1 s` iff the existence var holds `1` there, as `Ov_s` keeps it, iff `s.row c j` is present
(`encEx`). The operand `slot w (bound 0)` is the value of `w` at slot `j`, which is
`encOwner_{κ_q}((s.row c j).ow[q])` by definition of `enc1`, with `w`'s domain
`inst ι(p) κ_q.optional` (K3). `compareOps` compares such a value `v` with the slot `k` of
param 0 as `slotOf(v) = some k`. By O1, since a mandatory owner is linked (`Inv1` clause 2),
this holds iff `(s.row c j).ow[q] = some k`. ∎ (`Local1Sound.lean::d9_eval`, `d9_key`.)

**Lemma G2 (the D9 guards).** Let `Inv1(s)`. All guards of `b` of the D9 shape hold on
`(enc1 s, t)` under `bd` iff, when `a` deletes, `Model.deleteOk s i bd[0]` holds.

*Proof.* `Model.deleteOk s i k` is the conjunction, over every entity `c` and key `κ_q` of `c`
whose parent is `i` and that restricts, of the condition G1 reads. Those pairs are `R(a)` when
`a` deletes. By K8 the D9 guards of `b` are, as a set, the guards `D9(ι(c), ω(c, q))` for
`(c, q) ∈ R(a)`, so their conjunction is the conjunction of G1's right sides over `R(a)`.
Matching a guard to its pair needs the key of `c` whose owner var is `ω(c, q)`: it is `κ_q`,
as `c` has one key to `i` (K1) and that key one owner var (K2) (`keyIdx_of`). When `a` does not
delete, `R(a)` is empty and `b` has no guard of the D9 shape. ∎ (`Local1Sound.lean::d9_iff`.)

**Lemma G3 (guards split).** Let `Inv1(s)`, `t₀` a built state and `t` a built state that
agrees with `t₀` on the row vars of `ι(i)` at slot `k`. Then all guards of `b` hold on
`(enc1 s, t)` under `k :: ps` iff all guards of `b°` hold on `(enc s, t₀)` under `[k]`, and,
when `a` deletes, `Model.deleteOk s i k`.

*Proof.* The guards of `b` are those of `b°` and those of the D9 shape. A guard of `b°` is
row-local (K5): it reads param 0 alone, so `k :: ps` and `[k]` read alike (`eval_params`), and
it reads only row vars of `ι(i)` at slot `k` of the pre-state and the successor. The pre-states
`enc1 s` and `enc s` agree on row vars, and `t`, `t₀` on those at `k` by hypothesis, so
Core₀'s L1 gives equal values. The D9 guards are G2. ∎ (`Local1Sound.lean::guards_split`.)

G3 applies to `t = set_O(k :: ps, k)(Ov_s(t₀))`: neither `set_O` nor `Ov_s` writes a row var.

## The owners after a step

**Lemma W1 (owner slots).** Let `Inv1(s)`, `k ∈ Act.slots a s`, `r₀` a row and `r` the row `r₀`
with owners `os` and run marks as R1 gives them, where `os = fill(ps)` with
`|ps| = |mand(i)|` when `a` creates, and `os` is the owners of `s.row i k` otherwise. Then
`set_O(k :: ps, k)(Ov_s(enc(s.put i k r₀))) = enc1(s.put i k r)`.

*Proof.* `enc` reads only a row's existence and values (`enc_ev`), and `r₀`, `r` share both, so
`enc(s.put i k r₀) = enc(s.put i k r)`. Compare the two sides var by var
(`Local1Sound.lean::fin_owner`).

- A row var: neither `set_O` nor an overlay changes it.
- An owner var of a child built entity other than `ι(i)`: `set_O` does not write it (its targets
  are owner vars of `ι(i)`, `keyOk_targets`), and its overlay reads rows of another entity,
  which `put` does not change, as `ι` is injective (`ownerAt_put_other`).
- An owner var of `ι(i)` at a slot `j ≠ k`: `set_O` writes slot `k` only, and the row at `j`
  is unchanged.
- An owner var `w = ω(i, q)` at slot `k`. The right side holds `encOwner_{κ_q}(os[q])`.
  - Update or delete: `O` is empty (K7), so the left side holds the overlay of `s`, the owner
    of `s.row i k`, which is `os` (`owner_slot_other`).
  - Create, `κ_q` mandatory, `j = rank(q)`: by K6 exactly one owner assignment targets `w`,
    `assign w 0 (param (j + 1))`. No other can, since distinct keys have distinct owner vars
    (K2) and an unlinking assignment names an optional key's var. It writes `ps[j]`, as `w`'s
    domain is `inst _ false` (K3). And `fill(ps)` gives `κ_q` the owner `some ps[j]`
    (`fill_getD_mand`, `mand_rank`), which encodes to `ps[j]`.
  - Create, `κ_q` optional: `fill(ps)` gives `none`, which encodes to `0`. Either `O` holds the
    one assignment `assign w 0 (lit 0)` (K6), which writes `0`, or no assignment targets `w` and
    the left side holds the overlay of `s` at `k`. A create binds an absent row, so by
    `Inv1` clause 5 that row holds `baseOw(i)`, whose entry at `q` is `none`, encoded as `0`.

  ∎ (`Local1Sound.lean::owner_slot_create`.)

## One binding, one action

**Lemma N1 (bindings).** Let `Inv1(s)`. On a create, `TS.bindings (enc1 s) b.params` is the list
of `k :: ps` for `k ∈ Act.slots a s` and `ps` in the product, over `mand(i)` in order, of the
present slots of the parents. On an update or a delete it is `[[k] | k ∈ Act.slots a s]`.

*Proof.* `TS.bindings` is the product of the params' candidates (`bindings_cartesian`). Param 0
binds `Act.slots a s`: Core₀'s S2 on `enc s` (`LocalSound.lean::bindings_enc`), and the overlay keeps the
existence vars (`Local1Sound.lean::candidates_row`, `candidates_enc1`). A create's param `j + 1` is
`⟨ι(π(κ)), parent⟩` for the `j`-th mandatory key `κ` (K6). Its candidates are the slots of
`ι(π(κ))` whose existence var holds `1`; that entity has `β.slots π(κ)` slots, as many as the
rows of `π(κ)` (`Inv1`), and slot `j` holds `1` iff row `j` is present. So they are
`presentSlots(π(κ))` (`candidates_parent`). An update or a delete has one param (K7). ∎

**Lemma A1 (one binding).** Let `Inv1(s)`, `k ∈ Act.slots a s`, and `ps` with `|ps| = |mand(i)|`
on a create and `ps = []` otherwise. Then `t` is a successor of `b` under `k :: ps` from
`enc1 s` whose guards hold iff `Model.deleteOk s i k` holds when `a` deletes, and
`t = enc1(s.put i k r)` for some `r ∈ Act.post a m e rowHolds _ os (s.row i k)`, with
`os = fill(ps)` on a create and `baseOw(i)` otherwise.

*Proof.* By B1 and B2 the successors are `set_O(Ov_s(t₀))` for `t₀` a successor of `b°` from
`enc s` under `[k]`. By G3 such a successor's guards hold iff `b°`'s hold on `(enc s, t₀)` and
the delete condition holds. The row of `s` at `k` lies in `V(i)`: absent at base values on a
create, and present with values in `rowVals` otherwise (`Inv1`). So Core₀'s `slot_step`
(Core₀'s L3 with its C8 and E2, applied to `b°`, which K5 makes pass Core₀'s check) gives:
`t₀` is such a successor iff `t₀ = enc(s.put i k r₀)` for `r₀` in
`Act.post a m e rowHolds _ [] ⟨ex, vals⟩` of that row. By R1, the rows `r₀` with their owners
fixed as W1 says are exactly the rows of `Act.post … os (s.row i k)`; on an update or a delete
`os` is not read. By W1, `set_O(Ov_s(enc(s.put i k r₀))) = enc1(s.put i k r)`. ∎
(`Local1Sound.lean::bind_step1`.)

**Lemma A2 (one action).** Let `Inv1(s)`. `t` is a successor of `b` from `enc1 s`, over all
bindings, iff there are `k ∈ Act.slots a s`, `Model.deleteOk s i k` when `a` deletes,
`os ∈ Act.ownerChoices a e s` and `r ∈ Act.post a m e rowHolds _ os (s.row i k)` with
`t = enc1(s.put i k r)`.

*Proof.* By N1 the bindings are `k :: ps` over the slots and the product of present parent
slots; by S2₁ the owner choices are `fill(ps)` over the same product (and `[baseOw(i)]`, one
choice, with `ps = []`, otherwise). Every `ps` of the product has length `|mand(i)|`
(`cartesian_length`). A1 at each binding gives the claim. ∎ (`Local1Sound.lean::act_step1`.)

**Lemma I1₁ (the step).** If `Inv1(s)` and `(l, t) ∈ Model.succ M m s`, then `Inv1(t)`.

*Proof.* By S1₁, `t = s.put i k r` with `r` from `Act.post … os (s.row i k)`, and by R1 `r` is a
row `r₀` of `Act.post … [] ⟨ex, vals⟩` with owners and marks fixed (`fixRow`). Rows other than
`(i, k)` are unchanged, and `put` keeps the lengths. For the new row: Core₀'s C9 on `b°` (K5)
gives that `r₀` has no run marks, an encoding, values in `V(i)` when present and base values
otherwise. Its owners: on a create `fill(ps)` for `ps` in the product of S2₁, of length
`|mand(i)|`, which has one entry per key (`fillOwners_length`) and links every mandatory key
(`fill_getD_mand`); otherwise the row's own, which satisfy clauses 1 and 2 by `Inv1(s)`. Its
marks: `[]` on a create, the row's own (empty) otherwise. Clause 5: no successor row is
absent, as a create makes it present, an update keeps a present row present, and a delete
makes it deleted (`Props.lean::Act.post_shape`). ∎ (`Local1Sound.lean::inv_succ1`.)

## The initial states

**Lemma O2 (owner starts).** Let `i` be pre-existing, `κ_q` a key of it, `w = ω(i, q)`, and
`k` a slot. Then `encOwner_{κ_q}` maps the model's starts `Model.starts β i k κ_q` (D4) into
the built starts `TS.startVals w k`, and `decOwner` maps the built starts into the model's,
where `decOwner_κ(n)` is `some n` on a mandatory key, and on an optional one `none` for `0`
and `some (n − 1)` otherwise. Also `encOwner_κ(decOwner_κ(n)) = n`.

*Proof.* By the cases of K3.
- Base (optional key, created parent): the model starts at `[none]`, the var at its base `0`.
- Identity (`unique` or `minOne`): the model starts at `[some k]`, the var at `[k]` on a
  mandatory key and `[k + 1]` on an optional one, `encOwner` of `some k` in each case.
- Any: the model starts at `some p` for every `p < β.slots π(κ_q)`, plus `none` when optional;
  the var at every value of its domain, `0, …, slots(ι(π(κ_q))) − 1`, plus one more value when
  optional. The slot counts agree (K3 on the parent), and `encOwner` is a bijection between
  the two lists, with inverse `decOwner`.

The last identity holds case by case (`enc_decOwner`). ∎ (`Local1Init.lean::start_owner`.)

On a created entity `i`, `Model.starts` gives every key its base owner, `encOwner` of which is
`0` (`some 0` on a mandatory key, `none` on an optional one), and `TS.inits` gives every var
of `ι(i)` other than its existence var its base value at every slot, which K3 makes `0` for an owner var.

**Lemma V1 (column starts).** For a column `c` of `i` with var `v`, `encVal(dom v, ·)` maps the
column's starts (`Model.colStarts`: the variation's values on a pre-existing entity, `c.base`
otherwise) onto the var's starts, and back (`decodeVal`).

*Proof.* A non-variation column, or any column of a created entity: one start on each side,
`c.base` and the var's base, which K3 makes `encVal(c.base)`. A variation column of a
pre-existing entity: its var starts at `any` value of its domain, and K3 (`varStartOk`) says
`encVal` maps the variation's values, in order, onto `0, …, size − 1`. A column with no var is a
variation only on a created entity (K3), so it starts at its base, as `Inv1` and `V(i)` ask. ∎
(`Local1Init.lean::colStart_enc`, `colStart_dec`, `initOk1_col`.)

**Lemma I0 (initial states).** `t ∈ TS.inits T` iff `t = enc1(s)` for some `s ∈ Model.inits M β`;
and every `s ∈ Model.inits M β` satisfies `Inv1`.

*Proof.* `TS.inits` is a product over vars (`inits_cart`): the existence var of `ι(i)` holds
`1` on every slot when `ι(i)` is pre-existing and `0` otherwise; a var of a created entity
holds its base on every slot; a var of a pre-existing entity holds, independently per slot,
one of its starts. Every var is one of these (K2). `Model.inits` is a product over entities and
slots of a row: present on a pre-existing entity and absent on a created one (K3 makes the two
agree), with values a product of column starts and owners a product of key starts.

If `s ∈ Model.inits`, every var of `enc1(s)` holds at every slot a start of the var: the
existence by K3; a column by V1; an owner by O2 or the created case above. So
`enc1(s) ∈ TS.inits` (`enc1_mem_inits`). Conversely, for `t ∈ TS.inits`, let `s` be the
model state whose row `(i, k)` is present or absent as `i` is pre-existing or created, with
the values `decodeVal` reads from `t` and the owners `decOwner` reads from each `ω(i, q)`
(`stateOf`). Each decoded value and owner is a start (V1, O2), so `s ∈ Model.inits`
(`stateOf_mem`), and encoding them gives back `t` (`enc1_stateOf`).

`Inv1` on an initial state (`inv_init1`): each entity has `β.slots i` rows of one owner per key
and no marks; a mandatory key's start is always linked (Base `some 0`, Identity `some k`, Any
`some p`; `starts_mand`); the values are a product of starts, each in its column's domain, so a
row of `V(i)` (`startVals_rowVals`, using K3's base row), and they have an encoding; a row not
present belongs to a created entity, whose values and owners are at base. ∎
(`Local1Init.lean::inits_enc1`, `inits_inv1`.)

## The theorem

Write `s →ₙ t` in the model when `(l, t) ∈ Model.succ M m s` for an `l` whose action is named
`n` (`namedLts`), and `S →ₙ t` in the built system when `(j, t) ∈ TS.succ T S` for a `j` whose
built action is named `n` (`builtLts`). Reachable means reachable from an initial state by
these steps.

**Theorem.** If `check1 M T β = true`, then

1. a built state is reachable iff it is `enc1(s)` for a reachable model state `s`;
2. for every reachable model state `s`, every name `n` and every built state `t`:
   `enc1(s) →ₙ t` iff `t = enc1(t₀)` for some `t₀` with `s →ₙ t₀`;
3. `enc1` is injective on the reachable model states.

So `enc1` is an isomorphism between the reachable graph of `Model.lts M β` and that of the
built system, with each edge labelled by its action's name. Parts 1 and 2 are
`Local1Init.lean::check1_sound`; the three together are `Local1Inj.lean::check1_iso`. The
successors are compared as sets: a model step and a built step are matched by name, slot and
owner choice, not counted. As for `Core₀`, the theorem holds at each bound `β` the check
accepts (`check1 M T β = true` is its one hypothesis), and the check reads `β.slots` in K3
alone; the theorem relates no two bounds, so it does not carry a pass at one number of slots
to another.

*Proof of 2.* Let `Inv1(s)`. A built step `enc1(s) →ₙ t` is a step of some built action `b` of
name `n`; by K4 it is the built action of the model action `a` of name `n`, and the only one
(the built names are distinct). By A2 its successors from `enc1(s)` are the `enc1(s.put i k r)`
of S1₁'s description of the model's successors by `a`, which are the model steps
`s →ₙ t₀`. Conversely a model step by `a` has the built action of `a`'s name (K4), and A2
gives the built step. ∎ (`Local1Sound.lean::succ_enc1`.)

*Proof of 1.* `Inv1` holds on every reachable model state: on the initial states by I0 and
along steps by I1₁ (`inv_reach1`). By induction on the length of a path: the initial states
correspond (I0); and from `enc1(s)` with `s` reachable, the built steps are the encodings of
the model's steps (part 2). ∎ (`Local1Sound.lean::reach_enc1`.)

**Lemma E1₁ (injective).** If `Inv1(s)`, `Inv1(s')`, both have one row list per model entity,
and `enc1(s) = enc1(s')`, then `s = s'`.

*Proof.* Fix an entity `i` and a slot `k`; both states have `slots(ι(i))` rows of `i`. The row
vars of `enc1` are those of `enc` at every slot, so Core₀'s argument for E1 on row vars gives
equal existence and values (`row_ev1`). For each key `κ_q`, `ω(i, q)` at `k` holds
`encOwner_{κ_q}` of the owner in both. `encOwner_κ` is injective on owners that are linked when
`κ` is mandatory (`encOwner_inj`: on an optional key `none` alone encodes to `0`), and `Inv1`
clause 2 links them, so the owners agree (`owners_eq1`). Both rows have no run marks. ∎
(`Local1Inj.lean::enc1_inj`.)

*Proof of 3.* A reachable state satisfies `Inv1` (as in part 1) and has one row list per model
entity: the initial states do (`Local1Init.lean::length_init`), and `put` keeps the length
(`Local1Inj.lean::length_reach1`). E1₁ applies. ∎

## The Lean proof

`Local1Inj.lean::check1_iso` proves the theorem, without `sorry` and on Lean's standard axioms
(`proofs/lean/CheckAxioms.lean`). The lemmas map to Lean as follows.

| Prose | Lean |
|---|---|
| K1–K8 | `Local1Sound.lean::Checked1.of`, `Core1.of`, `Base1`, `keyOk_create`, `keyOk_other`, `keyOk_targets`, `initOk1_key`, `keyIdx_of`, `ownerVar_unique`, `key_unique` |
| O1 | `Local1Sound.lean::slotOf_encOwner` |
| The encoding | `Local1Sound.lean::enc1`, `ownerCols`, `ownerAt`, `encOwner`, `rowComm_ovl`, `getV_enc1_row`, `getV_enc1_owner` |
| `Inv1` | `Local1Sound.lean::Inv1` |
| R1 | `Local1Sound.lean::post_owners` |
| S1₁ | `Local1Sound.lean::succ_core1_label` |
| S2₁ | `Local1Sound.lean::ownerChoices_create`, `cartesian_fill`, `readsParent_core1`, `fillOwners` |
| B1 | `Local1Sound.lean::effects_owners`, `fold_owners`, `effStep_strip`, `setOwners` |
| B2 | `Local1Sound.lean::effects_comm`, `fold_comm` |
| G1 | `Local1Sound.lean::d9_eval`, `d9_key` |
| G2 | `Local1Sound.lean::d9_iff` |
| G3 | `Local1Sound.lean::guards_split`, with `LocalSound.lean::eval_local` |
| W1 | `Local1Sound.lean::fin_owner`, `owner_slot_create`, `owner_slot_other`, `rank`, `fill_getD_mand`, `fill_getD_opt`, `mand_rank` |
| N1 | `Local1Sound.lean::bindings_cartesian`, `candidates_row`, `candidates_parent` |
| A1 | `Local1Sound.lean::bind_step1`, with `LocalSound.lean::slot_step` and `LocalSound.lean::actOk_row` |
| A2 | `Local1Sound.lean::act_step1` |
| I1₁ | `Local1Sound.lean::inv_succ1`, `inv_reach1`, `fixRow` |
| O2 | `Local1Init.lean::start_owner`, `decOwner`, `enc_decOwner`, `starts_mand` |
| V1 | `Local1Init.lean::colStart_enc`, `colStart_dec`, `initOk1_col`, `Model.colStarts`, `decodeVal` |
| I0 | `Local1Init.lean::inits_enc1`, `inits_inv1`, `enc1_mem_inits`, `stateOf_mem`, `enc1_stateOf`, `inv_init1` |
| The theorem, 2 | `Local1Sound.lean::succ_enc1` |
| The theorem, 1 | `Local1Sound.lean::reach_enc1`, `Local1Init.lean::check1_sound` |
| E1₁ | `Local1Inj.lean::enc1_inj`, `row_ev1`, `owners_eq1`, `encOwner_inj` |
| The theorem, 3 | `Local1Inj.lean::check1_iso`, `length_reach1` |

The step lemmas read the check through `Local1Sound.lean::Base1`, which is `Checked1` without
the fact that every built action has a model action of its name and without the lookup of a
built action by name (the built action names are still distinct, by `namesOk`): every model
action has some built action that
`Local1.lean::actOk1` accepts. `Local2Sound.lean` reuses them for `Core₂ₐ` through that structure.

Six things the check tests are not read by the proof: that no key goes from an entity to
itself (K1), that a built entity's list of owner vars names owner vars of it (`entsOk1`),
that its length is the number of keys (`initOk1`), that `T` has no clock (K1), that the
model and the built system have as many entities (`initOk1`), and that they have as many
actions. `TS.succ` and `TS.inits` do not read a built
entity's owner list. They are kept as checks of the dump's shape.

## What the proof assumes

- **The model of the step.** As for `Core₀`, the theorem is about `TS.succ` and `TS.inits`, the
  Lean model of the explorer (`Built.lean`), not the Rust code. `deep-compile-check` replays
  every dumped system without a clock with them and requires the builder's own counts of states
  and of distinct labelled edges.
- **The dump.** As for `Core₀`. The owner vars, their domains and their starts are read from
  the dump, and K3 checks them against D4.
- **Domains.** A built owner value is not checked against its domain's size. An Identity start
  writes slot `k` of the child even where the parent has fewer slots; the model's start
  `some k` names the same missing slot, so the two sides still agree, and the proof needs no
  bound on owners.
- **Order and multiplicity.** Successors are compared as sets, and edges by the action's name.
  Two bindings that give one successor count once on each side.
