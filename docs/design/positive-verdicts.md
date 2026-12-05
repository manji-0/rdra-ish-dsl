# Checking positive verdicts at run time

Status (2026-12-06): stage 1 is built (`core/explore/closure.rs`) and runs in `shadow`
builds, not in a release `verify`. Stage 4 is built but for
reading the states of complete safety runs, and stage 5 on it (`core/prove/explored.rs`,
`core/prove/encode/step_tv.rs`, `core/prove/encode/inductive_tv.rs`,
`cli/verify/bfs.rs::decided_by_proof`): what is built is marked so below. Stages 2 and 3 are
a plan; their costs are estimates.

A counterexample is checked before it prints: it replays through the step relation, fails
its check, and (C20) holds to the semantic reference (N16, T8). A liveness `ok` of a plain
run is checked too: the search's witness is held to N9's criterion
(`core/explore/liveness/certify.rs::ComponentRun::search_faults`), and up to symmetry to
A23's (`core/explore/orbit/liveness/certify.rs::Product::search_faults`). A release build
gives a safety `ok` and a `proved` no such check: [residual risk 2](../theory/README.md#residual-risks),
claims T8 and B16, and C24 of [certificate-plan.md](./certificate-plan.md). This note lists
what those verdicts rest on, and the stages that close the gap.

Paths are written as in [the claims inventory](../theory/claims.md), whose IDs this note
uses: `core/` is `crates/rdra-ish-core/src/lifecycle/` and `cli/` is `crates/rdra-ish-cli/src/`.
A path with neither prefix is under `core/`.

## What an `ok` and a `proved` rest on

A safety cone's `ok` is `BfsCone::verdict` (`cli/verify/bfs.rs`) returning `Outcome::Ok`.
It rests on these facts. A release build checks none of them on the verdict itself; stage 1
does for facts 1 and 2 in a `shadow` build.

1. **N1, the stored graph is closed.** A complete run stores every reachable state:
   `core/explore/bfs.rs::Bfs::go`, `::explore`, `::admit_packed`, with membership in the
   packed table `core/explore/arena.rs::Seen` (`table.rs`, `segments.rs`). The loop is
   proved over an abstract step function and an abstract set whose look-up returns only
   stored states (`proofs/lean/RdraIsh/BfsClosure.lean`), which the byte comparison of
   `Seen::find_hashed` gives. That the table misses no row only bears on the state count, and
   is checked in part. Every growth of the table is held to the indices it refiles
   (`table.rs::check_grown`, every build). Every row is looked up at its own index
   (`Seen::check_rows`, debug and `shadow` builds only). Kani covers the shared table's
   insert and look-up (C30). The move enumeration is held to its reference twin
   (`explore/moves/reference.rs::enabled_bindings`, debug and `shadow` only). A worker that
   drops a move stores less than `Reach(T)` and gives a wrong `ok`; a release look-up that
   misses stores a state twice, which the Lean proof shows loses none. Stage 1 catches either
   in a `shadow` build.
2. **N5, the rules hold on every stored state.** `Bfs::check_invariants` evaluates every
   rule the run reads (`Checks::reads`) on each admitted state, and `Bfs::check_after`
   evaluates each `after` assertion on each move with `s' != s` (`Bfs::take`). A rule that
   one state is not evaluated on gives a wrong `ok`. The loop's part is proved in Lean
   (`BfsClosure.lean`), and the admission check's skip of a rule by N5's proof.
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
   comparisons to the native ones (`prove/encode/compare_tv.rs`), on every proof (B1). Before
   stage 4 it evaluated the kept lemmas on explored states (`prove/explored.rs`) only under
   `RDRA_ISH_CHECK_LEMMAS=1`, which only tests set, and nothing evaluated K with
   `prove/smt/eval.rs::eval_in`, a ground evaluator of the printed SMT that does not use z3.
   Stage 4 (a) and (b') below now hold every formula of K to the states in hand on every
   proof, and stage 4 (b) holds K's inductiveness, at one instance per entity, to every native
   state where K holds, reached or not.
9. **`decided_by_proof` on capped cones.** `BfsCone::decided_by_proof` turns a cone that
   stopped at the memory limit, with no violation and every rule proved, into
   `BfsCone::Proved`, which prints `ok` (B16, C24). It rests on facts 7 and 8 at the run's
   bound, and on facts 1 and 2 for the part BFS explored. Since stage 5 it does so only when
   stage 4 read every formula of K on some explored state and found none false.

All of these share the built system (I1, residual risk 1). A runtime check of a verdict
can remove a fact from this list. It cannot remove the builder, which every engine reads.

## The plan

Each stage says what it establishes, what it does not, and its cost.

### Stage 1: the closure of a complete run (built, run under `shadow`)

`core/explore/closure.rs::ComponentRun::closure`, called in a `shadow` build from
`cli/verify/bfs.rs::BfsCone::of` (through `ComponentRun::shadow_closure`) on every complete run
of a safety cone whose violations all lifted. The cone is plain or reduced, but not a run up
to symmetry. This covers the cones a cone covers, and the cones `Shared::decide_on` decides.
A release `verify` does not run it. The loop it checks is proved over an abstract step
function and an abstract exact set (`proofs/lean/RdraIsh/BfsClosure.lean`, N1 and N5 of
[native.md](../theory/native.md#explicit-state-exploration)), and the check holds each run of
a `shadow` build to the facts that proof reads off the code. CI's shadow job runs that build
over the samples and the corpus.

- **Establishes.** Five clauses hold. `Initial`: every initial state is stored. `Successor`:
  every successor of every stored state is stored. `Duplicate`: no state is stored twice.
  `Rule`: every stored state satisfies every state rule the run evaluated and did not
  report. `AfterAssert`: every move with `s' != s` from a stored state satisfies every
  `after` assertion the run evaluated and did not report. Membership is read in a hash set
  built from the stored states, unpacked one by one (`States::read_into`). It does not read
  `arena::Seen`, the workers' moves, the parent edges or the edge list. On an unreduced
  system the moves are D13's as stated: every binding `bindings` lists whose pre-state
  guards hold (`pre_guards_hold`), every successor `successors` gives it, and only those
  whose post-state guards hold (`eval`). The guard plans (`each_masked`, `Plan`) and the step
  cache are not used. Together these show facts 1 and 2 for that run. The stored set holds
  `Reach(T)`, so no rule the run passed fails on a reachable state, whatever the table, the
  threads and the BFS order did. A fault panics with `shadow: closure of <targets>:
  <clause>: ...`.
- **Does not establish.** The check shares with the run the initial states
  (`initial_states`), the effects (`each_successor` through `successors`), and the
  evaluator (`eval`, `find_violation`). A builder or evaluator fault passes it. On a reduced
  system the moves are the reduced step BFS takes (`TransitionSystem::moves`), so the check
  shows that the reduced graph is complete. It does not show that the reduction keeps the
  cone's verdicts (fact 4). The check does not cover runs up to symmetry (fact 5), covered
  inclusion (fact 6), anything about a proof (facts 7 to 9), a run a cap stopped, a run past
  its own cap, or any run of a release build.
- **Cost and cap.** One more expansion of every stored state, on the helpers the
  process-wide BFS budget has left (`parallel::Helpers`), and a second, unpacked copy of the
  states in a hash set, about `width + 20` bytes a state, which the memory limit does not
  count. The check is skipped past `CLOSURE_STATES` (2^20) stored states or `CLOSURE_MOVES`
  (2^24) moves read, and the skip is counted as the `closure` twin's. In a release `verify
  --no-prove` at `RDRA_JOBS=1` it cost 10% of the instructions on patent-ops and 15% on
  insurance-claim-ops, which is why a release build leaves it out.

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

### Stage 4: a `proved` held to native states and a second evaluator (built in part)

- **What.** (a) **Built.** On every proof that proves a rule or keeps a lemma, users' runs
  included, `prove/explored.rs::kept_faults` evaluates every formula of the kept set K (each
  proved rule and each kept lemma) with the native `eval` on the states the miner's runs stored:
  `prove/mine.rs::mine` hands them over (the packed states and the cone's system), so no cone
  runs again. Each formula is read on one run at the run's bounds and one on the twin at one
  instance whose cone holds every var it reads; a cone that leaves a raised mark out keeps no
  states. (b') **Built.** In the same proof, the one-instance step check
  (`prove/encode/step_tv.rs::step_faults`) evaluates every formula of K as `Enc::holds`
  encodes it, by `eval_in`, in every initial state and every state a checked move reaches,
  expanded or not. Every such state is reachable at one instance, so this holds K's
  inductiveness to the native moves on the states in hand: from a state where K holds, every
  native successor satisfies K. A failure of either is a fault (`Proof::fault`): the proof
  proves nothing, `verify` prints `fault: a check of the proof failed, so it proves no rule (a
  tool bug): ...` and ends `tool_error`, and a debug or `shadow` build panics. What the two
  read is `Proof::held` (`prove::Held`). `RDRA_ISH_KEPT_STATS=1` prints one stderr line per
  proof with what they read and how long they took. (b) **Built.** In the same proof,
  `prove/encode/inductive_tv.rs::inductive_faults` holds K's inductiveness to the native step
  at one instance per entity, on the same system as (b'), without z3. z3's step check is
  `Decl ∧ ⋀K ∧ Step_a ∧ ¬k'`, and `Decl` holds of the structure of every native state of the
  domain, reached or not: each var in its domain and `nil` absent. It does not say that an
  absent row holds base values; that is a built-in lemma, in K when the proof needed it. The
  structures at one instance, one slot and `nil` per sort, are among the ones z3 ruled out.
  So the check takes the native states of the domain where every formula of K holds as
  `Enc::holds` encodes it, by `eval_in`, takes every native move from each, and evaluates K on
  each successor the same way. One instance of a large sample has 2^55 to 2^136 states in its
  domain, so the states are not enumerated whole. Per action `a`, the formulas of K it may
  break (those reading a var `action_writes` names, the ones Houdini checks against `a`) are
  grouped into slices. A slice enumerates the cells of the vars `a` reads and those its
  formulas read, every other cell at base. It is pruned by every conjunct of a formula of K
  that reads only those cells, and by what a move of `a` needs at one instance, where each
  param binds slot 0: each param's existence and each pre-state guard. That holds the
  projection of every state of K that `a` moves from. A successor that breaks a formula there
  is a candidate. The other cells are searched for values under which all of K holds, one
  component of the formulas at a time. With none, the candidate is no projection of a state of
  K and is dropped. Otherwise the move is taken again from that whole state. A successor that
  breaks K by a step the encoding admits (`step_tv::check_move` finds values for its fresh
  constants) is a model of a query z3 answered `unsat`: a fault, as for (a) and (b'). A move out
  of K that the encoding does not admit is an escape. Claim B1 is about reachable states, so an
  escape is counted, not a fault, and the check then shows nothing. Every initial state at one
  instance must satisfy K too. `Held::inductive` (`prove::Inductive`) records whether the check
  ran, its slices and how many finished, the states and moves read, and the escapes and open
  candidates. A candidate is open when its whole state's move stays in K, which would mean the
  slicing missed a read. `Inductive::closed` says every slice finished with no escape and none
  open; `RDRA_ISH_KEPT_STATS=1` prints it. Reading the stored states of complete safety runs,
  which stage 1 checks in a `shadow` build, instead of the miner's is not built: `BfsCone::of` drops a run's
  states once its verdict is read, and the proof runs beside BFS.
- **Establishes.** (a) No formula of K fails on a state the miner's runs reached, at the run's
  bound and at one instance. For a proved rule BFS already shows as much on its own states; for
  a kept lemma nothing else does. (b') No formula of K fails, as z3 reads it, on a state the
  one-instance step check reaches, which ties the encoding of K to the native states, and no
  native move from such a state leaves K. (b), when closed, shows K, as the encoding reads
  it, an inductive invariant of the native system at one instance per entity and the run's Int
  bound, without z3: with the initial states, every state reachable there satisfies it. That is
  fact 7 at that bound. A K that some native step leaves from a state of K, reached or not, by
  a step the encoding admits, is a fault.
- **Does not establish.** That K is inductive past one instance per entity: a `proved` wrong
  only there passes, and still rests on z3 (fact 7) and the encoding (fact 8, Lemma U, B2). The
  states (a) and (b') read are bounded: the miner's runs stop at `STATE_CAP` (50,000 states
  each), the step check at its move cap, and each evaluation count at its cap. (b) does not run
  on a reduced twin, or on a system with more than 2^16 initial states at one instance, and
  shows nothing when a slice passes its share of the cap or a move escapes. Its slices rest on
  the reads `ts.pred_reads` and `action_reads` compute, which Houdini's `breaks` and the cones
  rest on too: a read they miss can hide a state from a slice, and the open count sees only the
  case where a candidate's whole state disagrees. The checks share the built system with the
  run (I1), (a) shares `eval`, and (b') and (b) share `eval_in`, the encoding's text and the
  native step (`each_raw_move`). The pruning by a move's needs is held to the search without
  it in a debug build, on slices of at most 2^14 assignments.
- **Cost and cap.** (a) is capped at `explored::KEPT_EVALS` (2^22) evaluations of a formula on
  a state, past which each formula is read on the first states of its runs only; (b') at
  `encode::KEPT_STEP_EVALS` (2^18), the first initial state read whatever the cap. Measured
  without z3 (none on the machine), on an upper bound of K: every rule, every built-in helper
  lemma and every mined candidate that holds on the states read, as Houdini would leave them at
  most; release build, 4 threads. oidc-auth at its header flags `--instance-count 1` (646
  formulas): (a) 191 ms for 3.8 M evaluations (capped), (b') 160 ms against 84 ms for the step
  check without K (405 states read at one instance). patent-ops at `verify`'s two instances (528
  formulas): (a) 65 ms for 2.3 M (capped), (b') 171 ms against 86 ms. insurance-claim-ops (448
  formulas): (a) 275 ms for 3.3 M (capped), (b') 303 ms against 114 ms. The miner's runs those
  states come from cost 0.8 to 1.9 s and run anyway. The states the miner hands over are held
  until the rounds end and are not charged to `Caps::memory`: 2.7 MB packed on oidc-auth, 5.3 MB
  on patent-ops, 7.2 MB on insurance-claim-ops, 11 MB on clinic-ops, 3.9 MB on food-permit-ops.
  A real K is a subset, so a real proof costs at most this; instructions retired on a real
  proof were not measured. (b) is capped at `inductive_tv::INDUCTIVE_NODES` (2^24) partial
  assignments, shared evenly among the slices; a slice that passes its share stops, is not
  counted as finished, and fails nothing. A part of a formula over at most 2^10 assignments of
  its cells is evaluated once per proof into a table, which the searches read. Measured
  without z3 on the upper bound of K above, less each formula a fault of (b) named, dropped
  round by round until none did: a fault there is a model of z3's step query, so Houdini drops
  those formulas too. Release build, 4 threads, the last round's check. oidc-auth at
  `--instance-count 1`: 580 of 646 formulas left, all 1,065 slices finished, 9,896 states and
  25,579 moves read, 113 ms. patent-ops at `verify`'s two instances: 529 of 538, 1,061 slices,
  31 ms. insurance-claim-ops: 451 of 565, 401 slices, 108 ms. food-permit-ops: 536 of 571, 826
  slices, 92 ms. clinic-ops: 700 of 776, 940 of 943 slices (3 passed their share searching for
  a whole state), 236 ms. ec-site 6 ms, personal-info 1 ms. No run had an escape or an open
  candidate. The most partial assignments one slice visited was 3,281, and one check 250,000.
  The miner's runs cost 0.8 to 4.9 s on the same samples.

### Stage 5: `decided_by_proof` only on a checked proof (built on stage 4)

- **What.** `BfsCone::decided_by_proof` turns a capped cone into `ok` only when
  `Proof::held` says stage 4 read every formula of K on at least one explored state
  (`Held::complete`; a formula that failed is a fault, which proves nothing). A formula is
  unread when no mining run holds every var it reads and neither check at one instance ran (a
  twin past their initial-state caps, a reduced twin, or no twin). Then the cone stays
  `not decided`, its line says `not decided by proof: no explored state was read for <n> of
  the <m> formulas of the proof's kept set (<formulas>)`, and the proof prints a `note:` with
  the same reason (`cli/prove.rs::unchecked`). A run whose checks all read K decides the same
  cones as before. Stage 4 (b) leaves the gate as it is. A fault of (b) proves nothing, so no
  cone is decided by such a proof. A closed (b) does not relax the gate, as there is nothing to
  relax: (b) evaluates every formula of K on every initial state at one instance, and those
  count as read, so a proof it ran on has no unread formula. Nor does it tighten the gate to require (b) closed. (b) is about one instance
  per entity, while a capped cone is decided at the run's bound, where the proof still rests on
  z3. Requiring it would leave undecided the cones of models whose slices pass the cap or whose
  twin is reduced, and show nothing more at that bound.
- **Establishes.** A wrong `proved` that a state of the miner's runs or of the one-instance
  step check shows, or that is not inductive at one instance where (b) finished, no longer
  decides a memory-capped cone (narrows B16 and C24), and no capped cone is decided by a proof
  part of whose K no state was read for.
- **Does not establish.** A wrong `proved` that is wrong only past one instance per entity, or
  at one instance only where (b) did not finish; there a capped cone still rests on z3 (facts
  7 and 8).
- **Cost.** None beyond stage 4.
