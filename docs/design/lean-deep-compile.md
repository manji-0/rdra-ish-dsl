# Holding the built system to the deep semantics, model by model

<!-- derived-from ./lean-deep-embedding.md -->

The deep embedding (`proofs/lean/RdraIsh/Deep/`, [lean-deep-embedding.md](./lean-deep-embedding.md))
gives every model of its fragment a transition system, `Model.lts`. `deep-check` compares the
builder's run with it on the corpus and on random models: states and edges, enumerated, at the
bounds the comparison picks. This note is about the next step: holding the built system to
`Model.lts` without enumerating states, so that a model that passes is held to its semantics at
every number of slots.

## The chain

```
model ──(build_model, TransitionSystem::build)──▶ built system (lifecycle/types.rs)
  │                                                     │ ts_dump.rs, lossless
  │ RefModel::to_deep_json                              ▼
  ▼                                               Built.TS  ──(Built.TS.succ: a model of the explorer's step)
Deep.Model ──(Model.lts)                                │
         └──────────── Local.check ─────────────────────┘
```

- `lifecycle/ts_dump.rs` writes the built system as data, losing nothing its step reads: each
  var's kind, domain, base and start, and each action's params, guards and effects.
- `Deep/Built.lean` models that data and the step the native explorer takes
  (`explore/moves.rs::each_successor`, `candidate_slots`, `bindings`; `expr.rs::eval`,
  `compare`): bindings by role, guards on the pre-state and the successor, the effects but the
  choices in order, the deletes after them, and one successor per pick of the choices.
- `Deep/Local.lean::check` holds `Built.TS` to `Deep.Model` (below).

## Why not compile and compare

The first plan compiled a model to the built syntax in Lean and compared the result with the
builder's output word for word. The builder rewrites as it builds: `c not in (v1, v0)` on a
two-value Enum is `ff`, an arm's guard is `Or([c == v1])`, a choice's `.when` is a guard of the
action that reads the successor. A compiler that matched would have to repeat every rewrite, and
would change with each. So the check compares meanings, not text.

## The local check (`Core₀`)

In `Core₀` (no keys, every action on one entity, guards on the step's row, `sets`, `present`
and `transitions` with `.when`), a step reads and writes one row: the slot it binds. `check`
holds:

1. the initial values: the same entities by name (the build orders them by id), the same slots
   and birth, every column's base its var's base, every var starting at base;
2. every built var is an existence or a column of the model;
3. the actions: one built action per model action, by name, each **row-local** (one param of
   the action's entity, of the role its kind binds, guards and effects on that param's slot
   only), and, **on every value of that row**, the built guards and effects leave exactly the
   rows `Act.post` leaves.

Point 3 ranges over the values of one row, not over states: its cost is the product of the
row's column domains at the bound's Int range, whatever the slots per entity.

## What it holds, and on what

`Deep/LocalInit.lean::check_sound` proves the check sound
([local-check.md](../theory/local-check.md)): if `check M T β` holds, the states the built
system reaches under `Built.TS.inits` and `Built.TS.succ` are the encodings of the states
`Model.lts M β` reaches, and from each, the built steps by an action of a name are the encodings
of the model's steps by the action of that name, at every number of slots and the bound's Int
range. `Deep/LocalInj.lean::check_iso` adds that `enc` is one to one on the model's reachable
states, so the two reachable graphs are isomorphic.

It rests on one link the Lean side does not prove: that `Built.TS.succ` is the explorer's step.
`deep-compile-check` tests that link on every dumped system: it explores each `Built.TS` with
`Built.TS.succ` and requires the builder's own run's state and edge counts. On 2026-11-29 all
700 systems of the dump agreed (after one fault of the model was fixed: an `Identity` start of an
optional owner holds slot `k` as `k + 1`), and 220 of them, the `Core₀` ones, pass the local
check.

`scripts/check-lean-deep.sh` runs both on the dump `deep-check` reads, and plants a dropped
write in one built system of `Core₀`, which the local check must report.

