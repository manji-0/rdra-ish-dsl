//! What a run keeps of its moves (#255, #296 item 2.1): on a run whose graph is read every
//! move, as a target and a binding id grouped by the state they leave, and on any other run
//! per state the move that first reached it. An edge does not store its source: BFS reads the states in order, so
//! the moves of each state are one run of the list, found from the index of its first edge.
//! A binding id takes one byte while the run has at most 256 bindings, two up to 65,536, and
//! four beyond, so an edge is 5, 6 or 8 bytes.
//!
//! A run with an edge list keeps no parents (#713): BFS admits a state at the move that first
//! reaches it, so the parent of a state is the first edge of the list into it. Every
//! `BLOCK`-th state read, the list notes how many states were admitted before it, so
//! `parent` reads the edges of at most `BLOCK` states; `parents` reads every state's in one
//! pass, since each new state is the target of the first edge whose target is not yet
//! reached.
//!
//! A run that stops once every check fails (`Caps::stop_when_all_violated`) decides its
//! checks and nothing else, so it keeps no edge list: each state's parent holds the source
//! state and the binding of the move that reached it, which is what a trace reads, and the
//! one other reader of such a run's moves, the vacuity of an after-assert, reads what the run
//! recorded as it went (`StepEnds`). `edges()` on such a run panics: an empty list would read
//! as "no moves".

use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::narrow::id32;
use crate::lifecycle::types::{ActId, EntId, Pred};
use crate::lifecycle::TransitionSystem;

use super::segments::{parts_after_pushes, Rows};
use super::Edge;

#[cfg(feature = "shadow")]
mod reference;

/// Items in segments (`segments::Rows`, #296 2.2) of 4, 4, 8, ... items up to a fixed size:
/// growing allocates a segment whole and copies no item, and `bytes` says before a push what
/// the buffer takes after it.
#[derive(Clone, Debug)]
pub(crate) struct Buf<T>(Rows<T>);

impl<T: Copy> Default for Buf<T> {
    fn default() -> Self {
        Buf(Rows::new(1))
    }
}

impl<T: Copy> Buf<T> {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    #[inline]
    pub(crate) fn push(&mut self, x: T) {
        self.0.push_item(x);
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> T {
        self.0.item(i)
    }

    /// Items `at`, which lie in one segment (`segment_end`), as a slice.
    pub(crate) fn run(&self, at: std::ops::Range<usize>) -> &[T] {
        self.0.run(at)
    }

    /// The end of the segment that holds item `i`.
    pub(crate) fn segment_end(i: usize) -> usize {
        Rows::<T>::segment_end(i)
    }

    /// The first index whose item `pred` rejects, the items being those it accepts first.
    pub(crate) fn partition_point(&self, pred: impl Fn(T) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match pred(self.get(mid)) {
                true => lo = mid + 1,
                false => hi = mid,
            }
        }
        lo
    }

    /// The bytes the buffer takes once `more` items are pushed: its segments, and with
    /// `list` the list of them, which the harnesses leave out to compare the segments with
    /// the one `Vec` each buffer was before #296.
    pub(crate) fn bytes(&self, more: usize, list: bool) -> u64 {
        let (items, segments) = self.0.parts_with(more);
        items + if list { segments } else { 0 }
    }

    /// The items as `W`, a segment at a time, in the room these had (`Rows::map`).
    fn widen<W: Copy + From<T>>(self) -> Buf<W> {
        Buf(self.0.map(W::from))
    }
}

/// Binding ids, each in the fewest bytes the largest one so far needs: one, two or four. The
/// ids of a run are numbered from 0 as they are first met, so the width widens at the same
/// id on every machine and thread count, and a wider buffer keeps the narrower one's room.
#[derive(Clone, Debug)]
pub(crate) enum Ids {
    One(Buf<u8>),
    Two(Buf<u16>),
    Four(Buf<u32>),
}

impl Default for Ids {
    fn default() -> Self {
        Ids::One(Buf::default())
    }
}

