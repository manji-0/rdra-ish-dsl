//! The run a liveness property's cone is decided on: the symbolic engine's set, or explicit
//! BFS's graph where the engine costs more (docs/design/symbolic-engine.md, "Liveness on sets").

use std::convert::Infallible;

use super::diag::{Diag, UnmetPremise};
use super::explore::{Caps, Checks, ComponentRun, LassoFault, PropertyVerdict, ReducedVerdict};
use super::lasso::Fairness;
use super::symbolic::{self, LiveSet, NoSet, Stops};
use super::targets::{met_memory_limit, Capped};
use super::types::Pred;
use super::work::{EngineStop, WorkBudget};
use super::TransitionSystem;

/// A run of a liveness property's cone.
pub struct LiveRun {
    caps: Caps,
    /// No run goes beside this one.
    alone: bool,
    on: On,
}

enum On {
    Graph(Box<ComponentRun>),
    Set(Box<(TransitionSystem, LiveSet)>),
}

/// What the symbolic engine's set of the whole model says of one property
/// (`TransitionSystem::decide_on_set`).
pub enum OnSet {
    Decided(Result<PropertyVerdict, LassoFault>),
    /// The engine stopped first.
    Left,
}

/// What the engine's set says of a liveness property on its cone
/// (`TransitionSystem::live_on_set`).
pub(super) enum LiveOnSet {
    Holds(LiveHolds),
    /// It has a counterexample, whose trace its run finds.
    Fails,
}

/// A liveness property that holds on its cone without `WF_vars(Next)`, as the engine's set
/// showed while the cone was chosen (`TransitionSystem::property_cone_for`): all its run
/// would say.
pub struct LiveHolds {
    /// The states of the cone.
    pub states: u128,
    unmet: Option<UnmetPremise>,
}

impl LiveHolds {
    /// `LiveRun::property_vacuity` of the run, for `whole.properties()[i]`.
    pub fn property_vacuity(&self, whole: &TransitionSystem, i: usize) -> Option<Diag> {
        (self.unmet.clone()).map(|unmet| whole.vacuous_diag(i, unmet))
    }
}

impl TransitionSystem {
    /// `properties()[i]` for each `i` of `open`, an `always`, an `eventually` or a `leads_to`,
    /// under `WF_vars(Next)` on the symbolic engine's set of this system, the whole model, and the
    /// states it holds. `None` when the engine makes no set: past `caps`, past its cost guard,
    /// or past the work of `secs` seconds. The caller then runs explicit BFS, as it does for a
    /// property that is not `Decided`.
    pub fn decide_on_set(
        &self,
        open: &[usize],
        caps: Caps,
        secs: u64,
    ) -> Option<(u128, Vec<OnSet>)> {
        if !symbolic::enabled() {
            return None;
        }
        let work = WorkBudget::within_secs(symbolic::work_of(caps), secs)?;
        let caps = caps.without_views().with_work(Some(work));
        let start = std::time::Instant::now();
        let set = LiveSet::of(self, caps, false);
        if symbolic::stats() {
            let made = if set.is_ok() { "set" } else { "none" };
            let (units, ms) = (symbolic::work_of(caps), start.elapsed().as_millis());
            eprintln!("symbolic: whole {made} budget={units} set_ms={ms}");
        }
        let mut set = set.ok()?;
        let states = set.count();
        let fairness = Fairness::WfNext;
        let mut verdict = |i: usize| {
            if !self.properties()[i].formula.kind().is_liveness() {
                return set.safety(self, i, caps).map(Ok);
            }
            let found = set.lasso(self, i, Stops::Fair(fairness)).ok()?;
            Some(found.map_or(Ok(PropertyVerdict::Holds), |l| {
                let (states, actions) = l.path();
                self.certified_lasso(i, (states, &actions, l.tail), fairness)
            }))
        };
        let mut stopped = false;
        let mut verdicts = Vec::with_capacity(open.len());
        for &i in open {
            let got = if stopped { None } else { verdict(i) };
            stopped |= got.is_none();
            verdicts.push(match got {
                None => OnSet::Left,
                Some(verdict) => OnSet::Decided(verdict),
            });
        }
        #[cfg(feature = "shadow")]
        if set.fits() {
            held_whole(self, caps, open, &verdicts);
        }
        Some((states, verdicts))
    }

