//! Stages 1.2 and 1.3 of docs/design/symbolic-engine.md: a cone, plain or reduced, decided
//! from the engine's set.
//!
//! `decide` decides a cone's run when the engine finishes its set within its budget and its
//! cost guard (`learn::over_cost`), every check the run needs
//! is one a reader reads (`read.rs`, `deadlock.rs`), and no reader finds a finding. The caller
//! then skips explicit BFS: the cone's run is `ComponentRun::from_set`, and each entity
//! target's findings are the readers'. In every other case (`Fallback`) the cone runs
//! explicitly and prints what it printed before.
//!
//! The engine decides a cone up to `--max-states` (`Caps::states`) states, past `MOST_STATES`
//! too, the most explicit BFS numbers: such a cone's count prints in full, where explicit BFS
//! would have stopped at that limit. Where explicit BFS can finish the cone (`fit.rs`: within
//! `bfs_states` states, and a store within what `--memory` leaves it) the engine leaves to it a
//! run a later pass reads, and a finding no trace shows; where it cannot, the engine decides
//! those too. When that explicit run stops at the memory limit all the same, the estimate was
//! wrong: `decide_at_memory_limit` decides the cone as one explicit BFS cannot finish, so
//! that the engine keeps the decision it certifies (owner decision 2).
//!
//! A `shadow` build runs explicit BFS beside every cone the engine finishes up to
//! `bfs_states` states, holds the set and the count to it (`super::twin`), and each reader's
//! verdict to the explicit run's, both ways: a finding one sees the other sees. A cone past
//! them has no twin, since explicit BFS takes too long to run it to its end, or cannot past
//! `MOST_STATES`; the twin counts it as skipped, as it does a cone whose explicit run stopped.

use std::time::{Duration, Instant};

use crate::lifecycle::cone::Target;
use crate::lifecycle::diag::{Diag, StateDiag};
use crate::lifecycle::explore::{Broken, Caps, Checks, PropertyVerdict};
use crate::lifecycle::findings::{
    ActionRuns, ArmTaken, Progress, StateModelFindings, Taken, ValueWitness, Witness,
};
use crate::lifecycle::types::{ActId, EntId};
use crate::lifecycle::TransitionSystem;

use super::certify::Failed;
use super::deadlock::{deadlocks_at, StuckAt};
use super::learn::{reach_among, Budget, GaveUp, Order, Reached};
use super::property::PropertyRead;
use super::reach::{unreached, Unreached};
use super::read::{
    afters, arms, invariants, runs, vacuous, witnesses, AssertBroken, Reader, RuleBroken, Stop,
    View,
};
use super::witness::path_with;

/// Why a cone runs explicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fallback {
    /// The run gathers entity views, which no reader reads (`check`, `states`).
    Views,
    /// A reader would read an S action of a reduced cone (`reads_s_action`).
    SAction,
    /// The run has a deadline: explicit BFS may stop at it.
    Deadline,
    /// The run evaluates every check for a later pass (`every_check`), which reads its graph
    /// (`verify`'s `Shared::decide_on`), and explicit BFS can finish it (`fit.rs`).
    Shared,
    /// The run is for an `eventually` or a `leads_to`, which no reader reads.
    Liveness,
    /// The engine gave up.
    GaveUp(GaveUp),
    /// The count passes the state cap (`--max-states`), where explicit BFS stops.
    StateCap,
    /// A reader's projection was too wide.
    Wide,
    /// A reader found a finding the engine does not report: one no trace shows (a state no
    /// state holds, an arm never taken, a vacuous check) where explicit BFS can finish the
    /// cone and print it, an action that never runs at any count, or every check of a run
    /// that stops once all fail, where explicit BFS stops early and prints the states it
    /// reached.
    Found(Reader),
    /// The engine found no path to a finding's state (`witness::Search::path`): a bug of the
    /// engine, on which a `shadow` build panics.
    #[cfg_attr(feature = "shadow", allow(dead_code))]
    NoTrace,
    /// The set failed its certificate (`certify.rs`): a bug of the engine.
    Uncertified(Failed),
}

/// Why the engine left a cone to explicit BFS, and whether its work budget is a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Left {
    pub(crate) why: Fallback,
    /// The engine finished the set in no order of the cells, and stopped at its work budget in
    /// one at least (`GaveUp::at_work`): under a larger budget it may decide the cone.
    /// Then the most states it counted, a lower bound of the cone's.
    pub(crate) at_work: Option<u128>,
}

impl Fallback {
    /// Whether the engine stopped at its cost guard (`learn::over_cost`).
    pub(crate) fn cost(self) -> bool {
        self == Fallback::GaveUp(GaveUp::Cost)
    }

    /// Why a reader of `reached` that stopped decides nothing. A reader that lost its trace is a
    /// bug of the engine (`NoTrace`).
    pub(super) fn stopped(stop: Stop, reached: &Reached) -> Fallback {
        match stop {
            _ if reached.meter().over() => Fallback::GaveUp(GaveUp::Memory),
            _ if reached.mdd.past_made => Fallback::GaveUp(GaveUp::Nodes),
            Stop::Found(r) => Fallback::Found(r),
            Stop::Wide => Fallback::Wide,
            #[cfg(feature = "shadow")]
            Stop::NoTrace => panic!("shadow: symbolic::witness: the engine found no trace"),
            #[cfg(not(feature = "shadow"))]
            Stop::NoTrace => Fallback::NoTrace,
        }
    }

    /// Whether the engine, or a reader of its set, stopped at the memory limit.
    pub(crate) fn at_memory(self) -> bool {
        self == Fallback::GaveUp(GaveUp::Memory)
    }

    /// Whether the engine leaves the cone to explicit BFS only because explicit BFS can
    /// finish it (`fit.rs`): a run a later pass reads, or a finding no trace shows. Where it
    /// cannot the engine decides it, and so does `decide_at_memory_limit`.
    pub(crate) fn fits_bfs(self) -> bool {
        matches!(
            self,
            Fallback::Shared
                | Fallback::Found(Reader::Witness | Reader::Arm | Reader::Vacuity | Reader::Reach)
        )
    }