## Core₁: keys

`Core₁` is `Core₀` with `relate` keys: guards still read only the step's row (a guard on a
parent or a child is `Core₂`). A key adds an owner per child row (D2), a var of domain
`inst parent optional` in the built system, and three things a step does with it.

- **A create binds a parent (D7).** The model's `Act.ownerChoices` gives a created child, on a
  mandatory key, any present parent slot, and on an `.optional()` key `none` (no guard reads
  the parent in `Core₁`). The built action has a param of role `parent` per mandatory key, whose
  candidates are the present parent slots (`TS.candidates`), and an effect
  `assign owner 0 (param q)`; its other guards and effects are row-local on param 0.
- **An update or a delete keeps the owners (D8).** No built effect names an owner var, and
  `TS.delStep` leaves them, as `Act.post` keeps `r.owners`.
- **A delete of a parent waits for its children (D9).** For each key that restricts the delete,
  the built action has the guard `all c (not (slot owner (bound 0) == index (param 0)))`, which
  `TS.eval` reads over the present child slots and `compareOps` through `Dom.slotOf`, as
  `Model.deleteOk` reads the present child rows.

The check splits accordingly. The row part is `Core₀`'s, on the columns and the existence of
the action's row, with the owner vars left out of the comparison (C8). The key part is
syntactic: the `j`-th mandatory key of a created child (in key order) has param `j + 1`, of
role `parent` on the parent's built entity, and exactly one `assign` from it, and nothing else
reads that param; a child has at most one key to a parent; no effect of any
other action names an owner var; a delete of a parent has exactly one guard of the D9 shape per
restricting key and no other guard over another entity. The encoding adds each owner var at
slot `k`: `some p` as `p` on a mandatory key, `none` as `0` and `some p` as `p + 1` on an
`.optional()` one.

The proof (`Deep/Local1Sound.lean`) reuses `Core₀`'s for the row part and adds the key parts.
The encoding `enc1` lays the owner columns over `enc` (`ownerCols`, `ownerAt`, `encOwner`).
An action's successors are its row part's, from `enc s`, with the owner columns laid over and
its owner assignments applied after (`effects_owners`, `effects_comm`: the row part commutes
with anything that leaves the row vars alone). Its guards split into the row part's, which read
param 0 only (`guards_split`), and the D9 guards, which read on `enc1 s` what `Model.deleteOk`
reads on `s` (`d9_eval` on one key, lifted over the present child slots; `d9_iff` over the
restricting keys). A create's bindings are the model's slot times its owner choices, a product
over the mandatory keys (`ownerChoices_create`, `cartesian_fill`, `candidates_parent`), and the
owner each assignment writes is the encoding of the owner `fillOwners` gives the created row
(`owner_slot_create`; `rank` relates a key to its param). With Core₀'s `slot_step` on the row
part these give one binding (`bind_step1`), one action (`act_step1`), the successors
(`succ_enc1`), the invariant (`Inv1`, `inv_succ1`) and the reachable graphs (`reach_enc1`). The
initial owners (D4: Base, Identity, Any) add a product of starts on both sides
(`Deep/Local1Init.lean::inits_enc1`, `inits_inv1`). `Local1Init.lean::check1_sound` is the
theorem: if `check1 M T β` holds, the built system's reachable graph is the model's under
`enc1`, actions by name, at every number of slots. `enc1` is also one to one on the model's reachable
states (`Deep/Local1Inj.lean::check1_iso`, `enc1_inj`): a row's existence and values come from
its row vars as in `Core₀`, and each owner from its key's owner var, which holds `encOwner` of
it, one to one once a mandatory owner is linked (`Inv1`).

