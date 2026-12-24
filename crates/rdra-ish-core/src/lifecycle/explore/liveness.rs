//! `eventually` and `leads_to` decided on an explored graph under weak fairness, by fair
//! components (docs/design/native-temporal-verification.md, "Liveness by fair components").
//!
//! Per binding, `N` is the states where the goal fails, with the moves between them that
//! change a var. A behavior that stays in `N` forever either stops at one state, which is fair
//! when no fair instance is enabled there (and, under `WF_vars(Next)`, no move leaves it), or
//! cycles through a strongly connected component of `N`, which admits a fair cycle when it
//! has a move and every fair instance labels a move inside it or is disabled at one of its
//! states. Enabledness reads every move of the graph, so an instance whose only step leaves
//! `N` is still enabled. The property fails when a triggered state of `N` reaches such an end
//! inside `N`.

use crate::lifecycle::narrow::id32;
use std::collections::hash_map::Entry;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use crate::fasthash::FastMap;
use crate::lifecycle::expr::State;
use crate::lifecycle::lasso::{Fairness, Loop, Unfair};
use crate::lifecycle::reduce::Step;
use crate::lifecycle::trace::ReplayError;
use crate::lifecycle::types::{ActId, Ltl, Pred, Property};
use crate::lifecycle::TransitionSystem;
use crate::parallel::{in_parallel, Helpers};

use super::graph::{Adjacency, Hold};
use super::{ComponentRun, Edge, PropertyVerdict};
use crate::lifecycle::planted::dropped;

mod certify;
mod deadline;
#[cfg(feature = "shadow")]
mod reference;
pub(crate) use certify::Faults;
pub use certify::{EquiFault, EquiPart, SearchClause, SearchFault};
use deadline::Clock;

/// Why a lasso the search built did not certify itself: a bug in the tool, never a finding
/// about the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LassoFault {
    /// The lasso does not replay through `moves`.
    Replay(ReplayError),
    /// The lasso replays and satisfies the property (`explain_property`).
    Satisfies,
    /// The lasso's loop is not fair (`TransitionSystem::unfair_loop`).
    Unfair(Unfair),
    /// A loop of a run up to instance symmetry, repeated, did not come back to its first
    /// concrete state within the copies tried (`OrbitRun::decide_liveness`).
    Unclosed,
    /// A check's exact cone found a counterexample it does not vouch for
    /// (`Trace::vouched`): its free triggers, and its entities past the bound.
    Unvouched(String),
    /// A binding's search found no counterexample, and its witness fails the certificate of
    /// that (`liveness/certify.rs`), so the `ok` it would give is not printed.
    Search(SearchFault),
    /// On a run up to symmetry, a property reads otherwise on a state and its image under the
    /// permutation the run holds for it (`orbit/liveness/certify.rs`): the search's reading of
    /// the property on stored states is not shown, so no verdict is printed.
    Equivariance(EquiFault),
}

const NONE: u32 = u32::MAX;

/// What a search of one property's bindings came to.
enum Searched {
    /// Every binding was searched, or the deadline came after one had a counterexample.
    Done(Option<(FairSteps, Avoid, u32)>),
    /// The deadline came first.
    Stopped,
}

/// The fair instances of one property on one graph.
struct FairSteps {
    /// Per binding of the graph: the fair instance its moves are steps of, or `NONE`.
    instance: Vec<u32>,
    /// The fair instances some move steps.
    count: usize,
    /// `u64` words per state in `enabled`.
    words: usize,
    /// Per state, `words` words: the fair instances with a move to another state.
    enabled: Vec<u64>,
    /// Per state: some move goes to another state.
    moves_on: Vec<bool>,
}

impl FairSteps {
    fn enabled(&self, at: u32) -> &[u64] {
        let from = at as usize * self.words;
        &self.enabled[from..from + self.words]
    }
}

/// What one binding's search found: per state of `N`, the next state on a shortest walk
/// inside `N` to the nearest fair end, and how each end ends.
#[cfg_attr(feature = "shadow", derive(Debug, PartialEq))]
struct Avoid {
    comp: Vec<u32>,
    /// Per component: it admits a fair cycle.
    fair_cycle: Vec<bool>,
    /// Per state: the next state toward the nearest fair end, itself at an end, `NONE` when
    /// the state cannot avoid the goal forever or is not in `N`.
    toward: Vec<u32>,
    /// Per state that is an end: it may stop there.
    stops: Vec<bool>,
}

