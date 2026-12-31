//! The `shadow` feature (#275): each fast function that has a reference twin also runs the
//! twin and panics, naming the call, when the two differ. A run of a `shadow` build over the
//! samples and the corpus holds every fast path to its reference on every call it makes.
//!
//! The twins live in files of their own, so a diff shows whether a change touched one. Each
//! twin's module compiles under one of three gates:
//!
//! - `feature = "shadow"` alone, for most twins.
//! - `any(debug_assertions, feature = "shadow")`: a debug build checks every call too.
//!   `explore/moves/reference.rs`, `explore/step_cache/reference.rs` and
//!   `reduce/fold/reference.rs`.
//! - `any(test, feature = "shadow")`: a test build checks or calls the twin as well.
//!   `reduce/partition/reference.rs` and `symbolic/partition/reference.rs`.
//!
//! | Fast path | Twin |
//! |---|---|
//! | `each_masked` (`explore/moves.rs`, #713), each param's candidate mask read from the masks of the state's `SlotTest`s, each computed once for every action (`Masks`, `explore/plan.rs`) | `explore/moves/reference.rs`: `each_planned`, each action's masks computed for it alone, as before #713, counted as `enable_mask` |
//! | `each_planned` (`explore/moves/reference.rs`, #253), each param's candidates one mask (`ParamSlots`, #296) | `explore/moves/reference.rs`: `bindings` filtered by `pre_guards_hold`, both in `explore/moves.rs` |
//! | a guard the row tests leave, a guard on the successor, a state rule and an `after` assertion's post read compiled: negations pushed onto the atoms, each atom a table, a condition read before the rows it does not name (`Compiled`, `explore/compiled.rs`, #938) | the `Pred` tree read by `eval` and `find_violation`, on every read, and the `after` assertions a step breaks found by `after_violation` (`explore/bfs/reference.rs`: `check_broken`), counted as `compiled_pred` |
//! | a step cache hit, an action's moves from a state taken from the moves recorded for the bytes of the cells it reads (`step_cache.rs`, `each_raw_move` in `explore/moves.rs`, #709) | `explore/step_cache/reference.rs`: the action's moves generated uncached (`each_step`), compared move by move, counted as `step_cache` |
//! | `Successor::fork`, a step's open choices made in place in one state (`explore/successor.rs`, #296) | `explore/successor/reference.rs`: each combination built in a state of its own, counted as `fork` |
//! | `some_successor`, a post-guard read alone over the choices it reads (`explore/scan.rs`) | `explore/scan/reference.rs`: read on every successor of the step, counted as `read_choices` |
//! | a chunk expanded into the buffers of one already read (`Scratch::spare`, `explore/bfs.rs`, #296) | `explore/bfs/reference.rs`: the chunk expanded into fresh buffers, every move, end and probe compared, counted as `recycled` |
//! | `Seen` (`explore/arena.rs`, #240) | `explore/arena/reference.rs`: an ordered map of the state bytes |
//! | `observe`'s source pattern, looked up once per state (`explore/bfs.rs`, #251) | `explore/bfs/reference.rs`: the lookup on every edge |
//! | `observe`'s skip of a row whose columns are unchanged (#251) | `explore/bfs/reference.rs`: what the edge would intern |
//! | `quotient_blocks` (`reduce/partition.rs`, #252), silent cycles inside a block contracted and the rises split in the silent edges' passes | `reduce/partition/reference.rs`: the sweeps, on quotients of up to `SHADOW_CAP` states |
//! | each state's `obs` and input label read into one buffer and looked up by reference (`initial_labels`, `reduce/partition.rs`) | `reduce/partition/reference.rs`: each state projected into a state of its own, in a map of states, counted as `initial_labels` |
//! | a rise's source told to be its class's representative by its index in the run (`Classes::of_graph`, `reduce/partition.rs`) | `reduce/partition/reference.rs`: the source unpacked and its bytes compared with the representative's, counted as `rep_index` |
//! | a `QuotientCache` hit (`reduce/cache.rs`, #252), a declined entry's included (#289) | `Classes::of` itself, through a cache that holds nothing |
//! | a run of S another quotient key ran (`QuotientCache::run_of_s`, #296) | a fresh run of the sub-lifecycle |
//! | an S the engine gave up on for another quotient key before it learned the set (`QuotientCache::unlearned`) | the engine's attempt on the S again |
//! | the first order's rounds, not run again after the search for an order when they gave up (`in_turns`, `symbolic/learn.rs`) | the same rounds, counted as `first_rounds` |
//! | a cone's run taken from an earlier cone with an equal plan (`run_cones` in `targets.rs`, #296) | a fresh run of the cone's own plan, without a pool, counted as `shared_cone`; a run decided from the engine's set is held to explicit BFS for the targets of every cone that takes it, by the engine's own twin |
//! | the premises of a temporal property met among the first states of its cone (`premises_met_early` in `targets.rs`) | the whole cone's explicit run, on which the property is not vacuous, counted as `met_early` |
//! | a cone's run answered by what the engine decided of the cone to choose it unreduced (`ConePlan::run` in `targets.rs`, `cone_decided` in `reduce/whole.rs`) | the engine's run of the cone's own plan, without a pool: the same count, violations and findings, counted as `decided_cone` |
//! | a safety cone's run answered the same way (`SafetyDecided::run` in `targets.rs`) | the engine's run of the cone, without a pool: the same count, violations and vacuity, counted as `kept_safety` |
//! | the reduced step's class moves (`moves_of_into`, #252) | `reduce/reference.rs`: `moves_from` |
//! | a reduced state's key, input bytes and S part copied a run of adjacent vars at a time (`Runs`, `reduce/mod.rs`, #296) | `reduce/reference.rs`: the copies one var's span at a time, counted as `reduction_runs` |
//! | a fold's input bit without allocations (`Fold::holds`, `reduce/fold.rs`, #296) | `reduce/fold/reference.rs`: the bit with its `Vec`s |
//! | edges without their source, binding ids in 1 to 4 bytes, parents (`explore/edges.rs`, #296 2.1) | `explore/edges/reference.rs`: the 12-byte `Edge` list and the parent edges, as a run kept them before |
//! | an after-assert step's ends recorded on a run without an edge list (`StepEnds`, #296 2.1) | `ComponentRun::step_ends`'s scan of that 12-byte list |
//! | states packed into their cells' bits (`States`, `explore/arena.rs`, #296 2.3) | the states unpacked, beside the packed rows, compared on every read; `Seen`'s twin keys the unpacked bytes |
//! | a move the expanding thread found to repeat an earlier move of its chunk (`Probe::SameAs`, `explore/probe.rs`, #296 3.1) | `Seen`'s twin: the state it names is the one the earlier move reached |
//! | a binding's id looked up by its number (`Bindings::id_numbered`, `explore/bfs.rs`, #296 3.1) | the map from params to ids `Bindings::id` keeps |
//! | a worker's probe of the run's shared table (`Probe::Hit`, `explore/probe.rs`, #296 3.1) | `Seen`'s twin: the state the hit names is the one the key is |
//! | the shared table's growth (`table::Writer`, `explore/table.rs`, #296 3.1) | a hashbrown table filed alike: the two capacities are equal after every insert |
//! | the reader's look-up of a `Miss` among the states admitted since its chunk was handed out (`Recent`, `explore/bfs.rs`, #296 3.1) | `Seen::find_hashed` on the run's whole table |
//! | a graph's adjacency, its two directions built side by side (`Graph::adjacency`, `explore/graph.rs`, #296 3.1) | `Adjacency::new`: one direction after the other |
//! | a graph's predecessors built alone, its successors only once a reader walks forward (`Graph::backward`, `Graph::forward`, `explore/graph.rs`) | `Adjacency::new`: its predecessors, and the whole once the successors are added, counted as `backward_adjacency` |
//! | the states that can leave each column and slot, side by side (`leave_columns`, `findings/reference.rs`, #296 3.1) | `can_leave` on each column and slot in turn |
//! | the first stuck instance of each open state, each column and slot's two cells read once into a byte per state (`first_stuck`, `findings.rs`) | `findings/reference.rs`: the cells read from the packed rows per edge and per state, the states that can leave held for every column and slot (`leave_columns`) |
//! | the states that can leave each column and slot found by sweeping the run's own moves, when the pool has no room for the predecessor lists (`leave_sweeping`, `findings.rs`) | the predecessor lists' result (`leave_cells`) on every deadlock check that builds them, counted as `leave_sweeping` |
//! | the admission check's skip of a rule whose read cells the step left as they were (`Bfs::check_invariants`, `explore/admission.rs`, #710) | each skipped rule evaluated, a violated one a panic, and the rules found violated held to `explore/bfs/reference.rs`: `violated_rules`, every open rule evaluated, counted as `rule_skip`. The skip does less work rather than the same work faster: a release run's skip rests on the proof under N5 in docs/theory/native.md and, within its cap, on the closure check, which evaluates every rule on every stored state |
//! | the closure check's moves from a stored state written into buffers it keeps from one state to the next (`moves_from`, `explore/closure.rs`) | `explore/closure/reference.rs`: the same moves each in a `Move` of its own, compared in order, counted as `closure_moves` |
//! | the miner's sets, each run recorded on its own thread and the parts merged in cone order (`Seen::merge`, `prove/mine.rs`) | `prove/mine/reference.rs`: every run recorded into one set per system, run after run, counted as `mined_seen` |
//! | the Houdini rounds' checks left out: a lemma another member implies, and a check whose unsat core still stands (`Implied`, `Unbroken`, `prove/consecution.rs`) | `prove/consecution/reference.rs`: the rounds with every check of every pass, the kept sets equal, counted as `consecution` |
//! | a proof taken a part of the system at a time, the parts sharing no entity, each in a z3 context of its own (`prove/parts.rs`, #992) | `prove/parts/reference.rs`: the rounds over the whole system in one context, the kept sets equal, counted as `proof_parts` |
//! | the reachable set and count of a cone, plain or reduced, computed by MDD saturation, its relations learned from the move generator on `Plan::reads`, and for a reduced cone from the reduced move function on the class key too (`lifecycle/symbolic/`, unless `RDRA_ISH_SYMBOLIC=0`, docs/design/symbolic-engine.md stages 1.1 and 1.3) | the cone's explicit BFS run itself: the count equals its states and the set holds each, counted as `symbolic_set`; a give-up other than at a limit (budget, nodes, count) on a cone the run completed fails too. Not a second run: the engine runs beside the explicit run, which decides the cone |
//! | the engine's set learned with an action split into one group per binding, each reading its binding's `step_cells`, and each binding into one group per way its guards hold, each reading its way's cells (`symbolic/learn.rs`, `symbolic/lift.rs`, `Refine::Asked`, docs/design/symbolic-engine.md#groups-per-binding and #witnesses-and-disjuncts) | `symbolic/learn/reference.rs`: the set learned on one group per action (`Refine::Never`), the count equal and the diagram the same, held to the set the engine learned when it split a group, counted as `symbolic_groups`; a give-up of the split side other than at a limit, where the reference finished, fails too. `RDRA_ISH_FORCE_SPLIT` splits every action from the start (`Refine::Always`), so the readers and the certificate of every cone read groups per binding and per way beside their twins. Each way's moves are also held to be among its binding's (`each_lifted_move`, in a debug or `shadow` build) |
//! | the engine's diagram collected between rounds of saturation: the nodes no kept set reaches dropped, the rest numbered anew (`Mdd::collect`, `lifecycle/symbolic/mdd.rs`) | the diagram before the call: each kept set's nodes match the old ones child for child, and the unique table finds every node, counted as `symbolic_collect` |
//! | a node of the engine's diagram found in an open table beside the nodes' own cells, and `union`'s results in a cache that forgets (`Mdd::mk`, `Mdd::union`, `lifecycle/symbolic/mdd.rs`) | `symbolic/mdd/reference.rs`: a map of every node and one of every union since the last `collect`, counted as `symbolic_nodes` |
//! | the moves of the projections a pass asked ahead that its closed set does not hold, told by states drawn from the set and one walk of its nodes for every group (`Live::drop_unreached`, `symbolic/learn/live.rs`) | `symbolic/learn/reference.rs`: the set projected onto each group's reads, counted as `symbolic_unreached` |
//! | the symbolic partition's class moves, each silent event's pairs of blocks read by one walk down the partition along the event's trie, the source and the successor side by side, without a map of its own (`SymPartition::moves`, `symbolic/partition/mod.rs`) | `symbolic/partition/reference.rs`: the preimage of the whole partition under the event's trie paired with the partition, on a copy of the store per thread, counted as `symbolic_class_moves`; a test build holds every call too |
//! | each cell of a diagram's order moved to where the supports span the fewest levels, the sum at every place read off the supports' ends (`sift`, `symbolic/order.rs`) | `symbolic/order/reference.rs`: the cell swapped through the whole order, up to 1,024 cells, counted as `symbolic_sift` |
//! | the relations of a set's moves merged into one per top level, for the rings of a path to a violation and for the steps and closures of the fair-cycle search (`Moves::merged`, `symbolic/deadlock.rs`) | `symbolic/deadlock/reference.rs`: the same set made through each relation on its own, counted as `symbolic_merged` |
//! | an `eventually` or `leads_to` decided on the engine's set (`LiveSet::lasso`, `symbolic/liveness.rs`, docs/design/symbolic-engine.md#liveness-on-sets) | `ComponentRun::decide_liveness` on the explicit graph, whenever that graph is complete: the property fails on both or on neither, and the set's lasso replays and is fair, counted as `symbolic_liveness`; not on a reduced cone under `WF_vars(Next)`, which the set does not decide. A give-up of the engine at a limit compares nothing |
//! | the choices of a column only literal atoms read, cut to one value per class (`TransitionSystem::value_classes`, `lifecycle/classes.rs`, rule Q1), on a cone before its reduction | the cone itself, plain and up to 200,000 states: both explicit runs violate the same checks, have the same state-model findings by name and the same verdict on each property (an `eventually` or `leads_to` only where the cut keeps every step), and the cut cone holds at most the cone's states, counted as `value_classes` |
//! | an `eventually` or `leads_to` with several bindings, each searched on a thread of its own (`search_beside`, `explore/liveness.rs`) | the bindings searched in turn (`search_in_turn`): the start, its binding's witness and any fault are the same, counted as `live_bindings` |
//! | a liveness binding searched over the adjacency its property's bindings share, the moves that leave `N` skipped (`avoid`, `explore/liveness.rs`) | `explore/liveness/reference.rs`: the search over the moves inside `N`, listed for the binding alone, counted as `shared_adjacency` |
//! | the class a T step's change of the inputs moves a class to, the rises looked up in a table by class and the stages not listed (`Reduction::recanon`, `Rises`, `reduce/rises.rs`) | `reduce/reference.rs`: the stages one by one, each rise found by a scan of the class's, counted as `recanon` |
//! | the class part of an event's relation, the rows of the key side by side and each row's class read once (`Split::parts`, `symbolic/learn/split.rs`) | each pair of a row and written values on its own (`Split::part`), counted as `class_parts` |
//! | the input bits of a reduction read from a table by the cells their folds read (`Reduction::push_bits`, `reduce/bits.rs`) | the same bits by `Fold::holds`, on every read, counted as `bit_table` |
//! | a guard scan's states that agree with an earlier one on what the action reads passed over (`scan_guards`, `explore/scan.rs`) | each such state scanned as before: it adds nothing to what has held, counted as `guard_scan` |
//! | the test of a deadlock's way out at a wider bound answered from an earlier state that agrees on the cells it reads (`BoundTest::blocks_kept`, `explore/scan.rs`) | the test run on the state itself, on every such answer, counted as `bound_test` |
//! | the stuck states of the engine's set that a wider bound frees, tested on the rows of the cells each bound's test reads, on a large set a binding at a time (`boundary_set`, `symbolic/deadlock.rs`) | `symbolic/deadlock/reference.rs`: every bound tested at once on each row of all a way out reads, up to 16,384 rows, held to both ways, counted as `symbolic_bounds` |
//! | the miner's states that agree with an earlier one on an entity's rows, or on a key and its two entities' rows, passed over (`record`, `prove/mine.rs`) | each such state read as before: it adds no pattern, counted as `mined_rows` |
//! | the kept set's formulas read once per distinct value of what they read (`kept_faults`, `prove/explored.rs`) | `prove/explored/reference.rs`: each formula read on every state, the faults and the counts equal, counted as `kept_faults` |
//! | every step of an action changes only the vars `action_writes` names, which the cones read as `Wr(a)` (claims A1 and B6 of docs/theory/claims.md) | the bytes the step changed, against `Plan::writes`; not a fast path but the over-approximation Lemma 2 of docs/theory/cones.md rests on, also checked by a debug build |
//!
//! A `shadow` build also runs the checks `shadow_assert!` makes, as a debug build does: each
//! reader of a run's check results reads only checks the run evaluated (#251), and a steady
//! action's step leaves the inputs of a reduced cone as they were (`moves_of_into`).
//!
//! A twin lets a call pass unchecked in two cases (`Skip`): the input is past the twin's own
//! cap (a group of more than 6^4 elements, a plain run past `SHADOW_CAP` states), counted as
//! `skipped`; or the fast path's run, or the twin's under the same limits, stopped, which
//! leaves nothing to compare, counted as `stopped`. When the process exits it prints how many
//! calls each twin compared, skipped and stopped on, with `RDRA_ISH_SHADOW_STATS` set or
//! whenever a call passed unchecked, so a run that compared nothing, or let a call through,
//! shows as such. The corpus harness fails a case on any `skipped` call, since every corpus
//! case is within every cap, and the CI's shadow job fails on a skip its runs do not expect.

