//! The symbolic set engine of docs/design/symbolic-engine.md, stages 1.1 to 1.4: the reachable
//! set and count of a cone, plain or reduced, as an MDD, computed by saturation with relations
//! learned on the fly from the move generator (`learn.rs`), the certificate that the set holds
//! every reachable state (`certify.rs`), and the readers that decide a cone's checks from that
//! set (`decide.rs`, `read.rs`, `deadlock.rs`). A reduced cone's set is that of its reduced
//! run, learned through the reduced move function.
//!
//! The engine runs unless `RDRA_ISH_SYMBOLIC=0` turns it off (`enabled`). A cone, plain or
//! reduced, that the engine finishes within its budget and cost guard (`learn::Budget`), whose
//! checks the readers all read, whose set passes its certificate, with no finding, is decided
//! from the set and runs no BFS (`decide`); every other cone runs explicitly. Under
//! `RDRA_ISH_SYMBOLIC_STATS` or in a `shadow` build the engine also runs beside a cone it did
//! not try (`beside`). A `shadow` build holds the set, the count and each reader's verdict to
//! the explicit run's; the twin is explicit BFS itself. Under `RDRA_ISH_SYMBOLIC_STATS` each
//! cone prints one line to stderr: whether the engine decided it or why not, and its time.

mod certify;
mod deadlock;
mod decide;
mod fit;
mod learn;
pub(crate) use learn::every_binding;
mod lift;
mod liveness;
mod mdd;
mod meter;
mod order;
pub(crate) mod partition;
mod property;
mod reach;
mod read;
#[cfg(feature = "shadow")]
mod reference;
mod saturate;
#[cfg(test)]
mod tests;
mod witness;

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::explore::{Caps, ComponentRun};
use super::work::WorkBudget;

use certify::{certify, Failed};
use learn::{reach, Reached};

pub(crate) use decide::{check_targets, decide, decide_at_memory_limit, Decided, How, Left};
pub(crate) use fit::{bfs_states, Room};
pub(crate) use learn::GaveUp;
#[cfg(feature = "shadow")]
pub(crate) use liveness::twin as liveness_twin;
pub(crate) use liveness::{LiveSet, NoSet, Stops};
pub(crate) use meter::last_held;
pub(crate) use property::{decide_property, PropertyRead};

/// The engine's work budget on a cone, in the cost guard's units
/// (`learn::over_cost`) and a node term: two per projection asked of the move generator, one
/// per 40 cells of relations built, and two per node the set's diagram makes (`learn::work`).
/// It bounds the time of a run the engine cannot finish, as `--memory` bounds what its
/// structures hold; it counts, so it stops a run at the same point on every machine. Which
/// cones the engine loses on, the cost guard tells, from what explicit BFS would spend on the
/// set so far. It is about what the default `--memory` of `verify` holds: of the large cones
/// measured (docs/design/symbolic-engine.md, "The work budget"), those that needed more than
/// 268 M units met 20 GiB first or soon after. No set of the samples at their `// expect`
/// flags takes more than 0.3 M.
const WORK: u128 = 500_000_000;

/// The engine's work budget on an S: less than a cone's, as a stop there leaves the cone to
/// run unreduced, where the engine may still decide it, and not undecided. No S measured that
/// took more gave a reduction.
const S_WORK: u128 = 100_000_000;

/// The work budget of a cone's run under `caps`: the one `verify --work` or `rdra.toml` sets
/// (`Caps::work`), else `RDRA_ISH_SYMBOLIC_WORK`'s, else `WORK`.
pub(crate) fn work_of(caps: Caps) -> u128 {
    set_work(caps).unwrap_or(WORK)
}

/// The work budget of an S under `caps`: the one set, as a cone's, else `S_WORK`.
pub(crate) fn s_work_of(caps: Caps) -> u128 {
    set_work(caps).unwrap_or(S_WORK)
}

/// The work past which reducing a cone costs too much to go on before the engine was tried on the
/// cone unreduced: the units the engine may spend on an S, and the states explicit BFS may
/// explore of it, each about a quarter of a second's (`TransitionSystem::cone_within`). Where a
/// reduction passes it, the engine most often decides the unreduced cone in less.
const COSTLY: u64 = 250_000;