/// A counterexample before it certifies itself: `actions[k]` takes `states[k]` to
/// `states[k + 1]`, and with `Loop::Back` the last action takes the last state back.
struct Lasso {
    states: Vec<State>,
    actions: Vec<ActId>,
    tail: Loop,
}

/// What a search of one property's bindings reads.
struct Bindings<'a> {
    p: &'a Property,
    cause: Option<&'a Pred>,
    goal: &'a Pred,
    fair: &'a FairSteps,
    rule: StopRule<'a>,
    adjacency: &'a Adjacency,
    slots: Vec<Vec<u8>>,
}

/// The best start of a search with its binding's witness, and whether a clock stopped it.
type InTurn = (Option<(u32, Avoid)>, bool);

/// Which states of `N` may stop.
#[derive(Clone, Copy)]
enum StopRule<'a> {
    Fair(Fairness),
    /// `WF_vars(Next)` on a reduced graph: per state, whether its class can loop inside
    /// itself, where a behavior of the cone may step forever while the reduced graph stands
    /// still.
    Looping(&'a [bool]),
}

/// What the run with `WF_vars(Next)` on a reduced cone decides (`decide_liveness_reduced`).
#[derive(Clone, Debug)]
pub enum ReducedVerdict {
    /// No counterexample on a complete graph: the property holds on the unreduced cone under
    /// `WF_vars(Next)`.
    Holds,
    /// No counterexample on a graph a cap stopped.
    Undecided,
    /// A counterexample lifted to the unreduced cone that replays there, fails the property,
    /// and passes the fairness check under `WF_vars(Next)`.
    Violated(Box<crate::lifecycle::diag::StateDiag>),
    /// A counterexample of the reduced graph that does not lift to one of the unreduced cone.
    Spurious(Spurious),
    /// The search's witness of no counterexample fails its certificate: a tool bug.
    Fault(LassoFault),
}

/// Why a counterexample of the reduced graph is not one of the unreduced cone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spurious {
    /// The lifted loop did not close within the copies tried.
    Unclosed,
    /// From the concrete state of a stop, no walk of S steps that keeps T and `obs` reaches a
    /// state with no move or a cycle.
    NoLoop,
    /// The lifted lasso does not replay, satisfies the property, or is not fair.
    Fails,
}

impl TransitionSystem {
    /// What a counterexample of this reduced cone under `WF_vars(Next)`, a path from `first`,
    /// says of `cone`, the unreduced cone with the property at `cone_i`: lifted, it must replay
    /// there, fail the property, and pass `unfair_loop`.
    pub(in crate::lifecycle) fn lifted_verdict(
        &self,
        (first, steps, tail): (&State, &[Step], Loop),
        cone: &TransitionSystem,
        cone_i: usize,
    ) -> ReducedVerdict {
        let lifted = match tail {
            Loop::Stutter => self.lift_stop(cone, first, steps),
            Loop::Back { to } => self.lift_cycle(first, &steps[..to - 1], &steps[to - 1..]),
        };
        let (states, actions, tail) = match lifted {
            Ok(lasso) => lasso,
            Err(why) => return ReducedVerdict::Spurious(why),
        };
        let replay = match cone.replay_lasso(states, &actions, tail) {
            Ok(replay) => replay,
            // A lifted lasso that is no run of the semantic reference is a fault of the system
            // both are read from, not a spurious counterexample (C20).
            Err(e @ ReplayError::Reference(_)) => {
                return ReducedVerdict::Fault(LassoFault::Replay(e))
            }
            Err(_) => return ReducedVerdict::Spurious(Spurious::Fails),
        };
        let Some(diag) = cone.explain_property(cone_i, &replay) else {
            return ReducedVerdict::Spurious(Spurious::Fails);
        };
        if cone
            .unfair_loop(cone_i, &replay, Fairness::WfNext)
            .is_some()
        {
            return ReducedVerdict::Spurious(Spurious::Fails);
        }
        ReducedVerdict::Violated(Box::new(diag))
    }

