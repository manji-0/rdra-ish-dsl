# Engine agreement

This page is for contributors who change an engine: the native checker, the cone ladder,
the reduction, the TLA+ printer and decoder, or the z3 encoding. It
states when the native checker, TLC (`verify --with-tlc`), and z3 (`verify --prove`) must
agree, and the tests that hold them to it: the adversarial corpus, the sample comparison,
the reduction sweep, the mutation run, and the Kani harnesses. What each engine decides is
in [formal-verification.md](./formal-verification.md).

This page describes main at `91524792`.

**Rule for contributors.** A change to an engine adds a corpus case or updates one. A new
case names the trap the change could fall into. An updated case says in its header why the
verdict moved.

## Agreement rules

<!-- constrained-by ./formal-verification.md#temporal-properties-on-a-cone -->
<!-- constrained-by ./formal-verification.md#proofs-for-any-number-of-rows -->
<!-- constrained-by ./formal-verification.md#state-models-with-tlc-alone -->

The corpus harness (`crates/rdra-ish-cli/tests/engine_corpus.rs`) checks these rules on every
case, whatever the case's header says.

**Native against TLC**, on `verify --with-tlc`:

1. Each check that both engines decide gets the same verdict. `not decided` from either
   engine is no disagreement. TLC has no run for `can_reach` (`AG EF`) or for a use case
   that never runs. The other checks that BFS decides alone get a TLC run of their own:
   - `stable`, `unchanged`, and `precedes` run on the unreduced cone (`Cone_<Property>`).
     When that cone frees slots or leaves a raised mark out (`property_cone::inexact`), a
     counterexample there goes to the whole-model run (`RdraSpec_<Property>`) in both
     engines. The final verdicts must agree.
   - The state models of each entity cone that BFS explored to the end, up to 100,000
     states, run on the `StateModel_<E>` specs
     ([State models with TLC alone](./formal-verification.md#state-models-with-tlc-alone)).
     TLC must name the same states without a witness as BFS. A deadlock TLC reports must be
     one BFS reports, as an error or, at the instance bound, as a warning. A deadlock TLC does
     not report has no TLC verdict, since a cycle in the column's cone hides it; the corpus
     states it as `tlc=none`. TLC's count of distinct states must be BFS's, on a reduced cone
     too, wherever TLC counts them: in the deadlocks run, or, on a module with no `Deadlock_`
     check, in a witnesses run of up to 1,000 states.
2. The rule holds per run as well as for the final verdict. Each property line names its runs
   (`Cone_P`, `Cone_P_Full`, `Cone_P_WF`, `RdraSpec_P`), and the two engines must agree on
   each run both decided on the same system: the same graph, reduced or not, under the same
   fairness. Two runs can disagree in ways that cancel. The native `WF_vars(Next)` run on a
   reduced cone, noted `WF_vars(Next) on the reduced cone (native only)`, has no TLC run on
   its system, and meets TLC's `Cone_P_WF` only in the final verdict. A native `Cone_` line
   whose checks the header gives a TLC verdict needs TLC's line for the same module; a
   native `RdraSpec_` line may stand alone, since TLC's cone may decide what the native cone
   left to the whole model.
3. The run prints no `error[EngineDisagreement]`, no `error[LassoFault]` and no
   `error[TlaPrintFault]`. A native counterexample replays through the step relation, fails
   its formula, and passes its fairness check before it prints.

**Native against z3**, on `verify --prove` and BFS at 1, 2, and 3 instances:

4. If z3 proves a state rule, BFS finds no violation of it at any tested bound.
5. If BFS finds a violation, z3 does not prove the rule. A rule BFS violates at the run's
   bounds is not tried: the run prints `refuted:` for it, and the case records `z3=refuted`
   with `native=counterexample`, and only with it.
6. A z3 counterexample to induction (CTI) is no disagreement by itself: the induction may be
   too weak, and the CTI's state need not be reachable. The case records `z3=unproved`.

**The native checker against itself**, in process:

7. A graph a state cap stopped partway never gives `ok`, and a counterexample on it is one on
   the full graph. `a_capped_graph_decides_nothing_the_full_graph_contradicts` explores the
   whole model of every case under every state cap below 64 and at each twelfth of its size,
   and decides each
   `always`, `eventually`, and `leads_to` under both fairness readings. Under `--prove`, an
   invariant cone that BFS cannot finish prints `ok` when z3 proves every rule in it; that
   `ok` is z3's, held to rule 4.

**The native checker without the reduction**, on `verify` under `RDRA_ISH_NO_REDUCE=1`:

8. With every cone kept unreduced (`RDRA_ISH_NO_REDUCE`, a test hook), the native checker gives
   the verdict of the reduced run on every check that run decides, not `not decided`, at 2
   instances and at every bound the case runs BFS at. The unreduced run drops the case's
   `--max-states`, which may fit only the reduced cone. It prints no fault and no
   panic.

**The native checker past the run's bounds**, on `verify --prove`:

9. A rule z3 leaves unproved and BFS passes is checked again at more instances
   ([Escalation past the bound](./formal-verification.md#proofs-for-any-number-of-rows)). Each
   verdict the `escalated:` line decides at `n` instances is the `bfs=` entry for `n`, and the
   run prints the escalation's error, whose trace says `at <n> instances`, exactly when the
   line has a counterexample. That error is not the native verdict at the run's bounds.

**Each engine against the header.** Every case states its expected verdict per engine, so the
corpus also catches a drift all engines share. The cone ladder decides both the native and the
TLC verdict, and the model builder feeds every engine, so one mistake in either moves every
engine at once ([What the corpus catches](#what-the-corpus-catches)). An Int `@default`
outside the range, or an Enum or Bool `@default` outside its values, would be read the same
wrong way by every engine; the build rejects both, and `z3_int_default_out_of_range` and
`z3_enum_bool_default_outside_values` hold that.

### Int columns and `now`

<!-- constrained-by ./formal-verification.md#known-verification-gaps -->

BFS and TLC range Int, Money, Decimal, Date, and DateTime columns over `0..=int_max` (default
5). `now` starts at 0, and `Tick` runs while `now < int_max`, so the clock stops at the top.

z3 has no top. `now` starts at 0 and `Tick` always runs. A write of any value takes any
non-negative number. Both encodings read the same `Init`, so every state BFS reaches is a
state of the z3 encoding, and a z3 proof covers every bound.

The other direction may differ. A rule that fails only past the top (`expires_at < now` with
`expires_at` at 5) passes BFS at `0..5` and stays unproved in z3. `z3_int_and_now_boundary`
and `z3_now_past_the_top` pin both sides.

## The corpus

<!-- derived-from ./formal-verification.md#sample-expectations -->

Each case is one `.rdra` file under `crates/rdra-ish-cli/tests/engine_corpus/`. The file name
starts with the trap's family: `fair_`, `presence_`, `cone_`, `safety_`, `sym_`, `cap_`,
`width_`, or `z3_`. The harness reads every `*.rdra` file in the directory. `CASES` in the same directory
lists every case's file stem, and `every_corpus_header_is_well_formed` fails when the two
differ, so a deleted or renamed case does not go unnoticed.

### Header grammar

The header is the run of `//` lines at the top of the file. A line that starts with `trap`,
`flags`, `tlc`, `rejects`, `expect`, or `known` and does not parse fails the suite. Other `//` lines are
free text that explains the trap.

```
// trap: <what the case checks, in one line>            exactly once
// flags: <verify flags>                                 optional
// tlc: skip, <why>                                      optional; the case never runs TLC
// rejects: <text>                                       optional, repeatable
// expect <Check>: native=<V> tlc=<V> [z3=<Z>] [bfs=<V>,<V>,<V>[,<V>]]
// known <Check>: <engine>=<observed> <issue URL>
```

- `<V>` is `ok`, `counterexample`, `not_decided`, or `none`. `none` means the engine prints no
  verdict for the check: for `tlc`, a form TLC does not check or a deadlock TLC does not
  report; for `native`, a check that should not exist, such as a rule a build error stops, or a
  deadlock BFS reports only as a warning.
- `<Z>` is `proved`, `unproved`, `out_of_scope`, or `refuted`. Every state rule `--prove` reports needs a
  `z3=`, and `z3=proved` also needs `bfs=`.
- `bfs=` lists the native verdicts at 1, 2, and 3 instances per entity, and at 4 with a fourth
  entry. The second entry equals `native=`. The harness runs 1 and 3 instances only for a case
  with a `bfs=`, and 4 only for a four-entry one, with TLC beside BFS at each: rules 1 to 3
  hold there too, so TLC's verdict at that bound equals the `bfs=` entry wherever both
  engines decide.
- `<Check>` is the name the run prints: `error[<Check>]`, a `Cone_` line's bracket list, a
  `property <Check> (BFS on its cone)` line, a `proved:` line, or a `Deadlock_*` or `Witness_*`
  finding. Every check the run names needs an `expect` line, and every `expect` line needs a
  check in the run, unless its native verdict is `none` or a `known` line covers it.
- `rejects` says the model fails to load with an `error:` line that contains `<text>`. No
  engine runs on it, so every `expect` line says `native=none tlc=none`.
- `flags` go to every `verify` run of the case. They must not name `--with-tlc` or `--prove`,
  which the harness adds.

### Known disagreements

A wrong verdict that is not fixed yet stays visible and keeps the suite green. The `expect`
line states the right verdict, and a `known` line names the engine, the verdict it gives today,
and the issue:

```
// expect Forbidden_Item_0: native=none tlc=none
// known Forbidden_Item_0: native=counterexample https://github.com/manji-0/rdra-ish-dsl/issues/<n>
```

The harness prints each as a `known` line. A case fails when the engine gives a third verdict,
or the stated one, so the `known` line goes away in the fix's own change. A `known` line also
covers an `EngineDisagreement` or `LassoFault` line that names its check. No case has a `known`
line today.

### Running it

```sh
nix develop -c cargo test --release -p rdra-ish-cli --test engine_corpus -- --nocapture
```

The test prints one line per case: `ok`, `FAIL` with each reason, or `known`. Without `tlc` or
`z3` on `PATH` it skips that engine's verdicts and says so; `RDRA_REQUIRE_TLC=1` and
`RDRA_REQUIRE_Z3=1` make a missing engine a failure, as CI sets them.
`RDRA_CORPUS_CASE=<text>` runs only the cases whose name contains `<text>`. The main test,
`bfs_and_tlc_and_z3_agree_on_the_adversarial_corpus`, runs up to four cases at a time; its
prefix keeps it out of CI's debug `test` step, so it runs in release only, in the
`engine-equivalence` and `shadow` jobs. The header check runs in the debug step and in those
jobs. The capped-graph test is on the slow list of `.config/nextest.toml`, so the debug step
runs it on main only; the two release jobs run the whole binary through `cargo test`, which
reads no nextest filter, so they run it on every pull request that can change a verdict
(`changes`' `verify` output) and on main.

### Adding a case

1. Write the smallest model that falls into the trap. Put `// trap:` first, then a few lines
   that say what a wrong engine would answer and why the right answer differs.
2. Reason out each check's verdict by hand, and write the `expect` lines from that reasoning,
   not from a run.
3. Run the suite. A `FAIL` that says a check has no `expect` line lists what the run names.
   Add each one.
4. If an engine disagrees with your reasoning, find out who is wrong. If the engine is wrong
   and the fix is not part of your change, open an issue with the model and every engine's
   verdict, and add a `known` line that links it.
5. Check that the case discriminates: break the engine the way the trap describes, confirm the
   case fails, and revert.
6. Add the file stem to `CASES`, in sorted order (a convention: the check compares the two as
   sets).

## Cases by trap

The corpus has 142 cases with 379 `expect` lines. Each row gives the case, its trap, its `flags`, and every `expect` line of its header. A verdict
stands for both the native checker and TLC unless it names TLC apart. `cex` is
`counterexample` and `nd` is `not_decided`; `BFS a/b/c[/d]` is the `bfs=` list.

| Case | Trap | Flags | Expected |
|---|---|---|---|
| `cap_states_partway` | The state cap stops a run partway, which must leave a check not decided, never ok | `--max-states 5` | `PaidShipsUnfair` nd, TLC cex; `NoShip` cex |
| `cap_temporal_budget_zero` | `--temporal-budget 0` stops the whole-model run before it decides | `--temporal-budget 0` | `PaidShipsUnfair` nd; `PaidShips` ok |
| `classes_choice_lumped` | Value classes decide a safety cone the state cap stopped, with the cone's verdict | `--max-states 50` | `Forbidden_Request_0` ok, z3 proved, BFS ok/ok/ok |
| `classes_copied_column` | Value classes on a column a copy reads, which a rule on literals alone would lump | `--max-states 6 --instance-count 1` | `Forbidden_Reply_0` nd, TLC cex, z3 unproved |
| `classes_each_step` | a step on every matching row (`.each()`) beside a sub-lifecycle the run reduces keeps its place in the classes |  | `MultiForbidden_Task_0` cex, z3 refuted; `AfterAssert_Start_0`, `Runs` ok; `Deadlock_Task_status_kept`, `RunsUnfair` cex |
| `classes_entity_cone` | Value classes on an entity cone, whose state-model findings must stay the whole cone's |  | `Deadlock_Request_status_open`, `Witness_Request_status_held`, `Witness_Request_status_lost` cex |
| `classes_fair_edit` | Value classes under weak fairness: a step within one class is a step in the cone and a stutter in the cut one |  | `OpenEnds` cex |
| `classes_guarded_choice` | Value classes on a column with a guarded choice, whose dropped value is the only one admitted | `--max-states 2 --instance-count 1` | `Forbidden_Request_0` nd, TLC cex, z3 unproved |
| `classes_reduced_cone` | Value classes on a cone the reduction folds, rewritten and reduced again under the caps of a run that stops once every check fails | `--instances Gate=1` | `Forbidden_Job_0` ok, z3 proved, BFS ok/ok/ok |
| `classes_total_reads_values` | Value classes on a column a total adds up, which a literal atom alone would lump | `--max-states 3 --instance-count 1` | `Quantifier_Seat_0` nd, TLC cex, z3 unproved |
| `classes_two_columns_differ` | Value classes on a column a rule compares with another column | `--max-states 10 --instance-count 1` | `Forbidden_Request_0` nd, TLC cex, z3 unproved |
| `cone_always_frees_slots` | `always` on a cone that frees slots |  | `NeverD` ok |
| `cone_always_long_way_round` | An `always` whose first counterexample on its cone is not one of the whole model, which breaks it by a longer way |  | `NeverD` cex |
| `cone_copy_from_parent` | A fair use case copies its parent's column into the cone |  | `IssueEventually`, `IssueEventuallyPlain` ok |
| `cone_entity_mark_left_out` | An entity cone that leaves a raised mark out, and its state-model findings |  | `Deadlock_Order_status_placed`, `Deadlock_Payment_status_unpaid`, `Witness_Order_status_shipped`, `Witness_Payment_status_paid`, `Witness_Notice_status_received`, `Witness_Notice_status_read` cex |
| `cone_fold_key_dropped` | A fold whose key, the acting row on an entity no var of the sub-lifecycle names, the extended sub-lifecycle drops, so the action stays unfolded |  | `Forbidden_Order_0` cex, z3 refuted |
| `cone_handler_mark_left_out` | A handler whose raised mark the cone leaves out |  | `ShipsUnfair`, `ShipsFair`, `Deadlock_Order_status_paid` cex |
| `cone_independent_loop` | An independent loop outside the cone keeps the whole model's `WF_vars(Next)` met |  | `PaidShipsUnfair` cex; `PaidShips` ok |
| `cone_outside_monotone` | A var outside the cone that is monotone only because nothing deletes it |  | `PaidShipsStamp`, `PaidShipsNotes` ok |
| `cone_receipt_frees_slots` | The receipt model: a cone that frees slots passes with `WF_vars(Next)`, and the whole model fails |  | `PendingPays` cex |
| `cone_reduced_class_loops` | A reduced class that loops inside itself looks like a stop |  | `JobStarts`, `JobStartsUnfair`, `JobWaits` cex |
| `cone_reduced_inner_class_loops` | The loop is inside a class of a nested reduction, invisible to the outer one | `--instance-count 1` | `JobStarts` cex |
| `cone_reduced_loop_fair_enabled` | A reduced class loops, but the fair step is enabled there, so it is no place to stop | `--instance-count 1` | `JobStarts` ok |
| `cone_reduced_loop_unreached` | A reduced class can loop, but not from the states the cone reaches it in | `--instance-count 1` | `SeenFinishes` ok; `Deadlock_Gate_phase_pa`, `Deadlock_Job_status_waiting` cex |
| `cone_reduced_no_loop_capped` | A reduced sub-lifecycle with no loop, and an unreduced cone past the cap | `--max-states 300` | `JobStarts` ok |
| `cone_rise_names_a_dropped_new_row` | A rise whose guard names, by index alone, a created row the extended sub-lifecycle drops, which goes with that guard |  | `Forbidden_Order_0` cex, z3 refuted; `Deadlock_Order_status_paid` cex |
| `cone_rise_param_on_a_stub` | A rise with a `Parent` param on an entity the reduction stubs, which must bind there for the T step to have its rise |  | `Forbidden_Order_0` cex, z3 refuted; `Deadlock_Order_status_paid` cex, TLC none |
| `cone_roles_read_apart` | A condition of a step that writes two rows by their role reads the state of one of them, which moves on its own |  | `Forbidden_Transfer_0`, `MultiForbidden_Transfer_1` cex, z3 refuted; `MultiForbidden_Transfer_0` ok, z3 proved, BFS ok/ok/ok |
| `cone_triggered_param_on_a_stub` | A folded handler with a `Triggered` param beside its key, on an entity the reduction stubs, which must bind there for the reduced cone to find the violation the cone has |  | `Forbidden_Order_0` cex, z3 refuted; `Deadlock_Order_status_paid` cex |
| `constants_in_order` | Two columns past one constant, in order: the run holds two different numbers on each side of it |  |
| `constants_of_another_column` | A column with more constants than a value has room for, and one nothing joins to it: the second keeps the numbers beside its own |  |
| `constants_past_the_range` | A rule, a guard and a `@default` past the range: the column holds each constant and the numbers beside it, and a copied column the constants of its source |  | `Forbidden_Order_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Order_1`, `Forbidden_Order_2`, `Forbidden_Order_3` cex, z3 refuted, BFS cex/cex/cex |
| `constants_total_limit` | A total passes a number past the Int range only where a column it adds up does | `--instance-count 1` | `Quantifier_Order_0` cex, z3 refuted; `Quantifier_Order_1` ok, z3 unproved |
| `constants_worked_out` | A sum of two written numbers and a count to a constant: the run holds what the steps make of the numbers written |  |
| `fair_counted_exposes_lost_run` | The latch hides a missing raise that counting exposes |  | `OrderComplete`, `Deadlock_Order_delivered_partial`, `Witness_Order_delivered_complete` cex; `ParcelComplete` ok; `EventOverflow_Order_EvDispatched_Deliver` ok, z3 proved, BFS ok/ok/ok |
| `fair_creating_use_case` | A fair use case that creates (a `New` parameter) and runs out of slots |  | `PendingPays` cex; `BillPays` ok |
| `fair_each_rows` | a call of `.each()` is one fair action whatever rows it changes |  | `Cancelled` ok; `CancelledUnfair` cex |
| `fair_enabled_by_leaving_step` | A fair instance whose only step leaves the goal-false region is still enabled |  | `PaidShips` ok |
| `fair_enabled_disabled_forever` | An action enabled and disabled forever, alternately, is not forced by weak fairness |  | `PaidShips` cex |
| `fair_same_edge_two_bindings` | One edge explained by a fair action and a non-fair one counts for the fair one |  | `LoopsForever` cex |
| `fair_selfloop_not_enabling` | A self-loop is neither a step nor enabling |  | `PaidShips` cex |
| `fair_split_use_case` | A split use case is fair per step, the later step keyed by the earlier row (`Earlier`) |  | `Ends` ok; `EndsUnfairSplit` cex; `Unique_Settlement_Claim` ok, z3 proved, BFS ok/ok/ok |
| `fair_stop_vs_wf_next` | A stop that `Fair_P` allows and `WF_vars(Next)` rules out |  | `PaidShips` ok; `ShippedReopens` cex |
| `fair_triggered_handler` | A fair handler keyed by the row its event was raised for (`Triggered`) |  | `PostedFair` ok; `PostedUnfair` cex; `Deadlock_Ledger_state_open` none |
| `presence_along_key_moves` | `.along` with a key that moves after the trigger |  | `CapturedPaid`, `Deadlock_Order_status_open` cex |
| `presence_created_later` | A row created later triggers from the state that creates it, not before |  | `EventuallyDone` ok |
| `presence_deleted_row_owes_goal` | A row deleted after its trigger still owes its goal, read on its base values |  | `PendingPays` cex |
| `presence_first_absent_asymmetry` | Creation takes the lowest absent slot, so the slots are not symmetric |  | `RushFinishes`, `Deadlock_Order_status_open` cex |
| `presence_goal_on_base_values` | A goal holds on the base values of a deleted row |  | `HeldReleased` ok |
| `presence_goal_present_both_ok` | `.present()` changes nothing where no delete can come before the goal |  | `ReviewApproved`, `ReviewApprovedPresent`, `EventuallyApproved`, `EventuallyApprovedPresent` ok |
| `presence_goal_present_modifier` | `.present()` keeps a deleted row from meeting a goal its base values satisfy |  | `HeldReleased` ok; `HeldReleasedPresent` cex |
| `presence_no_slot_reuse` | A deleted slot is never reused, so creating and deleting cannot go on forever |  | `PaidShips` ok |
| `presence_per_entity_slots` | Per-entity slot counts give each entity its own slot set, in both directions | `--instance-count 1 --instances Loan=3 --instances Room=3` | `Unique_Loan_tag`, `Unique_Room_tag` cex, z3 refuted; `Unique_Member_tag`, `Unique_Booking_tag` ok, z3 unproved |
| `safety_at_least_guard` | An `at_least` guard and the rule it keeps, against a delete |  | `Quantifier_Claim_0` cex, z3 refuted, BFS ok/cex/cex; `Quantifier_Order_1` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Claim_status_open`, `Deadlock_Order_status_open` cex |
| `safety_at_most_bound` | A count bound the instance count hides: the rule needs four rows to fail |  | `Quantifier_Member_0` ok, z3 unproved, BFS ok/ok/ok/cex; `Quantifier_Shelf_1` ok, z3 proved, BFS ok/ok/ok/ok |
| `safety_can_reach_frees_slots` | `can_reach` on a cone that would free slots |  | `OrderCanPay` cex, TLC none; `BillCanPay` ok, TLC none |
| `safety_count_guard_order` | Two count guards that point opposite ways on one row |  | `Forbidden_Shelf_0` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Shelf_status_open` cex |
| `safety_count_per_entity` | A count over an entity with its own slot count, in both directions | `--instances Loan=4 --instances Shelf=3` | `Quantifier_Member_0`, `Quantifier_Shelf_1` cex, z3 refuted |
| `safety_counted_once_per_raise` | A counted handler runs once per raise, where the latch lets one raise drive two runs |  | `Forbidden_Box_0`, `EventOverflow_Box_EvShipped_Receive` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Crate_1` cex, z3 refuted; `BoxBothIn` ok |
| `safety_created_set_beside_transitions` | A guarded `sets` and `transitions` write one created row's lifecycle column in one use case, which the engines read differently; the build rejects it |  | `ConflictingEffects_Order_Place_status` cex, TLC none; `Forbidden_Order_0` none |
| `safety_delete_cascade` | `.on_delete(cascade)` keeps its one-row delete, with no guard and no `DanglingKey_*` |  | `Forbidden_OrderLine_0` cex, z3 refuted |
| `safety_delete_restrict` | A delete the key's children reject waits until no present child names the row |  | `DanglingKey_OrderLine_Order`, `DanglingKey_Payment_Order` ok, z3 proved, BFS ok/ok/ok |
| `safety_delete_set_null` | `.on_delete(set_null)` keeps its one-row delete, with no guard and no `DanglingKey_*` |  | `Forbidden_OrderLine_0` cex, z3 refuted |
| `safety_derived_arith` | a derived number is the true one: past the top of the Int range, below 0, and null; `net` is -1 beside a null one, which the TLA+ writes as -1 | `--int-range-max 2` | `Forbidden_Order_0`, `Forbidden_Quote_2` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Order_1`, `Forbidden_Order_3`, `Forbidden_Order_4` cex, z3 refuted |
| `safety_derived_dates` | a `@derived` date is the date it moves plus or less its marks, past the clock's top, before mark 0, and null with it; a copy keeps the date it had | `--int-range-max 3` | `Forbidden_Loan_0`, `Forbidden_Loan_4` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Loan_2` ok, z3 unproved, BFS ok/ok/ok; `Forbidden_Loan_1`, `Forbidden_Loan_3` cex, z3 refuted |
| `safety_derived_sets` | a `sets` writes the true value of a derived number: the step does not run where the Int range does not hold it, and taking a negative one away adds | `--int-range-max 2` | `Forbidden_Bill_0`, `Forbidden_Tank_4` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Bill_1` ok, z3 unproved, BFS ok/ok/ok; `Forbidden_Bill_2`, `Forbidden_Tank_3` cex, z3 refuted |
| `safety_each_rows` | `updates(UC, E).each(Parent)` changes every matching row in one call; a row that does not match stays, and one that fails a condition refuses the call |  | `MultiForbidden_Alloc_0`, `MultiForbidden_Item_2` ok, z3 proved, BFS ok/ok/ok; `MultiForbidden_Alloc_1`, `MultiForbidden_Item_3` cex, z3 refuted; `AfterAssert_Cancel_0` ok; `AfterAssert_Cancel_1`, `Deadlock_Alloc_status_held` cex |
| `safety_each_times` | a call of `.each()` leaves a time, or that there is a value, in each row it changes, and a row that does not match keeps its null |  | `Forbidden_Item_0`, `Forbidden_Item_1`, `Forbidden_Item_2` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_3`, `MultiForbidden_Item_0` cex, z3 refuted; `AfterAssert_Seal_0` ok |
| `safety_each_totals` | a call of `.each()` adds the amounts of all its rows to a row they share, once | `--int-range-max 3` | `Forbidden_Account_0` cex, z3 refuted, BFS ok/cex/cex; `Quantifier_Jar_0`, `Quantifier_Jar_1` ok, z3 unproved; `MultiForbidden_Line_0` ok, z3 proved, BFS ok/ok/ok |
| `safety_edge_free_cone` | A cone of checks alone keeps no edge list |  | `AfterAssert_Deliver_0`, `AfterAssert_Refund_1` ok; `Forbidden_Ticket_0` cex, z3 refuted; `Witness_Order_status_refunded` cex |
| `safety_event_overflow` | A raise past `k` is `EventOverflow`, and the raiser never waits for it |  | `EventOverflow_Inbox_EvNoted_Read` cex, z3 refuted; `EventOverflow_Outbox_EvQueued_Send` ok, z3 proved, BFS ok/ok/ok |
| `safety_moved_dates` | a date is the clock, or a column, moved by its marks; `.when` picks the length; `@default(now())` starts a row at the clock | `--int-range-max 3` | `Forbidden_Ticket_0`, `Forbidden_Ticket_1`, `Forbidden_Ticket_4` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Ticket_2`, `Forbidden_Ticket_3` cex, z3 refuted |
| `safety_column_sums` | `sets(UC, E.n == E.n - F.n)` reads the amount off another row, also one the step creates and one per line of a `.many()` call; the explorer reads the sum as cases at the run's range, z3 as one equation |  | `Forbidden_Product_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Product_1`, `Forbidden_Bin_2` cex, z3 refuted; `Forbidden_Bin_3` ok, z3 unproved |
| `safety_exactly_along` | Counts along a path, and `exactly` in a guard and a rule |  | `Quantifier_Member_0` ok, z3 proved, BFS ok/ok/ok; `Quantifier_Member_1`, `Quantifier_Member_2` ok, z3 unproved, BFS ok/ok/cex; `Deadlock_Member_status_pending` cex |
| `safety_given_value` | `given(E.col)` read on the state before the step | `--int-range-max 3` | `Forbidden_Lot_0` ok, z3 proved; `Forbidden_Lot_1`, `Forbidden_Lot_2` cex, z3 refuted |
| `safety_keys_compared` | Two keys to one parent compared, one optional and so numbered one higher, and an unlinked key that differs from every row |  | `Forbidden_Request_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Note_1`, `Forbidden_Note_2` cex, z3 refuted, BFS cex/cex/cex |
| `safety_literal_keys` | A number in a `@pk` is checked where every creating use case sets it to a literal; a `@unique` number nothing sets gives no rule |  | `Unique_Ledger_id` cex, z3 refuted, BFS ok/cex/cex; `Unique_SlipLine_slip_id_no`, `Forbidden_Ticket_0` ok, z3 proved, BFS ok/ok/ok |
| `safety_many_rows` | `creates(UC, E).many()` creates one row or more in one call; the step that adds a row is none the system owes |  | `MultiForbidden_Order_0` cex, z3 refuted; `MultiForbidden_Parcel_1` ok, z3 proved, BFS ok/ok/ok; `AfterAssert_Open_0` ok; `Signed`, `Deadlock_Letter_status_written` cex |
| `safety_many_totals` | a value of each `.many()` row is added to a column of the created parent; a limit and a copy of the total read the last one | `--int-range-max 4` | `Forbidden_Order_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Order_1` cex, z3 refuted, BFS ok/cex/cex; `MultiForbidden_Order_0`, `MultiForbidden_Invoice_1` ok, z3 proved, BFS ok/ok/ok |
| `safety_max_card_range` | A card's high end above 1 (`0..2:1`) adds `MaxCard_Copy_Shelf` |  | `MaxCard_Copy_Shelf` ok, z3 unproved, BFS ok/ok/cex |
| `safety_null_columns_cross` | A cross-entity comparison of two null columns |  | `MultiForbidden_Line_0` ok, z3 proved, BFS ok/ok/ok; `MultiForbidden_Line_1`, `MultiForbidden_Line_2` cex, z3 refuted |
| `safety_null_columns_eq` | `==` on two null columns never holds, and `!=` always does |  | `Forbidden_Item_0`, `Required_Item_0`, `Forbidden_Item_2`, `Required_Item_1` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_1` cex, z3 refuted; `LimNeverMet` ok; `ABNeverMet` cex |
| `safety_null_columns_ne` | Two `@null` columns that both hold null are not equal, so `!=` holds and `==` fails |  | `Forbidden_Item_0`, `Required_Item_0` cex, z3 refuted |
| `safety_null_derived_chain` | a logical `@derived` column that reads another is null wherever that one is, through a chain of three |  | `Forbidden_Item_2`, `Forbidden_Item_3` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_0`, `Forbidden_Item_1`, `Forbidden_Item_4` cex, z3 refuted |
| `safety_null_derived_copy` | a copy of a derived number is null while an operand is, and never for -1, which the TLA+ writes a null Int as | `--int-range-max 2` | `Forbidden_Quote_0` cex, z3 refuted; `Forbidden_Quote_1` ok, z3 proved, BFS ok/ok/ok |
| `safety_null_derived_in` | `in` / `not in` in a logical `@derived` are null while the column is; a list with `null` holds there; rules and guards read a null as in no list |  | `Forbidden_Item_0`, `Forbidden_Item_1`, `Forbidden_Item_3`, `Forbidden_Item_4`, `Required_Item_0`, `Forbidden_Box_6` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_2`, `Forbidden_Item_5`, `Forbidden_Box_7` cex, z3 refuted |
| `safety_null_enum_bool_columns` | Two `@null` Enum or Bool columns that both hold null are not equal; a column with null and one without compare value by value |  | `Forbidden_Item_0`, `Forbidden_Item_1`, `Forbidden_Item_3`, `Forbidden_Item_4` cex, z3 refuted; `Forbidden_Item_2`, `Required_Item_0` ok, z3 proved, BFS ok/ok/ok |
| `safety_null_enum_bool_literals` | A `@null` Enum or Bool column starts null and holds null as a value |  | `Forbidden_Item_0`, `Forbidden_Item_3`, `Required_Item_3` cex, z3 refuted; `Forbidden_Item_1`, `Forbidden_Item_2`, `Forbidden_Item_4`, `Forbidden_Item_5`, `Required_Item_0`, `Required_Item_1`, `Required_Item_2`, `Unique_Tag_color` ok, z3 proved, BFS ok/ok/ok |
| `safety_peer_order` | `.below(col)` and `.above(col)` count the other rows by a strict order, never the row itself | `--int-range-max 3` | `MultiForbidden_Entry_0` ok, z3 proved, BFS ok/ok/ok; `MultiForbidden_Entry_1` cex, z3 refuted, BFS ok/cex/cex; `Quantifier_Queue_0` ok, z3 proved, BFS ok/ok/ok |
| `safety_precedes_latch` | `precedes` reads a latch, not the current state |  | `ShippedAfterPaid` ok; `ShippedAfterAudit` cex |
| `safety_primary_keys` | A `@pk` as a unique column set: composite, one foreign key, on soft-deleted rows, and none on pre-existing rows |  | `Unique_Enrollment_student_id_course_id`, `Unique_Memo_room_id`, `Unique_Seat_line_side` cex, z3 refuted, BFS ok/cex/cex; `Unique_Booking_room_id_slot` ok, z3 proved, BFS ok/ok/ok |
| `safety_roles_self_key` | A step creates a row beside the one it replaces: a line without `.role` is of the new row, one with it of the old |  | `Forbidden_Price_0`, `Forbidden_Price_1` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Price_2` cex, z3 refuted |
| `safety_roles_transfer` | One step writes two rows of one entity, each by the key that names it, and never one row twice |  | `MultiForbidden_Transfer_0`, `MultiForbidden_Transfer_1` ok, z3 proved, BFS ok/ok/ok; `MultiForbidden_Transfer_2`, `Forbidden_Account_0` cex, z3 refuted |
| `safety_self_key` | A key from an entity to itself: a written row is the child, not its own parent |  | `Forbidden_Task_0` ok, z3 proved, BFS ok/ok/ok; `MinCard_Folder_shelf`, `Unique_Page_prev` cex, z3 refuted |
| `safety_split_same_row` | Two APIs of one use case that write one entity work on one row, and the lines apply to it once |  | `Forbidden_Item_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_1` cex, z3 refuted; `EndsCertify` ok |
| `safety_stable_across_delete` | `stable` and `unchanged` across delete and create |  | `CapturedStays`, `AmountKept` ok; `PendingStays` cex |
| `safety_stable_frees_slots` | `stable` and `unchanged` on a cone that frees slots |  | `StaysBeforeD`, `CKept` ok |
| `safety_state_model_no_deadlock_check` | a state model with no `Deadlock_` check, which TLC counts by its witnesses run alone |  | `Witness_Doc_status_lost` cex |
| `safety_total_of_children` | A total is added up over the rows one key links, each once, and a deleted row takes its amount with it |  | `Quantifier_Order_0` ok, z3 proved, BFS ok/ok/ok; `Quantifier_Order_1`, `Quantifier_Order_2` cex, z3 refuted |
| `safety_total_two_sides` | Two totals over rows of one entity are taken from each other, in a condition before the step and in a rule |  | `Quantifier_Entry_0` ok, z3 proved, BFS ok/ok/ok; `Quantifier_Entry_1` cex, z3 refuted |
| `safety_unique_filtered` | A `unique(...).where(...)` holds among the rows its condition holds for: a guarded state, a nullable Enum on either side of the filter, a number, a `@soft_delete` marker |  | `Unique_Badge_color_where_worn_grade`, `Unique_Badge_color_where_grade`, `Unique_Locker_side_where_fee` cex, z3 refuted; `Unique_Badge_color_where_grade_2`, `Unique_Lease_person_id_where_status` ok, z3 proved, BFS ok/ok/ok |
| `safety_unique_live_rows` | A `@unique` set beside a `@soft_delete` column holds among live rows; a variation column only the set names |  | `Unique_Desk_slot`, `Unique_Label_kind` cex, z3 refuted; `Unique_Seat_floor_id_slot` ok, z3 proved, BFS ok/ok/ok |
| `safety_unique_sets` | A unique column set over column vars and owner vars, nulls apart |  | `Unique_Badge_color`, `Unique_Enrollment_course_id_student_id` cex, z3 refuted, BFS ok/cex/cex; `Unique_Booking_room_id_slot`, `Unique_Pass_seat`, `Forbidden_Pass_0` ok, z3 proved, BFS ok/ok/ok |
| `safety_value_ranges` | `@range` keeps a sum, a copy and a chosen number inside it, a null is in every range, and a row no use case creates starts at its lowest number |  | `Forbidden_Cart_0`, `Forbidden_Cart_1`, `Forbidden_Cart_2`, `Forbidden_Shelf_4` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Cart_3` cex, z3 refuted |
| `safety_vacuity` | A property whose trigger never holds passes on every engine |  | `DoneOpenCloses` ok; `AlwaysDone` cex |
| `sym_arm_reorders` | A guarded arm that only a state with another job held can take | `--instances Board=1` | `Forbidden_Job_0` ok |
| `sym_deleted_row_owner` | A deleted row keeps its key, and a later step reads it | `--instances Mall=1` | `Quantifier_Mall_0` cex, z3 refuted; `DanglingKey_Item_Shop` ok, z3 proved, BFS ok/ok/ok |
| `sym_first_absent` | A created row takes the first absent slot, which a deletion can leave as a hole |  | `Forbidden_Ticket_0` ok, z3 proved, BFS ok/ok/ok |
| `sym_identity_pair` | A pre-existing 1:1 child starts at its own parent's slot |  | `MultiForbidden_Account_0` cex, z3 refuted; `Unique_Balance_Account` ok, z3 proved, BFS ok/ok/ok |
| `sym_lift_compose` | A counterexample that interleaves the steps of two rows | `--instances Queue=1` | `Quantifier_Queue_0` cex, z3 refuted, BFS ok/cex/cex |
| `sym_master_ties` | Identical pre-existing rows, some named by children and some not |  | `MultiForbidden_Visit_0` cex, z3 refuted; `Deadlock_Visit_status_booked` cex |
| `sym_owner_coupled` | A rule that holds only because a child's key names its own parent's row |  | `MultiForbidden_Order_0` ok, z3 proved, BFS ok/ok/ok |
| `sym_per_entity_bounds` | Per-entity bounds give two classes different slot counts | `--instances Room=3 --instances Booking=2` | `MultiForbidden_Booking_0` ok, z3 proved, BFS ok/ok/ok |
| `sym_relink_loop` | A loop of moves between states that differ only in which of two like rows a key names | `--instances Ticket=1` | `TicketCloses`, `TicketClosesFair` cex |
| `sym_self_owned` | An entity whose key names its own rows |  | `Forbidden_Task_0` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Task_status_open` cex |
| `width_nullable_enum_256` | A nullable Enum of 256 values is one value past a byte with its null; the build rejects it |  | `DomainTooLarge_Row_s` cex, TLC none; `Forbidden_Row_0` none |
| `width_nullable_int_top` | The top value of a nullable Int at `--int-range-max 255` is one value past a byte; the build rejects it | `--int-range-max 255 --instance-count 1` | `DomainTooLarge_Item_n` cex, TLC none; `Forbidden_Item_0` none |
| `z3_cti_true_rule` | A true rule that is not inductive alone; no mined lemma relates its rows, and z3 proves it with a lemma generalized from its CTI |  | `MultiForbidden_Light_0` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Door_state_closed`, `Deadlock_Light_state_on` cex |
| `z3_enum_bool_default_outside_values` | An Enum or Bool default outside its values; the model does not load |  | `Forbidden_Item_0` none |
| `z3_guarded_null_beside_present` | A `.when`-guarded `null` write beside a `.when`-guarded `present` of one nullable Int; its guard holds of no row at 0..5, but at 7 it does, and z3 must encode the null step | `--int-range-max 5 --instance-count 1` | `Forbidden_Item_0` ok, z3 unproved |
| `z3_guarded_present_past_the_top` | A `.when`-guarded `present` write to a nullable Int; no two of 0..5 multiply to 7, but at 0..7 the write reaches it, and z3 must not read it as capped at the run's top | `--int-range-max 5 --instance-count 1` | `Forbidden_Item_0` ok, z3 unproved |
| `z3_inductive` | An invariant z3 proves by induction, beside a real violation |  | `Forbidden_Order_0` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Order_1` cex, z3 refuted, BFS cex/cex/cex |
| `z3_int_and_now_boundary` | Int columns and `now` at the top of the range |  | `Forbidden_Item_0`, `Forbidden_Coupon_3` ok, z3 proved, BFS ok/ok/ok; `Forbidden_Item_1` cex, z3 refuted, BFS cex/cex/cex; `Forbidden_Coupon_2` ok, z3 unproved, BFS ok/ok/ok |
| `z3_int_default_out_of_range` | An Int default no run holds, which every engine would read the same wrong way |  | `IntLiteralOutOfBounds_Item__7` cex, TLC none; `Forbidden_Item_0` none |
| `z3_int_listing_guard` | A guard that lists every value of 0..5 holds at the 6 beside the constant 5 |  | `Forbidden_Item_0` cex, z3 refuted, BFS cex/cex/cex |
| `z3_int_listing_past_the_top` | The rule of `z3_int_listing_whole_range` with two more values of range | `--int-range-max 7` | `Forbidden_Item_0` cex, z3 refuted, BFS cex/cex/cex |
| `z3_int_listing_whole_range` | A rule that lists every value of 0..5 breaks at the 6 beside the constant 5 |  | `Forbidden_Item_0` cex, z3 refuted, BFS cex/cex/cex |
| `z3_product_past_the_range` | A rule only a 7 breaks, which no line writes beside its column: it holds at 0..5, and z3 has no top |  | `Forbidden_Item_0` ok, z3 unproved, BFS ok/ok/ok |
| `z3_lemma` | A `.lemma()` rule supplies the fact a CTI needs, and the rule is proved |  | `MultiForbidden_Light_0`, `MultiForbidden_Light_1` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Door_state_closed`, `Deadlock_Light_state_on` cex |
| `z3_lemma_run_mark` | A `.lemma()` that reads a run mark (`Door.in_run(Open)`) supplies the fact a CTI needs, and the rule is proved |  | `MultiForbidden_Light_0` ok, z3 proved, BFS ok/ok/ok; `MultiForbidden_Light_1` (the lemma, which no `verify` cone holds) none, z3 proved, BFS ok/none/none; `Deadlock_Light_state_on`, `Deadlock_Sign_state_dark` cex |
| `z3_needs_count` | A true rule whose proof needs two count lemmas ("a closed shelf has at most two copies", "a crowded one at least three") past what BFS reaches at 2 instances, mined from the guards' bounds |  | `Forbidden_Shelf_0` ok, z3 proved, BFS ok/ok/ok |
| `z3_needs_exists` | A true rule whose proof needs a ∀∃ lemma over a key ("every ready order has a sent shipment"), mined as a count of at least one from Prepare's guard |  | `Quantifier_Order_0` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Order_status_open` cex |
| `z3_needs_exists_global` | A true rule whose proof needs a ∀∃ lemma over rows no key links ("while a gate is ajar, some guard is on duty"), mined from what every reached state shows |  | `Quantifier_Gate_0` ok, z3 proved, BFS ok/ok/ok; `Deadlock_Guard_state_on` cex |
| `z3_needs_run_mark` | A true rule whose proof needs a lemma that reads a run mark and relates rows no key links, which no mined lemma states; `z3_lemma_run_mark` adds it as a `.lemma()` |  | `MultiForbidden_Light_0` ok, z3 unproved, BFS ok/ok/ok; `Deadlock_Light_state_on`, `Deadlock_Sign_state_dark` cex |
| `z3_now_past_the_top` | The `now` rule of `z3_int_and_now_boundary` with one more value of range | `--int-range-max 6` | `Forbidden_Coupon_0` cex, z3 refuted, BFS cex/cex/cex |
| `z3_offset_at_the_top` | A step that adds to a column (`sets(UC, E.col == E.col + k)`) runs only while the sum stays in the range; z3 reads `n + k` with no top, so a rule only the top keeps is unproved, and one the floor of `- 1` keeps is proved |  | `Forbidden_Counter_0`, `Forbidden_Counter_1`, `Forbidden_Counter_3` cex, z3 refuted, BFS cex/cex/cex; `Forbidden_Counter_2`, `Forbidden_Counter_5` ok, z3 unproved, BFS ok/ok/ok; `Forbidden_Counter_4` ok, z3 proved, BFS ok/ok/ok |
| `z3_total_kept_in_a_column` | A limit on a number of rows is inductive only beside the rule that a column counts them |  | `Quantifier_Course_0`, `Quantifier_Course_1` ok, z3 proved, BFS ok/ok/ok |
| `z3_total_over_every_line` | A call of `.each()` changes a total by all its rows at once, and the proof leaves the total after it open |  | `Quantifier_Order_0` ok, z3 unproved, BFS ok/ok/ok; `Quantifier_Order_1` ok, z3 proved, BFS ok/ok/ok |
| `z3_two_ok_three_fails` | An invariant true at 2 instances and false at 3 |  | `Forbidden_Order_0` ok, z3 unproved, BFS ok/ok/cex; `Deadlock_Order_status_c`, `Witness_Order_status_d` cex |

The state-cap trap has no file of its own: it is rule 7, which the capped-graph test checks on
every case's whole model.

## What the corpus catches

<!-- derived-from #agreement-rules -->

Six bugs were planted in the checker, one at a time, and the suite was run on each; each was
reverted afterwards. The table records those runs; the case counts are those of the corpus
they ran on.

| Planted bug | Where | Cases that failed | Caught by |
|---|---|---|---|
| A self-loop counts as enabling and as a move | `fair_steps` in `explore/liveness.rs` | `fair_selfloop_not_enabling` | the header, rules 1 and 2, `EngineDisagreement` |
| `WF_vars(Next)` stops read as plain stops | `avoid` in `explore/liveness.rs` | 17 of 34 cases and the capped-graph test | `LassoFault` (rule 3), the header, rule 7 |
| A `_WF` ok is final on any cone, not only one that holds every written var | `after_wf` in `property_cone.rs` | 7 cases | the header only: both engines share the ladder |
| A counterexample on a cone that frees slots is taken as the whole model's | `counterexample` in `property_cone.rs` | `cone_always_frees_slots` | the header only |
| On a capped graph, every state counts as expanded | `expanded` in `explore/liveness.rs` | `cap_states_partway` and the capped-graph test | `LassoFault`, rule 7 |
| `stable` and `unchanged` read only the edges back to an earlier state | `breaking_step` in `explore/properties.rs` | `safety_stable_across_delete` | the header, rule 1, `EngineDisagreement` |

The third and fourth rows are why every case states its verdicts: the shared ladder moved
verdicts in both engines at once, rules 1 to 3 saw nothing, and only the stated verdicts failed.

## The sample comparison

`crates/rdra-ish-cli/tests/engine_equivalence.rs` runs BFS and TLC on every cone of every sample,
at 1 and 2 instances per entity, and compares on each cone:

- the reached and initial states, against the graph `tlc -dump dot,actionlabels` writes;
- the edge sets, as `(from, to, use case, params)`, self-loops included: the cone is printed
  with one `Next` disjunct per binding of each use case's params (`tla::print_bound`), so TLC
  names the binding of each edge. A class move of a reduced cone has no params to compare;
- the state-model findings of every entity: witnesses, use cases that never run, deadlocks;
- the verdict of each invariant and `after` assertion, with every TLC trace replayed through
  the BFS step relation;
- at 2 instances, the findings TLC alone finds on the `StateModel_` specs `export` writes.

A cone whose BFS, reduced as `verify` explores it, passes 300,000 states at 2 instances is
compared at 1 instance only. `VERIFY_FALLBACK` lists these cones and the test fails when the
list changes; [Known verification gaps](./formal-verification.md#known-verification-gaps) gives
each one's size. `scripts/tlc-roots.txt` names the sample roots with such a cone, and CI's
`formal-verify` job runs TLC on them at their header bounds instead. oidc-auth's header
runs 1 instance, so its 13 cones on that list meet TLC at 2 instances nowhere: its browser-flow
cone passes 2,000,000 states there, a TLC run of over an hour.

A cone whose unreduced BFS passes 300,000 states at 2 instances while its reduced one fits is
compared reduced only: TLC reads the quotient tables BFS computed, so on that cone the
comparison checks the reduced system, not the reduction. `VERIFY_REDUCED_ONLY` lists these
cones, and the test fails when the list changes.
`a_property_cone_decides_what_the_whole_model_decides` compares each property's cone verdict
with the whole model's, and the native verdict of each run with TLC's. CI runs the test in
release with `RDRA_REQUIRE_TLC=1`.

### The reduction on random models

`scripts/reduction-diff.py` generates random models of three to five entities, with
`relate` chains, `has` and `none` guards, `.along` rules, a split use case, `chooses`, a `Date`
deadline and a timer, `after` assertions, and temporal properties, at 2 or 3 instances. Per seed
it runs `verify --deny-undecided` as users run it and again with every cone unreduced
(`RDRA_ISH_NO_REDUCE`, a test hook), and compares the exit code, the finding names, each
check's verdict, the `result:` line, and the state-model summary. State counts and traces
differ by design.

- A seed where one run leaves something open that the other decides is listed under
  `plain_undecided` or `reduced_undecided` and compared on what both decide.
- A diverging model is copied out as `.rdra`, and `minimize` shrinks it while it still
  diverges.
- A seed past the per-run timeout is listed, never dropped. A run that prints
  `error[LassoFault]`, or with `--with-tlc` `error[EngineDisagreement]`, is listed under
  `disagreed`. So is a reduced run that warns that an extended sub-lifecycle failed its stub
  check, since it then decides that cone unreduced and the verdicts agree.
- `selfcheck` runs the comparison on the saved output pairs in `scripts/reduction-diff-fixtures`.
- `--stubs` draws each seed's model from a second generator, `gen_stubs`, whose cones reduce
  with a param on a stub: a folded S action's `Triggered` param, and a rise's `Parent`,
  `Existing` or `Triggered` param (`bind_stub_params`). The first generator draws these
  shapes rarely. The summary counts the seeds that reach each shape and a nested reduction,
  from the reduced run's `reduction-shape:` lines.

CI runs `selfcheck`, then the quick seeds of `scripts/reduction-diff-pr-seeds.txt` without TLC on
a pull request, and quick seeds with `--with-tlc` on main, all with `--fail-on-timeout`. It also
runs 95 quick `--stubs` seeds without TLC on both, and 30 of them in the `shadow` job. Larger sweeps run locally:

```sh
cargo build --release -p rdra-ish-cli
nix develop -c python3 -I scripts/reduction-diff.py --timeout 120 \
  run target/release/rdra-ish --seeds 0:500
```

### Batch JVMs

Most of `engine_equivalence`'s TLC runs go to a pool of long-lived JVMs (`tlc-batch`) instead
of a process each; `verify --with-tlc` does not use them. How the pool isolates, routes,
falls back and is compared with processes, and the environment variables that steer it, are
in [tlc-agreement.md, "Batch JVMs"](./theory/tlc-agreement.md#batch-jvms).

## Mutation run

<!-- derived-from #what-the-corpus-catches -->
<!-- constrained-by ./design/native-temporal-verification.md#phases -->

The mutation run repeats the planted bugs for every mutant `cargo mutants` makes in two
configurations: `.cargo/mutants.toml` (the liveness ladder, with `tlc` and `z3` off `PATH`)
and `.cargo/mutants-tlc.toml` (the TLA+ printer and the TLC reading code, with both on
`PATH`). What each configuration mutates, which tests kill its mutants, and the record of
every full run with its kill rate are in
[tlc-agreement.md, "Mutation run"](./theory/tlc-agreement.md#mutation-run).

It starts only by hand, before a release gate of the
[native verification plan](./design/native-temporal-verification.md#phases):

```sh
gh workflow run mutants.yml                 # every mutant, over 4 shards
gh workflow run mutants.yml -f re=liveness  # only the mutants whose name matches
gh workflow run mutants.yml -f config=tlc -f shards=14   # the TLC-side configuration
```

The `summary` job lists the `missed` and `timeout` mutants, and each shard's `mutants.out` is an
artifact with each mutant's diff and log. Kill a missed mutant with a corpus case it gets wrong,
or record why it is equivalent. In the liveness run, a timeout is a mutant whose corpus ran past
60 seconds, a hang, which needs no new case, and each test process runs under a 2 GiB
address-space cap, so a mutant that allocates without end fails at the cap. In the TLC-side
run a mutant times out at 15 minutes (`--timeout 900`; the workflow's comment says the
unmutated tests take minutes), and the run has no address-space cap, which the JVM cannot
start under; at 14 shards it holds 14 runners. A shard that uploads no results is named at
the top of the summary.

**Kill rate.** The kill rate is the caught and timed-out mutants over the viable ones (all
but `unviable`). Record each full run in the table of
[tlc-agreement.md, "Mutation run"](./theory/tlc-agreement.md#mutation-run), and the run before
a release in its changelog entry, so that a fall shows.

## Kani harnesses

Kani checks a few leaf functions of the checker on every input up to a bound, on the Rust code
as written. Each harness is a `#[kani::proof]` in a `#[cfg(kani)]` module of the file it proves, so
builds and tests never compile it. In `reduce/fold.rs` that module sits beside the unit tests that
share its fixture, in a `proofs` module that tests also compile.

| Harness | File under `lifecycle/` | Statement | Bound |
|---|---|---|---|
| `numbers_compare_as_i64_and_null_is_never_ordered` | `expr.rs` | `compare_numbers` orders two numbers as `i64` does; as term equality, `null` equals only `null`, and it is never ordered. A rule's `==` between two columns adds a present guard on each nullable one when it is built, so two null columns are not equal there | every pair of `Option<i64>`, every operator |
| `compare_negates_and_mirrors` | `expr.rs` | `compare` does not panic, `!=` is the negation of `==`, and swapping the operands mirrors the operator | every operand kind, every domain, every value |
| `a_block_rounds_up_to_16` | `explore/store.rs` | `block(n)` is a multiple of 16 that holds `n` and wastes under 16 bytes | every `n` up to `usize::MAX - 16` |
| `locate_numbers_rows_in_order` | `explore/segments.rs` | `locate` puts each row in one segment, right after the row before it | every row up to 40, segments of 4, 4 and then 4 |
| `rows_take_what_bytes_with_said_and_never_move` | `explore/segments.rs` | a buffer of segments reads each row back and keeps it at its address, and `bytes_with(1)` before a push is `bytes_with(0)` after it | rows of one byte, up to 9 pushes |
| `segments_hold_every_row_and_no_more_than_a_doubling_vec` | `explore/segments.rs` | the segments that hold `n` rows hold room for all of them and never more than a doubling `Vec` | every `n` up to 2^40, segments of 4 |
| `store_bytes_never_overflows` | `explore/store.rs` | `store_bytes` neither overflows nor panics | every input, every shape |
| `store_bytes_only_grows` | `explore/store.rs` | each term of the memory model only grows with more or wider states and edges, saturating at `u64::MAX`; the harness does not call `store_bytes`, whose growth follows because it adds and multiplies these terms, all at least 0 | every count up to `u64::MAX`, segments of 4 and of 2^14 |
| `state_bytes_are_at_most_the_model_before` | `explore/store.rs` | at segments of 2^14 rows and without the lists of segments, each factor of the states' part of the model is at most its counterpart in the model it replaced, which charged an 8-byte parent per state (the lists, 24 bytes a slot past `2 * SEG` rows, can make `store_bytes` count more at a power of two); the harness does not multiply the factors, whose saturating product and sum follow | every state count, every shape |
| `edge_bytes_are_at_most_the_model_before` | `explore/store.rs` | the edges' part of the model never counts more than a 12-byte edge in a doubling `Vec` of the model it replaced; the two parts add up to `store_bytes` without the lists, saturating | every edge count up to `u32::MAX` (past them the edge numbers are 8 bytes each), every binding width its ids imply, targets of up to 32 bits |
| `a_push_takes_the_bytes_bytes_with_said_and_reads_back` | `explore/arena.rs` | a pushed state reads back at the address it was pushed to, and `bytes_with` predicts the push | states of one byte, up to 9 pushes |
| `pack_then_unpack_is_the_state` | `explore/packing.rs` | packing by 64-bit words and one cell at a time give the same bytes, and a state that fits reads back whole, so two states pack alike only when equal | 4 cells, every width from 0 to 8 bits, every value |
| `a_cell_across_a_word_reads_back` | `explore/packing.rs` | the same, with a cell starting, ending, or straddling bit 64 | seven 8-bit cells and four of every width up to 8 bits |
| `a_patch_is_the_pack` | `explore/packing.rs` | patching a packed state with the cells where another differs gives the other's bytes | the same 11 cells, every pair of states that fit |
| `a_cell_mask_meets_the_changed_bits_exactly_when_the_cell_changed` | `explore/packing.rs` | a cell's mask (`mark_cell`) meets the bits in which two packings differ (`admission::changed`) exactly when the two states differ in that cell, so the admission check skips a rule only where every cell it reads is unchanged (#710) | the same 11 cells, every pair of states that fit, every cell |
| `lanes_are_exactly_the_equal_bytes` | `explore/table.rs` | the 8-lane tag match of the shared table sets the top bit of exactly the bytes equal to the tag | every 64-bit word, every tag |
| `a_number_reads_back_and_never_wraps` | `types.rs` | `Domain::of_number` maps each number of `0..=int_max` to one value of an Int or nullable Int domain, below the domain's size, that `Domain::number` reads back as that number, whenever `Domain::admits` admits the domain's `Domain::column_values`; no other number has a value, and no two numbers share one | every `int_max`, every `i64`, with and without null |
| `a_number_past_the_range_reads_back` | `types.rs` | with two constants of the model past the range, `number_at` and `place_of` are inverse, keep the order of the numbers, and give no other number a place; with none, `number_at` is the place itself | every range up to 255, every pair of constants, every number |
| `a_variant_reads_back_and_never_wraps` | `types.rs` | in an Enum or Bool domain, with or without null, that `Domain::admits` admits, each declared value has a value below the domain's size that `Domain::variant` reads back, never null, and no two share one; past a byte a declared value has no value | every declared count up to 65,535, every index |
| `an_owner_value_names_its_slot` | `types.rs` | `Domain::slot` reads back the slot `Domain::of_slot` made an owner value from, and an optional owner's null names no slot | every slot below 255, optional or not |
| `every_filed_index_is_found_through_growth` | `explore/table.rs` | the shared table finds each index it filed under its hash, by a probe that accepts that index alone, in the current table and in the generation current after any later insert, and a probe that accepts no index finds none | up to 4 indices under any hashes, equal hashes and tags included, through the growths to 3 and to 7 items |
| `a_probe_finds_an_index_past_a_full_group` | `explore/table.rs` | in a table of two groups each filed index is found under its hash, including one filed past a full group | up to 9 indices under any hashes, 16 buckets |
| `growth_keeps_room_for_one_more` | `explore/table.rs` | the shared table's growth rule is hashbrown's as `Seen::bytes_with` reads it: an insert keeps the capacity while there is room, else moves to a capacity of at least one more item whose buckets are a power of two | every length up to the capacity, buckets from 2^2 to 2^40 |
| `one_of_admits_what_the_step_forks_on` | `prove/encode.rs` | the term `Enc::one_of` writes for a non-key `Effect::Choose` holds of a value exactly when `each_successor` forks on it within the domain, and, past the top, when the choice is of every number from `from` (`Numbers`) and the value is at least `from`; the choices are those `build/sets.rs` builds, numbers expanded from `from` beside listed values, and an evaluator of `smt.rs` terms (`cfg(kani)`) reads the term. Under Kani a term's nodes are leaked rather than shared through an `Arc` (`smt.rs::Shared`), since CBMC unwinds the drop of an `Arc` through every kind of node | a domain of 1 to 4 values, `from` up to 3, any non-empty set of listed values, every candidate byte |
| `an_atom_reads_what_is_named` | `cone/reads.rs` | the evaluator (`expr.rs::eval_on`) asks a state only for cells that `pred_reads`, `pred_cells_at` and `pred_cells_bound` each name. It sees a state through one method, `Cells::cell`, so two states that agree on those cells give it one value: each answer is the same in both, and so is the next cell it asks for. Each answer is any byte, and `compare`, which takes two operands and no state, is stubbed by either result, so the proof reads no `Domain` | a comparison, and a membership in no term or one, over any term (a slot of a param, of its successor row or of the binder, a literal, an integer, a slot index, the clock), every binding, on a system of two entities of two slots and a clock (11 bytes), under one binder |
| `a_connective_reads_what_is_named` | `cone/reads.rs` | the same | `Not`, `And` and `Or` of one comparison |
| `a_quantifier_reads_what_is_named` | `cone/reads.rs` | the same | `Forall`, `Exists` and `Count` (at least one) of a comparison that reads its binder or the outer one |
| `a_node_fold_holds_where_its_row_is_present_and_its_body_holds` | `reduce/fold.rs` | the node fold (`FoldKey::Linked`) of `∃ t ∈ T1: s.owner = t ∧ t.c op 1` on the action `A(s)`: `Fold::holds` at slot `c` holds exactly when row `c` is present and its column stands in `op` to 1. The harness takes the body without the `True` that `node_fold_of` leaves for the link: CBMC does not resolve which kind of `Pred` a conjunct of an `And` is and unwinds `eval` through every kind, which does not finish in 15 minutes | entities of 1 to 3 slots, every operator, every state whose column holds values, every slot |

A result holds up to its bound, and for one thread. Under Kani a state packs one cell at a time (`Packing::by_words`), and the
`packing` harnesses prove the two paths alike. The domain harnesses prove the encoding and the
count `admits` gates, not that the build calls them; `build/vars.rs::column_var` does, and
the `DomainTooLarge` tests cited under claim N2 check that it refuses the columns past a byte.
The node fold's harness and the fold tests build their `TransitionSystem` by hand, its layout written out; the unit test
`fold_of_folds_the_harness_action` checks that `fold_of` gives the fold the tests take and that
`layout` gives the layout, and `the_spec_is_the_bit` checks the spec against `Fold::holds` on
sampled sets, operators and states; `fold_of_folds_the_node_and_three_param_harness_actions` checks that `node_fold_of` gives the node harness's action the fold with the link's `True` in its body, and `the_node_and_three_param_specs_are_the_bit` that the harness's fold, without it, holds where that one does and where the spec does; both also cover an action with a third `T` parameter, which has no harness (at 2 slots CBMC does not finish in 10 minutes). Their guards read the system's lists, so the workspace's
`[workspace.metadata.kani]` passes CBMC `--max-field-sensitivity-array-size 1024` for every
harness: below that CBMC does not resolve which variant an enum read from a list is, and the
fold harness unwinds `eval` through every kind of `Pred`.

The `cone/reads.rs` harnesses prove the read sets one shape of predicate at a time, with symbolic
leaves: a list of two predicates or a box in a box does not finish in minutes. The tests beside
them (`cone/reads/tests.rs`) run the evaluator as compiled over about 26,000 predicates, and take the value of a
cell when it is first asked for, so each runs once per way its evaluation can go. They cover connectives of two
parts, quantifiers in quantifiers, and arithmetic, over a list of literals and the values of the
domains. A predicate is well typed, as the build makes it: a slot term reads a var of the entity
of the param or binder it names. Under Kani a walk that meets arithmetic (`Term::Arith`) is a failed
assertion (`no_arithmetic`, `types.rs`), so the proofs also show that none is built. No harness proves the
split of an action's guards between `plain_reads`, `mark_reads` and `copy_reads`, or that a
step changes only `Wr(a)` or that what it writes is a function of `Rd(a) ∪ Wr(a)`: a harness over an
action's list of guards or of effects (`each_successor`) did not finish in minutes.

The bit of a `Param` fold, step (a) of Lemma 6 (theory/cones.md), has no harness. The tests `every_fold_*` of `reduce/fold.rs` go
through its space instead: an action `A(s, t1, t2)` with the folded guards `t1.c in A`, `t2.c in B` and
`t1.c op t2.c`, at every operator, on entities of 2 slots each where the action's `S` row is the key and of 1 to 3 where the
linked `t1` is, each `T` parameter with and without the need of a present row, and every state whose bytes are values
of their domains. At 3 slots each they take one list for each set of values a guard admits. They hold `Fold::holds_fast`
to a spec that reads the bytes itself. A Kani harness of the same statement took 9 GB and minutes, and stopped finishing when an unrelated type got a field.

### Running them

Kani is not in the flake's nixpkgs. Install the version `KANI_VERSION` in
`.github/workflows/ci.yml` pins, with `cargo` and `rustup` on `PATH`. `cargo kani setup`
downloads CBMC and a nightly toolchain, about 350 MB under `~/.kani` and 1.4 GB under
`~/.rustup`:

```sh
cargo install --locked kani-verifier --version 0.68.0
cargo kani setup
cargo kani -Z stubbing -p rdra-ish-core                                        # every harness
cargo kani -Z stubbing -p rdra-ish-core --harness compare_negates_and_mirrors  # one harness
```

Without `-Z stubbing` no harness of the crate compiles, since `cone/reads.rs` has a stub. The three harnesses
there take about a minute and 5 to 8 GB each; the others under a minute (the two insert and look-up harnesses
of `table.rs` 19 s at 1.8 GB and 15 s at 1.2 GB; under Kani the growth check `check_grown` is
left out of `Writer::insert`, since with it the first ran past 9 minutes and 5 GB, and the
harness's own look-ups catch a row a growth loses).

### Before a push

`scripts/kani-before-push.sh` proves every harness, three shards side by side, when the commits since `origin/main` change a file on
the list of `scripts/kani-relevant.sh`: about seven minutes and 20 GB on a Mac of 18 cores. It keeps a mark of the digest
below under the repository's git directory, and proves no digest twice.

### In CI

The `kani` job runs every harness on each run on `main` started by hand, and on each
scheduled run (every three hours) whose commit is not the one the last finished run on
`main` checked; a scheduled run on an unchanged `main` skips every job. On a pull request it runs when a
changed file is on the list in `scripts/kani-relevant.sh`: the files that hold a harness, the
files whose code the harnesses run, the manifests and the lockfile, and the workflow that pins
Kani. A harness in a new file adds that file to the list. The job proves the harnesses on three
runners: `scripts/kani-shard.py K/3` takes one share of the list `cargo kani list` prints, and
fails unless Kani verified every harness in it and each one reached its last statement. A new
harness needs no edit there; a time in its `SECONDS` table keeps the shares even.

Once every shard has passed, the run keeps a mark under `scripts/kani-relevant.sh --digest`, a
hash of the files on that list as the commit has them (of `ci.yml` the `kani` job alone, with the
workflow's `env` and `defaults`), and a later run with the same digest
skips the job. A pull request sees the marks of `main` and its own. The skip rests on the list
being whole, so once a day a run on `main` proves every harness whatever the digest.

### Adding a harness

End the harness with `kani::cover!(true, "harness end");`. A harness whose assumptions contradict
each other proves nothing, since every assertion after them is unreachable, and Kani still calls
it verified. `scripts/kani-shard.py` fails when Kani does not satisfy that cover. The cover does
not show that an assertion inside a branch or a loop is reached: add a `kani::cover!` there and
read its status in the log.

Before a harness lands, plant a bug in the code it proves, check that Kani fails on it, and
revert the bug. A harness that still passes says nothing about that bug.