/// The work the engine may spend on a cone unreduced whose reduction passed `COSTLY`.
const WHOLE: u64 = 20_000_000;

/// `COSTLY`, or the work budget of an S under `caps` when it is less.
pub(crate) fn costly(caps: Caps) -> WorkBudget {
    WorkBudget::of_at_most(s_work_of(caps), COSTLY)
}

/// `WHOLE`, or the work budget of a cone under `caps` when it is less.
pub(crate) fn whole(caps: Caps) -> WorkBudget {
    WorkBudget::of_at_most(work_of(caps), WHOLE)
}

/// The states of an unreduced cone the cost guard stopped that explicit BFS runs before the
/// engine tries the cone without the guard: about a quarter of a second's.
const TRY_AFTER: usize = 300_000;

/// The work the engine may spend on that try. A unit took 0.2 to 0.4 us on the unreduced cones
/// measured (2027-01-01), so a try that decides nothing costs a few seconds at the most, and
/// the cone then runs explicitly as before.
const TRY_WORK: u64 = 8_000_000;

/// `TRY_AFTER`, or the count `RDRA_ISH_SYMBOLIC_TRY_AFTER` names: a test sends a small run past
/// it.
pub(crate) fn try_after() -> usize {
    static AT: OnceLock<usize> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_TRY_AFTER")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(TRY_AFTER)
    })
}

/// `TRY_WORK`, or the work budget of a cone under `caps` when it is less.
pub(crate) fn tried(caps: Caps) -> WorkBudget {
    WorkBudget::of_at_most(work_of(caps), TRY_WORK)
}

/// The work budget `caps` set, or the units `RDRA_ISH_SYMBOLIC_WORK` names: a test stops a
/// run at a small budget.
fn set_work(caps: Caps) -> Option<u128> {
    static AT: OnceLock<Option<u128>> = OnceLock::new();
    let named = || {
        *AT.get_or_init(|| {
            std::env::var("RDRA_ISH_SYMBOLIC_WORK")
                .ok()
                .and_then(|v| v.trim().parse().ok())
        })
    };
    caps.work.map(WorkBudget::units).or_else(named)
}

/// Whether the engine runs: on unless `RDRA_ISH_SYMBOLIC` is `0`, which leaves every cone to
/// explicit BFS, for comparing the two and for debugging.
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC").is_none_or(|v| v != "0"))
}

pub(crate) fn stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC_STATS").is_some())
}

/// The engine run beside `run`, a cone's explicit run that took `explicit`, plain or reduced.
/// `caps` give the work budget. It runs on a run that completed; a cone explicit BFS stopped on it leaves alone. Only the
/// stats line and the `shadow` twin read what it finds, so without either it does not run.
pub(crate) fn beside(run: &ComponentRun, caps: Caps, explicit: Duration) {
    if !stats() && !cfg!(feature = "shadow") {
        return;
    }
    let ts = &run.system;
    let reduced = ts.reduction().is_some();
    if !run.complete {
        if stats() {
            eprintln!(
                "symbolic: skip=stopped reduced={reduced} states={} explicit_ms={:.2}",
                run.states.len(),
                explicit.as_secs_f64() * 1e3
            );
        }
        return;
    }
    let started = Instant::now();
    let reached = reach(
        ts,
        learn::Budget::run(work_of(caps), u128::MAX, bfs_states()),
        None,
    );
    let took = started.elapsed();
    if stats() {
        let what = match &reached {
            Ok(r) => format!(
                "finished count={} calls={} recanon_calls={} class_calls={} rounds={} nodes={} peak_nodes={} relwork={} work={} refined={} lifted={} {}",
                r.count, r.calls, r.recanon_calls, r.class_calls, r.rounds, r.nodes, r.peak, r.relwork, r.work, r.refined, r.lifted,
                r.meter().summary()
            ),
            Err(why) => format!("gave_up={why:?}{}", meter::last_held()),
        };
        eprintln!(
            "symbolic: {what} reduced={reduced} states={} engine_ms={:.2} explicit_ms={:.2}",
            run.states.len(),
            took.as_secs_f64() * 1e3,
            explicit.as_secs_f64() * 1e3
        );
    }
    #[cfg(feature = "shadow")]
    {
        if let Ok(r) = &reached {
            let _ = certified(ts, r);
        }
        twin(run, &reached);
    }
}