    /// The violation of `properties()[i]` a search claims with the lasso `states`, `actions`
    /// and `tail` (`replay_lasso`): it replays through `moves`, fails the property
    /// (`explain_property`), and passes `unfair_loop` under `fairness`, or it is a
    /// `LassoFault`.
    pub(in crate::lifecycle) fn certified_lasso(
        &self,
        i: usize,
        (states, actions, tail): (Vec<State>, &[ActId], Loop),
        fairness: Fairness,
    ) -> Result<PropertyVerdict, LassoFault> {
        let replay = (self.replay_lasso(states, actions, tail)).map_err(LassoFault::Replay)?;
        let diag = (self.explain_property(i, &replay)).ok_or(LassoFault::Satisfies)?;
        if let Some(unfair) = self.unfair_loop(i, &replay, fairness) {
            return Err(LassoFault::Unfair(unfair));
        }
        Ok(PropertyVerdict::Violated(Box::new(diag)))
    }
}

impl ComponentRun {
    /// `properties()[i]`, an `eventually` or a `leads_to`, decided on this run's graph under
    /// `fairness`. A counterexample is a lasso that replays through `moves`, fails the
    /// property (`explain_property`), and passes `unfair_loop`; one that does not is a
    /// `LassoFault`. On a graph a cap stopped, a state the run did not finish expanding is no
    /// end, so a counterexample is real, and no counterexample is `Undecided`.
    pub fn decide_liveness(
        &self,
        i: usize,
        fairness: Fairness,
    ) -> Result<PropertyVerdict, LassoFault> {
        let found = self.liveness_search(i, StopRule::Fair(fairness), None);
        let found = found.map_err(LassoFault::Search)?;
        let Searched::Done(found) = found else {
            unreachable!("a search without a deadline ends");
        };
        #[cfg(feature = "shadow")]
        crate::lifecycle::symbolic::liveness_twin(
            self,
            i,
            crate::lifecycle::symbolic::Stops::Fair(fairness),
            found.is_some(),
        );
        let Some(found) = found else {
            return Ok(match self.complete {
                true => PropertyVerdict::Holds,
                false => PropertyVerdict::Undecided,
            });
        };
        self.certified(i, found, fairness)
    }

    /// `decide_liveness` on a graph a cap stopped, with the search stopped at `until`: `None`
    /// when it was, before it found a counterexample. A complete graph always gives a verdict,
    /// so it takes no deadline.
    pub fn decide_liveness_until(
        &self,
        i: usize,
        fairness: Fairness,
        until: Instant,
    ) -> Option<Result<PropertyVerdict, LassoFault>> {
        assert!(!self.complete, "a complete graph is searched to the end");
        let found = self.liveness_search(i, StopRule::Fair(fairness), Some(until));
        match found.expect("only a search without a deadline is certified") {
            Searched::Stopped => None,
            Searched::Done(None) => Some(Ok(PropertyVerdict::Undecided)),
            Searched::Done(Some(found)) => Some(self.certified(i, found, fairness)),
        }
    }

    /// The lasso of a counterexample the search found, once it passes its own checks.
    fn certified(
        &self,
        i: usize,
        (fair, avoid, start): (FairSteps, Avoid, u32),
        fairness: Fairness,
    ) -> Result<PropertyVerdict, LassoFault> {
        let lasso = self.lasso(&fair, &avoid, start);
        let found = (lasso.states, &lasso.actions[..], lasso.tail);
        self.system.certified_lasso(i, found, fairness)
    }