use std::sync::atomic::{AtomicU64, Ordering};

/// A reference twin, for the counts.
#[derive(Clone, Copy)]
// A test build skips no partition and recomputes no cache hit.
#[cfg_attr(test, allow(dead_code))]
pub(crate) enum Twin {
    EachEnabled,
    EnableMask,
    Seen,
    Source,
    UnchangedRow,
    Partition,
    Labels,
    RepIndex,
    CacheHit,
    ClassMoves,
    FoldHolds,
    SharedRun,
    Unlearned,
    FirstRounds,
    Edges,
    StepEnds,
    Packed,
    SameAs,
    DenseBinding,
    BitTable,
    Hit,
    SeenGrowth,
    Recent,
    SideBySideAdjacency,
    LeaveColumns,
    FirstStuck,
    LeaveSweeping,
    ClosureMoves,
    BackwardAdjacency,
    Writes,
    SharedCone,
    MetEarly,
    DecidedCone,
    KeptSafety,
    ReductionRuns,
    Recycled,
    Fork,
    ReadChoices,
    RuleSkip,
    StepCache,
    MinedSeen,
    /// The checks of the Houdini rounds left out (`prove/consecution.rs`).
    Consecution,
    /// A proof taken a part of the system at a time (`prove/parts.rs`).
    ProofParts,
    /// The walk of S under a lifted trace (`reduce/walk.rs`).
    LiftWalk,
    /// The bindings of a liveness property searched side by side (`explore/liveness.rs`).
    LiveBindings,
    /// One adjacency for every binding of a liveness property (`explore/liveness.rs`).
    SharedAdjacency,
    Recanon,
    ClassParts,
    SymbolicSet,
    SymbolicReaders,
    SymbolicCertificate,
    SymbolicReducedReaders,
    /// The findings the engine traced (`symbolic/witness.rs`).
    SymbolicTraces,
    /// A violated `can_reach` the engine traced (`symbolic/reach.rs`).
    SymbolicReach,
    /// A property the engine decided (`symbolic/property.rs`).
    SymbolicProperty,
    SymbolicPartition,
    SymbolicGroups,
    SymbolicCollect,
    /// One number a node of the engine's diagram, and one result a pair of `union`.
    SymbolicNodes,
    /// The moves of projections asked ahead that the closed set does not hold, dropped.
    SymbolicUnreached,
    SymbolicClassMoves,
    SymbolicInvariants,
    SymbolicVacuity,
    SymbolicLoopMarks,
    SymbolicLiveness,
    SymbolicWhole,
    SymbolicRecanonSplit,
    SymbolicLive,
    SymbolicStuck,
    SymbolicMerged,
    SymbolicSift,
    SymbolicAsked,
    /// The first learned relation whose image leaves the engine's set, walked from the level the
    /// relation starts at.
    SymbolicImages,
    SymbolicBlocked,
    ValueClasses,
    CapGrowth,
    Stable,
    DraftMoves,
    /// A guard or a rule read compiled (`explore/compiled.rs`).
    CompiledPred,
    /// A state a guard scan passed over (`explore/scan.rs`).
    GuardScan,
    /// A bound's test answered from an earlier state (`explore/scan.rs`).
    BoundTest,
    /// The stuck states a wider bound frees, on the engine's set (`symbolic/deadlock.rs`).
    SymbolicBounds,
    /// A state the miner passed over (`prove/mine.rs`).
    MinedRows,
    /// The kept set read on the miner's states (`prove/explored.rs`).
    KeptFaults,
}

