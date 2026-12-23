//! Exploration per target: each entity view and each constraint verdict is computed on the
//! cone it reads, and identical cones are explored once.

use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;

use super::cone::{Cone, Target, VarSet};
use super::diag::{Diag, StateDiag, UnmetPremise};
use super::explore::{Caps, Checks, ComponentRun, Ends, OrbitRun, StoredRun, MOST_STATES};
use super::findings::{Progress, Runs, StateModelFindings, Taken, Witness};
use super::trace::Trace;
use super::types::{
    ActId, ActionOrigin, AfterAssert, AfterStep, EntId, GuardWhy, Invariant, Ltl, Pred, Premise,
    Property, Site, Term, VarKind,
};
use super::view::{entity_view, AbstractValue, EntityStateResult};
use super::work::{After, EngineStop, OverWork, WorkStop};
use super::{QuotientCache, TransitionSystem};
use crate::memory::{watch, MemoryPool, MemorySize, Watched};
use crate::model::{EntityKey, SemanticModel};
use crate::parallel::{in_parallel, jobs};

pub struct ConeRun {
    pub cone: Cone,
    /// `restrict_to(cone)` explored as one system, reduced as the caller asked. Cones with
    /// one plan (`ConePlan`) share it.
    pub run: Arc<ComponentRun>,
}

/// What a cone runs: its system, reduced as the caller asked, the caps, and the checks. The
/// run is a function of these alone (`ComponentRun`'s order does not depend on the threads),
/// so two cones with equal plans run the same graph and find the same violations; `==`
/// compares each field, the system's vars, actions, bounds and reduction included, and no
/// hash stands for it.
#[derive(Clone, Debug, PartialEq)]
struct ConePlan {
    system: TransitionSystem,
    caps: Caps,
    checks: Checks,
}

/// A cone's run, and what the symbolic engine read of it when it decided it from its set.
struct Explored {
    run: ComponentRun,
    set: Option<FromSet>,
}

/// What the symbolic engine read of a cone it decided (`symbolic::decide`).
struct FromSet {
    /// Each entity target's findings.
    reads: Vec<(EntId, EntityRead)>,
}

impl ConePlan {
    /// The cone's run for `targets`, ids of `whole`. Unless `RDRA_ISH_SYMBOLIC=0`, the symbolic
    /// engine decides it from its set when it can (`symbolic::decide`), with each entity
    /// target's findings; otherwise it runs explicitly, with the engine beside it, under its
    /// stats or `shadow`, when the engine left the cone alone (`symbolic::beside`), which
    /// changes nothing the run gives.
    ///
    /// A cone the engine's cost guard stopped runs explicitly under `guard_capped`, which
    /// stops it where explicit BFS cannot finish it (`symbolic::Room`). A run that ends
    /// there, or stops for any other reason, is the cone's run. A run the caps stop is
    /// dropped, and the engine decides the cone again without the guard, as one explicit BFS
    /// cannot finish; when it cannot, the cone runs explicitly under its own caps, but for one
    /// the engine left at its work budget or the memory limit, which explicit BFS runs as
    /// `run_after_engine` says. A crowded run is one `run_cones` runs again with its own room,
    /// so where it stops does not depend on the runs beside it.
    ///
    /// Before that explicit run, a cone the cost guard stopped runs on `classes` when it gives
    /// a system, under the same caps. A run that ends is the cone's run
    /// (`TransitionSystem::entity_classes`); one that stops is dropped.
    fn run(
        self,
        whole: &TransitionSystem,
        targets: &[Target],
        classes: impl FnOnce(&ConePlan) -> Option<TransitionSystem>,
    ) -> Explored {
        self.route(|plan, engine| plan.decide(whole, targets, engine), classes)
    }

    /// `run`, where `decide` is the engine's run of the cone.
    fn route(
        self,
        decide: impl Fn(&ConePlan, Engine) -> Result<super::symbolic::Decided, super::symbolic::Left>,
        classes: impl FnOnce(&ConePlan) -> Option<TransitionSystem>,
    ) -> Explored {
        if !super::symbolic::enabled() {
            return Explored {
                run: self.explicit(EngineStop::default()),
                set: None,
            };
        }
        let mut got = decide(&self, Engine::Guarded);
        // A run under `guard_capped` stopped there.
        let mut tried = false;
        if matches!(got, Err(left) if left.why.cost()) {
            if let Some(system) = classes(&self) {
                let run = |caps| (system.clone()).run_checking(caps, self.checks.clone());
                let Capped { run, past, .. } = system.run_capped(self.caps, run);
                if !past && run.complete {
                    return Explored { run, set: None };
                }
            }
            let run = |caps| (self.system.clone()).run_checking(caps, self.checks.clone());
            let Capped { run, past, .. } = self.system.run_capped(self.caps, run);
            let memory = !past && met_memory_limit(&run);
            if !past && !memory {
                return Explored { run, set: None };
            }
            drop(run);
            tried = past;
            got = match memory {
                true => decide(&self, Engine::MemoryLimit),
                false => decide(&self, Engine::Unguarded),
            };
        }
        let left = match got {
            Ok(decided) => return self.on_set(decided),
            Err(left) => left,
        };
        let why = left.why;
        let started = std::time::Instant::now();
        let run = self.explicit(EngineStop::of(left, self.caps).after_capped(tried));
        if why.before_engine() {
            super::symbolic::beside(&run, self.caps, started.elapsed());
        }
        Explored { run, set: None }
    }

    /// The engine's run of the cone for `targets`, ids of `whole` (`symbolic::decide`).
    fn decide(
        &self,
        whole: &TransitionSystem,
        targets: &[Target],
        engine: Engine,
    ) -> Result<super::symbolic::Decided, super::symbolic::Left> {
        let (sys, caps, checks) = (&self.system, self.caps, &self.checks);
        match engine {
            Engine::Guarded => super::symbolic::decide(whole, sys, caps, checks, targets, true),
            Engine::Unguarded => super::symbolic::decide(whole, sys, caps, checks, targets, false),
            Engine::MemoryLimit => {
                super::symbolic::decide_at_memory_limit(whole, sys, caps, checks, targets)
            }
        }
    }

    /// The cone's run decided from the engine's set, with each entity target's findings.
    fn on_set(self, decided: super::symbolic::Decided) -> Explored {
        let reads = (decided.entities.into_iter())
            .map(|(e, findings)| {
                (
                    e,
                    EntityRead {
                        findings,
                        why: None,
                    },
                )
            })
            .collect();
        Explored {
            run: ComponentRun::from_set(
                self.system,
                self.checks,
                decided.count,
                decided.store,
                decided.diags,
                decided.vacuous,
            )
            .with_reach(decided.reach)
            .with_property(decided.property),
            set: Some(FromSet { reads }),
        }
    }

    fn explicit(&self, engine: EngineStop) -> ComponentRun {
        (self.system.clone()).run_after_engine(self.caps, self.checks.clone(), engine)
    }
}

impl TransitionSystem {
    /// This system's run for its `properties()[i]` alone, an `always` or a form
    /// `LtlKind::is_explored` names, as a cone's run is routed (`ConePlan::run`): the symbolic
    /// engine decides it from its set when it can (`symbolic::decide_property`), else explicit
    /// BFS runs it. It evaluates no rule and no assert.
    pub fn run_property(self, i: usize, caps: Caps) -> ComponentRun {
        use super::symbolic::{decide_property, How};
        let plan = ConePlan {
            system: self,
            caps,
            checks: Checks::none(),
        };
        plan.route(
            |plan, engine| {
                let how = match engine {
                    Engine::Guarded => How::Guarded,
                    Engine::Unguarded => How::Unguarded,
                    Engine::MemoryLimit => How::MemoryLimit,
                };
                decide_property(&plan.system, i, plan.caps, how)
            },
            |_| None,
        )
        .run
    }
}

impl EngineStop {
    pub(super) fn of(left: super::symbolic::Left, caps: Caps) -> EngineStop {
        let units = super::symbolic::work_of(caps);
        EngineStop {
            work: left.at_work.map(|seen| OverWork {
                units,
                seen,
                tried: false,
            }),
            memory: left.why.at_memory(),
        }
    }
}

impl OverWork {
    /// Whether explicit BFS cannot finish `ts` under `caps`, which cap such a run
    /// (`Caps::capped_over_work`): the engine counted more states of
    /// it than such a run ends at (`symbolic::Room::most_states`), or a run under
    /// `guard_capped` has stopped there (`tried`).
    pub fn past_bfs(&self, ts: &TransitionSystem, caps: Caps) -> bool {
        caps.capped_over_work && (self.tried || self.seen > ts.most_explicit(caps) as u128)
    }
}

impl TransitionSystem {
    /// The most states a run of this system under `caps` may hold for explicit BFS to finish it
    /// (`symbolic::Room::most_states`).
    pub fn most_explicit(&self, caps: Caps) -> usize {
        super::symbolic::Room::of(caps).most_states(self, !caps.stop_when_all_violated)
    }

    /// The explicit run of this system under `caps`, evaluating `checks`, once the symbolic
    /// engine left it to explicit BFS, where `engine` says. A cone the
    /// engine counted past what explicit BFS can finish (`OverWork::past_bfs`) runs under
    /// `guard_capped`, as one the cost guard stopped does, in place of running to the memory
    /// limit: it reports the violations it meets, and one those caps stop is not decided for
    /// want of work (`BfsStop::CannotFinish`). After a stop at the memory limit the run ends
    /// at the most states explicit BFS finishes a run at (`symbolic::bfs_states`), as at the
    /// memory limit (`Caps::states_past_memory`): the engine's stop does not say how many states
    /// the cone holds, and a run of small states may go on long within the limit.
    pub fn run_after_engine(self, caps: Caps, checks: Checks, engine: EngineStop) -> ComponentRun {
        let caps = Caps {
            states_past_memory: (engine.memory && caps.capped_over_work)
                .then(super::symbolic::bfs_states),
            ..caps
        };
        let Some(over) = engine.work else {
            return self.run_checking(caps, checks);
        };
        let capped = match over.past_bfs(&self, caps) {
            true => guard_capped(&self, caps),
            false => caps,
        };
        let mut run = self.run_checking(capped, checks);
        let past = capped != caps && run.past_room(capped, caps);
        run.engine = Some(After {
            units: over.units,
            capped: past.then_some(run.states.len()),
        });
        run
    }
}

