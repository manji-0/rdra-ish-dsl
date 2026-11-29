# Checking positive verdicts at run time

Status (2026-11-29): stage 1 is built (`core/explore/closure.rs`). Stages 2 to 5 are a
plan; their costs are estimates.

A counterexample is checked before it prints: it replays through the step relation, fails
its check, and (C20) holds to the semantic reference (N16, T8). A liveness `ok` of a plain
run is checked too: the search's witness is held to N9's criterion
(`core/explore/liveness/certify.rs::ComponentRun::search_faults`), and up to symmetry to
A23's (`core/explore/orbit/liveness/certify.rs::Product::search_faults`). Before stage 1, a
safety `ok` and a `proved` had no such check: [residual risk 2](../theory/README.md#residual-risks),
claims T8 and B16, and C24 of [certificate-plan.md](./certificate-plan.md). This note lists
what those verdicts rest on, and the stages that close the gap.

Paths are written as in [the claims inventory](../theory/claims.md), whose IDs this note
uses: `core/` is `crates/rdra-ish-core/src/lifecycle/` and `cli/` is `crates/rdra-ish-cli/src/`.
A path with neither prefix is under `core/`.

## What an `ok` and a `proved` rest on

A safety cone's `ok` is `BfsCone::verdict` (`cli/verify/bfs.rs`) returning `Outcome::Ok`.
It rests on these facts. Before stage 1, none had a run-time check of the verdict itself.

1. **N1, the stored graph is closed.** A complete run stores every reachable state:
   `core/explore/bfs.rs::Bfs::go`, `::explore`, `::admit_packed`, with membership in the
   packed table `core/explore/arena.rs::Seen` (`table.rs`, `segments.rs`). The checks that
   existed are partial. Every growth of the table is held to the indices it refiles
   (`table.rs::check_grown`, every build). Every row is looked up at its own index
   (`Seen::check_rows`, debug and `shadow` builds only). Kani covers the shared table's
   insert and look-up (C30). The move enumeration is held to its reference twin
   (`explore/moves/reference.rs::enabled_bindings`, debug and `shadow` only). A release
   look-up that misses, or a worker that drops a move, stores less than `Reach(T)` and gives
   a wrong `ok`.
2. **N5, the rules hold on every stored state.** `Bfs::check_invariants` evaluates every
   rule the run reads (`Checks::reads`) on each admitted state, and `Bfs::check_after`
   evaluates each `after` assertion on each move with `s' != s` (`Bfs::take`). A rule that
   one state is not evaluated on gives a wrong `ok`.
3. **Verdict assembly.** `BfsCone::of_parts` keeps the run's violations, `module_verdict`
   and `verdict` read `found`, `rechecks` and the run's end, `recheck_cones` decides a
   violation the cone does not vouch for, and `Shared::decide_on` (`cli/verify/shared.rs`)
   decides a cone on the entity pass's run of the same system (#209).
4. **Reduced cones.** On a reduced system the stored states are class representatives
   (`core/reduce/`). Lemma 6 says the reduced graph's verdicts are the cone's. Its
   hypotheses are checked at run time (`reduce/lemma5.rs::split_faults`,
   `reduce/lemma6hyp.rs::lemma6_faults`, `reduce/exact.rs::exact_faults`,
   `reduce/hypotheses.rs::rise_faults`, `partition/reference.rs::stable`), and these
   checks fall back to the unreduced cone on a fault. That the reduced run's stored graph is
   closed under the reduced step is fact 1 again.
5. **Runs up to symmetry** (`verify --symmetry always`; off by default).
   `core/explore/orbit.rs::OrbitRun` stores one state per class. The checks that exist are
   A21's member check (`symmetry/canon.rs::perm_fault`) and the group's hypotheses
   (`symmetry/spec.rs::faults`), both once per group or per form. Whether the stored
   classes are closed under the step is fact 1 on canonical forms.
6. **Covered cones.** A cone that `cli/verify/tlc.rs::covering` says another covers is
   `BfsCone::Covered` and `ok` when that one passes (`Covered::covers`). The inclusion it
   reads is not checked again at run time.
7. **z3's `unsat` answers.** A `proved` is a Houdini fixpoint
   (`core/prove/mod.rs::prove`): z3 answered `unsat` for the initial check of
   every formula of the kept set K, and for the step check of K to each member. Each answer
   is read for the check that asked it (`prove/solver.rs::read_batch`, `::answer`, H4). z3
   is trusted (H1). CI replays the samples' and the corpus's queries through cvc5
   (`scripts/smt-replay.py`), but users' runs do not.
8. **K's inductiveness as encoded.** `prove/mod.rs::certify` holds the encoding to the
   native step at one instance, up to 20,000 moves (`prove/encode/step_tv.rs`), and the
   comparisons to the native ones (`prove/encode/compare_tv.rs`), on every proof (B1). It
   evaluates the kept lemmas on explored states (`prove/explored.rs::lemma_faults`) only
   under `RDRA_ISH_CHECK_LEMMAS=1`, which only tests set. `prove/smt/eval.rs::eval_in` is a
   ground evaluator of the printed SMT that does not use z3. Nothing evaluates K's
   inductiveness with it at run time.
9. **`decided_by_proof` on capped cones.** `BfsCone::decided_by_proof` turns a cone that
   stopped at the memory limit, with no violation and every rule proved, into
   `BfsCone::Proved`, which prints `ok` (B16, C24). It rests on facts 7 and 8 at the run's
   bound, and on facts 1 and 2 for the part BFS explored.

All of these share the built system (I1, residual risk 1). A runtime check of a verdict
can remove a fact from this list. It cannot remove the builder, which every engine reads.

## The plan

Each stage says what it establishes, what it does not, and its cost.

### Stage 1: the closure of a complete run (built)

`core/explore/closure.rs::ComponentRun::closure`, called from `cli/verify/bfs.rs::BfsCone::of`
(through `closure_of`) on every complete run of a safety cone whose violations all lifted.
The cone is plain or reduced, but not a run up to symmetry. This covers the cones a cone
covers, and the cones `Shared::decide_on` decides.

- **Establishes.** Five clauses hold. `Initial`: every initial state is stored. `Successor`:
  every successor of every stored state is stored. `Duplicate`: no state is stored twice.
  `Rule`: every stored state satisfies every state rule the run evaluated and did not
  report. `AfterAssert`: every move with `s' != s` from a stored state satisfies every
  `after` assertion the run evaluated and did not report. Membership is read in a hash set
  built from the stored states, unpacked one by one (`States::read_into`). It does not read
  `arena::Seen`, the workers' moves, the parent edges or the edge list. On an unreduced
  system the moves are D13's as stated: every binding `bindings` lists whose pre-state
  guards hold (`pre_guards_hold`), every successor `successors` gives it, and only those
  whose post-state guards hold (`eval`). The guard plans (`each_planned`, `Plan`) are not
  used. Together these show facts 1 and 2 for that run. The stored set holds `Reach(T)`, so
  no rule the run passed fails on a reachable state, whatever the table, the threads and
  the BFS order did. A fault is a tool error: `error[ClosureFault]: <module> [<checks>]:
  <clause>: ...`. The cone's verdict is `tool_error`, the cone covers no other cone, and the
  run ends `tool_error`.
- **Does not establish.** The check shares with the run the initial states
  (`initial_states`), the effects (`each_successor` through `successors`), and the
  evaluator (`eval`, `find_violation`). A builder or evaluator fault passes it. On a reduced
  system the moves are the reduced step BFS takes (`TransitionSystem::moves`), so the check
  shows that the reduced graph is complete. It does not show that the reduction keeps the
  cone's verdicts (fact 4). The check does not cover runs up to symmetry (fact 5), covered
  inclusion (fact 6), anything about a proof (facts 7 to 9), a run a cap stopped, or a run
  past its own cap.
- **Cost and cap.** One more expansion of every stored state, run on the helpers the
  process-wide BFS budget has left (`parallel::Helpers`). It also needs a second, unpacked
  copy of the states in a hash set, about `width + 20` bytes a state, which the memory limit
  does not count. Each recomputed move count so far equals the run's own (`moves`). The
  check is skipped past `CLOSURE_STATES` (2^20) stored states or `CLOSURE_MOVES` (2^24)
  moves read, and the cone's line then says `closure not checked: over 1048576 states or
  16777216 moves`. Measured on 4 cores, release build, two runs each:
  - patent-ops, `verify --no-prove` (z3 absent here; the header is `verify`): 7 of 8 safety
    cones checked, the largest of 202,569 states in about 130 ms. One cone of 1,341,707
    states is past the cap. Wall 2.0 to 2.2 s before, 2.4 s after; user CPU 4.5 to 4.7 s
    before, 5.2 to 5.4 s after; max RSS unchanged. With a cap of 2^21 states that cone was
    checked too, in about 1.0 s, and user CPU rose by 70%, which is why the cap is 2^20.
  - oidc-auth at its header flags `--instance-count 1 --deny-undecided` (with `--no-prove`
    for the same reason): 9 of 9 checked, wall 3.1 s before and 3.3 to 3.6 s after, user
    CPU 5.1 s before and 5.8 to 6.2 s after.
  `RDRA_ISH_CLOSURE_STATS=1` prints one stderr line per run with what the check read and
  how long it took.

### Stage 2: runs up to symmetry, and a larger cap

- **What.** On an `OrbitRun`, check that every initial state's canonical form is stored and
  that the canonical form of every successor of every stored state is stored, with the
  successors recomputed as in stage 1 and canonicalized by `Canon::canonical`. Also charge
  the check's copy of the states to `Caps::memory` (`Charge::hold`) and skip it when the pool
  has no room, so the state cap can rise.
- **Establishes.** The stored classes are closed under the step, up to the canonicalizer:
  fact 5's closure half.
- **Does not establish.** A21's invariance (the rules read the same on a whole class), which
  the canonicalizer and the group's hypotheses carry.
- **Cost.** About stage 1's per state, plus one canonicalization per move. That is about
  what the orbit run spends per move, so it costs about one more run on its helpers.

### Stage 3: covered cones and the rule clause off the evaluator

- **What.** (a) Check `Covered::covers` again when a covered cone is reported `ok`: the
  covering cone's checks include the covered cone's, and its vars include the covered
  cone's (fact 6). (b) On a model in the semantic reference's subset, evaluate stage 1's
  rule clause through the reference too (`refcheck.rs::Decoder::state` and
  `RefModel::breaks`), on runs up to a smaller cap.
- **Establishes.** (a) removes fact 6. (b) makes the rule clause independent of `eval` and
  `find_violation` on the subset.
- **Does not establish.** (b) still shares the parser, `build_model` and the decoding of a
  native state (I1).
- **Cost.** (a) is a set comparison per covered cone. (b) decodes each state once (one
  `RState` per stored state) and evaluates each rule in the reference: an estimated two to
  five times stage 1's cost per state, so its cap is lower.

### Stage 4: a `proved` held to native states and a second evaluator

- **What.** (a) Turn `prove/explored.rs::lemma_faults` on in users' runs under a cap, and
  extend it from the kept lemmas to every proved rule. Where a complete safety run of a cone
  that holds the formula exists, read that run's stored states, which stage 1 has already
  checked, so no cone runs again. (b) At one instance per entity, enumerate every state of
  the system's own domain that satisfies K (K is a set of `Formula`s), step it natively, and
  evaluate K on each successor with `prove/smt/eval.rs::eval_in`. Only systems whose
  one-instance state space is under a cap are enumerated.
- **Establishes.** (a) No proved rule or kept lemma fails on a reachable state at the run's
  bound. That much a proved rule already shows through BFS, but a kept lemma does not. (b) K
  is inductive at one instance, checked without z3, which is fact 7 at that bound and the
  bound where `step_tv.rs` already compares the encoding.
- **Does not establish.** Inductiveness at more rows (Lemma U, B2), which still rests on z3
  and the encoding.
- **Cost.** (a) One evaluation per formula per stored state, on states stage 1 already
  unpacks. (b) The one-instance state space: small on the samples (oidc-auth's largest
  one-instance cone has 30,277 states) and capped elsewhere.

### Stage 5: `decided_by_proof` only on a checked proof

- **What.** Let `BfsCone::decided_by_proof` turn a capped cone into `ok` only when stage 4
  (b) checked every formula K needs for its rules, and say `decided by proof (not checked
  at one instance)` on its line when the cap skipped it.
- **Establishes.** A wrong `proved` that a native counterexample at one instance would show
  no longer decides a memory-capped cone (narrows B16 and C24).
- **Does not establish.** Past one instance a capped cone still rests on z3 (facts 7 and 8).
- **Cost.** None beyond stage 4.
