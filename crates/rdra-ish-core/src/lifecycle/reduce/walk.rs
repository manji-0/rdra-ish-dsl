//! The walks of S a lift takes (`lift.rs`): from an initial state of a class, along rises and
//! along shortest silent paths into a class.
//!
//! `Stored` walks the graph of a complete run of S. `Lazy` generates the moves of the states
//! it meets, in the order BFS reads them, so it finds the same path without the run; it needs
//! the class of a state, which the partition of the engine's set gives, the states a run of S left,
//! or an S that is one class (`Basis`).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use super::basis::{lock, partition_of, Basis, ClassOf, OfRun};
use super::extended::Extended;
use super::partition::{partition, Succ};
use super::*;
use crate::fasthash::FastSet;
use crate::lifecycle::explore::{Caps, Checks, ComponentRun, Edge, OrbitRun};
use crate::lifecycle::narrow::id32;
use crate::lifecycle::symbolic::partition::SymPartition;
use crate::lifecycle::trace::ReplayError;

/// A complete run of S: the one the cache holds or a new one, plain or up to `H`.
enum Graph {
    Plain(Arc<ComponentRun>),
    UpToH(Box<OrbitRun>),
}

impl Graph {
    fn run(&self) -> &ComponentRun {
        match self {
            Graph::Plain(run) => run,
            Graph::UpToH(orbits) => orbits.quotient_graph(),
        }
    }
}

/// The class of each state of a run.
enum Labels {
    /// By a partition of the run, whose blocks the reduction numbers its own way.
    Fresh {
        blocks: Vec<u32>,
        block_of_class: HashMap<u32, u32>,
    },
    /// As the reduction's classes were read off the run (`Basis::Run`).
    Held(Arc<Vec<u32>>),
}

impl Labels {
    fn at(&self, i: usize) -> u32 {
        match self {
            Labels::Fresh { blocks, .. } => blocks[i],
            Labels::Held(class) => class[i],
        }
    }

    fn label(&self, class: u32) -> Option<u32> {
        match self {
            Labels::Fresh { block_of_class, .. } => block_of_class.get(&class).copied(),
            Labels::Held(_) => Some(class),
        }
    }
}

/// A walk over the graph of a run of S.
pub(super) struct Stored<'a> {
    graph: Graph,
    labels: Labels,
    ext: &'a Extended,
    initial: usize,
    first: u32,
    at: u32,
    /// The stored edges taken, for the lift up to `H`.
    edges: Vec<Edge>,
}

impl<'a> Stored<'a> {
    /// Over a new run of `sub`, `r`'s extended sub-lifecycle `ext` under its own reduction.
    pub(super) fn fresh(r: &Reduction, ext: &'a Extended, sub: &TransitionSystem) -> Self {
        // S up to `H` when the quotient was (#212 phase 2): a plain run of it stopped at the
        // memory limit. Its stored graph stands for S's as `Classes::of` read it, and the S
        // path found on it is lifted to concrete S states before it is spliced in.
        let caps = Caps::new(usize::MAX, usize::MAX);
        let graph = match r.up_to_h {
            true => Graph::UpToH(Box::new(sub.clone().run_orbits_fixing(
                caps,
                Checks::none(),
                &ext.fixed(),
            ))),
            false => Graph::Plain(Arc::new(sub.clone().run(caps))),
        };
        let run = graph.run();
        let blocks = partition(ext, &run.system, run).blocks;
        let block_of_class = r.rep_blocks(run, &blocks).collect();
        let labels = Labels::Fresh {
            blocks,
            block_of_class,
        };
        Self::over(graph, labels, ext, sub)
    }

    fn over(graph: Graph, labels: Labels, ext: &'a Extended, sub: &TransitionSystem) -> Self {
        let initial = sub.initial_states().len().min(graph.run().states.len());
        Stored {
            graph,
            labels,
            ext,
            initial,
            first: 0,
            at: 0,
            edges: Vec::new(),
        }
    }