impl Ids {
    /// Bytes in one id.
    pub(crate) fn width(&self) -> usize {
        match self {
            Ids::One(_) => 1,
            Ids::Two(_) => 2,
            Ids::Four(_) => 4,
        }
    }

    pub(crate) fn push(&mut self, id: u32) {
        // Widen first, one width at a time, then push: no recursion, which Kani would
        // unwind into copies of the whole function.
        if let Ids::One(b) = self {
            if u8::try_from(id).is_err() {
                *self = Ids::Two(std::mem::take(b).widen());
            }
        }
        if let Ids::Two(b) = self {
            if u16::try_from(id).is_err() {
                *self = Ids::Four(std::mem::take(b).widen());
            }
        }
        // The widening above leaves `One` only for an `id` that fits a `u8`, `Two` only for one
        // that fits a `u16`.
        #[allow(clippy::cast_possible_truncation)]
        match self {
            Ids::One(b) => b.push(id as u8),
            Ids::Two(b) => b.push(id as u16),
            Ids::Four(b) => b.push(id),
        }
    }

    pub(crate) fn get(&self, i: usize) -> u32 {
        match self {
            Ids::One(b) => b.get(i).into(),
            Ids::Two(b) => b.get(i).into(),
            Ids::Four(b) => b.get(i),
        }
    }

    pub(crate) fn bytes(&self, more: usize, list: bool) -> u64 {
        match self {
            Ids::One(b) => b.bytes(more, list),
            Ids::Two(b) => b.bytes(more, list),
            Ids::Four(b) => b.bytes(more, list),
        }
    }
}

/// Every move of a run, grouped by the state it leaves, in the order BFS found them.
#[derive(Clone, Debug, Default)]
pub(crate) struct EdgeList {
    /// Per state read, in order: the index of its first edge.
    first: Buf<u32>,
    to: Buf<u32>,
    binding: Ids,
    /// Per `BLOCK` states read, the states admitted before the first of them was read: the
    /// first entry counts the initial states.
    admitted: Buf<u32>,
}

/// The states read between two counts of `EdgeList::admitted`.
const BLOCK: usize = 64;

impl EdgeList {
    fn len(&self) -> usize {
        self.to.len()
    }

    /// The first edge of the state after `states[at]`; `usize::MAX` past the last state read.
    fn first_after(&self, at: u32) -> usize {
        let next = at as usize + 1;
        match next < self.first.len() {
            true => self.first.get(next) as usize,
            false => usize::MAX,
        }
    }

    /// The state edge `k` leaves: the last state read whose first edge is at or before it.
    fn source_of(&self, k: usize) -> u32 {
        id32(self.first.partition_point(|f| f as usize <= k) - 1)
    }

    fn get(&self, k: usize) -> Edge {
        Edge {
            from: self.source_of(k),
            to: self.to.get(k),
            binding: self.binding.get(k),
        }
    }

    /// The edges of `states[at]`: none when it was not read.
    fn range_of(&self, at: u32) -> std::ops::Range<usize> {
        let at = at as usize;
        match at < self.first.len() {
            false => 0..0,
            true => {
                let end = match at + 1 < self.first.len() {
                    true => self.first.get(at + 1) as usize,
                    false => self.len(),
                };
                self.first.get(at) as usize..end
            }
        }
    }

    /// The bytes of the list, but for `admitted`: the parents a run with an edge list is
    /// charged for and does not keep (`parents_charged`) cover it, a 4-byte count per `BLOCK`
    /// states against a 4-byte parent per state, so the charge is the one before #713.
    fn bytes(&self, list: bool) -> u64 {
        self.first.bytes(0, list) + self.to.bytes(0, list) + self.binding.bytes(0, list)
    }

    /// The states admitted before any was read: the initial ones, all of `states` when none
    /// was read.
    fn initial(&self, states: usize) -> usize {
        match self.admitted.len() {
            0 => states,
            _ => self.admitted.get(0) as usize,
        }
    }

