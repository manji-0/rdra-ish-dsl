//! The property forms BFS decides on the graph it explored (`LtlKind::is_explored`):
//! `stable` and `unchanged` on each edge, and `precedes` on each state with the latch the
//! TLA+ printer spells `<P>_seen`. `always` is decided on each state too, as an invariant
//! over the present binders, on the graphs `verify` explores for an `always` property. The
//! latch is no var of the system: a state where `q` holds and the latch is unset is one a
//! path reaches through states where `p` never held, so the search walks the graph that
//! keeps only those states.

use crate::lifecycle::narrow::id32;
use std::collections::VecDeque;

use crate::lifecycle::diag::{Diag, StateDiag};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::symbolic::Said;
use crate::lifecycle::trace::{ReplayError, Trace};
use crate::lifecycle::types::{Ltl, Pred, Property};
use crate::lifecycle::{LassoFault, WorkStop};

use super::{Caps, ComponentRun, Edge};
use crate::lifecycle::TransitionSystem;

/// What the explorer decides of one property on one run.
#[derive(Clone, Debug)]
pub enum PropertyVerdict {
    Holds,
    /// The shortest trace to the step (`stable`, `unchanged`) or state (`always`,
    /// `precedes`) that breaks it, or the lasso of `eventually` and `leads_to`
    /// (`decide_liveness`).
    Violated(Box<StateDiag>),
    /// The run stopped at the state cap with no violation in what it reached.
    Undecided,
    /// The counterexample found fails its own check: its path does not replay or does not
    /// lift (claim N16 of docs/theory/claims.md). A tool bug, never a verdict about the model.
    Fault(LassoFault),
}

/// What `TransitionSystem::decide_explored` decides of a property.
#[derive(Clone, Debug)]
pub struct ExploredVerdict {
    pub verdict: PropertyVerdict,
    /// The `VacuousRule` the run of the cone shows of a property that holds.
    pub vacuous: Option<Diag>,
    /// The symbolic engine's work budget, when it is a reason the property is undecided.
    pub work: Option<WorkStop>,
}

impl TransitionSystem {
    /// `properties()[i]`, `always` or a form `LtlKind::is_explored` names, decided by BFS on
    /// its cone under `caps`. An `always` reads the cone reduced by its independent
    /// sub-lifecycle, as TLC's run of it does: the reduction keeps what a state predicate over
    /// the property's vars sees. The other forms read the unreduced cone. A cone that frees an
    /// entity's slots (`cone_frees_slots`) or leaves a raised mark out (`cone_leaves_marks`)
    /// reaches a superset, so a violation there is decided again on the whole system, under `whole`: a whole-model run is bounded as `verify`
    /// bounds one, by its own state cap and `--temporal-budget`.
    pub fn decide_property(&self, i: usize, caps: Caps, whole: Caps) -> PropertyVerdict {
        self.decide_explored(i, caps, whole).verdict
    }

    /// `decide_property`, with what the run of the cone shows beside the verdict.
    pub fn decide_explored(&self, i: usize, caps: Caps, whole: Caps) -> ExploredVerdict {
        let cone = self.property_cone(i);
        let system = match self.properties()[i].formula {
            Ltl::Always(_) => self.reduced_cone(&cone, [self.property_seed(i)], caps),
            _ => self.restrict_to(&cone.vars, &cone.keep),
        };
        let name = &self.properties()[i].name;
        let index = system
            .properties()
            .iter()
            .position(|p| p.name == *name)
            .expect("the cone holds what the property reads");
        let run = system.run_property(index, caps);
        let verdict = run.decide_property(index).expect("an explored form");
        let vacuous = match verdict {
            PropertyVerdict::Violated(_) => None,
            _ => self.property_vacuity(i, &run),
        };
        let work = run.work_stop();
        drop(run);
        let verdict = match verdict {
            PropertyVerdict::Violated(_)
                if self.cone_frees_slots(&cone) || self.cone_leaves_marks(&cone) =>
            {
                self.clone()
                    .run(whole)
                    .decide_property(i)
                    .expect("an explored form")
            }
            verdict => verdict,
        };
        let vacuous = vacuous.filter(|_| matches!(verdict, PropertyVerdict::Holds));
        let work = work.filter(|_| matches!(verdict, PropertyVerdict::Undecided));
        ExploredVerdict {
            verdict,
            vacuous,
            work,
        }
    }
}

impl ComponentRun {
    /// `properties()[i]` of the explored system on its graph; `None` for `eventually` and
    /// `leads_to`, which no finite path breaks.
    pub fn decide_property(&self, i: usize) -> Option<PropertyVerdict> {
        let ts = &self.system;
        let p = &ts.properties()[i];
        if self.decided_from_set() {
            return match &self.property_from_set(i)?.said {
                Said::Safety(verdict) => Some(verdict.clone()),
                Said::Liveness(_) => None,
            };
        }
        let found = match &p.formula {
            Ltl::Always(x) => self.unsafe_state(p, x),
            Ltl::Stable(_) | Ltl::Unchanged { .. } => self.breaking_step(p),
            Ltl::Precedes(x, y) => self.unlatched_state(p, x, y),
            Ltl::Eventually(_) | Ltl::LeadsTo(..) => return None,
        };
        let Some((first, path)) = found else {
            return Some(match self.complete {
                true => PropertyVerdict::Holds,
                false => PropertyVerdict::Undecided,
            });
        };
        let states: Vec<State> = std::iter::once(first)
            .chain(path.iter().map(|e| e.to))
            .map(|k| self.states.at(k as usize).into_state())
            .collect();
        // The path the search found breaks the property at its last state, checked in every
        // build: one that does not is a fault of the search, never a verdict (claim N16).
        Some(ts.property_violated(p, &states, || self.trace_along_to(first, &path)))
    }
}

