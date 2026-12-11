# The local check: a built system of Core₀ has its model's transitions

<!-- derived-from ../design/lean-deep-compile.md -->
<!-- derived-from ./semantics.md -->

This document describes main at `9206ab02`.

This document proves, in prose, the soundness theorem of the local check
(`proofs/lean/RdraIsh/Deep/Local.lean::check`, `LocalInit.lean::check_sound`), the check
[lean-deep-compile.md](../design/lean-deep-compile.md) describes: when the check accepts a model of the fragment
`Core₀` and a built system at a bound `β`, the built system's transition system is the model's
at `β`, under an encoding of states. The Lean statement is about that one `β`
(`check M T β = true` is its hypothesis), not about every number of slots. The Lean proof follows it lemma by lemma; each
lemma names the definitions it reads.

Later chapters extend it, each reducing a larger fragment to an earlier one:
[local-check-keys.md](./local-check-keys.md) (`Core₁`: keys, owners and the delete guard),
[local-check-reads.md](./local-check-reads.md) (`Core₂ₐ`: guards that read other rows),
[local-check-two-rows.md](./local-check-two-rows.md) (`Core₃ₐ`: steps that write two rows) and
[local-check-splits.md](./local-check-splits.md) (`Coreₛ`: split use cases).

Code is cited as File.lean::name, relative to `proofs/lean/RdraIsh/Deep/`. Rust paths are
relative to `crates/rdra-ish-core/src/lifecycle/`, and a path that starts with `proofs/` is
from the repository root.

## Contents

