//! The run a liveness property's cone is decided on: the symbolic engine's set, or explicit
//! BFS's graph for a violation where explicit BFS can finish the cone, and where the engine
//! costs more (docs/design/symbolic-engine.md, "Liveness on sets").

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

    /// `properties()[i]`, an `eventually` or a `leads_to`, under `fairness`
    /// (`ComponentRun::decide_liveness`). A set the search leaves undecided is dropped, and the
    /// run returned is the cone's explicit one; so is one that shows a violation where explicit
    /// BFS can finish the cone, whose lasso is what prints there.
    pub fn decide_liveness(
        self,
        i: usize,
        fairness: Fairness,
    ) -> (LiveRun, Result<PropertyVerdict, LassoFault>) {
        let (caps, alone) = (self.caps, self.alone);
        let (ts, left) = match self.on {
            On::Graph(run) => {
                let verdict = run.decide_liveness(i, fairness);
                return (LiveRun::graph(*run, caps), verdict);
            }
            On::Set(on) => {
                let (ts, set) = *on;
                let fits = set.fits();
                let got = set.lasso(&ts, i, fairness);
                if fits && !matches!(got, Ok((_, None))) {
                    // The explicit run gets the room the set held.
                    drop(got);
                    let run = ts.run_live_explicit(caps, caps, alone);
                    return run.decide_liveness(i, fairness);
                }
                match got {
                    Ok((set, found)) => {
                        // The graph's search holds the set's verdict to its own (`liveness_twin`).
                        #[cfg(feature = "shadow")]
                        if fits {
                            let caps = Caps {
                                memory: None,
                                ..caps
                            };
                            let run = ts.clone().run_checking(caps, Checks::none());
                            let on_graph = run.decide_liveness(i, fairness);
                            assert!(
                                matches!(on_graph, Ok(PropertyVerdict::Holds)),
                                "shadow: symbolic::liveness: the set decides {i} ok, explicit BFS {on_graph:?}"
                            );
                        }
                        let verdict = match found {
                            None => Ok(PropertyVerdict::Holds),
                            Some(l) => {
                                ts.certified_lasso(i, (l.states, &l.actions, l.tail), fairness)
                            }
                        };
                        return (LiveRun::set(ts, set, caps, alone), verdict);
                    }
                    Err(left) => (ts, left),
                }
            }
        };
        let run = match left {
            NoSet::Stop(stop) => LiveRun::after_engine(ts, caps, stop.after_capped(true)),
            NoSet::Cost => unreachable!("a search has no cost guard"),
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