/// How `ConePlan::decide` runs the engine.
#[derive(Clone, Copy)]
enum Engine {
    /// Under its cost guard.
    Guarded,
    /// Without it, as a cone explicit BFS cannot finish: its run under `guard_capped`
    /// stopped there.
    Unguarded,
    /// The same, after an explicit run stopped at the memory limit.
    MemoryLimit,
}

/// Whether `run` stopped at the memory limit.
pub(super) fn met_memory_limit(run: &ComponentRun) -> bool {
    matches!(stopped_at(run), Some(UndecidedWhy::MemoryCap(..)))
}

/// The caps explicit BFS runs `ts` under, `caps` being its own, when the symbolic engine's
/// cost guard stopped it before it counted the set, or its work budget past what explicit BFS
/// can finish (`TransitionSystem::run_after_engine`): they stop the run where explicit BFS
/// cannot finish it (`symbolic::Room::capped`), at the states it checks within minutes or at
/// half the room `--memory` leaves it, whichever comes first.
pub fn guard_capped(ts: &TransitionSystem, caps: Caps) -> Caps {
    let graph = !caps.stop_when_all_violated;
    super::symbolic::Room::of(caps).capped(ts, caps, graph)
}

/// The states of the run `TransitionSystem::run_capped` makes of a system too large to end.
const FIRST_STATES: usize = 10_000;

/// The explicit run of a system the engine's cost guard stopped (`TransitionSystem::run_capped`).
pub struct Capped<R> {
    pub run: R,
    /// The caps it ran under.
    pub caps: Caps,
    /// It stopped where explicit BFS cannot finish the system (`ComponentRun::past_room`).
    pub past: bool,
}

impl TransitionSystem {
    /// The explicit run of this system, whose own caps are `caps`, once the engine's cost
    /// guard stopped it: `run` under `guard_capped`. The engine counts states for a moment
    /// first. When they are already more than `guard_capped` lets a run hold, no run under
    /// those caps would end, and the one made stops at `FIRST_STATES` states.
    pub fn run_capped<R: Borrow<ComponentRun>>(
        &self,
        caps: Caps,
        run: impl FnOnce(Caps) -> R,
    ) -> Capped<R> {
        let mut capped = guard_capped(self, caps);
        if capped.states < caps.states && super::symbolic::holds_over(self, caps, capped.states) {
            capped.states = capped.states.min(FIRST_STATES);
        }
        let run = run(capped);
        let past = run.borrow().past_room(capped, caps);
        Capped {
            run,
            caps: capped,
            past,
        }
    }
}

impl ComponentRun {
    /// A trace or lift that failed its certificate invalidates the run, even if it
    /// reached the end or another check has a counterexample.
    pub fn check_fault(&self) -> Option<&Diag> {
        self.diags.iter().find(|d| {
            matches!(
                d.diag,
                StateDiag::LiftFault { .. } | StateDiag::TraceFault { .. }
            )
        })
    }

    /// Whether this run, under `capped` (`guard_capped`) where its own caps are `caps`,
    /// stopped where explicit BFS cannot finish it: at a state cap below `caps`', or at the
    /// memory limit of a room below `caps`' pool's, and not because the runs beside it held
    /// the rest. Its cone then goes back to the symbolic engine without the cost guard. A run
    /// that ends, or stops for any other reason, is its cone's run. Under
    /// `RDRA_ISH_SYMBOLIC_STATS` it prints the `capped` line.
    pub fn past_room(&self, capped: Caps, caps: Caps) -> bool {
        let room = |c: Caps| c.memory.map(|p| p.room());
        let past = match stopped_at(self) {
            Some(UndecidedWhy::StateCap(at)) => capped.states < caps.states && at == capped.states,
            Some(UndecidedWhy::MemoryCap(..)) => {
                room(capped) < room(caps)
                    && (self.diags.iter()).any(|d| match &d.diag {
                        StateDiag::MemoryCapReached { held, .. } => {
                            room(capped).is_some_and(|r| held.bytes > r)
                        }
                        _ => false,
                    })
            }
            _ => false,
        };
        if super::symbolic::stats() {
            let mib = |c: Caps| room(c).map_or("none".into(), |r| (r >> 20).to_string());
            eprintln!(
                "symbolic: capped states={} room_mib={} ran={} past={past}",
                capped.states,
                mib(capped),
                self.states.len()
            );
        }
        past
    }
}

/// What the symbolic engine made of a safety cone the safety pass runs alone
/// (`TransitionSystem::decide_alone`).
pub enum Alone {
    /// The run decided from the set.
    Decided(Box<ComponentRun>),
    /// The engine's cost guard stopped it, or it found every check broken, where explicit BFS
    /// stops early. The cone runs explicitly under these caps
    /// (`guard_capped`); a run they stop (`ComponentRun::past_room`) is dropped, and the cone
    /// goes to `TransitionSystem::decide_past_room`.
    Capped(Caps),
    /// The cone runs explicitly, after where the engine stopped
    /// (`TransitionSystem::run_after_engine`).
    Explicit(EngineStop),
}

impl TransitionSystem {
    /// This system, a safety cone of `whole` with `targets`, ids of `whole`, decided from the
    /// symbolic engine's set, or why the cone runs explicitly. `caps` are those of the run
    /// explicit BFS would make, which stops once every check fails unless a later pass reads it.
    /// The run is complete, evaluates every check, carries each broken check's violation with
    /// the engine's trace and the `VacuousRule` of each vacuous one of `targets`, and stores no
    /// graph (`ComponentRun::from_set`).
    pub fn decide_alone(&self, whole: &TransitionSystem, caps: Caps, targets: &[Target]) -> Alone {
        if !super::symbolic::enabled() {
            return Alone::Explicit(EngineStop::default());
        }
        match super::symbolic::decide(whole, self, caps, &Checks::All, targets, true) {
            Ok(decided) => Alone::Decided(Box::new(ComponentRun::from_set(
                self.clone(),
                Checks::All,
                decided.count,
                decided.store,
                decided.diags,
                decided.vacuous,
            ))),
            Err(left) if left.why.cost() || left.why.all_broken() => {
                Alone::Capped(guard_capped(self, caps))
            }
            Err(left) => Alone::Explicit(EngineStop::of(left, caps)),
        }
    }

    /// This system, a safety cone whose run under `Alone::Capped` stopped where explicit BFS
    /// cannot finish it, decided from the symbolic engine's set without the cost guard, at any
    /// count within `caps`' state cap: the checks that are broken carry the engine's traces in
    /// the run's `diags`, and the vacuous ones their `VacuousRule`, as a complete explicit
    /// run's would (docs/design/symbolic-engine.md, stage 4). The run is complete, evaluates
    /// every check, and stores no graph. Otherwise `Err`, and the cone runs explicitly under
    /// its own caps.
    ///
    /// With `memory`, the capped run alone stopped at the memory limit of the pass's pool:
    /// the engine decides the cone the same way (`symbolic::decide_at_memory_limit`).
    pub fn decide_past_room(
        &self,
        whole: &TransitionSystem,
        caps: Caps,
        targets: &[Target],
        memory: bool,
    ) -> Result<ComponentRun, EngineStop> {
        let caps = Caps {
            stop_when_all_violated: false,
            ..caps
        };
        let checks = &Checks::All;
        let decided = match memory {
            true => super::symbolic::decide_at_memory_limit(whole, self, caps, checks, targets),
            false => super::symbolic::decide(whole, self, caps, checks, targets, false),
        };
        let decided = decided.map_err(|left| EngineStop::of(left, caps))?;
        Ok(ComponentRun::from_set(
            self.clone(),
            Checks::All,
            decided.count,
            decided.store,
            decided.diags,
            decided.vacuous,
        ))
    }
}

/// What the runs side by side gave a cone: its own run and what it met on the way, or the
/// index of the earlier cone with its plan, and the plan.
enum Ran {
    Own(Arc<ComponentRun>, Option<FromSet>, Watched),
    Twin(usize, Box<ConePlan>),
}

/// The twin of a run a cone took from an earlier cone with its plan (`run_cones`): the
/// cone's own plan, explored afresh without a pool, is the same graph with the same
/// findings, evaluated on the same checks.
#[cfg(feature = "shadow")]
fn shadow_shared_cone(plan: &ConePlan, shared: &ComponentRun) {
    let fresh = ConePlan {
        caps: Caps {
            memory: None,
            ..plan.caps
        },
        ..plan.clone()
    }
    .explicit(EngineStop::default());
    assert!(
        fresh.complete && fresh.same_graph(shared) && fresh.checks() == shared.checks(),
        "shadow: run_cones: the run of an earlier cone with an equal plan ({} states, {} moves) is not a fresh run of this cone's system over {:?} ({} states, {} moves, complete {})",
        shared.states.len(),
        shared.moves(),
        plan.system.entities.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        fresh.states.len(),
        fresh.moves(),
        fresh.complete,
    );
    crate::shadow::compared(crate::shadow::Twin::SharedCone);
}

pub struct TargetExploration {
    pub cones: Vec<ConeRun>,
    /// Each target and the index of the cone run that answers it.
    pub targets: Vec<(Target, usize)>,
    verdicts: Vec<Diag>,
    undecided: Vec<Undecided>,
    tally: Tally,
}

/// What the entity cones decided, counted for a summary line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Distinct cones the entity targets ran on.
    pub entity_cones: usize,
    /// Columns with a state model.
    pub state_models: usize,
    /// States of those models some reachable state holds.
    pub witnessed: usize,
    /// States of those models an instance can get stuck at, the ones at the bound included.
    pub deadlocks: usize,
    /// Actions no cone that keeps them runs.
    pub never_run: usize,
}

/// A progress finding a run neither confirmed nor ruled out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undecided {
    pub subject: Subject,
    /// The entity or the `can_reach` property whose cone stopped; `None` when the scope, not
    /// a cone, left it open.
    pub cone: Option<String>,
    pub why: UndecidedWhy,
}