    /// `properties()[i]` under `WF_vars(Next)` on this run of a reduced cone, with every state
    /// whose class can loop (`Reduction::can_loop`) taken as one where a behavior may stop
    /// when no fair instance is enabled (docs/formal-verification.md, "WF_vars(Next) on a
    /// reduced cone"). No counterexample is the unreduced cone's `ok` under `WF_vars(Next)`.
    /// A counterexample is lifted to `cone`, the unreduced cone with the property at
    /// `cone_i`, and must replay there, fail the property, and pass `unfair_loop` under
    /// `WF_vars(Next)`; one that does not is `Spurious`, never printed.
    pub fn decide_liveness_reduced(
        &self,
        i: usize,
        cone: &crate::lifecycle::TransitionSystem,
        cone_i: usize,
    ) -> ReducedVerdict {
        let ts = &self.system;
        let r = ts.reduction().expect("a reduced cone");
        let looping: Vec<bool> = self
            .states
            .iter()
            .map(|s| r.class(ts, &s).is_some_and(|c| r.can_loop(c)))
            .collect();
        let found = match self.liveness_search(i, StopRule::Looping(&looping), None) {
            Ok(Searched::Done(found)) => found,
            Ok(Searched::Stopped) => unreachable!("a search without a deadline ends"),
            Err(fault) => return ReducedVerdict::Fault(LassoFault::Search(fault)),
        };
        #[cfg(feature = "shadow")]
        crate::lifecycle::symbolic::liveness_twin(
            self,
            i,
            crate::lifecycle::symbolic::Stops::Looping,
            found.is_some(),
        );
        let Some((fair, avoid, start)) = found else {
            return match self.complete {
                true => ReducedVerdict::Holds,
                false => ReducedVerdict::Undecided,
            };
        };
        let (first, walk, tail) = self.walk(&fair, &avoid, start);
        let step = |e: &Edge| {
            let (act, params) = self.step(e);
            (
                act,
                params.into(),
                self.states.at(e.to as usize).into_state(),
            )
        };
        let steps: Vec<Step> = walk.iter().map(step).collect();
        let first = self.states.at(first as usize).into_state();
        ts.lifted_verdict((&first, &steps, tail), cone, cone_i)
    }

    /// The search of the binding whose failing triggered state BFS found first, the first
    /// binding on a tie, with that state; `None` when every binding holds. Until a binding
    /// finds a start, each binding's witness is held to its certificate (`search_faults`), in
    /// every build: a fault is `Err`, and a debug or `shadow` build stops at it unless a test
    /// planted it (`dropped("fair_components")`).
    ///
    /// Past `until`, read at the start of each pass and every 4,096 states, the search is over:
    /// it gives the best start so far, or `Stopped`. Only a graph a cap stopped is searched with
    /// a deadline. Such a graph gives no `ok`, so the certificate of one is not made.
    fn liveness_search(
        &self,
        i: usize,
        rule: StopRule,
        until: Option<Instant>,
    ) -> Result<Searched, SearchFault> {
        let ts = &self.system;
        let p = &ts.properties()[i];
        let (cause, goal) = match &p.formula {
            Ltl::Eventually(g) => (None, g),
            Ltl::LeadsTo(x, g) => (Some(x), g),
            other => panic!("decide_liveness on {:?}, not a liveness form", other.kind()),
        };
        // A run that holds no state has nothing to search.
        let clock = Clock(until.filter(|_| !self.states.is_empty()));
        let fair = self.fair_steps(i);
        let adjacency = self.graph().adjacency();
        let search = Bindings {
            p,
            cause,
            goal,
            fair: &fair,
            rule,
            adjacency: &adjacency,
            slots: ts.binder_slots(&p.binders).collect(),
        };
        let (best, stopped) = match self.binding_helpers(search.slots.len(), until) {
            Some((helpers, _held)) => {
                let best = self.search_beside(&search, helpers.count());
                #[cfg(feature = "shadow")]
                {
                    let in_turn = self.search_in_turn(&search, clock).map(|(best, _)| best);
                    assert!(
                        best == in_turn,
                        "shadow: liveness_search({}): the bindings searched side by side give another witness",
                        p.name
                    );
                    crate::shadow::compared(crate::shadow::Twin::LiveBindings);
                }
                (best?, false)
            }
            None => self.search_in_turn(&search, clock)?,
        };
        Ok(match best {
            None if stopped => Searched::Stopped,
            best => Searched::Done(best.map(|(start, avoid)| (fair, avoid, start))),
        })
    }

    /// Helpers to search bindings beside one another, with what each search holds charged to
    /// the run's pool: its marks and the witness. `None` when there is one binding, a deadline,
    /// no helper, or no room; the bindings are then searched in turn.
    fn binding_helpers(&self, bindings: usize, until: Option<Instant>) -> Option<(Helpers, Hold)> {
        if bindings < 2 || until.is_some() {
            return None;
        }
        let helpers = Helpers::up_to(bindings - 1);
        if helpers.count() == 0 {
            return None;
        }
        // Per state: two words of the witness, and five words and three marks of the search.
        let each = 32 * self.states.len() as u64;
        let held = self.graph().hold(each * helpers.count() as u64)?;
        Some((helpers, held))
    }

