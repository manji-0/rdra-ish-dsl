# The local check of steps that write two rows: a built system of Core₃ₐ has its model's transitions

<!-- derived-from ../design/lean-deep-compile.md -->
<!-- derived-from ./local-check.md -->

This document describes main at `9206ab02`.

This document proves, in prose, the soundness of the local check of `Core₃ₐ`
(`Local3.lean::check3`): when the check accepts a model whose use cases may write a row and one
child of it in one step, and a built system, the built system's reachable graph is the
model's, under an encoding of states, at the bound the check accepts. The proof reduces `Core₃ₐ` to
`Core₂ₐ`: the check splits each two-row step into two one-row actions, on the model and on the
built system alike, and asks the split pair to pass `Core₂ₐ`'s check. The results of
[local-check-keys.md](./local-check-keys.md) (`Core₁`) and
[local-check-reads.md](./local-check-reads.md) (`Core₂ₐ`) are used as proved there, and cited
by their Lean names. [local-check.md](./local-check.md) proves `Core₀` and fixes the notation.

Code is cited as File.lean::name, relative to `proofs/lean/RdraIsh/Deep/`; Rust paths are
relative to `crates/rdra-ish-core/src/lifecycle/`; a path that starts with `proofs/` is from
the repository root. The Lean proof
follows the lemmas below one for one (the table at the end).

## Contents