/// The certificate of `reached`, the set the engine finished for `ts` (`certify.rs`). A
/// failure is a bug of the engine, which a `shadow` build panics on; each check is counted for
/// `RDRA_ISH_SHADOW_STATS`.
fn certified(ts: &crate::lifecycle::TransitionSystem, reached: &Reached) -> Result<(), Failed> {
    let got = certify(ts, reached);
    // A certificate the pool refused memory checked a wrong diagram: no bug of the engine.
    #[cfg(feature = "shadow")]
    if !reached.meter().over() {
        if let Err(why) = got {
            panic!(
                "shadow: symbolic::certificate: the engine's set of the cone over {:?} fails its certificate: {why:?}",
                (ts.entities.iter()).map(|e| e.id.as_str()).collect::<Vec<_>>(),
            );
        }
        crate::shadow::compared(crate::shadow::Twin::SymbolicCertificate);
    }
    got
}

/// The engine's count of `ts`, plain or reduced, within a cone's budget and cost guard, or why
/// it gave up, with the most states it counted. The value-classes retry reads it (`classes.rs`): the count of the cone before
/// the rewrite, and whether the rewritten cone fits where the cone's run stopped. Its
/// structures are held to the pool of `caps`, as a decided cone's are.
pub(crate) fn count(
    ts: &crate::lifecycle::TransitionSystem,
    caps: Caps,
) -> Result<u128, (GaveUp, u128)> {
    // The retry runs the rewritten cone stopped once every check fails: no edge list.
    let most = Room::of(caps).most_states(ts, false);
    let budget = learn::Budget::run(work_of(caps), u128::MAX, most);
    let mut seen = 0;
    let got = learn::reach_seen(ts, budget, caps.memory, &mut seen);
    got.map(|r| r.count).map_err(|why| (why, seen))
}

