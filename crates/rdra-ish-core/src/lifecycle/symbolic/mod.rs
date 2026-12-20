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
mod learn;
mod lift;
mod mdd;
mod meter;
mod order;
pub(crate) mod partition;
mod read;
#[cfg(feature = "shadow")]
mod reference;
mod saturate;
#[cfg(test)]
mod tests;
mod witness;

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::explore::ComponentRun;

use certify::{certify, Failed};
use learn::{reach, Reached};

pub(crate) use decide::decide;
pub(crate) use learn::GaveUp;
pub(crate) use meter::last_held;

/// The most projections the engine asks of the move generator on one system before it gives
/// up on it: each is two calls of `each_raw_move` on one action. On the samples (#256) the
/// cones where the engine gains took 7.5 k to 17 k projections on 1 to 5 M states (and
/// microblog-oidc's reduced cone of 59,949 states, a tie, 44 k), and those where it loses,
/// insurance-claim-ops' reduced cones, 570 k to 605 k. A count of calls does not depend on the
/// machine; a count of nodes does not tell the two kinds of cone apart. The cost guard
/// (`learn::over_cost`) stops most losing cones well before the budget.
pub(crate) const CALL_BUDGET: usize = 50_000;

/// The states of a set per projection the engine may ask past `CALL_BUDGET` (`Budget::calls_at`).
/// A cone where explicit BFS is faster stops at its cost guard long before: with this many
/// states a projection's 2 µs are 1/2,500 of the 5 ms explicit BFS spends on them. What it
/// lets through are cones explicit BFS would take hours on, or could not end: oidc-auth's
/// `Cone_Forbidden_Interaction_1` at two instances asks 53,014 projections with 428,605,209
/// states in its set, so it passes at up to 8,085 states a projection.
pub(crate) const STATES_PER_CALL: u128 = 5_000;

/// The most projections the engine asks of a cone, however many states its set holds: it
/// bounds the time and the memory of the projections asked and the moves learned.
pub(crate) const MOST_CALLS: usize = 10_000_000;

/// The states explicit BFS runs a cone the engine's cost guard stopped (`learn::over_cost`) up
/// to before the engine runs it again without the guard (`targets.rs::ConePlan::run`). The
/// guard stops the engine within milliseconds on a cone it would lose, but also on some cones
/// explicit BFS cannot finish within the memory limit, such as clinic-ops' `Appointment` cone of
/// 3,942,323,040 states at three instances. Past this many states explicit BFS has spent
/// seconds, and the engine's run without the guard costs less than the rest of the explicit run
/// would. The largest cone the guard stops at the samples' `// expect` flags has 4,580,087
/// states (insurance-claim-ops), so every such cone ends within the cap and prints what it
/// printed before.
const COST_CAP: usize = 8_000_000;

/// `COST_CAP`, or the count `RDRA_ISH_SYMBOLIC_COST_CAP` names: a test sends a small cone past
/// it.
pub(crate) fn cost_cap() -> usize {
    static AT: OnceLock<usize> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_COST_CAP")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(COST_CAP)
    })
}

/// The most states of a cone the engine could decide that it still leaves to explicit BFS:
/// a run a later pass reads (`decide::Fallback::Shared`), and a finding no trace shows
/// (`decide::Fallback::Found`). The engine's cost guard also applies only up to this count
/// (`learn::Budget::guards`). Past it explicit BFS takes over ten minutes on a 4-core, 16 GB
/// machine, the size of GitHub's `ubuntu-latest` runner: there `verify --no-prove` with the
/// engine off took 70 s on a toggle panel of 16,781,313 states and 154 s on its first
/// 40,000,000 states at 150 B each, about 4 µs a state, so this count takes about 400 s and
/// 15 GB; food-permit-ops' reduced `PermitApplication` cone of 166,571,283 states at three
/// instances took 460 s at `RDRA_JOBS=1` and 16.5 GB. It used to be `MOST_STATES`, the most
/// one explicit run numbers, where a run of a few billion states took hours.
const BFS_CAP: usize = 100_000_000;