    /// The first edge into `states[at]`, `None` for an initial state: BFS admitted it at that
    /// edge. The last block whose first state was read before `at` was admitted holds it.
    fn first_into(&self, at: u32) -> Option<Edge> {
        if (at as usize) < self.initial(usize::MAX) {
            return None;
        }
        let block = self.admitted.partition_point(|n| n <= at) - 1;
        let from = self.first.get(block * BLOCK) as usize;
        let k = (from..self.len())
            .find(|&k| self.to.get(k) == at)
            .expect("a state past the initial ones has an edge into it");
        Some(self.get(k))
    }

    /// Calls `found` with `first_into` of each of the first `states` states, in order, in
    /// one pass: the edges in order, each new state the target of the first edge whose target
    /// is the next one not reached.
    fn each_parent(&self, states: usize, mut found: impl FnMut(u32, Option<Edge>)) {
        let initial = self.initial(states).min(states);
        (0..id32(initial)).for_each(|at| found(at, None));
        let mut next = initial;
        let mut k = 0;
        while next < states {
            if self.to.get(k) as usize == next {
                found(id32(next), Some(self.get(k)));
                next += 1;
            }
            k += 1;
        }
    }
}

/// What a run with an edge list is charged for the parents it does not keep (#713): what the
/// 4-byte parent edge per state it kept before took, so that the memory limit stops a run at
/// the state it stopped at before, and the charge stays the one `store_bytes` models.
fn parents_charged(states: usize, more: usize, list: bool) -> u64 {
    let (items, segments) = parts_after_pushes::<u32>(1, states, more);
    items + if list { segments } else { 0 }
}

/// The moves a run keeps, from which the parent of each state is read: the move that first
/// reached it.
// One per run: the doubling segments' headers sit inline in each buffer (`segments::Rows`).
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
enum Kept {
    /// A run that keeps its edge list: a state's parent is the first edge into it.
    Graph { edges: EdgeList },
    /// A run that keeps none: per state the state the move that first reached it left,
    /// `INITIAL` for an initial state, and its binding.
    Parents { from: Buf<u32>, binding: Ids },
}

/// The parent of an initial state.
const INITIAL: u32 = u32::MAX;

/// The number of the edge at `at` in reading order, or the count of the edges before a state
/// (`EdgeList::first`): a `u32` below `INITIAL`. Panics, in a release build too, past it,
/// rather than wrapping and making every reader of the graph read the wrong rows (claim N1 of
/// docs/theory/claims.md).
fn edge_number(at: u64) -> u32 {
    u32::try_from(at)
        .ok()
        .filter(|&n| n != INITIAL)
        .expect("edges fit in u32")
}

/// What a run keeps of its moves. Under the `shadow` feature it keeps the 12-byte edge list
/// and the parent edges as they were before #296 beside it, and holds every read to them.
#[derive(Clone, Debug)]
pub(crate) struct Steps {
    kept: Kept,
    /// Moves read, self-loops and repeats included: the edges a run with a list holds.
    moves: u64,
    /// States admitted.
    states: usize,
    #[cfg(feature = "shadow")]
    twin: reference::Steps,
}

impl Steps {
    /// The moves of a run that keeps its edge list when `graph`, else its parents alone.
    pub(crate) fn new(graph: bool) -> Self {
        Steps {
            kept: match graph {
                true => Kept::Graph {
                    edges: EdgeList::default(),
                },
                false => Kept::Parents {
                    from: Buf::default(),
                    binding: Ids::default(),
                },
            },
            moves: 0,
            states: 0,
            #[cfg(feature = "shadow")]
            twin: reference::Steps::default(),
        }
    }

    /// Whether the run keeps its edge list.
    pub(crate) fn has_edges(&self) -> bool {
        matches!(self.kept, Kept::Graph { .. })
    }

    /// Moves read, self-loops and repeats included.
    pub(crate) fn moves(&self) -> u64 {
        self.moves
    }