/// What an undecided finding is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// Whether a state of a state model is reachable.
    State {
        entity: String,
        column: String,
        value: String,
    },
    /// Whether an action can run.
    Runs { action: String },
    /// Whether an action that runs can take one of its `.when` arms.
    Arm {
        action: String,
        column: String,
        from: String,
        to: String,
    },
    /// Whether an action that runs can pick one of its `.when` values of a `chooses`.
    Choice {
        action: String,
        column: String,
        value: String,
    },
    /// Whether an instance can get stuck at a state of a state model.
    Deadlock {
        entity: String,
        column: String,
        value: String,
    },
    /// Whether a `can_reach` property holds.
    Reach { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndecidedWhy {
    /// The entity's cone stopped at this many states.
    StateCap(usize),
    /// The entity's cone stopped at this many patterns of one entity.
    PatternCap(usize),
    /// The entity's cone reached the memory limit; the str says how to raise it.
    MemoryCap(MemorySize, &'static str),
    /// The entity's cone passed its deadline (`Caps::until`), as the language server's
    /// background check sets one.
    TimeBudget,
    /// The symbolic engine stopped at its work budget on the entity's cone, and explicit BFS
    /// did not finish it.
    WorkBudget(WorkStop),
    /// `--buc` leaves use cases out, so what they would reach or enable is not ruled out.
    Scope,
    /// `--entity` explores no cone that keeps the action.
    Unselected,
}

impl fmt::Display for Undecided {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.subject {
            Subject::State {
                entity,
                column,
                value,
            } => write!(f, "state {entity}.{column} = {value} is not decided: ")?,
            Subject::Runs { action } => write!(f, "whether {action} can run is not decided: ")?,
            Subject::Arm {
                action,
                column,
                from,
                to,
            } => write!(
                f,
                "whether {action} can take {column} {from} -> {to} is not decided: "
            )?,
            Subject::Choice {
                action,
                column,
                value,
            } => write!(
                f,
                "whether {action} can choose {column} = {value} is not decided: "
            )?,
            Subject::Deadlock {
                entity,
                column,
                value,
            } => write!(
                f,
                "whether some {entity} can get stuck at {column} = {value} is not decided: "
            )?,
            Subject::Reach { name } => write!(f, "can_reach {name} is not decided: ")?,
        }
        let cone = self.cone.as_deref().unwrap_or("its");
        match self.why {
            UndecidedWhy::StateCap(cap) if cap >= MOST_STATES => write!(
                f,
                "the {cone} cone stopped at {cap} states, the most one run numbers"
            ),
            UndecidedWhy::StateCap(cap) => {
                write!(f, "the {cone} cone stopped at the state cap ({cap} states)")
            }
            UndecidedWhy::PatternCap(cap) => write!(
                f,
                "the {cone} cone stopped at the pattern cap ({cap} patterns)"
            ),
            UndecidedWhy::MemoryCap(limit, raise) => write!(
                f,
                "the {cone} cone stopped at the memory limit ({limit}; raise it with {raise})"
            ),
            UndecidedWhy::TimeBudget => {
                write!(f, "the {cone} cone stopped at its time budget")
            }
            UndecidedWhy::WorkBudget(stop) => write!(f, "on the {cone} cone {stop}"),
            UndecidedWhy::Scope => write!(f, "--buc leaves use cases out of the run"),
            UndecidedWhy::Unselected => write!(f, "no cone of a selected entity keeps it"),
        }
    }
}

/// The cap, the limit, or the deadline a run stopped at, read off its diagnostics; `None` for
/// a run that did not stop.
fn stopped_at(run: &ComponentRun) -> Option<UndecidedWhy> {
    stopped_in(&run.diags)
}

/// `stopped_at` for a run with `diags`.
pub(super) fn stopped_in(diags: &[Diag]) -> Option<UndecidedWhy> {
    diags.iter().find_map(|d| d.diag.stopped_why())
}

/// Why a run that stopped left something undecided: where it stopped, and the symbolic
/// engine's work budget when that is a reason (`WorkStop`).
pub(super) fn undecided_at(run: &ComponentRun) -> Option<UndecidedWhy> {
    (run.work_stop().map(UndecidedWhy::WorkBudget)).or_else(|| stopped_at(run))
}

/// Whether a `shadow` build runs every entity cone up to symmetry as well, so that the
/// samples at small bounds reach the readers of the annotated quotient and their twin:
/// `RDRA_ISH_FORCE_ORBITS` under `--symmetry always`. A release build never does.
fn forced_entity_orbits(caps: Caps) -> bool {
    cfg!(feature = "shadow")
        && caps.entity_orbits
        && std::env::var_os("RDRA_ISH_FORCE_ORBITS").is_some()
}

/// What `entity_findings` reads of an entity cone's graph (`read_entity`).
#[derive(Clone)]
struct EntityRead {
    findings: StateModelFindings,
    why: Option<UndecidedWhy>,
}

/// The distinct cones of a set of targets, each with the targets it answers.
type Groups = Vec<(Cone, Vec<Target>)>;

/// By cone: the findings of a released cone on each of its entities, read before its release.
type Reads = HashMap<usize, Vec<(EntId, EntityRead)>>;

/// What the entity cones that keep one action say about it.
#[derive(Default)]
struct RunsSoFar {
    /// Some explored entity cone keeps the action.
    kept: bool,
    fired: bool,
    /// The first complete cone's `NeverRuns`.
    never: Option<StateDiag>,
    /// The first capped cone: its entity and its cap.
    capped: Option<(String, UndecidedWhy)>,
    /// Each `.when` arm of the action, by its `transitions` site.
    arms: Vec<ArmSoFar>,
}

/// What the entity cones that keep an action say about one of its `.when` arms.
struct ArmSoFar {
    site: Site,
    subject: Subject,
    /// Some cone took it.
    taken: bool,
    /// The first complete cone's `ArmNeverTaken`.
    never: Option<StateDiag>,
    /// The first capped cone that did not take it: its entity and its cap.
    capped: Option<(String, UndecidedWhy)>,
}

impl TransitionSystem {
    /// Explores each target on its cone; targets with the same cone share one run.
    pub fn explore_targets(&self, targets: &[Target], caps: Caps) -> TargetExploration {
        self.explore_targets_with(targets, caps, None, &[], false)
    }

    /// `explore_targets` with each cone reduced by its independent sub-lifecycle
    /// (`TransitionSystem::reduced`), as `verify` explores.
    pub fn explore_targets_reduced(&self, targets: &[Target], caps: Caps) -> TargetExploration {
        self.explore_targets_reduced_in(targets, caps, &QuotientCache::new(), &[])
    }

    /// A single check's reduced run before `verdict` replaces a candidate with the
    /// diagnostics of its event recheck. Bound escalation needs the typed verdict of
    /// `recheck_on` with both events and slots, and the cone that decided it.
    pub fn explore_check_reduced(&self, target: Target, caps: Caps) -> ConeRun {
        debug_assert!(self.check_name(target).is_some());
        let groups = vec![(self.target_cone(target), vec![target])];
        self.run_cones(groups, caps, Some(&QuotientCache::new()), &[], true)
            .0
            .pop()
            .expect("one check has one cone")
    }

    /// `explore_targets_reduced`, sharing quotients through `cache` with the other cones
    /// reduced in it. A cone whose system is one of `every_check` evaluates every check its
    /// system holds, whatever its targets read, so that a caller can decide on its run the
    /// targets of a later pass that runs that system (#209): `verify`'s safety and property
    /// cones. Under a memory limit, a cone of entity targets alone that stops is released
    /// once its findings are read (`ComponentRun::release`): the caller reads no stopped
    /// entity cone's graph, and the cones after it run in the room it held.
    pub fn explore_targets_reduced_in(
        &self,
        targets: &[Target],
        caps: Caps,
        cache: &QuotientCache,
        every_check: &[&TransitionSystem],
    ) -> TargetExploration {
        self.explore_targets_with(targets, caps, Some(cache), every_check, true)
    }

    /// `reduce` holds the quotients the cones are reduced with; `None` leaves them whole.
    /// `release` releases a stopped cone of entity targets alone under a memory limit once
    /// its findings are read (`explore_targets_reduced_in`).
    pub(super) fn explore_targets_with(
        &self,
        targets: &[Target],
        caps: Caps,
        reduce: Option<&QuotientCache>,
        every_check: &[&TransitionSystem],
        release: bool,
    ) -> TargetExploration {
        let (groups, answered) = self.group_by_cone(targets);
        let (cones, reads) = self.run_cones(groups, caps, reduce, every_check, release);
        let mut out = TargetExploration {
            cones: Vec::new(),
            targets: Vec::new(),
            verdicts: Vec::new(),
            undecided: Vec::new(),
            tally: Tally::default(),
        };
        let runs = self.answer_targets(&answered, &cones, &reads, caps, &mut out);
        out.cones = cones;
        self.judge_actions(runs, &mut out);
        out.targets = answered;
        out
    }

    /// The distinct cones of `targets` in the order first met, each with the targets it
    /// answers, and each target with the index of its cone.
    fn group_by_cone(&self, targets: &[Target]) -> (Groups, Vec<(Target, usize)>) {
        let mut groups: Groups = Vec::new();
        let mut index: HashMap<Cone, usize> = HashMap::new();
        let mut answered = Vec::new();
        for &target in targets {
            let cone = self.target_cone(target);
            let at = *index.entry(cone.clone()).or_insert_with(|| {
                groups.push((cone.clone(), Vec::new()));
                groups.len() - 1
            });
            groups[at].1.push(target);
            answered.push((target, at));
        }
        (groups, answered)
    }

    /// What one cone and the targets it answers (`shared`) run: a system of its own, the caps
    /// and the checks.
    fn plan_cone(
        &self,
        cone: &Cone,
        shared: &[Target],
        caps: Caps,
        reduce: Option<&QuotientCache>,
        every_check: &[&TransitionSystem],
    ) -> ConePlan {
        // Only an entity target's view reads the patterns (`entity_views`), so a cone of
        // other targets gathers none and the pattern cap does not stop it (#251).
        let caps = match shared.iter().any(|t| matches!(t, Target::Entity(_))) {
            true => caps,
            false => caps.without_views(),
        };
        // A reduction keeps what LTL reads, not `AG EF`: a `can_reach` cone stays whole.
        let reach = shared.iter().any(|t| matches!(t, Target::Reach(_)));
        let system = match reduce.filter(|_| !reach) {
            Some(cache) => {
                let seeds = shared.iter().map(|t| self.target_seed(*t));
                self.reduced_cone_in(cone, seeds, caps, cache)
            }
            None => self.restrict_to(&cone.vars, &cone.keep),
        };
        // A cone of checks alone is decided once each has failed, which reads every check
        // its system holds; an entity target or a `can_reach` reads the whole graph, and
        // nothing reads the checks of such a cone but its own check targets, and the
        // caller's later pass when the system is one of `every_check`.
        let checks = shared
            .iter()
            .all(|t| matches!(t, Target::Invariant(_) | Target::AfterAssert(_)));
        let (caps, checks) = match (checks, every_check.contains(&&system)) {
            (true, _) => (caps.until_all_violated(), Checks::All),
            (false, true) => (caps, Checks::All),
            (false, false) => (caps, self.checks_of(shared)),
        };
        ConePlan {
            system,
            caps,
            checks,
        }
    }

    /// Each cone's run, in cone order, and by cone the findings of a cone released under
    /// `release`, read before its release. A cone whose plan equals an earlier cone's
    /// (`ConePlan`) takes that cone's run when it is one its own run would be.
    fn run_cones(
        &self,
        groups: Groups,
        caps: Caps,
        reduce: Option<&QuotientCache>,
        every_check: &[&TransitionSystem],
        release: bool,
    ) -> (Vec<ConeRun>, Reads) {
        let plan = |cone: &Cone, shared: &[Target], caps: Caps| {
            self.plan_cone(cone, shared, caps, reduce, every_check)
        };
        // Each cone is planned on its own system, so the cones are planned side by side.
        let planned = in_parallel(groups, jobs(), |(cone, shared)| {
            let (plan, seen) = watch(|| plan(&cone, &shared, caps));
            (cone, shared, plan, seen)
        });
        // Distinct cones can reduce to one system (#296): such a cone is explored once.
        let twins: Vec<Option<usize>> = (0..planned.len())
            .map(|i| (0..i).find(|&j| planned[j].2 == planned[i].2))
            .collect();
        // By cone, the targets its run answers: its own, and those of each cone that may take
        // the run as its twin. The value classes of a cone hold the findings of each.
        let readers: Vec<Vec<Target>> = (0..planned.len())
            .map(|at| {
                let taken = (0..planned.len()).filter(|&i| i == at || twins[i] == Some(at));
                taken.flat_map(|i| planned[i].1.iter().copied()).collect()
            })
            .collect();
        // A run a later pass takes for a check cone (`every_check`) is of the cone itself.
        let classes = |at: usize, cone: &Cone, plan: &ConePlan| {
            let cache = reduce.filter(|_| !every_check.contains(&&plan.system))?;
            self.entity_classes(cone, &readers[at], plan.caps, cache)
        };
        let run_plan = |at: usize, cone: &Cone, shared: &[Target], plan: ConePlan| {
            #[cfg(feature = "shadow")]
            let own = plan.clone();
            let explored = plan.run(self, shared, |plan| classes(at, cone, plan));
            #[cfg(feature = "shadow")]
            self.entity_classes_twin(cone, &readers[at], &own.system, own.caps, &explored.run);
            explored
        };
        // The cones with a plan of their own run side by side; the runs come back in cone
        // order, and each is what it is alone.
        let ran = in_parallel(
            planned
                .into_iter()
                .zip(twins.iter().copied())
                .enumerate()
                .collect(),
            jobs(),
            |(at, ((cone, shared, plan, planning), twin))| {
                let ran = match twin {
                    Some(first) => Ran::Twin(first, Box::new(plan)),
                    None => {
                        let (explored, seen) = watch(|| run_plan(at, &cone, &shared, plan));
                        Ran::Own(Arc::new(explored.run), explored.set, seen)
                    }
                };
                (cone, shared, ran, planning)
            },
        );
        // Under a memory limit the result is the one of the cones run one at a time in cone
        // order, each with the room the results before it leave. A cone whose run side by
        // side met a fuller pool, or reached past that room, runs again alone with it.
        // A crowded run is dropped before the first run again, so that what the runs hold
        // stays near the limit. A stopped cone of entity targets alone leaves no result
        // under `release`: its findings are read at once, and its run is released
        // (`ComponentRun::release`), so the cones after it have the room it held.
        let mut held = 0u64;
        let mut cones: Vec<ConeRun> = Vec::with_capacity(ran.len());
        // By cone: the peak of the run side by side it took, `None` when it ran again.
        let mut took: Vec<Option<u64>> = Vec::with_capacity(ran.len());
        // By cone: the findings of a released cone, read before its release.
        let mut reads: Reads = HashMap::new();
        for (cone, shared, ran, planning) in ran {
            // The run side by side, and the most bytes planning and running it took.
            let (run, peak, own) = match ran {
                Ran::Own(run, set, seen) => {
                    let run = (!planning.crowded && !seen.crowded).then_some((run, set));
                    (run, planning.peak.max(seen.peak), Some(seen.peak))
                }
                // The first cone's run is the run of this cone's system, caps and checks,
                // when it is the one side by side and complete: a run that stopped may have
                // been released, and is not one to share. A run decided from the symbolic
                // engine's set read the first cone's targets alone, so it is not shared.
                Ran::Twin(first, _plan) => {
                    let run = (took[first].filter(|_| !planning.crowded))
                        .filter(|_| cones[first].run.complete)
                        .filter(|_| !cones[first].run.decided_from_set())
                        .map(|peak| (Arc::clone(&cones[first].run), peak));
                    #[cfg(feature = "shadow")]
                    if let Some((run, _)) = run.as_ref().filter(|r| r.0.system == _plan.system) {
                        // A run on value classes was held to this cone's targets when it ran.
                        shadow_shared_cone(&_plan, run);
                    }
                    let peak = run
                        .as_ref()
                        .map_or(planning.peak, |r| planning.peak.max(r.1));
                    (run.map(|r| (r.0, None)), peak, None)
                }
            };
            let explore = |caps: Caps| {
                let explored = run_plan(cones.len(), &cone, &shared, plan(&cone, &shared, caps));
                (Arc::new(explored.run), explored.set)
            };
            // Whether the cone took the run side by side.
            let ((run, set), side) = match (caps.memory, run) {
                (None, Some(run)) => (run, true),
                (Some(pool), run) => {
                    let room = pool.room().saturating_sub(held);
                    match run.filter(|_| peak <= room) {
                        Some(run) => (run, true),
                        None => (explore(caps.charged_to(pool.with_room(room))), false),
                    }
                }
                // Only a run charged to a pool is crowded: the first cone of this one's plan
                // stopped, and this one runs on its own.
                (None, None) => (explore(caps), false),
            };
            took.push(own.filter(|_| side));
            if let Some(set) = set {
                // The trace of a deadlock the engine found, as `read_entity` annotates one.
                let mut read = set.reads;
                for (_, r) in &mut read {
                    for d in &mut r.findings.deadlocks {
                        if let Progress::Stuck { diag, .. } = &mut d.progress {
                            if let Some(trace) = diag.trace_mut() {
                                self.annotate(&cone, trace);
                            }
                        }
                    }
                }
                reads.insert(cones.len(), read);
            }
            let mut cone = ConeRun { cone, run };
            let entities: Option<Vec<EntId>> = (shared.iter())
                .map(|t| match t {
                    Target::Entity(e) => Some(*e),
                    _ => None,
                })
                .collect();
            // A run a cone shares with an earlier one counts in `held` again, as the run of
            // its own would: the room each cone after it runs in is the one it had before.
            match (entities, caps.memory) {
                (Some(entities), Some(pool)) if release && !cone.run.complete => {
                    let read = self.read_and_release(&mut cone, &entities, caps, pool, held);
                    reads.insert(cones.len(), read);
                }
                (Some(entities), _) if forced_entity_orbits(caps) && cone.run.complete => {
                    // A `shadow` build's twin of the run above, on a cone its plain run
                    // decides: the findings on the pairs are held to that run's.
                    if cone.run.system.has_instance_symmetry() {
                        let orbits = cone.run.system.clone().run_annotated_orbits(caps);
                        for &e in &entities {
                            self.read_orbits(e, &cone.cone, &orbits);
                        }
                    }
                    held += cone.run.kept;
                }
                _ => held += cone.run.kept,
            }
            cones.push(cone);
        }
        (cones, reads)
    }

    /// The findings of each of `entities` on `cone`, a stopped cone of entity targets alone
    /// charged to `pool`, read before its run is released. `held` is what the results before
    /// it hold of the pool.
    fn read_and_release(
        &self,
        cone: &mut ConeRun,
        entities: &[EntId],
        caps: Caps,
        pool: &'static MemoryPool,
        held: u64,
    ) -> Vec<(EntId, EntityRead)> {
        // Or where it would have gone on to the limit but for the engine's count.
        let memory = met_memory_limit(&cone.run)
            || (cone.run.work_stop()).is_some_and(|stop| stop.cannot_finish());
        let mut read: Vec<(EntId, EntityRead)> = (entities.iter())
            .map(|&e| (e, self.read_entity(e, cone)))
            .collect();
        let plain = cone.run.states.len();
        Arc::get_mut(&mut cone.run)
            .expect("a stopped cone's run is its own")
            .release();
        // Under `--symmetry always` the cone runs again up to symmetry in the
        // room its plain run held, and a run that completes decides its findings.
        // A cone whose plain run left nothing open keeps that run's findings.
        let open = read.iter().any(|(_, r)| !r.findings.decided());
        let mut up = None;
        if caps.entity_orbits && memory && open && cone.run.system.has_instance_symmetry() {
            let room = pool.room().saturating_sub(held);
            let orbits = (cone.run.system.clone())
                .run_annotated_orbits(caps.charged_to(pool.with_room(room)));
            up = Some((orbits.orbits(), orbits.estimate(), orbits.complete()));
            if orbits.complete() {
                read = (entities.iter())
                    .map(|&e| (e, self.read_orbits(e, &cone.cone, &orbits)))
                    .collect();
            }
        }
        if caps.entity_orbits && std::env::var_os("RDRA_ISH_SYMMETRY_STATS").is_some() {
            let names: Vec<&str> = entities
                .iter()
                .map(|&e| self.entity(e).id.as_str())
                .collect();
            eprintln!(
                "symmetry: entity {}: the plain run stopped at {plain} states; {}",
                names.join(", "),
                match up {
                    Some((n, about, done)) => format!(
                        "up to symmetry, {n} orbits, about {about} states, {}",
                        if done { "complete" } else { "stopped" }
                    ),
                    None => "not run again up to symmetry".to_string(),
                }
            );
        }
        read
    }

    /// Answers each target on its cone into `out`: an entity target's findings, a `can_reach`
    /// its cap left open, or a check's verdict. Returns what the entity cones say about each
    /// action, and counts them in `out.tally`.
    fn answer_targets(
        &self,
        answered: &[(Target, usize)],
        cones: &[ConeRun],
        reads: &Reads,
        caps: Caps,
        out: &mut TargetExploration,
    ) -> Vec<RunsSoFar> {
        let mut runs: Vec<RunsSoFar> = self.actions.iter().map(|_| RunsSoFar::default()).collect();
        let mut entity_cones = Vec::new();
        for &(target, at) in answered {
            match target {
                Target::Entity(e) => {
                    if !entity_cones.contains(&at) {
                        entity_cones.push(at);
                    }
                    let read = match reads.get(&at) {
                        Some(read) => (read.iter().find(|(x, _)| *x == e))
                            .expect("a released cone's findings were read for each of its targets")
                            .1
                            .clone(),
                        None => self.read_entity(e, &cones[at]),
                    };
                    let system = &cones[at].run.system;
                    self.entity_findings(e, read, system, out, &mut runs);
                }
                // A state the cap left unexpanded has no edges, so it would look stuck: only a
                // complete graph decides a `can_reach`.
                Target::Reach(i) if !cones[at].run.complete => {
                    let name = self.reach[i].name.clone();
                    out.undecided.push(Undecided {
                        subject: Subject::Reach { name: name.clone() },
                        cone: Some(name),
                        why: undecided_at(&cones[at].run)
                            .expect("an incomplete run stopped at a cap"),
                    });
                }
                _ => out.verdicts.extend(self.verdict(target, &cones[at], caps)),
            }
        }
        out.tally.entity_cones = entity_cones.len();
        runs
    }

    /// Whether each action runs, and takes each `.when` arm, from what the entity cones say
    /// (`runs`), into `out`. Judged on entity cones only: a run of other targets alone
    /// (verify's `can_reach` cones) judges none.
    fn judge_actions(&self, runs: Vec<RunsSoFar>, out: &mut TargetExploration) {
        let judged = match out.tally.entity_cones == 0 {
            true => Vec::new(),
            false => self.merge_variants(runs, &mut out.verdicts, &mut out.undecided),
        };
        for (i, r) in judged {
            if r.fired {
                for arm in r.arms.into_iter().filter(|a| !a.taken) {
                    if let Some(diag) = arm.never {
                        let entities = self.written_entities(i);
                        out.verdicts.push(Diag { entities, diag });
                    } else if let Some((cone, why)) = arm.capped {
                        out.undecided.push(Undecided {
                            subject: arm.subject,
                            cone: Some(cone),
                            why,
                        });
                    }
                }
                continue;
            }
            if let Some(diag) = r.never {
                let entities = self.written_entities(i);
                out.verdicts.push(Diag { entities, diag });
                out.tally.never_run += 1;
            } else if let Some((cone, why)) = r.capped {
                out.undecided.push(Undecided {
                    subject: Subject::Runs {
                        action: self.actions[i].name.clone(),
                    },
                    cone: Some(cone),
                    why,
                });
            } else if !r.kept && self.judged_by_entity_cones(i) {
                out.undecided.push(Undecided {
                    subject: Subject::Runs {
                        action: self.actions[i].name.clone(),
                    },
                    cone: None,
                    why: UndecidedWhy::Unselected,
                });
            }
        }
    }

    /// The invariants and after-asserts among `targets`, by name: what a run of their cone
    /// reads of its checks.
    fn checks_of(&self, targets: &[Target]) -> Checks {
        Checks::Named(
            targets
                .iter()
                .filter_map(|t| self.check_name(*t))
                .map(str::to_string)
                .collect(),
        )
    }

    /// The name of an invariant or an after-assert target: the name a run evaluates it by.
    pub(super) fn check_name(&self, target: Target) -> Option<&str> {
        match target {
            Target::Invariant(i) => Some(&self.invariants[i].name),
            Target::AfterAssert(i) => Some(&self.after[i].name),
            Target::Entity(_) | Target::Reach(_) => None,
        }
    }

    /// The entities action `i` writes.
    fn written_entities(&self, i: usize) -> Vec<EntityKey> {
        self.actions[i]
            .params
            .iter()
            .filter(|p| p.role.is_written())
            .map(|p| self.entity(p.entity).key)
            .collect()
    }

    /// The `<UC>_by_<Ev>` variants of one use case step are one use case to the findings: it
    /// runs when any variant runs and takes an arm when any variant takes it, and a `NeverRuns`
    /// or an arm finding carries the use case's name. A variant that a complete cone shows
    /// never runs while another ran is a `TriggerNeverRuns` info; one that only capped cones
    /// keep is undecided under its own name. Returns each action's index with what is reported
    /// under it: a group of variants under its first.
    fn merge_variants(
        &self,
        runs: Vec<RunsSoFar>,
        verdicts: &mut Vec<Diag>,
        undecided: &mut Vec<Undecided>,
    ) -> Vec<(usize, RunsSoFar)> {
        let step_of = |i: usize| match self.actions[i].origin {
            ActionOrigin::UseCase { uc, step, .. } => Some((uc, step)),
            ActionOrigin::Clock => None,
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (i, a) in self.actions.iter().enumerate() {
            let ActionOrigin::UseCase {
                trigger: Some(_), ..
            } = a.origin
            else {
                continue;
            };
            match groups.iter_mut().find(|g| step_of(g[0]) == step_of(i)) {
                Some(g) => g.push(i),
                None => groups.push(vec![i]),
            }
        }
        let mut runs: Vec<Option<RunsSoFar>> = runs.into_iter().map(Some).collect();
        for g in groups {
            let (name, _) = self.variant_of(g[0]);
            let rename = |d: &mut StateDiag| match d {
                StateDiag::NeverRuns { action, .. }
                | StateDiag::ArmNeverTaken { action, .. }
                | StateDiag::ValueNeverChosen { action, .. } => *action = name.clone(),
                _ => {}
            };
            let mut merged = RunsSoFar::default();
            let any_fired = g.iter().any(|&i| runs[i].as_ref().is_some_and(|r| r.fired));
            for &i in &g {
                let r = runs[i].take().expect("a variant is merged once");
                if any_fired && !r.fired && r.never.is_none() {
                    if let Some((cone, why)) = &r.capped {
                        undecided.push(Undecided {
                            subject: Subject::Runs {
                                action: self.actions[i].name.clone(),
                            },
                            cone: Some(cone.clone()),
                            why: *why,
                        });
                    }
                } else if any_fired && !r.fired {
                    let action = &self.actions[i];
                    verdicts.push(Diag {
                        entities: action
                            .params
                            .iter()
                            .filter(|p| p.role.is_written())
                            .map(|p| self.entity(p.entity).key)
                            .collect(),
                        diag: StateDiag::TriggerNeverRuns {
                            usecase: name.clone(),
                            event: self.variant_of(i).1,
                            site: action.site.clone(),
                        },
                    });
                }
                merged.kept |= r.kept;
                merged.fired |= r.fired;
                merged.never = merged.never.or(r.never);
                merged.capped = merged.capped.or(r.capped);
                for arm in r.arms {
                    match merged.arms.iter_mut().find(|a| a.site == arm.site) {
                        Some(m) => {
                            m.taken |= arm.taken;
                            m.never = m.never.take().or(arm.never);
                            m.capped = m.capped.take().or(arm.capped);
                        }
                        None => merged.arms.push(arm),
                    }
                }
            }
            if let Some(d) = &mut merged.never {
                rename(d);
            }
            for arm in &mut merged.arms {
                if let Some(d) = &mut arm.never {
                    rename(d);
                }
                match &mut arm.subject {
                    Subject::Arm { action, .. } | Subject::Choice { action, .. } => {
                        *action = name.clone();
                    }
                    _ => {}
                }
            }
            runs[g[0]] = Some(merged);
        }
        runs.into_iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, r?)))
            .collect()
    }

    /// The use case step's name and the event id of a variant `<step>_by_<Ev>`: the event is
    /// the one its mark guard reads.
    fn variant_of(&self, i: usize) -> (String, String) {
        let action = &self.actions[i];
        let ActionOrigin::UseCase {
            trigger: Some(event),
            ..
        } = action.origin
        else {
            unreachable!("a variant has a trigger")
        };
        let event = action
            .guards
            .iter()
            .find_map(|g| match (&g.why, &g.pred) {
                (GuardWhy::Raised { event: e }, Pred::Cmp(Term::Slot { var, .. }, _, _))
                    if *e == event =>
                {
                    match &self.var(*var).kind {
                        VarKind::Raised { event, .. } => Some(event.clone()),
                        _ => None,
                    }
                }
                _ => None,
            })
            .expect("a variant reads its event's mark");
        let name = action
            .name
            .strip_suffix(&format!("_by_{event}"))
            .expect("a variant is named <step>_by_<Ev>")
            .to_string();
        (name, event)
    }

    /// Whether the action can run is decided on the cones of the entities it binds other than
    /// as a parent, as `state_model_findings` does; the clock is not a use case.
    fn judged_by_entity_cones(&self, i: usize) -> bool {
        let action = &self.actions[i];
        matches!(action.origin, ActionOrigin::UseCase { .. })
            && action.params.iter().any(|p| p.role.is_written())
    }

    /// The id of the entity `key` in this (restricted) system.
    pub(crate) fn local_entity(&self, key: EntityKey) -> EntId {
        let at = self
            .entities()
            .iter()
            .position(|d| d.key == key)
            .expect("an entity is in its own cone");
        EntId::at(at)
    }

    /// What `entity_findings` reads of the graph of `e`'s cone: the state-model findings,
    /// each deadlock with its trace, and the cap a stopped run met. Nothing else reads the
    /// graph, so a stopped cone of the entity pass is released once this is read
    /// (`ComponentRun::release`).
    fn read_entity(&self, e: EntId, cone: &ConeRun) -> EntityRead {
        let run: &ComponentRun = &cone.run;
        debug_assert!(!run.checks_failed, "an entity cone runs to the end");
        let local = run.system.local_entity(self.entity(e).key);
        let mut findings = run.system.state_model_findings(local, &run.graph());
        for d in &mut findings.deadlocks {
            if let Progress::Stuck { at, diag } = &mut d.progress {
                // A trace that fails to replay or lift is a fault in the deadlock's place.
                match run.trace_to(*at) {
                    Ok(found) => {
                        if let Some(trace) = diag.trace_mut() {
                            *trace = found;
                            self.annotate(&cone.cone, trace);
                        }
                    }
                    Err(e) => {
                        **diag = StateDiag::TraceFault {
                            name: diag.name(&[]),
                            fault: crate::lifecycle::LassoFault::Replay(e),
                        };
                    }
                }
            }
        }
        EntityRead {
            findings,
            why: undecided_at(run),
        }
    }

    /// `read_entity` on `orbits`, a complete run of the cone's system up to instance symmetry
    /// that keeps its edges' permutations (`OrbitRun::state_model_findings`).
    fn read_orbits(&self, e: EntId, cone: &Cone, orbits: &OrbitRun) -> EntityRead {
        debug_assert!(
            orbits.complete(),
            "only a complete run decides a cone's findings"
        );
        let local = orbits.system().local_entity(self.entity(e).key);
        let mut findings = orbits.state_model_findings(local);
        for d in &mut findings.deadlocks {
            if let Progress::Stuck { diag, .. } = &mut d.progress {
                if let Some(trace) = diag.trace_mut() {
                    self.annotate(cone, trace);
                }
            }
        }
        EntityRead {
            findings,
            why: None,
        }
    }

    /// The `NoWitness` errors and `Deadlock`s of `e`'s state models that `read` found on its
    /// cone, a run of `system`, and what a capped cone leaves undecided; and into `runs`, by
    /// this system's action, what the cone says about each action it keeps.
    fn entity_findings(
        &self,
        e: EntId,
        read: EntityRead,
        system: &TransitionSystem,
        out: &mut TargetExploration,
        runs: &mut [RunsSoFar],
    ) {
        let decl = self.entity(e);
        let EntityRead { findings, why } = read;
        let capped = || why.expect("an incomplete run stopped at a cap");
        let mut models = Vec::new();
        for w in findings.witnesses {
            if !models.contains(&w.var) {
                models.push(w.var);
            }
            match w.witness {
                Witness::At(_) => out.tally.witnessed += 1,
                Witness::Missing(diag) => out.verdicts.push(Diag {
                    diag: *diag,
                    entities: vec![decl.key],
                }),
                Witness::NotDecided => out.undecided.push(Undecided {
                    subject: Subject::State {
                        entity: decl.id.clone(),
                        column: system.var_name(w.var),
                        value: AbstractValue::of(&system.var(w.var).domain, w.value).display(),
                    },
                    cone: Some(decl.id.clone()),
                    why: capped(),
                }),
            }
        }
        out.tally.state_models += models.len();
        for d in findings.deadlocks {
            match d.progress {
                Progress::Leaves => {}
                Progress::Stuck { diag, .. } => {
                    out.tally.deadlocks += 1;
                    out.verdicts.push(Diag {
                        diag: *diag,
                        entities: vec![decl.key],
                    });
                }
                Progress::NotDecided => out.undecided.push(Undecided {
                    subject: Subject::Deadlock {
                        entity: decl.id.clone(),
                        column: system.var_name(d.var),
                        value: system.value_text(d.var, d.value),
                    },
                    cone: Some(decl.id.clone()),
                    why: capped(),
                }),
            }
        }
        for a in findings.runs {
            let source = system.actions()[a.act.index()].source;
            let at = self
                .actions
                .iter()
                .position(|x| x.source == source)
                .expect("a cone action is an action of the system");
            let r = &mut runs[at];
            r.kept = true;
            match a.runs {
                Runs::Fired => r.fired = true,
                Runs::Never(diag) => {
                    r.never.get_or_insert(*diag);
                }
                Runs::NotDecided => {
                    r.capped.get_or_insert_with(|| (decl.id.clone(), capped()));
                }
            }
        }
        for arm in findings.arms {
            let action = &system.actions()[arm.act.index()];
            let (source, name) = (action.source, &action.name);
            let at = self
                .actions
                .iter()
                .position(|x| x.source == source)
                .expect("a cone action is an action of the system");
            let arms = &mut runs[at].arms;
            let i = match arms.iter().position(|a| a.site == arm.site) {
                Some(i) => i,
                None => {
                    arms.push(ArmSoFar {
                        site: arm.site.clone(),
                        subject: match &arm.from {
                            Some(from) => Subject::Arm {
                                action: name.clone(),
                                column: arm.column.clone(),
                                from: from.clone(),
                                to: arm.to.clone(),
                            },
                            None => Subject::Choice {
                                action: name.clone(),
                                column: arm.column.clone(),
                                value: arm.to.clone(),
                            },
                        },
                        taken: false,
                        never: None,
                        capped: None,
                    });
                    arms.len() - 1
                }
            };
            match arm.taken {
                Taken::Yes => arms[i].taken = true,
                Taken::Never(diag) => {
                    arms[i].never.get_or_insert(*diag);
                }
                Taken::NotDecided => {
                    arms[i]
                        .capped
                        .get_or_insert_with(|| (decl.id.clone(), capped()));
                }
                Taken::Moot => {}
            }
        }
    }

    /// The diagnostic is a violation of this invariant or assert.
    pub(super) fn reports(&self, target: Target, d: &StateDiag) -> bool {
        match (target, d) {
            (Target::Invariant(i), StateDiag::ConstraintViolated { name, .. }) => {
                *name == self.invariants[i].name
            }
            (Target::AfterAssert(i), StateDiag::AfterAssertViolated { site, .. }) => {
                *site == self.after[i].site
            }
            (Target::Invariant(i), StateDiag::LiftFault { name, .. }) => {
                *name == self.invariants[i].name
            }
            (Target::AfterAssert(i), StateDiag::LiftFault { site, .. }) => {
                *site == self.after[i].site
            }
            _ => false,
        }
    }

    /// What the target's own cone says about an invariant, assert, or `can_reach`: its
    /// violations, each trace marked when it creates more instances than the bound, and any
    /// cap that left the verdict of an invariant or an assert incomplete. A `can_reach` cone
    /// that stopped is undecided instead (`explore_targets_with`).
    fn verdict(&self, target: Target, cone: &ConeRun, caps: Caps) -> Vec<Diag> {
        let run: &ComponentRun = &cone.run;
        debug_assert!(
            !matches!(target, Target::Entity(_)),
            "an entity target has no verdict"
        );
        let entities = self.target_entities(target);
        if let Target::Reach(i) = target {
            assert!(run.complete, "a stopped can_reach cone is undecided");
            if run.decided_from_set() {
                let mut diag = run.reach_from_set(target);
                if let Some(trace) = diag.as_mut().and_then(StateDiag::trace_mut) {
                    self.annotate(&cone.cone, trace);
                }
                return diag
                    .map(|diag| Diag { entities, diag })
                    .into_iter()
                    .collect();
            }
            let local = run.system.local_reach(&self.reach[i].name);
            if let Some((at, mut diag)) = run.system.reach_failure(local, &run.graph()) {
                match run.trace_to(at) {
                    Ok(found) => {
                        if let Some(trace) = diag.trace_mut() {
                            *trace = found;
                        }
                    }
                    Err(e) => {
                        diag = StateDiag::TraceFault {
                            name: diag.name(&[]),
                            fault: crate::lifecycle::LassoFault::Replay(e),
                        };
                    }
                }
                return vec![Diag { entities, diag }];
            }
            return Vec::new();
        }
        crate::shadow_assert!(
            self.check_name(target)
                .is_some_and(|name| run.checks().reads(name)),
            "the run of a check's cone evaluates the check"
        );
        let found = run.diags.iter().find(|d| self.reports(target, &d.diag));
        let stops = run.diags.iter().filter(|d| d.diag.stopped_why().is_some());
        let stops = stops.map(|d| Diag {
            entities: entities.clone(),
            diag: d.diag.clone(),
        });
        let mut out: Vec<Diag> = Vec::new();
        match found.cloned().map(|mut d| {
            if let Some(trace) = d.diag.trace_mut() {
                self.annotate(&cone.cone, trace);
            }
            d
        }) {
            // A counterexample that runs a use case without its event may be no run of this
            // system: the check's exact cone decides it.
            Some(d) if !d.diag.trace().is_none_or(|t| t.vouched(false)) => {
                match self.recheck(target, false, caps) {
                    Recheck::Violated(d) | Recheck::Fault(d) => out.push(*d),
                    Recheck::Holds => {}
                    Recheck::Undecided(why, _) => out.extend(why.into_iter().map(|diag| Diag {
                        entities: entities.clone(),
                        diag,
                    })),
                }
                out.extend(self.vacuity(target, run));
                return out;
            }
            Some(d) => out.push(d),
            None => {}
        }
        out.extend(stops);
        out.extend(self.vacuity(target, run));
        out
    }

    /// The `VacuousRule` of an invariant or an after-assert on a run of its cone: the check
    /// holds there, the run is complete, and no reached state meets one of its premises.
    /// `run` explores the target's cone, reduced or not, at this system's bounds.
    pub fn vacuity(&self, target: Target, run: &impl StoredRun) -> Option<Diag> {
        // The symbolic engine reads the vacuity of a run it decides from its set, only where
        // explicit BFS cannot finish it (`symbolic::decide`).
        if run.decided_from_set() {
            return run.vacuous_from_set(target);
        }
        if !run.whole() {
            return None;
        }
        let (name, label, site, unmet) = match target {
            // A `can_reach` is a witness: one that holds has the state it asks for.
            Target::Entity(_) | Target::Reach(_) => return None,
            Target::Invariant(i) => {
                let inv = &self.invariants[i];
                (
                    &inv.name,
                    &inv.label,
                    &inv.site,
                    self.unmet_of_rule(inv, run)?,
                )
            }
            Target::AfterAssert(i) => {
                let a = &self.after[i];
                (&a.name, &a.label, &a.site, Self::unmet_of_assert(a, run)?)
            }
        };
        (!unmet.is_empty()).then(|| Diag {
            entities: self.target_entities(target),
            diag: StateDiag::VacuousRule {
                name: name.clone(),
                label: label.clone(),
                unmet,
                one_instance: self.most_slots() == 1,
                site: site.clone(),
            },
        })
    }

    /// The premises of `inv` no state of `run` meets; `None` when the rule is violated there
    /// or the cone does not hold it. When no state has the rows the rule ranges over, that
    /// alone is reported.
    fn unmet_of_rule(&self, inv: &Invariant, run: &impl StoredRun) -> Option<Vec<UnmetPremise>> {
        crate::shadow_assert!(
            run.evaluated().reads(&inv.name),
            "the run evaluates the rule"
        );
        let violated = run.diagnostics().iter().any(
            // A violation that did not lift (claim N16 of docs/theory/claims.md) says nothing
            // of the premises either.
            |d| matches!(&d.diag, StateDiag::ConstraintViolated { name, .. } | StateDiag::LiftFault { name, .. } if *name == inv.name),
        );
        if violated {
            return None;
        }
        // The cone's copy of the rule reads the cone's vars.
        let sys = run.system();
        let local = sys.invariants.iter().find(|x| x.name == inv.name)?;
        let met = |pred: &Pred| run.meets_some(&local.binders, pred);
        let unmet = |premise: &Premise| UnmetPremise::Rows {
            rows: TransitionSystem::premise_rows(inv.binders.len(), &premise.pred)
                .iter()
                .zip(&inv.binders)
                .filter(|(asked, _)| **asked)
                .map(|(_, e)| self.entity(*e).id.clone())
                .collect(),
            text: premise.text.clone(),
        };
        // A condition the build could not express is `False` and has its own error.
        let built = |p: &&Premise| !p.pred.nodes().any(|n| matches!(n, Pred::False));
        Some(match met(&Pred::True) {
            false if !local.premises.is_empty() => vec![unmet(&Premise::rows())],
            _ => local
                .premises
                .iter()
                .filter(built)
                .filter(|p| !met(&p.pred))
                .map(unmet)
                .collect(),
        })
    }

    /// The premises of the after-assert `a` no step of `run` meets; `None` when the assert
    /// is violated there or the cone does not hold it. The assert says something once its use
    /// case takes its last step and the step changes the state (a stuttering step is not
    /// checked, D17), into a state that has rows of the entities the step does not bind, when
    /// it reads any.
    fn unmet_of_assert(a: &AfterAssert, run: &impl StoredRun) -> Option<Vec<UnmetPremise>> {
        crate::shadow_assert!(
            run.evaluated().reads(&a.name),
            "the run evaluates the assert"
        );
        let violated = run.diagnostics().iter().any(
            |d| matches!(&d.diag, StateDiag::AfterAssertViolated { name, .. } | StateDiag::LiftFault { name, .. } if *name == a.name),
        );
        if violated {
            return None;
        }
        let sys = run.system();
        let local = sys.after.iter().find(|x| x.name == a.name)?;
        // Per step whose action some move takes: what those moves reached.
        let ran: Vec<(&AfterStep, Ends)> = local
            .steps
            .iter()
            .map(|step| (step, run.step_ends(step.act, &step.binders)))
            .filter(|(_, ends)| ends.ran)
            .collect();
        let usecase = a.anchor.clone();
        if ran.is_empty() {
            return Some(vec![UnmetPremise::NeverRuns { usecase }]);
        }
        // A stuttering step is not checked (D17), so an assert whose step never changes the
        // state is never evaluated, though the use case runs (claims N5, N18).
        let ran: Vec<(&AfterStep, bool)> = (ran.into_iter())
            .filter(|(_, ends)| ends.moved)
            .map(|(step, ends)| (step, ends.with_rows))
            .collect();
        if ran.is_empty() {
            return Some(vec![UnmetPremise::OnlyStutters { usecase }]);
        }
        let with_rows = ran.iter().any(|(_, with_rows)| *with_rows);
        Some(match with_rows {
            true => Vec::new(),
            false => {
                let rows = ran[0].0.binders.iter();
                let rows = rows.map(|e| sys.entity(*e).id.clone()).collect();
                vec![UnmetPremise::NoRowsAfter { usecase, rows }]
            }
        })
    }

    /// The `VacuousRule` of each temporal property, each on its own cone explored under
    /// `caps`: no reachable state has the rows the property ranges over, or the trigger of
    /// its `leads_to` holds for none. A cone a cap stops reports nothing. BFS evaluates no
    /// temporal formula, so a property that is violated may be reported too.
    pub fn vacuous_properties(&self, caps: Caps) -> Vec<Diag> {
        let all = (0..self.properties.len()).collect();
        let found = in_parallel(all, jobs(), |i| self.vacuous_property(i, caps));
        found.into_iter().flatten().collect()
    }

    /// The `VacuousRule` of property `i` on its own cone, explored under `caps`.
    pub fn vacuous_property(&self, i: usize, caps: Caps) -> Option<Diag> {
        let cone = self.property_cone(i);
        let run = self.restrict_to(&cone.vars, &cone.keep).run(caps);
        self.property_vacuity(i, &run)
    }

    /// The premise of `p`, a property of this system, that no state of `run`, its run, meets;
    /// `None` when each is met, or when the run stopped first.
    pub(super) fn unmet_on_run(&self, p: &Property, run: &impl StoredRun) -> Option<UnmetPremise> {
        if !run.whole() {
            return None;
        }
        let met = |pred: &Pred| {
            let absent = Pred::Not(Box::new(pred.clone()));
            (run.stored().iter())
                .any(|s| self.find_violation(&p.binders, &absent, &s, &[]).is_some())
        };
        let unmet = self.unmet_of_property(p, |pred| Ok::<_, std::convert::Infallible>(met(pred)));
        match unmet {
            Ok(unmet) => unmet,
            Err(never) => match never {},
        }
    }

    /// The premise of `p`, a property of this system, that no reachable state meets. `met` says
    /// whether some reachable state does: with a present row for every binder, as TLC reads the
    /// formula, so a trigger that holds only while another binder has no row never fires.
    pub(super) fn unmet_of_property<E>(
        &self,
        p: &Property,
        mut met: impl FnMut(&Pred) -> Result<bool, E>,
    ) -> Result<Option<UnmetPremise>, E> {
        // A formula the build could not express is `False` and has its own error.
        let unbuilt = |pred: &Pred| pred.nodes().any(|n| matches!(n, Pred::False));
        if p.preds().any(unbuilt) {
            return Ok(None);
        }
        // Every form speaks of the rows its `.along` links, and beyond that of the states
        // where its condition holds: the trigger of a `leads_to`, what a `stable` keeps, the
        // `.when` of an `unchanged`, and what a `precedes` asks a predecessor for.
        let asks = match &p.formula {
            Ltl::Always(_) | Ltl::Eventually(_) => None,
            Ltl::LeadsTo(trigger, _) => Some(("leads_to trigger", trigger)),
            Ltl::Stable(kept) => Some(("stable condition", kept)),
            Ltl::Unchanged { when, .. } => Some(("unchanged `.when`", when)),
            Ltl::Precedes(_, later) => Some(("precedes second condition", later)),
        };
        if !met(&p.link)? {
            return Ok(Some(UnmetPremise::Rows {
                rows: (p.binders.iter())
                    .map(|e| self.entity(*e).id.clone())
                    .collect(),
                text: String::new(),
            }));
        }
        let Some((what, pred)) = asks else {
            return Ok(None);
        };
        let linked = Pred::And(vec![p.link.clone(), pred.clone()]);
        Ok((!met(&linked)?).then(|| UnmetPremise::Trigger {
            what: what.to_string(),
        }))
    }

    /// The `VacuousRule` of property `i` on a run of its cone, reduced or not.
    pub fn property_vacuity(&self, i: usize, run: &impl StoredRun) -> Option<Diag> {
        let sys = run.system();
        let name = &self.properties[i].name;
        let unmet = match run.decided_from_set() {
            true => run.unmet_from_set(name)?,
            false => sys.unmet_on_run(sys.properties.iter().find(|p| p.name == *name)?, run)?,
        };
        Some(self.vacuous_diag(i, unmet))
    }

    /// The `VacuousRule` of property `i`, whose premise `unmet` no reachable state meets.
    pub(super) fn vacuous_diag(&self, i: usize, unmet: UnmetPremise) -> Diag {
        let property = &self.properties[i];
        Diag {
            entities: property
                .binders
                .iter()
                .map(|e| self.entity(*e).key)
                .collect(),
            diag: StateDiag::VacuousRule {
                name: property.name.clone(),
                label: None,
                unmet: vec![unmet],
                one_instance: self.most_slots() == 1,
                site: property.site.clone(),
            },
        }
    }
}