    /// Whether stage 1.1's run beside the cone's explicit run still runs: the engine left the
    /// cone alone, or (`Shared`) kept no set past its count, which no reader read.
    pub(crate) fn before_engine(self) -> bool {
        matches!(
            self,
            Fallback::Views | Fallback::SAction | Fallback::Deadline | Fallback::Shared
        )
    }

    fn name(self) -> String {
        match self {
            Fallback::Views => "views".into(),
            Fallback::SAction => "s_action".into(),
            Fallback::Deadline => "deadline".into(),
            Fallback::Liveness => "liveness".into(),
            Fallback::Shared => "shared".into(),
            Fallback::GaveUp(why) => format!("gave_up_{why:?}").to_lowercase(),
            Fallback::StateCap => "state_cap".into(),
            Fallback::Wide => "wide".into(),
            Fallback::Found(r) => format!("found_{}", r.name()),
            Fallback::NoTrace => "no_trace".into(),
            Fallback::Uncertified(Failed::Initial) => "uncertified_initial".into(),
            Fallback::Uncertified(Failed::Image(_)) => "uncertified_image".into(),
            Fallback::Uncertified(Failed::Asked) => "uncertified_asked".into(),
            Fallback::Uncertified(Failed::Class) => "uncertified_class".into(),
        }
    }
}

/// A cone the engine decided: its count, the violations of its checks and each entity
/// target's findings, each finding with a trace the engine found (`witness.rs`).
pub(crate) struct Decided {
    /// At most `Caps::states`.
    pub(crate) count: usize,
    /// Each violated rule, then each violated assert, in the system's order, the first of each
    /// name. A reader reads them by name (`TransitionSystem::verdict`), not by their order,
    /// which in an explicit run is the order found.
    pub(crate) diags: Vec<Diag>,
    /// Per entity target, by `whole`'s id, its findings in `findings.rs`'s order.
    pub(crate) entities: Vec<(EntId, StateModelFindings)>,
    /// Each vacuous rule or assert target, an id of `whole`, with its `VacuousRule`: only
    /// where explicit BFS cannot finish the cone, and the engine reports it instead.
    pub(crate) vacuous: Vec<(Target, Diag)>,
    /// Each violated `can_reach` target, an id of `whole`, with its violation: only where
    /// explicit BFS cannot finish the cone, as `vacuous`.
    pub(crate) reach: Vec<(Target, StateDiag)>,
    /// The property the run was for (`property::decide_property`).
    pub(crate) property: Option<PropertyRead>,
    /// The time the certificate took.
    pub(crate) certified: Duration,
    /// The work the engine's set took, in the work budget's units (`learn::work`).
    pub(crate) work: u128,
}

impl Decided {
    /// A cone of `count` states with no finding.
    pub(super) fn counted(count: usize, certified: Duration, work: u128) -> Decided {
        Decided {
            count,
            diags: Vec::new(),
            entities: Vec::new(),
            vacuous: Vec::new(),
            reach: Vec::new(),
            property: None,
            certified,
            work,
        }
    }

    /// The findings the engine traced: violations and deadlocks.
    fn traced(&self) -> usize {
        let stuck = (self.entities.iter())
            .flat_map(|(_, f)| &f.deadlocks)
            .filter(|d| matches!(d.progress, Progress::Stuck { .. }))
            .count();
        let property = (self.property.iter())
            .filter(|p| matches!(p.verdict, PropertyVerdict::Violated(_)))
            .count();
        self.diags.len() + stuck + self.reach.len() + property
    }
}

/// What the readers read of one entity, as far as they got.
#[derive(Default)]
struct EntityReads {
    witnesses: Option<Vec<ValueWitness>>,
    runs: Option<Vec<ActionRuns>>,
    arms: Option<Vec<ArmTaken>>,
    deadlocks: Option<Vec<crate::lifecycle::findings::ValueProgress>>,
    /// Per value of `deadlocks`, where the deadlock traced is (`deadlock::deadlocks_at`).
    #[cfg_attr(not(feature = "shadow"), allow(dead_code))]
    stuck_at: Vec<StuckAt>,
}

/// Each reader's verdict on a cone, in the order read: the reader, what it read (an entity
/// target's index in `entities`, a target's index, or nothing for the invariants and the
/// after-asserts, read together), and whether it found a finding.
struct Verdicts {
    found: Vec<(Reader, Option<usize>, bool)>,
    entities: Vec<(EntId, EntId, EntityReads)>,
    wide: bool,
    /// The engine found no path to a finding (`Stop::NoTrace`).
    lost: bool,
    /// The readers report the findings a trace shows, with one, unless `read` found every check
    /// of a run that stops once all fail broken.
    traced: bool,
    /// Explicit BFS cannot finish the cone (`fit.rs`): the readers report the findings no
    /// trace shows that they read whole too, a state no state holds, an arm never taken and a
    /// vacuous check.
    past: bool,
    /// Each vacuous rule or assert target, with its `VacuousRule`.
    vacuous: Vec<(Target, Diag)>,
    /// Each violated `can_reach` target.
    reach: Vec<(Target, Unreached)>,
    rules: Vec<RuleBroken>,
    asserts: Vec<AssertBroken>,
    /// The violations of `rules` and `asserts`, each with its trace.
    diags: Vec<Diag>,
}

impl Verdicts {
    #[cfg(feature = "shadow")]
    fn first(&self) -> Option<Reader> {
        self.found.iter().find(|(.., f)| *f).map(|(r, ..)| *r)
    }

    /// The first finding the engine does not report. An action that never runs it never does:
    /// `NeverRuns` tells why from every reachable state (`never_runs`), which the set does not
    /// list.
    fn untraced(&self) -> Option<Reader> {
        let reported = |r: Reader| match r {
            Reader::Invariant | Reader::After | Reader::Deadlock => self.traced,
            Reader::Witness | Reader::Arm | Reader::Vacuity | Reader::Reach => self.past,
            Reader::Runs => false,
            Reader::Property => unreachable!("`property.rs` reads a property"),
        };
        (self.found.iter())
            .find(|(r, _, f)| *f && !reported(*r))
            .map(|(r, ..)| *r)
    }

