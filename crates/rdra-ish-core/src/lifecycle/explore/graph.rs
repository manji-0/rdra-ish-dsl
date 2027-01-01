//! The graph both engines hand to findings, and the run's edge, path and trace readers.

use crate::lifecycle::expr::State;
use crate::lifecycle::narrow::id32;
use crate::lifecycle::offsets::Offsets;
use crate::lifecycle::reduce::Step;
use crate::lifecycle::trace::{ReplayError, Trace};
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;

use super::{AnEdge, ComponentRun, Edge, Edges, Ends, Graph, GraphEdges, Reach, States};
use crate::lifecycle::types::{AfterStep, Pred};
use crate::memory::Charge;

impl<'a> GraphEdges<'a> {
    fn iter(self) -> GraphEdgeIter<'a> {
        match self {
            GraphEdges::Run(edges) => GraphEdgeIter::Run(edges.iter()),
            GraphEdges::Labelled(edges) => GraphEdgeIter::Labelled(edges.iter()),
        }
    }
}

/// A graph's edges, from a run's list or a labelled list, each read on its own path so that
/// a fold over the run's list takes `EdgeIter::fold`.
enum GraphEdgeIter<'a> {
    Run(super::EdgeIter<'a>),
    Labelled(std::slice::Iter<'a, Edge>),
}

impl Iterator for GraphEdgeIter<'_> {
    type Item = Edge;

    fn next(&mut self) -> Option<Edge> {
        match self {
            GraphEdgeIter::Run(it) => it.next(),
            GraphEdgeIter::Labelled(it) => it.next().copied(),
        }
    }

    fn fold<B, F: FnMut(B, Edge) -> B>(self, init: B, f: F) -> B {
        match self {
            GraphEdgeIter::Run(it) => it.fold(init, f),
            GraphEdgeIter::Labelled(it) => it.copied().fold(init, f),
        }
    }
}