    /// The bindings in turn, for `liveness_search`: its best start, and whether the clock
    /// stopped it.
    fn search_in_turn(&self, search: &Bindings<'_>, clock: Clock) -> Result<InTurn, SearchFault> {
        let mut best: Option<(u32, Avoid)> = None;
        for b in &search.slots {
            let Some(avoid) = self.avoid_of(search, b, clock) else {
                return Ok((best, true));
            };
            let Some(found) = self.first_start(search, b, &avoid, clock) else {
                return Ok((best, true));
            };
            if found.is_none() && best.is_none() && clock.0.is_none() {
                self.hold_to_certificate(search, b, &avoid)?;
            }
            if let Some(s) = found.filter(|s| best.as_ref().is_none_or(|(at, _)| s < at)) {
                best = Some((s, avoid));
            }
        }
        Ok((best, false))
    }

    /// What `search_in_turn` finds without a clock, on `helpers` threads beside one more.
    fn search_beside(
        &self,
        search: &Bindings<'_>,
        helpers: usize,
    ) -> Result<Option<(u32, Avoid)>, SearchFault> {
        // The least start, then the first binding, with that binding's witness: the others'
        // witnesses go as soon as they are read.
        let best: Mutex<Option<(u32, usize, Avoid)>> = Mutex::new(None);
        // The first binding known to have a start: a later one's certificate is not read.
        let failing = AtomicUsize::new(usize::MAX);
        let ends = in_parallel((0..search.slots.len()).collect(), helpers + 1, |k| {
            let b = &search.slots[k];
            let avoid = self
                .avoid_of(search, b, Clock(None))
                .expect("no clock stops the search");
            let found = self
                .first_start(search, b, &avoid, Clock(None))
                .expect("no clock stops the search");
            let Some(s) = found else {
                return match failing.load(Ordering::Relaxed) < k {
                    true => Ok(false),
                    false => self.hold_to_certificate(search, b, &avoid).map(|()| false),
                };
            };
            failing.fetch_min(k, Ordering::Relaxed);
            let mut best = best.lock().unwrap_or_else(PoisonError::into_inner);
            if best.as_ref().is_none_or(|(at, j, _)| (s, k) < (*at, *j)) {
                *best = Some((s, k, avoid));
            }
            Ok(true)
        });
        // In turn, a fault past the first start is not looked for.
        for end in ends {
            if end? {
                break;
            }
        }
        let best = best.into_inner().unwrap_or_else(PoisonError::into_inner);
        Ok(best.map(|(s, _, avoid)| (s, avoid)))
    }

    fn avoid_of(&self, search: &Bindings<'_>, b: &[u8], clock: Clock) -> Option<Avoid> {
        let Bindings {
            adjacency,
            goal,
            fair,
            rule,
            ..
        } = *search;
        self.avoid(adjacency, fair, goal, b, rule, clock)
    }

    /// The first state BFS found that triggers binding `b` with the cause and can avoid the
    /// goal forever, or that there is none; `None` past the clock's deadline.
    fn first_start(
        &self,
        search: &Bindings<'_>,
        b: &[u8],
        avoid: &Avoid,
        clock: Clock,
    ) -> Option<Option<u32>> {
        let ts = &self.system;
        for s in 0..id32(self.states.len()) {
            if clock.past_at(s as usize) {
                return None;
            }
            if avoid.toward[s as usize] == NONE {
                continue;
            }
            let st = &self.states.at(s as usize);
            if ts.triggers(search.p, b, st) && search.cause.is_none_or(|x| ts.holds_bound(x, st, b))
            {
                return Some(Some(s));
            }
        }
        Some(None)
    }

    /// The certificate of a binding with no start (`search_faults`).
    fn hold_to_certificate(
        &self,
        search: &Bindings<'_>,
        b: &[u8],
        avoid: &Avoid,
    ) -> Result<(), SearchFault> {
        let Bindings {
            p,
            cause,
            goal,
            fair,
            rule,
            ..
        } = *search;
        let faults = self.search_faults(p, cause, goal, b, fair, rule, avoid);
        let Some(fault) = faults.into_iter().next() else {
            return Ok(());
        };
        crate::shadow_assert!(
            dropped("fair_components"),
            "shadow: liveness_search({}): {fault}",
            p.name
        );
        Err(fault)
    }