1. [The objects](#the-objects)
2. [What the check establishes](#what-the-check-establishes)
3. [The split](#the-split)
4. [The encoding and the invariant](#the-encoding-and-the-invariant)
5. [The built side: one binding](#the-built-side-one-binding)
6. [The model side: one two-row step](#the-model-side-one-two-row-step)
7. [Each part at one binding](#each-part-at-one-binding)
8. [The steps of one action](#the-steps-of-one-action)
9. [The theorem](#the-theorem)
10. [The Lean proof](#the-lean-proof)
11. [What the proof assumes](#what-the-proof-assumes)

## The objects

**The model.** `M : Model` and the bound `β` are as in `Core₀`; `m = β.intMax`. An action `a`
of `M` writes one row of entity `a.ent` (its *main row*), and, when `a.other = o`, one more row
of entity `o.ent` (its *other row*), of kind `o.kind`, with writes `o.writes`, joined to the
main row by `o.link` (D6, D7). In `Core₃ₐ` the link is `parentOf k`: key `k` of `o.ent` names
`a.ent`, so the other row is a *child* of the main row, its *parent*. Write `P = a.ent` and
`C = o.ent` for a fixed two-row action.

The model's steps by `a` are `Model.succ2 M m s a j o` (`Semantics.lean`, D7 to D9). For each
slot `x ∈ Act.slots a s` of the parent and each slot `y` of the child that `o.kind` admits
(`Kind.slots`: the lowest absent slot for a create, the present slots otherwise), it

1. drops the pair unless `Model.linkOk` holds: for a created child always; for an updated child,
   beside an updated or deleted parent, iff the child's owner on key `k` is `x`, and beside a
   created parent iff `k` is not `.optional()` or the child has no owner on `k` (`childOk`);
2. drops the pair if the parent is deleted and the delete guard of D9 fails
   (`Model.deleteOkExcept`, which spares a child the same step deletes);
3. takes the owner choices of each row (`ownerChoicesSkip`; key `k` of a created child is left
   to step 4);
4. forks both rows together (`Act.post2`): each row starts by `startRow` (created present at
   base with its owners, deleted at base with its owners kept, updated as itself), a created
   child, and an updated child beside a created parent, takes `x` as its owner on `k` (`Act.starts2`), the options of both rows' writes are
   multiplied (`product2`), and a pick is kept when the parent's guard and every pick's guard
   hold (`holds`, which reads the main row and, through `At.other`, the child's row);
5. labels each successor `s.put P x r₁` then `.put C y r₂` with `(j, x, y)`.

**The built system.** `T : TS`, its steps `TS.succ` and its transition system are as in
`Core₀`. For a built action `b`, a binding `d` (one slot per param) and a pre-state `S`, write

- `Eff(b, d, S)` for `TS.effects T b d S`: the effects folded over `S` (creates, literal and
  param assignments and one-target transitions written at once, deletes and choices kept), then
  the deletes applied (`TS.delStep`), then one successor per pick of the choices whose param was
  not deleted (`TS.applyPick`);
- `Step(b, d, S)` for the states `t ∈ Eff(b, d, S)` on which every guard `g` of `b` holds,
  `TS.eval T S t d [] g`;
- `d(p)` for the slot `d` gives param `p`.

The built system's successors by `b` from `S` are `Step(b, d, S)` summed over the bindings
`d ∈ TS.bindings T S b.params` (`Local3Sound.lean::stepOf`).

**Notation.** `ι`, `ν`, `E(i)` and `put` are as in `Core₀`. For a built entity `Π`, `V(Π)` is
the set of vars that are the existence or a column of `Π` (`Local3.lean::varEntOf` gives `Π`);
owner vars are in no `V(Π)`. A guard `g` *reads at a slot* the vars of its `slot v _` terms,
at any binder (`Pred.slotVars`), *reads on the successor* those of its `slot v (next _)` terms
(`Pred.nextVars`), *names* the params of its `param` and `next` terms (`Pred.params`), and
*quantifies over* the entities of its `any`, `all` and `count` (`Pred.quantEnts`). An effect's
*row* is the param it writes (`Eff.row?`) and its *var* the var it assigns, moves or chooses
(`Eff.var?`).

## What the check establishes

`check3 M T β = true` gives the following facts (K1–K7; `Local3Sound.lean::Check3.of`).

- **K1 (shape).** Every action passes `Local3.lean::twoOk`. For `a` with `a.other = o`: the reads of the guard
  of `a` of the other row (`At.other`), written `G°` (`Local3Model.lean::otherReads`), have no
  quantifiers; `o.link = parentOf k` with key `k` of `C` on parent `P`; and one of
  the five shapes holds (`Local3Model.lean::twoOk_spec`):
  - **(A)** `a` updates, or creates while every key of `P` is `.optional()`; `o` creates, has no
    writes, and `k` is `C`'s only mandatory key (`TwoAct`);
  - **(U)** `a` updates and `o` updates (`TwoActU`);
  - **(D)** `a` deletes and `o` updates (`TwoActD`);
  - **(R)** `a` creates while every key of `P` is `.optional()`, and `o` updates: the step
    moves an existing child to the created row (`TwoActR`);
  - **(O)** `a` updates, or creates while every key of `P` is `.optional()`; `o` creates, has no
    writes, and every key of `C`, `k` among them, is `.optional()` (`TwoActO`). The child is
    created unlinked and then moved to the parent's row.

  In (R) and (O) the step *moves* (`Local3.lean::moves M a`); whether it does reads the model,
  for in (O) it turns on `k` being `.optional()`.

  In (U), (D) and (R) every guard of a choice of `o.writes` reads only the other row (`At.other`)
  and has no quantifier. No write of `a` or of `o` copies (`Local3Model.lean::two_copies`).
- **K2 (names).** The model's action names are distinct, and so are the built ones; every built
  action has a model action of its name, and every model action `a` a built action `b` of its
  name with `Local3.lean::twoBOk M T a b`.
- **K3 (two params).** For a two-row `a` and its `b`, `twoParams` is some `(pm, pc)`: `b` has
  exactly two params, `pm` on `Π = ι(P)` and `pc` on `ι(C)`, and `Π ≠ ι(C)`
  (`Local3Built.lean::twoParams_spec`). As `ι` is a function, `P ≠ C`
  (`Local3Sound.lean::two_ne`). Param `pm` has role `new` iff `a` creates, `pc` iff `o` creates.
- **K4 (links).** A *link* is a guard `cmp (slot v (param pc)) eq (index (param pm))`
  (`Local3.lean::linkVar` gives `v`). In (A), (R) and (O), where a row is created, `b` has none. In (U) and (D) it has at least one, and every link's
  var is the owner var of `ι(C)` on `Π` (`Local1.lean::ownerVar`; `Local3Sound.lean::twoBOk_links`).
- **K5 (guards).** Every guard `g` of `b` is one of: a *parent guard*, naming only `pm`, whose
  reads on the successor are in `V(Π)`; a link; or a *child guard*, naming only `pc`, reading no
  var of `V(Π)` at any slot, and quantifying over no slot of `Π`. A guard that names no param is
  a parent guard unless `G°` is not empty, and then a child guard (`Local3.lean::mainG`). Such
  a guard reads no row the step binds: a read of a row no key joins, a count of every row, or a
  read each of whose atoms the builder wrote as
  `tt` or `ff`, as it writes an atom that holds on every value of its column, or on none (a set
  that lists the whole domain, a value outside it, a column with no var;
  `build/preds/atoms.rs::eq_atom`, `member_atom`).
- **K6 (effects).** Every effect of `b` is one of: a *parent effect*, on row `pm`, which in every shape but (D) is a create, a literal assignment, a transition or a choice of a var of `V(Π)`, and in
  (D) is `delete pm`; or a *child effect*, on row `pc`, which writes no var of `V(Π)`, is never
  a delete or a tick, is a create only where `o` creates, (A) and (O), and assigns from a param only
  where `o` creates or the step moves, (A), (R) and (O), and then from `pm`.
- **K7 (the split).** The split model and the split built system pass `Core₂ₐ`'s check:
  `check2 (M3 M) (T3 M T) β` (next section). By `Local2Sound.lean::check2_parts` this gives
  `Base1 (M2 (M3 M)) (T3 M T) β`, the facts `Core₁`'s step lemmas read; `Core2a (M3 M)`, the
  fragment; for each action of `M3 M` a built action of its name in `T3 M T` that `actOk2`
  accepts; and distinct names in `T3 M T` (`Local3Sound.lean::Split3`).

K7 is where the rows are compared: K1–K6 only say how each step falls into two parts.

## The split

**The split model** `M3 M` (`Local3.lean::M3`) has the entities of `M` and the actions
`splitAct a`: a one-row action as itself, a two-row action as two one-row actions,

- the *parent's part* `a^m = mainAct a`: `a` without its other row and without `G°`, named
  `a.name#main`;
- the *child's part* `a^c = childAct a o`: an action of kind `o.kind` on `C`, named
  `a.name#child`, with the guard `G°` and the writes `childWrites o.writes`, its guard and its
  choice guards reading the child's row through `At.param` in place of `At.other`
  (`otherToParam`).

In (A), `a^c` creates a child whose only mandatory key `k` names the parent; `Core₂ₐ` binds that
parent to a param of its own (D7).

**The split built system** `T3 M T` (`Local3.lean::T3`) has the entities and vars of `T` and the
built actions `splitB`: the built action `b` of a two-row `a` as

- `b^m = mainB a b pm`: the parent guards and effects, with `pm` renamed to param 0
  (`renMain`), its one param `pm`'s;
- `b^c = childB M a b pm pc`: the child guards and effects, with `pc` renamed to 0 and `pm` to 1
  (`renChild`); its params are `pc`'s and, in (A), `pm`'s with role `parent`.

Neither part has the links. `b⁻ = restB M a b pm pc` is `b` without its links
and, in a step that moves, (R) and (O), without the move and the unlink guards of B8
(`Local3Built.lean::restB`, `restB_eq` for the other shapes); `b^m` and `b^c` are
the parts of `b⁻` too (`Local3Built.lean::mainB_rest`, `childB_rest`; a link names `pc`, so it is
never a parent guard, `linkG_params`). The child's part's binding is
`d^c = [d(pc), d(pm)]` in (A) and `[d(pc)]` otherwise (`Local3Built.lean::childBd`).

**Lemma R0 (the split keeps the rest).** `M3 M` has the entities of `M`, its initial states are
`M`'s, and `T3 M T` has the entities, vars, initial states and guard evaluation of `T`.

*Proof.* `M3` and `T3` replace the action lists alone. An entity is created in `M3 M` iff it is
in `M`: a two-row action creates `C` iff its child's part does (`Local3Model.lean::created_M3`),
so the starts and `Model.inits` agree (`inits_M3`). `TS.eval` and `TS.effects` read the entities
and vars, not the action list (`Local3Sound.lean::eval_T3`, `stepOf_T3`). ∎

## The encoding and the invariant

The encoding is `Core₁`'s `enc₁ = Local1Sound.lean::enc1`: `Core₀`'s `enc`, with each owner var
at its row's encoded owner. The invariant is `Inv₁ = Local1Sound.lean::Inv1`: `Core₀`'s `Inv`,
with one owner per key and every mandatory owner linked. Both read the model's entities and the
built entities and vars only, so by R0 they are the same functions for `(M, T)` and for
`(M3 M, T3 M T)`. In Lean the two are equal by definition; every lemma below that cites
`Core₂ₐ` applies it to the split pair and reads the result on `(M, T)`.

Two results of the earlier chapters are used as proved:

- **I (invariant).** A step of a `Core₂ₐ` model keeps `Inv₁` (`Local2Sound.lean::inv_succ2`),
  and so does every reachable state of it (`inv_reach2`), the initial states satisfying it
  (`Local1Init.lean::inv_init1`).
- **E1 (injective).** On states satisfying `Inv₁` with one row list per entity, `enc₁` is
  injective (`Local1Inj.lean::enc1_inj`, which reads only `Base1`); a reachable state of a
  `Core₂ₐ` model has one row list per entity (`Local2Inj.lean::length_reach2`).

## The built side: one binding

Fix a two-row action `a` with built action `b`, params `pm`, `pc` (K3), a binding `d` of `b`
and a built state `S`. This section shows that `b` steps under `d` as its parent's part, then
its child's part from the parent's successor. B1–B5 read K3–K6 and, in B3 and B5, C3 of `Core₀`
(from K7); B6–B8 read also the links
and move clauses of `twoBOk` (K2, K4) and, at `S = enc₁(s)`, `Inv₁` and K7.

**Lemma B1 (renaming).** Let `σ` be an injective renaming of params, `b'` an action whose
effects are `b`'s renamed by `σ`, and `d'` a binding with `d'(σ p) = d(p)`, and with `σ p`
of the entity of `p`, for every param `p` an effect of `b` reads. Then
`Eff(b', d', S) = Eff(b, d, S)`. Likewise a guard `g` renamed by `σ` evaluates under `d'` as
`g` under `d`, when `d'(σ p) = d(p)` for every param `g` names.

*Proof.* By induction on the effect list (`Local3Ren.lean::effStep_ren`, `fold_ren`): each
effect reads its binding only at its row and, for a param assignment, its source param, so the
renamed effect writes the same var at the same slot; the accumulated deletes and choices are
the original's with `σ` applied to their params. `σ` is injective, so a choice is dropped by a
delete of the same param on both sides. The guard is the same induction on `g`
(`Local3Ren.lean::eval_ren`): a term reads a slot `d'(σ p) = d(p)`. ∎

`renMain pm` and `renChild pm pc` are injective (`Local3Step.lean::renMain_inj`,
`renChild_inj`, the latter as `pm ≠ pc`). `[d(pm)]` gives `renMain pm pm = 0` the slot `d(pm)`,
and `d^c` gives `renChild pm pc pc = 0` the slot `d(pc)` and, in (A), `1 = renChild pm pc pm` the
slot `d(pm)`. By K6 a parent effect reads `pm` alone and a child effect `pc`, and in (A) also
`pm`. So B1 gives: `Eff(b^m, [d(pm)], S')` is `Eff` of the parent effects under `d`, and
`Eff(b^c, d^c, S')` that of the child effects, from any `S'`.

**Lemma B2 (canonical form).** If no effect of `b` deletes, `Eff(b, d, S)` is `S` with the
immediate writes `W` of the effects applied (read on `S`), then one pick of their choices `L`.
A successor of effects that write and choose no var of a set `Q` holds every var of `Q` as `S`
does.

*Proof.* Without deletes, each effect step appends its immediate writes and its choices
(`Local3Comp.lean::effStep_canon`, `fold_canon`, `effects_canon`). The writes and the picks
only set the vars they name (`getV_applyPick_ne`), so a var outside them keeps its value
(`Local3Step.lean::effects_frame`). ∎

**Lemma B3 (effects split).** Split the effects of `b` into the parent effects `F^m` and the
child effects `F^c`. Then `t ∈ Eff(b, d, S)` iff `t ∈ Eff(F^c, d, t₁)` for some
`t₁ ∈ Eff(F^m, d, S)`.

*Proof, (A), (U), (R) and (O).* No effect deletes (K6). By K6 and C3 of `Core₀` (`Local.lean::entsOk`, the existence
var of `Π` is in `V(Π)` and that of `ι(C)` is not), the parent effects write and choose only
vars of `V(Π)` and the child effects only vars outside it, and a child effect reads on the
pre-state only the var of its transition, outside `V(Π)` (`Local3Comp.lean::SplitOk`). By B2 the
successors of `b` are `S` with `W` applied, then a pick of `L`. Split `W` and `L` by whether
their var is in `V(Π)`: writes on disjoint vars commute (`applyPick_split`), and the picks of
`L` are a pick of each part, merged (`pickOf_filter`, `pickOf_merge`). The parent's part from
`S` gives `t₁`; it holds the vars outside `V(Π)` as `S` does (B2), so the child effects read on
`t₁` what they read on `S` (`effW_congr`, `effC_congr`) and apply the same writes and picks
(`Local3Comp.lean::effects_split`). ∎

*Proof, (D).* The parent effects are `delete pm` (K6); the child effects do not delete, write and
choose only vars outside `V(Π)`, on row `pc ≠ pm`, and read only such vars
(`Local3Del.lean::SplitDel`). In `TS.effects` the deletes run after the immediate writes and
before the picks, and the picks on a deleted param are dropped. A delete of `pm` writes only
`delVars(Π)`, the existence and columns of `Π`, all in `V(Π)`, so it commutes with every write
and pick of the child effects (`delStep_applyPick`, `getV_delStep_ne`), and no child choice is on
`pm`, so none is dropped. Hence the whole is the deletes applied to `S`, which is the only
successor of `F^m` (`effects_delA`), then `F^c` from it (`Local3Del.lean::effects_split_del`). ∎

**Lemma B4 (guards read apart).** A guard evaluates alike on two successors that agree on the
vars it reads on the successor, and on two pre-states that agree on the vars it reads at a slot
and on the existence vars of the entities it quantifies over.

*Proof.* By induction on the guard (`Local3Step.lean::eval_next_congr`, `eval_pre_congr`): a
`slot v (next p)` term reads the successor at `v`, any other `slot v _` term the pre-state at `v`,
and a quantifier ranges over the slots its entity's existence var marks present
(`present_congr`); `index` terms and literals read no state. ∎

**Lemma B5 (one binding).** In (A), (U), (R) and (O), `t ∈ Step(b⁻, d, S)` iff there is
`t₁ ∈ Step(b^m, [d(pm)], S)` with `t ∈ Step(b^c, d^c, t₁)`. The same holds in (D).

*Proof.* K3–K6 give the hypotheses `Local3Step.lean::TwoStep` collects (`Local3Built.lean::twoStep_of`;
for (D) `Local3Del.lean::TwoStepD`, `twoStepD_of`). By B3 and B1 the effects of `b⁻` from `S`
are those of `b^m` from `S`, then of `b^c` from each `t₁`. It remains to compare the guards,
which `b⁻` evaluates on `(S, t)` and the parts on `(S, t₁)` and `(t₁, t)`:

- A parent guard reads on the successor only vars of `V(Π)` (K5). The child effects write none
  of them, so `t` and `t₁` agree there (B2). By B4 and B1 the
  guard holds on `(S, t)` under `d` iff its renaming holds on `(S, t₁)` under `[d(pm)]`.
- A child guard reads no var of `V(Π)` at any slot and quantifies over no slot of `Π` (K5). The
  parent effects write only vars of `V(Π)`, so `S` and `t₁` agree on everything the guard
  reads (B2, or for (D) `getV_delStep_ne`). By B4 and B1 it holds on `(S, t)` under `d` iff its renaming holds on `(t₁, t)` under
  `d^c`.

The guards of `b⁻` are its parent guards and its child guards (K5 without the links), so the
conjunction splits (`Local3Step.lean::two_step`, `Local3Del.lean::two_step_del`). ∎

**Lemma B6 (links).** In (U) and (D), for `S = enc₁(s)` with `Inv₁(s)` and `d(pc)` a slot of
`ι(C)`: `t ∈ Step(b, d, S)` iff the child's row `s.row C d(pc)` has owner `d(pm)` on key `k`,
and `t ∈ Step(b⁻, d, S)`. In (A), `Step(b, d, S) = Step(b⁻, d, S)`.

*Proof.* The guards of `b` are those of `b⁻` and the links (`Local2Rows.lean::all_partition`). In (A) there is
none (K4). In (U) and (D) every link is `cmp (slot ov (param pc)) eq (index (param pm))` with
`ov` the owner var of `ι(C)` on `Π` (K4, `Local3Sound.lean::linkVar_spec`). It reads the pre-state only. By
`Core₂ₐ`'s `Local2Rows.lean::owner_cmp`, on `enc₁(s)` the slot `ov` holds at `d(pc)` names
`d(pm)` iff the model row's owner on the key of `C` to `P`, which is `k` (`Core₁` admits one key
per parent), is `d(pm)` (`Local3Sound.lean::link_eval`). The links are not empty and all
evaluate to this one value (`all_const`). B5 then gives the parts (`Local3Sound.lean::two_step_b`,
`two_step_b_del`). ∎

**Lemma B7 (bindings).** For `S = enc₁(s)` with `Inv₁(s)`, the bindings of `b` are the pairs
`d(pm) = x ∈ Act.slots a s` and `d(pc) = y ∈ Act.slots (a^c) s`.

*Proof.* `b` has two params (K3), so `TS.bindings` is the product of their candidates
(`Local3Sound.lean::exists_bindings_two`). Param `pm` is on `Π` with role `new` iff `a`
creates, so its candidates are `Act.slots a s`, by `Core₁`'s `Local1Sound.lean::candidates_row`;
param `pc` likewise, with `a^c`'s kind `o.kind`. ∎

**Lemma B8 (a move).** In (R) and (O), `b` has one *move*, `assign ov pc (param pm)` with `ov` the owner
var of `ι(C)` on `Π`, and, in (R) under `.optional()`, one or more *unlink* guards
`cmp (slot ov (param pc)) eq (lit 0)`, none otherwise (none in (O), whose child is new); no other effect writes `ov`, and no guard reads `ov` on the successor
(`twoBOk`'s move clause; `Local3Sound.lean::twoBOk_moves`). The split leaves both out of `b^c`
(`Local3.lean::childB`, `Local3Built.lean::restB`). Then `t ∈ Step(b, d, S)` iff the unlink guards hold on `S`, and
`t = setV t₂ ov d(pc) X` for a `t₂` of B5 on `b` without the move and the unlink guards, with `X`
the value the move assigns, `d(pm)`, plus one under `.optional()` (`Local3Sound.lean::moveVal`).

*Proof.* The move writes only `ov` and reads nothing, and no other effect writes `ov`, so B3
splits it off as a group of its own (`Local3Comp.lean::effects_split`). The guards read `ov` only on the
pre-state, so they read the successor as they read `t₂` (B4). ∎ (`Local3Sound.lean::two_step_bR`.) On
`S = enc₁(s)`, an unlink guard holds iff the child at `d(pc)` has no owner on `k`, as `encOwner`
writes none as `0` and a slot `q` as `q + 1` (`unlink_eval`). And `setV` of `ov` at `y` to
`encOwner` of `x` is `enc₁` of the state with the child's owner moved (`enc1_moveRow`).

## The model side: one two-row step

This section shows that the model's two-row step is its parent's part, then its child's part.
It reads K1, K7 (for `Core2a (M3 M)`) and the semantics. Write `Post(a', s, x, os)` for the
successor rows of `paramAct a'` at slot `x` of `s` with owners `os`, guards read on the row
alone (`Local.lean::rowHolds`), and `Cond(a', s, x, os)` for `parentCond`, the reads of other rows and the
quantifiers of `a'` (`Core₂ₐ`, `Local2Sound.lean::post_core2a`).

**Lemma N1 (the forks are a product).** In (A), (U) and (D), for parent slot `x`, child slot `y` and
pre-rows `r = s.row P x`, `r' = s.row C y`, a pair `(r₁, r₂)` is a successor pair of
`Act.post2` iff `r₁` is a successor of the parent's step alone, `(a^m).post` with its guard read
by `Model.guardHolds` without the other row, `G°` holds on the child's row as the guard reads it
(`rowHolds`), and

- (A): `r₂` is `C`'s row created at base values with owners `eo.baseOwners` but `x` on key `k`,
  one value per variation column (`Local3Model.lean::createdRow`, `forksOf`), and `G°` is read on `r₂`;
- (U), (D): `r₂` is `r'` with one pick of `o.writes`' options on `r'` whose guards hold on `r'`,
  and `G°` is read on `r'`.

*Proof.* The guard of `a` holds iff that of `a^m` does and `G°` holds on the other row
(`Local3Model.lean::guardHolds_split`: a conjunction splits, and a read of the other row without
quantifiers is its body on that row, `guardHolds_other_row`). `Act.post2` reads the other row on
its post-state when created and on its pre-state otherwise, and keeps a pick when the guard and
the picks' guards hold, so its pairs are those of `a^m`'s two-row step where `G°` holds on the
row so read (`mem_post2_other`). The rest is the step of `a^m`. No write of the parent copies (K1, `Local3Model.lean::two_copies`), so in (A) and (U) a successor
of the parent's step alone is its start with one pick of its writes' options where the guards hold, on the successor
for a created row and on the pre-row otherwise (`Local3Model.lean::mem_post_nc`). `Act.post2`
takes the product of the two rows' tagged options (`product2_append`, `product2_tag`), and each
row's values come from the picks of its own tag (`set_tagged`, `set_skip`). The parent's guard
and its picks' guards read no other row (`mainAct` leaves `G°` out of the guard, `Core2a (M3 M)` for the choices of
`a^m`) and no `.along` path (`Core2a.noAlong`), so `Model.guardHolds` with or without the other row agrees on them
(`guardHolds_noOther`). For the child:

- (A) `o` has no writes and creates, so its options are the forks over its variation columns,
  without guards, from its start `Act.starts2`, present at base with key `k` set to `x`
  (`Local3Model.lean::mem_post2`).
- (U), (D) the child's choice guards read the other row alone, without quantifiers (K1), so
  `Model.guardHolds … (some (y, r'))` of them is `rowHolds r'` (`guardHolds_other_row`); the child
  is updated, so they read `r'` (`mem_post2U`, `mem_post2D`). In (D) the parent's start is the
  deleted row and it has no options (`writeOpts` of a delete is empty). ∎

**Lemma N2 (the child's part).** In (U) and (D), the rows of `Post(a^c, s, y, eo.baseOwners)` are
the rows `r₂` of N1, where `G°` holds on `r'`. In (A), those of
`Post(a^c, s, y, fillOwners eo.keys [x])` are the rows `r₂` of N1, where `G°` holds on `r₂`.

*Proof.* (U), (D): `a^c` is an update with the writes `childWrites o.writes`, whose options are
those of `o.writes` with each guard mapped by `otherToParam` (`options_childW`,
`writeOpts_childW`, `product_mapG`), and `rowHolds` of a mapped guard is `rowHolds` of the guard
(`rowHolds_otherToParam`; `Local3Model.lean::child_post`). (A): `a^c` creates with no writes, so
its successors are the created row forked over its variation columns where its guard holds on
that row (`mem_post_childG`), and `fillOwners eo.keys [x]` is the base owners with `x` on key `k`, as `k`
is the only mandatory key (`fill_set`). In both, every read of `a^c`'s guard is on its param,
so `paramAct` keeps it, and `rowHolds` of that guard is `rowHolds` of `G°`
(`rowHolds_childAct`). ∎

**Lemma N3 (the step splits).** In (A), (U) and (D), let `e` be `P`'s entity. A state `t` is a successor of `s` by
`Model.succ2 M m s a j o` iff there are a parent slot `x ∈ Act.slots a s`, a row `r₁`, a child
slot `y ∈ Act.slots (a^c) s` and a row `r₂` with

- `Cond(a^m, s, x, e.baseOwners)` and `r₁ ∈ Post(a^m, s, x, e.baseOwners)`;
- in (D), `M.deleteOk s P x`;
- in (U) and (D), `s.row C y` has owner `x` on key `k`;
- `r₂ ∈ Post(a^c, s, y, os)` with `os` as in N2;
- `t = (s.put P x r₁).put C y r₂`.

*Proof.* Unfold `Model.succ2`. The child's slots are `Kind.slots o.kind C s = Act.slots (a^c) s`.
`Model.linkOk` is `childOk`: true for a created child in (A), and the owner condition in (U) and
(D). The delete guard is checked only in (D), with no spare child (`o` updates), where
`Model.deleteOkExcept … none = Model.deleteOk` (`Local3Model.lean::deleteOkExcept_none`). The
owner choices are one each: the parent's base owners, which an update or a delete ignores (its
row keeps its own), and which a created parent in (A) takes, having only `.optional()` keys and
reading no parent (`Core2a (M3 M)` admits a create's parent read only on a mandatory key;
`readsParent_main`, `main_owners`); and in (A) the child's
base owners, key `k` left to `Act.starts2` (`skip_owners`). N1 and N2 give the rows, and
`Core₂ₐ`'s `Local2Sound.lean::post_core2a` turns the parent's `a.post` under `Model.guardHolds` into `Cond` and
`Post` of `a^m` (`Local3Model.lean::succ2_split`, `succ2_splitU`, `succ2_splitD`). ∎

**Lemma N4 (two steps of `M3`).** In N3, `s.put P x r₁` is a successor of `s` in `M3 M`, by
`a^m` at `x`, and `t` a successor of `s.put P x r₁` by `a^c` at `y`.

*Proof.* `Core₂ₐ`'s Lemma S1 (`Local2Sound.lean::succ_core2a_label`) describes the successors of a
`Core₂ₐ` model by action: the slots, the delete guard, an owner choice of `paramAct`, `Cond`, and
a row of `Post`. For `a^m` at `x` these are N3's first two items, the owner choice being
`e.baseOwners` (`Local3Sound.lean::main_owner_mem`). For `a^c` from `s₁ = s.put P x r₁`: `P ≠ C` (K3), so `s₁`
has the child rows of `s` and the same child slots (`rows_put_ne`, `slots_put_ne`); the guard of `a^c`
reads its own row alone, without quantifiers, so `Cond` holds (`Local3Model.lean::parentCond_childAct`); in (A) its owner choice binds the parent's slot `x`, which is present in
`s₁` as `r₁` is an update or a create of it (`Local3Sound.lean::present_after_main`, `parentChoices_two`); in (U)
and (D) its owners are the base ones. ∎ (`Local3Sound.lean::main_step_M3`, `two_steps_M3`,
`main_step_M3U`, `child_step_M3U`, `main_step_M3D`, `child_step_M3D`.)

**Lemma N5 (reachable states).** A state `M` reaches satisfies `Inv₁` and has one row list per
entity of `M` (`Local3Sound.lean::Inv3`).

*Proof.* By induction on the path. The initial states are those of `M3 M` (R0), which satisfy
both (`Local1Init.lean::inv_init1`, `length_init`). A step by a one-row action is one of `M3 M`, whose action list
holds it (`Local3Model.lean::oneAct_mem`, `Local3Sound.lean::branch_one`: its successors do not read its index). A step by a
two-row action is two steps of `M3 M` (N3, N4; in (R) and (O) N6 and
`Local3Sound.lean::main_step_M3R`, `child_step_M3R`, `main_step_M3O`, `child_step_M3O`), and in
(R) and (O) then the move of the child's owner (N6). A step of `M3 M` keeps both, as `M3 M` is in `Core₂ₐ` (K7; `Inv3.step`), and so does the
move (`Inv3.move`). So every reachable state keeps them (`reach_inv3`; `inv_reach3`). In (R) and (O) a
path of `M` is not one of `M3 M`: no action of `M3 M` changes an owner. ∎

**Lemma N6 (a move).** In (R) and (O), for `e`, `x`, `r₁`, `y`, `r₂` as in N3, a state `t` is a
successor of `s` by `Model.succ2` iff `t = (s.put P x r₁).put C y (moveRow r₂ k x)`, where
`r₂ ∈ Post(a^c, s, y, eo.baseOwners)`, and in (R) under `.optional()` the child at `y` has no
owner on `k` (`Local3Move.lean::succ2_splitR`, `succ2_splitO`). In (O) `r₂` is the child created
unlinked: every key of `C` is `.optional()`, so `a^c`'s owners are the base ones, and the row
`Act.starts2` creates, with `x` on `k`, is `moveRow` of it. `moveRow r k x` is `r` with its owner on key `k` set to
`x`. The move keeps `Inv₁`: owners are not read by `encRow`, the owner stays linked, and the
child's row is present.

*Proof.* `Act.starts2` of a created parent sets the existing child's owner on `k` to the parent's
slot; the child is updated, so its writes and guards read its pre-row, and its successor rows are
those of N2 with the owner moved (`Local3Move.lean::mem_post2R`). `childOk` of an updated child
beside a created parent asks, under `.optional()`, that the child has no owner. The parent's
owners are its base owners, as its keys are `.optional()` (`main_ownersR`). ∎

## Each part at one binding

`Core₂ₐ`'s step lemma sums over all bindings. The two parts of a two-row step take their
bindings from the whole's, so the proof needs the step at one binding.

**Lemma P1 (one binding of `Core₂ₐ`).** Let `a'` be an action of a `Core₂ₐ` model on entity `i`
with built action `b'` (`actOk2`), `s` a state with `Inv₁(s)`, `x ∈ Act.slots a' s`, and `ps`
the slots of the parents a create binds (`ps ∈ parentChoices e s` when `a'` creates, `ps = []`
otherwise). Then `t ∈ Step(b', x :: ps, enc₁(s))` iff `Cond(a', s, x, ownersOf a' e ps)`, the
delete guard `M.deleteOk s i x` when `a'` deletes, and `t = enc₁(s.put i x r)` for some
`r ∈ Post(a', s, x, ownersOf a' e ps)`.

*Proof.* `Core₂ₐ`'s guards on other rows and its quantifiers hold iff `Cond` does, at every
binding the step admits (`Local2Sound.lean::other_guards`, `quant_guards`); the rest is `Core₁`'s step at one
binding (`Local1Sound.lean::bind_step1`). This is `Local3Bind.lean::bind_step2`, read on the
split by R0 (`Local3Sound.lean::bind_step3`). ∎

## The steps of one action

**Lemma A1 (a one-row action).** For `a` with `a.other = none`, its built action `b` and `s` with
`Inv₁(s)`: the successors of `enc₁(s)` by `b` are the encodings of the successors of `s` by `a`.

*Proof.* `a` is an action of `M3 M` and `b` one of `T3 M T` (`Local3.lean::splitB` keeps it); K7 and K2 make
`b` the built action `Core₂ₐ` pairs with `a`. `Core₂ₐ`'s step of one action
(`Local2Sound.lean::act_step2`) and its Lemma S1 give the claim on the split, and R0 reads it on
`(M, T)` (`Local3Sound.lean::one_act_step`). ∎

**Lemma A2 (a two-row action).** For `a` with `a.other = o`, its built action `b` and `s` with
`Inv₁(s)`: `t` is a successor of `enc₁(s)` by `b` iff `t = enc₁(t₀)` for a successor `t₀` of
`s` by `Model.succ2 M m s a j o`.

*Proof.* By B7 a binding of `b` is a pair `x ∈ Act.slots a s`, `y ∈ Act.slots (a^c) s`. Under
it, by B6 and B5, `t ∈ Step(b, d, enc₁(s))` iff (in (U), (D)) the child at `y` has owner `x` on
key `k`, and there is `t₁ ∈ Step(b^m, [x], enc₁(s))` with `t ∈ Step(b^c, d^c, t₁)`.

`b^m` and `b^c` are the built actions `Core₂ₐ` pairs with `a^m` and `a^c`: they are actions of
`T3 M T` named `a.name#main`, `a.name#child`, whose names are distinct (K7), and K7 gives each
model part a built action of its name that `actOk2` accepts. By P1 at `s`, slot `x`, `ps = []`
(in (A) a created parent binds no parent, its keys being `.optional()`):
`t₁ ∈ Step(b^m, [x], enc₁(s))` iff `Cond(a^m, s, x, e.baseOwners)`, in (D) `M.deleteOk s P x`, and
`t₁ = enc₁(s₁)` with `s₁ = s.put P x r₁`, `r₁ ∈ Post(a^m, s, x, e.baseOwners)`
(`Local3Model.lean::ownersOf_main`).

Then `s₁` is a successor of `s` in `M3 M` (N4), so `Inv₁(s₁)` (I). By P1 at `s₁`, slot `y`
(a slot of `a^c` in `s₁`, as in `s`), and `ps = [x]` in (A) (`x` is present in `s₁`, N4) or
`[]` otherwise: `t ∈ Step(b^c, d^c, enc₁(s₁))` iff `t = enc₁(s₁.put C y r₂)` with
`r₂ ∈ Post(a^c, s₁, y, os)`; `Cond` of `a^c` holds as its guard reads its own row alone, without quantifiers
(`Local3Model.lean::parentCond_childAct`), and `a^c` does not delete.
The child's rows in `s₁` are those of `s` (`P ≠ C`), so `Post(a^c, s₁, y, os) = Post(a^c, s, y, os)`.

These are exactly the conditions of N3, so the built successors under the pair `(x, y)` are the
encodings of the model's successors at `(x, y)`, in both directions
(`Local3Sound.lean::two_act_step` for (A), `two_act_stepU`, `two_act_stepD`). In (R) and (O),
where the step moves, the move is B8's on the built side and N6's on the model's:
`two_act_stepR`, `two_act_stepO`. ∎

The order matters in (A): the child's part binds the parent's slot as a present parent, and a
parent the same step creates is present only in `s₁`. The child's part `b^c` likewise reads the child's
guards on `t₁`, where `b` reads them on `S`; B5 shows that `t₁` and `S` agree on what they read.

## The theorem

**Theorem** (`Local3Sound.lean::check3_sound`, `check3_iso`). If `check3 M T β = true`, then

1. a built state `t` is reachable in the built system iff `t = enc₁(s)` for a state `s` reachable
   in `Model.lts M β`;
2. for every reachable `s`, every action name `n` and built state `t`: `enc₁(s)` steps to `t`
   by a built action named `n` iff `t = enc₁(t₀)` for some `t₀` that `s` steps to by the model
   action named `n` (`LocalSound.lean::namedLts`);
3. `enc₁` is injective on the reachable states of `Model.lts M β`.

So `enc₁` is an isomorphism between the reachable part of `Model.lts M β` and that of the built
transition system, mapping each step's action to the built action of its name. As in `Core₀`,
the bound's slots enter only through `β.slots` and the start checks of K7.

*Proof of 2.* Fix a reachable `s`; `Inv₁(s)` by N5. The model's successors labelled with the
action at index `j` are those of `M.acts[j]` (`Local3Sound.lean::mem_succ_at`; `M` has no `.along` path, `Semantics.lean::Model.pathFree`, and no split
use cases, as `Core2a (M3 M)` asks none and `M3` keeps them). A built step by `b` named `n`: `b`
has a model action `a` of its name (K2), the built action of `a`'s name is `b` (K2, distinct
names), and A1 or A2 gives a model step by `a`. Conversely a model step by `a` named `n` is
matched, by A1 or A2, by a step of the built action of its name (K2) (`Local3Sound.lean::succ_enc3`). ∎

*Proof of 1.* `TS.inits T` are the encodings of `Model.inits M β`: this is `Core₁`'s initial-state
lemma (`Local1Init.lean::inits_enc1_of`) for the split pair, which has `M`'s initial states and
`T`'s (R0). Then by induction on the path, in each direction, with 2 at each step. ∎

*Proof of 3.* Two reachable states of `M` satisfy `Inv₁` and
have one row list per entity (N5); `Local1Inj.lean::enc1_inj` on the split pair (E1, reading `Base1` of K7) gives
`s = s'`. ∎

## The Lean proof

`Local3Sound.lean::check3_sound` and `check3_iso` prove the theorem, without `sorry` and on
Lean's standard axioms (`proofs/lean/CheckAxioms.lean`). The lemmas map to Lean as follows.

| Prose | Lean |
|---|---|
| K1–K7 | `Local3Sound.lean::Check3.of`, `Split3`, `twoBOk_links`, `two_ne`, `two_kind`; `Local3Model.lean::twoOk_spec`, `TwoAct.of`, `TwoActU.of`, `TwoActD.of`, `twoU_kind`; `Local3Built.lean::twoParams_spec`; `Local2Sound.lean::check2_parts` |
| R0 | `Local3Model.lean::created_M3`, `inits_M3`; `Local3Sound.lean::eval_T3`, `stepOf_T3` |
| I, E1 (cited) | `Local2Sound.lean::inv_succ2`, `inv_reach2`; `Local1Init.lean::inv_init1`; `Local1Inj.lean::enc1_inj`; `Local2Inj.lean::length_reach2` |
| B1 | `Local3Ren.lean::eval_ren`, `effects_ren`; `Local3Step.lean::renMain_inj`, `renChild_inj` |
| B2 | `Local3Comp.lean::effects_canon`; `Local3Step.lean::effects_frame` |
| B3 | `Local3Comp.lean::effects_split`, `SplitOk`; `Local3Del.lean::effects_split_del`, `SplitDel`, `delStep_applyPick`, `getV_delStep_ne` |
| B4 | `Local3Step.lean::eval_next_congr`, `eval_pre_congr`, `present_congr` |
| B5 | `Local3Step.lean::two_step`, `TwoStep`; `Local3Built.lean::twoStep_of`, `mainB_rest`, `childB_rest`; `Local3Del.lean::two_step_del`, `TwoStepD`, `twoStepD_of` |
| B6 | `Local3Sound.lean::two_step_b`, `two_step_b_del`, `link_eval`, `linkVar_spec`, `all_const`; `Local2Rows.lean::owner_cmp` |
| B7 | `Local3Sound.lean::exists_bindings_two`; `Local1Sound.lean::candidates_row` |
| N1 | `Local3Model.lean::mem_post_nc`, `mem_post2`, `mem_post2U`, `mem_post2D`, `guardHolds_noOther`, `guardHolds_other_row` |
| N2 | `Local3Model.lean::child_post`, `mem_post_childG`, `fill_set` |
| N3 | `Local3Model.lean::succ2_split`, `succ2_splitU`, `succ2_splitD`, `deleteOkExcept_none`, `main_owners`, `skip_owners`; `Local2Sound.lean::post_core2a` |
| N4 | `Local3Sound.lean::main_step_M3`, `two_steps_M3`, `main_step_M3U`, `child_step_M3U`, `main_step_M3D`, `child_step_M3D`, `present_after_main`, `parentChoices_two`; `Local2Sound.lean::succ_core2a_label` |
| N5 | `Local3Sound.lean::reach_inv3`, `Inv3.step`, `Inv3.move`, `inv_reach3` |
| N6, B8 | `Local3Move.lean::succ2_splitR`, `mem_post2R`, `succ2_splitO`; `Local3Sound.lean::two_step_bR`, `enc1_moveRow`, `unlink_eval`, `two_act_stepR`, `two_act_stepO` |
| P1 | `Local3Bind.lean::bind_step2`; `Local3Sound.lean::bind_step3` |
| A1 | `Local3Sound.lean::one_act_step`; `Local2Sound.lean::act_step2` |
| A2 | `Local3Sound.lean::two_act_step`, `two_act_stepU`, `two_act_stepD` |
| The theorem, 2 | `Local3Sound.lean::succ_enc3`, `mem_succ_at` |
| The theorem, 1 | `Local3Sound.lean::check3_sound`; `Local1Init.lean::inits_enc1_of` |
| The theorem, 3 | `Local3Sound.lean::check3_iso` |

The Lean states each built-side lemma for one binding and one pre-state, and B5 for any `S`;
only B6, B7, B8's unlink and move facts, and A2 take `S = enc₁(s)`. The Lean's `Inv1 M T` and `enc1 M T` are the split pair's
by definition (R0), so `Local2Sound.lean::inv_succ2` and `Local3Bind.lean::bind_step2` are applied to `M3 M` and `T3 M T` and read on
`M` and `T` without rewriting `Inv1` or `enc1`; only the built guards' evaluation is rewritten,
by `Local3Sound.lean::eval_T3` (in `bind_step3`).

## What the proof assumes

- **The earlier chapters.** `Core₁`'s and `Core₂ₐ`'s step lemmas, invariant and injectivity
  ([local-check-keys.md](./local-check-keys.md), [local-check-reads.md](./local-check-reads.md))
  are used as proved there. The comparison of rows happens there: this chapter only shows that
  each two-row step is its two parts, on both sides.
- **The model of the step, the dump, domains, order.** As in `Core₀`: the theorem is about
  `TS.succ`, the Lean model of the explorer's step, not the Rust function; `ts_dump.rs` writes
  what the built system holds; successors are compared as sets, and steps by action name,
  not by label (the label's second slot, `Label.slot2`, is not compared).
- **The order of a two-row step.** The split puts the parent's part first. The built action
  applies its effects at once; B3 shows the order does not matter because the two groups write
  disjoint vars, and in (D) because a delete writes only its row's entity's existence and
  columns. An owner var is in no `V(Π)`, so K6 lets a child effect write the child's owner
  vars; the child's part's own `Core₂ₐ` check (K7) is what restricts them to its row.
- **A delete beside a linked child.** In (D) the delete guard of D9 reads the pre-state, where
  the updated child is present and names the parent. When key `k` restricts deletes, the step
  never fires, on either side: `Model.deleteOkExcept` spares only a child the same step deletes.
  The proof does not need this; it is a property of the semantics, which both sides share.