    /// Notes that the moves of `states[at]`, the next state in order, are read next, with
    /// `admitted` states admitted so far.
    pub(crate) fn read(&mut self, at: usize, admitted: usize) {
        if let Kept::Graph { edges, .. } = &mut self.kept {
            debug_assert_eq!(edges.first.len(), at, "states are read in order");
            edges.first.push(edge_number(self.moves));
            if at.is_multiple_of(BLOCK) {
                edges.admitted.push(id32(admitted));
            }
        }
    }

    /// Records a move of the state being read, to `states[to]` under `binding`.
    pub(crate) fn push(&mut self, from: u32, to: u32, binding: u32) {
        if let Kept::Graph { edges, .. } = &mut self.kept {
            debug_assert_eq!(edges.source_of(edges.len()), from, "the state being read");
            edge_number(self.moves);
            edges.to.push(to);
            edges.binding.push(binding);
        }
        self.moves += 1;
        #[cfg(feature = "shadow")]
        self.twin.edges.push(Edge { from, to, binding });
        #[cfg(not(feature = "shadow"))]
        let _ = from;
    }

    /// Notes the parent of the next state admitted: `None` for an initial state, else the
    /// source and binding of the move about to be pushed, which reaches it. A run with an
    /// edge list keeps nothing: that move is the first edge into the state.
    pub(crate) fn admit(&mut self, parent: Option<(u32, u32)>) {
        let edge = edge_number(self.moves);
        self.states += 1;
        match &mut self.kept {
            Kept::Graph { .. } => {}
            Kept::Parents { from, binding } => {
                let (f, b) = parent.unwrap_or((INITIAL, 0));
                from.push(f);
                binding.push(b);
            }
        }
        #[cfg(feature = "shadow")]
        self.twin.parents.push(parent.map(|_| edge));
        #[cfg(not(feature = "shadow"))]
        let _ = edge;
    }

    /// The move that first reached `states[at]`; `None` for an initial state. On a run with
    /// an edge list, the first edge into it, among the edges of at most `BLOCK` states.
    pub(crate) fn parent(&self, at: u32) -> Option<Edge> {
        let i = at as usize;
        let found = match &self.kept {
            Kept::Graph { edges } => edges.first_into(at),
            Kept::Parents { from, binding } => match from.get(i) {
                INITIAL => None,
                f => Some(Edge {
                    from: f,
                    to: at,
                    binding: binding.get(i),
                }),
            },
        };
        #[cfg(feature = "shadow")]
        self.twin.parent(at, found, self.has_edges());
        found
    }

    /// `parent` of each of the first `states` states, in order, read in one pass over the
    /// edges on a run with an edge list.
    pub(crate) fn parents(&self, states: usize) -> Vec<Option<Edge>> {
        let mut out = Vec::with_capacity(states);
        self.each_parent(states, |_, parent| out.push(parent));
        out
    }

    /// Calls `found` with each of the first `states` states and its `parent`, in order, with
    /// nothing allocated: on a run with an edge list, in one pass over the edges.
    pub(crate) fn each_parent(&self, states: usize, mut found: impl FnMut(u32, Option<Edge>)) {
        let mut found = |at: u32, parent: Option<Edge>| {
            #[cfg(feature = "shadow")]
            self.twin.parent(at, parent, self.has_edges());
            found(at, parent);
        };
        match &self.kept {
            Kept::Graph { edges } => edges.each_parent(states, found),
            Kept::Parents { from, binding } => {
                for at in 0..id32(states) {
                    let i = at as usize;
                    found(
                        at,
                        match from.get(i) {
                            INITIAL => None,
                            f => Some(Edge {
                                from: f,
                                to: at,
                                binding: binding.get(i),
                            }),
                        },
                    );
                }
            }
        }
    }