/// The `shadow` twin of the engine: explicit BFS's run of the same system. The set holds every
/// state the run stored and as many states as it stored, so it is the run's set. The engine may
/// give up past a limit; any other reason to give up on a cone explicit BFS completed means
/// the moves it learned disagree with explicit BFS's.
#[cfg(feature = "shadow")]
fn twin(run: &ComponentRun, reached: &Result<learn::Reached, learn::GaveUp>) {
    use learn::GaveUp;
    let names = || {
        (run.system.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    let reached = match reached {
        Ok(reached) => reached,
        Err(
            GaveUp::Budget
            | GaveUp::States
            | GaveUp::Cost
            | GaveUp::Nodes
            | GaveUp::Ids
            | GaveUp::Count
            | GaveUp::Rows
            | GaveUp::Memory,
        ) => return,
        Err(why @ (GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class)) => panic!(
            "shadow: symbolic::reach: the engine gave up on the cone over {:?}, which explicit BFS completed with {} states: {why:?}",
            names(),
            run.states.len(),
        ),
    };
    set_twin(run, reached);
}

/// The `shadow` twin of a set the engine finished: its count is the run's, and it holds every
/// state the run stored.
#[cfg(feature = "shadow")]
fn set_twin(run: &ComponentRun, reached: &learn::Reached) {
    let names = || {
        (run.system.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    let n = run.states.len();
    assert!(
        reached.count == n as u128,
        "shadow: symbolic::reach: the engine counted {} states of the cone over {:?}, explicit BFS {n}",
        reached.count,
        names(),
    );
    let mut row = vec![0u8; run.states.width()];
    for i in 0..n {
        run.states.read_into(i, &mut row);
        assert!(
            reached.contains(&row),
            "shadow: symbolic::reach: the engine's set of the cone over {:?} lacks explicit BFS's state {i} {row:?}",
            names(),
        );
    }
    crate::shadow::compared(crate::shadow::Twin::SymbolicSet);
}

/// The work `holds_over` may do, in the units of the work budget: at most about half a second's.
/// The sets it is to tell passed explicit BFS's cap within a tenth of one.
const COUNTING: u128 = 300_000;

/// The states an explicit run holds before `holds_over` is asked whether it can end: about as
/// many as BFS explores in the time `COUNTING` units take. A run that ends before them never
/// pays for the count, and one that cannot end spends about as long on them as on the count.
#[allow(clippy::cast_possible_truncation)]
pub(crate) const COUNT_AFTER: usize = COUNTING as usize;

/// Whether the engine, without its cost guard, counts more than `states` states of `ts` within
/// `COUNTING` units of work.
pub(crate) fn holds_over(
    ts: &crate::lifecycle::TransitionSystem,
    caps: Caps,
    states: usize,
) -> bool {
    let budget = learn::Budget::run(COUNTING, states as u128, 0).unguarded();
    let mut seen = 0;
    let got = learn::reach_among(ts, budget, &[learn::Order::of(ts)], caps.memory, &mut seen);
    got.map_or(seen, |r| r.count) > states as u128
}

/// Why `s_partition` has no partition.
pub(crate) enum NoPartition {
    /// The engine or the refinement stopped at the most nodes a diagram or a map store can
    /// number, within `MOST_STATES` states.
    Limit,
    /// The engine or the refinement stopped at the work budget, on a set of at least this many states. Past
    /// `Room::most_states` no explicit run of S fits, so S has no classes at once; within them
    /// S runs explicitly. An S that ends without classes says the budget is why
    /// (`Classified::OverWork`).
    Work(u128),
    /// `Work` before the engine closed the set or compared it with anything its caller reads:
    /// every caller with this S, budget and room gets the same (`QuotientCache::unlearned`).
    Unlearned(u128),
    /// The set holds at most the states asked for, this many: explicit BFS reads S.
    Small(u128),
    /// The set holds more states than the run's state cap, this many: an explicit run of S
    /// would stop at the cap.
    OverCap(u128),
    /// The partition has more blocks than asked for.
    TooLarge,
    /// The engine's structures passed what the run's memory pool let them hold, on a set of
    /// at least this many states. A refusal within the pool's room is a crowded one: the cone
    /// runs again alone. One that is not, on a set of more than `MOST_STATES` states, routes
    /// as `PastBfs` (`Classes::symbolic`).
    Memory(u128),
    /// The engine or the refinement stopped at a limit on a set of more than `MOST_STATES`
    /// states, at least this many: an explicit run of S would stop at that limit.
    PastBfs(u128),
    /// The engine, or the refinement, passed the cost guard of `s_partition_within`: on this S
    /// explicit BFS is the cheaper route.
    Cost,
    /// The set the engine finished fails its certificate (`certify.rs`), a bug of the engine:
    /// the route runs S explicitly.
    #[cfg_attr(any(test, not(feature = "shadow")), allow(dead_code))]
    Uncertified(Failed),
    /// The engine gave up for a reason that, on a system explicit BFS completed, is a bug: the
    /// `shadow` twin panics on it, the route runs S explicitly.
    #[cfg_attr(any(test, not(feature = "shadow")), allow(dead_code))]
    Bug(String),
}

impl NoPartition {
    /// The name the stats line prints.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            NoPartition::Work(n) | NoPartition::Unlearned(n)
                if *n > super::explore::MOST_STATES as u128 =>
            {
                "past_bfs"
            }
            NoPartition::Limit | NoPartition::Work(_) | NoPartition::Unlearned(_) => "limit",
            NoPartition::Small(_) => "small",
            NoPartition::OverCap(_) => "over_cap",
            NoPartition::TooLarge => "too_large",
            NoPartition::Memory(_) => "memory",
            NoPartition::PastBfs(_) => "past_bfs",
            NoPartition::Cost => "cost",
            NoPartition::Uncertified(_) => "uncertified",
            NoPartition::Bug(_) => "bug",
        }
    }

    /// Why there is no partition when the refinement of a set of `count` states, or a reader
    /// of it (`SymPartition::stopped`), stopped for `stop`.
    pub(crate) fn of(stop: partition::Stop, count: u128) -> NoPartition {
        match stop {
            partition::Stop::Nodes if count > super::explore::MOST_STATES as u128 => {
                NoPartition::PastBfs(count)
            }
            partition::Stop::Nodes => NoPartition::Limit,
            partition::Stop::Memory => NoPartition::Memory(count),
            partition::Stop::Blocks => NoPartition::TooLarge,
            partition::Stop::Cost => NoPartition::Cost,
            partition::Stop::Work => NoPartition::Work(count),
        }
    }
}

/// The partition of S, an extended sub-lifecycle `ts`, read off the engine's set
/// (`partition.rs`): the blocks of the explicit partition keyed by the projection onto `cells`
/// (`obs` and the inputs), stable under the silent moves and the rises (`is_rise`), when the
/// set holds more than `above` states and at most `most_states`, and the partition at most
/// `most_blocks` blocks (docs/design/symbolic-engine.md, "Stage 3: the partition").
#[cfg(any(test, feature = "shadow"))]
pub(crate) fn s_partition(
    ts: &crate::lifecycle::TransitionSystem,
    cells: &[usize],
    is_rise: &[bool],
    above: u128,
    most_states: u128,
    most_blocks: usize,
    memory: Option<&'static crate::memory::MemoryPool>,
) -> Result<partition::SymPartition, NoPartition> {
    let limits = (above, most_states, most_blocks);
    let caps = Caps {
        memory,
        ..Caps::new(usize::MAX, usize::MAX)
    };
    s_partition_within(ts, cells, is_rise, limits, caps, false)
}

/// `s_partition`, under the cost guard when `guard` holds: the engine's (`learn::Budget::cost`),
/// which stops `reach` once its projections and relations cost more than explicit BFS of the
/// states it has counted would, and, on an S explicit BFS can finish (`fit::Room::fits`, with
/// the moves of `fit::moves`), the refinement's, which stops once its map stores have made one
/// node per `S_STATES_PER_NODE` states and `S_NODE_SLACK` more (`refine_within`). Either stop
/// is `NoPartition::Cost`. Past what explicit BFS can finish neither guard applies: an
/// explicit run of S would not end.
/// The limits are `above`, `most_states` and `most_blocks`; `caps` give the pool and the work
/// budget.
pub(crate) fn s_partition_within(
    ts: &crate::lifecycle::TransitionSystem,
    cells: &[usize],
    is_rise: &[bool],
    (above, most_states, most_blocks): (u128, u128, usize),
    caps: Caps,
    guard: bool,
) -> Result<partition::SymPartition, NoPartition> {
    use learn::{GaveUp, Order};
    let most = super::explore::MOST_STATES as u128;
    let mut seen = 0;
    // A run of S keeps its edge list: the quotient reads its graph.
    let (room, memory) = (Room::of(caps), caps.memory);
    let mut budget = learn::Budget {
        work: s_work_of(caps),
        states: u128::MAX,
        cost: guard,
        bfs_most: room.most_states(ts, true) as u128,
        split: false,
        live: true,
    };
    let read = std::cell::Cell::new(false);
    // Under a state cap the set's count comes first (`NoPartition::OverCap`).
    let rows = (most_states >= usize::MAX as u128).then_some(learn::Rows {
        cells,
        most: most_blocks,
        read: &read,
    });
    let mut orders = Order::all(ts);
    // Why the refinement of the set closed in the last order stopped, and the set's count.
    let mut stopped: Option<(partition::Stop, u128)> = None;
    loop {
        let r = match learn::reach_within(ts, budget, &orders, memory, &mut seen, rows) {
            Ok(r) => r,
            Err(why) => {
                return Err(match (why, stopped) {
                    (why, Some((_, count))) if why.at_work() => NoPartition::Work(count),
                    (_, Some((stop, count))) => NoPartition::of(stop, count),
                    // Each row on the key is a block of its own.
                    (GaveUp::Rows, _) => NoPartition::TooLarge,
                    (GaveUp::Memory, _) => NoPartition::Memory(seen),
                    (GaveUp::Count, _) => NoPartition::PastBfs(u128::MAX),
                    (GaveUp::Budget | GaveUp::Nodes, _) if !read.get() => {
                        NoPartition::Unlearned(seen)
                    }
                    (GaveUp::Budget | GaveUp::Nodes, _) => NoPartition::Work(seen),
                    (GaveUp::Cost | GaveUp::Ids | GaveUp::States, _) if seen > most => {
                        NoPartition::PastBfs(seen)
                    }
                    (GaveUp::Cost, _) => NoPartition::Cost,
                    (GaveUp::Ids | GaveUp::States, _) => NoPartition::Limit,
                    (why @ (GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class), _) => {
                        NoPartition::Bug(format!("{why:?}"))
                    }
                });
            }
        };
        let (count, order) = (r.count, r.order);
        if count <= above {
            return Err(NoPartition::Small(count));
        }
        if count > most_states {
            return Err(NoPartition::OverCap(count));
        }
        let fits = || fit::moves(ts, &r).is_some_and(|moves| room.fits(ts, count, moves, true));
        let guarded = match guard && fits() {
            true => usize::try_from(count / S_STATES_PER_NODE).unwrap_or(usize::MAX) + S_NODE_SLACK,
            false => usize::MAX,
        };
        budget.work = budget.work.saturating_sub(r.work);
        let worked = usize::try_from(budget.work / S_NODE_WORK).unwrap_or(usize::MAX);
        orders.retain(|&o| o != order);
        let refine = |r| partition::refine_within(r, cells, is_rise, most_blocks, guarded, worked);
        match certified_for_partition(ts, &r)?.and_then(|()| refine(r)) {
            // A certificate or a refinement past its pool, or a refinement past what its
            // store's numbers name, on the set closed in one order runs again on the set closed
            // in another (`learn::Order`).
            Err(stop @ (partition::Stop::Nodes | partition::Stop::Memory))
                if !orders.is_empty() =>
            {
                stopped = Some((stop, count));
            }
            got => return got.map_err(|stop| NoPartition::of(stop, count)),
        }
    }
}

/// The certificate of `reached`, the set of an S whose partition is to be read off it: whether
/// the pool refused the certificate memory, and `NoPartition::Uncertified` when the set fails.
fn certified_for_partition(
    ts: &crate::lifecycle::TransitionSystem,
    reached: &Reached,
) -> Result<Result<(), partition::Stop>, NoPartition> {
    let got = certified(ts, reached);
    // A certificate the pool refused memory checked a wrong diagram: its answer says nothing.
    if reached.meter().over() {
        return Ok(Err(partition::Stop::Memory));
    }
    got.map(Ok).map_err(NoPartition::Uncertified)
}

/// The work of one node the refinement's map stores make, in the units of the work budget
/// (`learn::work`): a node of the set's own diagram counts the same. On food-permit-ops and
/// clinic-ops at three instances a map node took 3 to 7 us, its leaves being sets of blocks.
const S_NODE_WORK: u128 = 2;

/// The fewest states of S, counted by the engine, past which `Classes::of` reads the partition
/// off the engine's set instead of an explicit run, under the cost guard
/// (`s_partition_within`). Explicit BFS of S runs to this many states first, and an S within
/// it stays explicit: below it the engine's fixed cost, a few to 30 ms an S on the samples,
/// is about what explicit BFS of the whole S costs (docs/design/symbolic-engine.md, "Which
/// route an S takes").
const S_SYMBOLIC_STATES: u128 = 50_000;

/// The refinement's cost guard: the map stores may make one node per `S_STATES_PER_NODE`
/// states, and `S_NODE_SLACK` more. On the samples the S the route won on made 0.2 to 0.6
/// nodes a state, the S it lost on 2 to 650.
const S_STATES_PER_NODE: u128 = 2;
const S_NODE_SLACK: usize = 50_000;

/// `S_SYMBOLIC_STATES`, or the count `RDRA_ISH_SYMBOLIC_PARTITION_ABOVE` names: a check of A1
/// forces the route onto the samples' S with `0`.
pub(crate) fn s_symbolic_states() -> u128 {
    static AT: OnceLock<u128> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_PARTITION_ABOVE")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(S_SYMBOLIC_STATES)
    })
}