const TWINS: [(Twin, &str); 84] = [
    (Twin::EachEnabled, "each_enabled"),
    (Twin::EnableMask, "enable_mask"),
    (Twin::Seen, "seen"),
    (Twin::Source, "source"),
    (Twin::UnchangedRow, "unchanged_row"),
    (Twin::Partition, "quotient_blocks"),
    (Twin::Labels, "initial_labels"),
    (Twin::RepIndex, "rep_index"),
    (Twin::CacheHit, "cache_hit"),
    (Twin::ClassMoves, "class_moves"),
    (Twin::FoldHolds, "fold_holds"),
    (Twin::SharedRun, "shared_run"),
    (Twin::Unlearned, "unlearned"),
    (Twin::FirstRounds, "first_rounds"),
    (Twin::Edges, "edges"),
    (Twin::StepEnds, "step_ends"),
    (Twin::Packed, "packed"),
    (Twin::SameAs, "same_as"),
    (Twin::DenseBinding, "dense_binding"),
    (Twin::BitTable, "bit_table"),
    (Twin::Hit, "hit"),
    (Twin::SeenGrowth, "seen_growth"),
    (Twin::Recent, "recent"),
    (Twin::SideBySideAdjacency, "side_by_side_adjacency"),
    (Twin::LeaveColumns, "leave_columns"),
    (Twin::FirstStuck, "first_stuck"),
    (Twin::LeaveSweeping, "leave_sweeping"),
    (Twin::ClosureMoves, "closure_moves"),
    (Twin::BackwardAdjacency, "backward_adjacency"),
    (Twin::Writes, "writes"),
    (Twin::SharedCone, "shared_cone"),
    (Twin::MetEarly, "met_early"),
    (Twin::DecidedCone, "decided_cone"),
    (Twin::KeptSafety, "kept_safety"),
    (Twin::ReductionRuns, "reduction_runs"),
    (Twin::Recycled, "recycled"),
    (Twin::Fork, "fork"),
    (Twin::ReadChoices, "read_choices"),
    (Twin::RuleSkip, "rule_skip"),
    (Twin::StepCache, "step_cache"),
    (Twin::MinedSeen, "mined_seen"),
    (Twin::Consecution, "consecution"),
    (Twin::ProofParts, "proof_parts"),
    (Twin::LiftWalk, "lift_walk"),
    (Twin::LiveBindings, "live_bindings"),
    (Twin::SharedAdjacency, "shared_adjacency"),
    (Twin::Recanon, "recanon"),
    (Twin::ClassParts, "class_parts"),
    (Twin::SymbolicSet, "symbolic_set"),
    (Twin::SymbolicReaders, "symbolic_readers"),
    (Twin::SymbolicCertificate, "symbolic_certificate"),
    (Twin::SymbolicReducedReaders, "symbolic_reduced_readers"),
    (Twin::SymbolicTraces, "symbolic_traces"),
    (Twin::SymbolicReach, "symbolic_reach"),
    (Twin::SymbolicProperty, "symbolic_property"),
    (Twin::SymbolicPartition, "symbolic_partition"),
    (Twin::SymbolicGroups, "symbolic_groups"),
    (Twin::SymbolicCollect, "symbolic_collect"),
    (Twin::SymbolicNodes, "symbolic_nodes"),
    (Twin::SymbolicUnreached, "symbolic_unreached"),
    (Twin::SymbolicClassMoves, "symbolic_class_moves"),
    (Twin::SymbolicInvariants, "symbolic_invariants"),
    (Twin::SymbolicVacuity, "symbolic_vacuity"),
    (Twin::SymbolicLoopMarks, "symbolic_loop_marks"),
    (Twin::SymbolicLiveness, "symbolic_liveness"),
    (Twin::SymbolicWhole, "symbolic_whole"),
    (Twin::SymbolicRecanonSplit, "symbolic_recanon_split"),
    (Twin::SymbolicLive, "symbolic_live"),
    (Twin::SymbolicStuck, "symbolic_stuck"),
    (Twin::SymbolicMerged, "symbolic_merged"),
    (Twin::SymbolicSift, "symbolic_sift"),
    (Twin::SymbolicAsked, "symbolic_asked"),
    (Twin::SymbolicImages, "symbolic_images"),
    (Twin::SymbolicBlocked, "symbolic_blocked"),
    (Twin::ValueClasses, "value_classes"),
    (Twin::CapGrowth, "cap_growth"),
    (Twin::Stable, "stable"),
    (Twin::DraftMoves, "draft_moves"),
    (Twin::CompiledPred, "compiled_pred"),
    (Twin::GuardScan, "guard_scan"),
    (Twin::BoundTest, "bound_test"),
    (Twin::SymbolicBounds, "symbolic_bounds"),
    (Twin::MinedRows, "mined_rows"),
    (Twin::KeptFaults, "kept_faults"),
];