    /// The edge list; panics on a run that keeps none, since nothing that reads one may read
    /// such a run.
    pub(crate) fn edges(&self) -> Edges<'_> {
        let Kept::Graph { edges: list, .. } = &self.kept else {
            panic!(
                "a run that stops once every check fails keeps no edge list: nothing may read its graph"
            );
        };
        Edges {
            list,
            #[cfg(feature = "shadow")]
            twin: &self.twin.edges,
        }
    }

    /// Bytes in one binding id.
    pub(crate) fn binding_width(&self) -> usize {
        match &self.kept {
            Kept::Graph { edges, .. } => edges.binding.width(),
            Kept::Parents { binding, .. } => binding.width(),
        }
    }

    /// The bytes the parents and the edges take once `more` states are admitted.
    pub(crate) fn bytes_with(&self, more: usize) -> u64 {
        self.bytes(more, true)
    }

    /// The bytes of `bytes_with` that the lists of segments take.
    #[cfg(feature = "shadow")]
    pub(crate) fn list_bytes_with(&self, more: usize) -> u64 {
        self.bytes(more, true) - self.bytes(more, false)
    }

    /// `bytes_with`, with the lists of segments when `list`.
    fn bytes(&self, more: usize, list: bool) -> u64 {
        match &self.kept {
            Kept::Graph { edges } => edges.bytes(list) + parents_charged(self.states, more, list),
            Kept::Parents { from, binding } => from.bytes(more, list) + binding.bytes(more, list),
        }
    }

    /// The 12-byte edge list the shadow build keeps beside the run's own, on any run.
    #[cfg(feature = "shadow")]
    pub(crate) fn twin_edges(&self) -> &[Edge] {
        &self.twin.edges
    }

    /// The bytes the parents and the edges took before #296, at the same lengths: the
    /// shadow build holds what a run is charged to never more than that, so a run that
    /// completed under a memory limit before still does.
    #[cfg(feature = "shadow")]
    pub(crate) fn bytes_before_with(&self, more: usize) -> u64 {
        self.twin.bytes_with(more)
    }
}

/// A run's edge list, read in order or by index. Each read yields an `Edge` by value; under
/// the `shadow` feature each is compared with the 12-byte list kept beside it.
#[derive(Clone, Copy)]
pub struct Edges<'a> {
    list: &'a EdgeList,
    #[cfg(feature = "shadow")]
    twin: &'a [Edge],
}

impl<'a> Edges<'a> {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.len() == 0
    }

    /// Edge `k`, in the order BFS found them.
    pub fn get(&self, k: usize) -> Edge {
        let e = self.list.get(k);
        self.check(k, e);
        e
    }

    pub fn last(&self) -> Option<Edge> {
        self.len().checked_sub(1).map(|k| self.get(k))
    }

    /// Every edge in the order BFS found them.
    pub fn iter(&self) -> EdgeIter<'a> {
        self.within(0..self.list.len(), 0)
    }

    /// The moves from `states[at]`, in the order BFS found them: none when the run did not
    /// read it.
    pub fn from_state(&self, at: u32) -> EdgeIter<'a> {
        self.within(self.list.range_of(at), at)
    }

    /// The indices of the moves from `states[at]`: those `from_state` yields, in order.
    pub(crate) fn range_of(&self, at: u32) -> std::ops::Range<usize> {
        self.list.range_of(at)
    }

    /// The edges `at`, whose first leaves `states[from]`.
    fn within(&self, at: std::ops::Range<usize>, from: u32) -> EdgeIter<'a> {
        EdgeIter {
            edges: *self,
            at,
            from,
            next: self.list.first_after(from),
        }
    }

    #[cfg_attr(not(feature = "shadow"), allow(unused_variables))]
    fn check(&self, k: usize, e: Edge) {
        #[cfg(feature = "shadow")]
        reference::check_edge(self.twin, k, e);
    }
}

impl PartialEq for Edges<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl std::fmt::Debug for Edges<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// `for e in run.edges()` yields each edge as a `Listed`, whose fields read as the `Edge`'s and
/// which `ComponentRun::step` takes by value, as it takes an `&Edge`.
impl<'a> IntoIterator for Edges<'a> {
    type Item = Listed;
    type IntoIter = std::iter::Map<EdgeIter<'a>, fn(Edge) -> Listed>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter().map(Listed)
    }
}