/// A check decided again on its exact cone (`TransitionSystem::recheck`).
#[derive(Clone, Debug)]
pub enum Recheck {
    /// The exact cone's shortest counterexample: a run of the whole system.
    Violated(Box<Diag>),
    /// The exact cone ran to the end without a violation, so the check holds.
    Holds,
    /// The exact cone stopped at a cap or the memory limit before a violation: the
    /// diagnostics of the stop, and the symbolic engine's work budget when it is a reason.
    Undecided(Vec<StateDiag>, Option<WorkStop>),
    /// A counterexample failed to lift or the exact cone cannot vouch for it: a tool
    /// error (`LiftFault` or `TraceFault`), never a verdict on the check.
    Fault(Box<Diag>),
}

impl TransitionSystem {
    /// The invariant or after-assert of this system that `d`, a violation found on a cone of
    /// it, breaks: the one of the same name and site.
    pub fn violated_check(&self, d: &StateDiag) -> Option<Target> {
        let site = match d {
            StateDiag::ConstraintViolated { site, .. }
            | StateDiag::AfterAssertViolated { site, .. } => site,
            _ => return None,
        };
        let invariants = (0..self.invariants.len())
            .filter(|i| self.invariants[*i].site == *site)
            .map(Target::Invariant);
        let asserts = (0..self.after.len()).map(Target::AfterAssert);
        invariants.chain(asserts).find(|t| self.reports(*t, d))
    }