**Variation columns.** A variation column of a pre-existing entity starts at any value of its
variation, chosen per slot (D4, clause 2, `Model.startVals`), and a create forks over each
variation column no write names (D8, `Act.post`'s `forks`). The fork is row-local, a `choose`
effect of the built action, so `Core₀`'s comparison on one row covers it. The start is a
product of starts per slot on both sides, as for the owners: the var of such a column starts
`any` value of its domain, which encodes the variation's values in order (`varStartOk`), every
other column starts at its base, and a variation column without a var only on a created entity.
`Deep/Local1Init.lean` carries the start values through the initial states: `Model.colStarts`
the starts of a column, `initOk1_col` their encodings the var's starts, `colStart_enc` and
`colStart_dec` the two directions, `startVals_rowVals` the values in the domains (`Inv1`), and
`decodeVal` the values a built initial state gives back. With them `Core₁` and `Core₂ₐ` admit
variation columns; on 2026-11-30 the dump's systems in `Core₁` rise from 20 to 111 and those in
`Core₂ₐ` from 69 to 84, and `scripts/check-lean-deep.sh` starts a variation at its base in one,
which the check must report.

`Deep/Local1.lean::check1` is the check (`keyOk` the key part, `strip` the action the row part
reads, `ownerStartOk` and `varStartOk` the starts of D4). On 2026-11-29 the 20 systems of the dump in `Core₁` all
pass it; `scripts/check-lean-deep.sh` drops a D9 guard from one, which it must report. Two
shapes the build writes that the plan above did not name: a create on an `.optional()` key may
assign the owner `0` (unlinked) explicitly, and does on the dump's `keyed 81`.

## Core₂: guards on other rows (Core₂ₐ proved, the rest in progress)

`Core₂` lets a guard read rows the step does not write: the parent its row names on a key
(`At.parent`), a child naming it (`At.child`), a row no key joins (`At.free`), and quantifier
counts over linked rows. On the dump, about 70 systems use these beyond `Core₁`: parent reads in
about 40, quantifiers in about 40, child reads in about 20, free reads in 7. The build writes
each such read as a guard quantified over the other entity's present slots (`TS.eval`'s `any`,
`all`, `count`), so the check compares the quantifier's body on one row of that entity, and the
proof lifts the agreement over the present slots, as Core₁'s D9 guard did (`d9_eval`).

**Core₂ₐ: reads of the parent, of a child and of a free row (check built).** A read of the
parent on key `k` by an update or a delete becomes
`any pb (and (owner (param 0) == index (bound 0) :: rest))` (`Local2.lean::isParentRead`): some
present parent slot is the row's owner and satisfies `rest`. The model's read
(`Model.readHolds`, `.parent k`) asks the same of the owner's slot. A create binds the parent of
each mandatory key to a param (D7), so its parent read becomes a guard on that param alone,
`parentParam e k` (`Pred.paramLocal`, found by `Pred.readsParam1`); the model reads the row's
owner, which is that param's slot (`fillOwners`). Only mandatory keys are admitted there. A read
of the children `c` naming the row on key `k` becomes
`any cb (and (owner (bound 0) == index (param 0) :: rest))` (`isChildRead`; a create names its
row `next 0`, the same slot): some present child slot names the row and satisfies `rest`, as
`Model.readHolds` asks on `.child c k`. A read of a row no key joins (`At.free`) becomes
`any fb (and rest)` (`isFreeRead`). `Local2.lean::check2` asks that each built guard read the
other row alone and agree with the read's body on every value of a present row of that entity,
evaluated on `oneRow` at slot 0 (`readsParentAs`, `readsCreateParentAs`, `readsChildAs`,
`readsFreeAs`), one built guard per model read (`parentOk`, `createParentOk`, `childReadsOk`,
`freeReadsOk`); the rest of the action is checked as `Core₁`, with the reads of other rows
left out on both sides (`paramAct`, `strip2`). An `.optional()` key is admitted on an update or a
delete: an unlinked owner reads false in the model, and its encoded owner `0` names no slot of
the `any` (`slotOf_encOwner`). On 2026-11-30 the 34 systems of the dump in `Core₂ₐ` pass it (3
read children on a create, 3 a parent on a create; every free read on the dump comes with a
quantifier, a parent read on a create, or a second entity, and those with a parent read on a
create are the 3); `scripts/check-lean-deep.sh` drops a parent read of an update, a child read,
a parent read of a create, a quantifier of a param read and one of a parent read from five of
them, which it must report.