    /// Runs this system, a liveness property's cone, under `caps`: on the symbolic engine's
    /// set, which `LiveRun::decide_liveness` may leave for an explicit run. A cone the
    /// engine's cost guard stops runs explicitly under `guard_capped` first, and goes to the
    /// engine without the guard past that. A run that is `alone` and stops at the memory limit
    /// goes to the engine too; where one beside others stops depends on them, and its caller
    /// runs it again alone.
    pub fn run_live(self, caps: Caps, alone: bool) -> LiveRun {
        if !symbolic::enabled() || caps.deadline.is_some() || caps.views {
            return LiveRun::graph(self.run(caps), caps);
        }
        match LiveSet::of(&self, caps, false) {
            Ok(set) => return LiveRun::set(self, set, caps, alone),
            Err(NoSet::Stop(stop)) => return LiveRun::after_engine(self, caps, stop),
            Err(NoSet::Cost) => {}
        }
        let Capped { run, past, .. } = self.run_capped(caps, |caps| self.clone().run(caps));
        drop(self);
        LiveRun::after_run(run, past, caps, alone)
    }

    /// What the engine's set decides of `properties()[i]`, an `eventually` or a `leads_to`, on
    /// this cone under `caps` and the cost guard, so that `run_live` and `LiveRun::decide`
    /// need no explicit run. `None` when it does not decide it.
    pub(super) fn live_on_set(&self, i: usize, caps: Caps) -> Option<LiveOnSet> {
        if caps.views {
            return None;
        }
        let mut set = LiveSet::of(self, caps, false).ok()?;
        if (set.lasso(self, i, Stops::Fair(Fairness::Plain)).ok()?).is_some() {
            return Some(LiveOnSet::Fails);
        }
        #[cfg(feature = "shadow")]
        if set.fits() {
            held_to_explicit(self, caps, i, Fairness::Plain, None, None);
        }
        Some(LiveOnSet::Holds(LiveHolds {
            states: set.count(),
            unmet: unmet_on(self, &set, i),
        }))
    }

    /// The explicit run of `run_live` under the cone's own caps.
    fn run_live_explicit(self, caps: Caps, alone: bool) -> LiveRun {
        LiveRun::after_run(self.run(caps), false, caps, alone)
    }
}

impl LiveRun {
    /// `run`, a cone's explicit run, or the engine's set once that run stopped where explicit
    /// BFS cannot finish the cone, which `past` tells, or `alone` at the memory limit.
    fn after_run(mut run: ComponentRun, past: bool, caps: Caps, alone: bool) -> LiveRun {
        if !past && !(alone && met_memory_limit(&run)) {
            return LiveRun::graph(run, caps);
        }
        // The engine gets the room the stopped run held.
        run.release();
        let ts = run.system;
        match LiveSet::of(&ts, caps, true) {
            Ok(set) => LiveRun::set(ts, set, caps, alone),
            Err(NoSet::Stop(stop)) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
            Err(NoSet::Cost) => unreachable!("a stopped run has no cost guard"),
        }
    }

    /// `run`, an explicit run under `caps`.
    pub fn graph(run: ComponentRun, caps: Caps) -> LiveRun {
        LiveRun {
            caps,
            alone: false,
            on: On::Graph(Box::new(run)),
        }
    }

    fn set(ts: TransitionSystem, set: LiveSet, caps: Caps, alone: bool) -> LiveRun {
        LiveRun {
            caps,
            alone,
            on: On::Set(Box::new((ts, set))),
        }
    }

    /// The explicit run of `ts` once the engine left it at `stop`
    /// (`TransitionSystem::run_after_engine`).
    fn after_engine(ts: TransitionSystem, caps: Caps, stop: EngineStop) -> LiveRun {
        LiveRun::graph(ts.run_after_engine(caps, Checks::All, stop), caps)
    }