    /// The invariant or after-assert `target` decided by refining its cone until a
    /// counterexample is one the cone vouches for (`Trace::vouched`), under `caps`: a
    /// counterexample-guided loop. Each round runs the cone, reduced by its independent
    /// sub-lifecycle as `verify` reduces one. A counterexample that runs a use case without
    /// its event is a candidate only: the actions that raise that event join the cone's kept
    /// actions, so the mark is read exactly, and the cone runs again. With `slots`, a
    /// candidate that creates more rows than the bound allows brings that entity's existence
    /// into the cone too. A round with no counterexample decides the check: it holds when the
    /// run ended, and is undecided when a cap or the memory limit stopped it. The loop ends:
    /// each round keeps more actions or reads more vars, and the exact cone
    /// (`exact_target_cone`) is the most it can grow to. Returns the verdict and the last
    /// cone run.
    pub fn recheck_on(&self, target: Target, slots: bool, caps: Caps) -> (Recheck, Cone) {
        debug_assert!(
            self.check_name(target).is_some(),
            "only an invariant or an after-assert is rechecked"
        );
        let target_seed = self.target_seed(target);
        let (mut seed, mut keep) = target_seed.clone();
        // A test plants an exact cone that is not, reached at once (`unvouched_fault`).
        let mut exact = super::explore::symmetry::dropped("exact_target_cone_unchecked");
        // The reduction's run of the sub-lifecycle keeps its whole graph, so its caps stay
        // plain; the cone's run evaluates every check it holds and stops once each failed.
        let caps = caps.without_views();
        loop {
            let cone = match exact {
                true => self.exact_target_cone(target, slots),
                false => Cone {
                    vars: self.cone(&seed, &keep),
                    keep: keep.clone(),
                },
            };
            let system = self.reduced_cone(&cone, [target_seed.clone()], caps);
            let run = system.run(caps.until_all_violated());
            if let Some(fault) = run.check_fault() {
                return (Recheck::Fault(Box::new(fault.clone())), cone);
            }
            let found = run
                .diags
                .iter()
                .find(|d| self.reports(target, &d.diag))
                .cloned();
            let Some(mut d) = found else {
                let verdict = match run.complete {
                    true => Recheck::Holds,
                    false => Recheck::Undecided(
                        (run.diags.iter())
                            .filter(|d| d.diag.stopped_why().is_some())
                            .map(|d| d.diag.clone())
                            .collect(),
                        run.work_stop(),
                    ),
                };
                return (verdict, cone);
            };
            let trace = d.diag.trace_mut().expect("a violation has a trace");
            self.annotate(&cone, trace);
            // On the exact cone the trace must be vouched for, in every build: one that is
            // not may be no run of the whole system (claim A2).
            if exact && !trace.vouched(slots) {
                let fault = self.unvouched_fault(target, &d, slots);
                return (Recheck::Fault(Box::new(fault)), cone);
            }
            if trace.vouched(slots) {
                return (Recheck::Violated(Box::new(d)), cone);
            }
            // When the trace names nothing left to add, the exact cone decides.
            exact = !self.refine(trace, &mut seed, &mut keep);
        }
    }