**Quantifiers (check built).** A read may count rows of another entity (D5) linked down to the
row it reads on one of their keys, or every row (`Linked.down`, `Linked.every`). The build
writes each quantifier as an `any` (`.has`), an `all` of its negation (`.none`) or a `count`
with a bound (`.atLeast`, `.atMost`, `.exactly`) over the counted entity's present slots, whose
body is the link (the owner var of the key against the read row's slot, or `tgt`) and the
quantifier's body (`Local2.lean::quantShape`). A param read appends its quantifiers to its
guard, `and (body ++ quantifiers)`, counted at binder 0 and linked to `index (param 0)`; a read
of the parent, a child or a free row appends them to the body of its `any`, counted at binder 1
and linked to `index (bound 0)`; a create's parent read to its guard, linked to the parent's
param. `readsQuantAs` asks that the kind test the count the model's does (`countAs`), that the
link be the key's owner var at that binder and target, and that the body read the counted row
alone (`Pred.boundAt`) and agree with the quantifier's body on every value of a present row;
`quantsPair` pairs them one for one, per read (`quantsOk`, and inside `readsParentAs`,
`readsChildAs`, `readsFreeAs`, `readsCreateParentAs`). The rest of a param read's guard
(`Pred.split1`) and the read without its quantifiers (`paramAct`) are checked as `Core₁`. On
2026-11-30 the dump's systems in `Core₂ₐ` rise to 69.

The proof (`Deep/Local2Rows.lean`, `Deep/Local2Quant.lean`, `Deep/Local2Reads.lean`,
`Deep/Local2Sound.lean`) reduces
`Core₂ₐ` to `Core₁`. The model without its reads of other rows and its quantifiers (`M2`,
`paramAct`) and the built actions without their guards on other rows and their quantifiers
(`dropPR`) pass what `Core₁`'s step lemmas read of the check (`Base1`, `base_of_check2`). Such a
read, and a quantifier linked down or to every row, reads the pre-state and, of the step's row,
its slot and owners only (`readHolds_owners`, `linkedCount_row`), so a step's successors are
those without them, where they hold with the owners the step gives the row (`otherCond`,
`quantCond`, `parentCond`, `param_split`, `post_split`, `succ_core2a_label`). On the built side
those guards hold iff the model's reads do, at every binding the step admits (`other_guards`,
`quant_guards`): `parent_read_eval` on a parent read of an update or a delete (the owner names
a present parent slot whose row satisfies the body), `create_parent_eval` on one of a create
(the param's slot is the owner, `fill_param`, and present), `child_read_eval` on a child read
(some present child slot names the row and satisfies the body), `free_read_eval` on a free
read, each from one row (`owner_cmp`, `present_enc1`, `rest_iff`, `rest_split`, `eval_param`,
`Deep/Local2Reads.lean`); and `quant_eval` on a quantifier, whose built count is the model's
`linkedCount` slot by slot, at any binder (`quantShape_eval`, `count_congr`, `quants_all`,
`Deep/Local2Quant.lean`). `act_step1Q` is `Core₁`'s step with a condition on the
binding, the model's on the slot and the owners; `succ_enc2`, `inv_succ2` and `check2_sound`
follow. Lemma E1 holds too (`Deep/Local2Inj.lean::check2_iso`): `Core₁`'s `enc1_inj` reads only
`Base1`, which the model without its reads of other rows passes, and a reachable state keeps one
row list per entity (`length_reach2`). Next: choice guards and copies on other rows, an `.optional()` parent a create reads,
and quantifiers linked up (none on the dump).

## Core₃: steps that write two rows (Core₃ₐ proved)

A use case may write a second row (`Act.other`, D7, D8): an update of a row that also creates a
child naming it, a create of a parent with its first child, a delete of a row with one of its
children. The model steps the two rows together (`Model.succ2`, `Act.post2`), and the build
writes one action with a param per row, each guard and effect on one of them, and the child's
owner assigned from the parent's param.

**Core₃ₐ: an update or a create of a parent that creates a child.** `Local3.lean::check3`
admits the shape `twoOk` names. The main row is updated, or created on an entity whose keys are
all `.optional()`, and its guard reads no other row. The other row is a create with no writes
of its own, on an entity whose only mandatory key names the main row (`Link.parentOf`). The
check splits each such step into two actions of one row each (`splitAct`, `M3`): the parent's
update or create (`mainAct`) and the child's create (`childAct`), whose parent param on the key
is the parent's row. It splits the built action alike (`splitB`, `T3`),
by param (`twoParams`): the guards and effects on the parent's param, renamed to param 0
(`mainB`), and the rest, the child's param at 0 and the parent's at 1 as the parent it is created
with (`childB`). `twoBOk` asks that the built action be exactly the two parts. Each guard reads
one part: a guard on the parent's param reads the parent's vars on the successor. A guard on the
child's param reads no var of the parent's entity and quantifies over no row of it. Each effect
writes one part: the parent's part creates the parent or assigns, moves or chooses its own vars, and the
child's part creates the child and assigns its vars, its owner from the parent's param. The
split model and the split built system must pass `Core₂ₐ`'s check (`check2`). The built actions'
names must be distinct, and each must name a model action.

The proof (`Deep/Local3Ren.lean` to `Deep/Local3Sound.lean`) reduces `Core₃ₐ` to `Core₂ₐ`.

- **Built side.** Under one binding, a built action that passes `twoBOk` steps as its parent's
  part and then its child's part from the parent's successor (`two_step`, `twoStep_of`):
  - The two groups of effects write apart (`effects_split`, `SplitOk`).
  - Each part is its group with its params renamed (`effects_ren`, `eval_ren`).
  - Each group's guards read what the other group leaves alone (`eval_next_congr`,
    `eval_pre_congr`).