impl Graph<'_> {
    /// Every move as `(from, to, action)`, self-loops and repeats included.
    pub fn edges(&self) -> impl Iterator<Item = (u32, u32, ActId)> + '_ {
        self.edges
            .iter()
            .map(|e| (e.from, e.to, self.bindings[e.binding as usize].0))
    }

    /// Every move as `(from, to)`, self-loops and repeats included.
    pub(crate) fn pairs(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.edges.iter().map(|e| (e.from, e.to))
    }

    /// Every move as `(from, to, action, params)`, each param's slot from 0, self-loops and
    /// repeats included. A graph of another engine's moves names no params.
    pub fn bound_edges(&self) -> impl Iterator<Item = (u32, u32, ActId, &[u8])> + '_ {
        self.edges.iter().map(|e| {
            let (act, params) = &self.bindings[e.binding as usize];
            (e.from, e.to, *act, &params[..])
        })
    }

    /// The distinct successors and predecessors of every state, self-loops left out, for the
    /// passes that walk the graph rather than replay a run (`can_reach`, deadlock).
    ///
    /// The two directions are built side by side when the process has a helper to spare
    /// (`parallel::Helpers`): on the largest cone of food-permit-ops this runs after the BFS
    /// on its own, on the run's critical path (#296 item 3.1 part 3). A `shadow` build holds
    /// the result to the one built a direction after the other.
    pub fn adjacency(&self) -> Adjacency {
        let moves = || self.edges.iter().map(|e| (e.from, e.to));
        let helpers = crate::parallel::Helpers::take();
        let adjacency = Adjacency::side_by_side(self.states.len(), moves, helpers.count() > 0);
        drop(helpers);
        #[cfg(feature = "shadow")]
        {
            assert!(
                adjacency == Adjacency::new(self.states.len(), moves),
                "shadow: Graph::adjacency of {} states: the directions built side by side differ",
                self.states.len()
            );
            crate::shadow::compared(crate::shadow::Twin::SideBySideAdjacency);
        }
        adjacency
    }

    /// The predecessors of every state alone, as `adjacency` builds them: all that
    /// `mark_backward` reads. `forward` adds the successors once a reader needs them, so a
    /// pass that walks forward only from a finding it reports builds them only then. A
    /// `shadow` build holds the result to `Adjacency::new`'s predecessors.
    pub(crate) fn backward(&self) -> Adjacency {
        let n = self.states.len();
        let adjacency = Adjacency {
            succs: None,
            preds: Csr::new(n, || {
                (self.pairs().filter(|(from, to)| from != to)).map(|(from, to)| (to, from))
            }),
        };
        #[cfg(feature = "shadow")]
        {
            assert!(
                adjacency.preds == Adjacency::new(n, || self.pairs()).preds,
                "shadow: Graph::backward of {n} states: the predecessors differ"
            );
            crate::shadow::compared(crate::shadow::Twin::BackwardAdjacency);
        }
        adjacency
    }

    /// The bytes `backward` holds at its peak: its counts, the row starts and their copy it
    /// fills from, and four bytes per move before repeats go.
    pub(crate) fn backward_bytes(&self) -> u64 {
        let rows = self.states.len() as u64 + 1;
        let moves = match self.edges {
            GraphEdges::Run(edges) => edges.len(),
            GraphEdges::Labelled(edges) => edges.len(),
        } as u64;
        let start = match u32::try_from(moves) {
            Ok(_) => 4,
            Err(_) => 8,
        };
        rows * (4 + 2 * start) + 4 * moves
    }

    /// `bytes` more held beside the run while the result lives, charged to the run's pool;
    /// `None`, taking nothing, when the pool has less left. A graph under no pool holds any.
    pub(crate) fn hold(&self, bytes: u64) -> Option<Hold> {
        match self.pool {
            None => Some(Hold(None)),
            Some(pool) => Charge::hold(pool, bytes).map(|c| Hold(Some(c))),
        }
    }

    /// The run's own moves, by state: `None` on another engine's moves.
    pub(crate) fn run_edges(&self) -> Option<super::Edges<'_>> {
        match self.edges {
            GraphEdges::Run(edges) => Some(edges),
            GraphEdges::Labelled(_) => None,
        }
    }

    /// `at` and every state a path from it reaches, in the order a breadth-first search finds
    /// them, `at` first, each state's successors ascending: `Adjacency::forward_from` read off
    /// the run's own moves, so that no successor lists are built.
    pub(crate) fn reach_from(&self, at: u32) -> Vec<u32> {
        let Some(edges) = self.run_edges() else {
            let n = self.states.len();
            return Adjacency::new(n, || self.pairs()).forward_from(at, |_| true);
        };
        let mut seen = vec![false; self.states.len()];
        let mut order = vec![at];
        seen[at as usize] = true;
        let mut next = 0;
        let mut succs: Vec<u32> = Vec::new();
        while let Some(&s) = order.get(next) {
            next += 1;
            succs.clear();
            edges.from_state(s).for_each(|e| succs.push(e.to));
            succs.sort_unstable();
            succs.dedup();
            for &to in &succs {
                if !seen[to as usize] {
                    seen[to as usize] = true;
                    order.push(to);
                }
            }
        }
        #[cfg(feature = "shadow")]
        {
            let n = self.states.len();
            let want = Adjacency::new(n, || self.pairs()).forward_from(at, |_| true);
            assert!(
                order == want,
                "shadow: Graph::reach_from({at}) of {n} states: the states differ from the successor lists'"
            );
            crate::shadow::compared(crate::shadow::Twin::BackwardAdjacency);
        }
        order
    }

    /// Adds the successors to `adjacency`, one `backward` built of this graph, when it has
    /// none. A `shadow` build holds the whole to `Adjacency::new`.
    pub(crate) fn forward(&self, adjacency: &mut Adjacency) {
        if adjacency.succs.is_some() {
            return;
        }
        let n = self.states.len();
        adjacency.succs = Some(Csr::new(n, || self.pairs().filter(|(from, to)| from != to)));
        #[cfg(feature = "shadow")]
        {
            assert!(
                *adjacency == Adjacency::new(n, || self.pairs()),
                "shadow: Graph::forward of {n} states: the adjacency differs"
            );
            crate::shadow::compared(crate::shadow::Twin::BackwardAdjacency);
        }
    }
}