    /// `recheck_on`, the verdict alone.
    pub fn recheck(&self, target: Target, slots: bool, caps: Caps) -> Recheck {
        self.recheck_on(target, slots, caps).0
    }

    /// Grows `seed` and `keep` by what `trace`, a candidate counterexample, needed and its
    /// cone left out: the raisers of each event a step ran without (`Trace::free_triggers`),
    /// and the existence of each entity the trace creates past the bound
    /// (`Trace::over_bound`). Returns whether anything was added.
    fn refine(&self, trace: &Trace, seed: &mut VarSet, keep: &mut BTreeSet<ActId>) -> bool {
        let mut grew = false;
        for (_, event) in &trace.free_triggers {
            for (k, a) in self.actions.iter().enumerate() {
                let raises = self.action_writes(a).iter().any(|v| {
                    matches!(&self.var(*v).kind, VarKind::Raised { event: e, .. } if e == event)
                });
                if raises {
                    grew |= keep.insert(ActId::at(k));
                }
            }
        }
        for id in &trace.over_bound {
            if let Some(e) = self.entities.iter().find(|e| e.id == *id) {
                grew |= seed.insert(e.exists);
            }
        }
        grew
    }
}

impl TargetExploration {
    pub fn cone_of(&self, target: Target) -> &ConeRun {
        let at = self
            .targets
            .iter()
            .find(|(t, _)| *t == target)
            .map(|(_, at)| *at)
            .expect("unknown target");
        &self.cones[at]
    }