- **Model side.** The model's two-row step is the parent's step, then the child's create with
  the parent's row as its owner (`mem_post2`, `succ2_split`): the forks of the two rows are a
  product of the two rows' forks (`mem_post_nc`), and the child's owners are `fillOwners` of the
  parent's slot. A created parent's owners are its base owners (`main_owners`).
- **Each part.** Each part is a binding of an action of the split, so `Core₂ₐ`'s step at a
  binding (`bind_step2`) gives the step of each part.
- **Assembly.** `Inv1` holds after the parent's part, because that part is a step of `M3`
  (`inv_succ2`). A reachable state of the model keeps `Inv1` and its length (`reach_inv3`). `check3_sound`
  and `check3_iso` (Lemma E1, from `Core₁`'s `enc1_inj` on the split) follow.

On 2026-12-01 the 81 systems of the dump in `Core₃ₐ` pass it: 58 update a parent, and 23 create
one. A create's quantifiers are linked to `next 0` in its built guard, which `quantsOk` now
accepts beside `param 0` (they name one slot). `scripts/check-lean-deep.sh` drops the owner
assignment from the two-entity actions, and `check3` must report it.

**Core₃ₐ: an update of a parent and of one of its children.** `twoOk` also admits a step that
updates its main row and one child naming it on a key (`Link.parentOf`), whose writes have no
guards. The model asks that the child name the parent (`Model.linkOk`); the build writes this as
a link, `cmp (slot ov (param pc)) eq (index (param pm))` on the child's owner var (`linkVar`).
`twoBOk` asks for at least one link, each on the owner var of the key (`ownerVar`). The split
leaves the links out (`linkG`, `restB`), and the child's part is an update of one row
(`childAct`, `childB` with the child's param alone, `childBd`).

- **Built side.** Under one binding, the built action steps where its links hold, as its
  parent's part and then its child's (`two_step_b`). A link holds iff the child's row names the
  parent's slot (`link_eval`, from `owner_cmp`).
- **Model side.** The model's step is the parent's update, then the child's update, at a child
  slot that names the parent (`mem_post2U`, `succ2_splitU`).
- **Assembly.** `two_act_stepU`, and the two steps of `M3` (`main_step_M3U`,
  `child_step_M3U`).

On 2026-12-01 the dump's systems in `Core₃ₐ` rise to 91. `scripts/check-lean-deep.sh` also
drops the links from the two-entity actions that update both rows, and `check3` must report it.

**Core₃ₐ: a delete of a parent with an update of one of its children.** `twoOk` also admits a
step that deletes its main row and updates one child naming it, as above, the child linked to
it. The built action's parent's part only deletes the parent's row (`twoBOk`). A delete applies
after the other effects, but writes only the vars of its row's entity (`delVars`), so it commutes
with the child's writes and picks (`delStep_applyPick`, `getV_delStep_ne`). The action's
successors are the delete's, then the child's part's from it (`effects_split_del`), and under one
binding it steps as its two parts (`two_step_del`, `twoStepD_of`). On the model side the step is
the delete, where the delete guard of D9 holds (`deleteOkExcept_none`), then the child's update
(`mem_post2D`, `succ2_splitD`, `two_act_stepD`).

On 2026-12-01 the dump's systems in `Core₃ₐ` rise to 106. The plant that drops the links covers
these steps too.

**Guards on the child's writes.** A choice of the updated child's write may have a guard that
reads the child (`At.other`, without quantifiers). The model evaluates it on the child's row
before the step. The child's part reads it as a guard of its own row (`otherToParam`,
`childWrites`), as `Core₂ₐ` reads a choice's guard. Such a read is `rowHolds` of the child's row
(`guardHolds_other_row`). The child's part's picks are the step's picks with the guards renamed
(`options_childW`, `writeOpts_childW`, `product_mapG`, `child_post`). `mem_post2U` and `mem_post2D`
keep the child's picks where their guards hold. On 2026-12-01 the dump's systems in `Core₃ₐ`
rise to 127. `scripts/check-lean-deep.sh` drops a choice guard of a child from the built
actions, and `check3` must report it.

**Guards that read the other row.** The guard of a two-row step may read the other row
(`At.other`, without quantifiers). The model reads it on the child's row after the step when the
child is created, and before it otherwise, the row the child's part's own guard reads. So the
split gives these reads to the child's part as reads of its param (`childAct`), and the parent's
part keeps the rest of the guard (`mainAct`). The step's guard holds iff the parent's part's does
and the reads hold on the child's row (`guardHolds_split`), and `mem_post2_other` keeps the
step's pairs where they do. The builder may fold such a read to a constant guard that names no
param; `mainG` gives it to the child's part. On 2026-12-01 the dump's systems in `Core₃ₐ` rise
to 135. `scripts/check-lean-deep.sh` drops the first guard of each built two-row action whose
model guard reads the other row, and `check3` must report it.

**A create of a parent that moves an existing child to it.** `twoOk` also admits a step that
creates a row (its keys `.optional()`) and updates an existing child, which takes the created row
as its owner on its key (shape (R)). The built action assigns the child's owner var from the
parent's param (a *move*, `isMove`), and under `.optional()` guards that the child is unlinked
(`isUnlink`, `cmp (slot ov (param pc)) eq (lit 0)`). The split leaves both out of the child's
part, which is an update of `Core₂ₐ`; `twoBOk` asks for exactly one move, of the owner var, that
no other effect writes it, that no guard reads it on the successor, and that unlink guards exist
iff the key is `.optional()`. The model's step is the parent's create, the child's update and
then the move of its owner (`moveRow`, `succ2_splitR`); the built step is the two parts and then
the move's `setV` (`two_step_bR`), which is `enc1` of the moved state (`enc1_moveRow`). No action
of `M3` moves an owner, so a reachable state of `M` is no longer one of `M3`: the proof keeps
`Inv1` and the state's length along the path instead (`Inv3`, `reach_inv3`), which is all `E1`
reads. On 2026-12-01 the dump's systems in `Core₃ₐ` rise to 152. `scripts/check-lean-deep.sh`
drops the move from the built actions, and `check3` must report it.

**A created child on an `.optional()` key.** Shape (A) asks the created child's key to be
mandatory, because `M3`'s create of the child binds a mandatory owner to a parent param, and
leaves an optional one unlinked. With every key of the child `.optional()` (shape (O)), the step
is read as a move too: the child's part creates the child unlinked, and the built action's
assignment of its owner from the parent's param is the move, applied after both parts
(`succ2_splitO`, `two_act_stepO`). Whether a step moves now reads the model (`moves M a`), so the
model is threaded through `childB`, `restB` and the step facts. On 2026-12-01 the dump's systems
in `Core₃ₐ` rise to 164. The plant that drops a move covers these steps too.

## Copies from the step's own row

A write may copy another column of the row it writes (`Src.own`). The builder chooses the
copied column among all its values and ties the choice to the source's pre-state value with a
guard (`slot v (next 0) == slot v' (param 0)`, through the domains' encodings). An own copy reads
the row alone, so the row comparison of `Core₀`, `Core₁` and `Core₂ₐ`, which tries every row
value, holds the builder to it with no new comparison: the fragments admit a choice whose copy
is own (`c.copy.all Src.isOwn` in `Model.core0`, `core1`, `core2a`), and the proofs only lose
their premise that nothing copies (`OwnCopies`, `post_parent_congr`, `post_owners`). The two-row
steps of `Core₃ₐ` and the split model of `Coreₛ` still copy nothing (`TwoCopies`,
`SCtx.hcopies`): no dumped model copies there. On 2026-12-01 the dump gives `Core₁` 113, `Core₂ₐ`
87 and `Core₃ₐ` 168 systems, 19 outside all five. `scripts/check-lean-deep.sh` drops the guard
that ties a copied column to its source; the local check reports 8 of the 9 systems it plants
in, and in the ninth (copy 58) the copying action can fire on no row at the dump's bounds.

A copy from the parent's column stays outside: it writes a value read from another row, which
needs a comparison of its own beside `Core₂ₐ`'s parent reads.

## Split use cases (Coreₛ proved)

A use case whose writes form `k ≥ 2` transaction groups is `k` actions, its steps (D10,
`Model.splitSucc`). Step `n` (from 0) binds its own row, with no run mark unless it creates it,
and, for each earlier step's entity, a row whose mark is `n` (`Role.earlier`). It sets the mark
of every row it binds to `n + 1`, or clears it at the last step. The build writes the mark of
each step's entity but the last's as a run var, `E._run_UC`, on a domain of `k` values. The run
vars are the last `k - 1` vars, from `r0` on, step `s`'s at `r0 + s`. Step `n`'s built action
has its own params first (its row's, then the parents a create binds), then one `Earlier` param
per earlier step. Its run guards are `run_n(p0) == 0` (unless it creates its row, or is the
last step) and `run_s(p) == n` on each earlier param. Its run assignments set the same marks
to `n + 1`, or to `0` at the last step.

`LocalS.lean::checkS` admits one split use case whose steps write distinct entities. It reduces
the model to one without the split, whose steps are ordinary actions (`MS`), and the built
system to one without the run vars, their guards and assignments and the `Earlier` params
(`TSk`, `stripRunK`), and asks `Core₂ₐ`'s check of the two (`check2`): a step's guard, like a use case's, may read the parent its row names, a child of it, a row no key joins, and count linked rows. Besides, each run var must
be at base `0` on a domain of `k` values (`runVarOk`) and no entity's existence or column. Each
step's built action must have exactly the run guards and assignments above (`runGuardsK`,
`runAssignsK`, `stepOkK`), its earlier params last (`earlierParams`), and its other guards and
effects on its own params alone. No other built action may touch the run vars.

The proof (`Deep/LocalSBuilt.lean` to `Deep/LocalSReach.lean`) reduces `Coreₛ` to `Core₂ₐ`. A
model state `s` is encoded as `encS s = enc1 (MS M) (TSk T r0) s ++ cols s`, where `cols s` has
one run column per step but the last: the run marks of that step's entity (`runCol`).

- **Built side.** A built action that leaves the run vars alone steps as itself in `TSk`, the
  run columns kept (`effects_appK`, `eval_appK`, `SCtx.step_other`). Step `n`'s action, under
  the binding `bd ++ js` of its own params and its earlier rows, steps where its run guards
  hold on the run columns. It steps as its stripped action under `bd`, and sets the run
  columns as its run assignments say (`stepN_bind`, `specFold`). The `Earlier` params bind
  every slot (`TS.candidates`), so the guards alone pick the marked rows.
- **Each step.** `Core₂ₐ`'s step of an action, at the bindings whose row satisfies a condition
  (`act_step2Q`), read on the state without its marks (`act_erase2Q`, `act_erase2`,
  `act_at_erase2`). The parents a create binds, the delete guard of D9 and the reads of other
  rows are `Core₂ₐ`'s. A read of another row does not see the run marks (`parentCond_erase`).
- **Model side.** `Inv1` holds of a state's rows without their run marks (`eraseS`), and a
  step's row without its marks is a step of `MS` from the state without them (`post_erase`).
  Step `n` is `mem_splitN`: its own row's step, then the earlier rows marked (`markRows`),
  which the erasure does not see (`markRows_erase`). Its guards read as `Core₂ₐ` reads a use
  case's (`post_core2a`, `SCtx.mem_split`).
- **Run marks.** A reachable state carries no run mark but on the entities of the steps but the
  last, where a row that is not absent may carry one mark (`RunInvK`). An absent row carries
  none, so a create, which starts its row without marks (`startRow`), keeps the columns as the
  build does, which writes no run var on a create. The last step's own row carries none, so the
  model's check that it has none holds. The run columns after step `n` are the built ones
  (`SCtx.cols_step`).
- **Assembly.** `SCtx.step_named` matches a built action with the model's steps of its name
  (`Model.stepName`, which names a split step's label, `slot2 = 1000 + n`, by its step).
  `checkS_sound` and `checkS_iso` follow. `checkS_iso` is one to one, from `Core₁`'s `enc1_inj`
  on the states without marks, and from the run columns (`eq_of_eraseK`).

The dump's split models: `gen::split_model` (two steps, no keys) and `gen::keyed_split_model`.
The latter draws a parent `A`, its child `B` and an entity `C` no key joins, and splits a use
case that writes `A` or `B` and `C`; its first step may create a child, binding its parent, or
delete a parent under the guard of D9. The third is `gen::split3_model`, a use case that writes
three entities no key joins, split into three steps. On 2026-12-01 the dump's 287 split
systems (95, 100 and 92) agree with the Lean model of the step (`deep-check`), and all pass
`checkS`. `gen::guarded_split_model` draws as `keyed_split_model` does, with guards that read the
parent of the row they write, a child of it, the entity no key joins, or count children of a row
they compare, on the use cases and on the split's first step. On 2026-12-01 its 88 systems agree
with the Lean model of the step, and 86 pass `checkS`: 373 systems in `Coreₛ`. The other two are
outside `Core₂ₐ` once the split is undone. `scripts/check-lean-deep.sh` drops the run guard from
the second step's built action of a two-step split, and a read of another row from a split's
first step, and `checkS` must report each.

## Next

1. Quantifiers (`Core₂`) count rows the step does not bind; a check over one row does not reach
   them, and needs a symbolic argument (the quantifier's body, compared on one row, and the
   count lifted by the theorem) rather than enumeration. The D9 lemma of `Core₁` is the first
   such argument.