    /// Notes the verdict of `reader` on `subject`.
    fn note<T>(
        &mut self,
        reader: Reader,
        subject: Option<usize>,
        got: Result<T, Stop>,
    ) -> Option<T> {
        match got {
            Ok(t) => {
                self.found.push((reader, subject, false));
                Some(t)
            }
            Err(Stop::Found(r)) => {
                self.found.push((r, subject, true));
                None
            }
            Err(Stop::Wide) => {
                self.wide = true;
                None
            }
            Err(Stop::NoTrace) => {
                self.lost = true;
                None
            }
        }
    }

    fn done(&self, all: bool) -> bool {
        self.wide || self.lost || (!all && self.untraced().is_some())
    }

    /// Whether the run, which evaluates `checks` and stops once every check fails, would stop
    /// early: the readers found every check it evaluates broken.
    fn all_broken(&self, sys: &TransitionSystem, checks: &Checks) -> bool {
        // Checks that share a name share one report, as explicit BFS counts them (`Violated`).
        let mut evaluated: Vec<&str> = (sys.invariants().iter().map(|i| i.name.as_str()))
            .chain(sys.after_asserts().iter().map(|a| a.name.as_str()))
            .filter(|name| checks.reads(name))
            .collect();
        evaluated.sort_unstable();
        evaluated.dedup();
        !evaluated.is_empty() && self.broken_names(sys).len() == evaluated.len()
    }

    /// The distinct names of the checks the readers found broken.
    fn broken_names<'a>(&self, sys: &'a TransitionSystem) -> Vec<&'a str> {
        let mut names: Vec<&str> = (self.rules.iter())
            .map(|b| sys.invariants()[b.inv].name.as_str())
            .chain((self.asserts.iter()).map(|b| sys.after_asserts()[b.after].name.as_str()))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }
}

/// The cone's run of `sys`, its plan's system, under `caps`, evaluating `checks`, for
/// `targets`, ids of `whole`: decided from the engine's set, or why it runs explicitly. The
/// engine runs under its cost guard when `guard` is set (`learn::over_cost`).
pub(crate) fn decide(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    guard: bool,
) -> Result<Decided, Left> {
    let how = match guard {
        true => How::Guarded,
        false => How::Unguarded,
    };
    decide_as(whole, sys, caps, checks, targets, how)
}

/// The cone's run as `decide` decides it where explicit BFS cannot finish it, at any count
/// within `caps`' state cap, without the cost guard. The caller ran the cone explicitly, as
/// the engine left it to explicit BFS (`Fallback::fits_bfs`) or the cost guard stopped it, and
/// that run stopped at the memory limit, where it prints `not decided`: the engine decides the
/// cone as a complete explicit run would print it (owner decision 2). Its output is the one
/// the cone gives where explicit BFS cannot finish it. A `shadow` build has no twin, as
/// explicit BFS stopped.
pub(crate) fn decide_at_memory_limit(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
) -> Result<Decided, Left> {
    decide_as(whole, sys, caps, checks, targets, How::MemoryLimit)
}

/// How `decide_as` runs the engine.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// Under the cost guard, leaving to explicit BFS what it can finish (`fit.rs`).
    Guarded,
    /// Without the cost guard, as a cone explicit BFS cannot finish: its run under
    /// `fit::Room::capped` stopped there.
    Unguarded,
    /// The same, after a run explicit BFS was to finish stopped at the memory limit.
    MemoryLimit,
}

fn decide_as(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    how: How,
) -> Result<Decided, Left> {
    in_orders(sys, how, |orders, closed, seen| {
        decide_in(
            whole,
            sys,
            caps,
            checks,
            targets,
            (how, orders),
            closed,
            seen,
        )
    })
}

/// What `decide` decides of `sys`, with its stats line. It gets the orders its set may be closed
/// in, sets the one it was, and raises the most states counted so far.
pub(super) fn in_orders(
    sys: &TransitionSystem,
    how: How,
    mut decide: impl FnMut(&[Order], &mut Option<Order>, &mut u128) -> Result<Decided, Fallback>,
) -> Result<Decided, Left> {
    let started = Instant::now();
    super::meter::last_held();
    let mut orders = Order::all(sys);
    // The most states any order counted: each counts reachable states alone.
    let mut seen = 0;
    // The order the set was closed in, once one was.
    let mut closed = None;
    let mut got = decide(&orders, &mut closed, &mut seen);
    // A certificate or a reader's diagram past its pool or what its numbers name, on the set
    // closed in one order, is read again on the set closed in another (`learn::Order`).
    let stopped = |got: &Result<Decided, Fallback>| {
        matches!(
            got,
            Err(Fallback::Wide | Fallback::GaveUp(GaveUp::Nodes | GaveUp::Ids | GaveUp::Memory))
        )
    };
    let at_work = |got: &Result<Decided, Fallback>| matches!(got, Err(Fallback::GaveUp(why)) if why.at_work());
    let mut over = at_work(&got);
    while let Some(order) = closed.take().filter(|_| stopped(&got)) {
        orders.retain(|&o| o != order);
        if orders.is_empty() {
            break;
        }
        got = decide(&orders, &mut closed, &mut seen);
        over |= at_work(&got);
    }
    let what = || match &got {
        Ok(d) => format!(
            "decided count={} traced={} cert_ms={:.2} work={}",
            d.count,
            d.traced(),
            d.certified.as_secs_f64() * 1e3,
            d.work
        ),
        Err(why) => format!("fallback={}", why.name()),
    };
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let reduced = sys.reduction().is_some();
    if super::stats() {
        eprintln!(
            "symbolic: {} engine_ms={ms:.2} reduced={reduced}{}{}",
            what(),
            match how {
                How::Guarded => "",
                How::Unguarded => " guard=off",
                How::MemoryLimit => " guard=off at=memory_limit",
            },
            super::meter::last_held()
        );
    }
    #[cfg(feature = "perf")]
    if crate::perf::level() > 0 {
        eprintln!(
            "perf-symbolic pass={} label={} {} engine_ms={ms:.1} reduced={reduced}",
            crate::perf::pass_name(),
            crate::perf::label_name(),
            what()
        );
    }
    got.map_err(|why| Left {
        why,
        at_work: (over && matches!(why, Fallback::GaveUp(_) | Fallback::Wide)).then_some(seen),
    })
}