/// An edge of a run's list, as a `for` loop over `Edges` yields it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed(pub Edge);

impl std::ops::Deref for Listed {
    type Target = Edge;

    fn deref(&self) -> &Edge {
        &self.0
    }
}

/// What `ComponentRun::step` reads the binding of: an `&Edge`, or a `Listed` by value.
pub trait AnEdge {
    fn edge(&self) -> &Edge;
}

impl AnEdge for &Edge {
    fn edge(&self) -> &Edge {
        self
    }
}

impl AnEdge for Listed {
    fn edge(&self) -> &Edge {
        &self.0
    }
}

/// Edges of a run in order, their source tracked as the walk passes each state's first edge.
#[derive(Clone)]
pub struct EdgeIter<'a> {
    edges: Edges<'a>,
    at: std::ops::Range<usize>,
    /// The source of `at.start`, or a state at or before it.
    from: u32,
    /// The first edge of the state after `from`: where the source changes.
    next: usize,
}

impl Iterator for EdgeIter<'_> {
    type Item = Edge;

    #[inline]
    fn next(&mut self) -> Option<Edge> {
        let k = self.at.next()?;
        while k >= self.next {
            self.from += 1;
            self.next = self.edges.list.first_after(self.from);
        }
        let e = Edge {
            from: self.from,
            to: self.edges.list.to.get(k),
            binding: self.edges.list.binding.get(k),
        };
        self.edges.check(k, e);
        Some(e)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.at.size_hint()
    }

    /// The edges a state at a time, each state's targets and binding ids read as slices:
    /// what `map`, `filter`, `for_each` and the folds over a whole graph call.
    fn fold<B, F: FnMut(B, Edge) -> B>(self, init: B, mut f: F) -> B {
        let EdgeIter {
            edges,
            at,
            mut from,
            mut next,
        } = self;
        let mut acc = init;
        let mut k = at.start;
        while k < at.end {
            while k >= next {
                from += 1;
                next = edges.list.first_after(from);
            }
            // A state's edges, cut where a segment of the buffers ends.
            let run = k..next.min(at.end).min(Buf::<u32>::segment_end(k));
            acc = match &edges.list.binding {
                Ids::One(b) => {
                    fold_state(edges, b.run(run.clone()), from, run.clone(), acc, &mut f)
                }
                Ids::Two(b) => {
                    fold_state(edges, b.run(run.clone()), from, run.clone(), acc, &mut f)
                }
                Ids::Four(b) => {
                    fold_state(edges, b.run(run.clone()), from, run.clone(), acc, &mut f)
                }
            };
            k = run.end;
        }
        acc
    }
}

/// `f` over the edges `at`, all of which leave `states[from]`.
fn fold_state<T: Copy + Into<u32>, B>(
    edges: Edges<'_>,
    ids: &[T],
    from: u32,
    at: std::ops::Range<usize>,
    mut acc: B,
    f: &mut impl FnMut(B, Edge) -> B,
) -> B {
    let to = edges.list.to.run(at.clone());
    for ((k, &to), &b) in at.zip(to).zip(ids) {
        let e = Edge {
            from,
            to,
            binding: b.into(),
        };
        edges.check(k, e);
        acc = f(acc, e);
    }
    acc
}

impl ExactSizeIterator for EdgeIter<'_> {}

/// Per after-assert step of a run that keeps no edge list: whether a move of its action was
/// read, and whether the target of one has rows of every entity the step leaves unbound. It
/// is what `ComponentRun::step_ends` scans the edge list for on a run that keeps one.
#[derive(Clone, Debug, Default)]
pub(crate) struct StepEnds {
    /// Per action: the steps it takes, as indices into `steps`.
    by_act: Vec<Vec<usize>>,
    /// Per distinct `(action, binders)` of the system's after-assert steps: the step, and
    /// what the run saw of it.
    steps: Vec<(ActId, Vec<EntId>, Ends)>,
}