    /// Constraint and assert verdicts, `NoWitness` errors, `Deadlock`s, and `NeverRuns`
    /// warnings, each from its own cone and each once.
    pub fn verdicts(&self) -> &[Diag] {
        &self.verdicts
    }

    /// The states of state models, the actions, and the `can_reach` properties no cone decided.
    pub fn undecided(&self) -> &[Undecided] {
        &self.undecided
    }

    /// What the entity cones decided, counted.
    pub fn tally(&self) -> Tally {
        self.tally
    }

    /// A run whose `--buc` drops use cases rules neither a state, an action, nor a way out of
    /// a state out: its `NoWitness` errors, `Deadlock`s, and `NeverRuns` warnings become
    /// undecided.
    pub fn defer_progress(&mut self) {
        let mut kept = Vec::new();
        for d in std::mem::take(&mut self.verdicts) {
            // A use case the scope drops may reach the state that meets the premise.
            if matches!(d.diag, StateDiag::VacuousRule { .. }) {
                continue;
            }
            let subject = match &d.diag {
                StateDiag::NoWitness {
                    entity,
                    column,
                    value,
                    ..
                } => Subject::State {
                    entity: entity.clone(),
                    column: column.clone(),
                    value: value.clone(),
                },
                StateDiag::NeverRuns { action, .. } => Subject::Runs {
                    action: action.clone(),
                },
                // A left-out use case may enable the guard.
                StateDiag::ArmNeverTaken {
                    action,
                    column,
                    from,
                    to,
                    ..
                } => Subject::Arm {
                    action: action.clone(),
                    column: column.clone(),
                    from: from.clone(),
                    to: to.clone(),
                },
                StateDiag::ValueNeverChosen {
                    action,
                    column,
                    value,
                    ..
                } => Subject::Choice {
                    action: action.clone(),
                    column: column.clone(),
                    value: value.clone(),
                },
                StateDiag::Deadlock {
                    entity,
                    column,
                    value,
                    ..
                } => Subject::Deadlock {
                    entity: entity.clone(),
                    column: column.clone(),
                    value: value.clone(),
                },
                _ => {
                    kept.push(d);
                    continue;
                }
            };
            self.undecided.push(Undecided {
                subject,
                cone: None,
                why: UndecidedWhy::Scope,
            });
        }
        self.verdicts = kept;
        self.tally.deadlocks = 0;
        self.tally.never_run = 0;
    }