/// What a reader holds over a graph, charged to the run's pool until dropped (`Graph::hold`).
pub(crate) struct Hold(#[allow(dead_code)] Option<Charge>);

/// A graph's moves by state, in both directions, self-loops and repeats left out. Compressed:
/// 4 bytes per move for each direction.
#[cfg_attr(feature = "shadow", derive(PartialEq))]
pub struct Adjacency {
    /// `None` on one built backward alone (`Graph::backward`) until `Graph::forward` adds it.
    succs: Option<Csr>,
    preds: Csr,
}

impl Adjacency {
    /// From `n` states and the `(from, to)` moves `moves` yields, each time it is called.
    pub(crate) fn new<I: Iterator<Item = (u32, u32)>>(n: usize, moves: impl Fn() -> I) -> Self {
        let moves = || moves().filter(|(from, to)| from != to);
        Adjacency {
            succs: Some(Csr::new(n, moves)),
            preds: Csr::new(n, || moves().map(|(from, to)| (to, from))),
        }
    }

    /// `new`, the predecessors built on a thread of their own beside the successors when
    /// `split`.
    fn side_by_side<I: Iterator<Item = (u32, u32)>>(
        n: usize,
        moves: impl Fn() -> I + Sync,
        split: bool,
    ) -> Self {
        if !split {
            return Adjacency::new(n, moves);
        }
        let moves = || moves().filter(|(from, to)| from != to);
        std::thread::scope(|scope| {
            let preds = crate::stack::spawn_scoped(scope, || {
                Csr::new(n, || moves().map(|(from, to)| (to, from)))
            });
            let succs = Csr::new(n, moves);
            Adjacency {
                succs: Some(succs),
                preds: preds
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            }
        })
    }

    /// The states one move from `at` reaches, in ascending order.
    pub fn succs(&self, at: u32) -> &[u32] {
        self.forward().of(at)
    }

    /// The successors; panics on one built backward alone that `Graph::forward` has not
    /// completed.
    fn forward(&self) -> &Csr {
        (self.succs.as_ref()).expect("an adjacency built backward alone reads no successor")
    }

    /// The states one move from which `at` is reached, in ascending order.
    pub fn preds(&self, at: u32) -> &[u32] {
        self.preds.of(at)
    }

    /// `at` and every state a path from it through states `within` holds reaches, in the
    /// order a breadth-first search finds them, `at` first.
    pub(crate) fn forward_from(&self, at: u32, within: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut seen = vec![false; self.preds.start.rows()];
        let mut order = vec![at];
        seen[at as usize] = true;
        let mut next = 0;
        while let Some(&s) = order.get(next) {
            next += 1;
            for &to in self.succs(s) {
                if within(to) && !seen[to as usize] {
                    seen[to as usize] = true;
                    order.push(to);
                }
            }
        }
        order
    }

    /// Marks every state from which a path through states `within` holds reaches a marked
    /// state. `starts` are the states `marked` holds on entry.
    pub(crate) fn mark_backward(
        &self,
        marked: &mut [bool],
        mut starts: Vec<u32>,
        within: impl Fn(u32) -> bool,
    ) {
        while let Some(at) = starts.pop() {
            for &p in self.preds(at) {
                if !marked[p as usize] && within(p) {
                    marked[p as usize] = true;
                    starts.push(p);
                }
            }
        }
    }

    /// The strongly connected components of the forward graph by iterative Tarjan: each
    /// state's component, numbered in the order the components close (a component comes
    /// before every component that reaches it), and the number of components.
    pub fn components(&self) -> (Vec<u32>, usize) {
        self.components_within(|_| true)
    }

    /// `components` of the moves between states `inside` holds. A state it does not hold is a
    /// component of its own.
    pub(crate) fn components_within(&self, inside: impl Fn(u32) -> bool) -> (Vec<u32>, usize) {
        const UNSEEN: u32 = u32::MAX;
        let n = self.preds.start.rows();
        let mut index = vec![UNSEEN; n];
        let mut low = vec![0u32; n];
        let mut comp = vec![UNSEEN; n];
        let mut stack: Vec<u32> = Vec::new();
        let mut call: Vec<(u32, usize)> = Vec::new();
        let (mut counter, mut count) = (0u32, 0u32);
        for root in 0..id32(n) {
            if index[root as usize] != UNSEEN {
                continue;
            }
            call.push((root, 0));
            while let Some(&(at, next)) = call.last() {
                let a = at as usize;
                if next == 0 {
                    index[a] = counter;
                    low[a] = counter;
                    counter += 1;
                    stack.push(at);
                }
                let to = match inside(at) {
                    true => self.forward().of(at).get(next),
                    false => None,
                };
                if let Some(&to) = to {
                    call.last_mut().expect("just read").1 += 1;
                    if !inside(to) {
                        continue;
                    }
                    let t = to as usize;
                    if index[t] == UNSEEN {
                        call.push((to, 0));
                    } else if comp[t] == UNSEEN {
                        low[a] = low[a].min(index[t]);
                    }
                    continue;
                }
                call.pop();
                if let Some(&(parent, _)) = call.last() {
                    low[parent as usize] = low[parent as usize].min(low[a]);
                }
                if low[a] == index[a] {
                    while let Some(member) = stack.pop() {
                        comp[member as usize] = count;
                        if member == at {
                            break;
                        }
                    }
                    count += 1;
                }
            }
        }
        (comp, count as usize)
    }
}

/// One direction of the moves: `next[start[at]..start[at + 1]]` are the targets of `at`.
#[cfg_attr(feature = "shadow", derive(PartialEq))]
struct Csr {
    start: Offsets,
    next: Vec<u32>,
}

impl Csr {
    /// From `n` states and the `(from, to)` pairs `pairs` yields, each time it is called.
    fn new<I: Iterator<Item = (u32, u32)>>(n: usize, pairs: impl Fn() -> I) -> Self {
        let mut counts = vec![0u32; n + 1];
        // `for_each`, not `for`: a run's edges fold a state at a time (`EdgeIter::fold`).
        pairs().for_each(|(from, _)| counts[from as usize + 1] += 1);
        let mut start = Offsets::from_counts(counts);
        let mut fill = start.clone();
        let mut next = vec![0u32; start.get(n)];
        pairs().for_each(|(from, to)| next[fill.bump(from as usize)] = to);
        // Sort each row and drop repeats, closing the gaps in place.
        let mut kept = 0usize;
        let mut from = 0usize;
        for at in 0..n {
            let row = from..start.get(at + 1);
            from = row.end;
            next[row.clone()].sort_unstable();
            start.set(at, kept);
            let mut last = None;
            for i in row {
                if last != Some(next[i]) {
                    last = Some(next[i]);
                    next[kept] = next[i];
                    kept += 1;
                }
            }
        }
        start.set(n, kept);
        next.truncate(kept);
        Csr { start, next }
    }

    fn of(&self, at: u32) -> &[u32] {
        &self.next[self.start.row(at as usize)]
    }
}

/// Moves another engine found, each naming its action but not its params, so that its graph
/// gets the findings BFS gets.
pub struct LabelledEdges {
    edges: Vec<Edge>,
    bindings: Vec<(ActId, Box<[u8]>)>,
}

impl LabelledEdges {
    /// `(from, to, action)` moves of `ts`, between indices of the states the graph will have.
    pub fn new(ts: &TransitionSystem, moves: impl IntoIterator<Item = (u32, u32, ActId)>) -> Self {
        LabelledEdges {
            edges: moves
                .into_iter()
                .map(|(from, to, act)| Edge {
                    from,
                    to,
                    binding: act.0.into(),
                })
                .collect(),
            bindings: ts.action_ids().map(|a| (a, Box::from([]))).collect(),
        }
    }

    pub fn graph<'a>(&'a self, states: &'a States, complete: bool) -> Graph<'a> {
        Graph {
            states,
            complete,
            edges: GraphEdges::Labelled(&self.edges),
            bindings: &self.bindings,
            pool: None,
        }
    }
}

impl ComponentRun {
    /// Every move from an expanded state, self-loops and repeats included, in discovery
    /// order. Panics on a run that stopped once every check failed
    /// (`Caps::stop_when_all_violated`), which keeps no edge list: nothing may read its graph.
    pub fn edges(&self) -> Edges<'_> {
        self.assert_held();
        self.steps.edges()
    }

    /// Whether the run keeps its edge list: every run but one that stops once every check
    /// fails.
    pub fn has_edges(&self) -> bool {
        self.steps.has_edges()
    }

    /// Moves read, self-loops and repeats included: the length of the edge list on a run
    /// that keeps one.
    pub fn moves(&self) -> u64 {
        self.steps.moves()
    }

    /// The graph findings read; panics on a run without an edge list, as `edges` does.
    pub fn graph(&self) -> Graph<'_> {
        Graph {
            states: &self.states,
            complete: self.complete,
            edges: GraphEdges::Run(self.edges()),
            bindings: &self.bindings,
            pool: self._charge.as_ref().map(|c| c.pool()),
        }
    }

    /// The action and its params on an edge: an `&Edge`, or a `Listed` as a `for` loop over
    /// `edges()` yields it.
    pub fn step(&self, edge: impl AnEdge) -> (ActId, &[u8]) {
        let (act, params) = &self.bindings[edge.edge().binding as usize];
        (*act, params)
    }

    /// The edge that first reached `states[at]`; `None` for an initial state.
    pub fn parent(&self, at: u32) -> Option<Edge> {
        self.steps.parent(at)
    }

    /// The BFS path from an initial state to `states[at]`, first edge first.
    pub fn path_to(&self, mut at: u32) -> Vec<Edge> {
        self.assert_held();
        let mut path = Vec::new();
        while let Some(edge) = self.parent(at) {
            path.push(edge);
            at = edge.from;
        }
        path.reverse();
        path
    }

    /// What the run's moves of `step.act` reached: whether one was read, whether one changes the
    /// state, and whether the target of one that does has a row of every entity
    /// the after-assert step `step` leaves unbound, of those it asks of. A self-loop is a
    /// stuttering step, which D17 does not check. A run with an edge list scans it; a run without one recorded it
    /// as it went, for every after-assert step of its system.
    pub fn step_ends(&self, step: &AfterStep) -> Ends {
        let scan = |edges: &mut dyn Iterator<Item = Edge>| {
            let mut ends = Ends::default();
            for e in edges {
                let (act, params) = self.step(&e);
                if act != step.act {
                    continue;
                }
                ends.ran = true;
                if e.from == e.to {
                    continue;
                }
                ends.moved = true;
                let to = self.states.at(e.to as usize);
                ends.with_rows = match step.of {
                    Pred::True => self.system.meets(&step.binders, &Pred::True, &to),
                    _ => {
                        let from = self.states.at(e.from as usize);
                        let mut rows = self.system.after_rows(step, params, &from, &to);
                        rows.next().is_some()
                    }
                };
                if ends.with_rows {
                    break;
                }
            }
            ends
        };
        match &self.ends {
            None => scan(&mut self.edges().iter()),
            Some(recorded) => {
                let ends = recorded.of(step);
                #[cfg(feature = "shadow")]
                {
                    let want = scan(&mut self.steps.twin_edges().iter().copied());
                    assert!(
                        ends == want,
                        "shadow: ComponentRun::step_ends({step:?}): recorded {ends:?}, reference {want:?}"
                    );
                    crate::shadow::compared(crate::shadow::Twin::StepEnds);
                }
                ends
            }
        }
    }

    /// The BFS path to `states[at]` in model terms: a shortest one, since BFS reaches states
    /// in depth order. On a reduced system the path is lifted (`TransitionSystem::lift`).
    pub fn trace_to(&self, at: u32) -> Result<Trace, ReplayError> {
        Ok(self.lifted_trace(at, None)?.0)
    }

    /// The trace of a violation: the path to the violating state, or for an after-assert the
    /// path to the step's source and the step itself. The step need not be on the BFS path to
    /// its target, which another path may reach first. Also the trace's last state.
    pub(super) fn trace_of(&self, reach: &Reach) -> Result<(Trace, State), ReplayError> {
        match reach {
            Reach::State { at, .. } => self.lifted_trace(*at, None),
            Reach::Step {
                from,
                act,
                params,
                to,
                ..
            } => self.lifted_trace(*from, Some((*act, params.clone(), to.clone()))),
        }
    }

    /// The path to `states[at]`, then `extra`, lifted and in model terms, with its last state.
    fn lifted_trace(&self, at: u32, extra: Option<Step>) -> Result<(Trace, State), ReplayError> {
        let path = self.path_to(at);
        let first = path.first().map_or(at, |e| e.from);
        self.lifted_path(first, &path, extra)
    }

    /// `path`, a walk of edges from `states[first]`, lifted and in model terms, with the lifted
    /// path's last state.
    pub(crate) fn trace_along_to(
        &self,
        first: u32,
        path: &[Edge],
    ) -> Result<(Trace, State), ReplayError> {
        self.lifted_path(first, path, None)
    }

    /// Before it lifts, the path replays through the run's own step relation from one of its
    /// initial states (agreement rule 3, claim N16 of docs/theory/claims.md); one that does
    /// not, or whose lift fails, is the `ReplayError`, a tool bug the caller reports as a
    /// fault.
    fn lifted_path(
        &self,
        first: u32,
        path: &[Edge],
        extra: Option<Step>,
    ) -> Result<(Trace, State), ReplayError> {
        let mut steps: Vec<Step> = path
            .iter()
            .map(|e| {
                let (act, params) = self.step(e);
                (
                    act,
                    params.into(),
                    self.states.at(e.to as usize).into_state(),
                )
            })
            .collect();
        steps.extend(extra);
        let first = self.states.at(first as usize).into_state();
        self.system.path_trace(&first, &steps)
    }
}