    /// This run, of a cone left unreduced because the symbolic engine stopped at `units`, its
    /// work budget, on the cone's S (`ComponentRun::after_s`).
    pub fn after_s(self, units: Option<u128>) -> LiveRun {
        match (self.on, units) {
            (On::Graph(run), Some(_)) if run.work_stop().is_none() => {
                LiveRun::graph(run.after_s(units), self.caps)
            }
            (on, _) => LiveRun { on, ..self },
        }
    }

    /// The explicit run, or `None` when the engine's set decides the cone.
    pub fn explicit(&self) -> Option<&ComponentRun> {
        match &self.on {
            On::Graph(run) => Some(run),
            On::Set(_) => None,
        }
    }

    /// The states of the cone the run reached.
    pub fn state_count(&self) -> u128 {
        match &self.on {
            On::Graph(run) => run.states.len() as u128,
            On::Set(on) => on.1.count(),
        }
    }

    /// `properties()[i]`, an `eventually` or a `leads_to`, under `fairness`, and the run that
    /// decided it (`decide`).
    pub fn decide_liveness(
        self,
        i: usize,
        fairness: Fairness,
    ) -> (LiveRun, Result<PropertyVerdict, LassoFault>) {
        let (run, verdict, _) = self.decide(i, fairness, None);
        (run, verdict)
    }

    /// `properties()[i]`, an `eventually` or a `leads_to`, under `fairness`
    /// (`ComponentRun::decide_liveness`). With `cone`, the unreduced cone of this reduced one
    /// and the property's index there, a violation is decided under `WF_vars(Next)` on this
    /// cone too (`ComponentRun::decide_liveness_reduced`); `None` when nothing decided that.
    ///
    /// A set the search leaves undecided is dropped for the explicit run, and so is one whose
    /// lasso under `WF_vars(Next)` does not lift to `cone` where explicit BFS can finish this
    /// cone: its own lasso may. The run returned is the one that decided.
    pub fn decide(
        self,
        i: usize,
        fairness: Fairness,
        cone: Option<(&TransitionSystem, usize)>,
    ) -> (
        LiveRun,
        Result<PropertyVerdict, LassoFault>,
        Option<ReducedVerdict>,
    ) {
        let (caps, alone) = (self.caps, self.alone);
        let (ts, mut set) = match self.on {
            On::Graph(run) => {
                let verdict = run.decide_liveness(i, fairness);
                let reduced = match (&verdict, cone) {
                    (Ok(PropertyVerdict::Violated(_)), Some((cone, at))) => {
                        Some(run.decide_liveness_reduced(i, cone, at))
                    }
                    _ => None,
                };
                return (LiveRun::graph(*run, caps), verdict, reduced);
            }
            On::Set(on) => *on,
        };
        let fits = set.fits();
        let lasso = match set.lasso(&ts, i, Stops::Fair(fairness)) {
            Ok(lasso) => lasso,
            Err(why) => {
                // The explicit run gets the room the set held.
                drop(set);
                let run = match why {
                    _ if fits => ts.run_live_explicit(caps, alone),
                    NoSet::Stop(stop) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
                    NoSet::Cost => unreachable!("a search has no cost guard"),
                };
                return run.decide(i, fairness, cone);
            }
        };
        let Some(lasso) = lasso else {
            #[cfg(feature = "shadow")]
            if fits {
                held_to_explicit(&ts, caps, i, fairness, None, None);
            }
            let run = LiveRun::set(ts, set, caps, alone);
            return (run, Ok(PropertyVerdict::Holds), None);
        };
        let looping = cone.map(|_| set.lasso(&ts, i, Stops::Looping));
        let reduced = match (looping, cone) {
            (Some(Ok(None)), _) => Some(ReducedVerdict::Holds),
            (Some(Ok(Some(l))), Some((cone, at))) => {
                Some(ts.lifted_verdict((&l.first, &l.steps, l.tail), cone, at))
            }
            _ => None,
        };
        if fits && cone.is_some() && matches!(reduced, None | Some(ReducedVerdict::Spurious(_))) {
            drop(set);
            let run = ts.run_live_explicit(caps, alone);
            return run.decide(i, fairness, cone);
        }
        #[cfg(feature = "shadow")]
        if fits {
            held_to_explicit(&ts, caps, i, fairness, cone, Some(&reduced));
        }
        let (states, actions) = lasso.path();
        let verdict = ts.certified_lasso(i, (states, &actions, lasso.tail), fairness);
        (LiveRun::set(ts, set, caps, alone), verdict, reduced)
    }

