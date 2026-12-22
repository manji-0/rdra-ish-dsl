//! The run a liveness property's cone is decided on: the symbolic engine's set, or explicit
//! BFS's graph for a violation where explicit BFS can finish the cone, and where the engine
//! costs more (docs/design/symbolic-engine.md, "Liveness on sets").

use std::convert::Infallible;

use super::diag::Diag;
use super::explore::{Caps, Checks, ComponentRun, LassoFault, PropertyVerdict, ReducedVerdict};
use super::lasso::Fairness;
use super::symbolic::{self, LiveSet, NoSet, Stops};
use super::targets::{guard_capped, met_memory_limit};
use super::types::Pred;
use super::work::EngineStop;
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

impl TransitionSystem {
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
        let tried = match LiveSet::of(&self, caps, false) {
            Ok(set) => return LiveRun::set(self, set, caps, alone),
            Err(NoSet::Stop(stop)) => return LiveRun::after_engine(self, caps, stop),
            Err(NoSet::Cost) => guard_capped(&self, caps),
        };
        self.run_live_explicit(tried, caps, alone)
    }

    /// The explicit run of `run_live` under `tried`, or the engine's set once that run stops
    /// where explicit BFS cannot finish the cone.
    fn run_live_explicit(self, tried: Caps, caps: Caps, alone: bool) -> LiveRun {
        let mut run = self.run(tried);
        if !run.past_room(tried, caps) && !(alone && met_memory_limit(&run)) {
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
}

impl LiveRun {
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
    pub fn state_count(&self) -> u64 {
        match &self.on {
            On::Graph(run) => run.states.len() as u64,
            On::Set(on) => u64::try_from(on.1.count()).expect("a count within the state cap"),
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
    /// On a set, a violation where explicit BFS can finish the cone goes to its explicit run,
    /// whose lasso is what prints there, unless the property holds under `WF_vars(Next)`,
    /// where no lasso prints. A set the search leaves undecided is dropped for the explicit
    /// run too. The run returned is the one that decided.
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
                    _ if fits => ts.run_live_explicit(caps, caps, alone),
                    NoSet::Stop(stop) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
                    NoSet::Cost => unreachable!("a search has no cost guard"),
                };
                return run.decide(i, fairness, cone);
            }
        };
        let Some(lasso) = lasso else {
            #[cfg(feature = "shadow")]
            if fits {
                held_to_explicit(&ts, caps, i, fairness, None);
            }
            let run = LiveRun::set(ts, set, caps, alone);
            return (run, Ok(PropertyVerdict::Holds), None);
        };
        let looping = cone.map(|_| set.lasso(&ts, i, Stops::Looping));
        if fits && !matches!(looping, Some(Ok(None))) {
            drop(set);
            let run = ts.run_live_explicit(caps, caps, alone);
            return run.decide(i, fairness, cone);
        }
        #[cfg(feature = "shadow")]
        if fits {
            held_to_explicit(&ts, caps, i, fairness, cone);
        }
        let reduced = match (looping, cone) {
            (Some(Ok(None)), _) => Some(ReducedVerdict::Holds),
            (Some(Ok(Some(l))), Some((cone, at))) => {
                Some(ts.lifted_verdict((&l.first, &l.steps, l.tail), cone, at))
            }
            _ => None,
        };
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
            On::Set(on) => {
                let (ts, set) = &**on;
                let met = |pred: &Pred| Ok::<_, Infallible>(set.meets(ts, local, pred));
                let Ok(unmet) = ts.unmet_of_property(&ts.properties()[local], met);
                unmet.map(|unmet| whole.vacuous_diag(i, unmet))
            }
        }
    }
}

/// Holds what the set decided where explicit BFS can finish the cone to an explicit run: that
/// `properties()[i]` holds, or with `cone` that it fails and holds under `WF_vars(Next)`. The
/// graph's searches hold each verdict to the set's (`symbolic::liveness_twin`).
#[cfg(feature = "shadow")]
fn held_to_explicit(
    ts: &TransitionSystem,
    caps: Caps,
    i: usize,
    fairness: Fairness,
    cone: Option<(&TransitionSystem, usize)>,
) {
    let caps = Caps {
        memory: None,
        ..caps
    };
    let run = LiveRun::graph(ts.clone().run_checking(caps, Checks::none()), caps);
    let (_, verdict, reduced) = run.decide(i, fairness, cone);
    let same = match cone {
        None => matches!(verdict, Ok(PropertyVerdict::Holds)),
        Some(_) => matches!(
            (&verdict, &reduced),
            (
                Ok(PropertyVerdict::Violated(_)),
                Some(ReducedVerdict::Holds)
            )
        ),
    };
    assert!(
        same,
        "shadow: symbolic::liveness: property {i} on the set differs from explicit BFS: {verdict:?} {reduced:?}"
    );
}