    /// The fair instances of `properties()[i]` and where each is enabled.
    fn fair_steps(&self, i: usize) -> FairSteps {
        let ts = &self.system;
        let p = &ts.properties()[i];
        let mut ids: FastMap<(ActId, Box<[u8]>), u32> = FastMap::default();
        let instance: Vec<u32> = self
            .bindings
            .iter()
            .map(|(act, params)| {
                let Some(slots) = p.fair_instance(&ts.actions()[act.index()], params) else {
                    return NONE;
                };
                let next = id32(ids.len());
                *ids.entry((*act, slots)).or_insert(next)
            })
            .collect();
        let count = ids.len();
        let words = count.div_ceil(64).max(1);
        let n = self.states.len();
        let mut enabled = vec![0u64; n * words];
        let mut moves_on = vec![false; n];
        // `for_each` folds the edges a state at a time (`EdgeIter::fold`).
        self.edges()
            .iter()
            .filter(|e| e.from != e.to)
            .for_each(|e| {
                moves_on[e.from as usize] = true;
                set(
                    &mut enabled[e.from as usize * words..],
                    instance[e.binding as usize],
                );
            });
        FairSteps {
            instance,
            count,
            words,
            enabled,
            moves_on,
        }
    }

    /// The states the run expanded: all of them on a complete graph. A cap stops the run
    /// inside the expansion of the state its last edge leaves, so on a capped graph only the
    /// states before that one have every move recorded.
    pub(super) fn expanded(&self) -> usize {
        match self.complete {
            true => self.states.len(),
            false => self.edges().last().map_or(0, |e| e.from as usize),
        }
    }

    /// The search for one binding: `N`, its components, the fair ends, and the backward walk.
    /// `adjacency` is the whole graph's, which the bindings of a property share. `None` past
    /// the clock's deadline.
    fn avoid(
        &self,
        adjacency: &Adjacency,
        fair: &FairSteps,
        goal: &Pred,
        b: &[u8],
        rule: StopRule,
        clock: Clock,
    ) -> Option<Avoid> {
        let ts = &self.system;
        let n = self.states.len();
        let expanded = self.expanded();
        let in_n: Vec<bool> = self
            .states
            .iter()
            .enumerate()
            .map(|(k, s)| (!clock.past_at(k)).then(|| !ts.holds_bound(goal, &s, b)))
            .collect::<Option<_>>()?;
        let inside = |e: &Edge| in_n[e.from as usize] && in_n[e.to as usize];
        let (comp, count) = adjacency.components_within(|s| in_n[s as usize]);
        if clock.past() {
            return None;
        }
        let w = fair.words;
        let mut size = vec![0u32; count];
        let mut open = vec![false; count];
        let mut always = vec![!0u64; count * w];
        for s in (0..n).filter(|&s| in_n[s]) {
            let c = comp[s] as usize;
            size[c] += 1;
            open[c] |= s >= expanded;
            for (acc, en) in always[c * w..][..w].iter_mut().zip(fair.enabled(id32(s))) {
                *acc &= en;
            }
        }
        let mut taken = vec![0u64; count * w];
        // Only a component of two states or more can hold a fair cycle.
        if size.iter().any(|s| *s >= 2) {
            self.edges().iter().filter(inside).for_each(|e| {
                let c = comp[e.from as usize];
                if e.from != e.to && c == comp[e.to as usize] {
                    set(
                        &mut taken[c as usize * w..],
                        fair.instance[e.binding as usize],
                    );
                }
            });
        }
        let fair_cycle: Vec<bool> = (0..count)
            .map(|c| {
                let range = c * w..(c + 1) * w;
                size[c] >= 2
                    && !open[c]
                    && !dropped("fair_components")
                    && always[range.clone()]
                        .iter()
                        .zip(&taken[range])
                        .all(|(en, tk)| en & !tk == 0)
            })
            .collect();
        let stops: Vec<bool> = (0..n)
            .map(|s| {
                in_n[s]
                    && s < expanded
                    && match rule {
                        StopRule::Fair(Fairness::Plain) => {
                            fair.enabled(id32(s)).iter().all(|w| *w == 0)
                        }
                        StopRule::Fair(Fairness::WfNext) => !fair.moves_on[s],
                        StopRule::Looping(looping) => {
                            fair.enabled(id32(s)).iter().all(|w| *w == 0)
                                && (!fair.moves_on[s] || looping[s])
                        }
                    }
            })
            .collect();
        if clock.past() {
            return None;
        }
        let mut toward = vec![NONE; n];
        let mut queue = VecDeque::new();
        for s in 0..n {
            if stops[s] || (in_n[s] && fair_cycle[comp[s] as usize]) {
                toward[s] = id32(s);
                queue.push_back(id32(s));
            }
        }
        while let Some(at) = queue.pop_front() {
            for &from in adjacency.preds(at) {
                if in_n[from as usize] && toward[from as usize] == NONE {
                    toward[from as usize] = at;
                    queue.push_back(from);
                }
            }
        }
        let avoid = Avoid {
            comp,
            fair_cycle,
            toward,
            stops,
        };
        #[cfg(feature = "shadow")]
        {
            let alone = self.avoid_alone(fair, goal, b, rule, Clock(None));
            assert!(
                alone.as_ref() == Some(&avoid),
                "shadow: avoid: the witness of a binding on {n} states is not the one its own lists give"
            );
            crate::shadow::compared(crate::shadow::Twin::SharedAdjacency);
        }
        Some(avoid)
    }