impl TransitionSystem {
    /// The violation of `p` on the path through `states`, which breaks it at its last state,
    /// with the trace `traced` makes of it; a fault when the path does not, or its trace does
    /// not replay or lift.
    pub(crate) fn property_violated(
        &self,
        p: &Property,
        states: &[State],
        traced: impl FnOnce() -> Result<(Trace, State), ReplayError>,
    ) -> PropertyVerdict {
        let ts = self;
        let Some((instance, at)) = ts.property_failure(p, states, states.len() - 1) else {
            return PropertyVerdict::Fault(LassoFault::Satisfies);
        };
        if at + 1 != states.len() {
            return PropertyVerdict::Fault(LassoFault::Satisfies);
        }
        // On a reduced system the trace is lifted and may take more steps than the path; the
        // property fails at its last state either way, and an `always` is read again there.
        let (trace, last) = match traced() {
            Ok(found) => found,
            Err(e) => return PropertyVerdict::Fault(LassoFault::Replay(e)),
        };
        if matches!(p.formula, Ltl::Always(_))
            && ts.reduction().is_some()
            && ts
                .property_failure(p, std::slice::from_ref(&last), 0)
                .is_none()
        {
            return PropertyVerdict::Fault(LassoFault::Satisfies);
        }
        PropertyVerdict::Violated(Box::new(StateDiag::PropertyViolated {
            name: p.name.clone(),
            kind: p.formula.kind(),
            instance: p
                .binders
                .iter()
                .zip(&instance)
                .map(|(e, slot)| ts.inst(*e, usize::from(*slot)))
                .collect(),
            witness: trace.steps.len(),
            lasso: None,
            site: p.site.clone(),
            trace,
        }))
    }
}

impl ComponentRun {
    /// The first state, in the order BFS found them, where the trigger holds and `x` fails for
    /// some binding, and the BFS path to it: the shortest walk to a state that breaks
    /// `always(x)`.
    fn unsafe_state(&self, p: &Property, x: &Pred) -> Option<(u32, Vec<Edge>)> {
        let ts = &self.system;
        let bindings: Vec<Vec<u8>> = ts.binder_slots(&p.binders).collect();
        let at = id32(self.states.iter().position(|s| {
            bindings
                .iter()
                .any(|bd| ts.triggers(p, bd, &s) && !ts.holds_bound(x, &s, bd))
        })?);
        let path = self.path_to(at);
        Some((path.first().map_or(at, |e| e.from), path))
    }

    /// The first edge, in the order BFS found them, that breaks `p` for some binding, and the
    /// BFS path to its source before it. BFS expands states in depth order, so no edge from a
    /// shallower state breaks it.
    fn breaking_step(&self, p: &Property) -> Option<(u32, Vec<Edge>)> {
        let ts = &self.system;
        let bindings: Vec<Vec<u8>> = ts.binder_slots(&p.binders).collect();
        let edge = self.edges().iter().find(|e| {
            let (a, b) = (
                &self.states.at(e.from as usize),
                &self.states.at(e.to as usize),
            );
            e.from != e.to && bindings.iter().any(|bd| ts.step_breaks(p, bd, a, b))
        })?;
        let mut path = self.path_to(edge.from);
        let first = path.first().map_or(edge.from, |e| e.from);
        path.push(edge);
        Some((first, path))
    }

    /// The shortest walk to a state where the trigger and `y` hold and the latch of `x` is
    /// unset, over every binding: a walk from an initial state through states where the
    /// trigger and `x` never hold.
    fn unlatched_state(&self, p: &Property, x: &Pred, y: &Pred) -> Option<(u32, Vec<Edge>)> {
        let ts = &self.system;
        let edges = self.edges();
        let mut best: Option<(u32, Vec<Edge>)> = None;
        for bd in ts.binder_slots(&p.binders) {
            let on = |s: &StateSlice, pred: &Pred| {
                ts.triggers(p, &bd, s) && ts.holds_bound(pred, s, &bd)
            };
            let open: Vec<bool> = self.states.iter().map(|s| !on(&s, x)).collect();
            // Per state: `UNREACHED`, `INITIAL` for an initial state reached, else 2 more than
            // the number of the edge into it, which may pass `u32::MAX` (#699).
            const UNREACHED: u64 = 0;
            const INITIAL: u64 = 1;
            let mut via: Vec<u64> = vec![UNREACHED; self.states.len()];
            let mut queue: VecDeque<u32> = VecDeque::new();
            for k in 0..self.states.len() {
                if self.parent(id32(k)).is_none() && open[k] {
                    via[k] = INITIAL;
                    queue.push_back(id32(k));
                }
            }
            let mut found = None;
            while let Some(k) = queue.pop_front() {
                if on(&self.states.at(k as usize), y) {
                    found = Some(k);
                    break;
                }
                for ek in edges.range_of(k) {
                    let to = edges.get(ek).to as usize;
                    if open[to] && via[to] == UNREACHED {
                        via[to] = ek as u64 + 2;
                        queue.push_back(id32(to));
                    }
                }
            }
            let Some(mut at) = found else {
                continue;
            };
            let mut path = Vec::new();
            while via[at as usize] > INITIAL {
                let e =
                    edges.get(usize::try_from(via[at as usize] - 2).expect("an edge in memory"));
                path.push(e);
                at = e.from;
            }
            path.reverse();
            if best.as_ref().is_none_or(|(_, b)| path.len() < b.len()) {
                best = Some((at, path));
            }
        }
        best
    }
}