/// What a run saw of the moves of one after-assert step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    /// A move of the step's action was read.
    pub ran: bool,
    /// One of those moves changes the state (`s' ≠ s`, an orbit self-edge included). A
    /// stuttering step is not checked against the assert (D17), so a step that only ever
    /// stutters leaves the assert saying nothing.
    pub moved: bool,
    /// The target of a move that changes the state has a row of every entity the step
    /// leaves unbound.
    pub with_rows: bool,
}

impl StepEnds {
    pub(crate) fn new(ts: &TransitionSystem) -> Self {
        let mut out = StepEnds {
            by_act: vec![Vec::new(); ts.actions.len()],
            steps: Vec::new(),
        };
        for step in ts.after.iter().flat_map(|a| a.steps.iter()) {
            let known = (out.steps.iter()).any(|(a, b, _)| *a == step.act && *b == step.binders);
            if !known {
                out.by_act[step.act.index()].push(out.steps.len());
                out.steps
                    .push((step.act, step.binders.clone(), Ends::default()));
            }
        }
        out
    }

    /// Notes a move of `act` into `to`; `moved` when it changes the state.
    pub(crate) fn read(&mut self, ts: &TransitionSystem, act: ActId, to: &StateSlice, moved: bool) {
        for &k in &self.by_act[act.index()] {
            let (_, binders, ends) = &mut self.steps[k];
            ends.ran = true;
            if !moved {
                continue;
            }
            ends.moved = true;
            if !ends.with_rows && ts.meets(binders, &Pred::True, to) {
                ends.with_rows = true;
            }
        }
    }

    /// What the run saw of the step of `act` that leaves `binders` unbound.
    pub(crate) fn of(&self, act: ActId, binders: &[EntId]) -> Ends {
        (self.steps.iter())
            .find(|(a, b, _)| *a == act && b == binders)
            .map(|(_, _, ends)| *ends)
            .expect("an after-assert step of the run's system")
    }
}

#[cfg(test)]
mod tests {
    /// An edge's number is its place in reading order up to the last `u32` below `INITIAL`,
    /// and past it the run panics rather than wrapping (claim N1).
    #[test]
    fn an_edge_number_past_u32_panics() {
        use super::{edge_number, INITIAL};
        assert_eq!(edge_number(0), 0);
        assert_eq!(edge_number(u64::from(INITIAL) - 1), INITIAL - 1);
        for past in [u64::from(INITIAL), u64::from(u32::MAX) + 1, 1 << 40] {
            let caught = std::panic::catch_unwind(|| edge_number(past));
            assert!(caught.is_err(), "{past} edges");
        }
    }

    use super::*;

    /// A run with an edge list is charged for its parents what a buffer of them took: at
    /// every length past the doubling segments and every byte of the list.
    #[test]
    fn the_parents_charged_are_what_a_buffer_of_them_takes() {
        let n = 3 * super::super::segments::SEG + 7;
        let mut b = Buf::<u32>::default();
        for len in 0..=n {
            for more in [0, 1, 2] {
                for list in [false, true] {
                    assert_eq!(
                        parents_charged(len, more, list),
                        b.bytes(more, list),
                        "{len} parents, {more} more, list {list}"
                    );
                }
            }
            b.push(u32::try_from(len).expect("a small length"));
        }
    }

    /// The binary search over a segmented buffer finds what `slice::partition_point` finds,
    /// for an ascending run with repeats past the doubling segments, at every bound.
    #[test]
    fn a_buf_partition_point_is_the_slices() {
        let n = 3 * super::super::segments::SEG + 7;
        let (mut b, mut v) = (Buf::<u32>::default(), Vec::new());
        for i in 0..n as u32 {
            b.push(i / 3);
            v.push(i / 3);
        }
        for bound in 0..=(n as u32 / 3 + 1) {
            assert_eq!(
                b.partition_point(|x| x <= bound),
                v.partition_point(|&x| x <= bound)
            );
        }
    }
}
