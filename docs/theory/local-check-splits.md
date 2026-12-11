# The local check of split use cases: a built system of Coreₛ has its model's transitions

<!-- derived-from ../design/lean-deep-compile.md -->
<!-- derived-from ./local-check.md -->

This document describes main at `9206ab02`.

This document proves, in prose, the soundness of the local check of split use cases
(`LocalS.lean::checkS`): when the check accepts a model with one split use case and a built
system, the built system's transition system is the model's, under an encoding of states, at
the bound the check accepts. It is the last chapter of the local check's proofs:
[local-check.md](./local-check.md) proves `Core₀`, [local-check-keys.md](./local-check-keys.md)
`Core₁`, [local-check-reads.md](./local-check-reads.md) `Core₂ₐ`, and
[local-check-two-rows.md](./local-check-two-rows.md) `Core₃ₐ`. This one reduces `Coreₛ` to
`Core₂ₐ` and uses that chapter's unpacking of the check (`check2_parts`), its step lemmas and its
invariant step as proved.

Code is cited as File.lean::name, relative to `proofs/lean/RdraIsh/Deep/`; Rust paths are
relative to `crates/rdra-ish-core/src/lifecycle/`; a path that starts with `proofs/` is from
the repository root. The Lean proof
follows the lemmas below one for one (the table at the end).

## Contents