/// `decide_as` with the set closed in one of the orders given, which `closed` is set to;
/// `most_seen` is raised to the states the engine counted.
#[allow(clippy::too_many_arguments)]
fn decide_in(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    (how, orders): (How, &[Order]),
    closed: &mut Option<Order>,
    most_seen: &mut u128,
) -> Result<Decided, Fallback> {
    if caps.views {
        return Err(Fallback::Views);
    }
    if caps.deadline.is_some() {
        return Err(Fallback::Deadline);
    }
    if reads_s_action(whole, sys, targets) {
        return Err(Fallback::SAction);
    }
    // A run that stops once every check fails keeps no edge list.
    let graph = !caps.stop_when_all_violated;
    let (mut reached, within) = counted(sys, caps, (how, orders), graph, closed, most_seen)?;
    // A later pass reads a shared cone's complete run: where explicit BFS can finish it, the
    // pass reads its graph. Where it cannot, the pass reads the run decided from the set
    // (`verify`'s `Shared::decide_on`): the verdict on every check, which the readers read,
    // and each check's vacuity, read here for every check of the system.
    let shared = *checks == Checks::All && !caps.stop_when_all_violated;
    if shared && within {
        return Err(Fallback::Shared);
    }
    let every: Vec<Target>;
    let targets = match shared {
        false => targets,
        true => {
            every = (targets.iter().copied())
                .chain(check_targets(whole, sys))
                .collect();
            &every[..]
        }
    };
    let count = usize::try_from(reached.count).expect("a count within the state cap");
    let work = reached.work;
    // The readers read a set that holds every reachable state, and nothing more once its count
    // is explicit BFS's.
    // The set stays charged to the pool while the certificate and the readers grow it: a
    // diagram the pool refused a node holds a wrong set, so whatever was read since is void.
    let certified = certify_set(sys, &reached)?;
    // A `shadow` build reads every reader, to hold each verdict to explicit BFS's. The readers
    // report a finding with a trace. A run a later pass reads gets here only where explicit
    // BFS cannot finish it, or after its explicit run stopped, so
    // the later pass reads the traced violations as those of a complete explicit run
    // (`ComponentRun::from_set`).
    let all = cfg!(feature = "shadow");
    let stops = caps.stop_when_all_violated;
    let past = !within;
    let verdicts = read(
        whole,
        sys,
        &mut reached,
        checks,
        targets,
        (all, stops, past),
        caps,
    );
    refused(&reached)?;
    if reached.mdd.past_made {
        return Err(Fallback::GaveUp(GaveUp::Nodes));
    }
    #[cfg(feature = "shadow")]
    match (how, reached.count <= super::bfs_states() as u128) {
        (How::MemoryLimit, _) => crate::shadow::skipped(
            crate::shadow::Twin::SymbolicReaders,
            crate::shadow::Skip::Stopped,
        ),
        (_, true) => twin(whole, sys, caps, checks, targets, &reached, &verdicts),
        (_, false) => crate::shadow::skipped(
            crate::shadow::Twin::SymbolicReaders,
            crate::shadow::Skip::OverCap,
        ),
    }
    if verdicts.wide {
        return Err(Fallback::Wide);
    }
    if verdicts.lost {
        // A certified set has a path to each of its states, and the relations are exact on it.
        #[cfg(feature = "shadow")]
        panic!(
            "shadow: symbolic::witness: the engine found no trace of a finding on the cone over {:?}",
            (sys.entities.iter()).map(|e| e.id.as_str()).collect::<Vec<_>>(),
        );
        #[cfg(not(feature = "shadow"))]
        return Err(Fallback::NoTrace);
    }
    if let Some(r) = verdicts.untraced() {
        return Err(Fallback::Found(r));
    }
    let diags = verdicts.diags;
    let entities = (verdicts.entities.into_iter())
        .map(|(e, _, r)| {
            let findings = StateModelFindings {
                witnesses: r.witnesses.expect("read"),
                runs: r.runs.expect("read"),
                deadlocks: r.deadlocks.expect("read"),
                arms: r.arms.expect("read"),
            };
            (e, findings)
        })
        .collect();
    Ok(Decided {
        count,
        diags,
        entities,
        vacuous: verdicts.vacuous,
        property: None,
        reach: (verdicts.reach.into_iter())
            .map(|(t, u)| (t, u.diag))
            .collect(),
        certified,
        work,
    })
}

/// The engine's set of `sys` in one of `orders`, which `closed` is set to, and whether explicit
/// BFS can finish the cone (`fit.rs`), whose run keeps its edge list when `graph` is set.
/// `most_seen` is raised to the states the engine counted.
pub(super) fn counted(
    sys: &TransitionSystem,
    caps: Caps,
    (how, orders): (How, &[Order]),
    graph: bool,
    closed: &mut Option<Order>,
    most_seen: &mut u128,
) -> Result<(Reached, bool), Fallback> {
    let room = super::Room::of(caps);
    let budget = Budget::run(
        super::work_of(caps),
        caps.states,
        room.most_states(sys, graph),
    );
    let budget = match how {
        How::Guarded => budget,
        How::Unguarded | How::MemoryLimit => budget.unguarded(),
    };
    // The engine stops once its set passes the state cap, where explicit BFS stops too.
    let mut seen = 0;
    let got = reach_among(sys, budget, orders, caps.memory, &mut seen);
    *most_seen = seen.max(*most_seen);
    let reached = got.map_err(|why| match seen > caps.states as u128 {
        true => Fallback::StateCap,
        false => Fallback::GaveUp(why),
    })?;
    *closed = Some(reached.order);
    // Compared before it narrows: a count past `usize` is past every cap.
    if reached.count > caps.states as u128 {
        return Err(Fallback::StateCap);
    }
    // Without the guard the cone is one explicit BFS cannot finish, whatever the estimate:
    // its explicit run stopped. The moves are read only where the count alone fits.
    let within = how == How::Guarded
        && reached.count <= room.most_states(sys, graph) as u128
        && (!graph
            || super::fit::moves(sys, &reached)
                .is_some_and(|moves| room.fits(sys, reached.count, moves, graph)));
    Ok((reached, within))
}