1. [The objects](#the-objects)
2. [What the check establishes](#what-the-check-establishes)
3. [The encoding](#the-encoding)
4. [The invariant](#the-invariant)
5. [Locality of a row-local action](#locality-of-a-row-local-action)
6. [The steps of the model](#the-steps-of-the-model)
7. [The theorem](#the-theorem)
8. [The Lean proof](#the-lean-proof)
9. [What the proof assumes](#what-the-proof-assumes)

## The objects

**The model.** `M : Model` is in `Core₀` (`Local.lean::Model.core0`): no splits, no keys, no
variation columns, every action on one entity (`other = none`), and every guard and choice
guard reads only the step's row (`place = param`, no quantifiers), a copy reads only a
column of the step's own row (`Src.own`; `LocalSound.lean::OwnCopies`), and no guard reads an
`.along(...)` path (`Semantics.lean::Model.pathFree`; every later fragment asks the same). `β` is a
bound: `β.slots i` slots of entity `i` and Int values `0..m` with `m = β.intMax`. Its
transition system is `Model.lts M β` (`Semantics.lean`): initial states `Model.inits M β`, and
`s →(l) t` iff `(l, t) ∈ Model.succ M m s`.

**The built system.** `T : TS` (`Built.lean`) is the dump of the built `TransitionSystem`:
entities with slots and vars, vars with domains, bases and starts, actions with params, guards
and effects. Its transition system has initial states `TS.inits T` and steps
`s →(a) t` iff `(a, t) ∈ TS.succ T s`. A built state gives each var `v` a list of values, one
per slot of `v`'s entity; `getV s v k` reads slot `k`, `setV s v k x` writes it.

**Notation.** For a model entity `i`, `ι(i)` is its built entity (`Local.lean::bent`: the one
of the same name). For a column `c` of `i`, `ν(i, c)` is its built var
(`Local.lean::colVar`), when it has one. `E(i) = {exists var of ι(i)} ∪ {ν(i, c)}` are the vars
of entity `i`'s rows.

## What the check establishes

`check M T β = true` gives the following facts (C1–C9).

- **C1 (fragment).** `M` is in `Core₀` and `T` has no clock (`Model.core0`, `T.clock = false`).
- **C2 (entities).** `M` and `T` have the same number of entities, and every model entity has
  a built entity of its name (`initOk`). The built entity names are distinct (`namesOk`), as are
  the model's (by the language, and checked), so `ι` is a bijection that keeps names and the
  model entity of a built entity is the one of its name (`LocalSound.lean::ment`).
- **C3 (entity vars).** Each built entity's existence var is an existence var of it, and each of
  its columns is a column var of it (`entsOk`); no other var is an existence var of it
  (`namesOk`).
- **C4 (vars).** Every built var is the existence var of a built entity whose name a model
  entity has, or the column var of a column of that model entity (`varsOk`), and at most one
  built var per (entity, column name) (`namesOk`); a model entity's column names are distinct
  (`check`); so `ν` is a function and injective.
- **C5 (initial values).** For every model entity `i`: `ι(i)` has `β.slots i` slots, is
  pre-existing iff no action of `M` creates `i`, and has no owners; every var starts at its base
  (`Start.base`); for every column `c` with a var, `encVal(dom ν(i,c), c.base) = base ν(i,c)`, and the
  base values are a row of `V(i)` (`initOk`).
- **C6 (actions).** `M` and `T` have the same number of actions, every action of `M` has a
  built action of its name and every built action a model action of its name (`check`), and
  the built action names are distinct (`namesOk`; the
  build names generated actions apart, `build/actions.rs::name_generated_actions_apart`), so the
  map is a bijection.
- **C7 (row-local).** For each action `a` of `M` on entity `i` with built action `b`: `b` has one
  param, of entity `ι(i)`, role `new` when `a` creates and `existing` otherwise; its guards'
  terms read only that param's slot (`param 0`, `next 0`) of vars in `E(i)`, or are literals,
  and it has no quantifier; its effects write only that param's row: `create 0`, `delete 0`,
  and assignments of literals, transitions and choices of column vars of `ι(i)`
  (`Built.Action.local`).
- **C8 (rows agree).** For each such `a`, `b`, and every row value `x` in `V(i)` (below): the
  encoded rows `Act.post` leaves from `x` (for a create, the absent row at base values alone)
  are exactly the rows slot 0 holds after `b` on the
  built state `oneRow(x)`, whose every slot is at base but slot 0 of `ι(i)`, which holds the
  encoding of `x` (`actOk`).
- **C9 (closure).** Every row `Act.post` leaves from a row of `V(i)` has no owners and no run
  marks, holds values of `V(i)`'s columns when present, and base values otherwise
  (`actOk`).

Here `V(i)` is the set of rows of entity `i` the check ranges over (`rowVals`): for an action
that creates, the absent row at base values; otherwise present rows whose column `c` holds a
value of `Col.domain m c` when `c` has a var, and `c.base` when it has none, with no owners
and no run marks.

## The encoding

**Values.** `encVal(d, v)` (`Local.lean::encVal`) is the index of `v` in the built domain `d`:
an Enum value by its position among the declared values, null first in a nullable domain
(`nenum`, `nbool`, `nullable`, `nint`), `false` before `true`, an Int `n` as `n` (`int`) or
`n + 1` (`nint`). On the values of `Col.domain m c`, `encVal(dom ν(i,c), ·)` is injective, as
each case is.

**States.** For a model state `s` satisfying the invariant (next section), `enc(s)` is the
built state that gives

- the existence var of `ι(i)`, at slot `k`, `encEx((s.row i k).ex)` (absent `0`, present `1`,
  deleted `2`);
- the column var `ν(i, c)`, at slot `k`, `encVal(dom ν(i,c), (s.row i k).vals[c])`;

each var a list of `β.slots i` values. By C3 and C4 every built var is one of these, so
`enc(s)` is defined on every var.

**Lemma E1 (injective).** On states satisfying the invariant, `enc` is injective.

*Proof.* Two such states with equal encodings have, for every entity `i` and slot `k`, the same
existence (`encEx` is injective) and, for every column with a var, the same value (`encVal` is
injective on the column's domain, C4 makes `ν` injective). A column with no var holds its base
in both, by the invariant. Owners and run marks are empty in `Core₀`. ∎

**Lemma E2 (put).** `enc(s.put i k r) = enc(s)` with every var of `E(i)` at slot `k` replaced by
the encoding of `r`.

*Proof.* `State.put` changes only slot `k` of entity `i`; `enc` reads each var of `E(j)` at
slot `k'` from `s.row j k'` alone. ∎

## The invariant

`Inv(s)`: for every entity `i`, `s` has `β.slots i` rows of `i`, each with one value per
column, no owners and no run marks; a column with no var holds its base value; a column with a
var holds a value of its domain; and an absent or deleted row holds the base values.

**Lemma I1.** Every initial state satisfies `Inv`, and `Inv` is closed under `Model.succ`.

*Proof.* In `Core₀`, `Model.inits M β` is one state: each slot of a pre-existing entity present
at base values, each slot of a created one absent at base values (`Model.startVals` with no
variation column, no keys). The base values are the values of a row of `V(i)` (C5), so a
present row at base values satisfies `Inv`. A step replaces one row by a row of `Act.post`
(Lemma S1); from a row of `V(i)` that row has no owners and no run marks, holds the values of a
row of `V(i)` when present, and base values otherwise (C9). Every other row is the one `s` holds, as `State.put`
changes one row. ∎

Every row of a state satisfying `Inv` that an action can bind lies in `V(i)`: a created row is
the lowest absent one, at base values; an updated or deleted row is present, with values in
the domains.

## Locality of a row-local action

Let `b` be a built action satisfying C7 on entity `e = ι(i)`, `S` a built state whose vars have
the slots of their entities, and `k` a slot of `e`. Write `ρ_k(S)` for the row of `S` at slot
`k`: the values `getV S v k` for `v ∈ E(i)`.

**Lemma L1 (guards).** If `S, S'` and `t, t'` satisfy `ρ_k(S) = ρ_{k'}(S')` and
`ρ_k(t) = ρ_{k'}(t')`, then every guard `g` of `b` has
`eval S t [k] [] g = eval S' t' [k'] [] g`.

*Proof.* By induction on `g`. By C7, `g` is built from `tt`, `ff`, `not`, `and`, `or`, `cmp` and
`inn`, and its terms are literals, Int literals, and `slot v (param 0)` or `slot v (next 0)`
with `v ∈ E(i)`. A literal's operand does not depend on the state. `slot v (param 0)` reads
`getV S v k`, which is a component of `ρ_k(S)`, with the domain of `v`, the same on both sides;
`next 0` reads `ρ_k(t)` alike. So every operand is the same on both sides, and `compareOps` and
the connectives return the same value. (Proved in Lean as `eval_local`, for any two slots `k` and `k'`.) ∎

**Lemma L2 (effects).** Every state in `effects b [k] S` agrees with `S` off the slots
`(v, k)` with `v ∈ E(i)`, and the list of rows `ρ_k(t)` for `t ∈ effects b [k] S` depends
only on `ρ_k(S)`: if `ρ_k(S) = ρ_{k'}(S')` then
`[ρ_k(t) | t ← effects b [k] S] = [ρ_{k'}(t') | t' ← effects b [k'] S']`.

*Proof.* `TS.effects` folds the effects in order over `(t, del, ch)`, starting at `(S, [], [])`.
By C7 every effect names param 0, whose slot is `k`, and a var of `E(i)`:

- `create 0` sets the existence var of `e` at `k` to present;
- `delete 0` appends `0` to `del`;
- `assign v 0 (lit x)` sets `v` at `k` to `x`;
- `trans v 0 arms` reads `getV S v k`, a component of `ρ_k(S)`, and sets `v` at `k` to the
  one arm's target, appends `(v, 0, targets)` to `ch`, or, when no arm has that source, changes nothing;
- `choose v 0 vs` appends `(v, 0, vs)` to `ch`.

By induction on the effect list, after each prefix `t` agrees with `S` off `E(i) × {k}`,
`ρ_k(t)` is a function of `ρ_k(S)`, and `del`, `ch` are the same lists for `S` and `S'`
(they record params and values, not slots). The deletes then set the existence var of `e` at
`k` to deleted and each column var of `e` at `k` to its base: by C3 these are vars of `E(i)`.
The choices on param 0 are dropped when `0 ∈ del`, on both sides alike, and each pick sets vars
of `E(i)` at `k` to values that do not depend on the state. So both sides produce the same
picks in the same order, and the claim holds pick by pick. The setters are only ever applied
at slot `k < β.slots i`, inside each var's list. ∎

**Lemma L3 (row step).** Let `P(b, ρ)` be the rows `ρ_0(t)` for `t ∈ effects b [0] oneRow(ρ)`
whose guards hold on `(oneRow(ρ), t)`. Then for every `S` as above and slot `k` of `e`,
`[t | t ← effects b [k] S, guards hold on (S, t)]` is `[S with E(i) at k set to ρ' | ρ' ∈
P(b, ρ_k(S))]`.

*Proof.* By L2 with `S' = oneRow(ρ_k(S))`, `k' = 0` (which holds `ρ_k(S)` at slot 0 by
definition), the successors of `S` are `S` with `E(i)` at `k` set to the rows of the successors
of `oneRow(ρ_k(S))`, in the same order. By L1 a guard holds on `(S, t)` iff it holds on the
corresponding pair at slot 0. ∎

## The steps of the model

**Lemma S1.** For `s` with `Inv(s)`, the successors of `s` under `Model.succ M m` are, for each
action `a` on entity `i` (index `j`) and each slot `k` in `Act.slots a s`, the states
`s.put i k r` for `r ∈ Act.post a m e rowHolds _ [] (s.row i k)`, labelled `(j, k)`.

*Proof.* `Model.succ` is `Model.succActs` plus the split steps, as `M` has no paths
(`Semantics.lean::Model.succ_pathFree`); `M` has no splits. In
`Model.succActs`, `a.other = none`, so the action's successors are, for `k ∈ a.slots s`: none
when `a` deletes and `Model.deleteOk s i k` fails, which never happens as no entity has a key;
for each owner choice, of which there is one, `[]`, as `i` has no keys
(`Act.ownerChoices` is a product over the keys); the rows of `Act.post` with
`holds = Model.guardHolds s i k none`. Every read of a guard of `a` is at `place = param` with
no quantifier (C1), and `Model.readHolds` then evaluates the read's body on the row it is
given, so `Model.guardHolds s i k none x g = rowHolds x g`. The copy reader `Model.parentVal` is
never called, as every copy reads the step's own row, which `Write.options` reads from the row
itself (`LocalSound.lean::post_parent_congr`). ∎

**Lemma S2 (bindings).** For `s` with `Inv(s)` and action `a` on `i` with built action `b`,
`TS.bindings T (enc s) b.params = [[k] | k ∈ Act.slots a s]`.

*Proof.* `b` has one param of `ι(i)` (C7), so its bindings are `[[k] | k ∈ candidates]`. For a
create, `candidates` is the first slot whose existence var holds `0`, and `Act.slots` the first
row whose existence is absent; `encEx` maps absent, and only absent, to `0`. For an update or a
delete, `candidates` are the slots whose existence var holds `1`, and `Act.slots` the present
rows. The slots of `ι(i)` are `β.slots i` (C5), the rows of `i` in `s` too (`Inv`). ∎

## The theorem

**Theorem.** If `check M T β = true`, then

1. `TS.inits T = [enc(s₀)]` where `Model.inits M β = [s₀]`;
2. for every state `s` with `Inv(s)`, the successors agree as sets:
   `[(name of a, t) | (a, t) ← TS.succ T (enc s)]` and
   `[(name of j, enc(t)) | ((j, _), t) ← Model.succ M m s]` have the same members.

Hence `enc` is an isomorphism between the reachable part of `Model.lts M β` and the reachable
part of the built transition system, mapping each step's action to the built action of its
name. The theorem holds at each bound `β` the check accepts: `check M T β = true` is its one
hypothesis (`LocalInit.lean::check_sound`, `LocalInj.lean::check_iso`). The check reads
`β.slots` in C5 alone, and compares the rows of slot 0 (`oneRow`); the slots of `T`'s
entities, which C5 holds to `β.slots`, also give `baseState` its values per var. The theorem is stated at one `β` and relates no
two bounds: it does not carry a pass at one number of slots to another, where the built
system is another `T`.

*Proof of 1.* By C5 every var starts at base, so `TS.inits T` is one state: every existence var
of a pre-existing entity present on each slot, every other existence absent, every column at its
base on each slot. `s₀` has the same entities pre-existing (C5's birth clause), rows present or
absent alike, and every column at its base value, whose encoding is the var's base (C5). ∎

*Proof of 2.* Fix an action `a` of `M` on entity `i`, its built action `b` (C6), and a slot `k`.
By S2 the built system binds `b` at `k` iff the model binds `a` at `k`. The model's successors at
`k` are `s.put i k r` for `r ∈ Act.post(…, x)` with `x = s.row i k` (S1). Since `x ∈ V(i)`
(the remark after I1), C8 gives: the encodings of these `r` are exactly `P(b, enc(x))`, the rows
slot 0 of `oneRow(enc(x))` holds after `b`'s effects with guards holding. By L3 applied to
`S = enc(s)`, whose row at `k` is `enc(x)`, the built successors at `k` are `enc(s)` with `E(i)`
at `k` set to each row of `P(b, enc(x))`; by E2 these are the states `enc(s.put i k r)`.
Summing over the actions, which C6 puts in bijection by name, and their slots gives the claim. ∎

*Proof of the isomorphism.* By induction on the length of a path: the initial states
correspond (1); `Inv` holds of every reachable state of the model (I1); from corresponding states
the successors correspond, action by action (2); and `enc` is injective on states satisfying
`Inv` (E1), so it maps the model's reachable states one to one onto the built system's. ∎

## The Lean proof

`LocalInit.lean::check_sound` proves the theorem, without `sorry` and on Lean's standard axioms
(`proofs/lean/CheckAxioms.lean`): if `check M T β = true`, the states `builtLts T` reaches are the
encodings `enc M T s` of the states `Model.lts M β` reaches, and from each such `s` the built
steps by the action of a name are the encodings of the model's steps by the action of that name
(`namedLts`). The lemmas map to Lean as follows.

| Prose | Lean |
|---|---|
| C1–C9 | `LocalSound.lean::Checked.of` (the Booleans of `check`), `entsOk_spec`, `mem_vars_of_ok`, `ment_of_bent`, `rowLocal_of_local`, `actOk_row` |
| E2 | `LocalSound.lean::enc_put` (off slot `k`), `getV_enc` (at slot `k`) |
| I1 | `LocalInit.lean::inits_inv` (initial states), `LocalSound.lean::inv_succ` (steps), `inv_reach` |
| L1 | `LocalSound.lean::eval_local` |
| L2 | `LocalSound.lean::effects_agree`, `effects_touch` |
| L3 | `LocalSound.lean::posts_agree`, `slot_step` (with C8 and E2) |
| S1 | `LocalSound.lean::succ_core0_label`, `succ_core0` |
| S2 | `LocalSound.lean::bindings_enc` |
| The theorem, 1 | `LocalInit.lean::inits_sound`, `inits_enc` |
| The theorem, 2 | `LocalSound.lean::act_step`, `succ_enc` |
| E1 | `LocalInj.lean::enc_inj`, with `length_reach` |
| The isomorphism | `LocalSound.lean::reach_enc`, `LocalInit.lean::check_sound`, `LocalInj.lean::check_iso` |

The Lean `Inv` (`LocalSound.lean::Inv`) asks of every row that it has an encoding (`encRow` is
`some`), in addition to the prose's domains: `encVal` is injective on every value it encodes
(`LocalInj.lean::encVal_inj`), so E1 needs the domains only for a row's length and for columns with no var
(`LocalInj.lean::row_eq`). E1 also reads that a model entity's
column names are distinct, which the check tests (C4), and that a reachable state has one row
list per model entity (`length_reach`).

Beside the comparison of rows, the check tests these facts: the built entity
names, the column vars per (entity, name), the existence vars per entity and the built action
names are each distinct (`namesOk`), the model entity names too, every built action has a model
action of its name, a create is checked on the base row (C8), the base values are a row of
`V(i)` (C5), a row `Act.post` leaves stays in `V(i)`, rows not present at base (C9), and
a model entity's column names are distinct (C4, for E1).

## What the proof assumes

- **The model of the step.** The theorem is about `TS.succ`, the Lean model of the explorer's
  step (`Built.lean`), not the Rust function. That they agree is tested, not proved:
  `deep-compile-check` replays every dumped system without a clock with `TS.succ` and requires
  the builder's own counts of states and of distinct labelled edges.
- **The dump.** `ts_dump.rs` writes what the built `TransitionSystem` holds; it renames ids to
  indices and drops what the step does not read, among it sites, the reasons of guards, and the
  forms of a choice of numbers and of an addition that do not depend on the bounds
  (the `numbers` of a `types.rs::Effect::Choose` and the `offset` of an `Effect::Transition`;
  the step reads their expansions at the bounds).
- **Domains.** The value written by a literal assignment or a choice is taken as written: the
  built domain's size is not checked against it. C8 compares the written values with the
  encodings of the model's, which lie in the domains by C9, so an out-of-domain value would make
  C8 fail. For an Int column this reads the built Int range as `0..β.intMax`: the check does
  not compare `T.intMax` with `β.intMax`, and the dump writes both from the run's one bound.
- **Order and multiplicity.** Successors are compared as sets (`sameSet` in `actOk`), and edges
  by the action's name, not its index or binding.