    /// The lasso from `start`: the BFS path to it, a shortest walk inside `N` to the nearest
    /// end, and for a component a loop that covers every fair instance and returns.
    fn lasso(&self, fair: &FairSteps, avoid: &Avoid, start: u32) -> Lasso {
        let (first, walk, tail) = self.walk(fair, avoid, start);
        let mut states = vec![self.states.at(first as usize).into_state()];
        let mut actions = Vec::with_capacity(walk.len());
        let steps = match tail {
            Loop::Stutter => walk.len(),
            Loop::Back { .. } => walk.len() - 1,
        };
        for (k, e) in walk.iter().enumerate() {
            actions.push(self.bindings[e.binding as usize].0);
            if k < steps {
                states.push(self.states.at(e.to as usize).into_state());
            }
        }
        Lasso {
            states,
            actions,
            tail,
        }
    }

    /// The lasso from `start` as a walk of edges from its first state: with `Loop::Back`,
    /// the last edge returns to the state the loop starts at.
    fn walk(&self, fair: &FairSteps, avoid: &Avoid, start: u32) -> (u32, Vec<Edge>, Loop) {
        let mut walk: Vec<Edge> = self.path_to(start);
        let mut at = start;
        while avoid.toward[at as usize] != at {
            let to = avoid.toward[at as usize];
            walk.push(self.edge_between(at, to));
            at = to;
        }
        let end = at;
        let first = walk.first().map_or(start, |e| e.from);
        let tail = if avoid.stops[end as usize] {
            Loop::Stutter
        } else {
            debug_assert!(avoid.fair_cycle[avoid.comp[end as usize] as usize]);
            let entry = walk.len() + 1;
            walk.extend(self.fair_loop(fair, avoid, end));
            Loop::Back { to: entry }
        };
        (first, walk, tail)
    }

    /// A walk inside `end`'s component from `end` back to it that, for each fair instance,
    /// takes a move of it or passes a state where it is disabled: each time to the nearest
    /// state or move that covers an instance not yet covered, then back by a shortest walk.
    fn fair_loop(&self, fair: &FairSteps, avoid: &Avoid, end: u32) -> Vec<Edge> {
        let c = avoid.comp[end as usize];
        let w = fair.words;
        let mut all = vec![0u64; w];
        (0..id32(fair.count)).for_each(|a| set(&mut all, a));
        let mut covered = vec![0u64; w];
        let visit = |covered: &mut [u64], s: u32| {
            for (cv, en) in covered.iter_mut().zip(fair.enabled(s)) {
                *cv |= !en;
            }
        };
        visit(&mut covered, end);
        let done = |covered: &[u64]| covered.iter().zip(&all).all(|(cv, a)| cv & a == *a);
        let mut walk: Vec<Edge> = Vec::new();
        let mut at = end;
        while !done(&covered) {
            let path = self.walk_in(avoid, c, at, |target| match target {
                Target::State(s) => fair
                    .enabled(s)
                    .iter()
                    .zip(&covered)
                    .zip(&all)
                    .any(|((en, cv), a)| !en & !cv & a != 0),
                Target::Edge(e) => {
                    let a = fair.instance[e.binding as usize];
                    a != NONE && covered[a as usize / 64] & (1 << (a % 64)) == 0
                }
            });
            for e in &path {
                set(&mut covered, fair.instance[e.binding as usize]);
                visit(&mut covered, e.to);
            }
            at = path
                .last()
                .expect("a fair component covers every instance")
                .to;
            walk.extend(path);
        }
        if walk.is_empty() {
            walk = self.walk_in(avoid, c, end, |target| matches!(target, Target::State(_)));
            at = walk[0].to;
        }
        if at != end {
            walk.extend(self.walk_in(
                avoid,
                c,
                at,
                |target| matches!(target, Target::State(s) if s == end),
            ));
        }
        walk
    }