static COMPARED: [AtomicU64; TWINS.len()] = [const { AtomicU64::new(0) }; TWINS.len()];
static SKIPPED: [AtomicU64; TWINS.len()] = [const { AtomicU64::new(0) }; TWINS.len()];
static STOPPED: [AtomicU64; TWINS.len()] = [const { AtomicU64::new(0) }; TWINS.len()];

/// Why a twin let a call pass unchecked.
#[derive(Clone, Copy)]
#[cfg_attr(test, allow(dead_code))]
pub(crate) enum Skip {
    /// The input is past the twin's own cap: a group of more than 6^4 elements, a plain run
    /// or a quotient past `SHADOW_CAP` states. The fast path's result stands unchecked.
    OverCap,
    /// The fast path's run, or the twin's run under the same caps and memory pool, stopped at
    /// a limit the run sets, so there is no complete result to compare.
    Stopped,
}

/// Notes that `twin` compared one call.
pub(crate) fn compared(twin: Twin) {
    COMPARED[twin as usize].fetch_add(1, Ordering::Relaxed);
}

/// Notes that `twin` let one call pass unchecked, and why.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn skipped(twin: Twin, why: Skip) {
    let counts = match why {
        Skip::OverCap => &SKIPPED,
        Skip::Stopped => &STOPPED,
    };
    counts[twin as usize].fetch_add(1, Ordering::Relaxed);
}