    fn take(&mut self, e: Edge) -> Step {
        let run = self.graph.run();
        let (act, params) = run.step(&e);
        let step = (
            act,
            params.into(),
            run.states.at(e.to as usize).into_state(),
        );
        self.at = e.to;
        self.edges.push(e);
        step
    }
}

/// The class of a state of S, without a run.
enum Oracle<'a> {
    /// S is one class (`Classes::unobserved`).
    One,
    Set(&'a SymPartition),
    /// The states a run of S left.
    States(Arc<ClassOf>),
}

impl Oracle<'_> {
    /// The block of a state of S, and `None` for a state the set does not hold.
    fn block(&self, s: &StateSlice) -> Option<u32> {
        match self {
            Oracle::One => Some(0),
            Oracle::Set(sym) => Some(sym.block(&s.0)).filter(|b| *b != 0),
            Oracle::States(of) => of.of(s),
        }
    }
}

/// A walk over states of S generated as it goes.
pub(super) struct Lazy<'a> {
    oracle: Oracle<'a>,
    r: &'a Reduction,
    ext: &'a Extended,
    sub: &'a TransitionSystem,
    at: State,
}

pub(super) enum Walk<'a> {
    Stored(Stored<'a>),
    Lazy(Lazy<'a>),
}

impl<'a> Walk<'a> {
    /// The cheapest walk of `r`'s S that `basis` allows.
    pub(super) fn of(
        r: &'a Reduction,
        ext: &'a Extended,
        sub: &'a TransitionSystem,
        basis: Option<&'a Basis>,
    ) -> Self {
        let lazy = |oracle| {
            Walk::Lazy(Lazy {
                oracle,
                r,
                ext,
                sub,
                at: sub.base_state(),
            })
        };
        if r.up_to_h {
            return Walk::Stored(Stored::fresh(r, ext, sub));
        }
        if r.obs.is_empty() {
            return lazy(Oracle::One);
        }
        match basis {
            Some(Basis::Run(of)) => {
                let of = lock(of).clone();
                match of {
                    OfRun::Graph(run, class) => {
                        if let Some(run) = run.upgrade() {
                            let (graph, labels) = (Graph::Plain(run), Labels::Held(class));
                            return Walk::Stored(Stored::over(graph, labels, ext, sub));
                        }
                    }
                    OfRun::States(class) => return lazy(Oracle::States(class)),
                    OfRun::Gone => {}
                }
            }
            Some(Basis::Set(held)) => {
                if let Some(sym) = partition_of(held, ext, sub) {
                    return lazy(Oracle::Set(sym));
                }
            }
            None => {}
        }
        Walk::Stored(Stored::fresh(r, ext, sub))
    }

    /// Stands at the first initial state of `class` and returns it; `None` when it has none.
    /// A run reaches its initial states first, in order, and keeps each state once, so a
    /// state's index is where it sits.
    pub(super) fn start(&mut self, class: u32) -> Option<State> {
        match self {
            Walk::Stored(w) => {
                let label = w.labels.label(class)?;
                let at = (0..w.initial).find(|&i| w.labels.at(i) == label)?;
                (w.first, w.at) = (id32(at), id32(at));
                Some(w.graph.run().states.at(at).into_state())
            }
            Walk::Lazy(w) => {
                let block = w.oracle.block(StateSlice::new(w.r.rep(class)))?;
                w.at = (w.sub.initial_states().into_iter())
                    .find(|s| w.oracle.block(s) == Some(block))?;
                Some(w.at.clone())
            }
        }
    }

    /// The bytes of the inputs in `s`, a state of S.
    pub(super) fn inputs_of(&self, s: &State) -> State {
        match self {
            Walk::Stored(w) => w.graph.run().system.project(s, &w.ext.inputs_local),
            Walk::Lazy(w) => w.sub.project(s, &w.ext.inputs_local),
        }
    }

    /// The bytes of the inputs where the walk stands.
    pub(super) fn inputs(&self) -> State {
        match self {
            Walk::Stored(w) => self.inputs_of(&w.graph.run().states.at(w.at as usize).into_state()),
            Walk::Lazy(w) => self.inputs_of(&w.at),
        }
    }

    /// Takes the first rise that leaves the inputs at `inputs`.
    pub(super) fn rise(&mut self, inputs: &[u8]) -> Option<Step> {
        match self {
            Walk::Stored(w) => {
                let run = w.graph.run();
                let of = |to: u32| {
                    (run.system).project(&run.states.at(to as usize), &w.ext.inputs_local)
                };
                let e = Succ::new(run, &w.ext.rise)
                    .rises_from(w.at)
                    .find(|e| *of(e.to).0 == *inputs)?;
                Some(w.take(e))
            }
            Walk::Lazy(w) => {
                let m = (w.sub.moves(&w.at)).find(|m| {
                    w.ext.rise[m.act.index()]
                        && *w.sub.project(&m.next, &w.ext.inputs_local).0 == *inputs
                })?;
                w.at = m.next.clone();
                Some((m.act, m.params, m.next))
            }
        }
    }

    /// Takes the BFS path over silent moves to the first state of `class`.
    pub(super) fn enter(&mut self, class: u32) -> Option<Vec<Step>> {
        match self {
            Walk::Stored(w) => {
                let label = w.labels.label(class)?;
                let path = Succ::new(w.graph.run(), &w.ext.rise)
                    .shortest_path(w.at, |i| w.labels.at(i as usize) == label)?;
                Some(path.into_iter().map(|e| w.take(e)).collect())
            }
            Walk::Lazy(w) => w.enter(class),
        }
    }

    /// The walk's start and steps in concrete S states: up to `H` they run through stored
    /// forms, and are lifted (`OrbitRun::lift_path`). `H` keeps the inputs, so a rise's
    /// concrete step sets the inputs its stored edge does.
    pub(super) fn concrete(&self, s0: &State, steps: Vec<Step>) -> Result<Vec<Step>, ReplayError> {
        let Walk::Stored(Stored {
            graph: Graph::UpToH(orbits),
            first,
            edges,
            ..
        }) = self
        else {
            return Ok(steps);
        };
        let (start, concrete) = orbits.lift_path(*first, edges)?;
        match start == *s0 {
            true => Ok(concrete),
            false => Err(ReplayError::NotInitial),
        }
    }
}

impl Lazy<'_> {
    /// `Succ::shortest_path` over generated moves: the same path, since a run's edges are the
    /// moves of each state in this order.
    fn enter(&mut self, class: u32) -> Option<Vec<Step>> {
        let block = self.oracle.block(StateSlice::new(self.r.rep(class)))?;
        let done = |s: &State| self.oracle.block(s) == Some(block);
        if done(&self.at) {
            return Some(Vec::new());
        }
        // Each state met, by the number of the state it was met from and the move.
        let mut met: FastSet<Box<[u8]>> = FastSet::default();
        met.insert(self.at.0.clone());
        let mut from: Vec<(usize, Step)> = Vec::new();
        let mut queue = VecDeque::from([(0, self.at.clone())]);
        while let Some((n, s)) = queue.pop_front() {
            for m in self.sub.moves(&s) {
                if self.ext.rise[m.act.index()] || met.contains(&m.next.0) {
                    continue;
                }
                met.insert(m.next.0.clone());
                let found = done(&m.next);
                from.push((n, (m.act, m.params, m.next.clone())));
                if !found {
                    queue.push_back((from.len(), m.next));
                    continue;
                }
                self.at = m.next;
                let mut path = Vec::new();
                let mut at = from.len();
                while at != 0 {
                    let (before, step) = &from[at - 1];
                    path.push(step.clone());
                    at = *before;
                }
                path.reverse();
                return Some(path);
            }
        }
        None
    }
}