    /// The views of the explored entity targets, sorted by entity id, each from the entity's
    /// cone.
    pub fn entity_views(
        &self,
        ts: &TransitionSystem,
        model: &SemanticModel,
        build_diags: &[Diag],
    ) -> Vec<EntityStateResult> {
        let mut out: Vec<EntityStateResult> = (0..ts.entities().len())
            .filter(|i| {
                self.targets
                    .iter()
                    .any(|(t, _)| *t == Target::Entity(EntId::at(*i)))
            })
            .map(|i| {
                let key = ts.entities()[i].key;
                let cone = self.cone_of(Target::Entity(EntId::at(i)));
                let run = &cone.run;
                let local = run.system.local_entity(key);
                let verdicts = self
                    .verdicts
                    .iter()
                    .filter(|d| d.entities.contains(&key))
                    .map(|d| d.diag.clone())
                    .fold(Vec::new(), |mut acc, d| {
                        if !acc.contains(&d) {
                            acc.push(d);
                        }
                        acc
                    });
                let mut view = entity_view(model, run, local, build_diags, verdicts);
                for trace in view.patterns.iter_mut().filter_map(|p| p.witness.as_mut()) {
                    ts.annotate(&cone.cone, trace);
                }
                view
            })
            .collect();
        out.sort_by(|a, b| a.entity_id.cmp(&b.entity_id));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::symbolic::{Fallback, GaveUp, Left};
    use super::*;

    /// The run of the one entity cone of `classes_entity_cone` when the engine's cost guard
    /// stops it, on its value classes where `caps` allow them.
    fn stopped_by_the_guard(caps: Caps) -> (ConePlan, ComponentRun) {
        let ts = crate::lifecycle::tests::corpus_case("classes_entity_cone");
        let targets = [Target::Entity(crate::lifecycle::tests::ent(&ts, "Request"))];
        let cone = ts.target_cone(targets[0]);
        let cache = QuotientCache::new();
        let plan = ts.plan_cone(&cone, &targets, caps, Some(&cache), &[]);
        let guard = |_: &ConePlan, _| {
            Err(Left {
                why: Fallback::GaveUp(GaveUp::Cost),
                at_work: None,
            })
        };
        let explored = plan.clone().route(guard, |plan| {
            ts.entity_classes(&cone, &targets, plan.caps, &cache)
        });
        (plan, explored.run)
    }

    #[test]
    fn a_guarded_entity_cone_runs_on_its_value_classes() {
        let caps = Caps::VERIFY.without_views().with_cell_budget(false);
        let (plan, run) = stopped_by_the_guard(caps);
        let own = plan.explicit(EngineStop::default());
        assert!(run.complete && own.complete);
        assert!(run.states.len() < own.states.len());
    }

    /// A classes run that stops is no decision: the cone's own run stands, stopped where it
    /// stops without them.
    #[test]
    fn a_classes_run_that_stops_leaves_the_cone_its_own_run() {
        let caps = Caps::VERIFY.without_views().with_cell_budget(false);
        let (plan, run) = stopped_by_the_guard(caps.with_states(4));
        assert!(!run.complete);
        assert!(run.system == plan.system);
    }

    /// A run that writes modules prints the cone's system and count, so it runs the cone.
    #[test]
    fn a_cone_printed_as_a_module_runs_whole() {
        let caps = Caps::VERIFY.without_views().with_cell_budget(true);
        let (plan, run) = stopped_by_the_guard(caps);
        assert!(run.complete);
        assert!(run.system == plan.system);
    }
}