/// Prints the counts to stderr, as `name=compared/skipped/stopped` per twin (`skipped` over
/// the twin's cap, `stopped` at a limit of the run), when a twin let a call pass unchecked,
/// and when `RDRA_ISH_SHADOW_STATS` is set and a twin saw a call; a command that explores
/// nothing, such as `files`, prints nothing. So a skip is never silent: the corpus harness
/// fails a case on a call skipped over a cap, and the CI's shadow job on a skip its runs do
/// not expect.
pub fn report() {
    let seen = |counts: &[AtomicU64]| counts.iter().any(|c| c.load(Ordering::Relaxed) > 0);
    let asked = std::env::var_os("RDRA_ISH_SHADOW_STATS").is_some();
    let unchecked = seen(&SKIPPED) || seen(&STOPPED);
    if !unchecked && !(asked && seen(&COMPARED)) {
        return;
    }
    let counts: Vec<String> = TWINS
        .iter()
        .map(|(twin, name)| {
            let at = *twin as usize;
            format!(
                "{name}={}/{}/{}",
                COMPARED[at].load(Ordering::Relaxed),
                SKIPPED[at].load(Ordering::Relaxed),
                STOPPED[at].load(Ordering::Relaxed)
            )
        })
        .collect();
    eprintln!("shadow: compared/skipped/stopped {}", counts.join(" "));
}
