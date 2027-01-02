# Agreement with TLC

<!-- derived-from ./semantics.md -->
<!-- derived-from ./claims.md#d-agreement-with-tlc -->
<!-- derived-from ../engine-agreement.md -->
<!-- derived-from ../formal-verification.md#mapping -->

This document describes main at `fe4f154c`.

It states what assurance exists that the native verifier and TLC, reading the TLA+ module
rdra-ish prints, give the same verdicts, and what kind of assurance each piece is. It owns
rows T1 to T16 of the [claims inventory](./claims.md#d-agreement-with-tlc) (T12, the
scheduling knobs, is argued in [tlc-scheduling.md](../design/tlc-scheduling.md)) and uses the
notation of [semantics.md](./semantics.md) (D1 to D25) without redefining it. Paths follow
the convention of the [claims inventory](./claims.md#how-to-read-a-row): `core` is
`crates/rdra-ish-core/src/lifecycle`, `cli` is `crates/rdra-ish-cli`, `emit` is
`crates/rdra-ish-emit/src`.

**The central point [read].** Agreement with TLC is evidence, not a theorem. No part of the TLA+
translation is proved. What exists is (1) an argument, written here, that each construct of
the printed module denotes the system the build returned, which is `T_β(M)` (D13) when claim
[I1](./claims.md#0-the-build) holds, (2) runtime agreement rules that turn a detected
difference into a tool error, (3) differential tests that run both engines on fixed inputs,
(4) a few mechanised checks of leaf functions, none of which touches the printer, and (5) CI
jobs, which no repository rule requires to pass
([README, Known limitations](./README.md#known-limitations)). Each statement below is tagged:

- **[paper]**: argued in this document from the code as read; a reader can check it against
  the cited functions. It is not machine-checked.
- **[test]**: rests only on a differential or unit test passing on the inputs that test uses.
- **[runtime]**: checked on every user run, which reports a tool error when it fails.
- **[assumed]**: rests on a component the project does not verify: TLC, the JVM, or the
  shared upstream code that both engines read.
- **[read]**: a statement of what the code, tests, workflows, or notes contain or do, taken
  from reading them (or, where it says so, from one `gh api` query). Nothing was run for it.
  A number taken from a note or code comment rather than counted in the code says where it
  comes from.

The tagging unit is a paragraph with a bold
lead, a list item, a table, or a subsection: a tag at the start of a subsection or on the
sentence that introduces a list or table covers it until the next tag. Tags combine with `;`
(`[paper; test]` means both kinds of support), and a tag may carry a qualifier after a colon
or `;` (`[assumed: TLC]`, `[paper; see Status]`, `[test; no paper argument; …]`); the class
is always one of the five above. The Related work section cites literature and carries no
tag.

---

## Terms

**Module [read].** For a system `T'` (the whole `T_β(M)`, a cone `T|W` of D15, or a cone reduced by
its sub-lifecycle) and a print mode, `emit/tla/mod.rs::print` writes a TLA+ module `𝓜(T')`
and a `.cfg`. `PrintMode::Safety` lists `TypeOK`, the state rules and the `after`
assertions; `Property(i)` and `ConeProperty(i)` check property `i`. Whether `Spec` conjoins
`WF_vars(Next)` does not depend on the checked property: `print` and `print_bound` set it (in `print_with`) when the mode is
not `ConeProperty` and `T'` has some liveness property (`wf_next = !ConeProperty &&
needs_fairness(ts)`). So a `Safety` module of a system with a liveness property has it, a
`Property(i)` module of a system with none does not, and a `ConeProperty(i)` module never
has it. `⟦𝓜⟧` is the set of behaviors of `Spec` in the standard TLA+ semantics (Lamport
2002).

**Decoder [read].** `emit/tla/names.rs::TlaNames::decoder` maps a TLC state, given as the text of
each variable, to a `State` of `T'`. It skips the `precedes` latches, which are no state of `T'`; on a
reduced cone it reads the class variable and fills the sub-lifecycle's variables from that
class's representative (`Decoder::decode`). It returns nothing unless it used every key.
Write `dec` for it. The printer and the decoder are built from one
`TlaNames` value, so a renaming that is consistent in both is harmless and undetectable.

**Print-time checks [runtime].** Every module `print`, `print_bound` and
`print_state_models` write is checked before it is returned (`emit/tla/mod.rs::certified`),
whether or not TLC will run it. `emit/tla/names.rs::TlaNames::faults` holds the names to the system:
each item has a name and an optional one (a `Fair_` operator, a latch, the class var, a
`Rep_` or `Succ_` table, `Rise`, an `<E>_vars` tuple) is there exactly where the system needs
it (`Total`); each name is an identifier that is neither reserved nor a binder of the printer,
and no two items share one (`Distinct`); each printed slot has a key of its own (`Keys`); and
no two values of a var's domain print as one text (`Values`), so `dec`, which keeps one value
per text, reads each value back as itself. On a reduced cone, `emit/tla/tables.rs::faults` parses the
class var's `TypeOK` range and `Init` set and each `Rep_`, `Succ_` and `Rise` line back from
the module text, decodes each cell by its var's domain, and holds it to the `Reduction`
(`classes`, `initial_classes`, `rep_value`, `class_moves`, `rises_from`). A module that fails
either gets `ASSUME FALSE`, so TLC stops before it checks anything and every run of it is a
tool error; `export --kind tla` refuses to write it, and a debug or `shadow` build panics.
`verify` prints `error[TlaPrintFault]: <module> [<clause>]: …` for each faulted clause of each module
it made (the clause's first fault and how many more), with or without TLC, and ends `tool_error`. A
release `verify` with neither `-o` nor `--with-tlc` checks the names alone, since it prints no
module text to read tables back from. Under `--with-tlc` it starts no TLC
run of a job or state model with a faulted module, whose run line says `tool_error (not run:
…)` (`cli/src/verify/tlc.rs::run_some`, `cli/src/verify/state_models.rs::run_state_models`).

**Decided [read].** A run is decided when its verdict is `ok` or `counterexample` (D23). TLC
runs are read in two ways (`cli/src/tlc_output.rs`):

- A cone run (`cli/src/verify/tlc.rs::run_cfg`) gets `cli/src/tlc_output.rs::TlcRun::outcome`: `tool_error` when the
  trace read-back failed, else `counterexample` when TLC printed any violation (a temporal
  violation counts even without its lasso), else `ok` when TLC exited successfully and
  printed its success line, else `tool_error`. The one exception is a safety cone the native
  checker counted past `TLC_CONE_STATES` (4,294,967,295, `MOST_STATES`), or one checked in
  such a cone: it is `not decided` unless TLC printed a violation first and, in a run that ended, read its trace back (below).
- A whole-model run (`cli/src/verify/tlc.rs::run_whole`) that was killed at the time budget or the
  state cap gets `cli/src/tlc_output.rs::TlcRun::verdict` instead: decided when TLC had already printed its success
  line, or violations whose temporal ones all end in a lasso; otherwise `not decided`. A
  whole-model run that was not killed gets `TlcRun::outcome`.

**Agreement [read].** Two engines agree on a check when both decided it and the verdicts are equal.
A check one engine leaves undecided is no disagreement
([agreement rules](../engine-agreement.md#agreement-rules), rule 1), and neither is a check on
which either engine failed as a tool (`cli/src/verify/compare.rs::disagreements`, whose `differ`
skips a `ToolError` on either side).

**Common-mode code [read].** Code both engines read, so that a fault in it moves both verdicts at
once: `TransitionSystem::build` (model to `T`, whose agreement with D13 is claim
[I1](./claims.md#0-the-build)), the cone selection (`core/cone.rs`), the
property-cone ladder (`cli/src/property_cone.rs`, `after_plain`, `after_wf`), the reduction's
quotient tables, and `TlaNames`. Of the last two, every print checks that the printed
tables are the `Reduction`'s and that the names are injective and total
([print-time checks](#terms)); what stays common-mode is the `Reduction` itself and a
renaming consistent in the printer and `dec`.

## What agreement can show

<!-- derived-from ../engine-agreement.md#agreement-rules -->

Fix a check `c` and a system `T'`. Let `v_N` be the native verdict, `v_L` TLC's verdict on
`𝓜(T')`, and `v*` the verdict D16 to D21 assign to `c` on `T'`.

**Proposition 0 (transfer) [paper].** If `𝓜(T')` denotes `T'` in the sense of
[Proposition T1](#the-claim-proposition-t1), TLC is correct, and both engines decided `c`,
then `v_L = v*`. Hence `v_N ≠ v_L` implies that the native verifier is wrong on `c`, or T1
fails for this module, or TLC is wrong, or the comparison code misread a verdict.

*Proof.* T1 (1) to (4) make `dec` a bijection between the reachable `X`-valuations of
`𝓜(T')` and the reachable states of `T'` that preserves initial states, labelled steps, and
the truth of each check's state and step predicates. A module with no `precedes` latch has
no other variable, so its reachable states are those valuations. A module that checks
`precedes` also has latches, which `dec` skips (`Decoder::decode` ignores their keys): there
the map from reachable states of `𝓜(T')` to reachable states of `T'` is the projection onto
`X` followed by `dec`, which is onto but not injective (two states may differ only in a
latch). By T1 (5) the projection maps the initial states and steps of `𝓜(T')` onto those of
`T'` and adds no `X`-step, so every behavior of `T'` is the projection of a behavior of
`𝓜(T')` and conversely; and the latch's value at each state is the function of the
behavior's prefix that D19's `precedes` reads. Every verdict of D16 to D21 is a function of
the labelled graph of `T'`, its initial states, those predicates, and (for `precedes`) the
prefix of a behavior; fairness of D20 reads only actions, bindings, and enabledness on that
graph. TLC computes the TLA+ meaning of the check on `⟦𝓜(T')⟧`, which by T1 and the
projection equals `v*`. ∎

**Scope [read].** The proposition needs both verdicts to be about the same `T'`. The per-run
comparison pairs runs by that system (`RunOn`: property, graph, fairness). One native run has
no TLC run on its system: for a liveness property on a reduced cone, the native `WfNext` run
may be `decide_liveness_reduced` on the reduced cone, while TLC's `_WF` module is printed from
the unreduced cone ([§2](#2-the-agreement-rules)). That run is compared only through the
final verdict, where a difference can also mean a fault in the reduction (A8) or in the
reduced-graph `_WF` argument (A15), and agreement shows that those and the native search
together gave TLC's verdict on the unreduced cone.

The proposition runs in one direction [paper]. Agreement `v_N = v_L` shows only that the two
pipelines did not fail differently on that input. Three kinds of fault survive agreement:

1. **Common-mode faults.** A fault in common-mode code changes `T'` itself, so `v_N` and
   `v_L` both equal the verdict of the wrong system. Agreement says nothing about the step
   from the model to `T` (D13) or about which cone decides a check. Only the corpus
   headers, written from hand reasoning, and on a subset of the language the reference
   interpreter see these ([Corpus](#the-corpus), [Residual risk](#residual-risk) item 1).
2. **Compensating faults.** A printer fault and a native fault that happen to cancel on the
   tested inputs.
3. **Faults outside the tested inputs.** Agreement is checked only on the models, bounds,
   and runs that the tests and users ran.

## 1. The translation

<!-- derived-from ../formal-verification.md#mapping -->

### The claim (Proposition T1)

**Proposition T1 [paper; see Status].** Let `T' = (S, I, →)` be a system `verify` hands to TLC, and `𝓜 =
𝓜(T')`. Let `X` be the state variables of `𝓜` other than the `precedes` latches, and
`dec` as above (on a reduced cone, `X` includes the class variable). Then:

1. *(Types)* every reachable state of `𝓜` satisfies `TypeOK`, and `dec` is a bijection from
   the valuations of `X` that satisfy `TypeOK` onto `S`;
2. *(Init)* `dec(Init) = I`;
3. *(Steps)* for states `x, x'` with `dec(x) = s`, `dec(x') = s'`, every action `a`, and
   every binding `p` (parameters numbered as slots, TLA+ index `slot + 1`): `(x, x')`
   satisfies `A_a(p)` iff `p` is admissible in `s` (D7) and `s' ∈ Post_a(s, p)` (D8),
   including steps with `s' = s`. Per binding, not only for the disjunction `Next`: the
   fairness of D20 and the `after` check of D17 read `A_a(p)` at a fixed `p`;
4. *(Checks)* each `INVARIANT` holds at `x` iff the state rule of the same name holds at
   `dec(x)` (D16); each `after` `PROPERTY` holds on `⟦𝓜⟧` iff D17 holds, where D17 exempts a
   step whose successor equals its pre-state ([`after` assertions](#per-construct-argument));
   each temporal `PROPERTY` holds on `⟦𝓜⟧` iff D19 or D21 holds under the fairness of D20
   that the print mode selects;
5. *(Latches)* for a module that checks `precedes(p, q)`, the latch is a history variable:
   adding it changes neither which `X`-valuations are reachable nor the steps between them.

Status [read]: **not proved**. The argument below is a paper argument per construct, read from
`emit/tla/module.rs`, `emit/tla/pred.rs`, `emit/tla/mod.rs`, and `emit/tla/names.rs` beside
the native step relation in `core/explore/moves.rs` and the evaluator `core/expr.rs`. The
argument for step 3 needs an invariant of the builder: no action writes one `(var, param)`
with a multi-target `Transition` and also an `Assign` after it or a `Choose` before it
([Effects](#per-construct-argument)). The build enforces it: an action two of whose `Assign`,
`Transition` or `Choose` effects write one slot fails with `ConflictingEffects` (`core/types.rs::Action::slots_written_twice`, checked by
`core/build/mod.rs::Builder::one_write_per_slot`, which `Builder::finish` calls; corpus case
`safety_created_set_beside_transitions`). The argument also needs that no two params of one
action that can bind one slot write the same variable there with values that can differ, and
the build enforces that too (`ConflictingEffects`,
`core/build/syntax.rs::TransitionSystem::shared_slot_writes`; [Effects](#per-construct-argument)). For an addition
(`sets(UC, E.c == E.c + k)`) the argument needs the guard that keeps the sum in the Int range,
which the builder puts on the action with the effect (`core/build/sets.rs::Builder::add_effects`;
corpus case `z3_offset_at_the_top`). Steps 1 and 2, and step 3 per binding on unreduced
cones, are also checked as graph equality on every sample cone that fits the comparison's
cap, with edges compared with their params ([Sample comparison](#the-sample-comparison));
step 3 on a reduced cone's class moves, which print no params, and step 4 are not compared as
graphs with params: they are checked by action and by verdict comparison, and by the checks of
[The reduction, step by step](#the-reduction-step-by-step).

### Per-construct argument

**Variables and domains [paper; test].** Each variable of D2 prints as one TLA+ variable,
a function over `<E>_Ids == 1..n_E` (or a scalar for `now`), and its domain prints through
`emit/tla/mod.rs::render_value` and `domain_set`. `render_value` is injective on each domain: the
three existence values, Enum values as quoted names, Bool as `TRUE`/`FALSE`, nullable Enum
and Bool as strings with `"<null>"` first (no Enum value can be spelled `<null>`, since a
value is an identifier), a `Domain::Nullable` column as `"null"` or `"present"`, nullable Int
as `-1` then `0..m`, owners as slot `+1` with `0` for an unlinked optional key. So `dec` is a
bijection on `TypeOK` valuations (step 1).
`TypeOK` is an `INVARIANT` of every cfg `verify` and the comparison check (all print modes
but `Explore`, which lists no invariant), so a step of `𝓜` that leaves the domain would
be reported by TLC [assumed: TLC]. The test `cli/tests/engine_equivalence.rs::tla_names_cover_every_slot`
checks the naming; the graph comparison checks `dec` on every reached state [test].
Slot `s` of a variable is the TLA+ key `name[s + 1]` (`emit/tla/names.rs::TlaNames::canon`, which
the decoder's key table inverts), and `<E>_Ids` is `1..n_E`, so the quantifier
`\E p \in <E>_Ids` ranges over exactly the slots of D7. (`emit/tla/pred.rs::at` only names a
parameter `p<n>` or a bound variable `b<n>`; the `+ 1` lies in the value range `1..n_E`.)

**Init [paper].** `emit/tla/module.rs::init` prints, for each variable outside the reduced part: the
class variable's initial classes; `Exists` at `present` on a pre-existing entity and at
`absent` otherwise; and the base value under `Start::Base`, the whole domain under
`Start::Any`, the slot itself under `Start::Identity`. `core/explore/moves.rs::initial_states`
applies `Start` only on pre-existing entities, while `init` applies it to every entity. The
two agree because `core/build/vars.rs` sets `Start::Any` or `Start::Identity` only on a variable
of a pre-existing entity (variation columns under `Birth::PreExisting`; owners when
`child_pre`). That is an invariant of the builder, not a check in the printer. The product
of independent choices in D4 is the TLA+ function set `[ids -> set]`. Hence step 2.

**Actions and bindings [paper].** `emit/tla/module.rs::action` prints one operator per action with
parameters `p0 …`, and `next` prints `\E p0 \in <E>_Ids, … : A(p0, …)`. The parameter
conjuncts follow D7: `New` is `FirstAbsent(ex, p)`, defined as "`ex[p]` is absent and every
lower slot is not", which is the lowest absent slot; `Existing`, `Parent` and `Triggered`
require `present`; `Earlier` has no conjunct, and its run-mark guard selects the slot,
present or not, as D7 says. Guards print through `emit/tla/pred.rs::Ctx::pred`; guards that read the
successor are printed after the assignments and `UNCHANGED`, which matters only for TLC's
left-to-right evaluation, not for the meaning of the conjunction.

**Effects [paper; read for the multi-target cases; the effect-order invariant enforced by the build].**
`emit/tla/module.rs::effects` folds the effects into one `v' = [v EXCEPT …]` per written variable, and
`action` prints `UNCHANGED` for the rest, and `core/explore/moves.rs::each_successor` applies them to a copy of the
pre-state. The fold is per `(var, param)`: the printer writes one
`v' = [v EXCEPT ![p0] = …, ![p1] = …]` with the params in ascending order, and the native
step writes by slot in effect order. If two params of one action bound one slot and both
wrote `v`, TLA+'s `EXCEPT` would keep the higher param's value and the native step the later
effect's, and on a delete the printer resets only the deleted param's entries while the
native step drops every choice keyed by that param. Neither `candidate_slots` nor
`bindings_for` keeps two params of one entity apart, so the build checks it
(`core/build/syntax.rs::TransitionSystem::shared_slot_writes`, called by
`core/build/mod.rs::Builder::one_write_per_slot`): an action two of whose params of one entity can bind one slot
and write one variable there fails with `ConflictingEffects`, unless both writes are one
literal, which `EXCEPT` and the native step give alike in either order. oidc-auth's
`RedeemCode` writes so: it raises `EvTokensIssued` on its three `Parent` rows of `Grant`,
which may be one row, setting the mark to `true` on each. Two params can bind one slot
unless their roles bind present against absent rows, a guard `Index(p) != Index(q)` holds
them apart, they carry `m = j` and `m = k` with `j != k`, or one is `New` and the other
carries `m = k` with `k` not `m`'s base. Case by case:

- `Create`: both set the entity's `Exists` to `present` at the new slot, at once and in effect
  order (`Post::Expr` of `Value::PRESENT` against `next.set`).
- `Assign` with a literal or a parameter: the same value; a later assignment to the same
  slot replaces an earlier one in both.
- `Transition` whose every source has one target: both read the source on the pre-state. A
  matching arm writes its target; no matching arm leaves the earlier assigned value
  (`CASE … OTHER -> prev` against "no change" to the copy). The printer's shortcut for one
  target under a `transitions` guard (`from_guarded`) writes the target unconditionally,
  which is equal because the guard holds the column at a source.
- `Choose`: applied after every other effect in both (`\E v \in {...}` against the forks
  `Successor::fork` makes after the loop); a plain assignment does not override it in either, and a
  later `Choose` of the same slot replaces an earlier one in both.
- `Transition` with some source that has two or more targets. The engines decide when to
  make a choice differently. Natively the choice depends on the *current* source: two or
  more matching arms are forked after every other effect; one matching arm is written at
  once, so a later `Assign` of the slot overwrites it; no match leaves the slot. The
  printer decides per effect: when *any* source has two or more targets, the whole effect
  becomes `Post::ChooseIn` (`CASE cur = f -> {targets} … OTHER -> {prev}`), so a
  single-target source and the no-match case become one-element choices; a `ChooseIn`
  replaces an earlier `Choose` of the slot, and a later `Expr` (an `Assign`) is dropped.
  Tracing the four orders on a state whose current source has at most one target: an
  `Assign` *before* the transition gives the same successor in both (target, or the
  assigned value through `prev`), and so does a `Choose` *after* it (the `Choose` wins in
  both). An `Assign` *after* it differs (native: the assigned value; printer: the
  transition's target, or on no match the pre-state value), and so does a `Choose`
  *before* it (native: the `Choose`, forked last, wins; printer: the transition's target,
  or the pre-state value, since `prev` is the pre-state when the slot held a `Choose`). On a
  state whose current source has two or more targets, all four orders agree. The no-match
  case cannot arise in an action built from `transitions`, whose `TransitionFrom` pre-guard
  holds the column at a source. The post-guards (`core/build/transitions.rs::arm_guards`: one guard
  per `Transition` or `Choose` effect that has a `.when` arm or value) filter the successors
  the same way in both engines, so they reconcile the two effect readings only when they leave
  a single value: when both the `Choose` and the `Transition` carry such guards, both engines
  keep exactly the current source's target `t`, if the `Choose` guard allows it; when the
  `Transition`'s arms carry no `.when`, the native step keeps every enabled `Choose` value and
  the printed step keeps only `t`. So step 3 holds for multi-target transitions only under a
  builder invariant: no action has an `Assign` after, or a `Choose` before, such a
  `Transition` on the same `(var, param)`. The build enforces it: an action two of whose
  `Assign`, `Transition` or `Choose` effects write one slot fails with `ConflictingEffects`, the created-row shape (a guarded `sets` and a
  `transitions` of one created row's column in one use case) included.
- `Transition` with an offset (`sets(UC, E.c == E.c + k)`, or `- k`): the effect carries
  `offset: Some(k)` beside its arms, which are `v -> v + k` for each value `v` of the column
  whose sum the Int range holds (`core/build/sets.rs::Builder::add_effects`), so every source has
  one target. The native step reads the arms: a matching arm writes `v + k`, and a value
  with no arm would leave the slot. The printer does not print the arms: it writes
  `c' = [c EXCEPT ![p] = c[p] + k]` (`c[p] - j` for `k = -j < 0`), an expression as an
  `Assign`'s is (`Post::Expr`). The column is a number column without `@null` (the analysis
  refuses an offset on a nullable column), so its domain is `Domain::Int`, whose values
  print as the numbers themselves, and the printed sum is the arm's target wherever the sum
  is in `0..m`. Outside it the two would differ (natively no change, in the module a value
  outside `IntRange`), and the action's guard excludes that: `add_effects` adds
  `c[p] <= m - k` for `k > 0` (`GuardWhy::Room`) and `c[p] >= j` for `k = -j < 0`
  (`GuardWhy::Floor`), guards on the pre-state that print as ordinary conjuncts before the
  assignment, and `k = 0` needs none. An offset is the one write of its slot: another write
  of the column in the step fails the build with `ConflictingEffects`, an offset on a row
  the step creates with `OffsetOnCreatedRow` (the sum of a column there is a choice and a guard, not an offset), and `core/build/syntax.rs::TransitionSystem::shared_slot_writes` takes it for a write
  whose values can differ. The corpus case `z3_offset_at_the_top` runs both engines on
  `+ 1`, `- 1` and `+ 2` at the top and the floor of the range, at 1, 2 and 3 instances,
  verdicts only [test]. No sample and no `bfs_and_tlc_*` fixture has an offset, so no graph
  comparison sees one.
- `Delete`: both reset `Exists` to `deleted` and every column of `decl.columns` to base,
  and keep owners (D8). Both drop a choice on the deleted slot (`core/explore/moves.rs` retains only
  choices on other params; the printer overwrites the slot with the base value).
- `Each` ([D10b](./semantics.md#d10b)): one conjunct per column, `c' = [b0 \in E |-> IF match THEN v ELSE c[b0]]`,
  with the match unprimed. A column amounts are added to is `[b1 \in R |-> c[b1] + gain(1) + … + gain(n)]`, a term for each
  slot of the child, and one more conjunct holds each result in the values of the column, where the native step has no
  successor. No other effect of the action writes these columns (`build/each.rs` refuses it), so the order of the
  effects does not matter. The corpus cases `safety_each_rows`, `safety_each_totals`, `fair_each_rows` and
  `classes_each_step` run both engines [test].
- `Tick`: the action's guard `now < m` is an ordinary guard (`core/build/vars.rs`), and the
  effect prints `now' = now + 1`.

Hence step 3 for unreduced systems, under the assumption about params stated above. Step 3
includes self-loops: a step whose successor equals its pre-state satisfies the action formula
in both, and `vars' = vars` makes it a stuttering step in TLA+. That matters for fairness and
`after` (below).

**Predicates and null [paper; test].** `emit/tla/pred.rs` mirrors D5: quantifiers range over present
slots; `Count` is `Cardinality` of the present slots that satisfy the body; `Total` is a sum
written out over every slot, `IF` the slot is present and meets the body `THEN` its number `ELSE 0`
(corpus cases `safety_total_of_children` and `safety_total_two_sides`); `In`/`Not In`
on a slot is `\in`/`\notin` of rendered values, and otherwise the disjunction of
equalities. In `numeric`, `null` is `-1`, which lies outside `IntRange`; `=` and `#` compare
it as a value, so `null` equals only `null` and differs from every number, as D5 says; an
ordered comparison conjoins `x # -1` for each nullable operand, so `null` is never
ordered. A slot index read as a number prints as `(p - 1)`, the slot itself, since a TLA+
index is the slot plus one, as `core/expr.rs::compare` reads `Operand::Slot`. A comparison of an
arithmetic `@derived` column (`calculated`) prints the arithmetic over the slots, on TLA+'s
integers, and conjoins `x # -1` for each nullable slot it reads, since `a - b` can be `-1` with
neither null; two values are equal when neither has a null operand and the numbers are, or when
both have one. TLC's integers have 32 bits, and the build refuses a column whose value could
leave them (corpus case `safety_derived_arith`). The guard of a `sets` that reads such a column prints
the same comparison with the target's primed slot (corpus cases `safety_derived_sets` and
`safety_null_derived_copy`). Non-numeric
operands compare by rendered value, which is index equality because `emit/tla/mod.rs::render_value` is
injective. An owner against a slot index is `owner = index`, where an unlinked owner `0`
equals no index. The native side of these rules has Kani harnesses (`core/expr.rs`:
`numbers_compare_as_i64_and_null_is_never_ordered`, `compare_negates_and_mirrors`); the
printer's side has none, and the two are tied by the corpus cases `safety_null_*` and the
fixtures `bfs_and_tlc_agree_on_null_in_a_check` and `bfs_and_tlc_agree_on_set_membership`
[test].

**Int-like columns and `now` (T16) [paper].** Both engines take the range from one
`Bounds` value: `Domain::Int` is `[m+1]` and the constants of D2 natively, and the module prints them as `IntRange`, from
`ts.ints`, and a choice as the numbers of its own column. Literals and `@default`s no run holds are build errors
(`IntLiteralOutOfBounds`), and an addition `sets(UC, E.c == E.c + k)` runs only under its
guard that the sum stays in the range ([Effects](#per-construct-argument)), so no effect
writes outside the range. `Tick` stops at `m` in
both through the same guard. Tests that run both engines on Int-like columns and `now`
[test]: the corpus cases `z3_int_and_now_boundary` (Int `0..5`), `z3_now_past_the_top`
(`--int-range-max 6`) and `z3_offset_at_the_top` (additions at both ends of Int `0..5`),
whose headers give TLC verdicts that rules 1 to 3 hold TLC to; the
fixtures `bfs_and_tlc_agree_on_a_date_sets` (a `Date` column on the `now` clock) and
`bfs_and_tlc_agree_on_two_actions_of_one_name` (its `tick_use_case` model, a deadline passed
by `Tick`), graph comparisons at 1 and 2 instances and Int `0..5`; and the sample graph
comparison, which decodes every Int column of every reached state. TLC runs beside BFS at no
`--int-range-max` but 5 (the default), the 6 of `z3_now_past_the_top`, the 7 of
`z3_int_listing_past_the_top`, and the 255 of `width_nullable_int_top`, which the build
rejects.

**Split use cases and run marks [paper; test].** The run mark is a variable like any
other: `UC_1` guards it at `none` and sets `1`, `UC_i` binds the `Earlier` row by the mark, a row it is the first to write at `none`,
and sets `i` or `none`, and a delete does not touch it in either engine (`core/build/vars.rs` puts
only column and driven-comparison variables in `decl.columns`, which is what a delete resets).
Tested by `bfs_and_tlc_agree_on_split_use_cases`, `…_on_a_guard_over_every_group`,
`…_on_an_interleaving_between_two_steps`, and the corpus case `fair_split_use_case`.

**Events: latches and counters [paper; test].** Raised latches and counters are variables
of D2 with guards and assignments from the builder; the printer has no code of its own for
them beyond the generic action path. A cone that leaves the mark out drops the conjunct and
the `Triggered` parameter in the system, so both engines read the same over-approximation;
what that cone's counterexample means is a question for the cone, not for agreement
([cones.md](./cones.md#safety-cones)). Tested by the corpus cases `fair_triggered_handler`,
`fair_counted_exposes_lost_run`, `safety_counted_once_per_raise`, `safety_event_overflow`.

**State rules [paper].** `emit/tla/module.rs::checks` prints each rule as `\A b … : (present …) =>
(body)` (`closed`), the binding-over-present-slots reading of D16. A rule over an entity
with no present slot holds vacuously in both.

**`after` assertions [paper].** `AfterAssert_i == [][(\A p : UC(p) => post')]_vars` over the
last step of each variant. Because `UC(p)` is a predicate on state pairs, it holds of
`(s, s')` exactly when `s' ∈ Post_UC(s, p)` (step 3), so the TLA+ property quantifies over
the same steps as D17. `[A]_vars` is true on every step with `vars' = vars`, so neither TLC
nor the native checker checks an `after` on a step whose successor equals its pre-state. The
native checker skips that check explicitly (`core/explore/bfs.rs::Bfs::take` continues before
`check_after` on `Probe::Loop`, which `core/explore/probe.rs::Probes::read` sets for a successor
equal to its source in every build, independent of `Probing`). D17 and the language
reference state the exemption, and a last step that only stutters is reported as vacuous. The
engines agree.

**Temporal properties [paper].** `checks` prints the binding quantifier `\A b …` in one of
three places: outside the temporal operator for `always`, `eventually` and `leads_to`
(`P == \A b : F`, or `P == Fair_P => (\A b : F)`); inside the action of `[][…]_vars` for
`stable` and `unchanged`; and inside `[]` for `precedes`. Per operator:

- `always(x)`: `[](trig => x)`, D19.
- `eventually(x)`: `[](trig => <>x)`, which is D21 with `cause = true`: `<>` includes the
  current state, as D21 reads `goal` at `j = i`.
- `leads_to(x, y)`: `(trig /\ x) ~> y`, by definition `[]((trig /\ x) => <>y)`, D21.
- With `.present()` the build conjoins `pres` into the goal predicate before printing, so
  the printed goal is `pres /\ x` (`pres /\ y`), D21's goal for the modifier; the steps
  above apply to it unchanged.
- `stable(p)`, `unchanged(…).when(p)`: `[][\A b : (trig /\ p) => (pres' => …')]_vars`, D19,
  with the link read before the step only and stuttering steps exempt in both.
- `precedes(p, q)`: a latch `P_seen[b]` initialised to `trig /\ p` on the initial state and
  set to `P_seen[b] \/ (trig /\ p)'` by every action, with `[](\A b : (trig /\ q) =>
  P_seen[b])`. The latch is a history variable (Abadi and Lamport 1991): it reads the
  other variables and constrains none, so it does not change which `X`-valuations are
  reachable or the steps between them (step 5), and `P_seen[b]` at `s_k` equals
  `∃j ≤ k. trig_b(s_j) ∧ p_b(s_j)` by induction on `k`. Hence D19.

`trig` is `present /\ link` (`emit/tla/module.rs::trigger`), D19's `trig_b`.

**Fairness [paper; test].** For a property with `.fair(UC, …)`, `emit/tla/module.rs::fairness`
prints, per action `a` of a listed use case, `\A κ : WF_vars(\E new : A_a(κ, new))`, the
quantifier over the parameters that key a fair instance (`core/types.rs::ParamRole::keys_fair_instance`)
outside and the `New` parameters inside; when a scope keeps no action of the listed use
cases, `Fair_P` is `TRUE`. In TLA+, `WF_vars(B)` requires `<B>_vars` to occur
infinitely often if it is continuously enabled, where `ENABLED <B>_vars` asks for a
`B`-step that changes `vars`. That is D20 per fair instance: enabled means a successor
`s' ≠ s`, taken means a step of that instance to another state. Two consequences that
the native checker must match, and that have corpus cases:

- a self-loop is neither enabling nor a step (`fair_selfloop_not_enabling`);
- a step that some other action also produces satisfies `<A_a(κ)>_vars` and so counts for
  the fair instance, because `A_a` is a predicate on state pairs, not an action label
  (`fair_same_edge_two_bindings`).

The property is printed as `Fair_P => (…)`. `ConeProperty(i)` omits `WF_vars(Next)`
(`Plain` in D20). The other modes of `print` conjoin it to `Spec` exactly when `T'` has a
liveness property ([Module](#terms)), and `print_state_models` (the `Deadlocks` and
`Witnesses` modules) never does; the `_WF` run's module is `Property(i)` of a liveness
property, so it always has it (`WfNext`). Where a module has it but checks only safety, it
is harmless: `WF_vars(Next)` is a fairness condition on a subaction of `Next`, so `Init /\
[][Next]_vars /\ WF_vars(Next)` is machine closed (Lamport 2002, §8.9; the notion is
Abadi and Lamport's, 1991), and adding it changes no safety verdict. TLC's support for
fairness quantified over a finite constant set is [assumed: TLC].

**Reduced cones [test; no paper argument; the quotient tables are common-mode].** A cone
reduced by its sub-lifecycle prints a class variable and tables computed in Rust
(`emit/tla/module.rs::reduction`, `bits`, `rise_expr`): the observed values of each class's
representative, the class successors per action of the sub-lifecycle, and the `Rise` table
from inputs and bits to the next class. TLC therefore explores the quotient as the Rust
code computed it. Every print reads those tables back from the module text and holds them to
the `Reduction` [runtime] ([print-time checks](#terms)), so the printed tables are the
`Reduction`'s; the `bits` operators and the `rise_expr` staging are not read back. Under `--with-tlc` the number of states TLC reaches on a reduced state-model module that TLC
counts (each with a `Deadlock_` check, and one without such a check up to 1,000 states) is held
to BFS's [runtime] ([§2](#2-the-agreement-rules)). A wrong bit or rise that changes the number
of reachable states fails that check. It checks the native exploration of that quotient, not the quotient's
soundness (A8). This document gives no paper argument that the printed class move (the
`is_class_move` branch of `action`), the `Rise` lookup, and the bits denote the native
reduced step (`core/reduce/mod.rs::TransitionSystem::moves_of_into` with a reduction). Step 3 on reduced systems therefore rests on the graph comparison
of reduced sample cones and, on the corpus, on the refinement check of
[The reduction, step by step](#the-reduction-step-by-step), which holds every step of the
unreduced cone to a step of the printed reduced module. The sample comparison does compare the reduced cone's violated
checks with the unreduced cone's, through TLC on both
([Sample comparison](#the-sample-comparison)), but only on cones whose unreduced BFS fits
its cap. TLC never checks a property under `WF_vars(Next)` on a reduced module: the `_WF`
module is printed from the unreduced cone (`cli/src/property_cone.rs::PropertyCone::bundle`), while
the native `WfNext` run may run on the reduced cone, which is compared only through the
final verdict ([§2](#2-the-agreement-rules)). A reduced safety cone's module does carry
`WF_vars(Next)` when the cone keeps a liveness property (`emit/tla/mod.rs::print_with` adds it
in every mode but `ConeProperty` when `needs_fairness`); its cfg checks safety only, which
the fairness conjunct does not change, as above.

**What the module does not state [read].** `can_reach` prints as a comment: TLC cannot state
`AG EF`. `core/tests/oracle.rs::can_reach_and_deadlocks_agree_with_a_naive_oracle` (main
only) checks `can_reach` and deadlocks against an exploration of its own instead. Deadlocks,
the finding of D25, are not TLC's `CHECK_DEADLOCK` (always `FALSE`) but the `Deadlock_*`
invariants of `emit/tla/mod.rs::print_state_models`, which are one-sided by design (T6).

### Status of T1

[read] The table sums up the argument above and the tests of [§3](#3-differential-evidence).

| Step of T1 | Paper argument | Test | Assumed |
|---|---|---|---|
| 1, 2, 3 (states, init, steps) on unreduced systems | above; step 3 for multi-target transitions under the builder's effect-order invariant, which the build enforces (`ConflictingEffects`), for an addition under the range guard the builder puts on its action, and for every effect under the builder's rule, which the build enforces too, that no two params of one action that can bind one slot write one variable there with values that can differ | graph equality on every sample cone under 300,000 states, at 1 and 2 instances, edges with their params; the 36 `bfs_and_tlc_*` tests of `cli/tests/engine_equivalence.rs`; at run time under `--with-tlc`, the number of reachable states of each state-model cone TLC counts ([§2](#2-the-agreement-rules)) | TLC's `-dump dot` lists every edge, self-loops included |
| 3 on reduced systems | none (not argued here) | graph equality on reduced sample cones, class moves by action alone; the reduced cone's violated set against the unreduced one's; on the 23 reduced corpus cones, every step of the unreduced cone a step of the reduced module or a stutter ([The reduction, step by step](#the-reduction-step-by-step)); at run time under `--with-tlc`, the number of reachable states of each reduced state-model cone TLC counts ([§2](#2-the-agreement-rules)) | the quotient tables (common-mode) outside the corpus |
| 4, state rules and `after` | above, with D17's stuttering exemption | verdict and violated-set comparison on every compared cone; each TLC trace replayed through the native step relation | TLC |
| 4, temporal properties and fairness | above | verdicts only: 23 `TEMPORAL_CASES` at 2 instances (under `-lncheck final`, [Batch JVMs](#batch-jvms)) and the corpus at each case's flags | TLC's liveness checking under quantified weak fairness |
| 5, latch | above | verdicts, and for a violated `precedes` TLC's trace replayed and the trace length and witness BFS gives held to it (`cli/tests/engine_equivalence.rs::explored_agrees`): `explored_along` and the sample `order_stability.rdra` (both in `TEMPORAL_CASES`) and the corpus case `safety_precedes_latch`. The graph comparison prints `PrintMode::Safety` modules, which declare no latch (`emit/tla/mod.rs::checked_properties` checks no property in that mode), so it never sees one | |

[read] Step 3 is checked per binding: the graph comparison prints the cone with one `Next`
disjunct per binding (`tla::print_bound`), TLC names each edge after it, and edges compare as
`(from, to, action, params)` (`cli/tests/engine_equivalence.rs`, `type Move`). A class move of a
reduced cone prints with no params, so its edges compare by action alone.

## 2. The agreement rules

<!-- derived-from ../engine-agreement.md#agreement-rules -->
<!-- derived-from ../engine-agreement.md#known-disagreements -->

**What is compared at run time (T2, T3) [runtime].** Under `verify --with-tlc`,
`cli/src/verify/compare.rs::disagreements` compares, per job:

- a safety cone: the two verdicts, and when both are `counterexample`, the set of checks
  each run violates, TLC's read by replaying each TLC trace (`tlc_replay::explain_violation`);
- an `Explored` property (`stable`, `unchanged`, `precedes`; T4): the final verdicts, the
  whole-model run's where a cone left the property open;
- a property cone: each run in `Native::runs` against the TLC run on the same system
  (`RunOn`: property, graph, fairness), then the final verdicts. For a liveness property
  whose `Plain` run on a reduced cone finds a counterexample that needs the `_WF` run, `cli/src/verify/native.rs::Plain::of`
  first runs `core/explore/liveness.rs::ComponentRun::decide_liveness_reduced` on the
  reduced cone (every class that can loop taken as a stop; A15), and when that returns
  `Holds` or `Violated`, `cli/src/verify/native.rs::native_property_after` records it as the native `WfNext` run.
  TLC's `WfNext` run is always the `_WF` module, which `cli/src/property_cone.rs::PropertyCone::bundle(ConeRun::WfNext)`
  prints with `PrintMode::Property` from the unreduced cone (`cli/src/verify/jobs.rs`). That native
  run, printed `WF_vars(Next) on the reduced cone (native only)`, meets no TLC run and is
  compared only through the final verdict ([Scope](#what-agreement-can-show)).

`differ` treats a pair as a disagreement when both are `Some`, they differ, and neither is
`ToolError`. Each disagreement prints `error[EngineDisagreement]` and makes the run's
`result:` `tool_error` (`cli/src/verify/mod.rs`). State models are compared separately
(`cli/src/verify/state_models.rs::state_model_disagreements`, one-sided for deadlocks).

**The size of each state-model graph [runtime; paper].** On each `StateModel_` module,
`state_model_disagreements` also compares TLC's count of distinct states with BFS's, and a
difference is `error[EngineDisagreement]` (`[states]`). TLC's count is that of the first
deadlocks run; a module with no `Deadlock_` check has no deadlocks run, and its count is
that of the first witnesses run when that run had `-continue` (at most 1,000 states by BFS,
`CONTINUE_STATES`), which keeps TLC going past each violated `Witness_` to the end of the
reachable set (`StateModelRan::counted`). A larger module with no `Deadlock_` check is not
compared: its witnesses run stops at the first state it reaches that has a witness. The
module has no latch (`print_state_models` latches nothing), and BFS
explored the very system it prints (a stopped cone has no state-model module). On a reduced cone
BFS's state holds the T state and, in S, the representative of its class: the initial state
gets it (`Reduction::canonical_initial`), a rise and a class move write it
(`moves_of_into`), and a T action writes no S var. No two classes share a representative
(`Reduction::class` reads the class back from it), so BFS's states and the module's pairs of
a T state and a class var are in one-to-one correspondence, which `dec` is. So where T1 (1)
to (3) hold, on the reduced step too, `dec` is a bijection between the two reachable sets
and the counts are equal; a difference shows that T1 fails for this module, that BFS or TLC
missed or added states, or that a count was misread. Equal counts do not show equal graphs.

**Every TLC trace replays [runtime].** `cli/src/verify/compare.rs::unreplayed` replays every trace of the TLC run
each cone, property or whole-model job reports, whatever the native verdict (a safety cone's one-worker run and its reruns, or its several-worker run when that run is not run again on one worker or the count stops the one-worker run; of a property cone's runs the last, so not the cone's trace once `_Full` or `_WF` ran; a state model's run is read without its traces), and a job with one that does not replay prints
`error[EngineDisagreement]` and ends `tool_error`.

**Caps are asymmetric [read].** Native cone runs stop at `--max-states` or where BFS cannot finish,
never at the time budget: the cone `Caps` that `cli/src/verify/mod.rs` builds carry no deadline, and
the only `.until(…)` in `cli/src/verify/` is `WholeRun::caps`, which only whole-model runs use, as they alone search a stopped graph under a
deadline (`cli/src/verify/native.rs::WholeGraph`)
(`cli/src/verify/native.rs::Native::capped` says "stopped at the state cap (--max-states)"). TLC
cone runs have no cap of their own: `cli/src/verify/tlc.rs::run_cfg` runs TLC to the end, and only
whole-model runs (`run_whole`) are killed at the budget or the state cap. So a native cone
run can stop where TLC's run of the same module decides. The one bound runs the other way: a
safety cone the native checker counted past `TLC_CONE_STATES`, which only the symbolic engine
decides, is not started, or is killed once the count comes (`run_cfg` polls it), and a cone
checked in it (`covering`) does not run; either is `not decided (not run: ...)`. A TLC run that
ended before the count came is read the same way at the end of the run
(`Ran::past_cone_limit`), so the line does not depend on timing; a violation TLC printed, before the kill or in a run that ended, stands, as a counterexample the comparison reads, except in a run that ended and then failed to read the trace back (`readback_failed`, a `tool_error`), which on such a cone is `not decided`. A safety cone whose
several-worker run printed a violation and ended is run again on one worker (`run_job`), unless
that run ran out of memory or the count had already come, when the several-worker run stands, read
as above; when the
count stops that rerun before it prints a violation, the several-worker run stands, its violation
with it, and its line notes that the rerun stopped. A safety cone the native checker gives no
count before TLC's cone runs end (one decided on its value classes, by its havoc systems, by a proof or by a covering cone, one stopped at
the caps of a cone it cannot finish, at `--max-states` or once every check failed) has no bound,
and neither has a property cone or a `stable`, `unchanged` or `precedes` run, whatever the
native checker counted of it: `run_cones` holds only safety cones to the limit.
`cli/tests/verify_cli.rs::tlc_leaves_a_cone_past_its_limit_to_the_native_checker` (main only) runs a
601-state cone with the limit set to 600 and to 601 (`RDRA_TLC_CONE_STATES`, an undocumented
variable that replaces the limit): not run at 600, `ok` at 601.
`::tlc_leaves_a_cone_past_the_states_bfs_numbers_to_the_native_checker` (main only) runs a
cone of 9,663,774,721 states at the default limit, and patent-ops with the limit at 100,000
for a cone checked in one past it. `cli/src/verify/tlc.rs::fault_tests::a_run_stopped_past_the_limit_keeps_the_violation_it_printed`
(unix only) kills a stand-in TLC that has printed a violation and reads the run as a
counterexample.

**Decided against undecided [read].** Rule 1 says `not decided` from either engine is no
disagreement. The code keeps it for final verdicts, where `Decision` maps `Undecided` to
`None`, and per run: `cli/src/verify/native.rs::Answer::outcome` maps `Answer::Stopped` to `None`, so a
native run stopped at a cap is recorded in `Native::runs` as not decided and compared with
nothing. This holds for every push into `Native::runs` (the `Plain` and `Full` runs of
`native_property_after` and its unreduced `WfNext` run); the
reduced `WfNext` run records no entry when undecided.

**The corpus harness's own reading [read].** In `cli/tests/engine_corpus.rs::check_case`,
rule 2 (`rule_2`) fails a native `Cone_` line without TLC's line for the same module when the
header gives its checks a TLC verdict, and rule 8 (`rule_8`, T10) fails a check the reduced run
decides and the run on unreduced cones does not decide the same way, `not decided` included;
`rule_2_fails_a_tlc_line_the_header_expects_and_the_run_lacks` and
`rule_8_fails_a_check_the_unreduced_run_leaves_undecided` test both on canned output. Rule 1 in the
harness reads the printed verdicts, so it inherits the run-time comparison above.

**Known disagreements [read].** The corpus has none: no case carries a `known` line (0 of 140 corpus cases).

## 3. Differential evidence

<!-- derived-from ../engine-agreement.md#the-corpus -->
<!-- derived-from ../engine-agreement.md#the-sample-comparison -->
<!-- derived-from ../engine-agreement.md#the-reduction-on-random-models -->
<!-- derived-from ../cli-reference.md#partial-runs -->

Differential testing (McKeeman 1998) runs two implementations of one specification on the
same input and treats a difference as a fault in one of them. Its power is bounded by the
inputs, and it is blind to faults the implementations share. Each source below is
described by its inputs, what it compares, and what it cannot detect. Counts are counted in
the code; a measured number says where it comes from.

[read] for every description in this section of what a test, script, or job runs and
compares; what the test shows when it passes is [test].

### The corpus

`cli/tests/engine_corpus.rs` over `cli/tests/engine_corpus/*.rdra` (T7).

- **Inputs.** 140 cases with 375 `expect` lines; families `cap` 2, `classes` 10, `cone` 17,
  `constants` 5, `fair` 10, `presence` 9, `safety` 51, `sym` 10, `width` 2, `z3` 21. 72 cases carry a `bfs=` list.
- **Bounds.** TLC runs at the case's flags: 2 instances and Int `0..5` by default; 1 instance
  in the thirteen cases with `--instance-count 1`; per-entity counts above 2 in three cases
  (`presence_per_entity_slots`: Loan and Room at 3 over `--instance-count 1`;
  `safety_count_per_entity`: Loan at 4, Shelf at 3; `sym_per_entity_bounds`: Room at 3,
  Booking at 2); one entity held at 1 instance (`--instances X=1`, the others at 2) in five
  cases (`classes_reduced_cone`, `sym_arm_reorders`, `sym_deleted_row_owner`,
  `sym_lift_compose`, `sym_relink_loop`);
  `--int-range-max` in five cases (5, 6 or 7 in four `z3_` cases, 255 in
  `width_nullable_int_top`). The `bfs=` runs at 1, 3 and 4 instances run TLC beside BFS too.
- **Compares.** Each engine against the hand-written header, rules 1 to 3 against TLC, rules 4,
  5 and 9 z3 against BFS, and rule 8 against the native run on unreduced cones.
- **Detects.** The header is the only check of common-mode code outside the reference
  interpreter's subset: the planted-bug table of
  [What the corpus catches](../engine-agreement.md#what-the-corpus-catches) records two
  planted bugs in the cone ladder that moved both engines and were caught by the headers
  alone.
- **Cannot detect.** A trap no case names. A header written wrong in the same way as the
  code (the header is reasoning by the same people who wrote the code). Deleting a case is
  caught: `every_corpus_header_is_well_formed` compares the cases with
  `cli/tests/engine_corpus/CASES` both ways.

### The sample comparison

`cli/tests/engine_equivalence.rs::a_bfs_and_tlc_reach_the_same_states_and_verdicts` (T5).
This is the closest thing to translation validation (Pnueli, Siegel and Singerman 1998)
the project has: per input, it checks steps 1 to 3 of T1 on the reachable fragment, rather
than the translator once for all inputs.

- **Inputs.** Every cone of every root of `samples.txt` (49 roots), at `Bounds::STATES`
  (1 instance) and `Bounds::VERIFY` (2 instances), with `.lemma()` rules and `can_reach`
  left out (`plan_model`).
- **Compares** (`check_cone`). TLC's distinct-state count and its `-dump dot,actionlabels`
  graph, decoded through `dec`, against the BFS graph: the reached states, the initial
  states, the edges as `(from, to, action, params)` from a module printed with one `Next`
  disjunct per binding (`tla::print_bound`); the state-model findings of every entity on
  both graphs; the violated invariants and `after` assertions, rerunning TLC without each
  found check until no new one appears; and each TLC trace replayed through the native
  step relation (`replay_violations`). `a_corrupted_tlc_trace_does_not_replay` checks that
  the replay rejects a corrupted trace.
- **Unreduced and reduced.** `check_one_cone` compares the unreduced cone only when its BFS
  completes under `STATE_CAP` (300,000 states), and the reduced cone only when its run
  completes under the same cap. A cone joins `VERIFY_FALLBACK` (26 cones) when the run `verify` decides it by at 2 instances,
  the reduced one where it reduces, passes the cap. A cone whose unreduced BFS passes 300,000 states while
  its reduced BFS fits is compared reduced only; `VERIFY_REDUCED_ONLY` lists those (33
  cones), and the test fails when the list and the run differ. On such a cone TLC reads the
  Rust-computed quotient tables, so the comparison says nothing independent about the
  reduction there. A reduced cone's class move prints with no params, so its edges compare
  by action alone.
- **Cannot detect.** Temporal properties (not printed in `PrintMode::Safety`); anything at
  3 or more instances; any cone of the 26 at 2 instances.

`a_property_cone_decides_what_the_whole_model_decides` (T3; release jobs) runs the property ladder on 23
`TEMPORAL_CASES` (7 sample files and 16 inline fixtures), at 2 instances, each run of each
property against TLC's run of the same module, and the cone's final verdict against the whole
model's TLC verdict. It compares verdicts, not graphs. Its native `WfNext` run is always
`Fairness::WfNext` on the unreduced cone, as TLC's is; it never calls
`decide_liveness_reduced`, so the reduced-graph `_WF` search is compared with TLC only under
`verify --with-tlc` (the corpus harness passes `--with-tlc` to every case; the `cone_reduced_*` cases are written for A15). That
`cone_reduced_no_loop_capped` reaches `decide_liveness_reduced` is held by its header: under
its `--max-states 300` the case is `ok` only through the reduced `_WF` run, and the corpus
harness fails it otherwise. No test asserts that `verify` calls the function on this case;
`cli/tests/engine_corpus.rs::a_reduced_wf_next_run_decides_what_the_unreduced_one_decides` calls it, under
`Caps::VERIFY`, on every liveness property of a corpus case whose cone reduces, and fails when
it answers holds or violated and the unreduced cone's `WfNext` run answers otherwise.

### `verify --with-tlc` on the sample roots

`scripts/verify-samples.sh --with-tlc --tlc-roots scripts/tlc-roots.txt` in CI's
`formal-verify` job runs TLC beside the native checker on the six roots that have a
`VERIFY_FALLBACK` cone (clinic-ops, patent-ops, food-permit-ops, insurance-claim-ops,
oidc-auth, microblog-oidc) and on every `verify` header line with flags, at each root's
header bounds; `cli/tests/engine_equivalence.rs::every_fallback_root_runs_tlc_in_formal_verify` fails
when a root with such a cone is missing from `scripts/tlc-roots.txt`. These roots' temporal
properties are compared with TLC here, and patent-ops's also at the default bounds in
`cli/tests/verify_cli.rs::tlc_leaves_a_cone_past_the_states_bfs_numbers_to_the_native_checker`
(main only). It is held to the run-time rules of
[§2](#2-the-agreement-rules).

For oidc-auth the header bounds do not reach the 13 `VERIFY_FALLBACK` cones at 2 instances.
Its headers (`samples/oidc-auth/buc/buc_ciba.rdra`) run `verify --instance-count 1 --prove
--deny-undecided`, and at 2 instances only `verify --deny-undecided --entity
BackchannelRequest --entity DeviceAuthorization --entity LogoutNotice --entity SigningKey`.
Under `--entity`, a run checks the selected entities' views and the invariants and `after`
assertions that bind them (cli-reference.md, "Partial runs"); the 13 cones are the views of
eight browser-flow entities and five invariants over Interaction, AuthorizationCode, Grant,
RefreshToken, and AuthorizationRequest, none of which that line selects. So no CI job runs
TLC on those 13 cones at 2 instances, not even as a verdict comparison.

The other five roots' 13 fallback cones run at the default 2 instances here, but by the code
only the 5 that are cones of invariants or `after` assertions get a TLC run: `verify` gives
an entity target no TLC safety job (`cli/src/verify/jobs.rs::cone_jobs`), and runs an entity cone's
state models under TLC only when its BFS completed within `STATE_MODEL_TLC_STATES`
(100,000) states (`cli/src/verify/bfs.rs::state_model_cones`), which a fallback cone, past 300,000
states at 2 instances, does not. So the 8 entity cones among the 13 meet TLC at 1 instance
only, in `engine_equivalence`, unless one has the same variables as an invariant or `after`
cone of the run, whose TLC job then explores the same module. Which of the 8 do is open; the
gap is claims row [T5](./claims.md#d-agreement-with-tlc).

### Random models

`scripts/reduction-diff.py` (T9) generates models of three to five entities with chains,
quantified guards, `.along`, a split use case, `chooses`, a timer, events (`raises` and `triggers`), `after` assertions and
properties, at 2 or 3 instances, and compares `verify --no-prove --deny-undecided` reduced against
unreduced (no proof, so z3 does not decide a cone on either side). With `--with-tlc` both runs also run TLC, and a seed with
`error[EngineDisagreement]` is listed as `disagreed`. In CI, a pull request runs the 522 seeds
of `scripts/reduction-diff-pr-seeds.txt` without TLC, and main runs 45 fixed seeds with TLC,
some at 3 instances (`.github/workflows/ci.yml`, the `formal-verify` job). The runs fail when they compare or
reduce fewer seeds than a floor (`--min-compared 500 --min-reduced 200` on a pull request,
`40` and `20` on main). TLC
therefore sees 45 random models per main run, the same 45 each time. The generator draws no
`Count` predicate (A11), so count predicates get no random coverage. Counted triggers have a
generator mode, `scripts/reduction-diff.py --counted` (`.counted(k)` with `k` of 1 or 2 on every
event's `triggers` line), which no workflow passes.

The first generator rarely draws a param on a stub (claims row
[A8](./claims.md#a-cones-of-influence-and-reductions)): of the 522 pull-request seeds, one binds a
fold's `Triggered` param on a stub and none a rise's (a count recorded in the comment of the
`--stubs` step of `.github/workflows/ci.yml`; no test asserts it). A second
generator, `scripts/reduction-diff.py --stubs`, draws cones that reduce with a folded S action's
`Triggered` param on a stub and a rise's `Parent`, `Existing` or `Triggered` param on one,
nested reductions among them. A pull request and main both run 95 of its seeds without TLC, and the
`shadow` job runs 30 of them. The runs fail when fewer seeds than a floor
reach each shape. No TLC run sees these models.

### The reduction, step by step

<!-- derived-from ./cones.md#the-reduction-by-an-independent-sub-lifecycle -->

`cli/tests/engine_corpus.rs::tlc_refinement_holds_on_every_reduced_cone_of_the_corpus` (A8,
T1 on reduced systems) has TLC check a reduced cone `R` against its cone `C` step by step,
not only by verdict. [read] for the description; what a pass shows is [test].

- **Modules.** For each reduced cone of a corpus case at the case's header bounds (the cones
  of its targets and of its properties, each distinct pair of modules once), the test prints
  `C`, the cone unreduced, and `R`, the cone reduced by that target's seed alone (as
  `a_reduced_wf_next_run_decides_what_the_unreduced_one_decides` reduces it, not with the
  seeds of every target sharing the cone united), both in `PrintMode::Safety`, and a third
  module from `emit/tla/refine.rs::print_refinement`. That module `EXTENDS` `C` and
  instantiates `R` with its class variable set to `RefClass`, the class of the state's key
  `x(t, s)`: the S variables and raw inputs as `C` holds them, and the input bits through
  `R`'s own `In_<g>` operators. The class comes from a table of every state the extended
  sub-lifecycle's run reaches, with the class of its block
  (`core/reduce/table.rs::TransitionSystem::class_table`, the run and partition that `lift`
  uses), printed as a hash table: the module hashes the key's codes as the printer does and
  searches one bucket. `RefClass` is 0 for a key the table does not list.
- **Checks.** The cfg is `C`'s `Init` and `Next`, `INVARIANT RefReached` (`RefClass # 0`) and
  `PROPERTY RefSteps` (`RefR!Init /\ [][RefR!Next]_RefR!vars`). On every reached state of `C`,
  the key is a state of `X_n` (the first conjunct of
  [Lemma 6](./cones.md#the-reduction-by-an-independent-sub-lifecycle)). Every initial state of
  `C` maps to an initial state of `R`. Every step of `C`, its S part replaced by its class, is a
  step of `R` or leaves `R`'s variables alone: an `S_a` step is a class move of the printed
  `Succ_` table or stays in its class, and a `T` step that changes the inputs moves the class
  as `R`'s `Rise` lookup does, stage by stage. So it checks the `C ⇒ R` half of Theorem A8's
  correspondence on the reached states of `C`, and the printed `Rep_`, `Succ_` and `Rise`
  tables with it.
- **Independence.** TLC explores `C` from `C`'s module, whose agreement with the cone is T1
  for unreduced systems, and computes `R`'s steps from `R`'s module. The check shares with the
  reducer the extended sub-lifecycle and its partition, through the table. It shares no
  class move or `core/reduce/mod.rs::Reduction::recanon` of the reduction under check, no
  `core/reduce/mod.rs::TransitionSystem::plain_moves` and no lift; on a nested cone the table's run
  of the extended sub-lifecycle steps by the inner reduction's class moves and `recanon`
  (`core/reduce/table.rs::TransitionSystem::class_table`). A step the extended sub-lifecycle
  drops leaves its successor's key out of the table, which `RefReached` reports.
- **Nested reductions.** The run of an extended sub-lifecycle that is itself reduced holds
  each state with its inner S part replaced by the inner class's representative. Its table
  lists, for each such state, every state whose inner S part is in that inner class, from the
  inner reduction's own table, so the key a cone state has is listed. The test fails
  unless a nested cone is among those it checked.
  A table past 200,000 states (`CLASS_TABLE_CAP`) is refused, and so is one whose extended
  sub-lifecycle does not rebuild (`NoClassTable::Rebuilt`). The test pins 23 cones
  checked and none refused (`CHECKED`, `REFUSED`).
- **Planted faults.**
  `cli/tests/engine_corpus.rs::tlc_refinement_catches_class_moves_left_out_that_tlc_on_the_reduced_cone_misses` empties
  the first five nonempty cells of `Succ_Use` in `R` on the first reduced cone of
  `cone_triggered_param_on_a_stub` whose `R` has that table. TLC on `R` alone prints the same verdicts as on the unplanted `R`, and the
  check reports `RefSteps` violated. `::tlc_refinement_catches_a_param_left_on_a_stub`
  (shadow builds only) runs the check in a process with
  `RDRA_ISH_DROP_RULE=bind_stub_params_unchecked`, which leaves every parameter on a stub
  unbound and skips the stub check, so that the extended sub-lifecycle drops `Issue` and
  `Note`'s rise. `RefReached` is violated on `cone_triggered_param_on_a_stub` at `Issue` and on
  `cone_rise_param_on_a_stub` at `Note`'s rise.
- **Cost.** One TLC process per checked cone, at most four at a time (`workers`), in the
  first test, and three more in the second; both tests run in the `engine-equivalence` and
  `shadow` jobs.
- **Cannot detect.**
  - The `R ⇒ C` direction, which would hide the S variables outside `obs`. A16's lift and
    replay certify that direction for each printed counterexample.
  - Fairness through the mapping. TLC (tlaplus 1.7.4, and the 1.8.0 CI runs) does not evaluate `ENABLED` of an
    instantiated action whose variable is substituted by an expression over the outer
    module's variables: a property such as `WF_<<RefR!vars>>(\E p \in Order_Ids :
    RefR!Pay(p))` stops with "the identifier `Ticket_exists` is either undefined or not an
    operator". So A15's `WF_vars(Next)` argument is not checked here.
  - A cone whose `C` TLC cannot explore. The check runs on the corpus only: not on the
    samples' reduced cones (the 33 `VERIFY_REDUCED_ONLY` cones among them), nor on the
    `scripts/reduction-diff.py` seeds, which run `verify` through the CLI, and the CLI prints no
    refinement module.
  - A shape no corpus case has, the limit of [the corpus](#the-corpus).

### Batch JVMs

Most of `engine_equivalence`'s TLC runs take milliseconds inside a JVM that takes far longer
to start. The flake's `tlc-batch` (`nix/tlc-batch/RdraTlcBatch.java`) keeps a JVM up and runs
one TLC job after another in it; `cli/src/tlc_batch.rs::Pool` lends its JVMs to the test threads: a thread takes an idle JVM, starts one, or waits for one. This
bears on the test harness only: `verify --with-tlc` does not use batch JVMs.

- **Isolation.** Each job loads TLC through a class loader of its own and runs in a thread of
  its own, and the driver removes TLC's MBeans and its RMI export afterwards. The JVM, its JIT
  code, and its `java.io.tmpdir` are shared, one job at a time.
- **Which runs.** A job routed to a batch JVM (`Route::Batch`): every cone of at most
  `BATCH_STATES` (5,000) states, every state-model run and the other runs through `run_tlc`,
  whose size is not known up front (fixtures among them), and a property cone's `Cone_P`,
  `Cone_P_Full` and `Cone_P_WF` runs. A larger cone and a property's whole-model run are
  processes from the start (`Route::Process`, `check_cone`).
- **Fallback.** A job with no answer runs again as a process: the driver did not start, the JVM
  ended under the job, the driver reported that the job threw or gave an answer the caller does
  not read (`Lost::Failed`), or the job took over 300 s (`BATCH_LIMIT`). After three lost jobs in a
  row every later job is a process. A JVM is replaced after 400 jobs, or when its jobs have
  left 8 threads behind (TLC 1.7.4 never shuts down the executor of a liveness
  counterexample).
- **Comparison (T11).** `RDRA_TLC_BATCH=both` runs each batch-routed job in a batch JVM and
  then as a process with the fingerprint and seed the first run drew (`-fp`, `-seed`), and
  fails on any difference in exit status, log, parsed run, invariant scan, or dumped graph
  (`assert_same_run`), apart from the JVM's own first line (`Picked up JAVA_TOOL_OPTIONS:`), timestamps, timings,
  process ids, temp paths, timer output, and the heap size. A job routed to a process from the start is never compared this way.
  `RDRA_TLC_BATCH=twice` compares two process runs the same way, and `RDRA_TLC_BATCH=0` runs
  every job as a process. The `#[ignore]`d `recorded_tlc_runs_are_the_same_in_a_batch_jvm`
  replays recorded `verify` runs the same way, by hand.
- **In CI.** On main the `engine-equivalence` job of `.github/workflows/ci.yml` runs `engine_equivalence` under
  `RDRA_TLC_BATCH=both` (scheduled or by hand, never on a pull request).
  `RDRA_REQUIRE_TLC_BATCH=1` (`cli/tests/engine_equivalence.rs::assert_batch_ran`) fails the test unless
  some job was answered in a batch JVM, or by an answer kept from one, and the pool stayed sound (`cli/src/tlc_batch.rs::Pool::sound`):
  every lost job was one past the time limit, and the pool switched to processes for no other
  reason.

Every TLC run `cli/tests/engine_equivalence.rs::run_tlc_on` starts, batched or a process, passes
`-lncheck final` (`LIVENESS_AT_THE_END`); that includes every cone, state-model and property
run of the comparisons. Every replay of `recorded_tlc_runs_are_the_same_in_a_batch_jvm` passes
it too.
So TLC checks liveness once, at the end of the search, rather than also at times its clock
sets; the constant's doc comment gives the reason, a warm JVM and a fresh process that found
a violation at different points. `verify --with-tlc` passes no `-lncheck`
(`cli/src/verify/tlc.rs`). The harness's TLC evidence on temporal properties (T3) and the
batch comparison (T11) are therefore under end-only liveness checking, which a user's
`--with-tlc` run does not use; that TLC's liveness verdict on a finished search does not
depend on when it checks is assumed (TLC), not tested. The safety runs of the graph
comparison (T5) and the state-model runs of
`cli/tests/engine_equivalence.rs::a_tlc_alone_finds_the_deadlocks_and_missing_witnesses_bfs_finds`
(T6) pass the flag as well. The safety runs' cfg (`emit/tla/mod.rs::cfg_without` in
`PrintMode::Safety`) lists invariants and, as `PROPERTY` lines, the `after` assertions, whose
form `[][…]_vars` TLC checks on each step rather than in its liveness check; the state-model
runs' cfg (`emit/tla/mod.rs::state_cfg`, in `PrintMode::Deadlocks` and `Witnesses`) lists invariants only.
That the flag leaves those runs unchanged is likewise assumed (TLC).

### Mutation run

`cargo mutants` (T15) runs by hand only (`.github/workflows/mutants.yml`, `workflow_dispatch`), in two
configurations; how to start one and read its summary is in
[engine-agreement.md, "Mutation run"](../engine-agreement.md#mutation-run). The kill rate is
the caught and timed-out mutants over the viable ones (all but `unviable`).

- **The liveness ladder** (`.cargo/mutants.toml`): mutants of `cli/src/property_cone.rs`,
  `cli/src/verify/native.rs`, `core/cone.rs` and `core/explore/liveness.rs`
  (`cargo mutants --list` counts them), killed by the whole `engine_corpus` test with `tlc` and `z3` off
  `PATH` (the workflow checks that they are gone). A mutant is caught only when a test of that binary fails, among them a stated
  verdict, a native check the corpus test makes without TLC (rule 3, a counterexample that fails
  its own check; rule 8, the reduced run against the run on unreduced cones), the capped-graph test, or
  the comparison of the reduced `_WF` decision with the unreduced one. The stated verdicts are the
  check that sees a wrong `ok` the native checker and TLC share through the cone ladder. The run
  measures how well the corpus catches faults in the cone ladder and the liveness search without
  TLC, not agreement with TLC.
- **The TLC side** (`-f config=tlc`, `.cargo/mutants-tlc.toml`): the mutants
  (`cargo mutants --config .cargo/mutants-tlc.toml --list` counts them) of the TLA+ printer
  (`emit/tla/{mod,module,names,pred}.rs`), the comparison (`cli/src/verify/compare.rs`), and
  the TLC readers (`cli/src/tlc_output.rs`, `cli/src/tlc_replay.rs`), killed with `tlc` and
  `z3` on `PATH` (`RDRA_REQUIRE_TLC=1`, `RDRA_REQUIRE_Z3=1`) by the corpus, the unit tests of
  the TLC output reader, the comparison and the TLC driver, and the `verify_cli` tests that
  run TLC beside the native checker, as the config's `additional_cargo_test_args` filters
  name them. `cli/src/verify/tlc.rs` itself is not mutated, and `rdra-ish-emit`'s own tests are left
  out: their snapshots fail on any change to the printed text, which says nothing about
  whether agreement catches it. This is the configuration that measures how well agreement
  catches a fault on the TLC side. No run of it has completed, so it has no kill rate.

#### Measurements (not claims)

The completed full runs, all of the liveness configuration (each row's mutant count is that
of its commit):

| Run | Commit | Date | Mutants | Caught | Timeout | Missed | Unviable | Kill rate |
|---|---|---|---|---|---|---|---|---|
| [45212589802](https://github.com/manji-0/rdra-ish-dsl/actions/runs/45212589802) | `b0f593ba` | 2026-11-23 | 251 | 137 | 2 | 70 | 42 | 139 of 209, 66.5% |
| [46034352562](https://github.com/manji-0/rdra-ish-dsl/actions/runs/46034352562) | `6f2d29a1` | 2026-11-27 | 298 | 147 | 4 | 89 | 58 | 151 of 240, 62.9% |

Mutation analysis in the sense of DeMillo, Lipton and Sayward (1978) reports the fraction of
non-equivalent mutants killed; the recorded rates count every viable mutant, equivalent ones
included, so they are lower bounds on that fraction.

### What each source can and cannot detect

[read] The table restates the subsections above.

| Source | Native fault | Printer fault | TLC fault | Common-mode fault | Bounds and inputs |
|---|---|---|---|---|---|
| Corpus headers | yes, on the trap | yes, on the trap | yes, on the trap | yes, on the trap | 140 corpus cases, TLC at each case's flags and at the `bfs=` counts |
| Corpus rules 1 to 3 | where TLC differs | where native differs | where native differs | no | as above |
| Sample graph comparison | states, edges with params, initial states, safety verdicts | same | same | no | 49 roots, 1 and 2 instances, cones under 300,000 states |
| Temporal cone comparison | liveness and ladder verdicts | same | same | no | 23 cases, 2 instances |
| `verify --with-tlc` in CI | verdicts | verdicts | verdicts | no | the 6 roots of `scripts/tlc-roots.txt` and flagged header lines, header bounds |
| Random models with TLC | verdicts | verdicts | verdicts | no | 45 fixed seeds, main only |
| Refinement of reduced cones | the reduced step and its tables, step by step | the reduced module's tables | where TLC on the two modules differs | the extended sub-lifecycle (and, on a nested cone, the inner reduction's class moves), on the corpus traps | 23 reduced corpus cones, header bounds, safety steps only |
| Mutation run, liveness | cone ladder and liveness only, through the `engine_corpus` tests | no | no | ladder only | corpus, by hand, rates in [Mutation run](#mutation-run) |
| Mutation run, TLC side | no | printer, comparison, TLC readers | no | no | corpus and CLI tests with TLC, by hand, no completed run |

## 4. Mechanised evidence

<!-- derived-from ../engine-agreement.md#kani-harnesses -->

**Kani (T13) [read].** There are 28 `#[kani::proof]` harnesses, all in `core`: two in
`core/expr.rs` (the comparison of D5), four in `core/types.rs` (the value encoding of the domains), five in `core/explore/store.rs`, three in `core/explore/segments.rs`,
four in `core/explore/packing.rs`, one in `core/explore/arena.rs`, four in `core/explore/table.rs`, one in `core/prove/encode.rs` (the z3 encoding of a choice), three in
`core/cone/reads.rs` (the cells a predicate reads), one in `core/reduce/fold.rs` (the bit of a node fold). Bounded model checking (CBMC, as Kani uses it) proves each
statement for every input up to its bound. For agreement, the two `core/expr.rs` harnesses
matter: they fix the native reading of null and ordering that `emit/tla/pred.rs::numeric` must
mirror. Nothing ties `emit/tla/pred.rs` to them except tests. No harness concerns the printer, the
decoder, the TLC readers, or the comparison of the engines' verdicts.

**Shadow twins (T14) [read].** A `shadow` build runs 71 twins (`crates/rdra-ish-core/src/shadow.rs::TWINS`). Among them are twins of the
step relation whose graph TLC's is compared with edge by edge: of the moves from a state (`EnableMask`, `EachEnabled`, `StepCache`, `Fork`, and
`Recycled`, a chunk's moves expanded into reused buffers), of the edge store (`Edges`, `StepEnds`, and `DenseBinding`, the id of an edge's
binding), and of the reduced step (`ClassMoves`, its class moves; `ReductionRuns`, its copies of the key, the inputs and the S part;
`FoldHolds`, a fold's input bit). Other twins hold other parts of what a native verdict rests on, such as the state store, the
partition a reduction's tables are read off (`Stable` and `DraftMoves` among them) and the symbolic engine.
A twin compares two native computations, in those named above a fast path with a slower one; none says
anything about TLC or the printer. Their value for agreement is reach: the `shadow` job runs
them on samples and corpus cases larger than the TLC comparison covers, below each twin's cap.

## 5. Process gates

<!-- derived-from ../engine-agreement.md#mutation-run -->

[read] for this section.

| Job (`.github/workflows/ci.yml`) | Runs on a pull request | Runs on main | Compares with TLC |
|---|---|---|---|
| `engine-equivalence`: `engine_equivalence` and `engine_corpus` with `RDRA_REQUIRE_TLC=1`, and `proof_equivalence` (z3 against BFS, no TLC) | when `changes` says `verify` | yes | yes |
| `formal-verify`: `scripts/verify-samples.sh --with-tlc --tlc-roots`, reduced against unreduced on random models | when `changes` says `verify`; random models without TLC | yes; random models with TLC on 45 seeds | yes |
| `shadow` | when `changes` says `verify` | yes | yes: the corpus on a `shadow` build with `RDRA_REQUIRE_TLC=1` |
| `engine-equivalence` on main: `engine_equivalence` with `RDRA_TLC_BATCH=both` | never | yes | yes: batch JVM against a TLC process |
| `kani` | when `changes` says `kani` (`scripts/kani-relevant.sh` matches a changed file) | yes | no |
| `.github/workflows/mutants.yml` | never | never; by hand | with `-f config=tlc` |

On main, `changes` says yes to every job on a run started by hand and on each scheduled run
(every 3 hours), except a scheduled run whose commit the last run on main that ended in success or failure
(scheduled or started by hand; a cancelled run does not count) checked,
which skips every job.

Every TLC run in CI is in the flake's devShell. `.github/workflows/ci.yml` sets `shell: nix develop --command
bash -eo pipefail {0}` as the default, and only three jobs override it with plain `bash`: the
`changes` job, the `kani` job (Kani is not in nixpkgs, so that job runs on the runner's
rustup outside the devShell, as its comment says) and the `lean` job; none of them runs TLC. Of the other
workflows, `.github/workflows/mutants.yml` takes TLC off `PATH` on purpose in its liveness configuration and
requires it in the TLC one, `.github/workflows/portability.yml` runs with no nix and no TLC (its comment), and
`.github/workflows/release.yml`, `.github/workflows/publish-pypi.yml` and `.github/workflows/verus.yml` do not mention TLC. The devShell's TLC is
`flake.nix`'s `tlcFor`: the nixpkgs `tlaplus` package overridden to the 1.8.0 pre-release
jar (build of 2026-11-19, rev `bc1b506`, by the flake's comment) on JDK 25. The CI evidence
is about that TLC; the notes also name 1.7.4, which nixpkgs ships.

**CI reuses TLC's finished runs.** A run whose module, cfg, arguments and TLC are those of a run
kept from `main` is answered from it (`cli/tests/tlc_memo/mod.rs` for the engine-equivalence
test, `scripts/tlc-memo/tlc` for `verify --with-tlc`). An entry holds those inputs whole and is used only
when they are equal byte for byte, and only a run TLC finished is kept. The native checker always runs, so
a comparison is of its answer now with TLC's answer on the same module. What a reused run does not
give is a second draw of TLC's fingerprint function and search order. Once a day a run on
`main` starts with nothing kept.

**No job gates a merge** ([README, Known limitations](./README.md#known-limitations)). Main
runs on a 3-hour schedule, so a merge reaches the main-only steps (among them random models with TLC,
the comparison of batch JVMs with processes, the `slow-tests` job's tests, the slow list of `.config/nextest.toml`, which hold the tests marked main only in this document, and `kani` when no changed file selected it on the pull request) hours later or, if GitHub drops a scheduled run, later
still.

**The release gate's TLC items.** The release gate of
[native-temporal-verification.md, "Migration"](../design/native-temporal-verification.md#migration)
asks in item 2 for `verify --with-tlc` on every root of `samples.txt` with no disagreement.
CI's `--with-tlc` step (`formal-verify`) covers the six roots of `scripts/tlc-roots.txt` and
the flagged header lines; the other roots meet TLC through `engine_equivalence`, and a few formal-verification roots also
through the `verify --with-tlc` runs of `cli/tests/verify_cli.rs` and `cli/tests/verify_json_cli.rs`. Item 3
(`scripts/reduction-diff.py` with TLC on seeds `0:2000` at 2 and 3 instances) runs in no workflow, and
`.github/workflows/release.yml` runs `verify` only through its `cargo test --workspace --locked`, without TLC.

## Residual risk

<!-- derived-from #what-agreement-can-show -->
<!-- derived-from #status-of-t1 -->
<!-- derived-from ./claims.md#0-the-build -->
<!-- derived-from #what-each-source-can-and-cannot-detect -->

Classes of divergence between `T_β(M)` and what the engines decide that the current
evidence would not catch, most consequential first. Each item is an assessment drawn from
the sections it cites, and carries the tag of the statements it rests on.

1. **Common-mode faults outside the corpus traps [read].** A `T` from the builder that is not
   `T_β(M)` of D13 (a failure of claim I1), a wrong cone, a wrong ladder decision (the staging
   of a property cone's runs), a wrong quotient table, or a wrong name in `TlaNames`, which the
   printer and the decoder both use, moves both engines. Every print holds the printed
   quotient tables to the `Reduction` and checks that `TlaNames` is injective and total
   ([print-time checks](#terms)) [runtime], so what remains of those two is a wrong
   `Reduction` and a renaming that the printer and the decoder share. A value the build wrapped past a
   byte, or a cone whose over-approximation reports a state the event order forbids as the
   model's ([cones.md](./cones.md#safety-cones)), would be a fault of this kind. The 140 corpus cases with 375 `expect` lines, all hand-written, see these on the traps they name.

   For the builder, the reference interpreter (`crates/rdra-ish-core/src/semref/`) is a second check
   [test, runtime]. It reads a subset of the language from the `SemanticModel` without
   `TransitionSystem::build`, explores it by brute force on plain values (`i64` integers,
   Enum values by name, no packing, cone or reduction), and compares the initial
   states, reachable states, edges, rule names and violated rules with the native run of the
   whole model and of each target's exact cone; every build at the whole scope on the subset that reports no error carries it: one with at most 1,024 initial states is probed against it (the steps from the initial states and from up to 64 of their successors, while the moves compared stay under 4,096), and every trace an unreduced run of it prints is held to it ([I1](./claims.md#0-the-build)). Its subset of the language is the one claim
   [I1](./claims.md#0-the-build) lists. It runs on the corpus cases and formal-verification samples in the subset at
   three bounds, on 300 random models of the subset and 200 with keys and quantifiers in
   every pull request, beside sweeps of models with variation columns, copies, split use
   cases, `after` assertions and guards along paths, and 2,700 and 2,800 more on main. With z3 present (CI requires it) it also checks the rules z3 proves at `m`, with
   lemmas mined without a twin, against the reference at `m + 1` and `m + 3`: two fixed models
   per pull request and 200 random models on main.

   Its discrimination is tested: `core/tests/reference/plants.rs` plants builder faults
   (an initial value, a guard dropped within two steps or past them, a dropped delete guard, an
   owner started at its own index, a created child under the wrong parent, a step on a child of
   another parent, a count off by one, a quantifier over unlinked rows, and a rule negated, made
   true or renamed) and
   requires the probe or `certify` to report each.

   What it leaves to the `expect` lines: every construct outside the subset
   ([claims.md, I1](./claims.md#0-the-build) lists what `RefModel::read` refuses; among it
   N:M keys, several keys between two entities, triggers, a copy from a row the step does
   not write or name as its parent, `drives`, `@derived`, `now`, multi-entity rules, `.along`
   on a rule or a quantifier, property verdicts); and,
   since it
   compares whole-model runs and exact cones, the choice of the other cones, the ladder, the quotient tables and `TlaNames`.
   Of the cone choice, every run checks what Theorems A1 and A2 need: each cone is closed,
   holds its seed and is exact where its use needs it, and the restriction of a cone a verdict
   reads (`core/restrict.rs::TransitionSystem::restrict_to`) drops only what
   Definition 2 lists ([claims.md, A1](./claims.md#a-cones-of-influence-and-reductions)); the
   cones of the rounds of `core/targets.rs::recheck_on` before its exact one come from `cone`
   directly and meet the restriction check only; the
   miner's restriction of its cones (`core/prove/mine.rs::mine`, through `core/restrict.rs::TransitionSystem::restrict_to_mapped`) is
   not checked so, nor are the restrictions that make the havoc systems (`core/havoc.rs::havoc_part`) and the
   extended sub-lifecycle (`core/reduce/extended.rs::Extended::build`), which have checks of their
   own (`core/havoc.rs::TransitionSystem::havoc_faults`, `core/reduce/lemma6hyp.rs::TransitionSystem::lemma6_faults`), and the
   read and write sets that check shares with the choice remain common-mode.
   It shares the parser, `build_model`, the rule names, the transaction groups
`crates/rdra-ish-core/src/tx.rs::infer_usecase_transactions` infers, the key facts `analysis::fk` writes, D2's reading of which Int-typed
   columns are numbers, and the slots and Int range per entity with the builder, and its
   comparison reads a native state by its vars' names and `Domain`'s encoding. This item and the next are the main residual risks
   of all the theory documents.
2. **A wrong verdict on any input no test ran [read; runtime].** (T8) Every trace the native
   checker prints, safety or liveness, plain or reduced, replays through the step
   relation of the system it is about before it prints, and one that does not is a fault
   (`LiftFault`, `LassoFault`, `TraceFault`) that ends the run `tool_error` (D23). The reduced
   lift checks every lifted step against the cone's steps in every build
   (`core/reduce/lift.rs::lift` returns `ReplayError`). The lift's own look-ups fault too:
   `lift` returns `NoMove`, `NotInitial`, `Length` or `Rebuilt`, and
   `NoMove` for a class move with no S path behind it
   (`core/reduce/partition.rs::Succ::shortest_path` returns `None`).
   A lasso of a reduced cone is the exception: one whose lift fails (`core/reduce/lift.rs::lift_cycle`, `::lift_stop`), or whose lifted lasso does not replay through the cone's step relation, does not fail the property, or fails the fairness check (`core/explore/liveness.rs::ComponentRun::decide_liveness_reduced`), is spurious and is not printed, and the property is decided on the
   unreduced cone with no tool error in a release build (A16).
   `core/explore/properties.rs::ComponentRun::decide_property` checks in every build that its path
   breaks the property at its last state and, on a reduced system, reads an `always` again on
   the lifted last state (`PropertyVerdict::Fault`).

   What remains is narrower. The `expect`s and `panic!`s left on a lift's way (listed with
   [claims.md](./claims.md#c-the-native-verifier), row N16, with the reason each holds or the
   assumption it rests on: `core/reduce/lift.rs::lift_stop`, the searches before a
   lasso lift, callers' preconditions, the rebuilt extended sub-lifecycle that `lift` explores
   again, which holds if `core/reduce/extended.rs::Extended::rebuild` reproduces the reduction's build (a rebuild whose
   `Extended::digest` differs is `ReplayError::Rebuilt`, and nothing is lifted from it), and two reads of
   a lifted path that hold whatever path of the system's own states is lifted) would stop the
   command rather than print a fault. A wrong `ok` has run-time guards only where [README, residual risk 2](./README.md#residual-risks) lists them
   (the closure check, the liveness certificates, the symbolic set's certificate). TLC sees a
   wrong `ok` only where a test or a user runs `--with-tlc`.
3. **Bounds [read].** In CI, TLC runs at 3 or more instances only on the corpus (the three
   cases whose per-entity flags raise a count to 3 or more, and the `bfs=` runs of 42 cases, at 1 and 3 instances and, for
   `safety_at_most_bound` alone, at 4), on the three sample header lines that raise a count,
   `verify --instances Loan=4` of `samples/formal-verification/counting_rules.rdra` and
   `verify --instances PayRequest=6` and `verify --no-refines-skip --instances PayRequest=6`
   of `samples/formal-verification/refines_order_retry.rdra`, in
   `formal-verify` (verdicts only), and on the 3-instance seeds among the 45 main random
   seeds. It never runs on the 26 fallback cones at 2 instances in `engine_equivalence`, and
   `verify --with-tlc` runs 5 of them at 2 instances, verdicts only; the 13 of oidc-auth never
   meet TLC at 2 instances, and whether any of the other 8, entity cones, does is open ([the sample roots](#verify---with-tlc-on-the-sample-roots), T5).
   TLC never runs as a graph comparison on unreduced cones above 300,000
   states. A divergence that needs more rows than the tested bounds is invisible to every
   differential source.
4. **Predicate shapes no test reaches in a discriminating state [paper; read].** `emit/tla/pred.rs` and
   `core/expr.rs` are separate implementations of D5 with no shared harness. A difference on a shape
   (say an ordered comparison of a nullable Int against `now`, or a count inside a
   quantifier on the primed state) shows only if some tested model reaches a state where
   the two readings differ.
5. **Fairness per instance [read].** The graph comparison compares each edge with its params
   on unreduced sample cones, so a step attributed to the wrong binding shows there. A reduced
   cone's class moves compare by action alone, and which fair instance a step counts for is
   checked only through a liveness verdict, on 23 temporal cases and the `fair_*` corpus cases.
6. **The comparison code itself [read].** `cli/src/verify/compare.rs`, `cli/src/tlc_output.rs`, `cli/src/tlc_replay.rs` and
   `TlaNames` have no Kani harness and no shadow twin; of `TlaNames`, every print checks
   that the names are injective and total, and not the decoder's code. The TLC-side mutation run mutates them
   (`emit/tla/names.rs` for `TlaNames`), but it runs by hand and no run of it has completed. A
   disagreement in violated sets that goes unreported, or a per-run comparison of runs on two
   different systems, would be faults of this kind; `unreplayed` and the pairing by `RunOn`
   exclude both as read ([§2](#2-the-agreement-rules)), and only tests and the hand-run
   mutation run check that reading.
7. **Effect orders the builder may not exclude [paper; read].** Step 3 of T1 for multi-target
   transitions rests on a builder invariant, and the build rejects any action two of whose
   effects write one slot, a delete's reset of its row's columns included (`ConflictingEffects`,
   [semantics.md, D8](./semantics.md#d8); corpus case `safety_created_set_beside_transitions`,
   whose two effect readings differ). The check lives in the builder, not in the printer, so
   the printer's reading is right only for the actions the builder lets through. The build
   also rejects two params of one action that can bind one slot and write one variable there
   with values that can differ ([Effects](#per-construct-argument)); which params can bind
   one slot is read off the action's roles and guards, so a pair that the guards hold apart
   in a way the check does not see is refused, not let through.
8. **TLC [assumed: TLC].** TLC's fingerprint-based state store can, with small probability,
   merge two distinct states on a hash collision and so miss states (Yu, Manolios and Lamport
   1999 discuss TLC's design; TLC prints its own collision estimate, which
   `cli/src/tlc_output.rs` does not parse). A TLC fault that matches a native fault is not
   detectable.
9. **Checks with no TLC counterpart [read].** `can_reach` and the one-sided deadlock check.
   `core/tests/oracle.rs::can_reach_and_deadlocks_agree_with_a_naive_oracle` (main only)
   checks both against an exploration of its own, which shares the step relation and the
   evaluator; TLC checks neither.

## Threats to validity

[read] for the facts each item names; the items themselves are the author's assessment.

- **Internal.** The argument for T1 is a reading of the printer beside the native step
  relation. It is not mechanised, and it relies on invariants of the builder (that only
  pre-existing entities start off base, that an action with an addition carries the guard
  of its range, and the effect-order invariant, which the build enforces) that no assertion
  enforces in the printer. A misreading is possible; each step
  names the functions so it can be re-checked.
- **Construct.** "Agreement" in the tests is agreement of verdicts and of labelled graphs
  (with each edge's params, except a reduced cone's class moves), not equivalence of the
  modules. The decoder is the same code in the printing and in the comparison, so a
  consistent renaming is invisible (harmless) and a decoder that maps two TLC states to one
  native state would show as a count mismatch, which the comparison checks.
- **External.** The inputs are 45 sample roots, 140 corpus cases, 23 temporal cases, the 36
  `bfs_and_tlc_*` tests of `cli/tests/engine_equivalence.rs`, and 45 random models with TLC. The samples
  were written alongside the tools, so they exercise what the authors thought of. The random
  generator has a fixed shape (no counts, three to five entities).
- **Conclusion.** The counts are counted from the code at this commit. The measured numbers
  (the kill rates, and the 284 and 33 reducing seeds of a `.github/workflows/ci.yml` comment) are records of
  single runs that no test repeats.

## Related work

- Abadi and Lamport, "The existence of refinement mappings", Theoretical Computer Science, 1991.
- DeMillo, Lipton and Sayward, "Hints on test data selection", IEEE Computer, 1978.
- Lamport, *Specifying Systems*, 2002.
- McKeeman, "Differential testing for software", Digital Technical Journal, 1998.
- Pnueli, Siegel and Singerman, "Translation validation", TACAS, 1998.
- Yu, Manolios and Lamport, "Model checking TLA+ specifications", CHARME, 1999.