impl TransitionSystem {
    /// `steps` from `first`, a path of this system from one of its initial states, in model
    /// terms, with its last state, both lifted. The path replays through the step relation
    /// first (agreement rule 3, claim N16 of docs/theory/claims.md); one that does not, or
    /// whose lift fails, is the `ReplayError`, a tool bug the caller reports as a fault.
    pub(crate) fn path_trace(
        &self,
        first: &State,
        steps: &[Step],
    ) -> Result<(Trace, State), ReplayError> {
        replays(self, first, steps)?;
        let (start, steps) = self.lifted(first, steps)?;
        Ok((
            self.trace_from(&start, &steps),
            steps.last().map_or(start, |s| s.2.clone()),
        ))
    }
}

/// A lifted trace replays through the step relation (agreement rule 3): one that does not
/// is a tool bug, never a finding about the model, and is reported as a fault (claim N16). A step
/// that replays but binds other rows than it names fails at that step.
pub(super) fn replays(
    ts: &TransitionSystem,
    start: &State,
    steps: &[Step],
) -> Result<(), ReplayError> {
    let states: Vec<State> = std::iter::once(start.clone())
        .chain(steps.iter().map(|s| s.2.clone()))
        .collect();
    let actions: Vec<ActId> = steps.iter().map(|s| s.0).collect();
    ts.replay(states, &actions)?;
    // `replay` reads the actions only; the printed trace also names each step's rows.
    let mut at = start;
    for (i, (act, params, next)) in steps.iter().enumerate() {
        let found = ts
            .moves(at)
            .any(|m| m.act == *act && *m.params == **params && m.next.0 == next.0);
        if !found {
            return Err(ReplayError::NoMove {
                state: i + 2,
                action: *act,
            });
        }
        at = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Adjacency;

    fn adjacency(n: usize, moves: &[(u32, u32)]) -> Adjacency {
        Adjacency::new(n, || moves.iter().copied())
    }

    #[test]
    fn both_directions_drop_self_loops_and_repeats() {
        let a = adjacency(3, &[(0, 2), (0, 1), (0, 2), (1, 1), (2, 0)]);
        assert_eq!(a.succs(0), [1, 2]);
        assert_eq!(a.succs(1), [] as [u32; 0]);
        assert_eq!(a.preds(0), [2]);
        assert_eq!(a.preds(2), [0]);
        assert_eq!(a.preds(1), [0]);
    }

    #[test]
    fn components_group_cycles_and_close_sinks_first() {
        // 0 <-> 1 -> 2 <-> 3 -> 4, and 5 on its own with a self-loop.
        let a = adjacency(6, &[(0, 1), (1, 0), (1, 2), (2, 3), (3, 2), (3, 4), (5, 5)]);
        let (comp, count) = a.components();
        assert_eq!(count, 4);
        assert_eq!(comp[0], comp[1]);
        assert_eq!(comp[2], comp[3]);
        let mut distinct = vec![comp[0], comp[2], comp[4], comp[5]];
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 4);
        assert!(comp[4] < comp[2] && comp[2] < comp[0]);
    }

    #[test]
    fn a_long_chain_does_not_recurse() {
        let n = 200_000u32;
        let moves: Vec<_> = (0..n - 1).map(|i| (i, i + 1)).collect();
        let (_, count) = adjacency(n as usize, &moves).components();
        assert_eq!(count, n as usize);
    }
}
