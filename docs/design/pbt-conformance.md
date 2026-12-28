# Conformance by property-based testing: fast-check over the generated core

<!-- derived-from ../codegen.md#the-conformance-port-harness-and-traces -->
<!-- constrained-by ../codegen.md#what-a-conformance-run-shows -->
<!-- constrained-by ../codegen.md#what-is-not-checked -->
<!-- constrained-by ./algebraic-codegen.md#the-agent-contract -->

Status: design study and prototype. The prototype is `codegen --lang ts --conformance
<TRACES> -o <FILE> --pbt <FILE>`, experimental, and its Rust port, `--lang rust`, for
proptest with proptest-state-machine ([The Rust port](#the-rust-port)). A failing case is
attributed by `codegen <MODEL> --replay <CASE>`, also experimental, which the test prints
([Attributing a failure](#attributing-a-failure-service-or-core)). `check --code=run`
runs the TypeScript, Rust or Go test as a mode of the conformance run for a `[code.ts]`,
`[code.rust]` or `[code.go]` table that names a `pbt` file, and attributes a failing case itself ([In `check
--code=run`](#in-check---coderun)).
First measured against `904788d2` on main with fast-check 4.11.0 and Node 24.21. Since then
the model port also runs the actions it first left out: functions that take a list of related
rows, and the steps of a use case split into transactions ([Lists of related rows and run
marks](#lists-of-related-rows-and-run-marks)). The generator now creates rows in the model's
id order ([Ids in the model's order](#ids-in-the-models-order)) and takes cases further into
the lifecycle ([Reaching deep states](#reaching-deep-states)). The results below were
measured again after that change, against `dcd57918` with the same versions.

The Go port, `codegen --lang go ... --pbt <FILE>_test.go` with `pgregory.net/rapid` v1.3.0,
is experimental as well ([The Go port](#the-go-port)). It was measured against `123d12de`
with Go 1.26.

## Summary

**The traces check a service at one row created per entity, and on the larger samples
only up to a state cap. A model-based property test adds cases past that bound: two or
more rows of an entity, and longer call sequences. Each case is shrunk to a short
counterexample. The prototype finds four planted faults that `check --code=run` passes
(the traces and their mutant self-check), each in at most 9 generated cases. It keeps the
core free of dependencies and reuses the harness's comparison unchanged.**

The shape the prototype validates:

- **Model: a reference port generated from the core.** `ModelPort` implements the
  conformance port over an in-memory store. Its `prepare*` loads rows by id (`NotFound`
  when one is missing), checks a triggered use case's event, and calls the generated
  dispatcher or function. Its `commit*` applies `<Result>.writes(...)` in one step: every
  row must still be what its `expected` names, or nothing is written and the call is
  `NotEnabled`. The model's code is the core's own transition functions. Only the store
  around them is new generated code.
- **Comparison by the existing harness.** A generated case is written as a traces file.
  It holds the seed (`T`/`R`/`G`) and, for every step, the model's answer: `C` with the
  state reached, `X` with the refusal kind, or `I` for an interleaved commit the model
  refuses. The domain module's own `conform` runs the service along it. The rules for
  what counts as a difference are therefore the traces' rules, word for word. A shrunk
  counterexample is a traces file, which `conform` replays.
- **The exhaustive traces run first.** `pbt()` runs the traces file through `ModelPort`
  first, as a self-check of the oracle at the traces' bound. It then runs them through the
  service, and only then the generated cases. A fault the traces show stops the run
  before any case is generated.
- **Separate and opt-in.** `--pbt` writes a second file that imports the domain module
  and `fast-check`. The domain module is byte for byte the same with and without the flag.

The trust gap is real but narrow. Beyond the traces' bound, the oracle is the core plus
the generated store code (about 60 lines, an **estimate** from the prototype), not the
model. `codegen --replay` ([Attributing a
failure](#attributing-a-failure-service-or-core)) replays a counterexample through the
model's step relation at the number of rows it uses, one step check per call, and says
whether the service or the core is wrong.

## What exists today

<!-- constrained-by ../codegen.md#the-model-adapter -->
<!-- constrained-by ./conformance-stream.md#what-this-does-not-fix-clinic-ops -->

- `codegen --conformance` writes a traces file from a BFS at `check`'s bounds (one row
  created per entity, `Int 0..5`). The file holds every move of a printed use case, the
  refused calls of the states it reaches (up to 64 bindings a state, and none on existing
  rows once the BFS stops at its cap), and interleaved commits of moves that write the
  same row. The harness `conform` drives a fresh port per trace and compares the
  store, cut down to the tracked columns, after every call.
- [Since [conformance-patterns.md](./conformance-patterns.md) the traces cover the patterns of
  each use case and no sample reaches the cap; this item describes the traces before it.]
  The traces BFS stops at `--conformance-states` (65,536 by default). On clinic-ops, at the
  cap, it tries only 48 refused calls and never runs 22 use cases
  ([What is not checked](../codegen.md#what-is-not-checked)).
  [The stream study](./conformance-stream.md) shows that removing the cap does not make
  clinic-ops complete at 4 GiB.
- [#439](https://github.com/manji-0/rdra-ish-dsl/issues/439) defines the bounded claim
  (H1 to H5) and [#590](https://github.com/manji-0/rdra-ish-dsl/issues/590) proposes the
  stream. This design changes neither: it adds cases past their bound.
- `check --code=run` checks the traces themselves with mutant traces
  ([the self-check](./code-check.md#the-self-check-by-mutant-traces)). The self-check
  also catches some faults that need two rows. A service that runs a call on the first
  order whatever its id (`ignore-id`) passes the traces, but survives the absent-row
  mutant, which fails the run with `CodeMutantSurvived`.
- `codegen_equivalence.rs` holds the IR functions to the BFS on reached states.
  `codegen_differential.rs` runs the printed Rust and Go on every move. Neither looks past
  one row per entity.
- [The agent contract](./algebraic-codegen.md#the-agent-contract) planned item 5 as
  properties for fast-check, proptest or rapid. Item 5 landed as rule checks in the core
  and the harness instead, so that the output builds with no test library. This design
  keeps that: the property test is a separate file.

What a service can get wrong that the traces cannot show:

- **Anything that needs two rows of an entity.** Examples: a call that names a second
  order but runs on the first, an update keyed by the parent instead of the row, a
  uniqueness the model does not have, or two rows confused by a shared value.
- **Anything past the longest trace.** At one row per entity, a trace is at most as long
  as one lifecycle. A fault that shows only after the sixth commit is out of reach.
- **Anything past the cap.** This applies on large models.

## Design

### Commands and the model

A **step** is one of four kinds. The weights are 3, 10, 3 and 2 by default.

| Step | Generated as | What the model makes of it |
|---|---|---|
| `call` | an action and one value per argument, from the [value domains](#argument-values) | `C <state> <call>` if the model runs it, else `X <kind> <call>` |
| `enabled` | a natural number `n` | the `n mod k`-th of the `k` calls the model runs in the current state, among the actions the case has run least (enumerated; each prepared, and committed on a copy of the model); nothing if `k = 0` |
| `refused` | a natural number `n` | one of the calls the model refuses in the current state: `n` picks a kind of refusal, then an action refused so least in the case, then one of its calls |
| `interleave` | a natural number `n` | two calls the model runs in the current state, the second one that breaks what the first prepared ([Refused and interleaved calls](#refused-and-interleaved-calls)). Prepare the first, run the second, commit the first: `I` if the model refuses the late commit; the two calls one after the other if the accepted late commit amounts to that; else the second call alone. The first call's refusal (`X`) if the model refuses it even alone |

fast-check's generator cannot see the model state, so a `call` step is often refused. That
is useful in itself, because refusals are half of what the traces check. The `enabled` step
is how the design meets the brief "generate only calls the core says are enabled". It is
resolved against the model when the case runs, and it shrinks like any number. A pick is
tried on a copy of the model through prepare and commit, since a call whose prepare
passes can still fail its commit (a created id that exists). The fault that needs six
commits (`long-history`) shows what the step buys. With `call` and `interleave` steps
only, at up to 12 steps, no seed of 50 found it within 300 cases. With `enabled` steps
tried by prepare alone, 10 of 50 found it. With the full run on a copy, at up to 24 steps
of fast-check size `medium` (the first defaults), all 50 found it.

A case is `(start, steps)`: a start drawn from the traces file, which is a seed and the calls
a trace makes from it ([Reaching deep states](#reaching-deep-states)), and up to 64 steps
(fast-check size `medium`). `ModelPort` is seeded through `conform` itself, from a one-trace
traces text made of the seed's `R` lines. The harness's own parser therefore builds the
typed seed, and its seeding check (H3) runs on the model too.

fast-check's `Command` API (`fc.commands` and `asyncModelRun`) is not used. It would make
the comparison step by step in generated code, a second copy of what `conform` already
does. An array of plain steps gives the same shrinking: fast-check drops steps and
shrinks each step's values.

### Refused and interleaved calls

The first generator drew both calls of an `interleave` step, and every refused call, without
a look at the model's state. Measured on the samples at 200 cases:

- Almost no interleaved commit was refused, so past one row per entity the cases never asked
  whether a service checks that a row is still what it read.
- More than half of the refused calls named a row that does not exist. On clinic-ops, 10 of
  1,949 refusals were `Rejected`, the kind of a business condition.

Both steps now pick from the calls the model port was asked in the current state:

- `refused` picks the kind first, so that a condition that refuses few calls is tried as
  often as the states that refuse most. On clinic-ops, 200 cases then hold 257 `Rejected`.
- `interleave` takes a call the model runs, then looks among the calls that name one of its
  rows, itself included, for one after which the first call's commit is refused. The same
  call twice is a double submit. It tries at most 16. The samples then have 1 to 3
  refused late commits in a case (ec-site 191 in 200 cases, insurance-claim-ops 517).

`call` steps stay as they were, drawn without a look at the state, so a call that the two
lists leave out (a created id out of the model's order, a value past the first of a large
domain) is still made.

The answers are kept until a call runs or the day changes. A call with a loaded row that does
not exist is `NotFound` without a prepare.

### Whole rows at the end of a case

The traces compare the columns the model tracks. A service that stores a wrong value in
another column, such as a name, a number the caller gives, or a date no condition reads,
passes them, and passed the property too. In a generated case every value comes from a call
or from a row of the seed, so the model port knows them all. After `conform` passes a case,
the test compares every column of every row the service holds with the model port's. Two
spellings of one number or of one instant are the same value.

- The report says `at the end of the case, the rows differ from the model's in a column the
  traces do not compare`, then the rows that differ. The case replays to `service`. `conform`
  alone passes it, since the traces format has no place for the value.
- Free text takes a third value, `é'"😀`, beside `s0` and `s1`, so that a store that loses
  letters or quotes the text wrongly is found.
- The comparison is made once, at the end. A wrong value that a later call overwrites is not
  seen in that case.
- It is skipped where the service leaves a call of the case unimplemented.

### What a passing run says

The `ok` line ends with what the cases made the service do: the actions run, the refusals, the
refused late commits, and the actions no case ran (`never run: ...`), which a larger
`pbt_cases` may reach. The report of `pbt()` holds the same as `coverage`.

### Argument values

Each argument takes values from a small domain that is derived from the model. The traces
spell these values the same way.

- **Ids of rows the call loads:** the ids of `slots` rows of that entity (`k·100 + 1 ..`,
  the traces' banding) plus one id no row has. `slots` is 2 by default. A key that is a `Date`, a
  `DateTime` or a decimal with no room for the number has the value the traces make from it.
- **Ids of created rows, and event payload ids:** the `slots` ids.
- **Ids over several columns:** every combination of the values its columns take. A column that
  refers to a parent takes the parent's ids. A number, a text or a time the model does not track takes
  the `slots` numbers of the entity's own band, as the traces spell it. An `Enum`, a `Bool` and a
  tracked `Int` take their values. A row the call loads also takes one id no row has. An input that
  gives a column of a created row's key takes that column's values.
- **Enums and choices:** every value.
- **`Int`:** `0..=5`, `check`'s domain.
- **`Bool`:** both values.
- **Other scalars:** the two values the traces' generator uses (`s0`, `s1`;
  `2026-01-01` and `2026-01-02`), and `é'"😀` for a `String`
  ([Whole rows at the end of a case](#whole-rows-at-the-end-of-a-case)).
- **Nullable inputs:** the domain values, plus `~`.

Each entity has its own id band, so an id read for the wrong entity finds no row, as in
the traces. Because ids come from a few slots, each call is likely to name an existing
row, and `slots = 2` already reaches two rows of an entity. For the `enabled` step, an
action whose argument domains multiply to more than 256 combinations is enumerated over
its ids and choices only, with the other values at their first. When the step picks such a
call, the higher digits of its number choose the other values, and the call takes them if
the model runs it with them too. Without this, an input such as clinic-ops'
`appointmentReferral` stayed at its first value (`revisit`) in every `enabled` step, and
`ApplySelectedTreatmentFee`, which needs an `unreferred` appointment, almost never ran.

### Refusal kinds

The traces' rules apply. A refusal must have the model's kind, with one exception. When a
call loads several rows and one is missing, `NotFound` is written as `-` (any kind),
because a service may load the rows in another order. As in the traces, a `StoreFailed`
from the service is always a failure.

A call can break several preconditions at once, and its kind then depends on the order of
the checks. For a call that names an event or a run mark, the model port, the reference
services, the traces and `--replay` all use the order of the model's functions:

1. The rows the call loads: `NotFound`.
2. The core: the rows' states (`NotEnabled`), the argument checks, among them that the
   event names the rows the call loads (`InvalidArgument`), then the conditions
   (`Rejected`).
3. The run marks the call continues and the raise it names. The model's functions do not
   read them, so a call the core runs and the store holds no such mark or raise for has any
   kind (`-`), as the traces write it.

A call that names an event therefore has the core's kind when the core refuses it, and
generated cases write that kind. In `replay/event-first.rdra`, Archive runs on the raise of
EvTagged and its condition Big refuses an order of quantity 1. A call on such an order that
no raise names is `Rejected`, not `NotEnabled`, and a call whose event names another order
is `InvalidArgument`.

The same holds for a later step of a split use case. In `replay/mark-first.rdra`, the
second step of Ship moves a label from ready to used. A call of that step on a used label
that continues no run mark is `NotEnabled`, the label's kind, and a call on a label that does
not exist is `NotFound`.

### Ids are created at most once

At one row per entity, the model never creates a row whose id it deleted: a slot is
created once. `ModelPort` keeps the same rule. A delete leaves the id in a set, and a
later create of it is refused with any kind (`-`), as the traces write it. Without this, the model port failed ec-site's traces at
`AddToCart` after `RemoveCartItem` (`X - AddToCart 1 701 101 0`). The set is not part of
the snapshot. A seed at a reached state therefore forgets earlier deletes, and there the
model port is more permissive than the model (see [the trust gap](#the-trust-gap)). A case
that starts on a trace's calls runs them through the model port, which keeps the set.

A key over several columns is an exception. Such a key names a fact, and the fact may hold again
after its row is deleted: a student enrolls, withdraws, and enrolls again. The model holds the
second row in another slot, so its answers are those of a new row, and the model port keeps no
deleted id of such an entity. It refuses only a key that a row has, and two rows with one key in
one commit.

One case stays open. A run mark or a raise may name the deleted row when the key is used again.
In the model it belongs to the deleted row. A store that knows a row by its key takes it for the
new row's. Both are right, so a generated case leaves out a call that creates such a row, and
`--replay` puts one outside the model.

### Ids in the model's order

<!-- constrained-by #attributing-a-failure-service-or-core -->

The model creates a row in the lowest slot never used. A case may name any id for the row a
call creates, and `--replay` binds each id to the slot the model creates it in, so the order
of the ids alone does not matter. It matters when a row the seed holds refers to a row not
created yet. In clinic-ops, the initial state's AccountBalance, AuditEvent and
InsurancePolicy rows refer to PatientAccount 1801, and the model gives the first
PatientAccount it creates that id. The model port, like a service, let a case create 1802
first and left the references dangling, which no run of the model does. In 300 cases
sampled at fast-check seed 11, 133 did that, and `--replay` put them outside the model.

The generator therefore writes created ids in the model's order. Before a step runs, the
id of each row its call creates becomes the lowest id of the entity's slots that no row has
or had since the seed, when the call's id is also such an id. An id in use stays, so a call
that creates an existing or a deleted row is still made and refused. An argument is a
created row's id when a function of the action writes that input to the id column of a row
it outputs, the test `--replay` uses. The `enabled` step keeps only the calls already in
that order, since each other call is the same call with another id. Both calls of an
interleaving are put in order in the state the first call reads. The seed's references then
name the first row created, as in the model. The model port itself is unchanged: a service
may take ids in any order, and refusing that would report a failure the service does not
have.

### Lists of related rows and run marks

The first prototype left out two kinds of action (5 of 90 in clinic-ops). The model port
now runs both.

- **A function that takes a list of related rows** (`.has`, `.none`, counts). The port
  method does not take the list: the service loads it. The generator makes the list an
  input that holds every present row of the entity, and the function keeps the rows its
  keys link (`Every present <Entity> row` in the input's doc). The quantifier the condition
  checks ranges over the same rows in the model (`Rows::over` in the traces generator). The
  model port therefore passes every row of that entity in its store. A narrower load, such
  as only the children of the loaded row, would agree at one row per entity and differ at
  two. In clinic-ops these are `ApplySelectedTreatmentFee`, `BatchVerifyEligibility` and
  `SendFollowUpMessage`. In the commit fixture it is `Purge`, which a `Shipment` that names
  the order blocks.
- **A step of a use case split into transactions** (run marks: `CheckInPatient_1` and
  `CheckInPatient_2` in clinic-ops). The model port keeps the marks by use case, entity and
  row id, seeds them from the snapshot, and lists them in it. A later step refuses the call
  unless each mark it continues is at the step before. Any step whose result writes marks
  is also refused when the marks cannot take the write: for example, step 1 on a row that
  already holds a mark of the use case. Both checks come after the rows and the core, as in
  [Refusal kinds](#refusal-kinds), and both refusals have any kind (`-`), as the traces write
  a refused second step (`X - Ship_2 101 201` in the commit fixture): the functions run the
  call, and the model refuses it for the mark alone. When the functions also refuse it, the
  call has their kind. The commit checks the mark writes as it checks the rows' `expected`.
  Each names the step the row's mark must be at, or none. Otherwise nothing is written and the call is `NotEnabled`. An action that loads
  one row has its `NotFound` compared, whether or not it takes a mark.

An action is still left out, with a warning, if its list names a type that no entity of the
port stores or its mark type is not declared. No model that `codegen` prints has either.

### Reaching deep states

The first generator started every case at a seed of the traces, which are initial states,
and made up to 24 steps. On clinic-ops, 1,800 such cases ran 23 of the 90 actions. The five
actions the model port newly covered were called and refused, but `CheckInPatient_1` ran
once and the other four never ran. The traces at a cap of 4,096 states never run 44 actions.
Three changes take the cases further:

- **Cases start on a trace.** A case draws a trace of the traces file and a number up to
  the most calls a trace makes (`startArbitrary`). It starts at the trace's seed and makes
  that many of the trace's calls first, or all of them when the trace has fewer: the call
  of each `C` line, and the call an `I` line runs alone. The calls are the BFS's path to a
  state it reached, so the case starts at a reached state, with its history. The model port
  keeps its deleted ids and run marks, and `--replay` follows the case from an initial state
  without a BFS. Both numbers shrink to 0: the first trace, with none of its calls. The file
  is read once for where its traces and states are, and a start's lines are read when a
  case draws it.
- **The `enabled` step picks among the actions the case has run least**, the start's calls
  included. A case therefore moves on through the lifecycle instead of repeating the first
  action that is enabled.
- **Longer cases.** Up to 64 steps, and the `enabled` step weighed 8 against 4 for `call` and
  1 for `interleave`. The weights are now 10 against 3, 3 for `refused` and 2 for
  `interleave`.
- **The newest calls first, one action at a time.** Among the calls of the actions run least, the
  `enabled` step takes those that became enabled last: each call keeps the number of the
  `enabled` step that first found it enabled, for as long as it stays so. A case therefore
  follows the rows the last calls wrote further along their lifecycle, instead of running
  every action enabled from the start before it goes one step deeper. The step's number then
  picks an action of those, and its higher digits one of the action's calls, so an action
  with many combinations of values is not picked more often than one with few.

The `enabled` step prepares each candidate call in the model port itself, since a prepare
only reads, and commits on a copy only the calls it prepared. Each step makes the same
picks as before and is about 6 times faster on clinic-ops, which pays for the longer cases.
In a prototype at 64 steps and weight 8, the least-run pick alone took 300 cases from 41
actions run to 79, and the starts on a trace alone to 48.

On clinic-ops at a cap of 4,096 states, 6 fast-check seeds (11 to 16) of 300 cases each,
with the model port as the service. The middle column is the first three changes, the last
column all four:

| | Before (seeds, 24 steps) | Starts on a trace, least run, 64 steps | And the newest calls first |
|---|---|---|---|
| Actions run, of 90 | 23 | 87 | 90 (89 or 90 per seed) |
| `BatchVerifyEligibility` runs | 0 | 462 | 411 |
| `CheckInPatient_1` runs | 1 | 718 | 623 |
| `CheckInPatient_2` runs | 0 | 306 | 386 |
| `ApplySelectedTreatmentFee` runs | 0 | 46 (6 to 10 per seed) | 41 (4 to 8 per seed) |
| `SendFollowUpMessage` runs | 0 | 22 (0 to 8 per seed) | 68 (7 to 15 per seed) |
| `CounselMedication` runs | 0 | 0 | 82 (9 to 20 per seed) |
| `HandOverMedication` runs | 0 | 0 | 72 (8 to 17 per seed) |
| `NotifyCriticalResult` runs | 0 | 0 | 41 (5 to 12 per seed) |
| Cases `--replay` puts outside the model (seed 11) | 133 of 300 | 0 of 300 | 0 of 300 |
| 200 cases, `pbt()` (seeds 1 to 3) | 8.0 to 8.6 s | 4.9 to 5.2 s | 4.7 to 5.1 s |

All 1,800 cases of the middle column replay to `service`, and so do the 600 cases of seeds 11
and 12 of the last. Every action runs in at least one seed: `AnswerPharmacyInquiry` is the
one action seed 11 never runs.

**Why three actions never ran before the fourth change.** They are reachable, and not by a
guard the generator rarely meets. In the states the cases reached right after
`DispenseAndAudit` and `ReviewLabResult`, the model port prepares `CounselMedication` and
`NotifyCriticalResult`. The cases did not go that deep. The cases that ran
`CounselMedication` made 40 to 50 calls before it: register a patient, book and check in,
open an encounter, issue a prescription voucher, dispense and audit it. The least-run pick
spread a case's steps over every action enabled at a state, dozens on clinic-ops, so a case
ran out of its 64 steps before it got there. The fourth change makes these chains common. Of
the variants tried, taking the newest calls on every `enabled` step gave the most runs of all
three. Taking them on every other step only, or the calls new since the step before, ran
each 0 to 4 times per seed. The pick by action fixed `SettleAtKiosk`, which the newest-first pick
alone never ran. It is enabled with `SettleAtWindow` on the same bill, and one call of it
(its values past 256 combinations held at their first) stood against 12 of `SettleAtWindow`,
which runs first and disables it.

## What H1 to H5 become

<!-- constrained-by ../codegen.md#what-a-conformance-run-shows -->

A generated case is a traces file, so each hypothesis keeps its meaning per case. What a
passing property run claims is different:

- **H1, the service answers from the tracked columns and the call alone.** The run tests
  H1 directly. Every case reaches states with several rows, which the traces cannot reach.
  This is where the property adds the most.
- **H2, every reachable call is tried** (now: every pattern of a call). A property run cannot claim H2 at any bound. H2
  stays with the traces, which run first. The property adds a sample of the states past
  the traces' bound, not an enumeration of them.
- **H3, `seed` and `snapshot` reach the real store.** The run tests H3 on every case, and
  on the model port as well.
- **H4, one call one transaction, every write through the port.** Interleaved commits are
  generated at two rows per entity, and most of them are refused by the model
  ([Refused and interleaved calls](#refused-and-interleaved-calls)). The traces still carry
  H4 at one row.
- **H5, the rules read tracked columns only.** Unchanged. The run also compares the columns
  that are not tracked, at the end of each case.
- **New, H6p: the model port is the model past the traces' bound.** Beyond one row per
  entity, the oracle is the core's functions plus the generated store (load by id, the
  `expected` check, the deleted-id set). The traces check that store at their bound. The
  next section covers what lies past it.

A passing `check --code=run` with a `pbt` file prints the traces' coverage statement, as before, and
then one line for the property, with its seed, so that a failure can be reproduced:

```
  pbt: 200 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, 2094 refusals, 137 interleavings (seed 0): no difference from the model port
```

## The trust gap

<!-- constrained-by #refusal-kinds -->

The model port is checked by the traces at one row per entity. Past that bound it can
differ from the model in four ways.

1. **Rules over several rows** (uniqueness, counts, quantifiers over related rows). A
   quantifier in a use case's condition is core code, and the model port passes it every
   present row of the entity, which is what the model ranges over. The traces check that
   load at one row per entity, and only the generated cases check it at two. Other rules
   over several rows are obligations, not core code, so the core lets through a call the
   model refuses. The remaining risk is a uniqueness or `forbidden` rule over two rows. In that case the model refuses, the model
   port runs the call, and so does a service that also skips the rule. The property then
   misses the fault. It never reports a false failure for it.
2. **Bound artifacts.** The model's slots and the deleted-id rule are encoded as described
   above. A seed at a reached state loses its tombstones. A start on a trace's calls keeps
   them.
3. **The order of checks.** For a call that names an event or a run mark: the rows, the
   core, then the marks and the raise, as [Refusal kinds](#refusal-kinds) lists them. The
   model port, the reference services, the traces and `--replay` follow it. A service that
   checks in another order differs only in the refusal kind, and only for calls that break
   two preconditions at once. The traces give a call the core refuses without its raise or
   mark the core's kind, so they already fail a service that checks the raise or the mark
   first there. They leave out a call that names an event or a mark and a missing row,
   which generated cases write as `NotFound`: there only the property fails a service that
   checks the raise or the mark before it loads the row.
4. **A bug in the generator.** This risk is shared with every generated file.
   `codegen_pbt.rs` and the model port's own run of the traces guard against it.

Cases 1 and 2 can make the model port more permissive than the model, which hides faults.
Case 3 reports a difference in the refusal kind alone, for a service that checks in
another order.

### Attributing a failure: service or core

When the property fails, the shrunk counterexample is a traces file of about 1 to 8 calls
from a seed. Four options were considered:

| Option | Cost | Sound? |
|---|---|---|
| A. Trust the model port | none | no: open for cases 1 to 3 above |
| B. Regenerate the traces at `--instance-count k` (k = rows the case uses) and run the model port through them | one BFS at k; ec-site and the fixture are small, clinic-ops at k=2 is out of reach | yes, where the BFS completes |
| C. **Replay the counterexample through the model's step relation** (`rdra-ish codegen --replay <case.txt>`) | linear in the case's length: one `moves()` per step | yes, for `C`, `X` and `I` steps |
| D. Run the property with rdra-ish as the oracle over a socket | a server mode, plus a round trip per call | yes, but it is the stream design under another name |

**Built: C**, as `rdra-ish codegen <MODEL> --replay <CASE>` (`-` reads stdin), in
`crates/rdra-ish-emit/src/codegen/conformance/replay.rs`. `TransitionSystem::replay`
(`crates/rdra-ish-core/src/lifecycle/trace.rs`) checks that a sequence of states joined by
actions is a path of the model, with the same `moves()` the BFS uses. It cannot follow a
case by itself: it needs every full state, starts only at an initial state, and cannot say
that no move exists, which an `X` step needs. The command therefore steps through the case
with `moves_of` (the moves of one action from one state, beside `replay`) and hands the
path it took to `replay` at the end. For each trace of the case:

1. **Bounds.** The system is built per entity at as many rows as the case names: the
   seed's rows, plus one slot per other id of that entity's band that a call or a state
   names. An entity no use case creates keeps the seed's rows, since the model holds all its
   slots from the start. Arguments are read by their port type, so an `Int` value is never
   taken for an id of the first band. For a key over several columns, each time a row appears
   under the key in the case's states counts as one slot, since the key may be used again.
2. **The seed.** It is matched against the initial states at those bounds, by its abstract
   lines. A seed at a reached state is looked for in a BFS at the seed's own bounds (one row
   per entity for a `--pbt` case), capped at 65,536 states. The path the BFS found is then
   taken again at the case's bounds, where the extra rows stay absent. A seed the BFS does
   not reach is outside the model. That BFS is the only one, and it runs only for such a
   seed.
3. **Ids are not slots.** The model creates a row in the lowest slot never used, while a
   case may create its second id first. Each id is bound to the slot the model creates it
   in, and every state is compared through that binding. A slot that a seed row refers to
   (an owner) keeps the id the traces gave it. Generated cases create ids in the model's
   order ([Ids in the model's order](#ids-in-the-models-order)), so for them the binding
   is the traces' own numbering. It matters for a case written by hand. A key over several
   columns is bound by its text. The command reads the key of a created row from the call's
   arguments, the rows it loads and the literals its function writes. A move that creates a row
   under a key in use is not the call, since the store refuses it.
4. **One step check per call.** For `C`, the command takes the move of the action whose
   arguments are the call's and which reaches the case's state. The arguments are the
   ones the move determines: the rows, the created id, the arms, and the inputs that set a
   tracked column. An input the model does not track is not compared. For `X`, no such move
   may exist, and the refusal kind must be the one the functions give (`refusal_kind`, with
   the call's own arms). An event that names another row than the one the call loads is
   `InvalidArgument` unless the rows' states refuse the call first, as in the core. A named
   row that is missing is `NotFound`, also on a call that names a run mark or an event. When
   the functions give none, any kind fits. For `I`, the first call must have a move, the
   second must reach the case's state, and that state must break a row the first call
   writes (`Cx::breaks`).
5. **The verdict.** If the model agrees with every step of every trace, the verdict is
   `service`, exit 0: a service that fails the case is wrong. At the first step it disagrees
   with, the verdict is `core`, exit 1: the model port answered what the model does not, so
   the generated core or the store around it is wrong. The output names the line and what
   the model does instead. A case the model cannot hold is `outside`, exit 1. The reasons
   are these: an action the port lacks; more than 255 rows; a seed the model does not reach,
   or that the BFS does not reach within its cap; a move no single function makes; a
   refused call whose function has a condition on an input the model does not track (the
   core may refuse that value where the model moves on another); and a created row whose
   slot a seed row refers to (below). `core` and `outside` both exit 1, so a script tells
   them apart by the last line. A seed the BFS misses is `outside`, not accepted under H1
   as first proposed, since no state to follow from would exist.

The `--pbt` file prints the command when a generated case fails, as a heredoc that needs
no file: `rdra-ish codegen <MODEL> --replay - <<'RDRA_CASE'` and the case. `MODEL` is the
inputs as `codegen --pbt` was given them, relative to where it ran. The report carries the
same command as `replay`.

**What it found.** Sampled `--pbt` cases at the defaults, replayed with the model port as
the service:

| Model | Fast-check seeds | Cases | `service` | `core` | `outside` |
|---|---|---|---|---|---|
| conformance fixture | 11, 12 | 360 | 360 | 0 | 0 |
| ec-site | 11, 12 | 340 | 340 | 0 | 0 |
| commit fixture (run marks, Purge over related rows) | 11, 12 | 360 | 360 | 0 | 0 |
| `replay/reserved.rdra` (a seed row refers to a created row) | 11 | 60 | 60 | 0 | 0 |
| `replay/mark-first.rdra` (a later split step moves a row) | 11 | 30 | 30 | 0 | 0 |
| clinic-ops (`--conformance-states 4096`) | 11 to 16 | 1,800 | 1,800 | 0 | 0 |
| clinic-ops, the newest calls first ([Reaching deep states](#reaching-deep-states)) | 11, 12 | 600 | 600 | 0 | 0 |

Before the generator created ids in the model's order, 13 of the first 30 clinic-ops cases
were outside the model ([Ids in the model's order](#ids-in-the-models-order)). On the
reserved fixture, 7 of 40 cases were outside and 2 were `core` (the first bug below).

The deeper cases found two bugs, both fixed:

- **An interleaving whose first call the model refuses alone.** A create of an id in use
  passes the prepare and fails the commit. The generator wrote such a pair as `I`, which
  says the model runs the first call in that state. `--replay` said `core`. Such a step is
  now the first call's refusal (`X`).
- **The kind of a refusal of a call that names an event.** A call whose event the state
  holds no raise of, and whose rows break a condition or a link, was `NotEnabled` in the
  model port, which checked the raise first. `--replay` takes the functions' kind, as the
  traces do, and said `core`. The model port and the reference services now check the raise
  after the core, and `--replay` gives an event that names another row than the one loaded
  `InvalidArgument`, as the core does ([Refusal kinds](#refusal-kinds)).
  `replay/event-first.txt`, `replay/event-raise-first.txt` and `replay/event-other-row*.txt`
  hold `--replay` to that order. A later step of a split use case had the same fault for
  its run mark, on a model whose step also moves a row (`replay/mark-first.rdra`): the model
  port failed its own traces there. It now checks the mark after the core too, and
  `replay/mark-first.txt` and `replay/mark-checked-first.txt` hold `--replay` to that order.

- **Three more wrong verdicts.** Replaying sampled cases of every fixture and sample found
  cases that `--replay` put on the core although the core is right. The id of a created row
  that the call also writes to a row under it was read from the lower row (every
  `.many()` creation, `IssueCodeResponse` of oidc-auth). A run mark that names another
  row than the one loaded is `InvalidArgument` in the core, before the conditions, and was
  expected as `Rejected`. The first call of an interleaving with a date the model does not
  write there is now `outside`, as the same call alone is.

The tests are in `codegen_replay.rs` and `codegen_pbt.rs`. Hand-written cases on the
fixture cover each verdict and the line it names, and a fixture whose row exists from the
start and refers to a created row covers the created-row case, in a call and as the first
call of an interleaving. The traces `codegen --conformance` writes are the model's own
answers, so every trace of them must replay to `service`. That holds for the conformance,
commit (run marks), choice-column and nullable fixtures, `none_any_child`,
`quantifier_guard` and ec-site (in the test), and for personal-info and microblog-oidc
(1,165 traces). With fast-check, two faults run end to
end. The service fault `cancel-by-customer` replays to `service`. A core edited so that
Place gives the order with the second id another quantity, a bug the traces cannot see,
fails a generated case against a service built on the unedited core, and replays to
`core`. One `--replay` on clinic-ops takes about 10 s in a debug build and about 0.15 s in a
release build: `check`, the domain, and, for a seed at a reached state, the BFS.

## In `check --code=run`

<!-- constrained-by #attributing-a-failure-service-or-core -->

`check --code=run` runs the property after the traces, for each table that names a `pbt`
file, at `pbt_cases` cases (default 200) and seed `pbt_seed` (default 0) of the table;
`--pbt=N` and `--pbt-seed <SEED>` override both, and `--no-pbt` skips it. The traces stay
the first gate: the property runs only when the probe's run of the traces and the mutant
self-check passed.

- **The file.** `pbt = "<file>"` in `[code.ts]` names where `codegen --code` writes it. It is
  the test `codegen --pbt` writes, followed by a runner: the service made as the probe makes
  it (`new`, default `new service.<Type>()`), the traces read line by line from their file
  (or the file `RDRA_ISH_TRACES` names), and `pbt()` with the traces not run through the
  service again, since the probe's run did that. The file imports the domain module and the
  service by paths relative to itself, so it may sit anywhere fast-check resolves from. The
  command its failing case prints names the model relative to the root the run runs in, so
  its text does not depend on where `codegen --code` ran, and `fresh` compares it as every
  other generated file. The table needs `domain`, `traces` and `service`. A table with
  `adapter` is refused.
- **The Rust file.** `pbt = "<file>"` in `[code.rust]` names a test file of the service's
  crate, under its `tests/` as the probe is. It holds the domain module `module` names,
  re-exported as `domain`, the test `codegen --pbt` writes as a module beside it, and the test
  `rdra_pbt`: the service made by `new`, the traces read from the crate (or the file
  `RDRA_ISH_TRACES` names), and `pbt()` with the traces not run through the service again. The
  table needs `domain`, `traces` (inside the crate), `service`, `module` and `new`; the crate
  needs proptest and proptest-state-machine as dev-dependencies. `cargo test --color never
  --test <file> -- rdra_pbt --nocapture` runs it in the crate's root.
- **The run.** `node <file>` in the table's root, as the default `run` runs the probe, with
  `RDRA_PBT_RUNS` and `RDRA_PBT_SEED` set from the flags or the keys. A `run` command in the table does
  not change it. `build` does not type-check the file: `tsconfig.rdra.json` holds only the
  probe and the skeletons. A project tsconfig that includes it needs fast-check's types.
- **A failing case.** The runner prints the case and the shrunk counterexample's first
  difference. `check` replays the case through the model's step relation in the same
  process, with the code `codegen --replay` runs, and prints on stderr the case with the
  `rdra-ish codegen <INPUTS> --replay -` command that replays it from the directory `check`
  ran in. The finding names the verdict: `CodePbtService`, `CodePbtCore`, or
  `CodePbtOutside`. Its `model:` line is the replay's, and its `code:` line the difference.

The choices, with their reasons:

1. **On by default for a table that names a `pbt` file** (the owner's decision). Naming
   the file is the opt-in: a table writes `pbt` only when its project has the library, so
   `--code=run` runs what the table asks for, as it runs the self-check without a flag. A
   table without `pbt` runs its traces alone, with no note, so a project that has not
   adopted the property sees no change. The cost is the table's to choose: on the fixture
   the property adds well under a second, and on clinic-ops about 5 s at 200 cases.
   **The opt-out is `--no-pbt`**, not `--pbt=0`. A number of cases says how much to run,
   not whether: with `--pbt=0` as the off switch, `pbt_cases = 0` would be a second one in
   the table, and a script that computes N would turn the property off at 0 without saying
   so. `--pbt` and `pbt_cases` take 1 or more, and `--no-pbt` conflicts with `--pbt` and
   `--pbt-seed`. `--pbt` stays, to require a property test of every table: a table without
   one is then the error `CodePbtUnavailable`.
2. **Every verdict fails the run.** `service` is the service's fault. `core` means the model
   port answered what the model does not, so the run has no oracle to hold the service to.
   `outside` means the generator made a case the model cannot hold, so the case's answers
   were never the model's, and the run cannot say whether the service is wrong there.
   Both are bugs of rdra-ish, and the finding says so. A warning would let a wrong oracle
   pass a gate unnoticed, and no sampled case of any model in [Attributing a
   failure](#attributing-a-failure-service-or-core) is `core` or `outside`, so the run
   does not fail at random for rdra-ish's own reasons.
3. **200 cases by default**, the property's own default. On the fixture every planted
   fault is found within 10 cases ([Measurements](#measurements)). `pbt_cases` in the table
   sets another number (the owner's decision), so that a project's gate keeps its own count
   without a flag in every script; `--pbt=N` overrides it for one run. `pbt_seed` sets the
   seed the same way, `--pbt-seed` overrides it.
4. **Seed 0 by default**, as `--mutant-seed`. The same model, service and seed generate the
   same cases, so a run that passes passes again, the statement prints the same on every
   run, and a gate does not fail at random. `--pbt-seed` takes another seed, and the seed
   is printed on every run and in every finding.
5. **Without fast-check.** Node's `Cannot find package 'fast-check'` is the error
   `CodePbtLibraryMissing`, which says to install it. So is rustc's E0433 on `proptest` or
   `proptest_state_machine` for Rust, which says to add them as dev-dependencies. Either
   fails whether the table's `pbt` or `--pbt` asked for the test. A table names the file only when its project has the library, so a
   missing one is a broken setup, not a project that has not adopted the property. `codegen_pbt.rs` still skips its Node
   part without `RDRA_FAST_CHECK`, unless `RDRA_REQUIRE_FAST_CHECK=1`.
6. **What cannot run.** Under `--pbt`, a `[code.ts]` or `[code.rust]` table with no `pbt` is the error
   `CodePbtUnavailable`, and so is a `--pbt` that runs no property test at all. A model
   outside the prototype is the same error. A Go table, whose language has no property test in
   `check` yet, gets a note, and its traces run alone.
7. **No key is written for the project.** Nothing in rdra-ish writes rdra.toml: the
   tables, `pbt` among them, are written by hand or by an agent following the
   `rdra-ish-implement` skill. A new project gets the property by adding `pbt` once it has
   the library.

**The output, in every language.** The runner prints, on stdout, `rdra-ish pbt: ok <what it
ran> (seed <seed>)` when every case passes; `check` prints `<what it ran> (seed <seed>)` on
its statement line. For a failing case it prints `rdra-ish pbt: a generated case fails (seed
<seed>): <difference>`, with the difference's indented lines under it, then a line ending
`<<'RDRA_CASE'`, the case as a traces file, and a line `RDRA_CASE`, on either stream. It
reads the number of cases from `RDRA_PBT_RUNS` and the seed from `RDRA_PBT_SEED`. A port of
the property to another language that prints the same, as the Rust test of [The Rust
port](#the-rust-port) does, runs under the same code in `check`
(`PBT_REPORT`, `PBT_CASE_END`, `PBT_RUNS_ENV` and `PBT_SEED_ENV` in
`crates/rdra-ish-emit/src/codegen/conformance/mod.rs`), through `Backend::pbt_command`.


### In `check --code=run`, for Go

<!-- derived-from #in-check---coderun -->

A `[code.go]` table takes `pbt` as a `[code.ts]` table does, with the choices above.

- **The file.** A `_test.go` file in the directory of `probe`, in the probe's test package
  (`<svc>_test`). `codegen --code` writes the Go test of [The Go port](#the-go-port) bound
  to the service as the probe is: the domain package by the probe's import path, the
  service's package imported beside it, and `TestRdraPbt`, which runs `Pbt` on the probe's
  `new` with the traces skipped. It starts with `//go:build rdra_pbt`, so `--code=build`,
  `--code=run` and the self-check, which run `go test` on the same package, leave it out:
  a module without rapid, or a broken file, does not stop them.
- **The run.** `go test -count=1 -v -tags rdra_pbt -run ^TestRdraPbt$ <probe's package>` in
  the table's root, with `RDRA_PBT_RUNS` and `RDRA_PBT_SEED` (200 cases and seed 0 unless
  `pbt_cases`, `pbt_seed` or the flags say otherwise, as in the other languages). The test
  prints the lines of
  the protocol (`rdra-ish pbt: ok ...`, or the failing case in its heredoc), and `check`
  replays a failing case as for TypeScript. Seed 0, the default, is a fixed seed: rapid
  reads 0 as "pick one", so the test gives rapid another fixed value for it.
- **Setup failures.** A module that does not provide `pgregory.net/rapid`, or a Go older
  than 1.25 (rapid v1.3.0 needs `testing/synctest`), is `CodePbtLibraryMissing`, whose fix
  names `go get pgregory.net/rapid@v1.3.0`.

On the conformance fixture's reference service, each of the four faults the traces miss
(`go_service/pbt_faults_test.go`) passes `check --code=run --no-pbt` with its mutant self-check
(5 of 5 mutant traces fail at their changed row, as on the reference service), and fails
`check --code=run --pbt=100 --pbt-seed 7` with `CodePbtService`. They pass the self-check
because it holds the traces to the service, not the service to anything past the traces: a
mutant trace changes one row of a trace at one row created per entity, and each fault needs
two orders or more than five commits.

## Measurements

The planted faults run against the TypeScript reference service of the harness tests
(`tests/fixtures/codegen/ts_service/order_service.ts` around `conformance.rdra`). Its
eight `FAULT` values are the ones the harness tests use, `ignore-id` among them (a call
on an order runs on the first order). Four more are planted in a subclass,
`ts_service/pbt_faults.ts`, and `ts_service/pbt_measure.ts` is the script that made the
table:

- `cancel-by-customer`: Cancel writes every order of the customer.
- `one-order-per-customer`: Place refuses a second order of a customer.
- `idempotency-by-time`: a Pay whose time equals another order's payment time is taken as
  a retry, so it returns success and writes nothing.
- `long-history`: every commit after the fifth fails.

Two were added with the steps of [Refused and interleaved
calls](#refused-and-interleaved-calls) and the comparison of [whole
rows](#whole-rows-at-the-end-of-a-case):

- `ascii-note`: Place keeps the note without its non-ASCII letters. No trace compares the note.
- `lost-update`: Cancel overwrites an order that changed since it was read, except the first
  order.

Each fault ran over 50 fast-check seeds of up to 300 cases. The traces were skipped for
the property column, so that the property's own time to find a fault shows. The
`check --code=run` column is the whole run of a `[code.ts]` project around the service:
the traces, then the mutant self-check. The generator's id order, starts on a trace, the
least-run pick and the longer cases change the cases generated, so the table was measured
again after them. The numbers before them are in parentheses where they differ. Measured
once more after the newest-first pick, only `cancel-by-customer` moved, from 2 / 6 / 9 cases
to find to the 2 / 5 / 7 below.

| Fault | Traces | `check --code=run` | Found by the property | Cases to find (p50 / p90 / max) | Shrunk case, calls (p50 / max) |
|---|---|---|---|---|---|
| none | pass | pass | 0 / 50 | | |
| `skip-core` | fail, trace of 6 calls | fail | 50 / 50 | 1 / 1 / 2 (1 / 2 / 3) | 2 / 3 |
| `drop-row` | fail, 8 | fail | 50 / 50 | 1 / 2 / 4 (2 / 4 / 7) | 3 / 3 (3 / 4) |
| `accept-disabled` | fail, 10 | fail | 50 / 50 | 2 / 5 / 8 (3 / 9 / 16) | 4 / 5 (4 / 6) |
| `unconditional` | fail, 1 | fail | 50 / 50 | 2 / 5 / 10 (3 / 10 / 22) | 2 / 7 (2 / 6) |
| `missing-not-enabled` | fail, 1 | fail | 50 / 50 | 1 / 2 / 5 (1 / 3 / 4) | 1 / 1 |
| `store-fails` | fail, 1 | fail | 50 / 50 | 2 / 5 / 10 (3 / 12 / 22) | 2 / 6 (2 / 3) |
| `constant-observe` | fail, 3 | fail | 50 / 50 | 1 / 1 / 1 (1 / 2 / 3) | 1 / 1 |
| `ignore-id` | pass | fail (`CodeMutantSurvived`, absent-row mutant) | 50 / 50 | 1 / 2 / 3 (1 / 2 / 4) | 2 / 6 (2 / 5) |
| **`cancel-by-customer`** | **pass** | **pass** | 50 / 50 | 2 / 5 / 7 (3 / 7 / 8) | 7 / 8 (4 / 8) |
| **`one-order-per-customer`** | **pass** | **pass** | 50 / 50 | 1 / 2 / 3 (1 / 2 / 4) | 4 / 6 (2 / 4) |
| **`idempotency-by-time`** | **pass** | **pass** | 50 / 50 | 2 / 7 / 8 (5 / 13 / 18) | 5 / 7 (4 / 6) |
| **`long-history`** | **pass** | **pass** | 50 / 50 | 2 / 3 / 8 (3 / 9 / 20) | 6 / 7 |

The table was measured before the `refused` step and the comparison of whole rows. The faults the
traces pass, measured again with fast-check 4.11 on one machine, 50 seeds of up to 300 cases,
before and after them (cases to find: p50 / p90 / max). At the default cap of the traces and seed 1,
200 cases with the model port as the service take 1.1 s on ec-site (2.8 s before) and 7.4 s
on clinic-ops (27 s before), since the calls the model runs are asked for only after a change:

| Fault | Found before | Cases to find before | Found after | Cases to find after |
|---|---|---|---|---|
| `cancel-by-customer` | 50 / 50 | 2 / 6 / 18 | 50 / 50 | 2 / 5 / 17 |
| `one-order-per-customer` | 50 / 50 | 1 / 2 / 3 | 50 / 50 | 1 / 2 / 4 |
| `idempotency-by-time` | 50 / 50 | 2 / 7 / 8 | 50 / 50 | 3 / 7 / 10 |
| `long-history` | 50 / 50 | 2 / 3 / 8 | 50 / 50 | 1 / 3 / 7 |
| **`ascii-note`** | 0 / 50 | | 50 / 50 | 2 / 6 / 13 |
| **`lost-update`** | 13 / 50 | 157 / 237 / 280 | 50 / 50 | 15 / 39 / 48 |

The other seven faults are found in every seed within 6 cases, and the clean service passes all
50 seeds.

- The traces find every fault they can see at the first failing trace, in 0.1 ms. The
  property finds the same faults within 10 cases. **The traces stay the fast,
  deterministic first gate.**
- The four faults `check --code=run` passes are each found within 9 cases by every
  seed, and so is `ignore-id`, which only the self-check flags (as a weak trace, not as the
  fault itself). Their shrunk counterexamples are 2 to 8 calls long. The traces' failing
  traces are 1 to 10 calls long. Shrinking does not always reach the minimum:
  `cancel-by-customer` needs 3 calls (place two orders, cancel one), and the shrunk cases
  have a median of 7 and up to 8. A shrunk case often keeps the trace calls it starts
  with: without them, the least-run pick makes other calls, and the case passes.
- **Time.** On the in-memory reference service, 300 passing cases take 100 ms (about
  0.33 ms a case; 82 ms before the newest-first pick, 43 ms before the deeper cases), and
  the traces 1.6 ms. A case now runs about 6 calls and
  has about 11 refused. With a database at an assumed 100 µs per call, 300 cases would
  take about 0.5 s. Shrinking costs a few dozen extra cases.

The domain samples have no TypeScript service in the repository. On ec-site and
clinic-ops, the model port is the service under test, with one generic fault planted in a
subclass. This tests the generator's coverage of a domain model, not how well the
property finds bugs.

| Sample | Model port vs its traces | 200 cases, clean | `ignore-id` (the traces pass) | `unconditional` | `first-write` (stores only the first row) |
|---|---|---|---|---|---|
| ec-site (11 actions, BFS complete at 54 states) | passes 430 calls, 186 refusals | 0.54 to 0.56 s (0.39 to 0.45 s before) | found by 20 / 20 seeds, p50 8 cases, shrunk ≤ 5 calls | traces fail; property alone 20 / 20, p50 45 | traces fail; property alone 20 / 20, p50 1 |
| clinic-ops (`--conformance-states 4096`) | passes 56,120 calls | 4.9 to 5.2 s (8.0 to 8.6 s before) | 20 / 20, p50 6 cases, ≤ 5 calls | traces fail; property alone 10 / 10, p50 3 | traces fail; property alone 20 / 20, p50 1 |

The fault columns were measured with the first generator, and on clinic-ops with 5 of 90
actions left out. The clean times are `pbt()` with the model port as the service, the
traces skipped through it, at fast-check seeds 1 to 3, before and after the changes of
[Ids in the model's order](#ids-in-the-models-order) and
[Reaching deep states](#reaching-deep-states). They include the model port's own run of the
traces: 9 ms on ec-site, 0.4 s on clinic-ops.

How often the actions that the first prototype left out run, through the model port. The
traces run them first. In clinic-ops at a cap of 4,096 states, the traces run
`BatchVerifyEligibility` 342 times, `CheckInPatient_1` 277 times and `CheckInPatient_2`
11 times, and interleave the check-in steps 20 times. They never reach
`ApplySelectedTreatmentFee` or `SendFollowUpMessage`. Generated cases now run all five
([Reaching deep states](#reaching-deep-states)). In the commit fixture, whose model is
small, 300 cases run `Purge` 304 times, `Ship_1` 221 times and `Ship_2` 212 times (262, 97
and 75 before). Two shipments, or a mark on each of two orders, are common there.

Shape of the generated cases, from 300 samples at the defaults (fast-check seed 11; before
the changes in parentheses). The calls run include the trace calls a case starts with.

| Sample | Calls run per case | Refused per case | Most calls run in a case | Cases with two rows of an entity |
|---|---|---|---|---|
| fixture | 6.0 (3.9) | 10.8 (5.8) | 8 (8; every commit 2 rows allow) | 273 / 300 (234) |
| ec-site | 22.0 (5.4) | 10.3 (5.7) | 54 (21) | 230 / 300 (164) |
| clinic-ops | 22.1 (5.2) | 10.6 (5.9) | 54 (15) | 216 / 300 (174) |

**Cost on clinic-ops.** The model's run of the traces, 9.5 MB at a cap of 4,096 states,
takes about 0.4 s. The `enabled` step tries the calls of all 90 actions each time: it
prepares each in the model port and commits on a copy only the calls it prepared. Trying
each on a copy, as before, was about 6 times slower and most of the time of a run. With
cases about 4 times as long, 200 clean cases take 4.9 to 5.2 s, against 8.0 to 8.6 s
before. At the default cap, the traces file is 226 MB and `pbt()` holds it as lines:
0.7 GB for the generator, and more for Node. The starts keep only the line numbers of the
traces and states. The property should take the traces as a stream, as `conform` does.

### The Rust port

The Rust test (`--lang rust --pbt`, decision 5) is the TypeScript design printed in Rust: the
same model port over an in-memory store, the same actions and argument values (shared with
the TypeScript printer), the same order of checks, cases written as traces lines and run
by the domain module's `conform`, starts on a trace prefix, the least-run pick with the
newest calls first ([Reaching deep states](#reaching-deep-states)) and ids in the model's
order. `check --code=run` runs it for a `[code.rust]` table ([In `check
--code=run`](#in-check---coderun)). proptest-state-machine's `Sequential` strategy holds the steps and
shrinks them; the test does not use its `ReferenceStateMachine` trait, because the model's
state is the model port, which the case's traces are written from after shrinking. The
domain module is the same with and without the flag, and the test file is a module that
reads it as `super::<stem of -o>`, because the harness's abstraction and its helpers are
private to it and the test prints its own copies, as the TypeScript test does.

The same faults, planted in `tests/fixtures/codegen/pbt_faults.rs` around the Rust reference
service of `conformance_service.rs`, over 50 seeds of up to 300 cases with the traces
skipped (proptest 1.12.0, proptest-state-machine 0.9.0, release build, against the branch
of decision 5):

| Fault | Found by the property | Cases to find (p50 / p90 / max) | Shrunk case, calls (p50 / max) |
|---|---|---|---|
| none | 0 / 50 | | |
| `skip-core` | 50 / 50 | 1 / 1 / 2 | 2 / 3 |
| `drop-row` | 50 / 50 | 1 / 1 / 2 | 3 / 6 |
| `accept-disabled` | 50 / 50 | 1 / 2 / 3 | 4 / 8 |
| `unconditional` | 50 / 50 | 2 / 4 / 9 | 2 / 7 |
| `missing-not-enabled` | 50 / 50 | 1 / 1 / 3 | 1 / 4 |
| `store-fails` | 50 / 50 | 2 / 4 / 9 | 2 / 5 |
| `constant-observe` | 50 / 50 | 1 / 1 / 1 | 1 / 1 |
| `ignore-id` | 50 / 50 | 1 / 1 / 2 | 3 / 6 |
| **`cancel-by-customer`** | 50 / 50 | 1 / 3 / 4 | 7 / 8 |
| **`one-order-per-customer`** | 50 / 50 | 1 / 1 / 2 | 4 / 5 |
| **`idempotency-by-time`** | 50 / 50 | 2 / 4 / 11 | 5 / 8 |
| **`long-history`** | 50 / 50 | 1 / 2 / 3 | 6 / 7 |

The table was not measured again with the `refused` step and the comparison of whole rows.
`codegen_pbt_rust.rs` holds the test to finding `ascii-note` and `lost-update` too, at seed 7
within 100 cases.

The four faults pass Rust's `check --code=run --no-pbt` too, the traces and the mutant self-check (5 of
5 mutant traces failed), and `check --code=run` with `pbt` finds each and replays it to `service`.
The property finds them by every seed within 11 cases, and the shrunk cases are about as long
as fast-check's. With the newest calls first the numbers are the same, but
`cancel-by-customer` takes 2 / 3 / 4 cases where it took 1 / 3 / 4: the fixture has few
calls enabled at once, so the pick changes little. Shrinking takes more cases: a median of 44 to 191
per fault. 300 passing cases take about 90 ms on the reference service, with the model
port's run of the traces. Cases are drawn with 1 to 64 steps, uniform, where fast-check's
default leans short; a case has at least one step, because proptest-state-machine 0.9.0
panics (a subtraction overflow) on a sequence of length 0.

On clinic-ops at a cap of 4,096 states, with the model port as the service (release build):
all 90 actions run in each of seeds 11 to 16 of 300 sampled cases, CounselMedication,
HandOverMedication and NotifyCriticalResult among them, at 24.7 calls a case; 30 sampled cases
replay to `service`; 200 cases take 5.4 to 6.2 s (seeds 1 to 3, the model port's run of the
traces included), against 4.7 to 5.1 s for the TypeScript test.

### The Go port

<!-- derived-from #design -->

`codegen --lang go --conformance <TRACES> -o <FILE> --pbt <FILE>` writes the same test for
[`pgregory.net/rapid`](https://pkg.go.dev/pgregory.net/rapid) (decision 5). The design is
the TypeScript one, and the generated file follows it part for part:

- **Where it lives.** `FILE` is a `_test.go` file in any directory under the `go.mod` that
  names the domain package's import path, usually the service's. Its package is
  `<pkg>_test`, `<pkg>` being the package clause of another `.go` file there (or `--package`
  beside `-o`). It dot-imports the domain package, so the model port, the abstraction and
  the argument parsers the harness keeps unexported are printed again in the test, from the
  same printers, and name the domain's types unqualified. The domain package is the same
  bytes with and without `--pbt` and does not import rapid: rapid is a test dependency of
  the service module only.
- **The model port.** `ModelPort` embeds `UnimplementedConformancePort` and implements
  every `Prepare<UC>` and `Commit<UC>` over an in-memory store, with the check order of
  [Refusal kinds](#refusal-kinds): the rows (`NotFound`, `-` where an action loads more
  than one row), the core, then the raise and the run mark, which refuse with `-`. Run
  marks and lists of related rows are those of [Lists of related rows and run
  marks](#lists-of-related-rows-and-run-marks); an id created again is refused with `-`.
- **Cases.** A case starts on a trace prefix, then draws `call`, `enabled` and `interleave`
  steps, and now `refused` ones, through `t.Repeat`, with the weights of the TypeScript test. `enabled` takes, among the least-run actions'
  calls whose created ids are next in the model's order ([Ids in the model's
  order](#ids-in-the-models-order)), the calls enabled last, and draws an action before one
  of its calls, as the TypeScript test does since `check --code=run --pbt`. Each case is a
  traces file that `Conform` checks.
- **Running it.** `Pbt(t, newPort, traces, opts)` runs the model port's self-check and the
  traces through `Conform`, then `rapid.Check`. rapid shrinks a failing case itself; the
  test prints the shrunk case and its `rdra-ish codegen <MODEL> --replay - <<'RDRA_CASE'`
  command. `PbtRun` returns the same as a `PbtReport`, and `PbtCases` is the case generator
  alone. `RDRA_PBT_SEED` and `RDRA_PBT_RUNS` set the seed and the run count; rapid's fail
  files are not written. `Pbt` prints the lines of the `check --code=run --pbt` protocol
  (`rdra-ish pbt: ok <runs> cases (seed <seed>)`, or the failing case and its heredoc), but
  `check --code=run --pbt` runs it for a `[code.go]` table ([In `check --code=run`, for
  Go](#in-check---coderun-for-go)).

Differences from the TypeScript test:

- A case takes rapid's step count (30 on average) under the same cap of 64 steps. The run
  count defaults to 200, as in the other languages, not to rapid's own 100.
- A test that plants a bug "in the core" plants it in the model port's store. A Go service
  cannot take a core other than the package's, so the planted bug is the store's; `--replay`
  attributes it to `core` all the same, as it covers the generated core and the model
  port's store.

**Measured.** The same faults as in [Measurements](#measurements), in Go:
`tests/fixtures/codegen/go_service/service.go` around `conformance.rdra`, its `FAULT`
values, and the four of `go_service/pbt_faults_test.go`.
`go_service/pbt_measure_test.go` made the table: 50 rapid seeds of up to 300 cases, the
traces skipped for the property column, as for TypeScript. The traces column is the
first failing trace of `Conform`.

| Fault | Traces | Found by the property | Cases to find (p50 / p90 / max) | Shrunk case, calls (p50 / max) | Time per seed (p50) |
|---|---|---|---|---|---|
| none | pass | 0 / 50 | | | 80 ms (300 cases) |
| `skip-core` | fail, 6 | 50 / 50 | 1 / 2 / 3 | 2 / 2 | 23 ms |
| `drop-row` | fail, 8 | 50 / 50 | 1 / 3 / 5 | 3 / 3 | 53 ms |
| `accept-disabled` | fail, 10 | 50 / 50 | 2 / 4 / 6 | 4 / 4 | 152 ms |
| `unconditional` | fail, 1 | 50 / 50 | 2 / 4 / 8 | 2 / 2 | 58 ms |
| `missing-not-enabled` | fail, 1 | 50 / 50 | 1 / 2 / 2 | 1 / 1 | 4 ms |
| `store-fails` | fail, 1 | 50 / 50 | 2 / 5 / 8 | 2 / 2 | 80 ms |
| `constant-observe` | fail, 3 | 50 / 50 | 1 / 1 / 2 | 1 / 1 | 7 ms |
| `ignore-id` | pass | 50 / 50 | 1 / 2 / 2 | 2 / 5 | 11 ms |
| **`cancel-by-customer`** | **pass** | 50 / 50 | 2 / 6 / 12 | 7 / 8 | 633 ms |
| **`one-order-per-customer`** | **pass** | 50 / 50 | 1 / 2 / 3 | 4 / 5 | 174 ms |
| **`idempotency-by-time`** | **pass** | 50 / 50 | 2 / 5 / 9 | 6 / 6 | 386 ms |
| **`long-history`** | **pass** | 50 / 50 | 1 / 4 / 5 | 6 / 8 | 401 ms |

Measured again with the `refused` step and the comparison of whole rows, `ascii-note` is found by
50 of 50 seeds in 2 / 5 / 6 cases and `lost-update` by 50 of 50 in 17 / 35 / 68. The other faults
stay within 6 cases.

The traces pass the four bold faults, as in TypeScript, and the property finds each in
every seed, within 12 cases. With the least-run pick alone, before the newest-first pick,
the numbers were within one or two cases of these. The time of a failing seed is mostly rapid's shrinking (about
1,000 to 9,000 shrink steps): finding takes a few milliseconds. Every shrunk counterexample
of the four replays through `Conform` and gets `verdict: service` from `--replay`.

Sampled cases are runs of the model: 30 cases each of `conformance.rdra`, `commit.rdra`,
`replay/reserved.rdra`, `replay/event-first.rdra`, `replay/mark-first.rdra` and
`offsets.rdra`, 40 of ec-site and 100 of clinic-ops (`--conformance-states 4096`, 9,181
traces) all get `verdict: service`, as do 200 more of clinic-ops with the newest-first pick.
Those 200 cases run 88 of its 90 actions (100 cases with the least-run pick alone ran 64),
CounselMedication in 19 of them, HandOverMedication in 16 and NotifyCriticalResult in 12; a
case runs 13 calls at the median and 42 at most. The model port passes its traces and 100
cases at seed 7 on each; on clinic-ops that run takes 2.7 s.

## Coverage trade-offs

- **Completeness against reach.** The traces prove H2 at one row and none past it. The
  property samples past it and proves nothing about any bound. Neither replaces the other.
  The order is: the traces first, the property second.
- **Seeds.** Cases start at the traces' seeds, which are model-reachable states with one
  row per entity, and make a prefix of a trace's calls first. A second row appears only when
  a case creates it. Entities that no use
  case creates, such as Customer, keep one row. A seed widened to `slots` rows of such
  entities, read from the initial state at `instances = slots`, would also reach "two
  customers". It needs the Rust side to print that seed.
- **Slots.** Two slots reach every two-row fault here. Three slots make each call less
  likely to hit an existing row. `slots` is an option.
- **Interleavings.** Random pairs rarely touch the same row: 0.03 refused interleavings per
  case with the first generator. The pair is now drawn from the calls the model runs
  ([Refused and interleaved calls](#refused-and-interleaved-calls)).
- **Determinism.** A run prints its seed, and `RDRA_PBT_SEED` reproduces it. A CI gate
  should pin the seed and the run count, as `codegen_pbt.rs` does (seed 7, 100 cases), or
  report a new seed on each run for exploration only. `check --code=run` pins both by
  default (seed 0, 200 cases, or the table's `pbt_seed` and `pbt_cases`); `--pbt-seed`
  explores another seed.

## Alternatives considered

- **fast-check `examples` holding the traces.** This would run each trace as a property
  case, so every trace would also be shrunk and counted against `numRuns`. Running
  `conform` over the file is the same check, needs no translation, and keeps the traces'
  report.
- **Properties per rule** (the original plan of item 5: one property per `forbidden` or
  `invariant`, run against the core). The rule checks already guard the core, and
  `codegen_equivalence.rs` holds them to the model. A property per rule says nothing about
  the service. The design tests the service against the core instead.
- **Comparing in the property** (fast-check `Command.run` compares model and service).
  This duplicates `conform`, and two comparators drift apart. Rejected.
- **Exporting the harness's private helpers from the domain module under `--pbt`.** This
  would change the domain file under the flag. The test reaches only exported names
  (`conform`, the companions' `parse`, `fromRow`, `writes`), and re-prints the
  abstraction, which uses no private name.
- **rdra-ish as the oracle** (option D above). It is sound, but the model is then out of
  process, as in [the stream](./conformance-stream.md). A design that already has the
  stream can add random walks to it as a generation strategy, without fast-check.

## The toolchain in CI

`codegen_pbt.rs` runs the flag checks and the "domain module unchanged" check always. The
Node part (tsc `--strict` on the test file, the model port, the reference service, one
fault the traces miss, one they catch, and the ec-site model port) runs only when
`RDRA_FAST_CHECK` names a `node_modules` holding fast-check. Otherwise it prints
`skipped:`, and `RDRA_REQUIRE_FAST_CHECK=1` turns the skip into a failure.

The flake fetches the npm tarballs of fast-check 4.11.0, the oldest version the file takes,
and 5.0.1, each with pure-rand 8.4.2 (its only dependency, which has none), with `fetchurl`
and a hash. It unpacks each into a `node_modules` in the store, and the dev shell exports them
as `RDRA_FAST_CHECK` and `RDRA_FAST_CHECK_5`. The fault test runs on both. CI's test
steps set `RDRA_REQUIRE_FAST_CHECK=1`. Nothing is vendored in the repository, and no
`npm install` runs.

`codegen_pbt_rust.rs` does the same for Rust. Its flag checks always run; its cargo part
(a crate per model, built with `--offline --locked` and `-D warnings`) runs when
`RDRA_PROPTEST` names a directory of vendored crates, and `RDRA_REQUIRE_PROPTEST=1`, which
CI's test steps set, turns the skip into a failure. `nix/proptest/Cargo.lock` pins proptest
1.12.0 and proptest-state-machine 0.9.0 with every dependency and its checksum; the flake's
`importCargoLock` fetches them into the store, and the dev shell exports the directory.
That is 51 crates, 9.7 MB of `.crate` files and 63 MB unpacked, because
proptest-state-machine turns on proptest's `fork` and `timeout`, which bring tempfile,
rustix and windows-sys. The repository holds only the lock. The test crates share one target
directory, so proptest compiles once a run (about 3 s on 4 cores).

`codegen_pbt_go.rs` runs its flag checks and the "domain package unchanged" check always.
Its Go part (gofmt, `go vet` and a build of the test file, the model port and the reference
services, one fault the traces miss, one they catch, a bug in the model port's store, and
the model ports of the replay fixtures, `offsets.rdra` and ec-site) runs only when
`RDRA_RAPID` names a Go module proxy directory holding rapid. Otherwise it prints
`skipped:`, and `RDRA_REQUIRE_RAPID=1`, which CI's test steps set, turns the skip into a
failure. The flake fetches rapid's module zip from proxy.golang.org with `fetchurl` and a
hash, and writes it with its `.mod`, `.info` and `list` into a proxy directory in the store,
which the dev shell exports as `RDRA_RAPID`. The test reads it with
`GOPROXY=file://$RDRA_RAPID` and `GOSUMDB=off`, and its `go.sum` pins the zip and the
`.mod`. rapid has no dependencies; v1.3.0 needs Go 1.25 or later (`testing/synctest`). The
tests that build Go are on the slow list, as the other Go build tests are: a pull request
that touches codegen runs them.

## Decisions for the owner

1. **Keep the prototype, and on which terms.** The options are to merge it behind
   `--pbt` as experimental, as in this PR, or to keep only the design. The numbers support
   keeping it. Four faults that `check --code=run` passes are each found in at most 20
   cases, in milliseconds.
2. **fast-check in CI.** The options are to add the two tarballs to the flake with
   `fetchurl` and set `RDRA_REQUIRE_FAST_CHECK=1`, or to leave the Node part skipped in CI.
3. **Attribution.** Built as `codegen --replay` (option C). It answers `service`, `core` or
   `outside` for a failing case, so the property may fail `check --code=run` with the
   culprit named. Generated cases create rows in the model's id order, so the clinic-ops
   cases it put outside the model are gone (1,800 of 1,800 sampled cases replay to
   `service`).
4. **Where it runs.** Decided and done: a mode of `check --code=run`, `--pbt[=N]` with
   `--pbt-seed`, run on the file `pbt` in `[code.ts]`, `[code.rust]` or `[code.go]` names ([In `check
   --code=run`](#in-check---coderun)). The file also runs by itself, as before. The owner
   decided the rest: on by default for a table that names `pbt`, with `--no-pbt` to skip
   it; every verdict fails the run; 200 cases and seed 0 by default, settable per table
   with `pbt_cases` and `pbt_seed`; no key for a custom runner.
5. **Next languages.** Rust is done ([The Rust port](#the-rust-port)): proptest and
   proptest-state-machine, a dev-dependency of the service, not of the core. The design is the same: a model port printed in the
   language, steps written as traces, and the existing `conform` / `Conform`. Open for the
   owner: the Rust test as a module reading `super::<stem of -o>` (the other option is
   to make the harness's abstraction public under a flag, which changes the domain module),
   and proptest-state-machine's dependency weight (it turns on proptest's `fork`; a
   hand-written shrinker over `proptest` alone would avoid it).

   Go is done as well ([The Go port](#the-go-port)). Open for the owner: the test file
   dot-imports the domain package, which keeps the model port's printers shared with the
   harness but puts the domain's names in the test package's scope (a service test that
   declares the same name fails to build; the generated names start with `pbt` or are the
   harness's own). The other option is a qualified import, which needs a second printer for
   every type the port names. Recommendation: keep the dot import while the port is
   experimental.
6. **The prototype's gaps.** Decided and done: the model port covers related-row lists
   and run marks (clinic-ops: 5 of 90 actions), as [Lists of related rows and run
   marks](#lists-of-related-rows-and-run-marks) describes, and generated cases reach them
   ([Reaching deep states](#reaching-deep-states)): 87 of clinic-ops' 90 actions run in
   1,800 cases, against 23 before.
7. **The order of checks for an event.** Decided and done: the model port and the reference
   services answer the functions' kind. They check the raise after the core, so every part
   checks in the model's order ([Refusal kinds](#refusal-kinds)). The traces stay exact, and
   the generated core does not change. The other option was to write `-` in the traces for
   any refusal of a call that names an event. It was not taken, because it loosens the
   traces where the model gives one kind. On `replay/event-first.rdra`, whose triggered use
   case has a condition, the model port now passes its traces and `pbt()` runs its cases.
   Generated cases write the kind of such a refusal again, not `X -`. The run mark of a
   later step of a split use case follows the same order: the model port and the reference
   services check it after the core, and `--replay` gives a missing row `NotFound` there.
   On `replay/mark-first.rdra`, whose later step moves a label, the model port passes its
   traces.