/// A diagram the pool refused a node holds a wrong set, so whatever was read since is void.
fn refused(reached: &Reached) -> Result<(), Fallback> {
    match reached.meter().over() {
        true => Err(Fallback::GaveUp(GaveUp::Memory)),
        false => Ok(()),
    }
}

/// The certificate of `reached`, and the time it took.
pub(super) fn certify_set(sys: &TransitionSystem, reached: &Reached) -> Result<Duration, Fallback> {
    let started = Instant::now();
    let failed = super::certified(sys, reached);
    refused(reached)?;
    failed.map_err(Fallback::Uncertified)?;
    Ok(started.elapsed())
}

/// `read` on `reached`, whose diagram may make the nodes the work budget of `caps` leaves after
/// the set, two units each (`learn::work`): the sets of a reader that closes over paths grow
/// with the paths, not with the checks. Past them the diagram is `past_made`.
pub(super) fn within_nodes<T>(
    reached: &mut Reached,
    caps: Caps,
    read: impl FnOnce(&mut Reached) -> Result<T, Stop>,
) -> Result<T, Stop> {
    let left = super::work_of(caps).saturating_sub(reached.work) / 2;
    let nodes = usize::try_from(left).unwrap_or(usize::MAX);
    let most = reached.mdd.made().saturating_add(nodes);
    reached.mdd.make_at_most(most);
    let got = read(reached);
    reached.mdd.make_at_most(usize::MAX);
    got
}

/// Whether a reader of `targets`, ids of `whole`, would read the moves of an S action of `sys`,
/// a reduced cone: explicit BFS labels a class move with the S action that ends its path, which
/// the engine's class group does not tell apart. The checks a reduced cone keeps step on T
/// actions only (`drop_unreadable_checks`), and an S action writes no T entity, so no sample or
/// corpus case reads one; this keeps it so.
fn reads_s_action(whole: &TransitionSystem, sys: &TransitionSystem, targets: &[Target]) -> bool {
    use crate::lifecycle::types::Effect;
    let Some(r) = sys.reduction() else {
        return false;
    };
    let skipped = |act: &ActId| r.skips(*act);
    let entity = |e: EntId| {
        let e = sys.local_entity(whole.entity(e).key);
        // `runs` reads the actions `kept_actions` keeps; `arms`, those with an arm on e.
        sys.kept_actions(e).any(|a| skipped(&a))
            || (sys.action_ids()).filter(skipped).any(|a| {
                let action = &sys.actions[a.index()];
                (action.effects.iter()).any(|effect| match effect {
                    Effect::Transition { param, .. } | Effect::Choose { param, .. } => {
                        action.params[usize::from(*param)].entity == e
                    }
                    _ => false,
                })
            })
    };
    // `afters` and the vacuity of an assert read the steps of each assert.
    let steps = (sys.after.iter()).any(|a| a.steps.iter().any(|s| skipped(&s.act)));
    steps
        || targets.iter().any(|t| match t {
            Target::Entity(e) => entity(*e),
            _ => false,
        })
}

/// The rule and assert targets of `whole` whose checks `sys` holds.
fn check_targets<'a>(
    whole: &'a TransitionSystem,
    sys: &'a TransitionSystem,
) -> impl Iterator<Item = Target> + 'a {
    let holds = |name: &str| {
        (sys.invariants().iter()).any(|i| i.name == name)
            || (sys.after_asserts().iter()).any(|a| a.name == name)
    };
    let rules = (0..whole.invariants().len()).map(Target::Invariant);
    let asserts = (0..whole.after_asserts().len()).map(Target::AfterAssert);
    rules
        .chain(asserts)
        .filter(move |t| whole.check_name(*t).is_some_and(holds))
}

