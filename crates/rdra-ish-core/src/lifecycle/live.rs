//! The run a liveness property's cone is decided on: explicit BFS's graph where explicit BFS
//! can finish the cone, the symbolic engine's set where it cannot
//! (docs/design/symbolic-engine.md, "Liveness on sets").

use std::convert::Infallible;

use super::diag::Diag;
use super::explore::{Caps, Checks, ComponentRun, LassoFault, PropertyVerdict};
use super::lasso::Fairness;
use super::symbolic::{self, LiveSet, NoSet};
use super::targets::{guard_capped, met_memory_limit};
use super::types::Pred;
use super::work::EngineStop;
use super::TransitionSystem;

/// A run of a liveness property's cone.
pub struct LiveRun {
    caps: Caps,
    on: On,
}

enum On {
    Graph(Box<ComponentRun>),
    Set(Box<(TransitionSystem, LiveSet)>),
}

impl TransitionSystem {
    /// Runs this system, a liveness property's cone, under `caps`: on the symbolic engine's
    /// set where explicit BFS cannot finish it (`symbolic::Room`), else explicitly. A cone the
    /// engine's cost guard stops runs explicitly under `guard_capped` first, and goes to the
    /// engine without the guard past that. A run that is `alone` and stops at the memory limit
    /// goes to the engine too; where one beside others stops depends on them, and its caller
    /// runs it again alone.
    pub fn run_live(self, caps: Caps, alone: bool) -> LiveRun {
        let explicit = |ts: TransitionSystem| LiveRun::graph(ts.run(caps), caps);
        if !symbolic::enabled() || caps.deadline.is_some() || caps.views {
            return explicit(self);
        }
        let tried = match LiveSet::of(&self, caps, false) {
            Ok(set) => return LiveRun::set(self, set, caps),
            Err(NoSet::Stop(stop)) => return LiveRun::after_engine(self, caps, stop),
            Err(NoSet::Fits) => caps,
            Err(NoSet::Cost) => guard_capped(&self, caps),
        };
        let mut run = self.run(tried);
        if !run.past_room(tried, caps) && !(alone && met_memory_limit(&run)) {
            return LiveRun::graph(run, caps);
        }
        // The engine gets the room the stopped run held.
        run.release();
        let ts = run.system;
        match LiveSet::of(&ts, caps, true) {
            Ok(set) => LiveRun::set(ts, set, caps),
            Err(NoSet::Stop(stop)) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
            Err(NoSet::Fits | NoSet::Cost) => unreachable!("neither is asked of a stopped run"),
        }
    }
}

impl LiveRun {
    /// `run`, an explicit run under `caps`.
    pub fn graph(run: ComponentRun, caps: Caps) -> LiveRun {
        LiveRun {
            caps,
            on: On::Graph(Box::new(run)),
        }
    }

    fn set(ts: TransitionSystem, set: LiveSet, caps: Caps) -> LiveRun {
        LiveRun {
            caps,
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

    /// `properties()[i]`, an `eventually` or a `leads_to`, under `fairness`
    /// (`ComponentRun::decide_liveness`). A set the search leaves undecided is dropped, and the
    /// run returned is the cone's explicit one.
    pub fn decide_liveness(
        self,
        i: usize,
        fairness: Fairness,
    ) -> (LiveRun, Result<PropertyVerdict, LassoFault>) {
        let caps = self.caps;
        let (ts, left) = match self.on {
            On::Graph(run) => {
                let verdict = run.decide_liveness(i, fairness);
                return (LiveRun::graph(*run, caps), verdict);
            }
            On::Set(on) => {
                let (ts, set) = *on;
                match set.lasso(&ts, i, fairness) {
                    Ok((set, found)) => {
                        let verdict = match found {
                            None => Ok(PropertyVerdict::Holds),
                            Some(l) => {
                                ts.certified_lasso(i, (l.states, &l.actions, l.tail), fairness)
                            }
                        };
                        return (LiveRun::set(ts, set, caps), verdict);
                    }
                    Err(left) => (ts, left),
                }
            }
        };
        let run = match left {
            NoSet::Stop(stop) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
            NoSet::Fits | NoSet::Cost => unreachable!("a search weighs neither"),
        };
        run.decide_liveness(i, fairness)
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
