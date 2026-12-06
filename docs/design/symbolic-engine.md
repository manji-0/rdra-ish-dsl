# A symbolic set engine for `verify`

<!-- constrained-by ../engine-agreement.md -->
<!-- constrained-by ./cone-soundness.md -->

Status (2026-12-06): stages 1.1 (#734), 1.2 (#737), 1.3 without the recanon split (#736,
#743) and 1.4 (#741) are built (`crates/rdra-ish-core/src/lifecycle/symbolic/`), and the
engine is on by default in `verify`: it decides plain and reduced cones, under a cost guard,
past the 4294967295 states explicit BFS numbers too.
`RDRA_ISH_SYMBOLIC=0` turns it off and leaves every cone to explicit BFS. The later stages
are design. The prototypes
and their logs are recorded in #256 and in [Evidence](#evidence).

Explicit BFS, which `verify` runs on each cone the engine does not decide, enumerates every
reachable state, keeps the whole graph, and then reads its checks from that graph. The sample cones are products of small
row lifecycles with local guards. Held as a multi-valued decision diagram (MDD), the reachable
set of such a cone takes hundreds to a few thousand nodes, and saturation computes it in
milliseconds. This note defines a symbolic engine that computes each cone's reachable set
that way and decides the cone's checks from the set. It also gives the order in which to
build the engine.

## Contents

- [Why](#why)
- [Owner decisions](#owner-decisions)
- [The engine](#the-engine)
- [When the engine decides and when it falls back](#when-the-engine-decides-and-when-it-falls-back)
- [Soundness](#soundness)
- [Stages](#stages)
- [Evidence](#evidence)
- [Open questions](#open-questions)

## Why

- **The current samples gain moderately.** The gate prototype, which used a cap trick, saw
  −20% to −35% wall on patent-ops, food-permit-ops and clinic-ops. It saw no change on
  oidc-auth and insurance-claim-ops. Peak RSS fell by 20% to 57%. These numbers must be
  measured again once the engine is integrated.
- **Larger models gain far more.**
  - With the reduction off, all of food-permit-ops (1.77×10^10 states) took 288 ms at 37 MB.
    Explicit BFS took 5,810 ms and 1,011 MB.
  - At 3 instances, patent-ops (4.5×10^14 states) took 13 s and food-permit-ops
    (4.8×10^16 states) took 48 s.
  - Explicit BFS grows with the state count. This engine grows with the diagram, which stays
    small on these models. Raising the default bounds depends on this engine.
- **The rest of the run sets the floor.** On the current samples, the proof (0.8 to 2.6 s),
  the partition's S runs and the cones with a finding stay explicit.

## Owner decisions

Decided 2026-12-06 (#256):

1. **Counts (A1).** `verify` prints the same counts as today, including the reduced counts
   of reduced cones.
2. **A cone explicit BFS would stop on.** A cone whose set passes `MOST_STATES`
   (4294967295, `u32::MAX`), the most states one explicit BFS run numbers, is decided from
   the set, and its count prints past `u32` (answered 2026-12-06). A cone under that count
   that explicit BFS might stop on at the memory limit still runs explicitly. See
   [the fallback rules](#when-the-engine-decides-and-when-it-falls-back).
3. **Exact mining.** Mining from the engine's sets may change the proof's lines.
4. **Traces.** Any valid counterexample may be printed; it need not be a shortest one. The
   change of trace is a separate PR.
5. **Bounds.** Larger default bounds are decided by measuring large models with the engine.

## The engine

- **Representation.** A cone's reachable set is held as an MDD over the cone's cells, in a
  variable order computed by FORCE from the actions' read and write sets. The order is
  deterministic: fixed f64 operations, a stable sort, and an unseeded hash.
- **Relations are learned, not compiled.** For each action, the engine asks the existing move
  generator for the successors of each distinct projection of the set onto the cells the
  action reads (`Plan::reads`, the step cache's key). The move generator is the only
  semantics; the engine adds no second interpreter.
- **Saturation.** The engine computes the fixpoint by saturation (Ciardo et al., TACAS 2001),
  and learns relations on the fly as new projections appear (Blom, van de Pol and Weber,
  CAV 2010).
- **Reduced cones.** A reduced cone is learned through the reduced move function:
  - a steady T action reads `Plan::reads`;
  - a non-steady T action reads `Plan::reads` plus the class key, and applies `recanon`;
  - the class moves form one group that reads the key.

  This keying is built (stage 1.3), and the engine decides reduced cones from it (#743). On
  insurance-claim-ops' three largest reduced cones it
  asks 569 k to 605 k projections, 449 k to 503 k of them of the recanon groups, and the call
  budget makes the engine give up on them in 54 to 156 ms. Splitting each recanon group into
  the action's own reads (283 to 1,187 projections per cone) and a class part removes most of
  those, but not enough: the steady T actions ask 75.8 k to 88.6 k projections and the class
  moves 26.7 k to 31.2 k, so a split cone still asks about 104 k to 120 k, twice the budget.
  The split also needs the relational product of a raw step and its recanon inside one event,
  which `saturate.rs` does not build.
- **Readers.** Each reader runs its own code on the distinct projections of the set onto the
  cells it reads. A reader that reads edges uses the learned relations. The deadlock check
  (N14) is a backward closure on the learned relations, constrained to the reached set.
  - The readers that count self-loops (whether an action runs, a `chooses` value's arm, the
    `ran` of an `after` step) read the moves that write nothing, which the learner records
    beside the relations.
  - The vacuity of a rule or an `after` target (`VacuousRule`) is a reader too: it reads the
    premises' cells and the ends of the assert's steps.
  - No reader reads entity views, which `check`, `states` and the language server gather.
  - On a reduced cone the readers read the reduced run, as explicit BFS's readers do: R is
    the reduced run's set, with the S cells at their class's representative, and a move is
    labelled as explicit BFS labels its edge (`moves_of_into`). A T action's moves are its
    group's, the recanon included. Explicit BFS labels a class move with the S action that
    ends its path; the engine's class group does not tell these apart, so a cone where a reader
    would read an S action runs explicitly (`fallback=s_action`). None does on the samples or
    the corpus: the checks a reduced cone keeps step on T actions only
    (`drop_unreadable_checks`), and an S action writes no T entity. The deadlock check takes
    every relation, the class moves' and the recanon groups' included, as `leave_cells` takes
    every edge.

## When the engine decides and when it falls back

The engine decides a cone only when its output is byte-identical to explicit BFS's, or when
its count passes `MOST_STATES` (decision 2), where explicit BFS cannot finish. In every
other case it hands the cone to explicit BFS, which then runs as today.

| Case | What happens |
|---|---|
| The engine spends more than its interpreter-call budget (about 50 k calls) | Explicit BFS. Most winners took 7.5 k to 17 k calls; microblog-oidc's reduced cone of 59,949 states took 44 k and tied with explicit BFS. Losers took 570 k to 605 k. |
| The engine's work passes the cost guard (`fallback=gave_up_cost`) | Explicit BFS. See [the cost guard](#the-cost-guard). |
| A reader finds a finding | Explicit BFS, for the trace and the `held` states. Stage 3 changes this. |
| The count exceeds `--max-states` (`fallback=state_cap`) | Explicit BFS, which stops and prints `not decided`. The count is compared before it narrows, so a count past `usize` is past every cap. |
| The count exceeds `MOST_STATES`, within `--max-states` | The engine decides it, whatever the memory limit. Explicit BFS would stop at `MOST_STATES` or at the memory limit. |
| Explicit BFS might reach the memory limit, within `MOST_STATES` | Explicit BFS. See [the memory rule](#memory). |
| A reader of a reduced cone would read an S action, whose moves are class moves (`fallback=s_action`) | Explicit BFS. No sample or corpus case has one. |
| A check the engine does not read (`always`, `stable`, `precedes`, liveness, `can_reach`) | Explicit BFS for that run. |
| The run gathers entity views (`check`, `states`, the language server) | Explicit BFS. |
| The run has a deadline (`Caps::until`) | Explicit BFS, which may stop at it. |
| A later pass reads the run's graph: `verify`'s entity cone whose system is a safety or property cone's (`every_check`, `Shared::decide_on`, which reads the closure check, the peak and the liveness verdicts) | Explicit BFS. |
| A reader's projection passes 2^20 rows | Explicit BFS. |
| A later cone with an equal plan (`run_cones`' twins) | It does not share a run decided from the set, which read the first cone's targets only: the engine decides it again for its own. |
| The partition's S runs, orbit runs, mining | Explicit, as today. These runs do not go through the cone runs the engine decides. |

The proof's check of its kept set on explored states (`prove/explored.rs`) reads the states
of the miner's own runs, not the cone runs of the entity pass, so the engine needs to supply
nothing there.

### Memory

A cone the engine decides holds no store. Explicit BFS would have held at most
`store_bytes` at the count, with every state's moves bounded by the most moves any projection
learned (self-loops included), the unpacked width, 4-byte binding ids and the widest blocks of
targets. `store_bytes` never under-estimates the store at a run's end.

- The engine keeps a decision only while that bound, with the bounds of the cones it decided
  before in the same pass, stays within a quarter of the room left (`run_cones`). Explicit BFS
  could then not have stopped at the limit on the cone.
- A cone past `MOST_STATES` states has no bound (`Decided::bound` is `None`) and adds
  nothing to the others: explicit BFS stops on it at any memory limit, so no limit tells
  whether it could have finished. Stopped, a cone of entity targets alone is released
  (`ComponentRun::release`), so the cones after it have the room they have after the
  decision.
- The cones after a decided cone have more room than they would have had with the engine off
  (`RDRA_ISH_SYMBOLIC=0`), by at most those bounds. Output differs only where such a later
  cone stops at the memory limit with the engine off: with it on it may finish. The samples
  never stop there.

The call budget counts interpreter calls, which do not depend on the machine. A node budget
does not separate the cones that gain from those that lose: food-permit-ops' winning cone
built 133 k nodes, and insurance-claim-ops' losing cones built 133 k to 218 k.

### The cost guard

A cone within the call budget can still cost the engine more than explicit BFS. Clinic-ops'
reduced cones of 8,723 states took 240 to 250 ms against 4 ms explicit. The guard
(`learn::over_cost`) stops the engine once its work passes what explicit BFS would spend on
the set so far:

`2 × projections + relation cells / 40 > 5,000 + count`

- **The terms.** All three are counts, so the guard stops a cone at the same point on every
  machine. It is checked before each group asks its new projections and before the relations
  are built again, so the engine never pays for the step that crosses it. The count is that of
  the set so far, which only grows.
- **The weights** are times measured on the six large samples, in microseconds. A projection
  costs about 2 (0.4 to 4.7 across cones). A relation cell costs about 1/40: each round
  builds every relation again from its tuples, at a steady 26 ns a cell. Explicit BFS costs
  about 1 a state (0.3 to 2.3). The slack of 5,000 lets every cone spend about 5 ms first.
- **No node term.** Saturation's nodes cost 0.9 to 2.3 µs each, but food-permit-ops'
  winning cone of 4.8 M states makes more nodes than its count in its early rounds, so a node
  term stops it.
- **What it stops.** Replayed on every cone of the six samples, it stops every cone where
  the engine took over 10 ms and lost. It stops no cone where the engine won by more than a few
  percent: the two cones near the line are ties, microblog-oidc's reduced cone of 59,949 states
  (stopped; 128 against 131 ms) and insurance-claim-ops' of 39,205 (decided; 35 against
  36 ms). A stopped cone costs the engine 4 to 40 ms before it falls back.
- **What it lets through.** The slack admits small losers, each at up to about 7 ms of engine
  time: patent-ops' reduced cone of 549 states (7.6 against 0.4 ms explicit) and clinic-ops'
  six small reduced cones (26 ms of engine time against 3 ms explicit, in all).
- **Sensitivity.** Halving or doubling one weight, the slack or the rate of explicit BFS
  flips the verdict on five cones, all near the line:
  - food-permit-ops' reduced cone of 23,601 states (114 against 25 ms) passes at twice the
    rate of explicit BFS;
  - clinic-ops' plain cone of 78,752 states, which the engine decides in 28 ms, stops at twice
    the weight of a projection, as does its plain cone of 315 states, also at half the slack;
  - patent-ops' cone of 549 stops at half the weight of a cell or half the slack;
  - insurance-claim-ops' tie of 39,205 stops at three of them.
- **The call budget too.** The guard stops cones that would pass the call budget, sooner:
  insurance-claim-ops' reduced cones of 0.8 to 4.6 M states after 5 to 10 ms rather than 58
  to 162 ms.

## Soundness

- **Twin.** Explicit BFS is the engine's twin under the `shadow` feature. A give-up past a limit
  (budget, cost guard, nodes, count) passes; any other give-up on a cone explicit BFS
  completed fails the run, since it means the learned moves disagree with explicit BFS's. A
  cone the cost guard stops has no set to compare. Otherwise the engine's set and
  count must equal explicit BFS's, and each reader's verdict must equal the explicit one.
  CLAUDE.md treats a reference that costs a second whole BFS as no twin. Here the explicit
  path is the twin itself, and it already runs in the `shadow` job. A cone past `MOST_STATES`
  states has no twin, since explicit BFS cannot run it to its end: `symbolic_readers` counts
  it as skipped. Its set holds every reachable state by the run-time certificate below, and
  its count is exact because saturation builds the least such set (`SymCert.eq_reach_of_least`);
  `verify_cli.rs::the_symbolic_engine_decides_a_cone_past_the_states_bfs_numbers` holds one
  such count to its closed form. No sample or corpus case has one at its flags.
- **Run-time certificate.** In every build, before the engine decides a cone and before its
  readers read the set, it checks (`symbolic/certify.rs`):
  1. the initial states are in R;
  2. for every learned move, image(R) ⊆ R, through relations built again from the moves the
     learner recorded. A move that writes nothing maps a state to itself and needs no check;
  3. every projection of R onto a group's reads (`Plan::reads`, with the class key for a
     recanon group or the class moves) was asked of the move generator, and its two calls
     passed the two-fill check.

  It enumerates no state: 1 walks one path per initial state, 2 walks R against itself
  through each relation without building the image, and 3 projects R once per group, as one
  round of the learner does. A failed certificate is a bug of the engine: the cone runs
  explicitly (`fallback=uncertified_*`), and a `shadow` build panics with
  `shadow: symbolic::certificate:`. `RDRA_ISH_SHADOW_STATS` counts the checks
  (`symbolic_certificate`).
- **What the certificate rests on.** Condition 3 makes the learned moves the move
  generator's on R only if a step's moves depend on no cell outside its group's reads. That is
  the assumption the step cache already makes of `Plan::reads`. The two-fill check catches a
  step that reads a cell outside them only where the two fills tell the values apart, so the
  certificate does not prove it. The `shadow` twin does hold the set to explicit BFS's.
- **Lean proof.** `proofs/lean/RdraIsh/SymbolicCert.lean`. A set meeting conditions 1 and 2,
  on which the steps are the learned moves, holds every reachable state (`SymCert.covers`).
  Condition 3 makes the steps on R the learned moves when a step depends only on its reads
  (`SymCert.step_iff_learned`). The certificate shows R ⊇ Reach only. A count equal to explicit
  BFS's would close the gap (`SymCert.eq_reach_of_length`), but a release build that skips
  BFS has no count to compare with. Equality instead rests on saturation building R as the
  least set that holds the initial states and is closed under the learned moves
  (`SymCert.eq_reach_of_least`). The random test of `saturate.rs` checks that property
  against an explicit closure, and the `shadow` twin checks it on every cone. The proof does
  not depend on #730's closure proof.
- **Engine off is unchanged.** A test checks that `verify` under `RDRA_ISH_SYMBOLIC=0` prints
  what it prints with the engine on, and that the engine prints nothing then.

## Stages

Each stage is one or more PRs, and each PR ends in a state that can be checked.

1. **The engine behind a flag.**
   1. **Sets only.** The MDD library, the learner on `Plan::reads`, the reachable set and
      count of plain (unreduced) cones, and the call budget, built behind a flag that was off
      by default and is now on (stage 2). No reader decides anything from the set. Under
      `shadow`, the set and count are compared with explicit BFS, with a counter for `RDRA_ISH_SHADOW_STATS=1` and a planted
      bug that the twin catches.
   2. **Readers.** In the order the gate measured them: reached values, `NeverRuns`,
      invariants, `after` assertions, arms, and N14 deadlocks, then vacuity. With the engine
      on, a plain cone that the engine decides with no finding skips explicit BFS. Built
      (#737): `symbolic/decide.rs`, `read.rs` and `deadlock.rs`. Under `shadow` each reader's
      verdict is held to explicit BFS's (`symbolic_readers`), and
      `scripts/symbolic-diff.sh` compares the output with the engine on and off on every sample
      and corpus case.
   3. **Reduced cones.** The reduced keying above, then the split of recanon groups. Built
      without the split (#736, #743): with the engine on, a reduced cone the engine decides
      with no finding skips explicit BFS, under [the cost guard](#the-cost-guard). Under
      `shadow` the readers of a reduced cone are counted apart (`symbolic_reduced_readers`).
   4. **Certificate and Lean proof.** Built (#741): `symbolic/certify.rs` and
      `proofs/lean/RdraIsh/SymbolicCert.lean`.
2. **Large models.** Write models larger than the samples, measure the engine and explicit
   BFS at higher bounds, and choose the default bounds. The engine is on by default: on
   every sample (99 runs) and corpus case (265 runs) `scripts/symbolic-diff.sh` found the
   output byte-identical with it on and off, with wall time unchanged or lower (food-permit-ops
   42% lower, clinic-ops 23%) and peak RSS 11% to 21% lower on food-permit-ops, clinic-ops
   and insurance-claim-ops.
   `RDRA_ISH_SYMBOLIC=0` keeps explicit BFS reachable for comparing and debugging; CI's shadow
   job runs its per-twin counts with the engine off and the samples with it on.
3. **Any valid trace.** A separate PR that prints a counterexample found by the engine. This
   moves insurance-claim-ops' deadlock cone (48% of its BFS CPU) to the engine.

## Evidence

All measured on the 18-core development machine, shared, at load 5 to 18.

| Cone | States | Explicit | Saturation | Interpreter calls |
|---|---:|---:|---:|---:|
| patent-ops, largest (reduced) | 1,341,707 | 903 ms | 0.43 ms | 18,996 |
| food-permit-ops, largest (reduced) | 4,846,569 | 4,131 ms | 3.4 ms | 3,889 |
| clinic-ops, largest | 2,238,170 | 1,448 ms | 6.4 ms | 9,776 |
| insurance-claim-ops, largest (reduced) | 4,580,087 | 5,078 ms | 24.8 ms | 117,569 |
| oidc-auth, S run | 1,028,160 | 850 ms | 0.12 ms | 2,322 |
| PaxosCommit | 1,321,761 | ~1,700 ms | 3.8 ms | 2,776 |

These were computed offline from dumped graphs. Learned on the fly inside `rdra-ish`, the gate
prototype matched explicit BFS on every run of the five samples (135 runs, 0 unequal sets or
counts). Against the explicit findings it agreed with 949 witnesses, 1,697 `NeverRuns`
diagnostics, 552 N14 deadlocks, 103 arms, 144 invariants and 11 `after` assertions, with 0
misses. It also found the invariant violation of the failing sample.

Variable order matters: under the layout order, insurance-claim-ops' largest cone took
2,490 ms instead of 24.8 ms.

`verify` with the engine off and on, plain and reduced cones decided under the cost guard
(#743): release build, the `// expect` flags, runs interleaved, median of 3, load 8 to 18.

| Sample | Off | On | Reduced cones decided | Fell back on cost |
|---|---:|---:|---:|---:|
| patent-ops | 1.03 s | 1.00 s | 3 | 0 |
| food-permit-ops | 3.46 s | 2.00 s | 2 | 4 |
| clinic-ops | 3.05 s | 2.34 s | 6 | 4 |
| insurance-claim-ops | 6.74 s | 6.57 s | 1 | 3 |
| oidc-auth, `--instance-count 1 --prove` | 1.74 s | 1.78 s | 0 | 0 |
| oidc-auth, `--entity ...` | 0.96 s | 0.94 s | 0 | 0 |
| microblog-oidc | 1.74 s | 1.78 s | 0 | 1 |

Patent-ops' two largest reduced cones (0.2 M and 1.3 M states) are read again by a later
pass (`shared`) and still run explicitly.

## Open questions

- **Memory predictor.** Can the explicit store's size be bounded from the count and the
  encoding, so that the engine may decide a cone explicit BFS would not stop on? Until it can,
  a cone near the limit falls back.
- **Decision 2.** Once the engine is reliable, should it decide a cone explicit BFS would
  stop on? That would change `not decided` into a verdict.
- **The recanon split.** Measured with the budget lifted. On insurance-claim-ops' three
  largest reduced cones the recanon groups ask 449 k to 503 k projections; their own reads
  would need 283 to 1,187. The other groups stay: 75.8 k to 88.6 k for the steady T actions
  and 26.7 k to 31.2 k for the class moves. A split cone would ask about 104 k to 120 k, still
  past the budget of 50 k, so the split alone does not move these cones to the engine. On
  food-permit-ops' cone of 138,298 states it would bring 67.7 k projections down to about 4.5 k.
  Its cost in time is not measured: the relational product it needs is not built.
- **Building the relations once.** Each round builds every relation again from all its
  tuples (`learn::relation`). On clinic-ops' reduced cones of 8,723 states that takes about
  204 of their 250 ms: 20 k tuples over wide class keys, 15 rounds. Saturation takes 35 to
  45 ms there, and the move generator 15 ms. Building only the relations of events that
  gained tuples would cut most of that time, but these cones would still lose to explicit BFS's
  4 ms. The cost guard weighs the rebuild (`relation cells / 40`), so its weight must change
  with it.
- **Liveness on sets.** Liveness stays explicit unless a later measurement shows it worth
  moving.
