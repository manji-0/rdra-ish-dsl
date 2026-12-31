# A symbolic set engine for `verify`

<!-- constrained-by ../engine-agreement.md -->
<!-- constrained-by ./cone-soundness.md -->

Status (2026-12-23): stages 1.1 (#734), 1.2 (#737), 1.3 (#736, #743, the recanon split
#779) and 1.4 (#741) are built (`crates/rdra-ish-core/src/lifecycle/symbolic/`), and the
engine is on by default in `verify`: it decides every cone, plain or reduced, whose set it
computes within its cost guard, one a later pass reads included, and past the guard every
cone explicit BFS cannot finish within the states it checks in minutes and the
memory `--memory` leaves it. It keeps every decision it certifies, at any
memory limit.
`RDRA_ISH_SYMBOLIC=0` turns it off and leaves every cone to explicit BFS. Stage 3 reads
the reduction's classes of an S past 50,000 states off the engine's set, where its cost
guard lets it. The later stages
are design. The prototypes
and their logs are recorded in #256 and in [Evidence](#evidence).

Explicit BFS, which `verify` runs on each cone the engine does not decide, enumerates every
reachable state, keeps the whole graph, and then reads its checks from that graph. The sample cones are products of small
row lifecycles with local guards. Held as a multi-valued decision diagram (MDD), the reachable
set of such a cone takes hundreds to a few thousand nodes, and saturation computes it in
milliseconds. This note defines a symbolic engine that computes each cone's reachable set
that way and decides the cone's checks from the set. It also gives the order in which to
build the engine.

> **`--memory` since 2026-12-25.** This document was written when `--memory` was the room of the
> pool every run of a command shared. It is now a hard limit on the process that no run reads, with
> no default ([Memory limit](../cli-reference.md#memory-limit)). Where the text routes a run by
> what `--memory` leaves BFS, a command now takes 10 GiB of store (`fit.rs::BFS_BYTES`, half of
> `verify`'s former default), and "at the memory limit" applies only to a pool with a limit: the
> language server's and an escalated run's. The pool of a command's runs counts what they hold
> and refuses nothing.

## Contents

- [Why](#why)
- [Owner decisions](#owner-decisions)
- [The engine](#the-engine)
- [When the engine decides and when it falls back](#when-the-engine-decides-and-when-it-falls-back)
- [Soundness](#soundness)
- [Stages](#stages)
- [Stage 3: the partition](#stage-3-the-partition)
- [Liveness on sets](#liveness-on-sets)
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
   of reduced cones. Narrowed 2026-12-24 (#938): a cone whose reduction costs too much is
   decided unreduced and prints that count. See
   [a cone decided unreduced](#a-cone-decided-unreduced).
2. **A cone explicit BFS would stop on.** The engine keeps every decision it certifies. A
   cone whose set passes `MOST_STATES` (4294967295, `u32::MAX`), the most states one explicit
   BFS run numbers, is decided from the set, and its count prints past `u32` (answered
   2026-12-06). So is a cone under that count that explicit BFS would stop on at the memory
   limit (answered 2026-12-07). See
   [the fallback rules](#when-the-engine-decides-and-when-it-falls-back).
3. **Exact mining.** Mining from the engine's sets may change the proof's lines.
4. **Traces.** Any valid counterexample may be printed; it need not be a shortest one. The
   change of trace is a separate PR. Built (stage 4): see [Stage 4: traces](#stage-4-traces).
5. **Bounds.** Larger default bounds are decided by measuring large models with the engine.
6. **The cost guard reads counts only** (2026-12-07). A cone the cost guard stops runs
   explicitly under a state cap; past it the engine runs again without the guard. Decision
   10 sets the cap. See [where explicit BFS can finish](#where-explicit-bfs-can-finish).
7. **The cap everywhere** (2026-12-07). The cap applies to every cone the engine decides:
   the cones `run_cones` runs, a safety cone the safety pass runs alone, and the rewritten
   cone of the value-classes retry.
8. **The BFS cap** (2026-12-20). The engine leaves a cone it could decide to explicit BFS
   only up to the states explicit BFS checks within about ten minutes on a CI runner,
   100,000,000 states, not `MOST_STATES`. Decision 10 keeps that count as `BFS_STATES`.
9. **One work budget** (2026-12-22). The engine's resources are bounded by `--memory` and by
   one work budget alone, counted in the cost guard's units with a node term, never in
   time, so its stops do not depend on the machine. It replaces the budgets of projections
   and the node caps. `verify --work` and `work` under `[verify]` in `rdra.toml` set it, and
   a cone left undecided after the engine stopped at it says so (#894). By default it is
   500,000,000 units on a cone, about what the default `--memory` holds, and 100,000,000 on an
   S, whose stop leaves the cone to run unreduced. See
   [the work budget](#the-work-budget).
10. **One routing rule** (2026-12-22). Explicit BFS gets a cone, or an S, only where it can
    finish it: its states within `BFS_STATES`, a count derived from time on a CI runner, and
    its store within what `--memory` leaves it. Routing may depend on `--memory`; it reads
    counts only, never the clock, so where a run goes does not depend on the machine. The
    cost cap (`COST_CAP`, 8,000,000 states) stays as the time term of a run whose count is
    not known, one the cost guard stopped: it runs explicitly up to the least of the cost
    cap, `BFS_STATES` and what fits the room, and past that the engine takes it without the
    guard. A cone the engine left at its work budget (decision 9) takes the same cap when
    explicit BFS cannot finish it: a run to the memory limit would decide nothing more
    (#894). After the engine stops at `--memory`, explicit BFS runs to `BFS_STATES` at the
    most. The rule replaces the BFS cap (`BFS_CAP`) and the cap of an S the guard stopped
    (`S_GUARDED_STATES`), whose role the cost cap takes; `S_SYMBOLIC_STATES` stays. See
    [where explicit BFS can finish](#where-explicit-bfs-can-finish).

11. **The set decides whatever it holds** (2026-12-23). A cone whose set the engine finished is
    decided from it, whether or not explicit BFS could finish the cone. This takes the cones
    with a known count out of decision 10, which left one a later pass reads, or one with a
    finding no trace shows, to explicit BFS where that could finish it. The rule still routes
    a run whose count is not known, and an S. A counterexample on such a cone may change, as
    decision 4 allows. Explicit BFS still gets a cone with an action that never runs, and a run
    that stops once every check fails with every check broken.

## The engine

- **Representation.** A cone's reachable set is held as an MDD over the cone's cells, in a
  variable order computed by FORCE from the actions' read and write sets, or from their
  bindings' ([Variable order](#variable-order)). The order is deterministic: fixed f64
  operations, a stable sort, and an unseeded hash.
- **Relations are learned, not compiled.** For each action, the engine asks the existing move
  generator for the successors of each distinct projection of the set onto the cells the
  action reads (`Plan::reads`, the step cache's key). The move generator is the only
  semantics; the engine adds no second interpreter.
- **Saturation.** The engine computes the fixpoint by saturation (Ciardo et al., TACAS 2001),
  and learns relations on the fly as new projections appear (Blom, van de Pol and Weber,
  CAV 2010). While the cost guard applies it learns in rounds: each round projects the whole
  set, asks what is new, builds every relation again and saturates the set anew. Past the
  guard it closes the set in one pass ([One pass past the guard](#one-pass-past-the-guard)).
- **Collection.** After each round the diagram drops every node the round's set does not
  reach and numbers the rest anew (`Mdd::collect`), so the nodes held between rounds are the
  set's. The pool bounds the nodes held, and the work budget those made
  ([the work budget](#the-work-budget)). Within a round the engine collects
  nothing: the nodes a round makes are nearly all keys or values of saturation's memos, so a
  collection inside the round either frees few nodes or drops memo entries the round needs
  again. On oidc-auth's Interaction cone at three instances under rule L (stage 3 measurement,
  2026-12-07), a collection that kept the memos' nodes freed under 1 % of a round's nodes and
  added the cost of rebuilding the memos; one that dropped the memos' dead entries made 85 M
  nodes in a round that makes 2 M without it. The memos are also most of a round's memory: in that
  round, 130 M memo entries against 24 M nodes.
- **Reduced cones.** A reduced cone is learned through the reduced move function:
  - a steady T action reads `Plan::reads`;
  - a non-steady T action reads `Plan::reads` plus the class key, and applies `recanon`;
  - the class moves form one group that reads the key.

  This keying is built (stage 1.3), and the engine decides reduced cones from it (#743). On
  insurance-claim-ops' three largest reduced cones it
  asks 569 k to 605 k projections, 449 k to 503 k of them of the recanon groups, and the call
  budget makes the engine give up on them in 54 to 156 ms. The split of each recanon group
  into the action's own reads and a class part is built and on by default
  ([The recanon split](#the-recanon-split)). With it, four of insurance-claim-ops' reduced
  cones finish within the call budget once the cost guard is lifted, and the largest still
  passes it; the guard keeps sending all of them to explicit BFS, which is faster there.
- **Readers.** Each reader runs its own code on the distinct projections of the set onto the
  cells it reads. A reader that reads edges uses the learned relations. The deadlock check
  (N14) is a backward closure on the learned relations, constrained to the reached set.
  - The readers that count self-loops (whether an action runs, a `chooses` value's arm, the
    `ran` of an `after` step) read the moves that write nothing, which the learner records
    beside the relations.
  - The vacuity of a rule or an `after` target (`VacuousRule`) is a reader too: it reads each
    premise of a rule per binding, as the invariant reader reads the body (below), through
    `StoredRun::meets_some`, and the ends of an assert's steps. Read on one projection onto
    every premise's cells, a rule of insurance-claim-ops' Settlement cone at
    `--instance-count 3` passed `ROW_CAP`. In a `shadow` build the reader is held to that one
    projection wherever it stays within `ROW_CAP` (`symbolic_vacuity`).
  - A reader of moves (the arms, the `after` assertions, the ends of an `after` step) reads
    them group by group and, within a group, by the cells the moves write
    (`View::each_move`): per group and written cells, on the projection onto the group's
    reads, those cells and the reader's own. A successor differs from its source only on the
    cells its move writes, so no reader needs the other cells. The arms read the existence and
    the columns a transition or a choice sets, not the whole row (`arm_cells`). Read onto every
    group's reads and every written slot at once, oidc-auth's `RequestAuthentication` at
    `--instance-count 2` gave 7.5 M rows, past `ROW_CAP`, and its cone of 1.7 × 10^10 states
    ran explicitly and did not finish in 90 s; read this way, the run ends in 6.4 s.
  - The invariant reader reads each binding of a rule's binders on its own projection: onto
    the binders' existence at their slots and the cells the body reads with the binders fixed
    there (`pred_cells_bound`), where the whole body reads every slot of each var. A state
    breaks a rule exactly when its body fails at some binding of present slots
    (`find_violation`), so the verdict is the same. On insurance-claim-ops' ClaimCase cone at
    `--instance-count 3` (6.04 × 10^12 states) one projection of a rule's cells gave
    4.6 M rows on 21 cells, past `ROW_CAP`; per binding it stays under it. (The 115 M rows on
    27 cells that cone also projects are `most_moves`', which then takes its sum bound and
    goes on.) In a `shadow` build
    the reader is held to the whole projection wherever that stays within `ROW_CAP`
    (`symbolic_invariants`).
  - The deadlock reader's closure is a saturation backward, held within the states at the open
    value (Zhao and Ciardo, ATVA 2009; `Ops::closed`), over one relation a level as in
    [the pass](#one-pass-past-the-guard). It makes no node outside those states. The chaotic
    iteration it replaces took the pre-image of each event's relation over all of R, round
    after round, and is its twin (`symbolic_stuck`). On insurance-claim-ops' `Investigation`
    cone at three instances the reader fell from about 20 s to under 1 s.
  - The deadlock reader makes the sets of one open value and slot in the set's diagram,
    which are of no use to the next pair, so after each pair the diagram drops every node R does
    not reach (`Mdd::collect`) and the reader's memos go with it. Without that, the nodes of
    every pair piled up: on insurance-claim-ops' Investigation cone at `--instance-count 3` each
    of its six pairs makes about 2.5 M nodes, together past the 4 M-node cap the diagram then
    had; one pair at a time the diagram holds at most 2.7 M after a pair, R included.
  - The pool bounds the deadlock reader's diagram: the diagram charges each growth before it
    makes it, and so do the reader's memos (`Part::Memos`), so a refusal makes the diagram
    `full`, the reader stops, and the decision is void (`fallback=gave_up_memory`). No node
    cap applies but the most a node's number and its children's offset, both `u32`, can name
    (`Mdd::id_room`). On insurance-claim-ops' Claim cone at `--instance-count 3` one pair alone
    holds 4.6 M nodes. What bounds the reader's time is the pool, and a cone it stops in the
    one order is read again in another ([Variable order](#variable-order)).
  - With the three changes above, insurance-claim-ops at `--instance-count 3` (`verify
    --no-prove --entity E`, macOS, 2026-12-07) finishes `Claim` in 157 s at 3.4 GB,
    `Settlement` in 59 s at 1.8 GB, `Payment` in 69 s at 2.6 GB and `Investigation` in 49 s
    at 2.0 GB, each with every entity cone decided from the set (6.0 to 11.1 × 10^12 states).
    Before, each went wide after 17 to 25 s, ran explicitly and did not end: stopped at
    120 s at 8 to 12 GB, and `Claim`, with the readers per binding but the node cap, killed at
    24 GiB after 267 s. The times were taken beside other work on the machine and bound the
    cost from above. Explicit BFS cannot end these cones, so no twin checks the four `ok`
    verdicts; `Investigation`'s count and state models match a run with the node cap raised
    to 40 M. `ClaimCase` gets past the invariant reader, and the arms reader stops on an arm
    never taken (`fallback=found_arm`, 29 s); the cone then runs explicitly, passes 20 GB and
    does not end in 300 s. The arm is `investigating -> assessed` of `AssessDamage`, and the
    reader is right: the variants `AssessDamage_by_EvSettlementAgreed` and
    `_by_EvSettlementEnded` never take it, at any instance count, since a Settlement exists
    only once its case has left `investigating` (proved for any number of rows), while
    `_by_EvSurveyReported` takes it. Explicit BFS at two instances reads the same per variant.
    `merge_variants` reports an arm only when no variant takes it, so no warning prints; the
    reader's stop is a decision missed, not a verdict changed. Letting the reader pass would
    not decide the cone: the deadlock reader then stops on the expected
    `Deadlock_ClaimCase_status_assessed`, whose trace explicit BFS has to print.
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

### One pass past the guard

The rounds end once the cost guard no longer applies (`learn::rounds`), and one pass of
saturation closes the set from theirs (`learn/live.rs`), learning as it goes (Meijer and van
de Pol, NFM 2019). On a large set the rounds spent most of their time on sets of the way:
insurance-claim-ops' `Investigation` cone at three instances took 15 rounds and made 7.29 M
nodes, and its closed set needs far fewer.

- **A saturated node is done.** A group is asked at the level of its highest read, on the
  children of the node there, before that node is saturated for good. Every projection of a
  saturated node was asked, so a move learned later starts from a projection no saturated node
  holds, and no memo of the pass is ever void.
- **One relation a level.** The relations of the events whose top is one level are merged
  into one (`Rels::merge`), which spells out the levels only some of them step. An image is
  then saturated once for the level, not once per event.
- **One walk for every group.** Whether a node holds a projection not asked yet is read in
  one walk down the node beside all that the groups asked (`learn/covers.rs::Covers`). Only a
  node that holds one is projected, group by group, in a diagram the groups share
  (`Projector::missing`), without walking a part all of whose projections were asked.
- **What the guards rule out is not asked.** A step fires only where its params can take their
  slots and every guard holds, and each of those conditions reads few of the group's cells.
  The rows that fail one of them are a small diagram, and their union (`learn/blocked.rs`)
  counts as asked from the start. A condition whose cells take over 1,024 values is read part
  by part, and a `Not` or a `Count` among those rules nothing out, so what is ruled out has no
  move and what is left may have none. On insurance-claim-ops' `Investigation` cone at four
  instances under 1,000 of the 7,268,180 projections asked had a move; now 87,684 are asked.
- **What was asked is held once,** as a diagram per group over the shared one, which the
  certificate reads (`Asks::Sets`). The table of rows the rounds keep held 5.6 GB of that
  cone's 5.8 at five instances.
- **Small sets of projections are asked ahead.** A group with at most 2,000 projections that
  its guards do not rule out is asked all of them before the first node is saturated
  (`Live::ask_every`). The moves are then there from the start, so no node is saturated under a
  part of them, and no walk looks for the group's projections. The closed set may not hold some
  of what was asked, and the readers take every move learned as one the set has, so the moves of
  those projections are dropped at the end (`Live::drop_unreached`): states drawn from the set
  find most of the projections it holds, and one walk of its nodes finds the rest.
- **The diagram is one array.** A node is its level, a mark and its children side by side
  (`mdd.rs`), filed in an open table of 8 bytes an entry. The mark holds what a node saturates
  to, so no memo does.
- **What can be worked out again may be forgotten.** The memos of the images, of `union` and of
  the certificate are tables where an entry takes the place of an earlier one, up to 2^24, 2^22
  and 2^23 places. The memos of the walks are emptied past 2^24 entries (`Live::forget`).
  Dropping the nodes that no set in the making holds was tried: the pass made over 12 times the
  nodes and had not ended.
- **What it leaves.** The groups are split into their bindings and ways from the start. Once
  the set is closed the relations the readers read are built once, from every move learned
  (`Live::finish`): relations built before would lack the moves the pass learned, and a reader
  would report a deadlock that is not there.
- **What it takes.** The whole command, on main before it and with it, with the orders'
  turns and the two readers' changes below, and then with the guards read first, the memos
  dropped and the rows' order (`--no-prove --work 500000000 --memory 5GiB`, `RDRA_JOBS=1`,
  Linux, 4 cores, 15 GB, up to three commands side by side, one run each, 2026-12-22):

  | Run | Largest cone, states | Before | One pass (#903) | Guards first, rows' order |
  |---|---:|---|---|---|
  | insurance-claim-ops `Investigation`, three instances | 6,039,844,951,671 | 106 s, 0.93 GB | 20 s, 0.28 GB | 18 s, 0.26 GB |
  | the same, four instances | 1,238,312,303,535,497,879 | not decided at the memory limit, 690 s | 90 M units, 146 s, 4.45 GB | 26 M units, 51 s, 1.48 GB |
  | the same, five instances | 502,924,816,660,981,736,526,807 | not run | not decided at 5 × 10^8 units | 359 M units, 942 s, 9.5 GB, at `--memory 8GiB --work 1000000000`, beside builds and tests |
  | oidc-auth `Interaction`, three instances | 49,199,418,898,676,045 | engine out of memory after 188 s, then no result from BFS when stopped at 1,200 s | 61 M units, 127 s, 3.17 GB | 37 M units, 81 s, 1.98 GB |

  With the order searched for ([Variable order](#variable-order)), the projections asked ahead,
  the diagram in one array and explicit BFS stopped early
  ([Where the count is not known](#where-explicit-bfs-can-finish)), against main before those,
  the same options and machine, one command at a time, one run each (2026-12-23):

  | Run | Before | After | Time | Memory |
  |---|---|---|---:|---:|
  | insurance-claim-ops `Investigation`, three instances | 19.7 s, 0.26 GB | 1.5 s, 0.07 GB | 13 times | 3.7 times |
  | the same, four instances | 61.2 s, 1.49 GB | 5.5 s, 0.18 GB | 11 times | 8.3 times |
  | the same, five instances | 942 s, 9.5 GB, at `--memory 8GiB --work 1000000000` (the table above) | 178 M units, 95 s, 1.20 GB | 9.9 times | 7.9 times |
  | oidc-auth `Interaction`, three instances | 80.1 s, 1.97 GB | 7.9 s, 0.13 GB | 10 times | 15 times |

  So a pool of 5 GiB, which held at most the 1.24 × 10^18 states of four instances, now holds the
  5.03 × 10^23 of five with room to spare. insurance-claim-ops at the default bounds, whose
  guard-stopped cones explicit BFS ends, takes up to a tenth longer (18.1 s to 19.8 s at four
  threads): the count that tells whether it can end finds nothing there.

  At five instances the pass then held 5.8 GiB of its pool, so the cone did not fit in 5 GiB, and the
  process held more than the pool counts ([the engine's own memory](#the-engines-own-memory)). The set took 441 s, its certificate 93 s, and the deadlock
  reader most of the rest of the cone's 735 s. Its count is past 2^64, where the run took a
  count for one past the state cap; with no `--max-states` a count has no cap now
  (`Caps::most_counted`).

- **Twin.** Under `shadow` the rounds close the same set again, up to 10 M units of work, and
  the pass's set must have their count and their diagram (`symbolic_live`). A set past that
  is counted by no twin, but by explicit BFS where it runs beside. The rounds ask what the
  guards rule out, and `symbolic_blocked` asks the move generator each projection of the
  closed set that they do, up to 10,000 a group, which must have no move.
  `symbolic_unreached` holds the moves kept to one projection of the closed set per group, and
  `symbolic_nodes` the diagram's nodes and unions to maps that forget nothing.
  `RDRA_ISH_FORCE_LIVE`, in a `shadow` build alone, starts the pass at the initial states of
  every cone, so that small cones run it.

### The recanon split

<!-- constrained-by #soundness -->

The engine learns each non-steady T action of a reduced cone in two parts
(`learn/split.rs`); `RDRA_ISH_SYMBOLIC_SPLIT=0` learns it whole instead, on its reads plus
the class key with `recanon`, for comparing and debugging:

- **The raw part.** The action's group reads `Plan::reads` alone and asks the move generator
  for its raw moves, with no `recanon`, as a `Step` group. It may split by binding and way
  as any `Step` group does ([Groups per binding](#groups-per-binding)).
- **The class part.** Per projection of the set onto the class key, and per values the raw
  events write on the key's cells outside S, the S cells after the step: the representative
  of `Reduction::recanon` when the input bytes change, the S cells as they were when they do
  not. It is read off the reduction's tables, not asked of the move generator, with the cells
  outside the key filled both ways the learner fills them; parts that differ mean the tables
  read a cell outside the key, and the engine gives up (`GaveUp::Inexact`). The key's rows,
  the parts and the join's memo are charged to `--memory` (`Part::Scratch`).
- **The join.** An event that writes a key cell outside S has the join of its raw relation
  and its class part as its relation (`Rels::conjoin`): each level of either support stepped
  as the relation that holds it steps it, the two agreeing on the levels both hold. That is
  the unsplit `Recanon` group's relation on every state of the set.
- **A missing rise.** A pair of key projection and written values the rise table does not
  hold has no move in the class part. Such a pair may never meet a reachable state, so the
  engine does not give up while it learns. Once the set is closed it checks that no state of
  the set takes a raw move into such a pair, and gives up with `GaveUp::Class` when one does,
  as the unsplit learner's `recanon` would.
- **The certificate** builds each split event's join again from the recorded moves and the
  final set's key projection, and checks the missing pairs the same way (`Failed::Class`).
  Condition 3 asks the raw groups' projections.
- **The readers** read a split action's raw moves, whose S cells are the source's. A move
  reader whose own cells hold an S cell of such an action stops the engine (`Stop::Wide`),
  which also has `decide` try the cone again in the actions' order before it falls back;
  none does on the samples at their `// expect` flags.
- **The twin.** A `shadow` build learns every split cone again with each recanon group whole
  under the whole work budget (`WORK`), and holds the sets to each other (`symbolic_recanon_split`); CI's
  shadow job runs it on the samples and the corpus. With the
  representative left unwritten in the class part, it panics on food-permit-ops'
  `PermitApplication` and `Inspection` cones at two instances.

Measured on food-permit-ops `verify --entity PermitApplication --instance-count 3 --memory
20GiB` at `RDRA_JOBS=1` (macOS, load 7 to 12 from other work):

| | `RDRA_ISH_SYMBOLIC_SPLIT=0` | split (the default) |
|---|---|---|
| Reduced cone of 166,571,283 states | `gave_up_budget`, explicit | decided by the engine in 10.6 s, 21,098 projections |
| Reduced cone of 877,301 states | `gave_up_budget`, explicit | `shared`, explicit |
| Wall time | 459.7 s | 85.3 s |
| Peak RSS | 17.7 GB | 3.3 GB |
| stdout | | byte-identical |

On the large cone the unsplit learner asks 1,334,384 projections (1,323,312 of the recanon
groups) and decides it in 18.2 s once the budget is lifted; split, it asks 21,098 (6,424 of
them of the class moves, five actions split by binding), under the budget of 50 k. The
877,301-state cone is read again by a later pass (`shared`), so it ran explicitly either way
until decision 11.

- **The samples.** On every sample at its `// expect` flags (104 runs) the output is
  byte-identical split and whole, and so is every cone's verdict but one, which the split
  decides: food-permit-ops' reduced cone of 138,298 states, in 103 ms, where the cost guard
  stopped the unsplit learner.
- **The cost guard.** The cones it stops cost more before they stop, since they ask fewer
  projections: on food-permit-ops up to 66 ms against 24 ms, within the noise of the run's
  2 s.
- **insurance-claim-ops.** With the guard lifted, four of its
  reduced cones (633,787 to 903,987 states) finish split in 2.9 to 3.5 s on 32.6 k to 32.7 k
  projections (26.7 k of them of the class moves), where whole they pass the budget at 55 k
  projections, 40.8 k of them of the recanon groups. Explicit BFS takes far less on them, so
  the guard still sends them to it. Its largest reduced cone passes the budget split too
  (51.8 k projections at 1.29 M states of the set). `--entity Investigation
  --instance-count 3` has no reduced cone, and the other entities at three instances run
  past an hour, so they are not measured.

### Groups per binding

<!-- constrained-by #soundness -->

An action's group reads every cell of `Plan::reads`: all slots of each variable its params
and guards read. A step at one binding of the params reads far fewer: the existence cell of
each param's slot (and the slots below it for a `New` param, which takes the lowest absent
slot), the cells its guards read at that binding (`pred_cells_at`: one slot of a param's
variable, every slot of a quantified entity), the cell its transition writes, and the clock
(`TransitionSystem::step_cells`). The link of a `Parent`, the run mark of an `Earlier` and
the event mark of a `Triggered` param are guards, so `step_cells` covers them. The set can
have far fewer distinct projections onto one binding's cells than onto the action's.

- **When.** An action (a steady T action, in a reduced cone) keeps its one group until the
  set's projections onto its reads pass 1,024 (`SPLIT_AT`), then each time they double. The
  engine then counts the projections onto each part's cells, and splits the group into one
  group per binding (`Kind::Bound`), or per binding and way
  ([Witnesses and disjuncts](#witnesses-and-disjuncts)), when they add up to at most half
  (`learn::split`). The
  moves learned for the group are dropped and learned again by binding. An action with more than 729 bindings
  (`MOST_BINDINGS`) keeps its group, as does a recanon group or the class moves of a reduced
  cone. The cells' order does not depend on the split ([Variable order](#variable-order)).
- **Why on demand.** Split from the start (by an estimate of each group's projections from
  its cells' domains), the samples' cones at their `// expect` flags gained nothing:
  clinic-ops' 29 cones took 1.80 s of engine time against 1.46 s on one group per action,
  since in the rounds each group projects the set once a round. A split
  on demand looks at the set it has, and pays only where the projections grow. At the
  `// expect` flags it splits one action of one cone (patent-ops' reduced cone of 1.3 M
  states); the samples' output, decisions and instructions retired (within 0.5%) are main's.
- **What it gains.** oidc-auth's `--entity Interaction` cone at `--instance-count 2`
  (1.7 × 10^10 states) took 1,230,118 calls and 1.14 s on one group per action, and
  183,030 calls and 0.30 s with 13 actions split. Both are past the call budget, so the
  default run still falls back there. At `--instance-count 3` both pass 40 M calls.
  At `--instance-count 2`, insurance-claim-ops' four plain cones of 9.3 × 10^7 to
  5.0 × 10^9 states take 80 k calls rather than 166 k, and 0.15 to 0.23 s rather than 0.25
  to 0.32 s; its reduced cone of 4.6 M states, whose recanon groups ask most of its calls,
  550 k rather than 569 k. Food-permit-ops' plain cones split two actions each for 8% fewer
  calls at the same time. Clinic-ops splits none.
- **The readers and the certificate.** A move is labelled with its action and binding
  whichever group learned it, so the readers read the same moves. Condition 3 of the
  certificate asks every projection onto each group's own reads.
- **Proof.** `proofs/lean/RdraIsh/SymRefine.lean`: a step at one binding depends only on its
  `step_cells` (`SymAct.Sys.Bound.local`), which is `SymCert.Local` for that group, and the
  groups per binding have the system's relation (`SymAct.Refine.next_eq`), so saturation
  builds the same least set. The Kani harnesses `reads_only_its_cells` in `cone.rs` check
  `pred_cells_at` against `eval`.
- **Twin.** A `shadow` build learns a cone where it split a group again on one group per
  action (`learn/reference.rs`), and holds the two sets and counts to each other, counted as
  `symbolic_groups`. Under `RDRA_ISH_FORCE_SPLIT` a `shadow` build splits every action from
  the start, so the twin, the readers and the certificate read groups per binding on every
  cone (`symbolic_groups`, `symbolic_readers`, `symbolic_certificate`). CI's shadow job sets
  it on its two runs with the engine on and on the sample step. Dropping the slots below a `New` param's from
  `step_cells` makes the split engine give up (`Inexact`) on `min_card_unmet.rdra`, which the
  reference finishes, and the twin panics.

### Witnesses and disjuncts

<!-- constrained-by #groups-per-binding -->

A group per binding still reads every slot of an entity its guards quantify over, and both
sides of an `Or`. When the engine splits an action, it also splits each binding into one
group per way its guards can hold (`symbolic/lift.rs`, `Kind::Lifted`):

- **L3, disjuncts.** A multi-part `Or` holds when one of its parts holds. Each part is a way.
- **L2, witnesses.** An `Exists` whose body reads no successor holds when its body holds at
  some present slot of its entity, the witness. Each slot is a way. The way reads that slot's
  existence and the cells its body reads at that slot (`pred_cells_bound`), rather than
  every slot.
- **Where.** `lift::ways` descends from a guard's root through `And`, multi-part `Or` and
  such an `Exists` only. It never descends through `Not`, `Forall` or `Count`, whose ways are
  not a disjunction. A guard with more than 16 shapes is read whole, as is an action whose
  ways pass 64, or whose bindings times ways pass 4,096 (`MOST_PARTS`). The ways do not
  depend on the binding, so they are computed once per action.
- **Labels.** A way's move is labelled with the action and the binding, as a group per
  binding labels it. Two ways of one binding can make the same move, so `each_move` counts a
  move once per state.
- **What it gains.** These are calls and engine time at `RDRA_JOBS=1` with the split on
  demand, against one group per action, and engine peak RSS. The number in brackets is the
  same split taken from the start. The runs pass `--max-states 1000`, which changes which
  cones a sample builds, so the figures compare with each other only.

  | Cone | One group per action | Split on demand |
  |---|---|---|
  | oidc-auth `--entity Interaction`, ic 2 | 1,230,118 calls, 0.90 s, 257 MB | 171,284 calls, 0.32 s, 102 MB (116,483) |
  | insurance-claim-ops, ic 2 | 995,871 calls, 1.27 s | 529,971 calls, 1.42 s (291,628) |
  | food-permit-ops, ic 3 | 1,623,542 calls, 3.7 s | 167,315 calls, 6.9 s (96,734) |

  The stage 1 split alone took 183,030 calls on oidc-auth at ic 2. With the split taken
  from the start and a 150 M node cap, oidc-auth's ic 3 cone (4.9 × 10^16 states) finishes
  in 2.2 M calls and 218 s at 25 GB. No policy finishes it within the default node cap.
  Fewer calls do not always mean less time: each group projects the set once a round, and
  clinic-ops at ic 3 gives up on five cones split on demand against three on one group per
  action.
- **Proof.** `proofs/lean/RdraIsh/SymLift.lean` proves the evaluation lemmas the rules rest
  on (`Sys.Pred.unbind_eval`, `Sys.Split.eval_iff`, `Sys.Split.and_iff`). It also proves that
  any family of ways whose disjunction is the guards has the system's labelled steps
  (`Lift.step_iff`, `Lift.reader_label`), relation (`Lift.next_eq`) and reachable set
  (`Lift.reach_eq`).
- **Twin.** The same as for groups per binding: under `RDRA_ISH_FORCE_SPLIT` every action
  splits into its bindings and ways from the start, and the twin holds the set to one group
  per action. A debug or `shadow` build also holds each way's moves to be among its
  binding's (`each_lifted_move`). Lifting a `Forall` makes the twin panic on
  `quantifier_guard.rdra`.

### Variable order

<!-- constrained-by #soundness -->

The order of the diagram's levels decides how many nodes a set and its rounds take, and with
them whether a cone ends within the work budget and the memory pool. It changes no set and no
count: each round asks the same projections in any order, so `calls`, `rounds` and the count
after each round are the same, and only the diagram's nodes differ.

- **Four orders by rule.** FORCE (`order.rs`) moves each cell to the mean of the centres of the
  supports that hold it. It is a local search, and which local minimum it finds depends on
  the supports it moves the cells by:
  - `Order::Actions`: each action's whole support, every slot of each variable its params and
    guards read (`Group::of`). This groups a variable's slots together.
  - `Order::Bindings`: one support per binding of each `Step` action with at most
    `MOST_BINDINGS` bindings (`TransitionSystem::step_cells`), and the whole support of any
    other group (`binding_supports`). This pulls the cells of one row together.
  - `Order::Ways`: the `Actions` order, then sifted (`order::sift`): each cell in turn moves to
    the place where the reads of the actions' ways (`way_reads`, each distinct set once) span
    the fewest levels in all, until none moves. The sum at every place of a cell is read off the
    ends of the reads, so a pass takes time in the square of the cells at most, and the
    `symbolic_sift` twin holds it to swapping the cell through the order. FORCE stops at a layout where every cell sits at
    its mean; sifting goes on from there. On oidc-auth's `Interaction` cone at two instances it
    took the set from 91 k nodes made to 28 k, and at three it is the one order measured that
    closes the set of 4.92 × 10^16 states within 10^8 units.
  - `Order::Rows`: each row's cells side by side, and the rows of an entity side by side. The
    entities, and the cells within a row, come as their mean levels do in the `Actions` order.
    A diagram that reads one variable of every row before the next holds every combination of
    the rows' values on the way: on insurance-claim-ops' `Investigation` at four instances the
    closed set has up to 16,105 nodes a level in the `Actions` order and 9,070 in this one, and
    the pass makes 9.7 M nodes in the one and 2.7 M in the other. Of the 120 orders of its
    five entities at three instances, this rule's made the fewest nodes, and sifting it on the
    ways' reads made 5.8 times as many. On oidc-auth it is the worse one.
- **The first order.** `Order::of` computes `Actions` and `Bindings` and puts first the one under which
  the actions' whole supports span the fewest levels in all, the sum over the supports of the
  levels between their top and bottom cell: the cost FORCE lowers. A tie puts `Actions` first.
  It is a function of the system alone.
- **Another order while the cost guard applies.** Rows that are alike in every action leave the
  span nothing to choose by, since an action that reads every row spans every order alike, and
  the tie goes to `Actions`, which holds every combination of the rows' values. The guard counts
  no nodes, so it does not stop such a run. So once a run in rounds has made 50,000 nodes it
  tries `Rows` and then `Ways` (`learn::rounds_among`), and tries them again each time its nodes
  have grown four times.
  - **A try** starts at the initial states and has a sixteenth of the work the run has done. A
    try that gets to the run's round within it goes on in the run's place, with the budget the
    run has left. The round is a fair mark, since every order holds the same set there. The
    failed tries of a run cost at most a sixth of it.
  - **Why a sixteenth.** At the round where a run passes 50,000 nodes, `Rows` had done 0.02 of the
    work of `Actions` on `order.rdra` at seven rows, and `Ways` 0.04. On the cones of that
    size of clinic-ops, food-permit-ops and four models no speed-up was tuned on, both had done
    between 0.48 and 5.8 times its work, and the ratio at the end of the run was near the one at
    that round. No order in between was met. `Ways` ends at 0.22 on one of them, which a larger
    share would find, at the price of longer failed tries on the others.
  - **What it gives.** `verify --entity Order --no-prove` of
    `samples/formal-verification/order.rdra`, `RDRA_JOBS=1`, Linux, 4 cores (2026-12-24):

    | Rows | States | Time, before | Now | Instructions, before | Now |
    |---:|---:|---:|---:|---:|---:|
    | 6 | 19,531 | 0.10 s | 0.06 s | 0.68 × 10^9 | 0.38 × 10^9 |
    | 8 | 488,281 | 4.8 s | 0.35 s | 17.8 × 10^9 | 3.8 × 10^9 |
    | 9 | 2,441,406 | 28 s | 2.0 s | | |

    (Medians of 3, one run at nine rows; instructions by cachegrind.)

    What is left at nine rows is the reader of the `after` steps, which goes through the rows of
    a projection. Elsewhere the tries found no order to change to, and cost up to 12 % of the
    engine's work on the runs that pass 50,000 nodes.
- **One order by search.** What no rule foretells can be tried on a small system
  (`learn/search.rs`). The moves whose bindings name the first two slots of each entity alone
  close a set in milliseconds, and an order's weight is the work that takes
  (`Order::Searched`).
  - **An order** is a sequence of blocks of variables. A block lays its variables out a slot at a
    time, so a block of one keeps the variable's slots together and a block of an entity's
    variables keeps its rows together. The search starts at `Rows`, one block an entity.
  - **A try** moves a variable beside one it is read or written with, drawn by the nodes made at
    it, or moves, cuts or joins blocks. Eight tries are weighed side by side, each up to the best
    weight so far, and the draws come from a fixed seed, so the order found depends neither on
    the machine nor on its threads.
  - **Search and pass take turns.** The first order runs for 200,000 units, which closes a small
    set. Then comes a search of up to 8 M units and a pass of 8 M in the order it found, then a
    search of 16 M and a pass of 32 M, and so on. The second search weighs on three slots: at
    five instances of insurance-claim-ops the order that was best on two made more work on three
    and four than `Rows` did. A pass goes on where it stopped unless the search has found an order
    a tenth lighter. Compared on two slots, a pass in the order of the first search was kept
    after the second search had found a better one, and the cone took over 400 s in place of 95.
  - **Where it does not apply.** An entity needs more than two slots, and a cone learned split
    ([the recanon split](#the-recanon-split)) is not searched on. The search and its passes leave
    a quarter of the budget to the orders by rule.
- **The orders by rule take turns** where the search gave none that closed the set. No score told
  which order wins. On insurance-claim-ops'
  `Investigation` at three instances the order of `Order::of` makes 289 k nodes and `Ways` 828 k;
  on oidc-auth it is the other way round, by more; and the sets of the first rounds do not foretell
  it. So past the cost guard the orders take turns (`learn::in_turns`): each pass goes on for a
  share of work, 8 M units at first and four times as much each time round, then waits with its
  memos, and the first to close the set ends the race. They share one work budget, and the work of
  all counts. The second time round they go by the states each reached in the first, most first,
  and after it the first of them has the rest of the budget to itself: a third turn of each would
  not fit in the default. The counts after the second turn do not choose: at five instances of
  insurance-claim-ops they were within 1.5 times of each other, and the order they put first ran
  into 8 GiB where `Rows` closed the set. The others start over only if the pool stops the first.
  The turns are measured in work, so which order wins does not depend on the machine. Most sets
  close in the first turn, and then the other orders never start.
- **Memory.** A waiting pass holds its memos. When the pool has no room for the running pass to
  grow four times over, or refuses it, the waiting passes give theirs back and start over at their
  next turn; from the second time round on, the first order goes on alone instead.
- **The fallback.** A certificate or a reader that stops at the pool, or at the most nodes a
  number names, on the set closed in one order is read again on the set closed in another
  (`decide`), and so is the refinement of an S (`s_partition_within`). `Order::of` builds the
  bindings' supports before the engine's meter exists; a set learned in that order charges its
  copy of them to the pool's scratch part. `RDRA_ISH_SYMBOLIC_ORDER=actions` lays every system
  out in the `Actions` order alone.
- **No twin.** The order is a choice between layouts of the same set, not a faster path
  to the same result, so it has no `reference.rs` twin. Each order is held to explicit BFS by
  the engine's tests (`the_engine_reaches_what_explicit_bfs_reaches` and
  `the_pass_reaches_what_explicit_bfs_reaches`), and the
  `shadow` twin of the groups per binding learns its reference in the order the set was
  learned in.
- **Why this score for the first order.** At three instances (`RDRA_JOBS=1`, node cap raised to 40 M to see past
  the default), the order with the smaller span held fewer nodes on every system measured
  but one, where the two were within 3 %:

  | System | Span, `Actions` / `Bindings` | `Actions` | `Bindings` |
  |---|---:|---|---|
  | food-permit-ops' reduced cone of 1.19 × 10^11 states (99 cells) | 1,000 / 799 | peak 13.3 M nodes, 66.7 M made, 87 s | peak 1.87 M, 8.1 M made, 10.2 s |
  | its S of 1.0 × 10^9 states (48 cells) | 181 / 338 | peak 45.8 k, partition 20 s | peak 190 k, partition 19 s |
  | its S of 2.0 × 10^8 states (84 cells) | 404 / 436 | peak 211 k, partition 43 s | peak 206 k, partition 50 s |
  | its S of 2.6 × 10^9 states (63 cells) | 370 / 574 | peak 12.3 k, partition 12 s | peak 95 k, partition 13 s |
  | oidc-auth's `Interaction` cone (81 cells) | 906 / 1,175 | 18.7 M held after round 5 | past 40 M in round 5 |

  The span of the bindings' own supports picks `Bindings` on all but the 63-cell S, the
  wrong order on the 48-cell S and on oidc-auth. Two
  row-major orders (the rows, an entity's slot, ordered by FORCE, each row's cells together)
  were measured too: they spanned more than the better of the two orders and stopped the
  partition of the 2.6 × 10^9 S at its node cap, though on the 99-cell cone they held fewer
  nodes still (peak 198 k). A restart in the order of the bindings that had fired by round 5
  held more nodes than `Actions` on oidc-auth.

## When the engine decides and when it falls back

The engine decides a cone only when its output is byte-identical to what a complete explicit
run of it prints, but for the counterexample of a finding it traced, which may be another
valid one (decision 4, [Stage 4: traces](#stage-4-traces)). That holds where explicit BFS
cannot finish too: past `MOST_STATES` and at the memory limit (decision 2). In every other
case it hands the cone to explicit BFS, which then runs as today.

| Case | What happens |
|---|---|
| The engine's work passes its budget (`--work`, by default 5 × 10^8 units; `fallback=gave_up_budget`, or `gave_up_nodes` when the nodes it made take it past; see [the work budget](#the-work-budget)) | Explicit BFS. Where the engine had counted more states than explicit BFS can finish, or its capped run after the cost guard had stopped, that run stops at the cost cap ([where explicit BFS can finish](#where-explicit-bfs-can-finish)). When it stops, the cone is `not decided` and names the budget beside where BFS stopped (`WorkStop`). A run the default budget stops had spent 57 to 375 s where measured. No cone of the samples at their `// expect` flags comes within 1% of it. |
| The engine's work passes the cost guard (`fallback=gave_up_cost`) | Explicit BFS where it can finish the cone; where it cannot, the engine again, without the guard. See [where explicit BFS can finish](#where-explicit-bfs-can-finish). |
| A reader finds a violated rule, a violated assert or a deadlock | The engine prints it, with a trace it found on the set and, for a deadlock, the exits read over the states the stuck one reaches ([Stage 4: traces](#stage-4-traces)). Explicit BFS (`fallback=found_<reader>`) when the run stops once every check fails and every check it evaluates is broken: explicit BFS stops such a run at its first violation of the last check and prints the states it reached by then, which the set does not tell. |
| A reader finds a state no state holds, an arm never taken or a vacuous check | The engine prints it as a complete explicit run would: the readers read each whole on the set (`ValueWitness::Missing`, `Taken::Never`, `VacuousRule`), and none needs a trace. A cone of 9,663,774,721 states with a vacuous rule, which explicit BFS had not ended after 2 h 44 min, is decided in under 1 s. |
| A reader finds an action that never runs | The engine prints it as a complete explicit run would. `NeverRuns` tells why from every reachable state (`never_runs`), and reads of each only the cells a step of the action reads, so the reader scans the set's projection onto them. |
| The engine finds no path to a finding's state (`fallback=no_trace`) | Explicit BFS. A bug of the engine; the `shadow` twin `symbolic_traces` holds every trace it finds. |
| The count exceeds `--max-states` (`fallback=state_cap`) | Explicit BFS, which stops and prints `not decided`. The count is compared before it narrows, so a count past `usize` is past every cap. |
| The count exceeds `MOST_STATES`, within `--max-states` | The engine decides it when its own structures fit the memory limit. Explicit BFS would stop at `MOST_STATES` or at the memory limit. |
| The engine's structures would pass what the cone's memory pool holds (`fallback=gave_up_memory`) | Explicit BFS. See [the engine's own memory](#the-engines-own-memory). |
| A reader of a reduced cone would read an S action, whose moves are class moves (`fallback=s_action`) | Explicit BFS. No sample or corpus case has one. |
| A reader finds a violated `can_reach` | The engine prints it, with a shortest trace and what the goal reads in the states the instance is confined to from there ([Stage 5: `can_reach`](#stage-5-can_reach)). Several states may end a trace of that length, so it may not be explicit BFS's. |
| A property's reader finds a violated `always`, `stable`, `unchanged` or `precedes` | As a violated `can_reach` ([Stage 6: safety properties](#stage-6-safety-properties)). |
| An `eventually` or a `leads_to` | The engine, with a lasso for a violation. See [liveness on sets](#liveness-on-sets). |
| The run gathers entity views (`check`, `states`, the language server) | Explicit BFS. |
| The run has a deadline (`Caps::until`) | Explicit BFS, which may stop at it. |
| A later pass reads the run: `verify`'s entity cone whose system is a safety or property cone's (`every_check`) | The engine decides it, and reads the vacuity of every check the system holds, not only its targets'. `Shared::decide_on` decides the safety cone on the run decided from the set, one that has a havoc split included: each broken check carries the engine's trace and each vacuous one the `VacuousRule` the engine read, its closure check is the set's certificate (`ClosureSkip::Set`), and its line prints the count. It decides no property, whose plain run reads the graph: a property on the system runs on its own, on a set of its own. |
| A safety cone no entity cone shares, which `verify`'s safety pass runs alone (`bfs_cones`) | The engine decides it as it decides a shared cone (`TransitionSystem::decide_alone`), with the vacuity of every check its system holds, so of the cones it covers too. Its line prints the count, and its closure check is the set's certificate (`ClosureSkip::Set`). One the cost guard stops, or one with every check broken, runs explicitly under the guard's caps, and past them the engine decides it (see [where explicit BFS can finish](#where-explicit-bfs-can-finish)). A cone that has a havoc split runs as without the engine, and the properties on its system run on their own. Under `--with-tlc`, TLC does not run such a cone, on which it would not end (a cone of 9,663,774,721 states had not ended after 240 s): a cone run that starts after the count came is not started, and one that started before is stopped once it comes (`run_cfg`). Its `tlc:` line is `not decided (not run: ...)`, which fails nothing. |
| A reader's projection passes what the memory pool holds (`fallback=gave_up_memory`), or 2^20 rows (`ROW_CAP`) in a run with no pool (`fallback=wide`), which only the tests run: every command charges a pool | Explicit BFS. |
| A later cone with an equal plan (`run_cones`' twins) | It takes the first cone's run, decided from the set or not: the engine is asked for the targets of every cone with that plan at once. A cone the engine decided while it was planned (`cone_decided`) answers its own targets only, and is not shared. |
| The partition's S runs, mining | Explicit, as today. These runs do not go through the cone runs the engine decides. |

The proof's check of its kept set on explored states (`prove/explored.rs`) reads the states
of the miner's own runs, not the cone runs of the entity pass, so the engine needs to supply
nothing there.

### Memory

A cone the engine decides holds no store. The engine keeps every decision it certifies,
whatever the memory limit (decision 2): the cone prints what a complete explicit run of it
prints, whether or not explicit BFS would have finished within the limit.

- A cone explicit BFS stops on at the memory limit prints `not decided` with the engine off
  (`RDRA_ISH_SYMBOLIC=0`). With it on, the engine decides it whenever it certifies the set
  within its own budget and memory, and the cone prints its verdict. That holds also for a
  cone its cost guard stopped: an explicit run of it that stops at the memory limit is
  dropped, and the engine decides the cone without the guard (see
  [where explicit BFS can finish](#where-explicit-bfs-can-finish)). A cone whose store would
  not fit goes to the engine at once: a toggle panel of 9,440,257 states at `--memory 1GiB`
  is decided in 8 ms, where it used to run explicitly for 7 s first.
- The cones after a decided cone have more room than they would have had with the engine
  off, by the store the cone would have held. Output differs only where such a later cone
  stops at the memory limit with the engine off: with it on it may finish.
- Stopped, a cone of entity targets alone is released (`ComponentRun::release`), so the
  cones after it have the room they have after a decision.
- The samples at their `// expect` flags never stop at the memory limit, with the engine on
  or off.

### The work budget

The engine does at most `verify --work` units of work (`Caps::work`; by default `WORK`, 500,000,000, on a cone, and `S_WORK`, 100,000,000, on an S)
(`symbolic::work_of`, `s_work_of`, `learn::Budget::run`, `s_partition_within`), counted in the cost guard's units
([the cost guard](#the-cost-guard)) with a node term (`learn::work`):

`2 × projections + relation cells / 40 + 2 × nodes made + steps of the pass`

- **What it bounds.** The time of a run the engine cannot finish, as `--memory` bounds what
  its structures hold ([the engine's own memory](#the-engines-own-memory)). Both count, so a
  run stops at the same point on every machine and at any `RDRA_JOBS`. Which cones the engine
  loses on, the cost guard tells; the budget only ends a run that would go on. A set past the
  run's state cap (`--max-states`) falls back whatever the engine finds, so the engine stops
  there too (`fallback=state_cap`).
- **Who sets it.** `--work`, else `work` under `[verify]`, else `RDRA_ISH_SYMBOLIC_WORK`, which
  the tests use, else the default. It reaches every run of the engine in `verify`: the cones of
  the entity pass, the safety cones, the S of a reduction and the value-classes retry.
- **What a cone left undecided says.** The engine tells a stop at the budget
  (`GaveUp::at_work`) from its other stops, which no budget lifts. The explicit run that
  follows keeps the budget (`TransitionSystem::run_after_engine`), and a cone that runs unreduced
  because the engine stopped on its S keeps it in its system (`TransitionSystem::s_over_work`).
  When that run stops at the memory limit, at `MOST_STATES` or under the caps of a cone
  explicit BFS cannot finish (`BfsStop::CannotFinish`), the reason names the budget with
  its settings, then where BFS stopped (`work.rs::WorkStop`). A run `--max-states` stopped keeps
  its own reason: the set holds more states than the cap, where the engine stops under any
  budget. A cone decided on the way says nothing of it.
- **The steps of the pass.** [The pass](#one-pass-past-the-guard) weighs three quarters of a
  unit for each image and each relation node made, and a quarter for each entry of the walks'
  memos (`Live::steps`). An image took about 0.75 µs and a step of a walk 0.3 µs
  on oidc-auth's `Interaction` cone at three instances.
- **The refinement of an S.** It may spend what the engine left of the S's budget, 2 units for
  each node its map stores make (`S_NODE_WORK`), as for a node of the set. Past it the S has no
  partition (`Stop::Work`, `NoPartition::Work`), as when the engine itself stops there.
  Before, no budget bounded it: on clinic-ops' `Charge` at three instances the set of an S took
  0.7 s, and its refinement had made 11 M map nodes in the 80 s of its first round. A map node took
  3 to 7 µs there and on food-permit-ops, more than a node of the set, as its leaves are sets
  of blocks. The weight stays 2 so that the S of 10^9 states of food-permit-ops, whose 28,944
  classes take 32 M map nodes, keeps its partition under the default.
- **Where it is checked.** Before each group asks its new projections and after each round's
  relations are built, as the guard is, and within saturation: the set's diagram makes at
  most the nodes the budget has left (`Mdd::make_at_most`), so no round passes it. The nodes
  are counted as made, those `collect` dropped included, since each cost its time when made.
  When the projections and relations alone pass the budget the engine gives up with
  `gave_up_budget`. When the nodes take it past, it gives up with `gave_up_nodes`. The pass
  checks as it goes, and the budget is that of all the orders together
  ([Variable order](#variable-order)).
- **The node term.** A node took 0.9 to 2.3 µs on the samples, and about 2 µs on
  insurance-claim-ops' `Investigation` cone at three instances, whose 7.29 M nodes took 14 of
  its 16 s. The cost guard has no node term ([the cost guard](#the-cost-guard)); the budget
  has, since a run the guard lets through can spend most of its time making nodes.
- **The value.** It is set where the default `--memory` of `verify`, 20 GiB, runs out: a
  larger default would decide little more, and keep the user waiting longer. Large cones at
  three budgets with 20 GiB (release, macOS, 18 cores, three runs side by side, one run each,
  2026-12-22), the whole command's time:

  | Run | 10^8 | 5 × 10^8 | 10^9 |
  |---|---|---|---|
  | `finish_panel(25, 1)`, one instance | not decided, 25 s | decided at 134 M units, 57 s | |
  | `finish_panel(26, 1)`, one instance | not decided, 8 s | decided at 268 M units, 88 s, 19.7 GiB held | |
  | `finish_panel(27, 1)`, one instance | not decided, 7 s | not decided, 76 s | the engine stops at the memory limit |
  | oidc-auth `Interaction`, three instances | not decided, 544 s | decided at 177 M units, 697 s | the same, 829 s |
  | insurance-claim-ops `Investigation`, four instances | not decided, 353 s | one cone decided at 106 M units, the other stops at the memory limit, 764 s | |
  | clinic-ops `Charge`, four instances | not decided, 184 s | not decided, 665 s | the engine stops at the memory limit; explicit BFS then finds the use case runs, 1,052 s |

  A private model of #894 needed 454 M and 455 M units a cone. Measured on runs without the
  guard, a unit took 0.19 to 1.1 µs, and 2.1 to 2.7 µs on that model. The runs below take a
  fraction of the budget (`work=` on the stats line):

  | Run | States | Work | Engine |
  |---|---:|---:|---:|
  | `finish_panel(23, 1)` at one instance, `--memory 4GiB` | 33,554,433 | 33,556,800 | 7.5 s |
  | insurance-claim-ops `--entity Investigation --instance-count 3 --memory 8GiB` | 6,039,844,951,671 | 16,360,205 | 21.4 s |
  | the samples at their `// expect` flags (104 runs), the set of the most work, reduced | 4,846,569 | 298,154 | 0.1 s |

- **Why less on an S.** At 5 × 10^8 units on both, oidc-auth's `Interaction` spent 415 s and
  147 s on two S that gave no reduction, then decided the cone unreduced in 135 s; clinic-ops'
  `Charge` spent 275 s on one. No S measured gave a reduction past 10^8 units. With `S_WORK`
  the two commands took 440 s and 436 s, in place of 697 s and 665 s. The two budgets are not
  one sum: an S that spent it all would leave none for the cone, which the engine may decide.
- **Why no smaller budget.** The budget was once 50,000 projections, or one per 5,000 states
  of the set so far, whichever was more. It stopped cones the guard let through: a cone asks
  one projection per value of the cells an action reads, and an action that reads many cells
  asks many on a set the guard finds cheap to read. A row of 25 Bool columns, 20 of which one
  use case reads (`finish_panel(20, 5)` of the tests), has 67,108,865 states at one instance;
  the engine gave up after 1 ms, and explicit BFS took 212 s and 4.2 GB, where the engine
  decides the cone in 0.86 s within 358 MB. A model of an authentication portal at two
  instances gave up on three cones in about 50 ms each, and explicit BFS stopped at a memory
  limit of 12 GiB; the engine decides all three, of 10,735,130,859 states each, and the run
  ends in 22 s with every check decided. A loser spends no more: where explicit BFS can
  finish the cone the guard
  allows about one projection per two states of the set so far, and stops the losers first
  (insurance-claim-ops' reduced cones of 0.8 to 4.6 M states, after 5 to 10 ms).
- **What it replaces.** A budget of 10 M projections a cone and 5 M an S, a cap of 4 M nodes a
  diagram held, and one of 8 M nodes a map store of the refinement held. The node caps bounded
  memory, which the pool now bounds ([the engine's own memory](#the-engines-own-memory)). The
  projection budget stopped cones the engine finishes in seconds: `finish_panel(23, 1)` at one
  instance asked 16.78 M projections; the engine gave up after 2.2 s, and explicit BFS stopped
  at `--memory 4GiB` after 34 s with 4.7 GB resident, `not decided`. The engine now decides
  it in 7.9 s within 2.4 GB.
- **What is left of the node caps.** A diagram holds at most the nodes its `u32` numbers and
  children's offsets can name (`Mdd::id_room`: 2^32 divided by the widest level), and a map
  store of the refinement at most 2^31 − 1 (`store::id_room`; the top bit is the loop marks'
  `DIFFERS`). These are shapes of the representation, past what any pool holds; a diagram
  stopped there gives up with `gave_up_ids`.
- **A run with no pool.** Nothing then bounds what a structure holds, so the old caps stay
  there, as `ROW_CAP` does for the readers: a diagram whose meter charges no pool holds at most
  4 M nodes (`mdd::NO_POOL_NODES`; `gave_up_ids` too), a map store 8 M (`store::NO_POOL_NODES`). Every command
  charges a pool; the tests and a caller of the library with no pool, such as `export`'s
  reduced cones (`Caps::VERIFY`), meet these caps.
- **A cone it gives up on past `MOST_STATES`.** It runs explicitly, which stops at that count or
  the memory limit, as before.

### The engine's own memory

The engine's structures are charged to the cone's memory pool (`--memory`), the pool explicit
BFS charges its store to (`symbolic/meter.rs`). Each structure owns a slot of the engine's
meter and sets it to the bytes it holds, recomputed from its lengths and capacities: a hash
table's buckets, a vector's capacity, and each boxed key at the allocator's chunk size. A
structure sets its slot before a table or a vector doubles, so the charge comes before the
allocation, and dropping a structure gives its bytes back. The slots are:

- the set's diagram: the nodes, the unique table and the memo of `union`;
- saturation's memos, and the deadlock reader's;
- the projection being asked, and its rows: a vector of exactly as many rows as the
  projection counts (`Mdd::rows_of`), and each row until it moves into the projections asked,
  which count it from then on;
- a reader's projection, its diagram, its rows and the states it fills them into, while the
  reader holds them (`read::Held`). Under a pool the pool alone bounds them; `ROW_CAP` (1,048,576 rows)
  bounds them only in a run with no pool, such as the tests of the set: every command charges
  its runs to a pool. The cap sent a cone the
  engine had decided to explicit BFS: the arms reader of an authentication portal's cone of
  10,735,130,859 states reads 12,396,507 rows on 29 cells, which the engine holds in about
  2 GiB and decides in 17 s, where explicit BFS stopped at a memory limit of 12 GiB. A cone of
  25,165,825 states whose arms reader reads about 3.1 M rows (`late_panel(19, 4)` of the
  tests) took explicit BFS 88.7 s, and the engine decides it in 2.0 s within 616 MB;
- the projections asked and the moves learned, checked every 1,024 projections, of every
  group, a group per binding too; a split gives back what the split group learned, and the
  projections it weighs are charged as the others;
- the round's relations, and the tuples one is built from;
- the tables of a count, a projection and a collection;
- the certificate's relations;
- the partition's map, set and tuple stores (stage 3), checked at every 4,096 nodes or sets;
- the partition's first labels and the memo of the walk that numbers them (`Labels`,
  `labels_mib`), checked at every 4,096 entries;
- the loop marks' memos: each silent event's cycle-check memo, the union's and the
  restriction's (`partition::ops::Charged`, `marks_mib`), each charged before its table
  doubles. A refusal stops the partition's store as a refusal of its own growth does
  (`Maps::over`), the operations return at once, and the read stops
  (`SymPartition::stopped`);
- the refinement's tries, each charged before it is built with the rows it is built from
  and as its nodes grow, and the memos of its operations on maps (`apply2`, `union`, `pre`,
  `wstep`, `copy`), each charged before its table doubles (`Charged`, `refinement_mib`). A
  refusal stops the store as for the loop marks' memos, and the refinement stops for memory;
- the class moves (`classes_mib`): the walks that read them off the partition (`PairWalk`),
  charged before their table of the nodes walked doubles, and the tables `of_symbolic` reads
  the classes into, charged before each event's pairs and each class's rises are added
  (`SymPartition::hold`). A refusal cuts the walk short, and the partition stops for memory
  (`SymPartition::stopped`). The walks run on helper threads; what each one's charge met is
  noted on the cone's thread (`memory::note`), so a refusal there marks the cone crowded and
  raises its peak as one on its own thread does.

When the pool refuses, the structure that asked stops growing (`Mdd::full`, `Maps::over`),
and the engine gives up (`GaveUp::Memory`, `fallback=gave_up_memory`; for an S partition
`why=memory`). A refusal during the certificate or the readers makes the decision void the
same way. The engine's slots are dropped before the cone runs explicitly, so explicit BFS
starts with the whole room. No node cap stands beside the pool: a diagram or a map store of
the refinement stops only at the pool, at the most nodes its numbers name, or, for the set's
diagram, at the nodes the work budget leaves it ([the work budget](#the-work-budget)).

**Cones side by side.** The engine charges the pool as explicit BFS does (`Charge::cover`), so
it shares the pool with the cones beside it in the same way. A refusal within the pool's room
means that other cones held the rest: the cone is crowded, and runs again alone in cone order
(`run_cones`), where the engine meets the room the cones before it left. The most the engine
held is the cone's peak, which the same rule reads. An S partition refused in a crowded pool
is not cached (`Ended::Stopped`), so a later cone does not take classes that depend on what
ran beside. Where the engine gives up therefore depends on the cone and the room alone, as
where explicit BFS stops does. The engine gets no share of its own: it holds the pool while it
runs, and gives it back before anything else of its cone runs. A run with a small room gets
no more for the engine: `--prove`'s recheck at a larger bound runs within twenty times the
peak of the smaller bound's explicit run, or of the one explicit BFS would make where the
set decided that bound (`fit::Room::explicit_store`, `escalate.rs`), which on a small cone is less
than the engine's first tables, so there the engine gives up for memory and the recheck runs
explicitly. A recheck that decides nothing there runs again within 16 MiB where that is more,
which holds those tables.

**Not counted.** The memo of a projection (`Mdd::project`, an entry per node of the set),
the certificate's memos (`certify::Within`), the numbering of a round's new blocks in the
refinement (an entry per block, which `most_blocks` bounds), the rise moves' index
(`SymPartition::rise_successors`) and the walk of `blocks_where`, and a table's old buckets
while it doubles: the slots count the table it grows into. The tables `of_symbolic` reads
the classes into are charged at an upper bound, twice their entries' size.

On clinic-ops' `Charge` at three instances (`verify --no-prove --entity Charge
--instance-count 3 --memory 8GiB`, release build, macOS), sampled with `vmmap -summary`
every half second through the S partition, 88 of 105 samples put what the slots held within
10% of the bytes the allocator held in use (which `vmmap` gives in steps of 0.1 GiB), and
the widest gap was 412 MiB, with the refinement's memos at 343 MiB, likely a table that
doubled, whose old buckets are not counted. The slots held at most 2,648 MiB
(`held_mib`, of which `classes_mib` 398 MiB at its upper bound), against at most 2,765 MiB
in use. Before the refinement's memos, its tries and the class moves were counted, the slots
held at most 1,786 MiB against 2,662 MiB, and through the refinement on average 46% of
what was in use. The process's RSS is higher than either: it keeps the pages the allocator
freed and holds for reuse, and the explicit runs' memory. The engine runs beside an explicit run only under `RDRA_ISH_SYMBOLIC_STATS` or in a
`shadow` build (`beside`); that run charges no pool, so the stats cannot change which cones
run again.

Under `RDRA_ISH_SYMBOLIC_STATS` the engine's line ends with the most its structures held at
once (`held_mib`), what the pool refused (`refused_mib`: what the structures would have
held at once with the growth it refused, 0 when it refused none), and the most each slot
held. Both peaks take only what the pool covered: a growth the pool refused was never
allocated, so `held_mib` never passes the pool.

### The cost guard

A cone can cost the engine more than explicit BFS. Clinic-ops'
reduced cones of 8,723 states took 240 to 250 ms against 4 ms explicit. The guard
(`learn::over_cost`) stops the engine once its work passes what explicit BFS would spend on
the set so far:

`2 × projections + relation cells / 40 > 5,000 + count × max(1, 0.25 + 0.05 × moves a state)`

- **The terms.** All are counts, so the guard stops a cone at the same point on every
  machine. It is checked before each group asks its new projections and before the relations
  are built again, so the engine never pays for the step that crosses it. The count is that of
  the set so far, which only grows.
- **The weights** are times measured on the six large samples, in microseconds. A projection
  costs about 2 (0.4 to 4.7 across cones). A relation cell costs about 1/40: each round
  builds every relation again from its tuples, at a steady 26 ns a cell. Explicit BFS costs
  about 1 a state (0.3 to 2.3). The slack of 5,000 lets every cone spend about 5 ms first.
- **The moves a state** (`learn::Fanout`). Explicit BFS reads every move of every state: over
  84 runs of 20,000 states or more, 3 to 49 moves a state, a state took about 0.25 µs and
  0.05 µs more a move (median error 14%). So a state of over 15 moves weighs more than 1. The
  guard reads the moves of 64 states spread evenly over the set so far by rank
  (`fit::moves_of_samples`), only once the work passes the set at 1 a state, and again once the
  set has doubled since: 0.05 to 0.35 ms a read on the samples and panels, 3 ms on
  clinic-ops' S of `Charge` at three instances, where the 73,444 states so far have about 900
  moves each. A cone that stays under pays nothing. The set so far can have far more moves a
  state than the first states explicit BFS reaches (about 10 on that S), and more than the 49 the
  weight was fitted to; there the move generator alone took 0.04 to 0.05 µs a move, on sets of
  up to 1,950 moves a state. The weight is never below 1: one of 0.25 + 0.05 × moves alone stops
  clinic-ops' cone of 78,752 states and food-permit-ops' of 138,298, which the engine wins.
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
- **Other weights, scored** (2026-12-22). Every cone and S of the samples at their `// expect`
  flags, of 22 generated panels at one and two instances, and of clinic-ops' `Charge` and
  insurance-claim-ops' `Investigation` at three, ran both ways, the engine without the guard
  and explicit BFS, and each rule was replayed on the counts and times recorded. The time each rule
  adds to the rule before (2 a projection, 1/40 a cell, 1 a state), summed over the runs:

  | Rule | Samples (15.5 s) | Panels (196 s) | Large samples (119 s) |
  |---|---|---|---|
  | the rule above | 0, no cone moves | −39 s | −8.6 s |
  | 1.5 a projection | +0.17 s | 0 | 0 |
  | 1 a projection | +5.7 s at least | −37 s | 0 |
  | 0.4 a projection | +6.2 s at least | −37 s | +42 s |
  | 3 a projection | −0.03 s | +61 s | +5.0 s |
  | 0.3 to 4 by the kind of projection | +5.7 s at least | −37 s | 0 |
  | 1/50 a cell | +0.08 s | 0 | −8.3 s |
  | 1/20 a cell | −0.09 s | 0 | 0 |
  | 2 a state | +5.6 s at least | −37 s | −8.3 s |

  An S counts the engine's time but not the refinement's, and one panel run, which did not end
  in ten minutes, is left out. The panels are synthetic and weigh less than a sample; all of
  their −39 s comes from two of them, `finish21_0` and `finish22_0`. The rules that gain on the
  samples stop food-permit-ops' cone of 138,298 states, which the engine wins by 15 ms in 106.
  A projection takes 0.2 to 0.9 µs to ask on most groups and 2 to 4 µs where the class is
  moved, yet a lower weight loses: it lets the engine go on with insurance-claim-ops' cone of
  4,580,087 states, which it had not finished when the budget of the measurement stopped it at
  5.4 s, against 5.4 s explicit. What a projection brings on later, relations and nodes, is in its
  weight.
- **What the moves change** (2026-12-22, `RDRA_JOBS=1`, `verify --no-prove`, the same output on
  each run). Every sample at its `// expect` flags routes as before.

  | Run | Before | After |
  |---|---|---|
  | clinic-ops `Charge`, three instances, `--memory 20GiB` | 139.6 s, 2,783 G instructions, 3.7 GiB | 128.0 s, 2,589 G (−7.0%), 3.6 GiB |
  | insurance-claim-ops `Investigation`, three instances, `--memory 8GiB` | 29.5 s, 474 G | 29.5 s, 474 G |
  | `finish21_0`, one instance (4,194,305 states, 42 moves each) | 10.4 s, 241 G, 1.1 GiB | 1.6 s, 29 G, 0.6 GiB |
  | `finish21_0`, two instances | 10.9 s, 219 G | 4.1 s, 76 G |

  On `Charge` it is S that moves: the engine reads its partition at once, where the guard
  stopped it and S ran explicitly to 8,000,000 states first.
- **The work budget too.** The guard stops the cones a fixed budget of 50,000 projections
  stopped, sooner: insurance-claim-ops' reduced cones of 0.8 to 4.6 M states after 5 to 10 ms
  rather than 58 to 162 ms. So the budget only ends a run that would go on
  ([the work budget](#the-work-budget)).

### Where explicit BFS can finish

<!-- constrained-by #owner-decisions -->

A cone whose set the engine finished is decided from the set (decision 11). One rule decides
where explicit BFS gets any other cone, or an S, and where the engine takes it
(decision 10, `symbolic/fit.rs`): explicit BFS gets a run only where it can finish it, that
is when

- the run holds at most `BFS_STATES` (100,000,000) states, the count explicit BFS checks
  within about ten minutes on a CI runner (`symbolic::bfs_states`), and
- its store, as `explore::store_bytes` models it, takes at most half the room
  `--memory` leaves BFS (`HEADROOM`; the room of the command's pool, `MemoryPool::root`, so
  the same for every run of the command, whatever ran beside it or before).

Both are counts, so where a run goes does not depend on the machine, the time or `RDRA_JOBS`.
A run whose count is not known, one the cost guard stopped, has a third term: the cost cap
(`fit::cost_cap`, 8,000,000 states), the time term the owner kept for such a run (below).
The rule replaces the BFS cap (`BFS_CAP`, 100,000,000 states) and the cap of an S the guard
stopped (`S_GUARDED_STATES`, 4,000,000 states), whose role the cost cap takes.
`RDRA_ISH_SYMBOLIC_BFS_CAP` sets another `BFS_STATES`, at most `MOST_STATES`, and
`RDRA_ISH_SYMBOLIC_COST_CAP` another cost cap, for tests that send a small run past them.

**The store.** `store_bytes(states, width, moves, shape)` is the store a complete explicit run
charges to the pool (`Bfs::bytes_with_one_more`), never under it
(`store_bytes_models_the_store_a_run_counts`). The rule reads it with the states packed as the
run packs them, a binding id as wide as the system's bindings can need, and each target in
the bits the farthest one can take, at most 32 (`edges/targets.rs` stores a target as the
zigzagged distance to its source). Measured on the samples and on generated panels, a state
took about its packed bytes, 18 more, and 3.5 a move (14 more and no move term for a run
that keeps no edge list): 126 to 146 B on toggle panels of 30 moves a state, 40 to 55 B on
clinic-ops, 39 to 48 B on patent-ops. Half is the headroom for what the store does not
count and for what the command holds beside the run: the process's memory was 1.14 to 1.67
times the store a run charged (its physical footprint on macOS; 1.67 on clinic-ops' S of
`Charge` at three instances, 8.9 GB on a room of 5,461 MiB). Two thirds, tried first, let that
S run past `--memory 8GiB` alone. The process's resident set can stay above its footprint
after a large run, since macOS keeps the pages the allocator freed until the system needs
them.

**The moves.** The count alone does not tell the store: the moves term is most of it on a
cone of many moves a state, and a bound from the bindings is 30 to 40 times too loose. Where
the engine finished the set, it reads the moves off it (`fit::moves`): the move generator's
moves, self-loops and repeats included as explicit BFS counts them, of 1,024 states spread
evenly over the set by rank, scaled to its count, or of every state of a smaller set, where
they are explicit BFS's to the move
(`symbolic/tests.rs::the_rule_reads_explicit_bfs_moves_off_the_set`). It reads them only where
the count alone fits (`Room::most_states`, the most states whose store fits with no move), so
a set past that spends nothing on them.

**Where the count is known.** The engine finished the set, and decides the cone from it
(decision 11): the readers read the findings no trace shows whole on the set, and a later pass
reads the run decided from the set. One shape still runs explicitly: a run that stops once every
check fails, when every check is broken (`fallback=found_invariant`, `found_after`). Until 2026-12-23 explicit BFS also
ran a cone it could finish when a later pass read it or a finding had no trace. The engine had
already computed the set of such a cone, so the explicit run was the whole cost: `verify
--no-prove` of patent-ops took 3.9 s with it and 0.4 s without. The refinement of an S is held to its
cost guard only where explicit BFS can finish S, read the same way
(`symbolic::s_partition_within`).

**Where the count is not known.** The cost guard stops the engine on the set so far, which on a
large cone is still small: it stops the engine on clinic-ops' reduced `Charge` cone at three
instances after 7 ms, and the cone has 45,345,701 states. Such a cone, S or rewritten cone
of the value-classes retry runs explicitly under caps that stop it where the rule says it
cannot finish, or at the cost cap (`targets.rs::guard_capped`, `fit::Room::capped`): a state
cap of the cost cap or `Room::most_states`, whichever is less, and a pool carved from its own
with half the command's room. The cost cap is the time term of such a run: the rule cannot
tell whether explicit BFS ends it, and past 8,000,000 states the engine without the guard
was the cheaper route on every model measured (below).

**Tried on the way.** The guard compares the engine's work with what explicit BFS spent on the set
so far. On an unreduced cone of a few million states that stops the engine within 4 ms, though it
would win: a cone of 12,277,080 states took the engine 2.2 s, after 9.8 s of explicit BFS to the
cost cap, and cones of 3,035,992 states took it 1.1 s where explicit BFS took 2.8 s (one job,
2027-01-01). So an unreduced cone the guard stopped runs explicitly up to 300,000 states
(`symbolic::TRY_AFTER`) first. A run that ends there is the cone's run. Past them the engine takes
the cone without the guard for at most 8,000,000 units (`symbolic::TRY_WORK`), a count, so the
route is the same on every machine; a cone it does not decide goes on as below, from the start
(`targets.rs::ConePlan::short_run`). A reduced cone and an S skip the try. A unit cost 0.7 to 0.9 us
on insurance-claim-ops' reduced cones, against 0.2 to 0.4 us on unreduced ones, and trying them
took its `check` at two instances from 5.3 to 9.0 s; lowering the cost cap itself, which an S reads
too, took it past 20 s. Under `RDRA_ISH_SYMBOLIC_STATS` the first run prints a `short states=… ran=…
past=…` line. `RDRA_ISH_SYMBOLIC_TRY_AFTER` sets another count of states, for tests.

**Counted on the way.** Once that run holds 300,000 states (`symbolic::COUNT_AFTER`), the engine
counts the system without its guard for at most 300,000 units of work, half a second at most
(`symbolic::holds_over`). A saturated node holds states that are all reachable, so a pass that has
not ended gives a lower bound. When that already passes the caps, no run under them would end, so
explicit BFS stops there and the engine takes over (`Caps::counted`,
`TransitionSystem::run_capped`). The sets of 10^12 states and more measured pass 8,000,000 within
0.15 s, where BFS to 8,000,000 states took 13 to 20 s on each.

The count waits because most runs the guard sends here end. Counting before the run made
ordinary models 5% slower on average and up to 1.4 times. A run that ends within 300,000 states
never pays for it, and one that cannot end spends about as long on those states as on the count.

- **It ends.** The run is the cone's run, as is a run that stops once every check fails or at
  a cap of its own (`--max-states`). The cone prints what it printed before.
- **The caps stop it** (`ComponentRun::past_room`: at the state cap below the run's own, or at
  the carved pool's limit with a store past its room). The run is dropped, and the engine runs
  again without the guard, as on a cone explicit BFS cannot finish: a cone it decides prints
  its verdict, with the findings no trace shows read whole; on any other fallback (budget,
  memory, a reader too wide) the cone runs explicitly from the start: under its own caps, or,
  after the budget, under the same capped ones (below).
  Under `RDRA_ISH_SYMBOLIC_STATS` the capped run prints a `capped states=… room_mib=… ran=…
  past=…` line, and the engine's second line carries `guard=off`.
- **Where it applies.**
  - The cones `run_cones` runs (`targets.rs::ConePlan::run`).
  - A safety cone the safety pass runs alone (`bfs_cones`, `Alone::Capped`). The capped run
    is the run the pass would make: stopped once every check fails, or to the end when a
    property on the same system waits on it. A run the caps stop goes to the engine
    (`TransitionSystem::decide_past_room`), as that cone's own run, which no later pass
    reads: it reads the vacuity of the cone's checks and of the cones it covers, and a
    property on its system runs on its own, as when the cone's explicit run stops. A capped
    run that stops at the memory limit of the pass's pool goes to the engine the same way,
    once it runs alone: a run beside others that stops at the limit runs again alone first,
    so that where it stops does not depend on them.
  - The rewritten cone of the value-classes retry, whose count the guard stopped
    (`FromSet::Capped`, `TransitionSystem::from_set_past_room`), or it runs explicitly as
    when the engine gave up counting. With the engine off it runs as when the count gave up.
  - An S the guard stopped (`Classes::of`, [When the symbolic route runs](#when-the-symbolic-route-runs)).
- **The guard's reach.** The cost guard compares only while the set so far holds at most
  `Room::most_states` states (`learn::Budget::bfs_most`): past them explicit BFS cannot finish
  the run, so the engine goes on.
- **After the work budget.** An engine that stops at its budget leaves a lower bound of the
  count: the most states either cell order had counted, each of them reachable
  (`Left::at_work`, `OverWork::seen`). Past `Room::most_states` explicit BFS cannot finish the
  cone, so it runs under the same caps (`TransitionSystem::run_after_engine`,
  `OverWork::past_bfs`), and so it does when the capped run after the cost guard had stopped
  there (`OverWork::tried`). The run is not skipped, as it reports each violation it meets
  before it stops, with its trace. Nothing takes the cone after it: a run those caps stop is
  the cone's run, `not decided` for want of work. It then goes where a run stopped at the
  memory limit goes: to the proof, and to
  the value classes, which it leaves alone only past what explicit BFS can finish. Where the
  engine counted no more than `Room::most_states`, and the guard had not stopped it, the cone
  runs under its own caps. It applies to the cones `run_cones` runs, the safety cones and the
  rewritten cone of the value-classes retry; an S keeps its own route
  ([Which route an S takes](#which-route-an-s-takes)). It applies in `verify` alone
  (`Caps::capped_over_work`), which has `--work` and reads the stop as one of the budget:
  `check` and `states`, whose rule cones the engine decides too, report a stopped run as an
  error, so there the cone runs under its own caps. The cost is a cone between the caps and
  `--memory`, which ran to its end before: it is now `not decided` until `--work` is raised.
- **After the memory limit.** An engine that stops at `--memory` leaves a cone whose count it
  does not know, and explicit BFS takes it. In `verify` (`Caps::capped_over_work`) that run ends
  at `BFS_STATES` as at the memory limit (`EngineStop::memory`, `Caps::states_past_memory`), so
  it prints that limit and goes where a run stopped there goes, again alone when it was crowded.
  Small states would let it go on well past what explicit BFS finishes. The cap is not the
  cost cap: on clinic-ops' `Charge` at four instances and `--work 1000000000` this run finds
  that `CreateCharge` runs, past 8,000,000 states.
- **What pays for it.** A guard-stopped cone runs explicitly up to 8,000,000 states, or less
  where its store would not fit, before the engine, as under the cost cap before; an S the
  guard stopped now runs to 8,000,000 states where it ran to 4,000,000. See the measurements
  below.

**When the estimate is wrong.** A capped run that stops at the memory limit all the same, which
no sample does, would print `not decided` where the engine certifies a decision, which decision
2 rules out. So the run is dropped, and the engine decides the cone without the guard
(`symbolic::decide_at_memory_limit`); when it cannot (its budget, its own memory, a
reader too wide), the cone runs explicitly again and stops as before. Under
`RDRA_ISH_SYMBOLIC_STATS` the engine's second line carries `guard=off at=memory_limit`. Where
the explicit run stops must not depend on the runs beside it: the entity pass runs a crowded
cone again with its own room (`run_cones`). The safety pass did so too until no command's pool
had a limit. A `shadow` build has no twin there, as
explicit BFS stopped (`symbolic_readers` counts it as stopped).
`RDRA_ISH_SYMBOLIC_BFS_BYTES` sets the store the rule lets explicit BFS take, to send a
guard-stopped cone whose store passes `--memory` down this path.

**What changes where the set decides.** The cone's count, verdicts and warnings are
the same, a counterexample may have another trace (decision 4), and a property on a shared
cone's system runs on its own, since the set stores no graph to read its plain answer from.
A `shadow` build holds the readers to explicit BFS up to `BFS_STATES` states, whatever the
memory limit, and has no twin past them.

**The closure note.** A safety cone decided from the set has no stored graph, so no closure
check (`ClosureSkip::Set`). Within `MOST_STATES`, past the check's 1,048,576 states, its
line prints `closure not checked: over 1048576 states or 16777216 moves`, as the explicit
run's line does, and so does a rewritten cone of the value-classes retry decided from the
set. A set-decided cone of up to 1,048,576 states prints no such note, though an explicit
run past 16,777,216 moves would: the set does not count moves. Past `MOST_STATES` no note
prints, as before.

**Why `BFS_STATES`.** The count was `MOST_STATES` (4,294,967,295), the most one explicit run
numbers, until 2026-12-20; a cone of a few billion states then ran explicitly for hours. It
is where explicit BFS checks a cone within about ten minutes on a CI runner, measured on a
4-core, 16 GB machine, the size of GitHub's `ubuntu-latest` runner, with the engine off
(`RDRA_ISH_SYMBOLIC=0`), `verify --no-prove`:

| Cone | States | Time | Peak memory |
|---|---|---|---|
| Toggle panel, 10 columns (`verify_cli.rs::toggle_panel`) | 4,196,353 | 14 s | |
| Toggle panel, 11 columns | 16,781,313 | 70 s | 4.1 GB |
| Toggle panel, 12 columns, stopped at `--max-states 40000000` | 40,000,000 | 154 s | 6.0 GB |
| food-permit-ops `PermitApplication`, three instances, reduced, `RDRA_JOBS=1` (CHANGELOG) | 166,571,283 | 460 s | 16.5 GB |

That is about 4 µs a state, so 100,000,000 states take about 400 s, with room left for
heavier cones and for the deadlock check after BFS.

**The samples.** At their `// expect` flags every cone and every S routes as under the three
caps (`scripts/symbolic-diff.sh`, 104 runs, the same output, and the same `decided`,
`fallback` and partition lines as before): every capped run ends, the largest a cone of
4,580,087 states (insurance-claim-ops' reduced cone), and the largest S the guard stops has
708,940 states, which ran explicitly under the cap of 4,000,000 states before and runs
explicitly under the cost cap now. The samples set no
`--memory`, so the rule's room is half the default pool's, far above the store of any of
those runs.

**Measured.** Release builds of main (62a596f2) and of the rule, one run at a time, on a
macOS machine of 18 cores, `verify --no-prove`; memory is the peak resident set and, after
the slash, the peak physical footprint (`/usr/bin/time -l`), in GB. Every run prints the same
stdout on both.

| Run | Main | The rule |
|---|---|---|
| Guarded panel, 8 columns, `--memory 4MiB` | explicit, stopped at the limit, engine (`at=memory_limit`); 0.1 s | engine at once; 0.2 s |
| Guarded panel, 11 columns (9,440,257 states), `--memory 1GiB` | explicit 7.3 s, stopped at the limit, engine; 1.11 / 1.10 | engine at once; 0.0 s, 0.01 / 0.01 |
| Guarded panel, 12 columns, `--memory 16GiB` (shared) | explicit; 81.9 s, 9.89 / 9.88 | explicit; 74.4 s, 9.89 / 9.88 |
| `finish21_0` (4,194,305 states, guard stops) | explicit; 5.7 s, 1.14 / 1.13 | explicit; 5.1 s, 1.14 / 1.13 |
| `finish22_0` (8,388,609 states, guard stops) | explicit to 8,000,000, engine; 12.6 s, 2.47 / 1.47 | the same; 11.0 s, 2.47 / 1.47 |
| clinic-ops `--entity Charge --instance-count 3 --memory 8GiB` | S explicit to 4,000,000, engine; cone of 45,345,701 states explicit to 8,000,000, engine; 114.5 s, 5.54 / 4.70 | S explicit to 8,000,000, engine; cone the same; 116.0 s, 5.82 / 4.62 |
| the same, `--memory 20GiB` | 112.3 s, 5.61 / 4.74 | 111.8 s, 5.71 / 4.51 |
| insurance-claim-ops `--entity Investigation --instance-count 2 --memory 8GiB` | explicit; 1.5 s, 0.44 / 0.43 | explicit; 1.5 s, 0.44 / 0.43 |
| the same, `--instance-count 3` | cone of 52,429,935 states explicit to 8,000,000, engine; 25.9 s, 1.60 / 1.57 | the same; 26.4 s, 1.47 / 1.43 |

Without the cost cap, with explicit BFS given every guard-stopped run the rule lets it
finish, the same clinic-ops runs took 146.6 s and 6.26 GB of footprint at 8 GiB (the S run
to 54 million states and the cone to 27 million before the engine) and 127.7 s and 11.54 GB
at 20 GiB (the S run to 100 million, the cone to its end), and insurance-claim-ops at three
instances 45.6 s: a run whose count is not known is where the engine without the guard pays
off, so the owner kept the cost cap as its time term (decision 10).

## Soundness

- **Twin.** Explicit BFS is the engine's twin under the `shadow` feature. A give-up past a limit
  (budget, cost guard, nodes, count) passes; any other give-up on a cone explicit BFS
  completed fails the run, since it means the learned moves disagree with explicit BFS's. A
  cone the cost guard stops has no set to compare; one the engine decides again without the
  guard, after its capped explicit run stopped, is compared as any other up to `BFS_STATES`
  states. Otherwise the engine's set and
  count must equal explicit BFS's, and each reader's verdict must equal the explicit one.
  CLAUDE.md treats a reference that costs a second whole BFS as no twin. Here the explicit
  path is the twin itself, and it already runs in the `shadow` job. A cone past `BFS_STATES`
  states has no twin, since explicit BFS takes too long to run it to its end, or cannot past
  `MOST_STATES`: `symbolic_readers` counts
  it as skipped. Its set holds every reachable state by the run-time certificate below, and
  its count is exact because saturation builds the least such set (`SymCert.eq_reach_of_least`);
  `verify_cli.rs::the_symbolic_engine_decides_a_cone_past_the_states_bfs_numbers` holds one
  such count to its closed form, and
  `the_symbolic_engine_decides_a_shared_cone_past_the_states_bfs_numbers` a shared one, with a
  vacuous rule in the same system that leaves the cone to explicit BFS. No sample or corpus
  case has one at its flags.
- **Run-time certificate.** In every build, before the engine decides a cone and before its
  readers read the set, it checks (`symbolic/certify.rs`):
  1. the initial states are in R;
  2. for every learned move, image(R) ⊆ R, through relations built again from the moves the
     learner recorded. A move that writes nothing maps a state to itself and needs no check;
  3. every projection of R onto a group's reads (`Plan::reads`, with the class key for a
     recanon group or the class moves) was asked of the move generator, and its two calls
     passed the two-fill check, or, on a set the one pass closed, fails a condition the group's
     step needs, so has no move. The certificate takes those rows from the pass and does not
     read the guards again.

  It enumerates no state: 1 walks one path per initial state, 2 walks R against itself
  through each relation without building the image, and 3 walks R once beside the projections
  every group asked or its guards rule out (`learn::every_asked`; `learn/blocked.rs`), which
  `shadow` holds to one projection of R per group (`symbolic_asked`). Above the level a relation
  starts at a step changes nothing, so 2 checks the nodes of R at that level, each against
  itself, and none above; `shadow` holds it to a walk from the root (`symbolic_images`). From
  the root every relation walked all of R above it: at five instances of insurance-claim-ops
  that walk's memo ran the process out of 15 GB. Now 2 takes 2.4 s where it took 7.8 s at four.
  Each of its two memos is emptied past 2^23 entries. A failed certificate is a bug of the engine: the cone runs
  explicitly (`fallback=uncertified_*`), and a `shadow` build panics with
  `shadow: symbolic::certificate:`. `RDRA_ISH_SHADOW_STATS` counts the checks
  (`symbolic_certificate`).
  The set of an S passes the same certificate before its partition is read off it
  (`symbolic::s_partition_within`): one that fails leaves S to an explicit run
  (`symbolic-partition: no route why=uncertified`).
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
      (#736, #743), with the split (#779,
      [The recanon split](#the-recanon-split)): with the engine on, a reduced cone the engine decides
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
3. **The partition.** The S runs of the reduction and the quotient read off them, from the
   engine's set. See [Stage 3: the partition](#stage-3-the-partition).
4. **Any valid trace.** A separate PR that prints a counterexample found by the engine. Built:
   see [Stage 4: traces](#stage-4-traces). At its `// expect` flags insurance-claim-ops'
   deadlock cone stops at the cost guard before any reader reads it, so it stays explicit.

## Stage 4: traces

<!-- constrained-by #owner-decisions -->

A cone whose readers find a violated rule, a violated assert or a deadlock is decided from the
set, with a counterexample found on it (`symbolic/witness.rs`), instead of running explicitly.

- **Where.** The invariant reader names the projection of R a rule fails on, and the assert
  reader the projection of a step's source and the step's binding (`read.rs`, `RuleBroken`,
  `AssertBroken`). The deadlock reader names the set of R's states where a slot is stuck:
  `A \ X` of `deadlock.rs`. When the run reads every check, the target is the union of every
  slot's stuck set, and the trace's end state names the least slot stuck there; otherwise
  each slot is read on its own and the first stuck one is reported without a trace.
- **The path.** `Search::path` grows rings backward from the target set, each the states of R
  with a move into the ring before and in no ring yet, until a ring meets the initial states.
  The relations whose top level is the same are merged into one (`Moves`, as the deadlock
  reader merges them), and the pre-image makes no node outside R (`Ops::pre_in`): on two
  searches of patent-ops at three and four instances that took 33 ms in place of 195, and 287
  ms in place of 2,139. It then walks forward
  from the least initial state in that ring, each step the first move of the move generator
  (`TransitionSystem::moves`) into the next ring. The relations are exact on R, so such a move
  exists; one that does not is `fallback=no_trace`, a bug of the engine, and a `shadow`
  build panics on it.
- **Length.** The path is a shortest one into the target set: for a deadlock, to a state
  where that slot is stuck, which on the samples and the corpus is as long as explicit BFS's
  trace; for a rule or an assert, to a state with the projection the reader saw, which may be
  longer than explicit BFS's shortest counterexample (decision 4). No layered search runs
  forward from the initial states: the rings are the only search, and they grow from the
  finding, not from the initial states.
- **The trace.** The path replays through the step relation and lifts as an explicit run's
  does (`TransitionSystem::path_trace`), and a rule's last state breaks the reference's rule
  (C20, `traced_violation`). A replay, a lift or a check that fails is `fallback=no_trace`,
  so explicit BFS prints what it finds rather than a fault the engine made. A reduced cone's
  message describes the lifted state.
- **A deadlock's exits.** What blocks each way out is read over the states the stuck one
  reaches, the forward closure of it in R (`witness::reached_from`), on R's projection onto
  the cells the exit's action reads (`Plan::reads`) and every entity's existence, filled from
  the stuck state: what blocks a step is a function of those cells, as the step cache keys a
  step by them. The same closure must keep the slot present at the stuck value, and so
  must the end state; one that does not is `fallback=no_trace`. A projection past what the
  memory pool lets its rows hold gives up for memory (`fallback=gave_up_memory`); with no pool,
  one past `ROW_CAP` rows is `fallback=wide`.
- **When not.** A run that stops once every check fails, when every check it evaluates is
  broken, runs explicitly, since explicit BFS prints its count at its stop (decision 1).
  The readers decide that before any trace is searched, so such a run spends nothing on one.
- **Twin.** Not a speed-up of a function with a reference, so no `reference.rs`: the `shadow`
  twin `symbolic_traces` holds each traced violation to explicit BFS's run (the same check
  reported, a trace no shorter than explicit BFS's, no fault), the broken names both ways
  (none the engine misses, none it adds), and each deadlock to the
  `Deadlock` explicit BFS reads at the trace's last state, exits included, with a trace no
  shorter than its own.

## Stage 3: the partition

<!-- constrained-by #owner-decisions -->

Stage 2 measured the samples at `--instance-count 3`. Four of the five domain samples never
finish, and the cones are not the first cause. The reduction's S runs are: `Classes::of`
explores the extended sub-lifecycle explicitly (`QuotientCache::run_of_s`), and on
food-permit-ops those runs reached 234.9 M states and 28 GB before the run was killed (#237).
The engine holds the same systems in a fraction of a second: food-permit-ops' S at three
instances reach 6.2 × 10^12 states, and `reach` finishes that one in 0.6 to 0.8 s. Stage 3
computes the partition from that set, so that no S run is explicit.

Status: the refinement (`symbolic/partition/`), its `shadow` twin in `Classes::of`, and the
route past `S_SYMBOLIC_STATES` under a cost guard are built. At their `// expect` flags
clinic-ops, food-permit-ops and oidc-auth take the route for some S
([Which route an S takes](#which-route-an-s-takes)). [What it unlocks](#what-it-unlocks) says what still stops the samples at three
instances.

### What `Classes::of` computes, and what the cone reads

`Classes::of` runs S (the extended sub-lifecycle under its own nested reduction) and reads
these off the run (`partition.rs`, `draft`):

| Part | Explicit today | Read by |
|---|---|---|
| The blocks | `quotient_blocks` on the run's silent edges and rises, from the `obs` and input labels | everything below |
| Class numbers and representatives | each block's first state in BFS discovery order | the reduced cone's states (S cells hold the representative), TLA+ tables, `lift` |
| `init` | each initial S state's class | the reduced cone's initial states |
| Class moves | each `(class, action, params, class)` once, in the order the run's edges show it | the reduced move function |
| Rises | the representative's rise edges, keyed by the inputs they leave | `recanon` |
| Loop marks | a silent cycle inside a class, or an inner class that can loop | `can_loop`, fairness on reduced cones |
| Fault checks | `stable`, `rise_faults`, `loop_faults` over every edge | `Untrusted` |

The reduced cone's count depends on the blocks as sets, `init`, the class moves and the
rises, and not on which state represents a class or on the order of the moves. A1 therefore
holds when the symbolic partition has the explicit one's blocks.

### Stage 5: `can_reach`

<!-- constrained-by ../theory/native.md#recoverability -->

`symbolic/reach.rs` decides `can_reach(goal)` on the set `R` (claim N8). Per binding, let `A` be
the states of `R` that hold the bound rows. The reader selects the states of `A` where the goal
holds, on the projection onto the cells the goal reads, and grows them backward inside `A`
(`symbolic/deadlock.rs::into`, the closure the deadlock reader uses). The triggered states
left outside are those the instance cannot finish from. `SetClosure.lean::LTS.canReach_iff`
proves that none is left iff the property holds. A violation's trace is a shortest path to any
such state over every binding, as explicit BFS's is, and what the goal reads from its end is
read over the forward closure of that end inside `A`.

A `can_reach` cone is never reduced, so its states grow with every row of the bound entity,
where a diagram of independent rows grows by a few nodes:

| `can_reach_met.rdra`, instances | States | Explicit BFS | Engine |
|---:|---:|---:|---:|
| 5 | 1,118,481 | 0.9 s | 0.02 s |
| 6 | 17,895,697 | 25 s | 0.03 s |
| 7 | 286,331,153 | `not decided` at 4 GiB, after 46 s | 0.03 s |

The nodes the reader's closures make count toward [the work budget](#the-work-budget), after
what the set took: a reader past it stops as the set does (`fallback=gave_up_nodes`). The twin
`symbolic_reach` holds each violation to explicit BFS's, and
`symbolic/tests.rs::the_reach_reader_decides_what_explicit_bfs_does_on_the_whole_corpus` each verdict, for every
pair of values of each state model of the small samples and the corpus.

### Stage 6: safety properties

<!-- constrained-by ../theory/native.md#step-forms-and-order-forms -->

`verify` runs the cone of each `always`, `stable`, `unchanged` and `precedes` through
`TransitionSystem::run_property`, which routes it as an entity cone is routed: the engine
under its cost guard, past the guard explicit BFS where it can finish the cone, and the engine
again where it cannot ([where explicit BFS can finish](#where-explicit-bfs-can-finish)).
`symbolic/property.rs` reads the property off the set, per binding:

| Form | Violated iff this set is not empty |
|---|---|
| `always(x)` | The triggered states where `x` fails. |
| `stable(x)` | The triggered states of `x` in the pre-image of the states that hold the bound rows and not `x`. |
| `unchanged(c).when(w)` | Over each value `v` of `c`: the triggered states of `w` with `c = v` in the pre-image of the states that hold the bound rows and another value. |
| `precedes(x, y)` | The initial states in the closure of the late states (triggered, `y` holds) grown backward inside the states not latched (triggered, `x` holds). |

`SetClosure.lean::LTS.stable_iff` and `LTS.precedes_iff` prove the last three. The premise a
property that holds may leave unmet is read by the invariant reader's code. The trace is a
shortest one: to a state of the set, then for a step form the first breaking move of the
move generator. A reduced cone's trace is lifted, as an explicit run's is. The twin
`symbolic_property` holds the verdict, the trace's length and the premise to explicit BFS's, and
`symbolic/tests.rs::the_property_reader_decides_what_explicit_bfs_does_on_the_whole_corpus` does so for every pair of
values of each state model of the small samples and the corpus.

| `order_stability.rdra`, instances | Before | With the engine |
|---:|---:|---:|
| 5 | 2.1 s | 0.8 s |
| 6 | 47 s | 16 s |
| 7 | 2 of 6 properties after 60 s | 18 s |

Three of its six properties fail. At 6 instances explicit BFS ran their cones for the traces,
which was most of the 16 s. Since decision 11 the engine prints them.

### The partition, symbolically

The blocks are the coarsest partition that refines the labels, is divergence-blind stuttering
stable under the silent moves, and is strongly stable under the rises
(`reference::stable`). That partition is unique, so a different algorithm that computes it
has the same blocks.

Stage 3 computes it by signature refinement (Blom and Orzan's branching signature) over map
diagrams: an MDD on the engine's levels whose terminals are values instead of `0` and `1`.

- **Relations.** Each group's learned events (`learn::Event`) become one trie over the cells
  the group reads and writes: per projection the values it writes. A trie is the silent side
  or the rise side by `Extended::rise` of the event's action (a class move's action is in its
  binding).
- **Labels.** The map from each reachable row to its projection onto `obs` and the inputs,
  numbered.
- **One round.** With `P` the map from each row to its block:
  - `W(s)`, the blocks other than `P(s)` that `s` enters by a silent move after a silent path
    inside its block, is a least fixpoint. The first step adds each state's exits; each later
    step adds what grew in the inert successors in the step before (semi-naive).
  - `R(s)` is the set of blocks `s` enters by one rise.
  - The next `P` numbers each distinct `(P(s), W(s), R(s))`.
- The rounds stop when one splits no block. That last round is the stability check of
  `reference::stable`, read symbolically.

### Classes and representatives

The blocks are the explicit ones, but explicit BFS's numbering is not available without its
run. The symbolic route numbers the classes in the order of each block's least row in the
engine's level order, and that row is the representative. Class moves are listed per learned
event, in the order the engine learned the events. The up-to-`H` route, removed on
2026-12-24 ([instance-symmetry.md](./instance-symmetry.md)), did the same after a memory stop:
the same classes, other numbers and representatives.

So the counts stay, but these parts of the output may differ from a run that took the explicit
route:

- the TLA+ class tables: numbering, the representatives' values, the order of the moves;
- a lifted counterexample, whose S path starts at another representative.

Owner decision 4 allows the second. The first is why the route runs only where the explicit
one is not taken: see [When the symbolic route runs](#when-the-symbolic-route-runs).

The rest comes from the set:

- `init`: each initial S state, canonicalized for the inner reduction as today, looked up in
  `P`.
- Class moves: per silent event, the pairs `(P(s), P(t))` with `P(s) ≠ P(t)`. One walk per
  event reads them (`PairWalk`): it goes down `P` twice at once, the source by the event's
  trie's sources and the successor by its targets, and at the leaves pairs the two blocks.
  Below the trie's end the successor keeps the source's values, so where the two maps are the
  same node every pair is a block with itself and the walk stops. It makes no map, so the
  threads share the store. The cost is the part of `P` above the event's cells, where source
  and successor are still the same row, and the rows the event moves below them.
- Rises: the engine's rise events applied to each representative, self-loops included, as
  explicit BFS keeps a representative's self-loop rise.
- Loop marks: the greatest fixpoint of the states with a silent successor in the same block
  that differs from them; a block that keeps a state can loop. So can a block with a row
  whose inner class can loop: the blocks of the rows whose inner key (the inner S cells and
  the inner inputs the bits read) names such a class.

### When the symbolic route runs

The rule must not depend on the machine, so not on a memory stop. With the engine on,
`Classes::of` runs S explicitly under a state cap of `S_SYMBOLIC_STATES`. An S within the cap
completes that run and is read as before. An S that reaches the cap is handed to the engine,
and the symbolic route runs when the engine finishes S under its work budget and the
refinement finishes. Otherwise S runs again explicitly without the cap:

- the engine gives up (budget, nodes, `Inexact`, `Class`) within `MOST_STATES` states. When it
  is the work budget (`NoPartition::Work`) and the explicit run of S stops too, the cone runs
  unreduced and, left undecided, names the budget (`Classified::OverWork`). An S the engine
  had counted past `Room::most_states` when it stopped does not run explicitly: no such run
  fits in memory, so the cone runs unreduced at once;
- the pool refuses the engine or the refinement (`why=memory`), on a set of any count, as it
  refuses a cone's engine: a refusal in a crowded pool runs again alone. Under a pool no node
  cap bounds the refinement's stores but the most nodes their numbers name (`store::id_room`);
  the largest refinement that finished in the measurements below used 5,241,968 nodes, 28,928
  blocks, in 2.8 s. A refusal in a pool the cone filled alone on a set of more than
  `MOST_STATES` states is `why=past_bfs` (below);
- the cost guard stops the engine or the refinement (`NoPartition::Cost`, `why=cost`). The
  engine runs under the cones' guard (`learn::Budget::cost`, `over_cost`): it stops once its
  projections and relations cost more than explicit BFS of the states it has counted. The
  refinement of an S explicit BFS can finish
  ([where explicit BFS can finish](#where-explicit-bfs-can-finish), with the moves read off
  the set) stops once its map stores, counted over every round and compaction, have made one
  node per `S_STATES_PER_NODE` (2) states and `S_NODE_SLACK` (50,000) more; on an S explicit
  BFS cannot finish the refinement is not guarded. An S the guard stops does not run
  explicitly without a cap: it runs explicitly under the caps that stop it where explicit BFS
  cannot finish it (`guard_capped`), and an S they stop takes the route again unguarded, its
  count past the states that run reached. Without that second stage, clinic-ops
  `--entity Charge --instance-count 3` ran an S the guard stopped explicitly past 23 GB.

Three outcomes need no explicit run, and give what the explicit route would give:

- The engine stops at its budget, its nodes or a pool the cone filled alone after a round
  whose set held more than `MOST_STATES` states, or the refinement's store passes the most
  nodes it may hold or such a pool on such a set (`NoPartition::PastBfs`, `why=past_bfs`): S
  reduces nothing, as its explicit run would stop at `MOST_STATES`, the state cap or the
  memory limit, and the cone runs unreduced. Before the pool bounded the stores, an 8 M-node
  cap stopped them there; oidc-auth `--entity Interaction --instance-count 3 --memory 6GiB`
  has an S whose engine the pool now stops after counting 5.3 × 10^16 states, where the 4 M-node
  cap stopped it at 2.8 × 10^15, and it keeps this route. Every
  state of a set the engine saturated is reachable, so that count is a lower bound
  (`learn::reach_seen`).

- The count passes the run's state cap (`Caps::states`): S reduces nothing, as its explicit
  run would stop at the cap.
- A round has more than `TLA_CELL_BUDGET / |obs|` blocks: the quotient is `TooLarge`.
  Rounds only split blocks, so the refinement stops there. The walk that numbers the first
  labels stops at the first label past the limit, and at the map store's stop.

Without these two, oidc-auth at two instances under `Caps::VERIFY` (engine_equivalence)
refined an S of 6.8 × 10^10 states for 49 s up to the old 40 M-node cap, then ran it
explicitly. It also refined one of 1.7 × 10^10 states in 97 s into a partition too large
for the tables, where the explicit route stopped both at the state cap in about 15 s. With 8
cones at a time, the test reached 30 GB. With them, both S stop in 1.0 to 1.4 s, and the
test takes 113 s and 1.4 GB, against 108 s and 1.7 GB on main.

### Which route an S takes

`S_SYMBOLIC_STATES` is 50,000, and the cost guard above decides past it. Size alone does not
separate the S the route wins on from those it loses on. Per S of the samples at their
`// expect` flags, forced onto the route (`RDRA_ISH_SYMBOLIC_PARTITION_ABOVE=0`) against
explicit BFS of S, which leaves out the explicit partition after it:

| sample | states | explicit BFS | engine and refinement | map nodes a state |
|---|---|---|---|---|
| clinic-ops | 2,153,635 | 1,313 ms | 175 ms | 0.18 |
| food-permit-ops | 1,274,000 | 1,227 ms | 91 ms | 0.17 |
| food-permit-ops | 314,692 | 187 ms | 57 ms | 0.51 |
| clinic-ops | 85,154 | 57 ms | 46 ms | 0.60 |
| food-permit-ops | 52,444 | 27 ms | 11 ms | 0.38 |
| microblog-oidc | 708,940 | 925 ms | 2,748 ms | 14.7 |
| insurance-claim-ops | 633,787 | 854 ms | 10.5 to 13.8 s, 4 s of it the engine | 6.1 to 12.1 |
| insurance-claim-ops | 255,292 | 166 ms | 312 ms | 3.15 |
| food-permit-ops | 82,135 | 61 ms | 240 ms | 8.09 |
| clinic-ops | 55,419 | 33 ms | 92 ms | 4.05 |
| microblog-oidc | 12,183 | 6 ms | 2,275 ms | 632 |

The S the route wins on made at most 0.6 map nodes a state; those it loses on made 2 to 650.
The engine's fixed cost, a few to 30 ms an S, is about what explicit BFS of an S of 50,000
states costs, so an S within that stays explicit. An S past it pays for 50,000 explicit states
before the engine starts, and an S the guard stops pays for the refinement up to the guard
as well: microblog-oidc's S of 708,940 states stops after 0.2 to 0.3 s.

Instructions retired at `RDRA_JOBS=1`, and max RSS, against the rule before the guard, one
route past 4,000,000 states. The sample rows run `verify -o` at every `// expect` flag set of
`samples.txt`; the last three run `verify --no-prove` (`--memory 16G`, `8G` for
Investigation). `verify` prints the same bytes on each before and after:

| run | before | after |
|---|---|---|
| clinic-ops | 129.1 G, 680 MB | 95.2 G (−26%), 109 MB |
| food-permit-ops | 94.7 G, 637 MB | 59.5 G (−37%), 86 MB |
| oidc-auth | 1,377 G | 1,215 G (−12%) |
| oidc-auth `--instance-count 1 --prove` | 66.9 G, 370 MB | 36.5 G (−45%), 63 MB |
| insurance-claim-ops | 435.4 G | 447.5 G (+2.8%) |
| microblog-oidc | 89.2 G | 93.2 G (+4.4%) |
| every sample run, summed | 2,366 G | 2,120 G (−10.4%) |
| clinic-ops `--entity Charge --instance-count 2` | 43.2 G, 676 MB | 6.3 G (−85%), 64 MB |
| insurance-claim-ops `--entity Investigation --instance-count 3` | 2,067 G, 1.63 GB | 1,940 G (−6.1%), 1.52 GB |
| clinic-ops `--entity Charge --instance-count 3` | 3,955 G, 7.41 GB | 3,949 G (−0.2%), 7.38 GB |

Of the 400 TLA+ and CFG files `-o` writes on the samples,
one changes: food-permit-ops' `Cone_AfterAssert_SuspendBusiness_0.tla`, whose class tables
list the same classes under other numbers. The owner accepted that (2026-12-06): the counts
stay, and class numbers, representatives, TLA+ tables and lifted traces may differ on the
route. An S that takes the route is not checked by the explicit route's per-edge checks
([Fault checks and the certificate](#fault-checks-and-the-certificate)).
`RDRA_ISH_SYMBOLIC_PARTITION_ABOVE=<states>` moves the threshold; `0` sends every S the
engine finishes to the route, guarded, which is how A1 is checked on the samples.

### A cone decided unreduced

The reduction exists for explicit BFS, whose cost follows the states. The engine's cost
follows the diagram, and an S with too many states to partition can sit in a cone whose
diagram is small. At three instances insurance-claim-ops spends about 50 s on the partition of
one S of 52,494,080 states, where the engine decides each of its cones, of 10^11 to 10^12
states, in about 1 s.

So `verify` takes a cone's system from `safety_cone_for`, `cone_decided` or `property_cone_for`:

1. It reduces the cone, but gives up on an S past `COSTLY` (250,000): the units the engine
   may spend on the set and the partition of S and, once the cost guard or that limit stopped
   it, the states explicit BFS may explore of S. Each is about a quarter of a second
   (`Classified::Costly`). BFS is left out where the engine already counted more states than
   that. It is not left out for a small S, whose classes serve every cone that reduces by it:
   insurance-claim-ops has one of 63,984 states that the engine spends the limit on.
2. On such a stop the engine decides the unreduced cone whole, under its cost guard and
   `WHOLE` (20,000,000 units). It answers everything the cone's run will be asked: the
   findings of the targets, the property, or the lasso search of a liveness property. If it
   can, the cone runs unreduced and prints its own count.
3. Otherwise the cone is reduced as before, without the limit.

Several cones can reduce by one S that costs too much, each with other observed vars. An S on
which the engine spends its units before it closed the set, or compared it with what the cone
reads, costs too much for all of them. `QuotientCache` keeps that stop for the command, so only
the first cone pays for it (`QuotientCache::unlearned`).

A cone whose S stays within `COSTLY` prints its reduced count. Of the samples at the default
bounds, seven cones of microblog-oidc and one_time_token do not. Both limits count work, and
`--work` lowers them, so the choice does not depend on the machine. The one exception is a memory stop, which is not cached.

The attempt drops its set and keeps its answer. An entity cone's run takes that answer, since
the attempt decides the cone under the run's own caps and checks (`cone_decided`), and so does
the plain run of a liveness property that holds (`LiveHolds`). A safety cone's run takes it too
(`SafetyDecided`), unless every check is broken or it also asks for the vacuity of a check the
cone does not hold. Two runs still decide their cone a second time: an `always`'s, and that of
a liveness property with a counterexample, whose trace the run finds. A failed attempt costs at most `WHOLE` on top of
the reduction.

`COSTLY` was 1,000,000 until most of what `verify` spent on several models went to reductions
that ended there, before the engine decided the unreduced cone in a fraction of the time. The
gain is flat around the present value: over 27 models, 22 of them not samples, the CPU time
at 250,000 was 34% lower, and at 100,000 with the same 250,000 states for BFS 41% lower, but
there more cones lose their reduced count.

Three runs never take this route: one that writes modules (`Caps::cell_budget`), since TLC
checks the cone BFS explores, one with a deadline or entity views, which the engine does not
take, and one with the engine off. The route skips work, so no `shadow` twin holds it; a
kept answer has one, a second run of the engine (`decided_cone` for an entity cone,
`kept_safety` for a safety cone). Rule 8
of [the engine agreement](../engine-agreement.md) compares unreduced with reduced verdicts on
the corpus, and the samples' output at their `// expect` flags was compared before and after.

### Fault checks and the certificate

The explicit route checks the partition and the tables against every edge of the run
(`certificate::stable`, `marking_splits_nothing`, `hypotheses::rise_faults`, `loop_faults`).
The symbolic route has no edge list. Its checks:

- **Stability.** The last round of the refinement splits nothing, and recomputes `W` and `R`
  from the relations. This is the same code that refined, so it is not independent. The
  independent check is the twin below.
- **Rises.** `rise_function`: each rise of a representative keyed by its inputs enters one
  class; otherwise the classes are `Untrusted` and the cone is decided unreduced. Not built:
  the stage check of `rise_faults` on each representative's rises, and `succ_covers` per
  learned rise tuple.
- **Loops.** `loop_faults` reads the same fixpoint the marks come from, so it adds nothing; it
  is dropped on this route.

### The `shadow` twin

The explicit partition is the twin. In a `shadow` build, for every S run that explicit BFS
completes under `reference::SHADOW_CAP` (2.5 M states), the symbolic route runs beside it and
`Classes::of` panics with `shadow: symbolic::partition:` unless:

- the blocks are the same partition: every explicit state is in the set, and its explicit
  class and its symbolic class map one to one;
- the class moves, rises, `init` and loop marks are equal once each symbolic class is mapped
  to the explicit class with the same block.

`RDRA_ISH_SHADOW_STATS=1` counts the comparisons (`symbolic_partition`). The planted bug drops
the rise signature from a round; the twin catches it on food-permit-ops at default bounds,
whose S have rises.

The class moves have a twin of their own: `symbolic/partition/reference.rs` reads each
event's moves as they were read before the walk, the preimage of the whole partition paired
with it, and `SymPartition::moves` panics with `shadow: SymPartition::moves:` unless the two
give the same pairs per event. A test build checks every call too, and a `shadow` build
counts them (`symbolic_class_moves`), including on an S past `SHADOW_CAP`, which the
explicit twin skips. The planted bug stops the walk at the trie's end even where the
source's and the successor's maps differ; the unit test, microblog-oidc and patent-ops catch
it.

The loop marks have one too. `SymPartition::cycle_blocks` keeps each silent event's memo of
the cycle check (`Refine::cyc`) across the fixpoint's rounds: a round drops rows, which
changes the set's nodes only above them, so a pair of nodes the round left alone answers from
the memo. The memos are charged to the pool as they grow, and the read stops where the pool
refuses them (see [The engine's own memory](#the-engines-own-memory)); the twin runs once the
marks gave them back. The reference in the same file runs each round whole on fresh memos, as
the loop marks were read before, on a copy of the store, and `cycle_blocks` panics with
`shadow: SymPartition::cycle_blocks:` unless the two mark the same blocks. A test build checks
every call, and a `shadow` build counts them (`symbolic_loop_marks`). The planted bug leaves
the `differs` bit out of the memo's key, so a row that moved to itself answers as one that
moved to another row; the unit test and patent-ops catch it, and microblog-oidc does not.

### Lift

`lift` runs S again explicitly to find a class move's S path (`lift.rs`), and it still does on
a cone reduced by the symbolic route. It needs no change for that route: it maps each class
to an explicit block through the class's representative (`rep_blocks`), and a symbolic
representative is a reachable state of S, so it is in the run. The cost is the explicit S
run the route skipped, paid only when a reduced cone has a trace to print, where the explicit
route pays it for every reduction. At default bounds no sample takes the route, so no lift
changes. Above the threshold a lift of an S of 10^9 states or more will not finish.

A lift that does not run S: search S from the concrete state by BFS restricted to the moves
of the class it is in, until it reaches a state with the move, reading blocks from `P`. That
search is bounded by one class's states, not by S. Not built.

### Measurements

Release build, the 18-core development machine at load 5 to 14, `RDRA_JOBS` default. The
end-to-end runs used a probe build that routed every S symbolically; the probe is not on the
branch.

- **The twin at default bounds.** Every `verify` line of `samples.txt` (49) in a `shadow`
  build: 118 S runs compared (`symbolic_partition=118/0/0`), none skipped or stopped. Two
  planted bugs are caught: a round without the rise signature (food-permit-ops) and no inner
  loop marks (microblog-oidc). The corpus (`engine_corpus`) was not run.
- **A1 at default bounds.** On the prototype before the semi-naive step, with every S of
  every sample routed symbolically (49 `verify` lines of `samples.txt`): stdout and exit
  status are byte-identical to the explicit route, insurance-claim-ops' lifted deadlock trace
  included.
- **Food-permit-ops at three instances**, per S, in two regimes. With `TLA_CELL_BUDGET` as
  it is, the reductions with inputs over 28,944 and 51,200 classes are rejected and retried
  without inputs, with 40 classes, and the outer S nest over that weaker inner reduction.
  With the budget lifted (probe only) they nest over the 51,200-class one. "Classes read" is
  the time to read the class moves, rises and marks off the partition, which the prototype
  does per representative; the 1.0 × 10^9 S is refined by three cones at once.

  | Regime | S states | Classes | Engine set | Refinement | Classes read | Explicit S run |
  |---|---:|---:|---:|---:|---:|---|
  | both | 40,236,992 | 28,928 | 80 ms | 0.9 s | 1.0 s | finishes, same blocks |
  | both | 1,005,924,920 | 28,944 | 0.25 s | 27 s | 19 s | did not finish |
  | both | 2,595,279,360 | 51,200 | 0.12 s | 13 s | 9 s | did not finish |
  | budget as is | 277,991,202,600 | | 0.25 s | 8 M-node cap at 170 s | | not run |
  | budget as is | 6,216,048,171,830 | 3,536 | 0.6 s | 170 s | 70 s | not run |
  | budget lifted | 8,544,400 | 43,952 | 0.47 s | 35 s | 16 s | not run |
  | budget lifted | 199,716,485 | 3,536 | 1.3 s | 45 s | 23 s | not run |

- **Clinic-ops at three instances**, with the cell budget as it is (not run lifted). The
  engine finishes every S (up to 1.9 × 10^11 states,
  10 s). The refinement finishes all but two (52,717 classes on 193,377,764,480 states in
  38 s); the two S of 185,877,418,464 states, whose labels alone number 57,580, pass
  the store's 8 M-node cap of the time at 165 s. Reading the classes per representative took 375 and 385 s on the
  38,136- and 52,717-class partitions, and both pass the cell budget (953,400 and 1,423,359
  cells). The run was killed at the 16 GB cap at 775 s, with two stores at that cap among
  what it held; 5 cones were decided from the set and 14 fell back to explicit BFS.

- **The class moves at three instances.** `--instance-count 3 --entity E`, the preimage per
  event (now the twin) against one walk per event, release builds at cb4812fa, one run each,
  `read_ms` of `RDRA_ISH_SYMBOLIC_STATS`. The preimage's pairing made a map of every row
  whether the event moved it or not: 82 s of clinic-ops' 105 s over 1,677 events. Stdout is
  the same, and so are the states and classes.

  | S | States | Classes | Read, preimage | Read, walk | Max RSS, preimage | Max RSS, walk |
  |---|---:|---:|---:|---:|---:|---:|
  | clinic-ops `Charge` | 193,377,764,480 | 52,717 | 106.7 s | 25.4 s | 10.7 GB | 11.5 GB |
  | food-permit-ops (four cones) | 1,005,924,920 | 28,944 | 4.0 s | 0.07 s | | |
  | food-permit-ops `Inspection` | 8,544,400 | 43,952 | 5.4 s | 2.3 s | 6.5 GB | 4.3 GB |
  | food-permit-ops `ChangeNotice` | 199,716,485 | 3,536 | 9.8 s | 5.4 s | 4.9 GB | 3.4 GB |

  Timed apart in a scratch build, the walk reads `Charge`'s 1,677 events in 1.3 s, where
  the preimage took 82 s, and the 199,716,485-state S's 176 in 0.13 s. What is left is the
  loop marks' fixpoint (`cycle_blocks`): 22.3 s of `Charge`'s 24.1 s read and 5.0 s of the
  other's 5.2 s.

- **The loop marks at three instances.** The same runs, each round on fresh memos (now the
  twin) against each event's memo kept across rounds, release builds at 6f2a4ef6, one run
  each. `Charge`'s fixpoint takes 20 rounds and `ChangeNotice`'s 9. Timed apart in a scratch
  build, `Charge`'s first round costs what it did (1.9 s, 2.1 s before), and the 19 after it
  take 1.2 s where they took 20.2 s: they answer most pairs from the memos. The memos end at
  55 M entries of 16 bytes. Stdout is the same, and so are the states and classes.
  Two runs of the main build on `ChangeNotice` peaked at 3.7 and 3.9 GB, so the RSS columns
  say only that the kept memos stay under the refinement's peak on these S.

  | S | Read, fresh memos | Read, kept memos | Wall, fresh | Wall, kept | Max RSS, fresh | Max RSS, kept |
  |---|---:|---:|---:|---:|---:|---:|
  | clinic-ops `Charge` | 23.9 s | 4.7 s | 132 s | 112 s | 11.4 GB | 11.7 GB |
  | food-permit-ops `ChangeNotice` | 5.2 s | 1.7 s | 75 s | 71 s | 3.7 GB | 3.3 GB |
  | food-permit-ops `Inspection` | 2.4 s | 1.6 s | 64 s | 63 s | 4.0 GB | 3.9 GB |

  Re-checking only the rows with a move into what the last round dropped, on fresh memos,
  did not pay: in one scratch run, on a loaded machine, `Charge`'s fixpoint took 25.4 s
  against 22.3 s. Likely the dropped rows' map costs as much to walk as the set's, though
  they are few.

- **The loop marks' memos in the pool.** `Charge` at three instances, release builds of
  3282dd16 and of the change that charges the memos, two runs each at the default
  `--memory` (20 GiB), one at 1400 MiB. The memos peak at 1.5 GiB of tables
  (`marks_mib=1514.8`), so the most the engine held rises from 1.2 GiB to 1.7 GiB
  (`held_mib`). At the default the pool has room: the second pair, at load 3, read in 4.8 s
  and 4.8 s, ended in 114 s and 113 s, and peaked at 12.1 and 11.9 GB; stdout is the same.
  At `--memory 1400MiB` the pool refuses the memos, the partition stops
  (`no route why=memory`, `held_mib=1425.8`), and the cone runs unreduced: its explicit run
  passed the cost cap of the time, 8 M states, and the engine gives up on nodes, where the main build
  read the marks and ran reduced cones of 4.0 M and 4.6 M states. Stdout is the same as
  main's there, since the sample's `Charge` scope checks nothing, and the process peaks at
  4.6 GB against main's 5.7 GB. It still peaks
  above the limit: the pool then counted the engine's structures, not the refinement's
  other memos and its tries (counted since, see the next item), the explicit runs' own
  tables or the process's other memory.

### What it unlocks

Nothing at three instances, on its own. Food-permit-ops shows the two limits behind the
partition:

1. **The TLA+ cell budget.** The inner reductions with inputs have 28,944 and 51,200
   classes, 665,712 and 1,792,000 cells against `TLA_CELL_BUDGET`'s 530,000. Each is retried
   without inputs, with 40 classes, and an outer S nested over that weaker reduction grows
   from 8,544,400 states to 277,991,202,600, whose refinement passes the store's 8 M-node cap
   of the time. The run was killed at the 16 GB cap at 461 s, holding two stores at that cap; of its cones 5 were
   decided from the set, and 6 fell back to explicit BFS (4 reduced, 2 plain).
2. **The reduced cones.** With the budget lifted (probe only), every partition is accepted (at
   most 51,200 classes and 1,792,000 cells), and every S refines. The engine stops at its
   default guards on the six reduced cones (three on the cost guard, three on the call
   budget, each within 200 ms), and the run was killed at the 16 GB cap at 187 s, about a
   minute after the cones started, in explicit BFS. How many states those cones have was not
   measured.

Both limits were then measured with the owner's decisions of 2026-12-06 (the cell budget no
longer binds a `verify` that writes no module, #747) and with the engine's guards on cones
lifted (probe only: 200 M calls, no cost guard, 30 M nodes), killed at a 32 GB cap:

- **Food-permit-ops.** Every S partition is accepted. Of the six reduced cones, the engine
  decides four: 140,348 states in 1.9 s (4,197 calls), 52,648 in 5.2 s, and 6,191,139 and
  166,571,283 in 18 s each (1,336,968 calls, most of them recanon). The fifth has
  119,235,450,105 states, which the engine counts in 124 s with 21 M nodes, but `decide`
  falls back past `MOST_STATES` (2^32 - 1, the most explicit BFS can number), and explicit
  BFS of it cannot finish. The sixth had not finished when the run was killed at 357 s.
- **Clinic-ops.** The engine decides 26 cones, plain ones of up to 3,942,323,040 states in
  8.5 s and a reduced one of 45,345,701 in 55 s. Three plain cones, of 390,044,388,552 and
  743,509,524,816 states (twice), pass `MOST_STATES` and fall back; the run was killed at
  659 s. Two S of 7,114,340 states with 57,580 labels pass the refinement's 8 M-node cap of
  the time and would run explicitly, which they can.

So neither sample finishes at three instances with the route, the cell budget lifted and the
engine's guards raised: each has cones past `MOST_STATES`. Deciding those from the set would
give a verdict where explicit BFS can only stop, which is for the owner to decide. The guards
the engine needs on the cones it decides are about 1.4 M calls with no cost guard; the cost
guard stops every one of them in its early rounds.

### Build order

1. Built: the refinement and its twin (`symbolic/partition/`, `Classes::symbolic_twin`).
2. Built: the route past `S_SYMBOLIC_STATES` (50,000) under its cost guard, with the engine on, with the
   `rise_function` check; the class moves read as sets, one walk per event, on up to 8
   threads. The rises stay per representative, which takes under a millisecond on
   clinic-ops' 52,717 classes.
3. Not built: the lift by a search inside one class.
4. Built: deciding cones past `MOST_STATES` from the set (#749), shared ones included, with the
   call budget grown with the count, and an S past `MOST_STATES` left unreduced without its
   explicit run (stage 0 of the reduction plan).

## Liveness on sets

`eventually` and `leads_to` were explicit only, so a liveness property was `not decided` on every
cone explicit BFS could not finish. The engine now decides them on its set
(`symbolic/liveness.rs`).

**What it looks for.** The criterion is the one explicit BFS uses
([liveness by fair components](./native-temporal-verification.md#liveness-by-fair-components)).
Per binding, `N` is the states of `R` where the goal fails, and `F` is the states a triggered
state of `N` reaches inside `N`. The property fails when `F` holds a stop or a fair cycle.
`F` comes from saturation inside a constraint (Zhao and Ciardo, ATVA 2009), and one step of
each move from `F` then checks that `F` is closed. The stops are one set difference per fair
instance.

**Two searches for a fair cycle.** A property holds only when both find none:

- **Forward layers** (`Search::layers`). Layer `k` is the states of `F` that a path reaches after
  `k` rounds, where a round meets each fair instance disabled or taken, and makes one move at
  least. An empty layer proves that no path makes that many rounds. That is what k-liveness
  proves with a counter (Claessen and Sörensson, FMCAD 2012), without choosing `k`: a layer equal
  to the one before it holds a fair cycle.
- **The Emerson-Lei fixpoint** (`Search::fair_paths`). It is the greatest set whose every state
  has a move into the set and, per fair instance, a path inside the set to a state where the
  instance is disabled or steps into the set. It starts from the last layer, and the lasso of a
  violation is walked inside it.

When the two disagree the engine gives no verdict and the cone runs explicitly. A `shadow` build
panics.
`proofs/lean/RdraIsh/SetSearch.lean` proves that each search ends at a set that is empty exactly
when `F` holds no fair cycle.

**Moves that lie on no cycle.** Both searches use only the moves that may lie on a cycle
(`cyclic`). A cycle returns each cell to its value, so a move on one changes each cell inside a
strongly connected part of that cell's values. Without this, each step of a long workflow costs a
pass. With it, a deep acyclic model of 2,176,828,993 states took 13 ms, against about 600 ms.

**The lasso.** A lasso prints only after it replays through the step relation, fails the property
and passes the fairness check, as an explicit run's does
(`TransitionSystem::certified_lasso`). It need not be the shortest.

**When the set decides.** `TransitionSystem::run_live` computes the set of every liveness cone
under the cost guard, and the searches run on it once it passes its certificate. A property
is decided there, and one that fails prints the set's lasso (decision 11). A cone the
cost guard stops runs explicitly first, as in the safety pass.

The two searches may make as many nodes as half the work left in
[the work budget](#the-work-budget). On a cone explicit BFS can finish they may make at most one
node a state and 2,500 more (`cheaper_than_bfs`), about what explicit BFS and its search cost.
A search that passes its limit, or the memory pool, leaves the cone to explicit BFS.

A property whose cone is an entity's cone is read off that cone's run when the entity pass ran it
explicitly, and otherwise gets a set of its own.

**Merged relations.** Both searches step by relations merged into one a level (`Moves::merged`):
all the moves, those that may lie on a cycle, and the two of each fair instance. On patent-ops
without the `.fair` of `GrantEnds` at four instances the whole `verify` took 0.9 s in place of
2.4 s.

**A reduced cone.** A counterexample under the plain fairness asks for the run with
`WF_vars(Next)`, on the reduced cone first
([the theorem](../theory/cones.md#wf_varsnext-on-a-reduced-cone)). The set answers it as
explicit BFS does: a state where no fair instance is enabled is also a stop when its class can
loop (`Stops::Looping`, off `Reduction::can_loop`). When the property holds there, neither the
reduced cone's explicit run nor the unreduced cone is needed (`LiveRun::decide`). A
counterexample is lifted to the unreduced cone and checked there
(`TransitionSystem::lifted_verdict`). Where explicit BFS can finish the reduced cone, one that is
spurious or does not lift is asked of it; a spurious one then goes to the unreduced cone, which is
routed the same way.

**The whole-model run.** The properties no cone decides are read on one set of the whole model
under `WF_vars(Next)`, an `always` by the reader of [the safety
forms](#stage-6-safety-properties) (`TransitionSystem::decide_on_set`), whatever the set's count,
past 2^64 too. The engine gets the work budget, or
1,000,000 units for each second of `--temporal-budget` when they are fewer: a count stops the
engine at the same point on every machine, where a clock would not. When it makes no set, explicit
BFS runs with the whole `--temporal-budget`, as it did before, so the engine's time is on top. A
unit took 0.15 to 0.26 µs in whole-model runs of insurance-claim-ops without its `.fair`, on the
Mac of the table below, and about 2.6 µs in a run of 359 M units on a loaded 4-core
Linux machine, so that time can pass the budget. The twin is `symbolic_whole`.

**The `shadow` twin.** `symbolic_liveness` decides each liveness property of a complete explicit
run on the engine's set too. The verdicts must be equal, and the set's lasso must certify itself.
Where the set decides a cone explicit BFS can finish, a `shadow` build runs the cone explicitly
as well. `symbolic_merged` holds each step and closure by merged relations to the one by each
relation on its own.

**Measurements.** Release build, 4 cores and 15 GB, one run each. "Set" is the time to compute
`R`, and "search" is one of the two searches.

| Cone | States | Set | Emerson-Lei | Layers | Explicit BFS | Explicit search |
|---|---:|---:|---:|---:|---:|---:|
| patent-ops `GrantEnds`, 3 instances, reduced | 87,050,485 | 311 ms | 66 ms | 51 ms | 298 s | 251 s |
| the same, 4 instances | 114,143,761,001 | 6.2 s | 2.7 s | 1.0 s | cannot finish | |
| 8 flags beside a rework loop, 2 instances | 1,639,681 | 4 ms in all | | | 11.0 s | 5.4 s |
| insurance-claim-ops `ClaimEventuallyDecided`, 2 instances, reduced | 633,787 | 8.5 s | | | 1.06 s | 0.81 s |

`verify --no-prove` of patent-ops at 3 instances, where that cone is the first row's, took 22 s and
1.2 GiB with the set asked first, against 160 s and 10.3 GiB when explicit BFS got every cone it
can finish (M-series Mac, 18 cores, one run each, `--memory 20GiB`).

Whole-model runs, on that Mac (time of the whole `verify --no-prove`):

| Model | Whole-model states | Explicit BFS | Set |
|---|---:|---:|---:|
| 8 flags a job, 2 instances, holds | 37,834,868 | 46 s, 6.9 GiB | 0.02 s |
| 10 flags a job, holds | 604,323,956 | not done after 400 s, 28.9 GiB | 0.04 s |
| patent-ops without the `.fair` of `GrantEnds`, fails | 17,923,073,344,687,869 | not done after 400 s, 30 GiB | 0.9 s |

The explicit run of `GrantEnds` held 8.6 GB. The `ClaimEventuallyDecided` row is why the cost guard stays: that
cone's relations cost the engine more than the whole explicit run. In `verify`, two `leads_to` on
a guarded panel of 9,663,774,721 states are decided in 0.1 s
(`cli/tests/verify_cli.rs::a_liveness_property_is_decided_on_the_symbolic_engines_set`). In every
case but the small ones the time goes to `R`, not to the search, so the limit for liveness is now
the limit for the set.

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

Before decision 11, patent-ops' two largest reduced cones (0.2 M and 1.3 M states), read again by a
later pass (`shared`), still ran explicitly. The engine counts them first, and every shared cone of
the samples, before it falls back: 85 ms of engine time over all sample runs on the cones that
fall back as `shared`, 23.6 ms at most on one cone (a shared cone the engine gives up on prints
`gave_up_*` and is not in that sum), within the noise of `verify`'s wall time.

Past `MOST_STATES` (stage 0 of the reduction plan): oidc-auth `verify --entity Interaction
--instance-count 2` decides the shared `Cone_Forbidden_Interaction_1`, 17,054,689,965 states,
in 13 s (engine 1.1 s, 1,230,118 calls) with a peak of 894 MB, where it printed no verdict in
150 s. At three instances, `--no-prove --memory 6GiB` stopped at 240 s, clinic-ops decides 12
cones, a plain one of 390,044,388,552 states among them, where main reached no cone, since an
S past `MOST_STATES` now leaves its cone unreduced instead of running explicitly.

## Open questions

- **Building the relations once under the guard.** While the cost guard applies, each round
  still builds every relation again from all its tuples (`learn::relation`); past it
  [the pass](#one-pass-past-the-guard) does not. On clinic-ops' reduced cones of 8,723 states
  the rebuild takes about 204 of their 250 ms: 20 k tuples over wide class keys, 15 rounds.
  These cones would still lose to explicit BFS's 4 ms, and the guard weighs the rebuild
  (`relation cells / 40`), so its weight must change with it.
- **The refinement of an S.** With the set of an S closed in a second or less, its refinement
  is what takes the time: each round computes every signature again.