/// `BFS_CAP`, or the count `RDRA_ISH_SYMBOLIC_BFS_CAP` names: a test sends a small cone past
/// it. At most `MOST_STATES`, past which no explicit run ends.
pub(crate) fn bfs_cap() -> usize {
    static AT: OnceLock<usize> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_BFS_CAP")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(BFS_CAP)
            .min(super::explore::MOST_STATES)
    })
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
/// It runs on a run that completed; a cone explicit BFS stopped on it leaves alone. Only the
/// stats line and the `shadow` twin read what it finds, so without either it does not run.
pub(crate) fn beside(run: &ComponentRun, explicit: Duration) {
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
    let reached = reach(ts, learn::Budget::run(usize::MAX), None);
    let took = started.elapsed();
    if stats() {
        let what = match &reached {
            Ok(r) => format!(
                "finished count={} calls={} recanon_calls={} class_calls={} rounds={} nodes={} peak_nodes={} relwork={} refined={} lifted={} {}",
                r.count, r.calls, r.recanon_calls, r.class_calls, r.rounds, r.nodes, r.peak, r.relwork, r.refined, r.lifted,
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
/// it gave up. The value-classes retry reads it (`classes.rs`): the count of the cone before
/// the rewrite, and whether the rewritten cone fits where the cone's run stopped. Its
/// structures are held to `memory`, the run's pool, as a decided cone's are.
pub(crate) fn count(
    ts: &crate::lifecycle::TransitionSystem,
    memory: Option<&'static crate::memory::MemoryPool>,
) -> Result<u128, GaveUp> {
    reach(ts, learn::Budget::run(usize::MAX), memory).map(|r| r.count)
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
        Err(GaveUp::Budget | GaveUp::Cost | GaveUp::Nodes | GaveUp::Count | GaveUp::Memory) => {
            return
        }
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

/// Why `s_partition` has no partition.
pub(crate) enum NoPartition {
    /// The engine or the refinement stopped at a limit, the call budget, its nodes or the
    /// refinement's `NODE_CAP`, within `MOST_STATES` states.
    Limit,
    /// The set holds at most the states asked for, this many: explicit BFS reads S.
    Small(u128),
    /// The set holds more states than the run's state cap, this many: an explicit run of S
    /// would stop at the cap.
    OverCap(u128),
    /// The partition has more blocks than asked for.
    TooLarge,
    /// The engine's structures passed what the run's memory pool let them hold. A refusal
    /// within the pool's room is a crowded one: the cone runs again alone.
    Memory,
    /// The engine or the refinement stopped at a limit on a set of more than `MOST_STATES`
    /// states, at least this many: an explicit run of S would stop at that limit.
    PastBfs(u128),
    /// The engine, or the refinement, passed the cost guard of `s_partition_within`: on this S
    /// explicit BFS is the cheaper route.
    Cost,
    /// The engine gave up for a reason that, on a system explicit BFS completed, is a bug: the
    /// `shadow` twin panics on it, the route runs S explicitly.
    #[cfg_attr(any(test, not(feature = "shadow")), allow(dead_code))]
    Bug(String),
}

impl NoPartition {
    /// The name the stats line prints.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            NoPartition::Limit => "limit",
            NoPartition::Small(_) => "small",
            NoPartition::OverCap(_) => "over_cap",
            NoPartition::TooLarge => "too_large",
            NoPartition::Memory => "memory",
            NoPartition::PastBfs(_) => "past_bfs",
            NoPartition::Cost => "cost",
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
            partition::Stop::Memory => NoPartition::Memory,
            partition::Stop::Blocks => NoPartition::TooLarge,
            partition::Stop::Cost => NoPartition::Cost,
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
    let caps = (above, most_states, most_blocks);
    s_partition_within(ts, cells, is_rise, caps, memory, false)
}

/// `s_partition`, under the cost guard when `guard` holds: the engine's (`learn::Budget::cost`),
/// which stops `reach` once its projections and relations cost more than explicit BFS of the
/// states it has counted would, and, on an S of at most `S_GUARDED_STATES` states, the
/// refinement's, which stops once its map stores have made one node per `S_STATES_PER_NODE`
/// states and `S_NODE_SLACK` more (`refine_within`). Either stop is `NoPartition::Cost`.
/// `caps` are `above`, `most_states` and `most_blocks`.
pub(crate) fn s_partition_within(
    ts: &crate::lifecycle::TransitionSystem,
    cells: &[usize],
    is_rise: &[bool],
    (above, most_states, most_blocks): (u128, u128, usize),
    memory: Option<&'static crate::memory::MemoryPool>,
    guard: bool,
) -> Result<partition::SymPartition, NoPartition> {
    use learn::{GaveUp, Order};
    let most = super::explore::MOST_STATES as u128;
    let mut seen = 0;
    let budget = learn::Budget {
        calls: S_CALL_BUDGET,
        grows_to: 0,
        cost: guard,
        split: false,
    };
    let r = learn::reach_seen(ts, budget, memory, &mut seen).map_err(|why| match why {
        GaveUp::Memory => NoPartition::Memory,
        GaveUp::Count => NoPartition::PastBfs(u128::MAX),
        GaveUp::Budget | GaveUp::Cost | GaveUp::Nodes if seen > most => NoPartition::PastBfs(seen),
        GaveUp::Cost => NoPartition::Cost,
        GaveUp::Budget | GaveUp::Nodes => NoPartition::Limit,
        GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class => {
            NoPartition::Bug(format!("{why:?}"))
        }
    })?;
    if r.count <= above {
        return Err(NoPartition::Small(r.count));
    }
    if r.count > most_states {
        return Err(NoPartition::OverCap(r.count));
    }
    let count = r.count;
    let order = r.order;
    let most_made = match guard && count <= S_GUARDED_STATES {
        true => usize::try_from(count / S_STATES_PER_NODE).unwrap_or(usize::MAX) + S_NODE_SLACK,
        false => usize::MAX,
    };
    let got = match partition::refine_within(r, cells, is_rise, most_blocks, most_made) {
        // A refinement past its node cap or its pool in the bindings' order runs again in the
        // actions' (`learn::Order`).
        Err(partition::Stop::Nodes | partition::Stop::Memory) if order == Order::Bindings => {
            let refine = learn::refinement();
            let again = learn::reach_in(ts, budget, refine, Order::Actions, memory, &mut seen);
            match again {
                Ok(r) => partition::refine_within(r, cells, is_rise, most_blocks, most_made),
                Err(GaveUp::Memory) => Err(partition::Stop::Memory),
                Err(_) => Err(partition::Stop::Nodes),
            }
        }
        got => got,
    };
    got.map_err(|stop| NoPartition::of(stop, count))
}

/// The fewest states of S, counted by the engine, past which `Classes::of` reads the partition
/// off the engine's set instead of an explicit run, under the cost guard
/// (`s_partition_within`). Explicit BFS of S runs to this many states first, and an S within
/// it stays explicit: below it the engine's fixed cost, a few to 30 ms an S on the samples,
/// is about what explicit BFS of the whole S costs (docs/design/symbolic-engine.md, "Which
/// route an S takes").
const S_SYMBOLIC_STATES: u128 = 50_000;

/// The most states of an S the cost guard holds. An S the guard stops runs explicitly up to
/// this many states, and past them takes the symbolic route unguarded (`Classes::of`).
const S_GUARDED_STATES: u128 = 4_000_000;

/// `S_GUARDED_STATES`, or at least the threshold `s_symbolic_states()` reads.
pub(crate) fn s_guarded_states() -> u128 {
    S_GUARDED_STATES.max(s_symbolic_states())
}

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

/// The engine's call budget on an S system: food-permit-ops' largest S at three instances took
/// 269,497 projections.
const S_CALL_BUDGET: usize = 5_000_000;
