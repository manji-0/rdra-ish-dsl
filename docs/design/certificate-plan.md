# Replacing "read from the code" with certificates: inventory and plan

Status: research draft against main at 6042d0af (2026-11-28). Phases 1a (C9, C10), 1b
(C1, C7, C8, C15), 1c (C11, C3's R half, C33) and 2a (C22, C24, C25) are implemented and
measured (marked **Done** below). Phase 3a (C4) is implemented in its per-write form and measured
(**Done**); its whole-state form is measured over budget and not used. Phase 5b (C6) is implemented and measured (**Done**). Phase 7b (C34, C35,
C36) is implemented and measured (**Done**), and so are phase 9 (C26, C27, C30), phase 6a
(C3's L half, C18) and phase 6b (C17) (**Done**). Outside this plan's phases, stage 1 of
[positive-verdicts.md](./positive-verdicts.md), the closure check of a complete safety run, is
implemented and measured; it narrows C30 and residual risk 2 for a safety `ok`. So is part of its
stage 4 and stage 5, the check of a proof's kept set on explored states and the gate on
`decided_by_proof`, which turn C24 on in users' runs (below). Runs up to symmetry were removed on
2026-12-24 ([instance-symmetry.md](./instance-symmetry.md)), and claims A18 to A23 with them: what
this note says of them (C16 to C18, C21, the orbit half of C19, the runs up to `H` of C14 and the
path S) is a record. Nothing else here is implemented or measured. Every other cost below is an estimate. Each phase has a measurement as its exit criterion (see
[Measurement](#measurement)).

## 0. Method and vocabulary

Sources searched: `docs/theory/{README,claims,cones,native,semantics,tlc-agreement,z3}.md`
and `proofs/lean/README.md`. I grepped them for *read from the code*, *by reading*, *reading of*,
*read off*, *is read*, *argued*, *not checked*, *no harness*, *not mechanised* and *P-full by
reading*: 188 lines, many restating one fact (A8's `Lemma6Hyp` fields recur in A5, A6, A10,
A11 and A15). I then read the claims inventory's Evidence column for "P-full by reading / from
the code / by construction" (A3, A12, A13, B3, B6) and added residual risk 1's common-mode
items (cone choice, property-cone staging, quotient tables, `TlaNames`). Deduplicated, that
gives **36 connection points** (C1–C36). Lines that are not readings of verdict-bearing code
are out of scope: test-only gaps (A14, A24, A27, B7, B9, B11, B13, B14, B18, N5, N13, N14,
T15), A26 (a statement of scope), and the semantics' own uses of "is read" (D5, D16, D17,
D21). Lines mapped to a point that their own text does not name: cones.md:448 (A3, counted
marks) → C8; cones.md:1422 and proofs/lean/README.md:978–981 (`stuttering_blocks`,
`same_partition`) → C7; proofs/lean/README.md:987 (`split.rs::acyclic`) → C6;
proofs/lean/README.md:527 and :620 (the dump code feeding the L checkers) → §4;
claims.md:286–291 (`rebuild`'s premises) → C15.

Certificate kinds, as in the brief: **R** a run-time check every build makes on the run's
own data; **L** a Lean-verified checker over dumped data in CI (corpus only); **TV**
translation validation, an independent re-derivation compared with the artefact;
**K** a Kani harness; **W** a witness the engine emits and a small checker validates.

Failure action. Where an unoptimised path exists (a reduction, a quotient), a failed
certificate falls back to it with a warning, as `split_faults` and `StubCheck` do, and a
`shadow` build panics with `shadow:`. Where there is none (the step relation, the
liveness search, the prover's encoding), the only sound action is `tool_error` for the
cone, and the rule is reported as not decided.

Two ways a fault can go wrong. Counterexamples already replay through the run's step relation
(N16). So the silent faults are (i) a wrong `ok`, (ii) a wrong `proved`, and (iii) a
counterexample that replays in a cone but is not a run of the model (A2). A reduction,
cone or encoding that **loses** steps gives (i) or (ii). One that **adds** steps gives a
spurious counterexample, which replay or a recheck usually exposes. The "Silent?" column
says which direction a fault at that point takes.

## 1. Inventory

"Path": D = default `verify`/`check`; P = the proof, which `verify` runs unless `--no-prove`; T = `--with-tlc` only; S = symmetric
runs. "Today": what backs the fact now (R/M/D/A/K/read). "Silent?": whether a wrong
implementation gives a wrong verdict that nothing in the run sees.

### 1a. Cones, reduction, folds

| # | Claim(s) | Fact now read from the code | Rust items | Today | Silent? | Path |
|---|---|---|---|---|---|---|
| C1 | A8 (A5, A6, A10, A11, A15) | `Lemma6Hyp` syntactic fields: `kept_rd`, `folded_og`, `folded_names`, `other_names`, `eff_names`, `cover` (the "names" half), `eff_s`, `rise_eff`; and, outside the Lean model, `X`'s initial states are `C`'s projections and each bit starts where `C` starts (`fold_initial`) | `restrict.rs::restrict_to`; `reduce/fold.rs::TransitionSystem::fold_of` (`s_keys`, `touched_t`), `::fold_initial`; `reduce/extended.rs::Extended::build` | **Done (1b):** R (`reduce/lemma6hyp.rs::lemma6_faults`, `FoldKey::Param` folds); D via `lemma6.rs::check` on test cones | yes: a kept guard reading `T`, an effect naming a free `T` param, or a wrong start makes `X` lose steps or states, giving a wrong `ok` | D |
| C2 | A8 `exact`, A11 | `holds_fast` computes the bit `holdsB` (step (a)); node folds and bit groups are on paper | `fold.rs::Fold::holds`, `::holds_fast`, `::as_node`, `::strip_links`, `push_bits` | **R (5a): `reduce/exact.rs::exact_faults`** on `Param` folds of at most 2^16 points; K (four harnesses, a node fold's among them); debug/shadow twin `fold/reference.rs` | yes: a bit that is false where it should be true drops an `S` step, giving a wrong `ok` | D |
| C3 | A8 (`local_`, `shape`, `new_writes`), A18 (`Built`, `WF`) | the code's actions are in the slot syntax of `SymActModel.lean`; `candidate_slots` filters by role first; a `New` row has its `Create`; an `Earlier` param has a run-mark conjunct; every term reads its own entity's row | `build/actions.rs`; `explore/moves.rs::candidate_slots`; `types.rs::Action`, `Pred`, `Effect` | **R (1c): `build/syntax.rs::TransitionSystem::slot_syntax_faults`** (`WF`, `Built`, the roles' `Rows.cand`); **L (6a): `scripts/check-lean-syntax.sh`** (`WF`, `Built`, `Hyp` on the samples and the corpus, `SyntaxCheck.lean::check_sound`); M on the model; `candidate_slots`' order read | yes, but only through other points: if the syntax is wrong, the Lean theorems do not apply | D |
| C4 | A1, B6, `Local` (2) | a step changes only `Wr(a)` | `explore/successor.rs::Successor`; `explore/plan.rs::check_writes`, `Plan::writes`; `moves.rs::each_successor`; `cone.rs::action_writes` | **Done (3a):** R per write in every build (`Successor`); M per whole step in debug/shadow (`Twin::Writes`); that `Successor` is the only writer and starts from `s` read | yes: an unlisted write lets a cone drop a writer, giving a wrong `ok` | D, P (step pruning) |
| C5 | `Local` (3) | what a step writes is a function of `Rd(a) ∪ Wr(a)` | `each_successor`, `Plan` | read; no harness (Kani on `each_successor` did not finish) | yes | D |
| C6 | A10 | the guards give `Pre` at each step; `Monotone.lean`'s write graph is not joined to the action model; `split.rs::acyclic` decides `Acyclic` | `split.rs::monotone_vars`, `::acyclic`; `narrow.rs`; `Reduction::rises_from` | **Done (5b):** R on every explored rise edge of `X` (`hypotheses.rs::rise_faults`: each raw input byte a rise changes moves along an edge of the cone's write graph) and on each split's inputs (`split_faults`, `Clause::Order`: `acyclic`'s topological order as a witness); `Pre` itself, the bits, an unobserved `S` and `s_cycles`' use stay read | yes: a non-monotone input breaks the quotient (wrong `ok`) | D |
| C7 | A9 | the sweeps' fallback partition meets `Sweep.Cert`; `stuttering_blocks` computes the marked set | `partition.rs::quotient_blocks`; `partition/reference.rs::stable`, `::stuttering_blocks`, `::same_partition` | **Done (1b):** R on the fallback (`stable` and `marking_splits_nothing`); the main path's marking stays read, twin in debug/`shadow` | yes, on the fallback only | D |
| C8 | A12, A3 | no counter is an input; a counted mark keeps its raiser and handler out of `S` | `split.rs::split_at`, `::monotone_vars`; `cone.rs::plain_reads`; `build/events.rs::count_up`, `::count_down` | **Done (1b):** R (`split_faults`, `Clause::Counter`); P-full; M (`Split.lean`) | yes, in principle | D |
| C9 | A2 | `Trace::free_triggers` lists every step that runs an action reading a mark outside the cone; the exact cone's counterexample is vouched for | `trace.rs::free_triggers`, `::vouched`; `targets.rs::recheck_on`; `cone.rs::exact_target_cone` | **Done (1a):** TV + R, `vouch.rs` | **yes: a spurious counterexample prints as real**; replay inside the cone cannot see it | D |
| C10 | A16 | the lifted start is an initial state of the unreduced cone | `explore/graph.rs::ComponentRun::lifted_path`; `reduce/lift.rs::lift` | **Done (1a):** R, `vouch.rs::lifted_start` | partly: the trace replays from a non-initial state | D |
| C11 | residual risk 1 | the cone choice: the closure under Lemma 2, with its documented exceptions (a latch read inexactly stays out and its guards are dropped; existence vars join without their columns) | `cone.rs::cone`, `::target_cone`, `::property_cone`, `::keep_writers`, `::reach_seed`; `restrict.rs::restrict_to` | P-full; **TV (1c): `cone_check.rs::TransitionSystem::cone_faults`, `::restriction_faults`**; D (`assert_cones_exact` on samples) | yes: a cone missing a writer gives a wrong `ok` | D |
| C12 | A4, A5, native.md:853 | the staging of a property cone's runs (plain, then `_WF`, then `after`) | `cli/src/property_cone.rs`; `verify/native.rs::native_property_after` | argued, "for the order of its runs only" | yes, in principle | D |
| C13 | A13, A14 | budget rejection; dropped checks get their own cone | `reduce/mod.rs::TLA_CELL_BUDGET`, `drop_unreadable_checks` | read / test gap | A13 no (performance only); A14 covered by 5(e) in `split_faults` | D |
| C14 | A15 | nested reduction, run up to `H`, case 4 (one unobserved class read as the partition by input bytes) | `partition.rs::Classes::up_to_h`, `::divergence`; `hypotheses.rs::loop_faults` | P-sketch | yes, on those cones | D |
| C15 | N16 (panics list) | `Extended::rebuild` reproduces `Extended::of`; a restriction that keeps `Tick` keeps `now` | `extended.rs::Extended::rebuild`; `restrict.rs::restrict_to` | **Done (1b):** R (`Extended::rebuild_checked` against `Extended::digest`; `restrict_to_mapped` asserts `Tick` ⇒ `now`) | yes, on a cache hit | D |

### 1b. Symmetry and liveness

| # | Claim(s) | Fact now read from the code | Rust items | Today | Silent? | Path |
|---|---|---|---|---|---|---|
| C16 | A18, A21, T13 | `Canon::canonical` returns a member of the orbit as a function of the state (past `BRANCH_CAP` too); invariance under the group | `symmetry/canon.rs::Canon::canonical` (writes `perm`); `symmetry/mod.rs::Group::apply` | exhaustive unit test, `Twin::Canonical` (groups ≤ 1,296) | membership: **yes** (a non-member merges unrelated states, giving a wrong `ok`); invariance: no (only the state count changes; A21 needs a member chosen as a function of the state) | S |
| C17 | A18 | the Lean model is `Group::apply`, `breaks.rs::scan`, `each_successor`; (G6) outside guards; least BFS depth | `symmetry/breaks.rs::scan`, `Group::apply`; `symmetry/spec.rs::faults` | **Done (6b): L, R**: L on the samples' and corpus' systems and cones, each with its own group (`SyntaxCheck.lean::check_sound`, `SymCheck.lean::check_inv`, `::act_tie`, `SymDepth.lean::a18_depth`); R once per group in every build (`spec.rs::faults`); `each_successor` and the presence gates read | yes, for a break the scan and `spec.rs` both miss: a wrong `ok` | S |
| C18 | A20 | `Hyp` holds when a class is marked as not moving | `breaks.rs`, `reduce/mod.rs::fixed_why` | **Done (6a): M, `SymFix.lean::hyp_fix`** | no (marking more classes fixed is always sound if `Hyp` holds) | S |
| C19 | N9, N10, A23 | `avoid`'s code meets the Lean acceptance criterion: Tarjan's components, fair-component bits, stops, the backward walk, the cut at `expanded`; orbit version: `is_real`, π per edge | `explore/liveness.rs::ComponentRun::avoid`, `::expanded`, `::fair_steps`; `graph.rs::Adjacency::components`; `orbit/liveness.rs::OrbitRun::decide_liveness` | M on the criterion; code read | **yes: a missed fair cycle is a wrong `ok`**; a wrong extra one is a lasso that replay rejects | D, S |
| C20 | N11 | lasso checks share `moves`, `fair_instance`, `holds_bound`, `triggers` with the search | `lasso.rs::replay_lasso`, `::explain_property`, `::unfair_loop` | R, but shared | no for `ok`; yes for a lasso both sides misread | D |
| C21 | A23 (LiveEqui) | trigger and goal read the same on a state and its image | `lasso.rs::triggers`; `build/preds/temporal.rs::goal` | paper | yes, on symmetric liveness runs | S |

### 1c. Prover

| # | Claim(s) | Fact now read from the code | Rust items | Today | Silent? | Path |
|---|---|---|---|---|---|---|
| C22 | B1 | `Enc::compare` agrees with `expr.rs::compare` (nulls, two-valued reading) | `prove/encode.rs::Enc::compare`; `expr.rs::compare`, `::compare_numbers` | read; differential tests | **yes: a wrong `proved`** | P |
| C23 | B1 (Prop. 2) | the encoding over-approximates: every native init/step satisfies `Enc::initial`/`Enc::step` (effect order, deletes, forks, `Choose`) | `Enc::initial`, `::step`, `::in_domain`, `::one_of`, `::havoc`; `moves.rs::each_successor`, `::initial_states` | **Done (7a):** R on every proof, at one instance, on up to 20,000 moves (`prove/encode/step_tv.rs::step_faults`); P-sketch past them; K for `one_of`; D (`proof_equivalence`) | **yes: a wrong `proved`** | P |
| C24 | B16, residual risk 2 | a wrong `proved` decides a memory-capped cone `ok`, and nothing at run time sees it | `cli/src/verify/bfs.rs::decide_by_proof`, `BfsCone::decided_by_proof` | **Done (2a; on users' runs since positive-verdicts stage 4):** W on every proof: K held natively to the miner's stored states and, by `eval_in`, to the states the one-instance step check reaches, and K's inductiveness held to the native step on every state of K at one instance, reached or not, where the sliced enumeration finishes (`prove/encode/inductive_tv.rs`); a capped cone is decided by proof only when every formula of K was read | **yes, past one instance** | P |
| C25 | B2 (Lemma U), B3 | every bound in the printed `--int-range-max` range builds the same system; folding does not depend on `β` | `core/build` (`int_max` sites, `scripts/check-int-bound-sites.py`); `build/preds/atoms.rs::lists_whole_domain`; `cli/src/prove.rs::int_range` | read; reference interpreter on its subset | **yes: `proved` claimed for a bound it does not hold at** | P |
| C26 | H1, H2 | z3 is sound and the printed SMT means the `Expr` | `prove/smt.rs`, `solver.rs` | **Done (9):** H1 tested in CI by a second solver (cvc5 replays every query of the samples' and the corpus's proofs); H2's meaning half A | yes (trust base) | P |
| C27 | H4, B12 | each answer is read for the check that asked it | `solver.rs::Z3::exec`, `read_batch`, `answer`, `Solver::run`, `Solver::check_sat` | **Done (9):** R on every run (numbered markers, one answer per check, no line for a batch that asks none, a failed session refuses every later batch); CI replay rechecks the numbering; z3's output order stays assumed | yes (fails closed on any line out of place) | P, D |

### 1d. Native store and build, TLC

| # | Claim(s) | Fact now read from the code | Rust items | Today | Silent? | Path |
|---|---|---|---|---|---|---|
| C28 | I1 | the build returns `T_β(M)` (semantics.md D1–D13) | `core/build/*`; `moves.rs::initial_states`, `::each_successor` | reference interpreter on a subset, ≤ 20,000 states, CI only; corpus headers | **yes, common mode for every engine** | all |
| C29 | I1 | semantics.md takes which models are well-formed from the code's error list | `diag.rs` | definitional | n/a | all |
| C30 | N2 | the state table inserts and looks a row up correctly | `explore/table.rs`, `arena.rs`, `segments.rs` | **Done (9):** K on the shared table's insert and look-up; R on every growth of either table (`check_grown`); M in debug/`shadow` (`Seen::check_rows`, every row at its index); R on every complete safety run, plain or reduced and not up to symmetry, of at most 2^20 states and 2^24 moves: every initial state and recomputed successor is found, and no state twice, in a hash set built apart from the table (`explore/closure.rs`, [positive-verdicts.md](./positive-verdicts.md) stage 1); a release look-up on any other run stays read | no state skipped (read): a lost row or a missed look-up stores the state again; a duplicate breaks N1's count and T1's | D |
| C31 | N8, N17 | `can_reach` reports the first state in BFS order; output is independent of `RDRA_JOBS` | `reach.rs`, `bfs.rs` | proof / empirical | no (choice of trace only) | D |
| C32 | native.md:848 | `lift_stop` finds a stop whenever one exists | `reduce/lift.rs::lift_stop` | not argued | no (completeness; failure is a fault, not a wrong trace) | D |
| C33 | T1 | no two params of one action that can bind one slot write one variable (`ConflictingEffects` does not enforce it) | `build/mod.rs::Builder::finish`, `Action::slots_written_twice` | **R (1c): build refusal, `ConflictingEffects` (`build/syntax.rs::TransitionSystem::shared_slot_writes`)** | under `--with-tlc` the engines may disagree (`tool_error`); natively the effect order decides | T, D |
| C34 | T1 | the printed module denotes the cone's system (per construct; the reduced step `bits`, `rise_expr` has no argument). TLC's distinct-state count is parsed (`StateModelRan::states`) and printed, but `state_model_disagreements` compares only witnesses and deadlocks | `emit/tla/module.rs::action`, `::effects`, `::bits`, `::rise_expr`; `emit/tla/pred.rs`; `cli/src/verify/state_models.rs` | P-sketch; D; TLC refinement on 21 corpus cones (`emit/tla/refine.rs`); **TV (7b) on state-model cones, reduced or not: TLC's distinct-state count against BFS's (`state_model_disagreements`, `[states]`), from the deadlocks run, or the witnesses run of a module with no `Deadlock_` check up to 1,000 states** | only if both engines are wrong the same way | T |
| C35 | residual risk 1 | `TlaNames` maps native states to TLA+ names injectively and totally | `emit/tla/names.rs::TlaNames`, `::decoder` | test `tla_names_cover_every_slot`; **R (7b): `TlaNames::faults` on every printed module; `verify` prints `error[TlaPrintFault]` and runs no TLC on a faulted one** | could hide a disagreement | T |
| C36 | residual risk 1 | the quotient tables the TLA+ module prints are the `Reduction`'s | `module.rs::reduction`, `Reduction::tla_cells`, `ClassTable` | **R (7b): `emit/tla/tables.rs::faults` reads the printed tables back on every printed module; `verify` prints `error[TlaPrintFault]` and runs no TLC on a faulted one** | could hide a disagreement | T |

## 2. Certificate per point

Each entry gives the kind, what the checker reads, what it shares with the checked code
(this is the residual trust), the failure action, and where it runs, which sets its cost.

**C1, R: `lemma6_faults` in a new `reduce/lemma6hyp.rs`, beside `split_faults`. Done (1b).** It reads
the built `Extended` (`X`'s actions, guards and initial states), each `Fold` (`act`,
`guards`, `t_params`, `key`) and the split's sets. It covers `FoldKey::Param` folds;
node folds (`FoldKey::Linked`) and bit groups stay with C2. It decides, without
`fold_of`'s bookkeeping (`s_keys`, `touched_t`):
`kept_rd`: `pred_reads(g) ⊆ S_v ∪ inputs` for each guard `X` keeps.
`folded_og`: each `fold.guards[i]` is an index into its action's guards.
`folded_names` / `other_names` / `eff_names`: a fresh walker `params_named(&Pred)` /
`params_named(&Effect)` over the AST checks that only `T` params and the key appear in
folded guards, that no other guard names a free `T` param (the link `v[k] = Index(p)` with `p`
the key aside), and that no effect does.
`cover`: every non-role conjunct of an `S_a` action is in `X`'s guards or in a fold.
`eff_s` and `rise_eff`: each effect's value reads (`Effect` operands plus `pred_reads` of
`.when`) lie in `S_v ∪ inputs`.
Initial states: `X`'s initial states are exactly the projections of `C`'s initial states
(`initial_states`, usually few), and each bit's start is `holds` on those states.
It shares `pred_reads` (Kani-proved for depth-1 shapes, T13), `eval` and the AST, but no
`fold_of` code. On failure it returns `Unreduced::Untrusted` and decides the cone
unreduced. It runs once per reduction, at a cost of about zero per state. Classes change:
those A8 fields and the initial-state gap of the Lean model go from read to R. Still read
for A8 after this: `exact` (C2), the syntax tie (C3), node folds and bit groups (C2), the
`cone_params` renumbering, and the nested case (C14).

**C2, R where small, K otherwise.** At reduction time, for each fold whose read
projection (`Fold::reads`, product of the vars' domain sizes × key slots) is at most 2^16
points, enumerate it and compare `holds_fast` with a spec evaluator transcribed from
`Lemma6Hyp.exact` / `holdsB`: enumerate every binding with the key at `c`, require presence for
each must-present `T` param, and evaluate the folded guards with `eval`. Do not reuse
`fold/reference.rs`, which is a twin and not the spec. The checker shares `eval` and
`is_present`. On a mismatch it decides the cone unreduced. The cost is once per fold. A
fold past the limit gets the
widened Kani harnesses (node folds, `<`/`=`/`!=` between columns, 3 `T` params, slot count 3,
a group's disjunction); the check stays read there, and the run says so through a counter
(`RDRA_ISH_SHADOW_STATS`-style).

*Done (5a).* `reduce/exact.rs::TransitionSystem::exact_faults` runs in `reduced_with` after
`lemma6_faults`. For each `FoldKey::Param` fold of `X` whose projection (each value of each
slot of the vars `Fold::reads` names, the other bytes at the cone's first initial state, times
the key's slots) has at most 2^16 points, it walks the points with one state buffer, nothing
kept, and compares `holds_fast` with `holdsB`: the `T` params and their presence rule are
recomputed from the roles and `S_v`, every binding is walked by an odometer with the key at
`c`, and the folded guards are evaluated with `eval`. Each fold of a group must also be keyed
over as many slots as the group's bit var (the width `push_bits` reads). A fault warns and
decides the cone unreduced; a debug or `shadow` build panics with `shadow: exact_faults`. Node
folds and folds past the limit stay read, and `RDRA_ISH_REDUCTION_SHAPE_STATS` counts them
on its `reduction-shape:` line (`exact_enumerated`, `exact_too_large`, `exact_linked`). On
the samples, the domain samples and the corpus at `Bounds::STATES` and `Bounds::VERIFY`, the
top-level attempts enumerate 176 `Param` folds (18,909 points in all), none is too large, and
6 are node folds (`every_fold_bit_meets_lemma_6s_step_a`). The planted bits of
`exact.rs::tests` (key free, presence dropped, any guard, first binding only) and a widened
bit var each fail the check. A release build with the key left at slot 0 in `holds_fast`
warns on clinic-ops and decides that cone unreduced. Kani gained
`a_fold_keyed_by_its_s_row_holds_at_every_operator` (92 s, 9.4 GB) and
`a_node_fold_holds_where_its_row_is_present_and_its_body_holds` (14 s, 1.2 GB, on the body
without the link's `True`: with the conjunction, CBMC unwinds `eval` through every kind of
`Pred` and does not finish in 25 minutes). Each fails on a planted bug: `rest /= n` dropped, and the
row's presence skipped. A harness for three `T` params does not finish in 10 minutes at 2 slots,
so the unit tests alone take that action. No harness takes a slot count of 3 with the `S`
key (CBMC's symbolic execution alone passes ten minutes) or a group's disjunction, which is
`any` over folds the run-time check certifies one by one. Measured at `RDRA_JOBS=1` `verify`, three runs each, stdout and
stderr byte-identical with main: patent-ops 45.16–45.19 → 45.15–45.17 G instructions, max
RSS 187.7–187.8 → 187.6 MB; clinic-ops 141.19–141.23 → 141.18–141.22 G, max RSS 1004.7–1005.2
→ 1005.3–1005.7 MB. Those samples' reductions reach 0 and 1 `Param` folds.

**C3, R and L.** R: `slot_syntax_faults(&TransitionSystem)` at the end of `build`. It
checks that each action is in the grammar `SymActModel.lean` takes: role conjuncts first,
then `og`; every term reads a row of its own entity (`WF`); each `New` param has its
`Create`; each `Earlier` param has a run-mark conjunct (except `Earlier { step: 0 }` in `X`,
which A18 lists and which has to become an explicit grammar case). On failure it is a
`tool_error` for the run, since there is no fallback for the build, or it switches symmetry
and reduction off for the model, which is sound. Cost: once per build. L: dump each
corpus model's actions in that grammar and run a Lean decision procedure for `Built` and
the grammar, with `decide`, as `PartitionCheck.lean` does. In both, the remaining reading is
that `each_successor` executes the syntax as the Lean semantics does. That is C4, C5 and
C28.

*Done (1c), R half.* `build/syntax.rs::TransitionSystem::slot_syntax_faults` runs at the end of
every build (`Builder::finish`) and reads `WF` (`twf`/`pwf`/`ewf`: each slot term's var is a
column or an owner of the row its `At` names, an `At::Bound` counted outermost first where
Lean's `refEnt` counts innermost first; each effect's var is of its param's row; every
param named exists), `Built.new_create`, `Built.earlier_mark` (the literal conjunct
`Cmp(Slot { m, Param(p) }, Eq, Lit(k))` on the param's row with `k` not `m`'s base), and the
roles' `binds_exists` against a transcription of `Rows.cand`. A fault stops the build as a
tool error (`tool error: the built step of …`), so no engine runs, as a restriction fault
does (C11). `Earlier { step: 0 }` in `X` is not checked: `X` is not built by `build`, and the
check reads the built system only; a cone keeps `WF` and `Built` through C11's restriction
check. Still read: that `candidate_slots` filters by role before any guard (the shadow twin of
`each_planned` compares the fast path with it, not it with Lean) and that `each_successor`
executes the syntax as Lean's semantics does (C4, C5, C28). The walk over the samples, the
domain samples and the corpus at two bounds finds no fault.

*Done (6a), L half.* The test `tests/certify.rs::dump_syntax_certificates` writes every
system `every_cone_and_build_passes_its_certificate_on_the_whole_corpus` builds (the samples, the domain samples
and the corpus at `Bounds::STATES` and `Bounds::VERIFY`) as one JSON certificate per line, by
`build/syntax_dump.rs::TransitionSystem::syntax_certificate`: each action's params, guards and
effects in the syntax of `SymActions.lean`, the classes `Group::of` forms with their slot
counts and whether they move, and what `Hyp` reads of the entities and owners. The dump
renames and does not judge: it calls none of `slot_syntax_faults`' helpers, turns
`At::Bound`'s outermost-first count into `refEnt`'s innermost-first one, nests `And` and
`Or`, swaps `Gt` and `Ge`, and decodes an optional owner's `k + 1`; what the syntax has no
form for (an existence or the clock in a slot term or a write, an owner `Transition`, a
negative `Int`) goes to an `outside` list the checker rejects. `lake exe syntax-check`
(`SyntaxCheckMain.lean`) runs `SCert.Data.check` (`SyntaxCert.lean`, no imports) on each, and
`SyntaxCheck.lean::SymAct.Fits.check_sound` proves that a system over any types that fits an
accepted certificate (injective numberings, every field the three predicates read the
certificate's) meets `WF`, `Built` and `Hyp`; `Fits.local_of_check` gives `local_` of its
action model, and `fits_sysOf` shows `Fits` is not vacuous. `scripts/check-lean-syntax.sh`
runs it and plants twelve faults, one per clause (`WF.guards` twice, one of them the bound
order, `WF.effs`, `Built.new_create`, `Built.earlier_mark`, `Hyp.g1` to `Hyp.g4`, `Hyp.g6`, the
well-formed part, `outside`); each is rejected with its clause named.
`scripts/check-lean-certificates.sh` runs it last, in CI's `formal-verify` step, with the
release test binary it has built. Coverage of the whole systems: 121 models, 242 systems, 224 distinct
certificates, 1,598 actions, 1,672 guards, 2,690 effects; 112 certificates have a class that
moves, and 12 guards read an outer quantifier's slot, where the two counting orders differ.
Cost: CI only. The script takes about 7 s once the test binary and the Lean project are built,
and the new Lean files add about 5 s to a cold Lean build. No user run changes. Still read:
the dump's renaming, the semantics (C4, C5, C28), `X` and the groups `G_T` and `H`. The
cones' own groups, the checks outside guards and `Group::apply` are C17 (6b).

**C4, R per write (Done, 3a).** `each_successor` gets the successor only as an
`explore/successor.rs::Successor`. Its state is a private field, so the effects can write it
only through `Successor::set` and `::fork`. Each of those checks the target byte
(`offset + slot`) against the action's bytes of `action_writes` (`Plan::writes`, one `bool`
per state byte per action, kept in every build) before it writes. A byte outside them stops
the run as a tool error that names the action and the var (`tool error: a step of … changes
…, which action_writes leaves out`). A debug or `shadow` build panics with `shadow:` first.
The check catches:

- a write to a var `action_writes` misses;
- a slot past its var's last that lands on a byte the action does not write;
- a write past the state's end;
- a write that leaves an unwritten byte's value as it was.

A slot overrun onto another byte of `action_writes` passes. The step then still changes only
`Wr(a)`, which is all that A1 and B6 take. Its value is C5's and C28's concern. A debug or
`shadow` build also keeps the whole-state check: `check_writes` compares every whole step
with the same bytes (`Twin::Writes`).

Compared with a whole-state check, three facts stay read:

- `Successor::start` copies `s` into the successor;
- `Successor`'s own methods write only the bytes they check (under 100 lines, no `unsafe`);
- what the caller's `found` does with the successor after the hand-off (canonicalization in
  `moves_of_into`) is not a step write.

That `each_successor` has no other writable handle is structural. It holds no `&mut State`,
and it cannot reach `found` (a private field of `Successor`) or the scratch state (borrowed by
`Successor`). `s` is a `&StateSlice`, and `moves.rs` has no `unsafe`. A direct write to
`next.next.0` or a call to `next.found` in `each_successor` does not compile (E0616). Every
edge of a run comes through `each_raw_move`. `scan_guards` reads its successors through the
same `Successor`.

Planted faults: a `Create` that also writes a column is caught as a release tool error and as
a debug `shadow:` panic. So are a slot past the existence var's last and a slot past the
state's end. The direct write does not compile. The tests are
`successor.rs::tests::a_write_is_caught_exactly_when_its_action_does_not_write_the_cell`
(every var and slot, one past each var, and past the end, on order.rdra and ec-site),
`::a_choice_is_held_to_the_cells_its_action_writes`, and
`tests/cone.rs::a_run_stops_at_a_write_action_writes_misses` (a planted `action_writes`
writer stops a run, in debug and release).

*Measured.* The measurement used release builds of main and the branch, `RDRA_JOBS=1`, and
`verify` at the default bounds. There were 3 interleaved runs each. Stdout and stderr were
byte-identical.

| Sample | Instructions, main | Instructions, per-write C4 | Max RSS median, main → C4 |
|---|---|---|---|
| patent-ops | 45.28–45.29 G | 45.46–45.48 G (+0.41%) | 187.9 → 187.7 MB |
| clinic-ops | 140.64–140.74 G | 141.08–141.15 G (+0.31%) | 1006.3 → 1004.5 MB |

That is about 31 instructions per step on patent-ops and 12 on clinic-ops, against the 6.1 M
and 36.4 M steps below. The cost grows with the effects a step applies, not with the state's
width.

*The whole-state form, measured over budget and not used.* That form checks every successor
in `each_raw_move`, after `holds`: `(s ^ next) & !mask` must be zero word by word. It needs
no reading of `Successor`. The measurement setup was the same as above.

| Sample | Steps checked | Mean width | Instructions, main | Instructions, whole-state | Max RSS median, main → whole-state |
|---|---|---|---|---|---|
| patent-ops | 6.1 M | 44 B | 45.08–45.11 G | 45.76 G (+1.45%) | 191.7 → 190.7 MB |
| clinic-ops | 36.4 M | 40.5 B | 141.23–141.31 G | 144.14–144.19 G (+2.05%) | 1008.4 → 1007.7 MB |

It costs about 66–78 instructions per step, against about 7,300 (patent-ops) and 3,900
(clinic-ops) per step for the whole run. That count includes the mask's code-shape effect. A
build that keeps the word mask but never calls the check already retires +0.6% on
patent-ops. That share moves by ±0.4% with how the mask is stored. The other variants
measured on patent-ops:

| Variant | patent-ops |
|---|---|
| 8-byte words, partial last word copied | +2.5% |
| 8-byte words, overlapping last word | +1.7% |
| 16-byte words, overlapping last word | +1.45% |
| 16-byte words, masks in an array beside the plans | +2.0% |

A tighter loop saves perhaps 20 instructions a step, about 0.3%, and does not bring the cost
under 1%. Its implementation and tests are on the branch `cert/phase-3a-release-check`.

**C5, not certifiable at run time.** The functional dependence on `Rd ∪ Wr` needs two
states that agree on `Rd ∪ Wr` and differ elsewhere. C28's independent step comparison
covers it on its subset. Otherwise it stays read, with the note that C3 plus a Lean
semantics of the slot syntax would derive it.

**C6, R in `hypotheses.rs`.** `rise_faults` already walks each explored `T` step of the
reduced run and its input bytes before and after. Add: every changed input byte moves to a
value reachable from the old one in that var's write graph (`monotone_vars`' graph,
recomputed as `split_faults` does). The cost is per rise edge, which is already visited.
`acyclic`: have it return a topological order of the write graph (self-loops aside) as a
witness, and check that every edge respects it. That is linear and once per split. The
Lean join of `Monotone.lean` to the action model is separate Lean work, not a certificate.
**Done (5b).** As built: `split.rs::write_graphs` holds the graph `monotone_vars` tests;
`acyclic` returns the reversed post-order of its depth-first search, and `split_faults`
holds it to `split.rs::respects` for every input (`Clause::Order`). `Extended::input_graphs`
keeps each raw input's graph in the cone, and the cache key holds it too. `rise_faults`
reads both ends of every rise edge when `X` has a raw input, not the representatives'
alone, and checks that each raw byte that changes moves along an edge of its graph, which
is `succ_covers`' conclusion (`Hypothesis::Monotone`); a missing graph is a fault, not a
skipped check. Either fault decides the cone unreduced with a warning, and a debug or
`shadow` build panics. Planted: `writes_from_base` (every write read as starting from base,
so a var set both ways is an input and a rise lowers it) and `acyclic_cycles` (a depth-first
search blind to a cycle), each caught; with each check disabled, its test fails. What the
check walks: on samples and corpus at `Bounds::STATES` (the walk of
`every_quotient_passes_the_checks_of_its_hypotheses`), 10,547 rise edges, 499 of them with
raw inputs, 137 raw bytes moved; at default `verify`, patent-ops reaches no rise edge, clinic-ops
1,401 rise edges in 2 quotients, 465 with raw inputs, 465 bytes moved, and the engine corpus
(`RDRA_JOBS=4`, no case near its 60 s cap) 23,521 rise edges in 13 quotients, 12,729 with raw inputs, 7,586 bytes moved; no fault.
Measured at `RDRA_JOBS=1` `verify`, five interleaved runs each on a quiet machine, stdout
and stderr byte-identical with main: patent-ops 84.26–84.29 → 84.23–84.26 G instructions
(−0.04%), max RSS median 196.8 → 196.7 MB (196.1–202.6 and 196.2–204.7); clinic-ops
245.82–245.88 → 245.58–245.64 G (−0.1%), max RSS median 1002.8 → 995.3 MB. Both are within
the run-to-run spread (patent-ops reaches no rise edge,
so its difference is code layout). Not covered: `Pre` itself, the bit slots (no write graph),
silent steps (which write no input), an unobserved `S` (not explored), and `s_cycles`, which
reads `monotone_vars` of `X` without the witness (A15, C14).

**C7, R. Done (1b).** Run `partition/reference.rs::stable` on the sweeps' partition too when the
fast one falls back. If that fails, the cone is unreduced. This runs only on the fallback
path, so it costs about zero. For `stuttering_blocks`, check that the marked set is closed
under the sweep's two rules. That is linear, and it is enough if the certificate needs only
closure. Whether `Sweep.Marked` must be the least such set is to be confirmed in
`Sweep.lean`; if it must, leastness stays read.

**C8, R. Done (1b).** Two clauses in `split_faults`: no var that `is_counted` marks is an input (a
new `Clause::Counter`), and every raiser and handler of a counted mark is in `T_a`. Free.

**C9, TV and R, on counterexamples only. Done (1a).** `free_triggers` re-derived: for each step of
the trace, test `action_reads(a) ∩ marks ⊄ cone.vars` directly from the action, not from
the cone's bookkeeping, and require equality with `free_triggers`' list. Promote the
`debug_assert!`s of `targets.rs::recheck_on` and `cone.rs::exact_target_cone` to checks
that make the violation a `tool_error`. The cost applies only to cones with a candidate
counterexample. This closes the main silent path to a wrong `violated`. N11's shared lasso
code (C20) and A24's cap-stopped counterexamples are the others.
As built (`core/vouch.rs`): the free triggers are read again off each step's guards with
`pred_reads`, not through `action_reads`, which goes through `mark_reads`, the code the
list is built from. A mismatch, or a step whose action the system lacks, adds what the list
lacks, so the trace stays a candidate and `recheck_on` decides it (fallback); the run warns.
`exact_target_cone` falls back to the whole system when its cone leaves a mark out or frees
slots; an exact round whose counterexample is not vouched for is `Recheck::Fault`, a
`TraceFault` (`LassoFault::Unvouched`), so the cone's verdict is `tool_error`. Each fault
panics with `shadow:` in a debug or `shadow` build.

**C10, R. Done (1a).** In `ComponentRun::lifted_path`, check that the lifted path's first state is in
`initial_states` of the unreduced cone (enumerate it, or test it against the init
predicate). A failure is a `ReplayError`. This runs only on counterexamples.
As built: the check sits at the reduced exit of `reduce/lift.rs::lift`, so every caller
(`ComponentRun::lifted_path`, TLC replays, `lift_cycle`, the orbit traces, the inner lift)
goes through it. `vouch.rs::is_unreduced_initial` tests the state against the initial-state
definition and enumerates nothing. A failure is `ReplayError::NotInitial`; in `lift_cycle`
it makes the reduced lasso spurious, and the property is decided unreduced.
Measured for 1a (release builds of main and the branch in one target directory,
`RDRA_JOBS=1`, `verify` at the default bounds; stdout, stderr and the TLA+ output
byte-identical): patent-ops 45.13–45.14 → 45.07–45.08 G instructions retired, max RSS
187.6–187.8 → 187.4–187.6 MB (3 runs each); clinic-ops 141.35–141.39 → 141.22–141.29 G,
max RSS 993–999 MB (median 998) → 995–1007 MB (median 996) (5 runs each, interleaved).
Neither sample has a counterexample, so the checks run only in `lift` and
`exact_target_cone`.

**C11, TV.** Check the invariant Theorem A1 needs, not minimality:
`cone_faults(system, cone)` checks two things on the restricted system that `restrict_to`
returns. (1) Every action of the whole system that writes a var of the cone (by
`action_writes`) is kept. (2) Every guard and effect that the restricted system keeps reads
only vars the cone holds. Guards on a left-out latch must be gone; that is the documented
exception, and the havoc of dropped guards only adds steps. Existence vars that join without
their columns pass (2), because no kept term reads those columns. This needs no re-derivation
of the latch rule, so the cone's choices stay free and only the superset property is
certified. For an exact cone (`exact_target_cone`), also check (3): no guard was dropped.
It shares `action_reads` / `action_writes`, which C4 and the `pred_reads` Kani harness
certify. On failure the run uses the whole system or reports a `tool_error`. It runs once per
cone. Confirm (2) against `restrict_to`'s havoc of freed slots (A28) before writing it.

*Done (1c).* Two checks, in `cone_check.rs`. `cone_faults` runs in `target_cone`,
`property_cone` and `exact_target_cone`: `σ ⊆ W`, Definition 1's (C1)–(C4) from `plain_reads`,
`mark_reads`, `copy_reads`, `action_writes`, `existences` (closure, not the least fixpoint),
and the exactness each use needs (no left-out mark for an entity's and a `can_reach`'s cone,
no freed entity for a `can_reach`'s; an exact cone's exactness is C9's
`vouch.rs::certified_exact`, which runs after this check). A fault
returns the cone of every var with the same `K`: it is closed and exact, so the verdict is
the whole system's, at a cost in states only, with a warning (a debug or `shadow` build
panics). `restriction_faults` runs in every `restrict_to` (every cone a run reads comes
through it) and states (1) and (2) in the whole system's ids, since in the restricted
system's ids (2) is vacuous: the kept actions are exactly `A_W` (matched through `Remap::act`
and `Action::source`), each keeps exactly its effects on `W`, and drops only a copy guard with
`τ ∉ W`, a left-out mark's `Raised` guard, `Triggered` param and the guards naming it, and a
freed entity's `New` param; the restriction holds `|W|` vars and no stub. `restrict_to`'s
havoc of freed slots fits as follows: with `havoc` on, a dropped `New` param is not among the
params whose guards go; it leaves with its `Create` (which writes the existence outside `W`),
and closure leaves no guard of `A_W` that reads its row but a copy into it (whose target is
outside `W`). So the freed slot only adds steps (the entity never runs out), which A2 allows
and A28 bounds, and `cone_frees_slots` reports it. A restriction fault has no fallback (the
caller pairs `cone.vars` with the system's layout), so it stops the run as a tool error. (3),
"no guard dropped" for an exact cone, is the exactness clause: with no left-out mark and no
freed entity the only drop left is a copy guard, which Lemma 3 (iv) allows. The cones
`recheck_on` builds between its first and its exact round (`targets.rs`) are certified only
by the restriction check. Cost: once per cone and per restriction, no per-state work.

**C12, mostly not certifiable.** The ladder's soundness is a case analysis over verdicts.
Partial R: each property cone passes C11 against `property_seed`. The order of the runs stays
argued. A Lean model of the staging table, a small finite case split, would make it M.

**C13, C29, C31, C32: no certificate.** C13 is a performance knob (A14 is
covered by 5(e)). C29 is a definition. C31 and C32 affect only which trace is printed, or completeness.

**C18, M. Done (6a).** `SymFix.lean::SymAct.Sys.hyp_fix`: if `S` meets `Hyp`, so does `S.fix m`,
`S` with `moves` replaced by any `m` that lets move only classes `S` lets move. Each clause of
(G1)–(G4) that a class breaks holds once the class does not move, and (G6) does not read
`moves`.

**C14, not feasible as a certificate.** A run-time check would need the unreduced `C`,
which the reduction exists to avoid. What remains is Lean work (the nested induction) and
the corpus's `C ⇒ R` TLC refinement. An option for the owner: a policy knob that turns
off nested reductions and runs up to `H` in a "certified" mode.

**C15, R. Done (1b).** On a cache hit, compare `Extended::rebuild`'s system digest with one stored at
`Extended::of` time (one `u64` per entry). In `restrict_to`, assert that keeping `Tick`
keeps `now`, statically. Free.
As built for 1b: `lemma6_faults` also checks `FoldSpec.not_new` and `no_next`, that `X` keeps
the clock with a tick, and ties `cover` to `X` by counting each action's params and guards
against the restriction's rule, recomputed. C7's fallback is certified by `stable` and by
`marking_splits_nothing`, a marking by `Marked`'s rules alone (`b2_of_marking`); the main
path's partition gets that second marking in debug and `shadow` builds only, since it costs
a second sweep. C15's digest is taken in `reduced_with` and compared in
`Extended::rebuild_checked`, which `lift` and `class_table` call; `rebuild` sorts the folds
by action, the split's order. Measured for 1b (release builds, `RDRA_JOBS=1`, `verify` at
the default bounds; stdout and stderr byte-identical with main): patent-ops 45.07–45.14 →
45.27–45.31 G instructions retired, max RSS 187.5–191.7 → 187.5–192.3 MB; clinic-ops
141.25 → 141.38–141.46 G, max RSS 997 → 994–1011 MB. The checks themselves, run 100 times
over per call: `lemma6_faults` costs 1.4 M (patent-ops, 20 calls) and 2.0 M (clinic-ops)
instructions per `verify`, the digest under 0.4 M. The rest of the difference is code
layout: a build of the branch with both calls removed retired 44.90–44.96 G on patent-ops,
below main. Neither sample lifts a reduced trace, so `rebuild_checked` does not run there.

**C16, R, gated on measurement.** After each `Canon::canonical`, check that
`Group::apply(perm, s) == out` and that `perm` respects the classes (moves only movable
slots, maps each class to itself). This proves membership in the orbit on the run's own
states. It costs O(width) per canonicalization, plus one scratch buffer per worker and no
per-state memory. A failure is a `tool_error` for the cone, or the cone is rerun without
symmetry. The other half of A21's reading, that the result is a function of the state, stays
read: `Canon` reuses scratch between calls. Add a K harness that calls `canonical` twice on
one state with the scratch left dirty by a different state in between, on 2+2 slots, with
the cut forced, and one for invariance (T13's gap). Invariance affects state counts only.
As built for 3b: every `Canon::canonical`, in every build, checks that its permutation is an
element of `G_s` (`canon.rs::perm_fault`: a permutation of each class's slots that fixes the
classes left out and every absent row), O(slots) per call. The image clause, that the form is
`Group::apply` of that permutation, runs in debug and `shadow` builds only
(`::member_fault`): the search writes the form with `apply` as its last step. A fault stores
the state as itself, a member of its orbit, counted as cut, with one warning per process (a
debug or `shadow` build panics), which A21 already covers. That is neither a `tool_error`
nor a rerun. A planted fault per clause is caught
(`symmetry/tests.rs::a_planted_canonical_form_fails_the_membership_clause_it_breaks`).
Measured (release builds, `RDRA_JOBS=1`, `verify` at the default bounds, which are the
`// expect` headers' flags; stdout and stderr byte-identical with main). No sample sets
`symmetry` in its `rdra.toml`, so only `--symmetry always` (CI's `shadow` job) canonicalizes.
With it, patent-ops goes from 74.53–74.57 to 75.07–75.10 G instructions retired (+0.7%) and
clinic-ops from 223.36–223.40 to 224.68–224.75 G (+0.6%). Without it, which makes no call,
patent-ops goes from 74.77 to 75.23–75.26 G and clinic-ops from 223.90–223.94 to
225.21–225.23 G (+0.6%): nearly all of the difference is code layout, and the check itself
is under 0.1%. Max RSS stays in the run-to-run spread: patent-ops 195.1–196.0 MB,
clinic-ops 995–1010 MB on both. An earlier form that checked the image in release builds too
cost +1.6% on patent-ops and +1.0% on clinic-ops, about 0.8% of it the image clause itself,
so the image clause is not in release builds. The K
harnesses were not shipped. On the 2+2 layout, a harness over one `canonical` call on any
state did not finish CBMC's symbolic execution in 3 minutes. On 2+1 slots it did not finish
in 2 minutes, with the placements memo filled in advance and the standard sorts replaced by
insertion sorts. Each two-call harness ran past 15 minutes. CBMC unwinds every loop whose
trip count depends on the state bytes (the tie walk in `split`, the sorts, `factorial`'s
range) to its bound at every nesting level. The `kani` job has 45 minutes for every harness.
So "a function of the state" and invariance stay read from the code, as A21 and T13 say.

**C17, L, plus an R re-check written from the definitions.** L: dump each corpus cone's
group, actions and checks in the slot grammar, and run `SymCheck.lean`, a decidable (G1)–(G6)
checker proved to imply `a18_holds_iff`'s hypotheses. R: a second (G1)–(G6) pass written
from cones.md's definitions. It is a twin of `scan`, so label it as one, but it is written
against the spec text. A failure removes the class from the group, which is sound.

*Done (6b).* R: `explore/symmetry/spec.rs::faults` runs once per group, at the end of
`Group::leaving_out` (so for `Group::of`, `G_T` included, and `Group::fixing`), in every
build. It is written from cones.md's list of (G1)–(G4) and (G6) and shares no helper with
`breaks.rs`. It reads every guard, effect and start, and (G1) on every invariant, premise,
`after` assertion, property predicate and `can_reach` predicate, against the classes the
group lets move. It asks only that a class that moves meets every clause, so it passes the
groups that leave out more than the scan (`JointTooLarge`, `Reduced`, `Observed`). On a
fault a debug or `shadow` build panics with `shadow: Group::of: (G…) …`, and a release build
lets no class move and warns once per process. `shadow` counts it as `Twin::GroupSpec`. A
test or `shadow` run that drops a rule on purpose (`dropped`) skips it. L: the dump
(`dump_syntax_certificates`) also writes every cone of each system that `cones` lists,
restricted as `restrict_to` restricts it, with its own group. Each certificate also holds the
predicates outside guards (`checks`), the state's layout and eight `Group::apply` samples
(four states drawn from the vars' domains, each under a drawn permutation of every class and
under the rotation of every class by one slot). `syntax-check` decides `checkGroup` beside
`check`. `SymCheck.lean::SymAct.Fits.check_inv` shows that an accepted check keeps its value
under every `g ∈ G_s` wherever its rows are not absent. `SymCheck.lean::SymAct.act_tie` shows
that an accepted sample's image is `act g` of its state through the layout.
`SymDepth.lean::Sym.quotient_depth` and `SymAct.Sys.a18_depth` give least depth. Coverage:
2,338 systems and cones, 792 distinct certificates (556 of cones), 8,374 actions, 5,443 checks
(6 left out as `unchecked`: presence goals, which read an existence), 6,336 samples; every
certificate is accepted. No class of more than one slot is left out in any of them, so the
scan's rules are not exercised by this dump; the planted faults stand in. Sixteen plants are
rejected, each naming its clause: the twelve of 6a plus `act`, `layout`, `checks.wf` and
`checks.g1`. Hand plants, reverted:
- breaks.rs not leaving out `OrderedId`: `ordered_id_has_a_witness` panics with
  `shadow: Group::of: (G1) a guard of Turn compares a row of a class that moves by Lt …`;
- `Group::apply` relabelling an absent row's owner: 181 of 792 certificates rejected, each
  with `[act]` alone;
- `triggers` without its presence gate: caught by `g6.rs`
  (`PaidPromotes's trigger at [0, 0] …`), not by the checker or the R pass, since the gates are
  evaluator behaviour no syntax shows.

The unit tests: each `*_has_a_witness` asserts that, with its rule dropped, `spec::faults`
names the clause (G1, G2, G3, G4 or G6) and the fallback lets no class move.
`the_check_of_the_hypotheses_reads_invariants` covers (G1) on an invariant.

Cost: measured at `RDRA_JOBS=1`, release builds, main at 688e2e58 (whose release code is
1a0e8645's: the commits between add test code only), stdout byte-identical on
every run:

| Run | main (G instr) | branch (G instr) | max RSS main / branch (MB) |
|---|---|---|---|
| patent-ops `verify` | 84.22–84.26 (5 runs) | 84.20–84.24 (5) | 196.1–199.1 / 195.9–202.5 |
| patent-ops `--symmetry always` | 84.46–84.49 (2) | 84.43–84.46 (2) | 198.4–201.0 / 197.4–207.3 |
| clinic-ops `verify` | 245.62–245.66 (2) | 245.55–245.60 (2) | 994.8–997.1 / 997.7–1008.2 |
| clinic-ops `--symmetry always` | 245.17–245.27 (5) | 245.17–245.21 (5) | 994.7–996.3 / 996.2–1009.7 |

So instructions change by −0.03% to 0%, under the 1% budget. A default `verify` builds no
group (`symmetry == Never` short-circuits `symmetric()`), so its changes are code layout. Max
RSS on clinic-ops runs higher on the branch binary in the default runs too, which make no
call to the pass. One binary with the pass switched off by a temporary variable gave
997.8–1007.0 MB with it off and 1000.4–1007.5 MB with it on (3 runs each,
245.22–245.28 G and 245.24–245.31 G instructions). So the binary's layout, not the pass, moves
RSS, and the pass keeps it within its spread.
Lean side: the script takes about 7 s once the test binary and the Lean project are built.
`SymCheck.lean` and `SymDepth.lean` take 0.3 s and 0.2 s of a cold build. The dump is 2.4 MB.

As built, against the paragraph above:
- `check_inv` does not discharge `a18_holds_iff`'s hypothesis. It gives each check's
  invariance at a binding where its rows are not absent. That the evaluators read checks only
  there, and that an invariant is the conjunction over those bindings, stay read.
- On a fault, release lets no class move. It does not remove only the class.
- `unchanged` columns and the 6 `unchecked` predicates are not in `checks`.
- `act_tie` covers the samples, not every state. Nothing is proved about `permOk`, the
  check that gives the sample a model permutation.
- `G_T`, `H` and `X` are not dumped; the R pass covers their groups on each run.
- The least depth is proved of the quotient. That `bfs.rs` stores it by depth is read.

**C19, W, the core item.** `avoid` (`explore/liveness.rs`) already holds `comp` per state,
`in_n`, `stops` and `toward`. `Adjacency::components` numbers components "in the order they
close (a component comes before every component that reaches it)"; its test asserts sinks
first. So every edge goes from a number to one no larger. `liveness_search` then takes, per
binding, the first state with `toward != NONE`, `triggers` and the cause. A linear checker in
a new `explore/liveness/certify.rs`, run after each `avoid` call whose binding finds no start,
checks five things:
1. For every edge inside `N` (re-derived from `holds_bound(goal)` on both ends):
   `comp[from] >= comp[to]`. Then every cycle of `N` lies inside one computed component,
   whatever Tarjan did. A component coarser than an SCC can only add a fair cycle, which the
   lasso replay rejects.
2. Recompute `size`, `open` (from `expanded`, which is N10's cut), `always` (from
   `fair.enabled`) and `taken` (from the edges, `e.from != e.to`, the same component) in
   fresh code, then `fair_cycle`, and compare. Otherwise the check reuses the arrays it is
   meant to check. This needs transient arrays per component, which `avoid` already
   allocates; free them before the next binding so peak RSS stays the same.
3. Every stop is recomputed from the stop rule, and every state of a fair component has
   `toward != NONE`.
4. Closure of the backward walk: for every edge `from → to` inside `N`, if
   `toward[to] != NONE` then `toward[from] != NONE`. One pass over the edges.
5. No state has `toward != NONE ∧ triggers ∧ cause`.
`ok` then follows from the Lean criterion (`Search.lean`) on the recorded graph. The checker
shares `holds_bound`, `triggers`, `fair_instance`, `fair.enabled` and the edge list. A
failure is a `tool_error`. The cost is O(V+E) per binding that finds no start. Estimating it
against `avoid`'s own passes (the adjacency build, Tarjan, `taken`, the BFS) is part of
phase 4's measurement. N9, N10 and the plain search's code move from read to W, and so does
A23's search code with 4b.

4a implements the plain half in `explore/liveness/certify.rs::ComponentRun::search_faults`, with
the stop check split from the end check: six clauses (`Order`, `FairComponent`, `Stop`, `End`,
`Closure`, `Start`), each caught on a planted witness in its tests. It runs on the plain search
and on the reduced search with looping classes, until a binding finds a start. Its main cost is
the second evaluation of the goal per state (`holds_bound`).

4b implements the orbit half in `explore/orbit/liveness/certify.rs::Product::search_faults`.
The orbit search (`Product::search`) has the plain one's shape on (stored state, binding)
pairs: one search for all bindings, pair edges through each edge's permutation (`is_real`,
the binding and instance tables of `Product::new`), and fair flags by union-find over thread
pieces. The checker runs once per call that finds no start, with eight clauses: the six of 4a
on pairs, `Moved` (the binding and instance tables are what each permutation does, by
`Group::map_slot`), and `Strong` (a component of more than one pair whose flag is off is
strongly connected, by a walk forward and one backward inside it). `Strong` is needed because
the criterion of the pieces is not monotone in the component, as N9's flag is: a coarser set
can hold an uncovered piece of another component. The fair flag is recomputed with union-find
over all threads of a component at once and the inverse of the instance table for the third
mark. Each clause is caught on a planted witness in its tests, and on a planted fault in the
search code (`orbit_fair_components` stays as a test). The plan's check of π per edge by
`Group::apply(π, t)` against the stored target is not in it: it needs the concrete successor
`t`, so a second expansion of every stored state. π
stays checked at canonicalization (`perm_fault`, 3b), on the edges of a counterexample by the
lasso lift, and on every edge by `Twin::OrbitLiveness`.

**C20, TV on counterexamples.** Validate each printed lasso and trace with an independent
evaluator, the reference interpreter of C28 linked into the binary for models in its subset.
It costs only on counterexamples. Outside the subset it stays as today (R, shared).

*Done (8a).* A build at the whole scope with no error and no clock attaches the reference it
read of the model to the system (`TransitionSystem::reference`), and `restrict_to` hands it
to every cone. `refcheck.rs::TransitionSystem::path_fault` holds a path to it: the first state
decodes to the reference's initial state, and each step, and a lasso's back edge, is a step
the reference takes from the step before, on a cone after projecting the reference's states
onto it (a column the cone leaves out reads its base value, an entity it leaves out its
initial rows; the cone is closed, so a reference step from a projected state, projected, is
the cone's step). `::violation_fault` holds an invariant's last state to the reference's rule
of that name. `trace.rs::replay` calls the first on every path it replays, so on every
native trace (through `orbit::replays`, before the lift), every TLC trace and every lasso
prefix, and `lasso.rs::replay_lasso` on the back edge; `ComponentRun::trace_violations` and
its symmetry twin call the second. A fault is `ReplayError::Reference`, so the finding is a
`TraceFault` or `LiftFault` and the run a tool error, and a debug or `shadow` build panics
with `shadow:` unless a test planted it. A reduced system is not checked: its states are
representatives. The reference evaluates no temporal formula and no fairness, so of a lasso
only the steps are checked; `explain_property` stays the only check that it fails the
formula. Planted faults: a guard dropped on a step at depth 3 makes the safety trace a
`LiftFault` and the liveness lasso through it a `LassoFault`, and a negated invariant makes
the violation's last state one the reference's rule holds on
(`tests/reference/plants.rs`). Costs only on counterexamples.

**C21, R, gated on measurement. Done (4b) on the initial states and the lasso states.** On
orbit runs, for each stored state `s` that is the canonical form of a successor `t`, check
that `holds_bound(goal, t, b) == holds_bound(goal, s, π(b))` and the same for the trigger. 4b
checks it on every initial state against its canonical form (`Product::initial_faults`: the
trigger for every binding, the cause and the goal where the trigger holds, since (LiveEqui)
grants the goal only on `after(b)`), and on every state of a lifted lasso from its start
against its pair's stored state under the `τ` the lift carries, with one concrete binding
along it (`Product::lasso_faults`). A fault is `LassoFault::Equivariance`, a tool error. The
full check per edge needs each edge's concrete successor, so like π per edge it costs a second
expansion of every stored state, and is not made.

**C22, TV, every proof. Done (2a).** (`prove/encode/compare_tv.rs`,
`prove/smt/eval.rs`; claim B1 has the details). It runs on every proof that proves a rule, over
the comparisons of the rules, all candidate lemmas and the guards. The literal encoding is
`encode.rs::value_term`, shared by `Enc::value` and `Enc::compare`; a fault is
`Unproved::Uncertified` on every rule and a `tool_error`.
The plan as written: `Enc::compare` (`encode.rs:687`) takes operands
`Op::Var(sym, domain)`, `Op::Num`, `Op::Lit`, `Op::Row` and builds `eq`, `not`, `and`, `or`,
`smt::sub`, ordering and integer and Boolean literals, with a nullable Int as `v = 0` for null
and `v - 1` for the number. A ground evaluator `smt/eval.rs` for that fragment, after the
symbols are substituted with integers, is about 150 lines and is trusted. For each distinct
`(op, lhs operand kind and domain, rhs ...)` the model uses, enumerate every value pair at the
run's bound, nulls included (≤ 257² points). Encode each value as `Enc` encodes it (one
function, `value_term`, shared with `Enc`, which is the residual trust), and require
`eval(Enc::compare(..)) == expr::compare(..)`. This takes milliseconds. A failure makes the
prover output `tool_error`. B1's "tied by reading" goes to TV for comparisons.

**C23, W/TV, every proof, bounded. Done (7a).** (`prove/encode/step_tv.rs::step_faults`,
called from `prove/mod.rs::certify`; claim B1 and z3.md, "The encoding against the native
steps"). The system is the mining twin, or the run's own when it has one instance. The commands
are the ones the proof sent z3, built as data (`Enc::declaration_terms`, `::initial_terms`,
`::step_terms`) and printed from it. The evaluator is the C22 one, extended with function
application, `let`, and quantifiers over an entity's slots and `nil` (`smt/eval.rs::eval_in`),
not z3. The checks: every initial state of the twin satisfies `Decl` and `Init`, every state
expanded satisfies `Decl`, and every move the native step makes from one, with values found
for the fresh constants (the successor's cell first, then the var's domain; the search is
untrusted), gives the successor that `Step_a`'s functions define on every row and satisfies
its asserts. A function equal to the var's own pre-state function is compared byte for byte.
The twin's graph is not small: it passes a million states on clinic-ops. So the search stops
expanding at 20,000 checked moves (`MOVE_CAP`) and takes next the state found by the action
with the fewest checked moves. Breadth first over 2,000 states (25,769 moves) left 42 of
clinic-ops' 90 actions without a move; this order leaves none on clinic-ops, insurance-claim-ops and
patent-ops, 3 of 51 on food-permit-ops and 27 of 61 on oidc-auth. Under
`RDRA_ISH_CHECK_LEMMAS=1` (core tests, `prove_cli`, and CI's `verify-samples.sh --with-tlc`
step) the cap is 1,000,000 moves (`DEEP_MOVE_CAP`): oidc-auth then leaves 12, food-permit-ops
the same 3. Its unmoved count fell at every cap measured (27, 22, 20, 19, 18, 12 at 20k, 50k,
100k, 200k, 500k, 1M), food-permit-ops' at none, so 1M is the bound. It costs 1.5 s on
food-permit-ops and 2.4 s on oidc-auth at `RDRA_JOBS=1`, about 11 s over all the samples'
runs, with stdout byte-identical; users' runs keep 20,000. The check certifies
over-approximation on the moves it checks only. At more instances, past the cap, and for an
action with no move, it stays P-sketch. Nothing is printed about that: stdout does not change,
and the docs carry the scope. One planted narrowing per clause is caught
(`step_tv.rs::tests`, and `tests/prove.rs::a_narrowed_step_proves_nothing` under z3).

Its cost, `verify` at the `// expect` header flags of every verify-samples run (43 runs,
TLC off), `RDRA_JOBS=1`, release builds, main → branch: 1433.4 → 1440.8 G instructions in
total (+0.5%). On the large runs, two runs each: clinic-ops 244.74–244.80 → 245.81–245.83 G
(+0.4%), patent-ops 83.06–83.09 → 84.22 G (+1.4%), food-permit-ops 290.73–290.75 →
291.59–291.61 G (+0.3%), insurance-claim-ops 665.05–665.07 → 666.86 G (+0.3%), oidc-auth
`--instance-count 1 --prove --deny-undecided` 81.72–81.75 → 83.03–83.04 G (+1.6%), oidc-auth
`--deny-undecided --entity …` 65.35–65.36 → 66.60–66.62 G (+1.9%). The small samples add
0 to 3% (ec-site 15 M instructions, +7%). Wall time and max RSS are within the run-to-run
spread, stdout is byte-identical on all 43 runs, and the SMT-LIB transcript
(`examples/prove_transcript.rs`) is byte-identical on four roots. With breadth-first order
and a cap of 20,000 states the same check cost +8% on clinic-ops and +18% on oidc-auth.

**C24, W, narrow. Done (2a), on users' runs since stage 4 of
[positive-verdicts.md](./positive-verdicts.md).** (`prove/explored.rs`,
`prove/encode/step_tv.rs`; claim B16 and z3.md, "The kept lemmas on explored states"). The
check now holds the whole kept set K, the proved rules as well as the kept lemmas, and runs on
every proof, `RDRA_ISH_CHECK_LEMMAS` or not. Natively, it reads the states the miner's runs
stored, which `mine.rs::mine` now hands over instead of dropping (only the packed states and
the cone's system, not the edges: 2.7 MB on oidc-auth at one instance, 5.3 MB on patent-ops,
7.2 MB on insurance-claim-ops, 11 MB on clinic-ops, held from the mining to the end of the
rounds and not charged to `Caps::memory`), so no cone runs again. Each formula is read on one
run at the run's bounds and one on the twin whose cone holds its vars, up to 2^22 evaluations
(`explored::KEPT_EVALS`). A cone that leaves a raised mark out is not read. The formulas are in
the whole system's ids and are remapped per cone (`Remap::pred`). Through the encoding, each
formula as `Enc::holds` writes it is evaluated by `eval_in` on every state the one-instance
step check reaches, up to 2^18 evaluations (`encode::KEPT_STEP_EVALS`). A formula that fails is
a fault (`Proof::fault`). What the two read is `Proof::held`, and `decided_by_proof` decides a
capped cone only when every formula of K was read on some state; otherwise the cone stays
`not decided` and its line says why. Cost, measured without z3 on K's upper bound (every rule,
every built-in helper and every mined candidate that holds on the states, as Houdini would
leave them at most; release build, 4 threads): 448 to 646 formulas; the native check 65 to
280 ms at its cap, and the evaluations through the encoding 80 to 190 ms on top of the
step check's own 85 to 115 ms (oidc-auth at one instance, patent-ops and insurance-claim-ops
at two), against 0.8 to 1.9 s of mining. Instructions retired on a real proof were not measured
here (no z3 on the machine).

Phase 2a's cost, on the one sample whose `// expect` header runs `--prove`
(`samples/oidc-auth`, `verify --instance-count 1 --prove --deny-undecided`, `RDRA_JOBS=1`, no
proof cache, release build, two runs each): instructions retired 79.4 G to 79.5 G on main,
79.6 G to 79.7 G with 2a (+0.3%, C22 and C25); max RSS 384 to 385 MB on both. With C24 turned on
(`RDRA_ISH_CHECK_LEMMAS=1`) the same run retired 86.8 G (+9%, the miner's cones ran again)
at the same RSS, which is why it was off on users' runs until the check read the miner's own
states instead (above). The plan as written: BFS already evaluates every rule on every stored state, and a rule it
refutes is not tried (`Verdict::Refuted`), so re-evaluating the proved rules adds nothing.
What adds something is the kept *helper lemmas*: mined lemmas (`prove/mine.rs` builds them
as `Pred`) and `.lemma()` rules. Evaluate each kept lemma with native `eval` on every state
BFS stored for the cone. A stored state that breaks one shows the encoding let a false
lemma survive Houdini, so every `proved` of that proof becomes a `tool_error`. To confirm:
mined lemmas are mined on `mining_twin` (one instance per entity), so check that their var
ids are the cone's, and remap them if not. CTI-strengthening clauses (`strengthen.rs`) may
exist only as `Expr`, and need C22's evaluator. It costs states × lemmas evaluations,
streamed, with no RSS, on the proof only. It does **not** close B16 or residual risk 2:
a wrong `proved` on a memory-capped cone whose explored states all satisfy the lemmas still
prints `ok`. C23 is the check that bears on a wrong `proved`.

**C25, TV, every proof. Done (2a).** (`prove/uniform.rs::same_up_to_bound`, called
from `cli/src/prove.rs::int_range`; claim B2). Every build `int_range` makes without an error
is compared as it is made and then dropped, so the ends of the printed range are compared on
the guess path and on the bisection path alike. A mismatch is a `tool_error`; the range is not
shrunk. The plan as written: `cli/src/prove.rs::int_range` already builds the model
at the candidate ends of the range (`guess`, `u8::MAX`, `u8::MAX - 1`), but it keeps only
the diagnostics. Keep the two end systems, and compare each with the run's
`TransitionSystem` with a structural comparator, `same_up_to_bound(a, b)`, written from
Lemma U's statement (z3.md). The two must agree on vars, actions, params, guards, effects and
invariants, except for (1) the sizes of `Int`/`NullableInt` domains and of key domains,
(2) a `Choose` that lists every value of an Int domain, and (3) the `Tick` guard's bound.
Do not compare digests: `int_max` enters at five build sites, so no single literal
can be abstracted. The cost is two builds the run already does, plus a walk. On a mismatch,
the printed range shrinks to the bounds that match, or the run reports a `tool_error`.
Lemma U and B3 go from read to TV. The comparator is new trusted code, but it is written
against the lemma's text.

**C26, CI diversity. Done (9).** No flag: with `RDRA_ISH_SMT_DUMP=DIR`
(`prove/solver.rs::SMT_DUMP_ENV`) every `Z3` session writes its whole transcript, each batch
as sent and the lines z3 printed for it (`Z3::record`, flushed per batch), and
`scripts/smt-replay.py` replays every session with cvc5 1.4.0 (the `flake.lock` nixpkgs, run
through `nix shell --inputs-from .`, so pinned and fetched from cache.nixos.org, not added to
the devShell). It compares cvc5's answer to every `check-sat` with z3's and fails on a
`sat`/`unsat` disagreement, on any error or missing answer, on an empty dump, and below a
floor of agreed answers; an `unknown` from either is counted. Every query is compared, not
only the final round's: the final round's queries are among them, and tagging them would have
put code into `prove/mod.rs`. The replay drops `:smt.mbqi`, `:rlimit` and `get-value`, sets
`(set-logic ALL)` after each `(reset)` (the queries are quantified UFLIA), runs cvc5 with
`--finite-model-find` and `--rlimit-per` (resource units, so its `unknown`s do not depend on
load), and cuts a session into pieces of 50 queries, each opened with the assertion stack in
force at its first query, which run in parallel. CI: the `formal-verify` job sets the variable
on the samples' `verify-samples.sh` run and `engine-equivalence` on `engine_corpus`, each with
a replay step after it; `--self-check` flips one agreed answer and fails unless the replay
names it. Planted: flipping one recorded `unsat` to `sat` in oidc-auth's transcript fails the
replay with `DISAGREEMENT <file>:125274: query 5039: z3 sat, cvc5 unsat`. Cost to users: none
measurable; `verify --instance-count 1 --prove --deny-undecided` on oidc-auth at `RDRA_JOBS=1`,
empty proof cache, retires 84.08–84.12 G instructions on main and 83.86–83.87 G with the
recorder unset (z3 included; stdout byte-identical). The replay of that run's 8,455 queries
takes 8 s on 8 cores: 8,412 agree, 43 are `unknown` to z3 and none to cvc5. On the PR
run: samples 24,674 queries, 24,356 agreed, 318 `unknown` to z3, 0 to cvc5, 0 disagreed,
3 min 18 s in `formal-verify`; corpus 13,761, 13,425, 336, 0, 0, 17 s in
`engine-equivalence`; floors 20,000 and 11,000. H1 becomes "z3 and
cvc5 are not wrong the same way" on CI's queries; users' queries are not replayed. H2 gains
only its parsing half: both solvers read the same text, so a printer bug that changes the
text's meaning passes (docs/theory/z3.md, "A second solver in CI").

**C28, TV, three tiers.** (a) CI: widen `semref/interp.rs`'s subset (the
refusals in `RefModel::read`) construct by construct, with each widening a PR. (b)
`verify --certify` (opt-in): move the interpreter from `tests/` to `core/src/semref/`
and compare it with the builder's graph on every cone under 20,000 states that is in its
subset. This doubles BFS cost on those cones, so it is opt-in. (c) Every run, cheap: for
every cone in the subset, compare the reference's successors of the initial states and
their successors (depth 2) with `each_successor`. This is a probe, not a certificate, and
the docs must say so. All three share the parser, `build_model` and the rule names. The
reference's subset bounds what (b) certifies.

*Done (8a), (b) and (c).* The interpreter is `crates/rdra-ish-core/src/semref/interp.rs`,
which imports nothing from `lifecycle`; the comparison is `lifecycle/refcheck.rs`, which the
test harness (`tests/reference/mod.rs::compare`) calls as well, so the 3,000-seed sweep and
the corpus comparison exercise the code a run uses. It reads a native state through
`Domain`'s documented encoding and the vars' names, never through the builder's maps.

(c) `build/mod.rs::probe_reference`, at the end of every build at the whole scope that reports
no error and has no clock, reads the model into the reference (`RefModel::read`; a model
outside the subset is refused at its first construct, which is all it costs) and runs
`TransitionSystem::probe_faults`: the initial states, and the labelled steps from each initial
state and from up to 64 of their successors (`PROBE_STATES`, in the reference's order), must be
the reference's. A difference stops the build: a release build panics with `tool error: the
built system differs from the semantic reference within two steps of an initial state: …`,
which the CLI reports as a tool error with no verdict; a debug or `shadow` build panics with
`shadow: refcheck::probe_faults: …`. The probe is not a certificate: the planted guard drop at
depth 3 passes it.

(b) `verify --certify` (`cli/src/verify/certify.rs`, `TransitionSystem::certify_all`) explores
the reference's whole graph once, up to 20,000 states, and compares it with the plain run of
the whole system and of the exact cone of each target (`target_cone`, one per set of vars; a
cone that frees slots or leaves a mark out is skipped), each projected as C20 projects it:
initial states, reachable states, labelled edges, rule names (a cone's a subset) and the
violated set, with a trace of the run that fails C20 counted as a difference. Past 20,000
states nothing is compared, since the cones are projections of the one reference graph. It
prints `certify: <k> of <n> systems (the whole system and its cones) equal the semantic
reference (<s> states, <e> edges)`, each difference as `error[ReferenceFault]: <system>: …`,
and a difference ends the run `tool_error`.

What this covers of I1, on the subset at the run's bounds and the whole scope: the
variables and domains that a decoded state can show (D2), base values (D3), initial states
(D4), steps labelled by use case (D6 to D12), and the rules' truth in every reachable state
(D16), with the probe on every run to two steps and `--certify` on every reachable state of
a system of at most 20,000. What stays common-mode with the builder: the parser and
`build_model` (both read the one `SemanticModel`), the rule names, which Int columns are
numbers (`numbers` restates `build/naming.rs`'s rule), the slots and Int range per entity
(`Bounds::of`), and the reading of a native state, by its vars' names and `Domain`'s
encoding. A column the builder gives no variable reads its base value on the native side, so
that the builder leaves a column out entirely is seen only where the reference writes or
reads it.

Planted faults, one per clause (`tests/reference/plants.rs`): a pre-existing row's base value
changed fails the probe's initial-state clause; a guard dropped on a step from a successor of
the initial state fails its step clause; the same drop at depth 3 passes the probe and fails
`certify` (states, edges, and the violation's trace) on the whole system and on the rule's
cone; a negated invariant passes the probe and fails
`certify` through C20; an invariant made `true` fails its violated-set clause, and a renamed
one its rule-name clause and C20's rule look-up; a planted step taken only on a lasso's back
edge fails `replay_lasso`'s check, and the planted step under `run_orbits` fails the
symmetry twin of `trace_violations`. A lifted lasso of a reduced cone that is no run of the
reference is a `LassoFault`, not a spurious counterexample (`explore/liveness.rs`). The corpus and
samples at one instance, and at three of one entity, compare 68 whole systems and 82 cones
with no difference (`certify_finds_no_difference_on_the_corpus_shard_0` to `_shard_7`); at two instances 37 and 44
(main only).

*Measured.* Release builds of main and the branch, `RDRA_JOBS=1`, macOS `/usr/bin/time -l`.
Default `verify` (proof included), 3 interleaved runs on clinic-ops and 5 on patent-ops, both
outside the subset (`chooses`, `relate`), so the probe is one refused `RefModel::read` per
build: clinic-ops 245.79–245.83 → 247.36–247.47 G instructions (+0.67%), max RSS 948.9–955.5
→ 959.6–960.0 MB; patent-ops 84.26–84.29 → 84.71–84.73 G (+0.53%), 187.2–187.9 →
187.6–189.2 MB; stdout byte-identical. That delta is code layout, not the probe: a branch
build with the probe switched off retires 25 M instructions less on patent-ops
(`--no-prove`, 52.33 → 52.31 G), and `--features perf` builds of both (`perf-tables.py
clinic-ops`) give main 162.1 G and the branch 161.3 G instructions, the same allocations,
states and edges per pass, and peak RSS 960 → 949 MB, so RSS moves either way with the
build. On the subset samples (`samples/formal-verification`, `verify --no-prove`) the probe
and C20 add 0.1–2.7 M instructions a run (order_stability 91.8 → 92.9 M, can_reach_met
53.6 → 56.3 M; `check`, whose entity views trace every witness through C20, 53.6 → 56.2 M
and 44.7 → 45.8 M) and 0.2–0.5 MB of RSS. `--certify` on those samples: order_stability
(1,626 states compared) 92.9 → 528.8 M instructions (×5.7) and 10.5 → 28.3 MB, can_reach_met
(546) 56.3 → 185.6 M (×3.3), temporal_fair 51.3 → 60.6 M, deadlock 38.8 → 41.1 M: the
reference stores each state as nested `Vec`s of plain values in a `BTreeSet`, so a compared
state costs it several times what BFS spends. Over the corpus and the formal-verification
samples (123 models, `verify --no-prove`, `verify --no-prove --symmetry always`, `check`;
369 runs) the branch's stdout, stderr and exit code are main's.

*(a) Done for two groups (8b), keys and quantifiers.* The groups were taken in the order of
the models each brings in, over the 122 corpus cases and formal-verification samples the
reference tests read (one does not build), at `verify`'s bounds. Measured: 38 of them were in
the subset; keys (`relate` N:1, 1:N, 1:1 and child-side ranges, with use cases that write a
child and its parent in one transaction group) bring in 20, and quantifiers then 16, so 74 are
in. Estimated from the constructs each model uses, not run: `@derived` would bring in 5,
`triggers` and `.counted` 4, `after` assertions 3 and the clock 3, and `chooses` none: it
occurs only in patent-ops, food-permit-ops and insurance-claim-ops, which also use APIs,
triggers, `@unique` and variations. No sample root outside `samples/formal-verification`
enters with these two groups.

- Keys: the owner of D2, its start by Any, Identity or Base (D4), the parent a created child
  is bound to (D7 `Parent`), a child and its parent in one step (D6, D8: a created child takes
  the other row as its owner, an existing one must belong to it or moves to a created one),
  the delete guard of D9, guard atoms on a parent through its key, on a child through its key
  or on an unjoined entity, and the rules `MinCard_*`, `MaxCard_*`, `Unique_<Child>_<role>` and
  `DanglingKey_*`. Refused: N:M and junctions, several keys between two entities, self keys,
  `@soft_delete`, three written entities or two no one key joins (a split use case), a guard
  read a key joins to a parent the step only reads, and an Identity start with more child
  slots than parent slots. The decoder reads an owner through `Domain::Instance`'s documented
  encoding. Owners that start at any parent slot multiply the initial states
  (`n_Parent ^ n_Child` per key), and a run whose cones leave the owners out never lists
  them. So the reference never lists them for a check: `RefModel::initial_count` counts them,
  the probe holds each of the system's initial states to D4 by membership
  (`RefModel::admits_initial`) and compares the counts, and it compares nothing past 1,024
  (`PROBE_INITIAL`), since listing the system's own costs what the run does not. Nor does it
  compare a system one of whose steps chooses from more than 2^20 combinations of values
  (`PROBE_FORKS`): the proof builds the system at `--int-range-max 255`, where three columns the
  caller picks give 256^3, and both sides would list them. `explore`
  gives up past its cap before listing them, and C20 tests a printed trace's first state by
  membership. Measured on a model of pre-existing shops and items whose rule reads no owner
  (`verify --no-prove`, max RSS, main 10.2–10.4 MB): before the cap, 6 instances (46,656
  initial states) took 211 MB; with it, 3 instances 10.8 MB, 4 (256, probed) 15.4 MB, 5 and 8
  (skipped) 10.2 and 10.5 MB, stdout identical.
- Quantifiers: `.has`, `.none`, `.at_most`, `.at_least`, `.exactly` on a `holds` body that
  compares one entity, counting on the pre-state the present rows the one key links to that
  row, or every row when none does (D5), and the rules `Quantifier_<E>_<i>`. Refused: `.along`
  and `.role` on them, a quantifier over the parent of a row the step creates, or one whose
  rows a key joins to another row the step binds.

semantics.md D16 now states when each key rule exists and its body, and D6 which row a
guard's quantifier counts from. Two points were sharpened where the prose was silent or
loose. A guard's quantifier hangs off the row of the one entity its body compares (D6). A
pre-existing child of a created parent has no `DanglingKey_*` only on a mandatory key, whose
owner starts naming an absent slot; under `.optional()` it starts unlinked and the key has the
rule. That second point adopts the builder's behaviour: the prose said "no `DanglingKey_*`" for
every such key, but the reason it gave holds only for a mandatory one. A random generator of
models with keys and quantifiers (`gen.rs::keyed_model`) found the case on its fourth seed;
after it, 195 of 200 seeds on a pull request and 2,735 of 2,800 on main are compared with no
difference (the rest are refused or past 20,000 states). The comparison was made cheaper on the way: the
reference's graph keeps each state once and its edges by id, and a cone projects each state
once, which halves the debug time of the corpus tests.

Planted in the builder and caught (`plants.rs`): an owner that starts at any parent slot
started at its own index (the probe's initial states), a created child linked to parent slot 0
(the probe's steps), the owner guard of a one-group pair dropped (the probe), the D9 delete
guard dropped (past the probe at depth 3; `certify`'s edges and C20 on the `DanglingKey_*`
trace), a count off by one, and a quantifier's link dropped (the probe). The corpus and samples
at one instance and at three of one entity now compare 140 whole systems and 238 cones (68 and
82 before), at two instances 73 and 122 (37 and 44), and the corpus test 212 systems (91).
A probe skipped past 1,024 initial states is pinned by
`many_initial_states_are_never_listed` (2^13 initial states).

*Measured (8b).* Release builds, `RDRA_JOBS=1`, default `verify`, macOS `/usr/bin/time -l`,
interleaved runs, stdout byte-identical in every run. clinic-ops (2 runs, refused at `invokes`)
247.06–247.07 → 246.43 G instructions, max RSS 1006–1008 → 1003–1004 MB; patent-ops (2 runs,
refused at `chooses`) 84.50–84.52 → 84.35 G, 196.5–196.8 → 196.7–196.8 MB: layout, both still
one refused read per build. The nine sample roots that enter the subset (3 runs each):
counting_rules, min_card_met, min_card_unmet, none_any_child, none_any_child_bypassed,
one_to_one_shared, quantifier_guard, quantifier_none and temporal_along add 0.5–1.4 M
instructions a run to 46–69 M, and temporal_along, whose payments start under either order
(four initial states), 6.3 M to 64.3 M; max RSS stays at 30–32 MB.

Remaining for (a): `@derived`, `triggers` and `.counted`, `after` assertions, the clock,
multi-entity rules, `chooses` and variations, APIs (`invokes`), `@unique`, links, copies,
`.along`/`.role`, and split use cases. The large samples need most of them together.

**C30, K.** A harness that inserts k ≤ 4 packed rows into `table.rs` with forced tag
collisions and looks each up. The cheap R alternative, re-hashing every stored row at
the end and looking it up, costs one probe per state. Measure it; if it is ≤ 0.3% it can
ship as R.

*Done (9), K and R on growth.* Release builds keep hashbrown's table (`Index::Local`); the
`table.rs` table (`Index::Shared`) serves only runs whose workers probe, which tests and
`RDRA_ISH_FORCE_PROBES` under `shadow` turn on. Three parts:

- K on the shared table: `every_filed_index_is_found_through_growth` (up to 4 indices under
  any hashes, through the growths to 3 and to 7 items; one index `j` looked up in the current
  table and in the generation current after any later insert) and
  `a_probe_finds_an_index_past_a_full_group` (16 buckets, two groups, up to 9 indices). Four
  indices stay in one group, so the second harness covers the probe's step past a full group.
  They take 19 s at 1.8 GB and 15 s at 1.2 GB, with `check_grown` left out under Kani (with
  it the first ran past 9 minutes and 5 GB). A planted refile that skips index 0 and a probe
  that never reads lane 0 each fail them. A harness on hashbrown's table ran past 4 minutes
  and 5 GB at 4 states and is not kept.
- R on every growth of either table (`table.rs::check_grown`, from `Writer::insert` and
  `arena.rs::grown_in_store_order`): the new table holds `len` indices summing to that of
  `0..len`, or the run stops as a tool error. It is one pass over the buckets the growth just
  wrote.
- The end-of-run sweep (`Seen::check_rows`, each stored row found at its own index), which
  catches a missed look-up as a state stored twice, measured over budget: +0.85% instructions
  on patent-ops and +0.64% on clinic-ops at `RDRA_JOBS=1` default `verify`. It runs in debug
  and `shadow` builds only.

Measured at `RDRA_JOBS=1`, default `verify`, `RDRA_ISH_NO_PROOF_CACHE=1`, release builds of
main (63e3312d) and the branch merged onto it, two interleaved runs each (C27 and C30
together; z3 included): patent-ops 84.77–84.78 → 84.85–84.89 G instructions (+0.1%),
clinic-ops 248.49–248.55 → 248.65–248.69 G (+0.06%). Max RSS was 196.8–197.8 → 196.2–197.2 MB
and 1005.9–1006.1 → 1004.5–1006.3 MB. Stdout and stderr were byte-identical.
`explore/tests.rs::a_lost_or_missed_row_of_the_state_table_stops_the_run` plants both faults on
both tables. The plan's premise that a lost row is a missed state does not hold, by a reading
of `Bfs::resolve` and `admit_packed`: a look-up that misses stores the state again, and the run
explores it again, so no state is skipped. A duplicate still breaks N1's "exactly the reachable
states" and the state count T1 compares with TLC's.

**C27, R. Done (9).** Each batch `Z3::send` writes ends in `(echo "@@rdra-ish-done n@@")`,
`n` the batch's number in its session. `read_batch` takes the lines before the first marker
line and fails on a marker with any other number, which is an earlier batch's output left in
the pipe. `answer` takes exactly one line for a check. `Solver::run` (every batch the prover
reads nothing from) takes none. A fault from any of these ends the session (`Z3::failed`), and
the run fails as `z3 failed`. The check adds no command, only a number in the marker the reader
already echoed. The dump records `;; end n`, the number of the marker read for each batch.
`scripts/smt-replay.py` checks that the numbers run 0, 1, 2, ... and `--self-check` plants an
answer read one batch late, which the check names. Tests:
`solver.rs::tests::a_batch_reads_up_to_its_own_marker_and_no_other`,
`::a_check_takes_exactly_one_answer`, `::a_batch_that_asks_nothing_prints_nothing`, and
`tests/prove.rs::a_planted_mispairing_of_answers_stops_the_proof`. That test plants an unread
batch and a stray `unsat` after a marker at each of a proof's first six batches, with a real
z3. H4 is left resting on z3 printing each command's output in command order. Measured with
C30 above (+0.1% and +0.06%, the two together). The replay ran locally with cvc5 1.4.0 on ec-site and
patent-ops: 1,252 queries, 1,248 agreed, 4 unknown to z3, 0 disagreed, and both self-checks
caught.

**C33, R at build time.** For each action, each pair of params of one entity with no
distinctness guard between them that write the same column through two effects: refuse
with a new diagnostic (as `ConflictingEffects` does), or warn and have the TLA+ printer
refuse. Free.

*Done (1c), a build refusal.* `build/syntax.rs::TransitionSystem::shared_slot_writes` lists,
per action, each var two params of one entity both write, with values that can differ, when
the two can bind one slot. Two writes of one literal agree in either order, natively and in
the printer's `EXCEPT` (`module.rs::effects`), and pass: oidc-auth's `RedeemCode` raises
`EvTokensIssued` on its three `Parent` rows of `Grant`, which may be one row, by setting one
mark to `true` on each. So the assumption as T1 stated it (no two such params write one
variable) was false on a shipped sample; the refined one holds on every model. Two params
can bind one slot unless their roles bind present against absent rows, a guard
`Index(p) != Index(q)` holds them apart, they carry `m = j` and `m = k` with `j != k`, or one
is `New` and the other carries `m = k` with `k` not `m`'s base (an absent row holds base values
on every reachable state). `Builder::one_write_per_slot` refuses such an action with
`ConflictingEffects`, naming the use case. A refusal and not a check, because no model of the
samples, the domain samples or the corpus has such a pair, so no model that builds today is
refused.

**C34, TV under `--with-tlc`.** On each `StateModel_` module of a plain, unreduced,
non-symmetric cone, add to `state_model_disagreements` the requirement that TLC's
distinct-state count (`StateModelRan::states`, already parsed; `None` when TLC stopped early)
equals BFS's `job.states`. A mismatch is an `EngineDisagreement`. It is free,
and it turns T1's per-construct sketch into a per-run graph-size check on those cones. On a
reduced cone, compare with the class count if the printed module's states are the classes.
Check this in `module.rs::reduction` before enabling it there.

*Done (7b).* `state_model_disagreements` adds a `[states]` line when TLC's count
(`StateModelRan::counted`) is not `job.states`. The count is the first deadlocks run's, as
the `tlc:` line prints it; on a module with no `Deadlock_` check, which has no deadlocks run,
it is the first witnesses run's when that run had `-continue` (up to `CONTINUE_STATES`, 1,000
states by BFS), which reaches every state. The `tlc:` line of such a module keeps printing
BFS's count. A larger module with no `Deadlock_` check has no comparison, since its
witnesses run stops at the first state with a witness. The corpus case
`safety_state_model_no_deadlock_check` has such a module. The cone need not be
non-symmetric: a state-model cone is one BFS explored to the end, and a cone runs up to
symmetry only after its plain run stopped, so `job.states` is always the plain count, and the
module prints no `SYMMETRY`. Reduced cones are compared too. The printed module's states are
not the classes alone but pairs of a T state and a class var. BFS's are a T state with its
class's representative in S: `Reduction::canonical_initial` puts it there, `moves_of_into`
writes it after each rise and class move, and no T action writes S. No two classes share a
representative, so the two sets are in one-to-one correspondence, the decoder's. This
covers the printed reduced step (`bits`, `rise_expr`), which C36 does not read back: a
wrong bit or rise that changes the reachable set changes the count. A mismatch is an
`EngineDisagreement` like the witness lines beside it, with no `shadow` panic, since neither
engine is the reference. Comparing these counts, and reading the print-time faults in
`verify` (C35, C36), costs nothing measurable at `RDRA_JOBS=1`: `verify` on patent-ops (no
TLC) 83.06–83.10 → 83.07–83.11 G instructions, max RSS 195.6–196.2 → 195.8–198.7 MB;
`verify --with-tlc` on `cone_fold_key_dropped` (two reduced state-model modules now
compared) 1.863–1.873 → 1.868–1.877 G, on `safety_state_model_no_deadlock_check` 69.6–71.8
→ 69.3–71.8 M; stdout byte-identical but for TLC's wall times.

**C35, C36, R at print time.** Check that `TlaNames` is injective and total over the
slots it prints. Re-read the printed class tables from the `Reduction` and compare them.
Both are free and matter under `--with-tlc` only.

*Done (7b).* `emit/tla/mod.rs::certified` runs both on every module `print`, `print_bound`
and `print_state_models` write. `TlaNames::faults` (C35) checks four clauses against the
system: `Total` (each item named, and an optional name present exactly where the system
needs it), `Distinct` (identifiers, none reserved or a binder, pairwise distinct), `Keys` (one
key per printed slot, all distinct) and `Values` (no two values of a domain print alike, so
the decoder's text-to-value map loses none). `tables::faults` (C36) parses the printed
`TypeOK` range, the `Init` classes, each `Rep_`, `Succ_` and `Rise` line with a small parser of
tuples, sets and `:>`/`@@` functions, decodes each cell by its var's domain, and holds it to
`Reduction::classes`, `initial_classes`, `rep_value`, `class_moves` and `rises_from`. A fault
gives the module a comment per fault and `ASSUME FALSE`, so TLC stops before it checks
anything and every run of the module is a tool error; `export --kind tla` writes nothing and
names the faults; a debug or `shadow` build panics with `shadow: tla::print(<module>)`. The
name checks run on every `verify`. The table checks need the text, and a release `verify`
prints it only under `-o` or `--with-tlc`: without either, nothing reads a module and no
verdict rests on one, so it makes the names alone (`Modules::unread`). A debug or `shadow`
build always prints the text. A release `verify` reads the faults found: it prints
`error[TlaPrintFault]: <module> [<clause>]: …` per fault and ends `tool_error`, with or
without TLC (`End`'s `print_faults`), and under `--with-tlc` it starts no TLC run of a job or state model with a
faulted module, whose run line says `tool_error (not run: …)`.

## 3. Phases

The order is (risk of a silent wrong verdict on the default path) × (cheapness). Each
phase is one PR unless split as shown. Effort is agent-days including tests, docs rows
and the planted-bug test that every certificate needs (as
`a_planted_split_fails_the_clause_it_breaks` does).

| Phase | PR | Points | Kind | Effort | Est. cost (instructions / RSS) | Classes that change | Depends on |
|---|---|---|---|---|---|---|---|
| 1 | 1a counterexample vouching (**Done**) | C9, C10 | TV, R | 2 d | 0 off counterexamples / 0 | A2 gap closed; A16 "lifted start" closed | none |
| 1 | 1b reduction syntax (**Done**) | C1, C7, C8, C15 | R | 5 d | once per reduction, ~0 / 0; measured at `RDRA_JOBS=1` `verify`: +0.4% instructions on patent-ops, +0.1% on clinic-ops (code layout: the checks themselves retire under 2.5M), max RSS within run-to-run spread | A8's 8 fields, half of `cover` and `X`'s initial states move from read to R (`FoldKey::Param` folds); A9 fallback and marking, A12, A3 → R; N16's two internal facts → R | none |
| 1 | 1c cone and build syntax (**Done**) | C11, C3 (R half), C33 | TV, R | 3 d | once per cone/build, ~0 / 0; measured at `RDRA_JOBS=1` `verify`: +0.2% instructions on patent-ops, +0.04% on clinic-ops, max RSS within the spread a one-string change to main gives | residual risk 1 "cone choice" → TV; A8/A18 syntax tie → R; T1 aliasing assumption → R | none |
| 2 | 2a prover TVs (**Done**) | C22, C25, C24 | TV, W | 5 d | on the proof only (every default `verify`): ms + two builds already made / 0; C24's K × the miner's states under 2^22 evaluations and K × the one-instance states under 2^18, on every proof since positive-verdicts stage 4 | B1 compare → TV; B2 Lemma U, B3 → TV; a false formula of K → W on explored states, and a capped cone decided by proof only on a checked K (B16 narrowed) | none |
| 3 | 3a step writes in release, per write (**Done**) | C4 | R | 2 d + measure | per write a step makes, target < 1% / 0 (per-action byte mask); measured at `RDRA_JOBS=1` `verify`: +0.41% instructions on patent-ops, +0.31% on clinic-ops, max RSS unchanged, stdout and stderr byte-identical (the whole-state form: +1.45% and +2.05%, not used) | A1's step-writes half and B6 → R (per write; `Successor`'s start and own writes read) | none |
| 3 | 3b canonical membership (**Done**, R only) | C16 (R + K) | R, K | 3 d + measure | per canonicalization, target < 1% / one scratch row per worker; measured at `RDRA_JOBS=1` `verify --symmetry always`: +0.7% instructions on patent-ops, +0.6% on clinic-ops, of which the check itself is under 0.1% (a run without symmetry, which makes no call, shows +0.6%: code layout), no scratch row, max RSS within the spread | A21 "member of the orbit" → R (the permutation in every build, the image in debug and `shadow` builds); "function of the state" and T13's canonical gap stay read: no K harness over `canonical` finished in minutes | none |
| 4 | 4a liveness witness, plain (**Done**) | C19 (plain) | W | 4 d | O(V+E) per binding with no start; target < 1% of the run / transient per-component arrays as `avoid`'s; measured at `RDRA_JOBS=1` `verify`: the check, run 11 times over per call, retires 0.26 G per run on patent-ops (0.57%) and 2.85 G on insurance-claim-ops (0.52%), under 0.01% on food-permit-ops; main → branch 45.17–45.18 → 45.31–45.32 G (patent-ops), 547.8 → 549.8 G (insurance-claim-ops), 233.1 → 232.4 G (food-permit-ops), 141.1–141.2 → 140.7–140.8 G (clinic-ops, no liveness property); max RSS within the run-to-run spread; stdout and stderr byte-identical | N9, N10 code → W; T8 / residual risk 2 for liveness `ok` narrowed to the shared predicates | none |
| 4 | 4b liveness witness, orbit (**Done**) | C19 (orbit), C21 (initial + lasso states) | W, R | 3 d (after reading `orbit/liveness.rs`) | as 4a; runs only up to symmetry, and no sample sets `symmetry`, so only `--symmetry always` reaches it: of the samples with liveness properties, patent-ops (60,626 pairs) and food-permit-ops (176 pairs) call the orbit search once each, insurance-claim-ops not at all. Measured at `RDRA_JOBS=1` `verify --symmetry always`, main → branch: 82.99–83.04 → 83.24–83.27 G instructions on patent-ops (+0.3%), 290.92–290.93 → 290.69–290.74 G on food-permit-ops (−0.1%), 668.80–668.88 → 668.34 G on insurance-claim-ops (−0.1%); default `verify` on patent-ops, which makes no call, 83.08 → 82.99–83.00 G (−0.1%), so the last three are code layout; max RSS within the run-to-run spread (patent-ops 195–196 MB, food-permit-ops 1,215–1,218 MB, insurance-claim-ops 1,134–1,191 MB on both); stdout and stderr byte-identical | A23 search code → W; LiveEqui partially R (initial states, lasso states); π per edge stays read off counterexamples (needs a second expansion) | 3b, 4a |
| 5 | 5a fold exactness (**Done**) | C2 | R / K | 4 d | once per fold (≤ 2^16 points) / nothing kept; measured at `RDRA_JOBS=1` `verify`: within run-to-run spread on patent-ops and clinic-ops (−0.02% to 0% instructions), max RSS within 0.1% | A8/A11 `exact` → R on small folds, K widened otherwise | 1b |
| 5 | 5b input monotonicity on rises (**Done**) | C6 | R | 2 d | per rise edge with a raw input (both ends read) / 0; measured at `RDRA_JOBS=1` `verify`: −0.04% on patent-ops (84.26–84.29 → 84.23–84.26 G, no rise edge reached) and −0.1% on clinic-ops (245.82–245.88 → 245.58–245.64 G, 465 raw-input rise edges), so code layout; max RSS median 196.8 → 196.7 MB and 1002.8 → 995.3 MB, stdout and stderr byte-identical | A10 `Pre` → R on the run; `acyclic` → R (topological witness) | 1b |
| 6 | 6a Lean grammar checker (**Done**) | C3 (L), C18 | L, M | 5 d | CI only; measured: the script about 7 s past the test binary, the new Lean files about 5 s of a cold Lean build | A8/A18 syntax → L on corpus; A20 `Hyp` → M | 1c |
| 6 | 6b Lean (G1)–(G6) checker (**Done**) | C17 | L, R | 6 d | CI; R pass once per group; measured at `RDRA_JOBS=1`, `verify` and `--symmetry always` on patent-ops and clinic-ops: −0.03% to 0% instructions (84.22–84.26 → 84.20–84.24 G, 84.46–84.49 → 84.43–84.46 G, 245.62–245.66 → 245.55–245.60 G, 245.17–245.27 → 245.17–245.21 G), max RSS within the spread of one binary with the pass on and off, stdout byte-identical; Lean side about 7 s of the script, under 1 s of a cold build | A18 model tie → L on corpus (cones' groups, checks outside guards, `Group::apply` on samples, least depth), twin-of-spec R | 6a |
| 7 | 7a encoding step on mining twin (**Done**) | C23 | W/TV | 6 d | on the proof (every default `verify`): up to 20,000 moves of the 1-instance twin / one state set of that search; measured at `RDRA_JOBS=1` `verify` over the 43 verify-samples runs: +0.5% instructions in total, +0.3% to +1.9% on the large runs (patent-ops +1.4%, oidc-auth +1.6% and +1.9%), max RSS within the spread, stdout byte-identical | B1 Prop. 2 (F1–F3) → TV on the moves checked at 1 instance; an action with no move under the cap, more instances and the rest stay P-sketch. The only check here that bears on a wrong `proved` itself | 2a |
| 7 | 7b TLC-side cheap checks (**Done**) | C34, C35, C36 | TV, R | 2 d | 0; measured at `RDRA_JOBS=1`, the rdra-ish process alone: `verify` on patent-ops (no TLC) 45.32–45.33 → 45.34–45.35 G instructions (+0.04%, the print-time checks on the cone modules every `verify` prints), max RSS 189–192 → 188 MB; `verify --with-tlc` on ec-site 172–177 → 173–192 M, on the corpus case `cone_fold_key_dropped` (one unreduced state-model module compared, two reduced ones read back) 1.673–1.678 → 1.672–1.676 G, max RSS within the run-to-run spread, stdout byte-identical; `engine_corpus` with `RDRA_CORPUS_CASE=cone_fold_key_dropped` passes in 3.7–3.9 → 3.7–4.3 s; the printer alone (`export --kind tla`) +2–3% on that case (73 M), +0.7% on clinic-ops (4.28 G), files byte-identical | T1 → per-run state-count TV on state-model cones, reduced or not; `TlaNames` (C35) and the printed quotient tables (C36) → R | none |
| 8 | 8a reference interpreter in core (**Done**) | C28 (b, c), C20 | TV | 8 d | probe ~0; `--certify` ×2 on small cones; measured at `RDRA_JOBS=1` `verify`: +0.67% instructions on clinic-ops and +0.53% on patent-ops, both outside the subset, all of it code layout (a `perf` build of the branch retires 0.5% less than main's; the probe itself, switched off, 25 M), max RSS within the spread, stdout byte-identical; on the subset samples the probe and C20 add 0.1–2.7 M instructions a run; `--certify` ×1.1 to ×5.7 on the samples it compares (the reference's states are nested `Vec`s in a `BTreeSet`) | I1 → TV on the subset per run (opt-in), probe otherwise; N11 → TV on subset | none |
| 8 | 8b+ widen the subset (keys and quantifiers **Done**, 8b) | C28 (a) | TV | 2–3 d per construct group (about 5 groups) | CI; measured (8b): clinic-ops and patent-ops −0.2% instructions (layout, both still refused), the nine sample roots that enter +0.5–1.4 M a run (temporal_along +6.3 M), max RSS within the spread, stdout byte-identical | I1's "outside the subset" shrinks: 38 → 74 of the 122 corpus and formal-verification models in it | 8a |
| 9 | optional (**Done**) | C26, C27, C30 | CI diversity, R, K | 5 d | CI (C26); C27 and C30 together, measured at `RDRA_JOBS=1` `verify`: +0.1% instructions on patent-ops, +0.06% on clinic-ops, max RSS within the spread, stdout byte-identical | H1 → two solvers on CI data (C26); H4 → R (C27); N2's table → K on the shared table, R on growth, M on look-up (C30) | 2a |

Total: about 75–80 agent-days (phases 1–4: 27; 5: 6; 6: 11; 7: 8; 8: 18–23; 9: 5).
Phases 1–4 cover the default-path points where a silent wrong verdict rests on a reading,
except C2 and C6 (phase 5, done), C5, C12, C14, C17 and the builder (C28). What remains for them is
listed in §4.

Why this order. Phase 1 is free at run time. It closes the main silent wrong-counterexample
path (C9) and the largest block of A8 readings. Phase 2 is nearly free and only under
the proof, so it ranks below phase 1 by risk but above 3 and 4 by cost. It does not
yet touch a wrong `proved` on a capped cone; 7a does, partly. Phases 3 and 4 put work on hot
paths, so each waits on a measurement. Phase 4 gives the liveness `ok` (T8) its first
run-time check. Phases 6–8 are larger and mostly help CI or opt-in runs.

## 4. What stays trusted at the end

- **Shared primitives** that the checkers read too: the parser, `build_model`, the AST types,
  `eval` / `holds_bound`, `pred_reads` (Kani on depth-1 shapes), `action_reads` /
  `action_writes` (held to every write of a step in every build, and to every whole step in
  debug and `shadow` builds), `fair_instance`, the packing (Kani),
  and the edge list. Each certificate above names which of them it uses.
- **The builder outside the reference subset** (C28), and the functional-dependence half of
  `Local` (C5). The only independent check of these is the reference interpreter. The
  builder itself cannot get a cheaper certificate: the specification it meets is the
  semantics, so a certificate is a second implementation of D1–D13.
- **Paper sketches**: nested reductions and runs up to `H` (C14); the property-cone ladder
  order (C12); the reduced TLA+ step (C34 on reduced cones); `exact` on folds past the
  enumeration limit (C2).
- **Checker code**: about 1,500 new lines in total, each checker small, written from the
  Lean or semantics text, and each with a planted-bug test.
- **Tools**: Lean 4.36.0 kernel; z3 (H1, H2, and H4's output order; cvc5 1.4.0 beside it in CI, C26); TLC 1.8.0 and the
  JVM; Kani; rustc. Release builds still wrap integers silently (no change proposed).
- **CI-only coverage**: every L certificate (C3-L, C17-L, and the existing Lemma 5 and
  partition checks) covers the corpus and samples, not users' runs, unless the checker is
  ported to Rust as an R pass, as 6b does for (G1)–(G4) and (G6) (`symmetry/spec.rs`).
- **The dump code** feeding the L checkers (proofs/lean/README.md:527, :620: the dump calls
  `read_write_sets` as `split_faults` does, and numbers projections as it meets them). Keep
  each dump a serialization of the very struct the R check reads, so the L checker and the
  R check see one object.
- **`proved` past the explored states**: no run-time check can see a wrong `proved` on
  states BFS did not reach. 7a narrows this at one instance, and C26 narrows H1. B16 stays
  open.

## 5. Measurement

The exit criterion for any phase that touches a per-state or per-edge path (3a, 3b, 4a,
4b, 5b, and C21/C30 if enabled) is as follows:

- Build `--features perf`; run `scripts/perf-tables.py target/release/rdra-ish` on the
  samples at their `// expect` header flags at `RDRA_JOBS=1`, before and after. Report
  instructions retired (not wall time). Target: ≤ 1% total. The existing certificates
  are at 0.1–0.9%.
- Peak RSS from `/usr/bin/time -l` on the three largest samples at their header flags:
  no increase beyond run-to-run noise. Any new per-state array is a design failure; every
  design above reuses arrays the run already holds.
- A certificate over budget is not shipped in a weaker form (sampled) under the same
  name. Either the check gets cheaper, or the point stays "read" and the docs say so.

The phases that run once per build, cone, reduction or fold, or only on counterexamples
or on the proof, need only a planted-bug test and a note that they add no per-state
work. None needs a heavy local run: CI's `shadow` job and the samples cover them.

## 6. Docs changes per phase

Each PR updates its claims rows (Evidence gains the checker, and the Open gap loses its
"read from the code" clause), the README known-limitations bullet that `export_gate` ties to
each row, the cones.md `Lemma6Hyp` table, and README "What every run checks". Restate
residual risk 2 after 4a, for the liveness `ok` only. Its `proved` half stays.