1. [The objects](#the-objects)
2. [What the check establishes](#what-the-check-establishes)
3. [The encoding](#the-encoding)
4. [The built side](#the-built-side)
5. [The model side](#the-model-side)
6. [The run marks](#the-run-marks)
7. [The steps](#the-steps)
8. [The theorem](#the-theorem)
9. [The Lean proof](#the-lean-proof)
10. [What the proof assumes](#what-the-proof-assumes)

## The objects

**The split use case (D10).** A use case whose writes form `k ≥ 2` transaction groups is `k`
actions, its steps `a_0, …, a_{k-1}` (`Split.steps`), run in order. `M.splits = [sp]`: the model
has one split use case, and its steps write distinct entities `e_0, …, e_{k-1}`. A row carries a
run mark per split use case (`Row.runs`, `Row.run r 0`): `0` (none) or one more than the number `n` of the last
step that bound it (`nextMark`). Step `n` (`Model.splitSucc M m s 0 n sp a_n`):

- binds its own row at a slot `i ∈ Act.slots a_n s` (D7), whose mark is `0` unless `a_n`
  creates it;
- binds, for each earlier step `s < n`, a row of `e_s` whose mark is `n`, present or not
  (`Earlier`): the list `earlier(n) = [e_0, …, e_{n-1}]` (`eraseDups` of the earlier steps'
  entities, which is the list itself as they are distinct);
- moves its own row as an action of its kind moves it (D8, `Act.post`), with the guards of D5;
- sets the mark of every row it binds to `next(n)`: `n + 1`, or `0` after the last step
  (`LocalS.lean::nextMark`).

Its label is `(0, i, 1000 + n)`: split use case `0`, slot `i`, and `slot2 = 1000 + n`.
`Model.succ M m s` is the use cases' successors (`Model.succActs`) followed by the split
steps', as a model of the fragment has no `.along(...)` path (`Semantics.lean::Model.succ_pathFree`).

**The model without the split.** `MS M` (`LocalS.lean::MS`) has no split and the steps appended
to the use cases as ordinary actions: `(MS M).acts = M.acts ++ [a_0, …, a_{k-1}]`.

**The built system.** `T`, as in [local-check.md](./local-check.md#the-objects). The build
writes the mark of step `s`'s entity, for `s < k - 1`, as a run var `E._run_UC` of `e_s`'s
built entity, on an enumeration of `k` values; the last step's entity has none, since no step
after it reads its mark. The check asks of step `n`'s built action `b_n` its own params first and then one `Earlier`
param per earlier step, in step order (S5). The build writes the written rows' params, then
the `Earlier` params, ordered by built entity and then step (`build/actions.rs::usecase_action`),
and adds any `parent` param after them (`build/links.rs`, `build/sets.rs`).

**The built system without the run vars.** Let `r0 = |T.vars| - (k - 1)`. `TSk T r0`
(`LocalS.lean::TSk`) keeps the vars before `r0` and replaces each action `b` by
`stripRunK r0 b` (`LocalS.lean::stripRunK`): `b` without its guards that read a var from `r0` on
(`Pred.readsFrom`), its effects that write one (`Eff.runFrom`), and its `Earlier` params
(`notEarlier`).

**The model's names.** A built step is labelled by its action's name; a model step by
`Model.stepName` (`LocalSReach.lean::Model.stepName`): a use case's label `(j, i)` by
`M.acts[j]`'s name, a split step's label `(0, i, 1000 + n)` by `a_n`'s name.
`LocalSReach.lean::namedLtsS` is `Model.lts M β` with these names.

## What the check establishes

`checkS M T β = true` gives the following facts (`LocalSSound.lean::SCtx.of` unpacks them into
`SCtx`).

- **S1 (shape).** `M.splits = [sp]`, `k = |sp.steps| ≥ 2`, `k - 1 ≤ |T.vars|`, and the steps'
  entities are distinct (`Nodup'`).
- **S2 (names).** The action names of `MS M` are distinct: the use cases' and the steps'.
- **S3 (run vars).** For `s < k - 1` the var `r0 + s` is a run var of the built entity of
  `e_s` (`bent`) for this use case, at base `0`, starting at base, on an enumeration of `k`
  values (`LocalS.lean::runVarOk`, `LocalSSound.lean::SCtx.var`).
- **S4 (entities).** Every built entity's existence var and column vars lie before `r0`
  (`LocalSBuilt.lean::RunVarK`, `LocalSSound.lean::SCtx.run`).
- **S5 (each step).** For each `n < k` the built action `b_n` of `a_n`'s name passes `stepOkK`
  (`LocalS.lean::stepOkK`, `LocalSSound.lean::StepOk`). With `L = |b_n.params| - n`:
  - its params are `P ++ earlierParams(n)`: `L` params that are not `Earlier`, then, for each
    `s < n`, a param of `e_s`'s built entity with role `Earlier (s + 1)`
    (`LocalS.lean::earlierParams`);
  - its guards that read a run var are, in order, the guards `run_v(param p) == x` of the
    triples `(v, p, x)` of `runGuardsK r0 L n k a_n.kind` (`LocalS.lean::runGuardsK`):
    `(r0 + n, 0, 0)` when `n + 1 < k` and `a_n` does not create, then `(r0 + s, L + s, n)` for
    each `s < n`;
  - its effects that write a run var are, in order, the assignments `assign v p (lit x)`
    of the triples of `runAssignsK r0 L n k` (`LocalS.lean::runAssignsK`): `(r0 + n, 0, n + 1)`
    when `n + 1 < k`, then `(r0 + s, L + s, next(n))` for each `s < n`;
  - its other guards read and its other effects bind only params below `L`.
- **S6 (other actions).** Every built action of no step's name reads and writes no run var and
  has no `Earlier` param.
- **S7 (the rest).** `check2 (MS M) (TSk T r0) β`: `Core₂ₐ`'s check of the model without the
  split against the built system without the run vars
  ([local-check-reads.md](./local-check-reads.md)). It gives `Base1 (M2 (MS M)) (TSk T r0) β`,
  `Core2a (MS M)`, a built action `stripRunK r0 b` passing `actOk2` for every action of `MS M`,
  distinct built action names, and a model action of `MS M` of every built action's name
  (`Local2Sound.lean::check2_parts`).
- **S8 (no copies).** No write of an action of `MS M` copies (`SCtx`'s `hcopies`).

## The encoding

**Run columns.** For an entity `e` and a model state `s`, the run column of `e` is the list of
its rows' marks, `runCol e s = [Row.run r 0 | r ← s.rows e]` (`LocalSReach.lean::runCol`). The
run columns of `s` are those of the run entities `R = [e_0, …, e_{k-2}]`
(`LocalSReach.lean::SCtx.runEnts`, `SCtx.cols`).

**States.** `encS(s) = enc1_{MS M, TSk T r0}(s) ++ cols(s)` (`LocalSReach.lean::encS`,
`SCtx.enc`): the encoding of `Core₁` (and `Core₂ₐ`) of the model without the split in the built
system without the run vars, then one list per run var, its run column. `enc1` does not read
the run marks (`LocalSModel.lean::enc1_erase`), and its length is `r0`
(`LocalSReach.lean::SCtx.length_enc1`), so the run var `r0 + s` reads the run column of `e_s`.

**Erasure.** `eraseS s` (`LocalSModel.lean::eraseS`) is `s` with every row's marks removed
(`eraseRow`). It keeps each row's existence, values and owners, so every function of the model
that reads only those agrees on `s` and `eraseS s`: the slots an action binds
(`LocalSModel.lean::slots_erase`), its owner choices (`ownerChoices_erase`), the delete guard
of D9 (`deleteOk_erase`), the rows a step of an action without copies (S8) leaves, without their marks (`post_erase`), and the
reads of other rows and their counts (`LocalSCore2.lean::readHolds_erase`, `linkedCount_erase`,
`parentCond_erase`). The erasure commutes with a put
(`LocalSModel.lean::put_erase`): `eraseS(s.put e i r) = (eraseS s).put e i (eraseRow r)`.

## The built side

Write a built state as `S0 ++ Rs`, with `|S0| = r0` and `Rs` the run columns.

**Lemma B1 (actions that leave the run vars alone).** If every effect of a built action `b`
that writes a var from `r0` on is an assignment of a literal (`RunAssignsK`), then
`T.effects b bd (S0 ++ Rs)` is
`[t0 ++ runsAfterK r0 bd b.effects Rs | t0 ← (TSk T r0).effects b' bd S0]`, where `b'` is `b`
without those assignments and `runsAfterK` applies them to the run columns in order. A guard
that reads no var from `r0` on reads `(S0 ++ Rs, t0 ++ Rs')` as `TSk T r0` reads `(S0, t0)`;
the candidates and bindings of params on `S0 ++ Rs` are those on `S0`.

*Proof.* `TS.effects` folds the effects over `(t, del, ch)`, then applies the deletes and one
pick of the choices. By S4 an effect that is not a run assignment writes a var below `r0`: a
create writes the entity's existence var, a delete (applied after the fold, `delStep`) its
existence var and columns, an assignment, transition or
choice its own var (`lt_of_runFrom`). `setV` of a var below `r0` acts on the prefix `S0` alone
(`setV_app_lt`), and one of `r0 + i` on the column `Rs[i]` alone (`setV_app_ge`, `setCol`). So
by induction on the effect list the fold over `S0 ++ Rs` is the fold of `TSk T r0` over `S0`
with the run assignments applied to `Rs` (`fold_appK`); `TSk T r0` reads the same vars below
`r0` (`RunVarK.var?`). A delete and a pick write only vars below `r0` (`delStep_appK`,
`dels_appK`, `applyPick_appK`), and lengths are kept (`length_effects`). A guard's operands
read `getV` at vars below `r0`, which is `getV` of the prefix (`getV_app_lt`, `eval_TSk`,
`eval_appK`); a candidate reads its entity's existence var, below `r0` by S4
(`candidates_appK`, `bindings_appK`). ∎

**Lemma B2 (an ordinary built action).** A built action `b` of no step's name is its own
stripped action (`stripRunK r0 b = b`), and
`t ∈ stepOf T b (S0 ++ Rs)` iff `t = t0 ++ Rs` for some `t0 ∈ stepOf (TSk T r0) b S0`.

*Proof.* By S6 `b` has no run guard, no run assignment and no `Earlier` param, so stripping
removes nothing (`SCtx.strip_other`), `runsAfterK` leaves `Rs` as it is, and B1 applies with
`b' = b` (`SCtx.step_other`). ∎

**Lemma B3 (a step's built action under one binding).** Let `b = b_n` and bind its own params
to `bd` (`|bd| = L`) and its `Earlier` params to `js`. Then `t` is a successor of `b` under
`bd ++ js` from `S0 ++ Rs` whose guards hold iff

1. the run guards hold on the columns: for each `(v, p, x)` of `runGuardsK r0 L n k a_n.kind`,
   `Rs[v - r0][(bd ++ js)[p]] = x`; and
2. `t = t0 ++ specFold(bd ++ js, runAssignsK r0 L n k, Rs)` for a successor `t0` of the
   stripped action `stripRunK r0 b` under `bd` from `S0` whose guards hold, where `specFold`
   sets, for each `(v, p, x)` in order, slot `(bd ++ js)[p]` of column `v - r0` to `x`
   (`LocalSSound.lean::specFold`).

*Proof.* By S5 the run assignments are exactly the listed literals, so `RunAssignsK` holds
(`runAssignsK_of`) and their effect on the columns is `specFold`
(`runsAfterK_filter`, `runsAfterK_spec`); B1 gives the successors. The other effects bind only
params below `L`, where `bd ++ js` and `bd` agree (`getD_append_lt'`), so the effects of `b`
without its run assignments under `bd ++ js` are those of `stripRunK r0 b` under `bd`
(`Local3Ren.lean::effects_ren` with the identity renaming). The guards split into those that
read a run var and the rest (`Local2Rows.lean::all_partition`). The rest read no run var and only params below
`L`, so by B1 and `Local3Ren.lean::eval_ren` they read as the stripped action's do under `bd`.
A run guard `run_v(param p) == x` reads `Rs[v - r0]` at slot `(bd ++ js)[p]`: S3 gives the
var an enumeration domain, on which `compareOps` compares codes for equality
(`LocalSSound.lean::eval_runGuardK`), and every triple's var is `r0 + i` with `i + 1 < k` (`runGuardsK_mem`). ∎

## The model side

**Lemma M1 (a step of the model).** For `n < k`, `(l, t) ∈ Model.splitSucc M m s 0 n sp a_n` for
some `l` iff there are an entity `e = M.ents[a_n.ent]`, a slot `i ∈ Act.slots a_n s` with
`a_n` creating or `Row.run (s.row e_n i) 0 = 0`, the delete guard of D9 when `a_n` deletes,
owners `os` of `Act.ownerChoices`, a row `r` the step's row moves to, and slots
`js = [j_0, …, j_{n-1}]` with `j_s` a slot of `e_s` whose row has mark `n`, such that

`t = markRows(next(n), [(e_0, j_0), …, (e_{n-1}, j_{n-1})], s.put e_n i (r.setRun 0 next(n)))`,

where `markRows(v, bound, t)` puts, in order, each bound row back with mark `v`
(`LocalSModel.lean::markRows`). The row `r` ranges over `Act.post` with the guards of D5; when
these are `Core₂ₐ`'s, as here, it ranges over
`(paramAct a_n).post` where `parentCond (MS M) s a_n i os` holds, and the owners over
`(paramAct a_n).ownerChoices` (`LocalSReach.lean::SCtx.mem_split`).

*Proof.* Unfold `Model.splitSucc`. The earlier entities are the first `n` steps' entities
without repeats, which are distinct (S1, `eraseDups_of_nodup'`, `nodup'_take`). The bound rows
range over the product of the candidate lists, one per earlier entity, each the slots whose
mark is `n`; a pick of that product is the zip of the earlier entities with a list `js` of
candidates (`mem_cartesian_pairs`). The rest is the unfolding (`LocalSModel.lean::mem_splitN`,
which takes the step's row successors as a parameter). For `Core₂ₐ`, `Local2Sound.lean::post_core2a` reads the
guards: the successors are `(paramAct a_n).post` where `parentCond` holds, else none; and the
owner choices of `paramAct a_n` are those of `a_n`, as a create reads only parents of
mandatory keys (`LocalSCore2.lean::ownerChoices_paramAct`). ∎

**Lemma M2 (a use case's step).** For `j < |M.acts|`, the successors of `M.succActs` labelled
`j` are those of `MS M` labelled `j` (`LocalSModel.lean::succActs_MS`), which `Core₂ₐ`'s step
lemma characterises (`Local2Sound.lean::succ_core2a_label`, `LocalSReach.lean::SCtx.succActs_iff`):
`s.put a.ent i r` for `a = M.acts[j]`, `i ∈ Act.slots a s`, the delete guard, owners of
`(paramAct a).ownerChoices`, `parentCond (MS M) s a i os`, and `r ∈ (paramAct a).post`. Its
label has no `slot2` (`succActs_label`), so `Model.stepName` names it by `M.acts[j]`.

**Lemma M3 (the successors).** `(l, t) ∈ Model.succ M m s` iff it is a use case's successor or,
for some `n` with `sp.steps[n] = a_n`, a step's (`SCtx.mem_succ`); the latter's label is
`(0, i, 1000 + n)` (`splitSucc_label`), named `a_n`'s name (`SCtx.stepName_split`).

## The run marks

**The invariant.** `RunInvK(R, s)` (`LocalSReach.lean::RunInvK`): every row of every entity
`e` of `s` has no mark, or `e ∈ R` and the row carries one mark `[v]` with `v ≠ 0`; and an
absent row has no mark. `Inv(s) = Inv1(MS M, TSk T r0)(eraseS s) ∧ RunInvK(R, s)`
(`SCtx.Inv`): `Core₁`'s invariant of the rows without their marks, and the marks as described.

Write `Runs01(r)` for "`r` has no mark or one non-zero mark". Under it the mark list is a
function of `Row.run r 0` (`run_eq_runs`), and `r.setRun 0 v` has the mark list `[]` if `v = 0`
and `[v]` otherwise, whose run is `v` (`setRun_runsK`, `setRun_runK`).

**Lemma R1 (a step's own row).** If `RunInvK(R, s)`, no write of `a` copies (S8), `i ∈ Act.slots a s` and `r` is a row
`Act.post` leaves from `s.row a.ent i`, then `r` keeps the marks of `s.row a.ent i`, `r` is not
absent, and `RunInvK(R, s.put a.ent i r)`; and the run column of every entity is unchanged by the
put (`LocalSReach.lean::post_runs_eqK`, `post_ne_absent`, `RunInvK.post`, `runCol_postK`).

*Proof.* `Act.post` keeps a row's marks unless it creates it, when the new row has none
(`LocalSModel.lean::post_runs`). A create binds an absent slot (`Act.slots`), whose row has no
mark by the invariant, so the marks are kept either way. The new row is present after a create
or an update of a present row, and deleted after a delete (`Props.lean::Act.post_shape`). The run column of
`a.ent` changes at slot `i` to the same mark, so it is unchanged; the others are not touched. ∎

**Lemma R2 (marked rows).** If `RunInvK(R, t)`, the entities of `bound` are distinct and in
`R`, and each bound row has a non-zero mark, then `RunInvK(R, markRows(v, bound, t))`. If the
bound slots exist, `eraseS(markRows(v, bound, t)) = eraseS t`. If `(y, j) ∈ bound`, the run
column of `y` after it is the one before with slot `j` set to the run of the bound row with mark
`v`; if `y` is no bound entity, it is unchanged (`RunInvK.markRows`, `markRows_erase`,
`runCol_markRows`, `runCol_markRows_ne`).

*Proof.* By induction on `bound`. A bound row with a non-zero mark is not absent (the
invariant), and setting its mark to `v` gives `[]` or `[v]` on an entity of `R`. The entities are
distinct, so a later pair reads a row no earlier put changed (`State.row_put_other`). Erasing
the marks of a put of a row's own erased value is the identity (`put_row_self`). ∎

**Lemma R3 (the columns after a split step).** In the situation of M1 and B3, with
`bd[0] = i` and `|bd| = L > 0`,

`cols(markRows(next(n), zip(earlier(n), js), s.put e_n i (r.setRun 0 next(n))))
 = specFold(bd ++ js, runAssignsK r0 L n k, cols(s))`

(`LocalSReach.lean::SCtx.cols_step`).

*Proof.* Compare the two lists column by column (`ext_getD`). Each assignment of
`runAssignsK` names a distinct run var (`nodup_runAssignsK`), so column `c` of the right side is
column `c` of `cols(s)` with at most one slot set: by the triple whose var is `r0 + c`, if any
(`getD_specFold`, `find_runAssignsK`). That triple is `(r0 + n, 0, n + 1)` when `c = n` and
`n + 1 < k`, setting slot `bd[0] = i` to `n + 1`; `(r0 + c, L + c, next(n))` when `c < n`,
setting slot `(bd ++ js)[L + c] = j_c` to `next(n)`; and none otherwise. On the left, column
`c` is the run column of `e_c`. If `c = n`, `e_n` is no earlier entity (S1), so the marking
leaves it, and the put sets slot `i` to the run of `r.setRun 0 next(n)`, which is `next(n) =
n + 1` (R1 gives `Runs01(r)`). If `c < n`, `(e_c, j_c)` is bound, so R2 sets slot `j_c` to
`next(n)`, and the put on `e_n ≠ e_c` leaves the column. Otherwise neither touches `e_c`. ∎

**Lemma R4 (Inv is invariant).** `Inv` holds of every initial state of `M` and of every
successor of a state satisfying it (`SCtx.inv_init`, `SCtx.inv_succ`, `SCtx.inv_reach`).

*Proof.* An initial state has no marks (`Model.inits` builds rows without them,
`LocalSReach.lean::init_runs`), so it is its own erasure (`eraseS_of_runs`) and `RunInvK` holds;
`Model.inits` of `M` and of `MS M` agree (`inits_MS`: `Model.created` reads every action, the
steps included, in both), so `Inv1` holds by `Core₁`'s Lemma I0 on `M2 (MS M)`
(`Local1Init.lean::inv_init1`, with `Local2Rows.lean::core1_M2`). For a use case's step (M2),
the erased successor is the successor, by the same action, of the erased state
(`LocalSModel.lean::put_erase`, `post_erase`, `LocalSCore2.lean::parentCond_erase`), so `Inv1`
holds after it by `Core₂ₐ`'s `Local2Sound.lean::inv_succ2` (`LocalSReach.lean::SCtx.inv_erase`);
`RunInvK` holds by R1. For step `n` (M1), the erased successor is the erased put of `r`, since
the mark of a put row and the marked rows are invisible to the erasure (`eraseRow_setRun`, R2), and that is a step of `MS M` by `a_n` at index
`|M.acts| + n` (`SCtx.idx`); so `Inv1` holds as before. `RunInvK` holds by R1 for the own row
(its mark `next(n)` is `0` or `n + 1` on `e_n`, which is in `R` when `n + 1 < k`), and by R2 for
the marked rows (their entities `e_0, …, e_{n-1}` are distinct and in `R`, and each had mark
`n ≥ 1`). ∎

## The steps

Fix a state `s` with `Inv(s)`. The built state `encS(s)` is `S0 ++ Rs` with
`S0 = enc1(s) = enc1(eraseS s)` and `Rs = cols(s)`.

**Lemma P1 (an ordinary action).** For a built action `b` of no step's name,
`t ∈ stepOf T b (encS s)` iff `t = encS(t')` for a successor `t'` of `M.succActs` by the use case
of `b`'s name (`SCtx.step_ord`).

*Proof.* By B2, `t = t0 ++ cols(s)` for `t0 ∈ stepOf (TSk T r0) b (enc1 s)`. `Core₂ₐ` names a
model action `a` of `MS M` for `b` (S7); it is a use case, not a step, as the names differ.
`Core₂ₐ`'s step of `a`, read on `eraseS s`, which satisfies `Inv1`, gives
`t0 = enc1(s.put a.ent i r)` exactly for the `i`, `os`, `r` of M2
(`LocalSCore2.lean::act_erase2`, from `act_step2Q`, with the erasure lemmas). By R1 the run
columns of `s.put a.ent i r` are those of `s` (`LocalSReach.lean::SCtx.cols_post`), so `t = encS(s.put a.ent i r)`.
Both directions follow; the names agree as `MS M`'s names are distinct (S2, `name_inj`). ∎

**Lemma P2 (a step's action).** For `n < k` and `b = b_n`, `t ∈ stepOf T b (encS s)` iff
`t = encS(t')` for some `t'` with `(l, t') ∈ Model.splitSucc M m s 0 n sp a_n`
(`SCtx.step_n`).

*Proof.* The bindings of `b` on `S0 ++ Rs` are those on `S0` (B1), and its params are its own
`P` (the first `L`, which are `stripRunK r0 b`'s, `LocalSSound.lean::StepOk.params`) followed by the `Earlier`
ones (S5), so a binding is `bd ++ js` with `bd` a binding of `P` and `js` one of the `Earlier`
params (`LocalSReach.lean::bindings_append`). An `Earlier` param's candidates are every slot of its entity
(`TS.candidates`), whose number is the entity's row count by `Inv1` of `eraseS s`; so `js`
ranges over the lists with `j_s` a slot of `e_s` (`mem_bindings_range`). `L > 0`, as the
stripped action passes `actOk2` (S7), hence `actOk1` (`Local2Sound.lean::actOk1_of_actOk2`), and so
has its row's param first (`LocalSReach.lean::params_head`).

Fix `bd`, `js`. By B3, `t` is a successor iff the run guards hold on `cols(s)` and
`t = t0 ++ specFold(bd ++ js, …, cols(s))` for a guarded successor `t0` of the stripped action
under `bd`. The run guards say (`SCtx.runGuards_iff`): if `n + 1 < k` and `a_n` does not create,
the row of `e_n` at `bd[0]` has mark `0`; and for each `s < n`, the row of `e_s` at `j_s` has mark
`n`. `Core₂ₐ`'s step of `a_n` at the bindings whose row is `bd[0] = i`
(`LocalSCore2.lean::act_at_erase2`) gives `t0 = enc1(s.put e_n i r)` exactly for the `i`, `os`,
`r` and `parentCond` of M1. These are M1's conditions: the own row's mark is `0` when the step
does not create and `n + 1 < k` by the guard, and when `n + 1 = k` because `e_{k-1}` is no run
entity, so its rows have no mark (`LocalSReach.lean::RunInvK.ne`); the earlier rows' marks are `n` by the guards.
The model's successor `t'` of M1 has `enc1(t') = enc1(s.put e_n i r)` (R2 and
`enc1_put_setRun`), and its run columns are `specFold(…)` by R3. So `t = encS(t')`. Both
directions follow. ∎

**Lemma P3 (names).** A built action of a step's name is that step's built action: the built
names are distinct (S7), and `b_n` was found by `a_n`'s name. The model's steps of a name are
those of the one action of `MS M` of that name (S2): a use case's, or a split step's
(`SCtx.named_iff`). So for every built action `b`, `t ∈ stepOf T b (encS s)` iff
`t = encS(t')` for a model step `(l, t')` from `s` with `Model.stepName l = b.name`
(`SCtx.step_named`); and every model step's name is some built action's (`SCtx.built_of_named`).

## The theorem

**Theorem** (`LocalSReach.lean::checkS_sound`, `checkS_iso`). If `checkS M T β = true`, then

1. a built state is reachable in `T` iff it is `encS(s)` for a state `s` reachable in
   `Model.lts M β`;
2. from such `s`, the built steps by an action of a name are the encodings of the model's steps
   by the action of that name, a split step's by its step's (`namedLtsS`);
3. `encS` is one to one on the model's reachable states.

*Proof of the initial states.* `TS.inits T` is the product of each var's starts
(`Local1Init.lean::inits_cart`). The vars before `r0` give `(TSk T r0)`'s initial states: a var
below `r0` has the same starts in both (`LocalSReach.lean::SCtx.perVar_TSk`). The run var of `e_s` starts at
base `0` on every slot of its entity (S3), one list `replicate(slots, 0)`
(`SCtx.perVar_run`), so `TS.inits T = [S0 ++ Z | S0 ∈ TS.inits (TSk T r0)]` with `Z` the
zero columns (`SCtx.inits`, `cartesian_append_singles`). By S7 and `Core₂ₐ`'s initial states,
`S0` ranges over `enc1(s)` for `s ∈ Model.inits (MS M) β = Model.inits M β`
(`Local1Init.lean::inits_enc1_of`, `Local2Sound.lean::inits_M2`, `LocalSReach.lean::inits_MS`). An initial state
has no marks, so its run columns are `Z`: each has as many rows as slots (`Inv1`) and every run
`0` (`SCtx.inits_enc`). ∎

*Proof of 1 and 2.* Let `s` be reachable; `Inv(s)` (R4). P1 and P2, combined by P3, give 2
(`SCtx.sound`). For 1, by induction on the length of a path: the initial states correspond
(above), and from corresponding states the successors correspond (2), every model step having a
name some built action has (P3). ∎

*Proof of 3.* Let `s`, `s'` be reachable with `encS(s) = encS(s')`. The two parts have the same
lengths (`r0` and the run columns), so `enc1(s) = enc1(s')` and `cols(s) = cols(s')`. Then
`enc1(eraseS s) = enc1(eraseS s')`, and by `Core₁`'s Lemma E1₁ (`Local1Inj.lean::enc1_inj`, on
`M2 (MS M)`, whose reachable states keep one row list per entity, `LocalSReach.lean::SCtx.length_reach`, and
satisfy `Inv1` after erasure, R4), `eraseS s = eraseS s'`. Every row of `s` and `s'` satisfies
`Runs01`; on an entity outside `R` both have no mark, and on `e ∈ R` the marks are a function of
the run, which the run column gives. So the rows agree in existence, values, owners and marks,
and `s = s'` (`eq_of_eraseK`, `SCtx.enc_inj`). ∎

## The Lean proof

`LocalSReach.lean::checkS_sound` and `checkS_iso` prove the theorem, without `sorry` and on
Lean's standard axioms (`proofs/lean/CheckAxioms.lean`). The lemmas map to Lean as follows.

| Prose | Lean |
|---|---|
| S1–S8 | `LocalSSound.lean::SCtx.of`, `SCtx.run`, `SCtx.var`, `SCtx.act`, `StepOk.of`, `StepOk.params`, `Local2Sound.lean::check2_parts` |
| B1 | `LocalSBuilt.lean::effects_appK`, `fold_appK`, `eval_appK`, `bindings_appK` |
| B2 | `LocalSReach.lean::SCtx.strip_other`, `SCtx.step_other` |
| B3 | `LocalSSound.lean::stepN_bind`, `runsAfterK_spec`, `eval_runGuardK` |
| M1 | `LocalSModel.lean::mem_splitN`, `LocalSReach.lean::SCtx.mem_split`, `LocalSCore2.lean::ownerChoices_paramAct` |
| M2, M3 | `LocalSModel.lean::succActs_MS`, `LocalSReach.lean::SCtx.succActs_iff`, `SCtx.mem_succ`, `splitSucc_label`, `succActs_label` |
| R1 | `LocalSReach.lean::post_runs_eqK`, `RunInvK.post`, `runCol_postK` |
| R2 | `LocalSReach.lean::RunInvK.markRows`, `markRows_erase`, `runCol_markRows` |
| R3 | `LocalSReach.lean::SCtx.cols_step`, `getD_specFold`, `find_runAssignsK` |
| R4 | `LocalSReach.lean::SCtx.inv_init`, `SCtx.inv_succ`, `SCtx.inv_erase` |
| Erasure | `LocalSModel.lean::post_erase`, `LocalSCore2.lean::parentCond_erase`, `act_erase2Q` |
| P1 | `LocalSReach.lean::SCtx.step_ord`, `LocalSCore2.lean::act_erase2` |
| P2 | `LocalSReach.lean::SCtx.step_n`, `SCtx.runGuards_iff`, `LocalSCore2.lean::act_at_erase2` |
| P3 | `LocalSReach.lean::SCtx.named_iff`, `SCtx.step_named`, `SCtx.built_of_named` |
| Initial states | `LocalSReach.lean::SCtx.inits`, `SCtx.inits_enc` |
| 1, 2 | `LocalSReach.lean::SCtx.sound`, `checkS_sound` |
| 3 | `LocalSReach.lean::eq_of_eraseK`, `SCtx.enc_inj`, `checkS_iso` |

## What the proof assumes

- **The model of the step.** As for `Core₀` ([local-check.md](./local-check.md#what-the-proof-assumes)):
  the theorem is about `TS.succ`, which `deep-compile-check` tests against the builder's run on
  every dumped system without a clock.
- **One split use case.** The check admits a model with exactly one split use case, whose
  steps write distinct entities. A model with two split use cases, or a split use case whose groups write one entity twice,
  is outside it.
- **The order of the built guards and effects.** S5 asks the run guards and run assignments in
  the order the build writes them, and the `Earlier` params last and in step order; a build that
  orders them otherwise (the build sorts the `Earlier` params by built entity, so one whose
  earlier entities' built ids are not in step order, or that adds a param after them) fails the
  check, and is not passed wrongly.
- **A created row carries no mark.** The model starts a created row without marks (D8,
  `startRow`) before a step sets its own; the built `create` effect writes the existence var
  alone (`Built.lean::TS.effStep`) and resets no run var, and a step that creates its row
  assigns that row its mark with no run guard on it (S5; `build/actions.rs`, `run_marks`). They agree because a create binds an
  absent slot and an absent row carries no mark (R1, `RunInvK`): a row with a mark has been
  bound by a step, which leaves it present or deleted, and a deleted slot is never created
  again (D7).