    /// A shortest walk inside component `c` from `from` to the first state or move `wanted`
    /// accepts, the move included. `from` itself is not offered.
    fn walk_in(
        &self,
        avoid: &Avoid,
        c: u32,
        from: u32,
        wanted: impl Fn(Target) -> bool,
    ) -> Vec<Edge> {
        let mut via: FastMap<u32, Option<Edge>> = FastMap::default();
        via.insert(from, None);
        let mut queue = VecDeque::from([from]);
        let path_to = |via: &FastMap<u32, Option<Edge>>, mut at: u32, last: Option<Edge>| {
            let mut path: Vec<Edge> = last.into_iter().collect();
            while let Some(Some(e)) = via.get(&at) {
                path.push(*e);
                at = e.from;
            }
            path.reverse();
            path
        };
        while let Some(at) = queue.pop_front() {
            if at != from && wanted(Target::State(at)) {
                return path_to(&via, at, None);
            }
            for e in self.edges_from(at) {
                // A component of `N` holds only states of `N`.
                if e.to == e.from || avoid.comp[e.to as usize] != c {
                    continue;
                }
                if wanted(Target::Edge(&e)) {
                    return path_to(&via, at, Some(e));
                }
                if let Entry::Vacant(slot) = via.entry(e.to) {
                    slot.insert(Some(e));
                    queue.push_back(e.to);
                }
            }
        }
        panic!("no walk inside the component reaches what it covers")
    }

    /// The moves from `at`, in the order BFS found them.
    fn edges_from(&self, at: u32) -> super::EdgeIter<'_> {
        self.edges().from_state(at)
    }

    /// The first move from `from` to `to`.
    fn edge_between(&self, from: u32, to: u32) -> Edge {
        self.edges_from(from)
            .find(|e| e.to == to)
            .expect("the adjacency holds only recorded moves")
    }
}

#[cfg(feature = "shadow")]
impl ComponentRun {
    /// Per binding of `properties()[i]`, in `binder_slots` order: per state, whether the goal
    /// fails there, and whether it can avoid the goal forever under `fairness`. What the twin
    /// of `OrbitRun::decide_liveness` holds the pairs to.
    pub(crate) fn liveness_reference(
        &self,
        i: usize,
        fairness: Fairness,
    ) -> Vec<(Vec<bool>, Vec<bool>)> {
        let ts = &self.system;
        let p = &ts.properties()[i];
        let goal = match &p.formula {
            Ltl::Eventually(g) | Ltl::LeadsTo(_, g) => g,
            other => panic!("liveness_reference on {:?}", other.kind()),
        };
        let fair = self.fair_steps(i);
        ts.binder_slots(&p.binders)
            .map(|b| {
                let rule = StopRule::Fair(fairness);
                let avoid = self
                    .avoid(
                        &self.graph().adjacency(),
                        &fair,
                        goal,
                        &b,
                        rule,
                        Clock(None),
                    )
                    .expect("no deadline");
                let in_n = self
                    .states
                    .iter()
                    .map(|s| !ts.holds_bound(goal, &s, &b))
                    .collect();
                (in_n, avoid.toward.iter().map(|&t| t != NONE).collect())
            })
            .collect()
    }
}

/// Sets bit `a` of `bits`, unless `a` is `NONE`.
fn set(bits: &mut [u64], a: u32) {
    if a != NONE {
        bits[a as usize / 64] |= 1 << (a % 64);
    }
}

/// What a walk inside a component looks for.
#[derive(Clone, Copy)]
enum Target<'a> {
    State(u32),
    Edge(&'a Edge),
}