/// Each reader's verdict, in the gate's order, stopping at the first finding the engine does
/// not report (`Verdicts::untraced`) unless `all`. A violated rule or assert and a deadlock
/// are findings with a trace (`witness.rs`), which stop no reader; a finding no trace shows
/// stops them, but where explicit BFS cannot finish the cone (`past`), where the readers
/// report those they read whole. A run
/// that `stops` once every check fails, with every check broken, traces none: explicit BFS
/// stops it at its first violation of the last check, and prints the states it reached by
/// then, which the set does not tell.
fn read(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    reached: &mut Reached,
    checks: &Checks,
    targets: &[Target],
    (all, stops, past): (bool, bool, bool),
    caps: Caps,
) -> Verdicts {
    let mut out = Verdicts {
        found: Vec::new(),
        entities: (targets.iter())
            .filter_map(|t| match t {
                Target::Entity(e) => Some((*e, sys.local_entity(whole.entity(*e).key))),
                _ => None,
            })
            .map(|(e, local)| (e, local, EntityReads::default()))
            .collect(),
        wide: false,
        lost: false,
        traced: true,
        past,
        vacuous: Vec::new(),
        reach: Vec::new(),
        rules: Vec::new(),
        asserts: Vec::new(),
        diags: Vec::new(),
    };
    {
        let v = View::new(sys, reached);
        let locals: Vec<EntId> = out.entities.iter().map(|(_, l, _)| *l).collect();
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            let got = out.note(Reader::Witness, Some(i), witnesses(&v, e));
            if let Some(got) = &got {
                let missing = |w: &ValueWitness| matches!(w.witness, Witness::Missing(_));
                out.found.last_mut().expect("noted").2 = got.iter().any(missing);
            }
            out.entities[i].2.witnesses = got;
        }
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            out.entities[i].2.runs = out.note(Reader::Runs, Some(i), runs(&v, e));
        }
        if !out.done(all) {
            let got = invariants(&v, checks, true);
            if let Some(rules) = out.note(Reader::Invariant, None, got) {
                out.found.last_mut().expect("noted").2 = !rules.is_empty();
                out.rules = rules;
            }
        }
        if !out.done(all) {
            let got = afters(&v, checks, true);
            if let Some(asserts) = out.note(Reader::After, None, got) {
                out.found.last_mut().expect("noted").2 = !asserts.is_empty();
                out.asserts = asserts;
            }
            // Checks that share a name share one report (`Checks::Named`): the first broken.
            let mut seen: Vec<&str> = Vec::new();
            out.rules.retain(|b| {
                let name = sys.invariants()[b.inv].name.as_str();
                let first = !seen.contains(&name);
                seen.push(name);
                first
            });
            out.asserts.retain(|b| {
                let name = sys.after_asserts()[b.after].name.as_str();
                let first = !seen.contains(&name);
                seen.push(name);
                first
            });
            if stops && out.all_broken(sys, checks) {
                out.traced = false;
            }
        }
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            let got = out.note(Reader::Arm, Some(i), arms(&v, e));
            if let Some(got) = &got {
                let never = |a: &ArmTaken| matches!(a.taken, Taken::Never(_));
                out.found.last_mut().expect("noted").2 = got.iter().any(never);
            }
            out.entities[i].2.arms = got;
        }
        // The vacuity of each rule and assert target, read on its own cells.
        for (k, t) in targets.iter().enumerate() {
            if out.done(all) {
                break;
            }
            let Some(name) = whole.check_name(*t) else {
                continue;
            };
            // A violated check has no vacuity (`TransitionSystem::vacuity`).
            let broken = (out.rules.iter()).any(|b| sys.invariants()[b.inv].name == name)
                || (out.asserts.iter()).any(|b| sys.after_asserts()[b.after].name == name);
            if broken {
                continue;
            }
            let got = out.note(
                Reader::Vacuity,
                Some(k),
                vacuous(&v, checks, whole, *t, name),
            );
            if let Some(Some(diag)) = got {
                out.found.last_mut().expect("noted").2 = true;
                out.vacuous.push((*t, diag));
            }
        }
    }
    // The trace of each violated rule and assert.
    if !out.done(all) && !(out.rules.is_empty() && out.asserts.is_empty()) {
        let got = traced(sys, reached, &out.rules, &out.asserts);
        match got {
            Ok(diags) => out.diags = diags,
            Err(Stop::Wide) => out.wide = true,
            Err(_) => out.lost = true,
        }
    }
    let locals: Vec<EntId> = out.entities.iter().map(|(_, l, _)| *l).collect();
    for (i, &e) in locals.iter().enumerate() {
        if out.done(all) {
            break;
        }
        let got = deadlocks_at(sys, reached, e, out.traced);
        if let Some((found, at)) = out.note(Reader::Deadlock, Some(i), got) {
            let stuck = (found.iter()).any(|d| matches!(d.progress, Progress::Stuck { .. }));
            out.found.last_mut().expect("noted").2 = stuck;
            out.entities[i].2.deadlocks = Some(found);
            out.entities[i].2.stuck_at = at;
        }
    }
    for (k, t) in targets.iter().enumerate() {
        if out.done(all) {
            break;
        }
        let Target::Reach(i) = *t else {
            continue;
        };
        let local = sys.local_reach(&whole.reach_properties()[i].name);
        let got = within_nodes(reached, caps, |r| unreached(sys, r, local, past || all));
        if let Some(Some(found)) = out.note(Reader::Reach, Some(k), got) {
            out.found.last_mut().expect("noted").2 = true;
            out.reach.push((*t, found));
        }
    }
    out
}

/// The violation of each of `rules` and `asserts`, with a trace to it: a shortest one to a
/// state of R with the projection the reader saw it on (`witness::path_with`), and for an
/// assert the step from there the reader saw, as the move generator makes it. The trace is
/// replayed, lifted and checked as an explicit run's (`TransitionSystem::traced_violation`).
fn traced(
    sys: &TransitionSystem,
    reached: &mut Reached,
    rules: &[RuleBroken],
    asserts: &[AssertBroken],
) -> Result<Vec<Diag>, Stop> {
    let mut out = Vec::with_capacity(rules.len() + asserts.len());
    for b in rules {
        let (cells, values) = &b.at;
        let (first, steps) = path_with(sys, reached, cells, values)?;
        let at = steps.last().map_or(&first, |s| &s.2);
        let found = sys.invariant_violation(b.inv, at).ok_or(Stop::NoTrace)?;
        let traced = sys.path_trace(&first, &steps);
        let diag = sys.traced_violation(&found.diag, Broken::Rule(b.inv), traced);
        out.push(Diag {
            diag: replayed(diag)?,
            ..found
        });
    }
    for b in asserts {
        let (cells, values) = &b.from;
        let (first, mut steps) = path_with(sys, reached, cells, values)?;
        let from = steps.last().map_or(&first, |s| &s.2);
        // The step the reader saw, as the move generator makes it.
        let step = (sys.moves(from))
            .filter(|m| m.act == b.act && m.params == b.params && *m.next != **from)
            .find_map(|m| {
                let found = sys.after_violation(b.after, m.act, &m.params, &m.next)?;
                Some((found, m))
            });
        let (found, m) = step.ok_or(Stop::NoTrace)?;
        steps.push((m.act, m.params, m.next));
        let traced = sys.path_trace(&first, &steps);
        let broken = Broken::Assert {
            after: b.after,
            act: b.act,
            params: &b.params,
        };
        let diag = sys.traced_violation(&found.diag, broken, traced);
        out.push(Diag {
            diag: replayed(diag)?,
            ..found
        });
    }
    Ok(out)
}