    /// `TransitionSystem::property_vacuity` of `whole`'s property `i` on this run of its cone,
    /// whose property `local` it is.
    pub fn property_vacuity(
        &self,
        whole: &TransitionSystem,
        i: usize,
        local: usize,
    ) -> Option<Diag> {
        match &self.on {
            On::Graph(run) => whole.property_vacuity(i, &**run),
            On::Set(on) => unmet_on(&on.0, &on.1, local).map(|unmet| whole.vacuous_diag(i, unmet)),
        }
    }
}

/// The premise of `ts.properties()[i]` that no state of `set`, its set, meets.
fn unmet_on(ts: &TransitionSystem, set: &LiveSet, i: usize) -> Option<UnmetPremise> {
    let met = |pred: &Pred| Ok::<_, Infallible>(set.meets(ts, i, pred));
    let Ok(unmet) = ts.unmet_of_property(&ts.properties()[i], met);
    unmet
}

/// Holds what the set decided where explicit BFS can finish the cone to an explicit run: that
/// `properties()[i]` holds, or with `broken` that it fails, and whether it holds under
/// `WF_vars(Next)` when the set says so of a reduced cone. The graph's searches hold each
/// verdict to the set's (`symbolic::liveness_twin`).
#[cfg(feature = "shadow")]
fn held_to_explicit(
    ts: &TransitionSystem,
    caps: Caps,
    i: usize,
    fairness: Fairness,
    cone: Option<(&TransitionSystem, usize)>,
    broken: Option<&Option<ReducedVerdict>>,
) {
    let caps = Caps {
        memory: None,
        ..caps
    };
    let run = LiveRun::graph(ts.clone().run_checking(caps, Checks::none()), caps);
    let (_, verdict, reduced) = run.decide(i, fairness, cone);
    let holds = |r: &Option<ReducedVerdict>| matches!(r, Some(ReducedVerdict::Holds));
    let same = match broken {
        None => matches!(verdict, Ok(PropertyVerdict::Holds)),
        Some(got) => {
            matches!(verdict, Ok(PropertyVerdict::Violated(_))) && holds(&reduced) == holds(got)
        }
    };
    assert!(
        same,
        "shadow: symbolic::liveness: property {i} on the set differs from explicit BFS: {verdict:?} {reduced:?}"
    );
}

/// Holds each verdict of `decide_on_set` where explicit BFS can finish the run to one explicit
/// run.
#[cfg(feature = "shadow")]
fn held_whole(ts: &TransitionSystem, caps: Caps, open: &[usize], verdicts: &[OnSet]) {
    let caps = Caps {
        memory: None,
        ..caps
    };
    let run = ts.clone().run_checking(caps, Checks::none());
    for (&i, got) in open.iter().zip(verdicts) {
        let OnSet::Decided(got) = got else {
            continue;
        };
        let holds = matches!(got, Ok(PropertyVerdict::Holds));
        let on_graph = match ts.properties()[i].formula.kind().is_liveness() {
            true => run.decide_liveness(i, Fairness::WfNext),
            false => Ok(run.decide_property(i).expect("an always")),
        };
        assert!(
            matches!(
                (&on_graph, holds),
                (Ok(PropertyVerdict::Holds), true) | (Ok(PropertyVerdict::Violated(_)), false)
            ),
            "shadow: symbolic::liveness: the set of the whole model holds {i}: {holds}, explicit BFS {on_graph:?}"
        );
        crate::shadow::compared(crate::shadow::Twin::SymbolicWhole);
    }
}