/// `diag`, a violation with the trace the engine found, when the trace replayed, lifted and
/// passed C20 (`traced_violation`); otherwise `Stop::NoTrace`: the path is the engine's, not
/// the model's, so explicit BFS runs the cone and prints its own.
fn replayed(diag: StateDiag) -> Result<StateDiag, Stop> {
    match diag {
        StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. } => Ok(diag),
        _ => Err(Stop::NoTrace),
    }
}

/// The `shadow` twin of the readers: explicit BFS on the same plan, its set and count held to
/// the engine's, and each reader's verdict to the explicit run's, both ways.
#[cfg(feature = "shadow")]
fn twin(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    reached: &Reached,
    verdicts: &Verdicts,
) {
    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::findings::Runs;

    let run = sys.clone().run_checking(
        Caps {
            memory: None,
            deadline: None,
            ..caps
        },
        checks.clone(),
    );
    let names = || {
        (sys.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    if run.complete {
        super::set_twin(&run, reached);
    }
    let violated = |pred: &dyn Fn(&StateDiag) -> bool| run.diags.iter().any(|d| pred(&d.diag));
    let checks_hold = !violated(&|d| {
        matches!(
            d,
            StateDiag::ConstraintViolated { .. }
                | StateDiag::AfterAssertViolated { .. }
                | StateDiag::LiftFault { .. }
        )
    });
    // A cone of entity targets keeps its edge list, which the findings read.
    let explicit: Vec<_> = (verdicts.entities.iter())
        .map(|(_, local, _)| sys.state_model_findings(*local, &run.graph()))
        .collect();
    let findings = |i: usize| &explicit[i];
    for &(reader, subject, found) in &verdicts.found {
        let explicit = match (reader, subject) {
            (Reader::Invariant, _) => {
                violated(&|d| matches!(d, StateDiag::ConstraintViolated { .. }))
            }
            (Reader::After, _) => violated(&|d| matches!(d, StateDiag::AfterAssertViolated { .. })),
            // A rule that is violated has no vacuity, explicitly; the reader reads it apart.
            (Reader::Vacuity, _) if !checks_hold => continue,
            (Reader::Vacuity, Some(k)) => {
                let explicit = whole.vacuity(targets[k], &run);
                let read = (verdicts.vacuous.iter()).find(|(t, _)| *t == targets[k]);
                assert!(
                    read.map(|(_, d)| d) == explicit.as_ref(),
                    "shadow: symbolic::decide: the vacuity of {:?} on the cone over {:?} is not explicit BFS's",
                    targets[k],
                    names(),
                );
                explicit.is_some()
            }
            (Reader::Witness, Some(i)) => {
                (findings(i).witnesses.iter()).any(|w| matches!(w.witness, Witness::Missing(_)))
            }
            (Reader::Runs, Some(i)) => findings(i)
                .runs
                .iter()
                .any(|a| matches!(a.runs, Runs::Never(_))),
            (Reader::Arm, Some(i)) => findings(i)
                .arms
                .iter()
                .any(|a| matches!(a.taken, Taken::Never(_))),
            (Reader::Reach, Some(k)) => reach_twin(whole, sys, targets[k], &run, verdicts),
            (Reader::Deadlock, Some(i)) => {
                (findings(i).deadlocks.iter()).any(|d| matches!(d.progress, Progress::Stuck { .. }))
            }
            (Reader::Property, _) => unreachable!("`property.rs` reads a property"),
            (_, None) => unreachable!("an entity's or a target's reader names it"),
        };
        assert!(
            found == explicit,
            "shadow: symbolic::decide: the {} reader on the cone over {:?} ({subject:?}) found {}, explicit BFS {}",
            reader.name(),
            names(),
            if found { "a finding" } else { "none" },
            if explicit { "one" } else { "none" },
        );
    }
    if verdicts.traced && run.complete && !verdicts.wide && !verdicts.lost {
        traced_twin(sys, &run, verdicts, &explicit);
    }
    // A cone the readers decide: each entity's findings are explicit BFS's, but for the index
    // of each witness, which nothing reads.
    if verdicts.first().is_none() && !verdicts.wide && !verdicts.lost {
        type Seen = (
            crate::lifecycle::types::VarId,
            crate::lifecycle::types::Value,
            bool,
        );
        let at = |w: &[ValueWitness]| -> Vec<Seen> {
            (w.iter())
                .map(|x| (x.var, x.value, matches!(x.witness, Witness::At(_))))
                .collect()
        };
        for (i, (_, local, r)) in verdicts.entities.iter().enumerate() {
            let f = findings(i);
            assert!(
                r.witnesses.as_deref().map(at) == Some(at(&f.witnesses))
                    && r.runs.as_ref() == Some(&f.runs)
                    && r.arms.as_ref() == Some(&f.arms)
                    && r.deadlocks.as_ref() == Some(&f.deadlocks),
                "shadow: symbolic::decide: the findings of the cone over {:?} on its entity {local:?} are not explicit BFS's",
                names(),
            );
        }
    }
    crate::shadow::compared(crate::shadow::Twin::SymbolicReaders);
    if sys.reduction().is_some() {
        crate::shadow::compared(crate::shadow::Twin::SymbolicReducedReaders);
    }
}

/// Whether explicit BFS finds the `can_reach` `target` violated on `run`, its complete run of
/// `sys`; the violation the engine traced is held to it (`reach::differs`).
#[cfg(feature = "shadow")]
fn reach_twin(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    target: Target,
    run: &crate::lifecycle::ComponentRun,
    verdicts: &Verdicts,
) -> bool {
    let Target::Reach(i) = target else {
        unreachable!("a can_reach target's reader names it");
    };
    let local = sys.local_reach(&whole.reach_properties()[i].name);
    let violated = sys.reach_failure(local, &run.graph()).is_some();
    if let Some((_, got)) = (verdicts.reach.iter()).find(|(t, _)| *t == target) {
        if let Some(why) = super::reach::differs(sys, local, run, got) {
            panic!("shadow: symbolic::reach: {why}");
        }
        crate::shadow::compared(crate::shadow::Twin::SymbolicReach);
    }
    violated
}

/// The `shadow` twin of the findings the engine traced (`witness.rs`), held to `run`, explicit
/// BFS's complete run of `sys`, and `explicit`, its findings per entity of `verdicts`: each
/// violation is one of a check explicit BFS reports violated, with a trace that replayed and
/// lifted and is no shorter than explicit BFS's shortest; each deadlock is at a value explicit
/// BFS finds stuck, with the exits explicit BFS reads at the trace's last state, and a trace
/// no shorter than its own.
#[cfg(feature = "shadow")]
fn traced_twin(
    sys: &TransitionSystem,
    run: &crate::lifecycle::ComponentRun,
    verdicts: &Verdicts,
    explicit: &[StateModelFindings],
) {
    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::narrow::{id32, id8};

    let names = || {
        (sys.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    for d in &verdicts.diags {
        let name = d.diag.name(&[]);
        assert!(
            matches!(
                d.diag,
                StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
            ),
            "shadow: symbolic::witness: the trace of {name} on the cone over {:?} did not replay or lift: {:?}",
            names(),
            d.diag,
        );
        let want = (run.diags.iter()).find(|x| x.diag.name(&[]) == name);
        let want = want.unwrap_or_else(|| {
            panic!(
                "shadow: symbolic::witness: the engine traced {name} on the cone over {:?}, which explicit BFS does not report",
                names()
            )
        });
        if let (Some(got), Some(want)) = (d.diag.trace(), want.diag.trace()) {
            assert!(
                got.steps.len() >= want.steps.len(),
                "shadow: symbolic::witness: the trace of {name} on the cone over {:?} has {} steps, fewer than explicit BFS's shortest, {}",
                names(),
                got.steps.len(),
                want.steps.len(),
            );
        }
    }
    // Both ways: every check explicit BFS reports broken, the engine reports.
    let broken = |diags: &mut dyn Iterator<Item = &Diag>| {
        let mut names: Vec<String> = diags
            .filter(|d| {
                matches!(
                    d.diag,
                    StateDiag::ConstraintViolated { .. }
                        | StateDiag::AfterAssertViolated { .. }
                        | StateDiag::LiftFault { .. }
                )
            })
            .map(|d| d.diag.name(&[]))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    let (got, want) = (
        broken(&mut verdicts.diags.iter()),
        broken(&mut run.diags.iter()),
    );
    assert!(
        got == want,
        "shadow: symbolic::witness: the engine reports {got:?} broken on the cone over {:?}, explicit BFS {want:?}",
        names(),
    );
    for (i, (_, local, reads)) in verdicts.entities.iter().enumerate() {
        let Some(found) = &reads.deadlocks else {
            continue;
        };
        let open = sys.open_states(*local, &sys.state_model_values(*local));
        for ((d, at), (var, value, exits)) in found.iter().zip(&reads.stuck_at).zip(&open) {
            assert!(d.var == *var && d.value == *value);
            let want = (explicit[i].deadlocks.iter()).find(|x| x.var == *var && x.value == *value);
            let Some((k, last)) = at else {
                assert!(
                    matches!(want.map(|x| &x.progress), Some(Progress::Leaves)),
                    "shadow: symbolic::witness: the engine finds {local:?} leaves {value:?} on the cone over {:?}, explicit BFS {want:?}",
                    names(),
                );
                continue;
            };
            let Progress::Stuck { diag, .. } = &d.progress else {
                unreachable!("a traced deadlock is stuck");
            };
            let want = want.map(|x| &x.progress);
            let Some(Progress::Stuck { at: first, .. }) = want else {
                panic!(
                    "shadow: symbolic::witness: the engine traced a deadlock of {local:?} on the cone over {:?} that explicit BFS does not find",
                    names()
                );
            };
            let idx = (0..run.states.len())
                .find(|&j| run.states.at(j) == *last)
                .expect("the trace's last state is one explicit BFS reached");
            let held: Vec<_> = (run.graph().reach_from(id32(idx)).iter())
                .map(|&j| (run.states.at(j as usize), id8(*k)))
                .collect();
            let (exists, cell) = (sys.entity(*local).exists, *var);
            assert!(
                (held.iter()).all(|(s, _)| s.get(sys, exists, *k) == crate::lifecycle::types::Value::PRESENT
                    && s.get(sys, cell, *k) == *value),
                "shadow: symbolic::witness: on the cone over {:?} a path from the trace's last state moves the stuck slot {k} of {local:?}",
                names(),
            );
            let mut want = sys.deadlock(*local, *var, *value, *k, exits, &held);
            let mut got = (**diag).clone();
            if let (Some(t), Some(w)) = (got.trace_mut(), want.trace_mut()) {
                let ours = std::mem::take(t);
                let shortest = run.trace_to(*first).map(|x| x.steps.len());
                assert!(
                    shortest.as_ref().is_ok_and(|&n| ours.steps.len() >= n),
                    "shadow: symbolic::witness: the deadlock trace of {local:?} on the cone over {:?} has {} steps, fewer than explicit BFS's shortest, {shortest:?}",
                    names(),
                    ours.steps.len(),
                );
                *w = Default::default();
            }
            assert!(
                got == want,
                "shadow: symbolic::witness: the deadlock of {local:?} on the cone over {:?} at the trace's last state is {got:?}, explicit BFS reads {want:?}",
                names(),
            );
            crate::shadow::compared(crate::shadow::Twin::SymbolicTraces);
        }
    }
    if !verdicts.diags.is_empty() {
        crate::shadow::compared(crate::shadow::Twin::SymbolicTraces);
    }
}
