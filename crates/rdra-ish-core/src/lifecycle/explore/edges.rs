//! What a run keeps of its moves (#255, #296 item 2.1): per state the move that first reached
//! it, and on a run whose graph is read every move, as a target and a binding id grouped by
//! the state they leave. An edge does not store its source: BFS reads the states in order, so
//! the moves of each state are one run of the list, found from the index of its first edge.
//! A target is packed by its distance from the source (`targets`, #719), about 2 to 3 bytes.
//! A binding id takes one byte while the run has at most 256 bindings, two up to 65,536, and
//! four beyond. The index of each state's first edge and of its parent edge are four bytes
//! each until the run passes 2^32 edges and eight from then on (`EdgeNums`, #699).
//!
//! A run that stops once every check fails (`Caps::stop_when_all_violated`) decides its
//! checks and nothing else, so it keeps no edge list: each state's parent holds the source
//! state and the binding of the move that reached it, which is what a trace reads, and the
//! one other reader of such a run's moves, the vacuity of an after-assert, reads what the run
//! recorded as it went (`StepEnds`). `edges()` on such a run panics: an empty list would read
//! as "no moves".

use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::narrow::id32;
use crate::lifecycle::types::{ActId, AfterStep, Pred};
use crate::lifecycle::TransitionSystem;

use super::segments::Rows;
use super::Edge;

#[cfg(feature = "shadow")]
mod reference;
mod targets;

use targets::Targets;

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

/// Edge numbers, or counts of edges, pushed in ascending order: each a `u32` until one passes
/// `u32::MAX`, then every one a `u64` (#699). A run below 2^32 edges keeps the four bytes it
/// always had; one past it widens once, a segment at a time, as `Ids` widens. Under the
/// `wide-edges` feature they are `u64` from the first, so a small run reads the wide path.
#[derive(Clone, Debug)]
pub(crate) enum EdgeNums {
    Four(Buf<u32>),
    Eight(Buf<u64>),
}

impl Default for EdgeNums {
    fn default() -> Self {
        match cfg!(feature = "wide-edges") {
            false => EdgeNums::Four(Buf::default()),
            true => EdgeNums::Eight(Buf::default()),
        }
    }
}

impl EdgeNums {
    pub(crate) fn len(&self) -> usize {
        match self {
            EdgeNums::Four(b) => b.len(),
            EdgeNums::Eight(b) => b.len(),
        }
    }

    pub(crate) fn push(&mut self, n: u64) {
        if let EdgeNums::Four(b) = self {
            match u32::try_from(n) {
                Ok(n) => return b.push(n),
                Err(_) => *self = EdgeNums::Eight(std::mem::take(b).widen()),
            }
        }
        if let EdgeNums::Eight(b) = self {
            b.push(n);
        }
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> u64 {
        match self {
            EdgeNums::Four(b) => b.get(i).into(),
            EdgeNums::Eight(b) => b.get(i),
        }
    }

    /// The first index whose number `pred` rejects, the numbers being those it accepts first.
    pub(crate) fn partition_point(&self, pred: impl Fn(u64) -> bool) -> usize {
        match self {
            EdgeNums::Four(b) => b.partition_point(|n| pred(n.into())),
            EdgeNums::Eight(b) => b.partition_point(pred),
        }
    }

    /// The bytes the numbers take once `more` are pushed; at eight bytes a number when the
    /// next push, of `next`, widens them, so the memory limit sees the widening before it
    /// happens.
    pub(crate) fn bytes(&self, more: usize, list: bool, next: u64) -> u64 {
        match self {
            EdgeNums::Four(b) if next > u64::from(u32::MAX) => {
                let (items, segments) = b.0.parts_with(more);
                2 * items + if list { segments } else { 0 }
            }
            EdgeNums::Four(b) => b.bytes(more, list),
            EdgeNums::Eight(b) => b.bytes(more, list),
        }
    }

    /// Whether the numbers are held as `u64`.
    #[cfg(test)]
    pub(crate) fn is_wide(&self) -> bool {
        matches!(self, EdgeNums::Eight(_))
    }
}

/// Every move of a run, grouped by the state it leaves, in the order BFS found them.
#[derive(Clone, Debug, Default)]
pub(crate) struct EdgeList {
    /// Per state read, in order: the index of its first edge.
    first: EdgeNums,
    to: Targets,
    binding: Ids,
}

impl EdgeList {
    fn len(&self) -> usize {
        self.to.len()
    }

    /// The first edge of the state after `states[at]`; `usize::MAX` past the last state read.
    fn first_after(&self, at: u32) -> usize {
        let next = at as usize + 1;
        match next < self.first.len() {
            true => edge_index(self.first.get(next)),
            false => usize::MAX,
        }
    }

    /// The state edge `k` leaves: the last state read whose first edge is at or before it.
    fn source_of(&self, k: usize) -> u32 {
        id32(self.first.partition_point(|f| f <= k as u64) - 1)
    }

    fn get(&self, k: usize) -> Edge {
        let from = self.source_of(k);
        Edge {
            from,
            to: self.to.get(k, from),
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
                    true => edge_index(self.first.get(at + 1)),
                    false => self.len(),
                };
                edge_index(self.first.get(at))..end
            }
        }
    }

    /// The bytes the list takes, the first edge of the next state read numbered `next`.
    fn bytes(&self, list: bool, next: u64) -> u64 {
        self.first.bytes(0, list, next) + self.to.bytes(list) + self.binding.bytes(0, list)
    }
}

/// The moves a run keeps, and the parent of each state: the move that first reached it.
// One per run: the doubling segments' headers sit inline in each buffer (`segments::Rows`).
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
enum Kept {
    /// A run that keeps its edge list, and per state one more than the index of the edge
    /// that first reached it, 0 for an initial state.
    Graph { edges: EdgeList, parents: EdgeNums },
    /// A run that keeps none: per state the state the move that first reached it left,
    /// `INITIAL` for an initial state, and its binding.
    Parents { from: Buf<u32>, binding: Ids },
}

/// The parent of an initial state on a run that keeps no edge list: a state number, which is
/// below `u32::MAX` (`MOST_STATES`).
const INITIAL: u32 = u32::MAX;

/// An edge number as an index. Every edge a run holds sits in memory, so its number fits a
/// `usize`.
#[inline]
fn edge_index(n: u64) -> usize {
    usize::try_from(n).expect("an edge number below usize::MAX")
}

/// What a run keeps of its moves. Under the `shadow` feature it keeps the 12-byte edge list
/// and the parent edges as they were before #296 beside it, and holds every read to them.
#[derive(Clone, Debug)]
pub(crate) struct Steps {
    kept: Kept,
    /// Moves read, self-loops and repeats included: the edges a run with a list holds.
    moves: u64,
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
                    parents: EdgeNums::default(),
                },
                false => Kept::Parents {
                    from: Buf::default(),
                    binding: Ids::default(),
                },
            },
            moves: 0,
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

    /// Notes that the moves of `states[at]`, the next state in order, are read next.
    pub(crate) fn read(&mut self, at: usize) {
        if let Kept::Graph { edges, .. } = &mut self.kept {
            debug_assert_eq!(edges.first.len(), at, "states are read in order");
            edges.first.push(self.moves);
        }
    }

    /// Records a move of the state being read, to `states[to]` under `binding`.
    pub(crate) fn push(&mut self, from: u32, to: u32, binding: u32) {
        if let Kept::Graph { edges, .. } = &mut self.kept {
            debug_assert_eq!(edges.source_of(edges.len()), from, "the state being read");
            edges.to.push(from, to);
            edges.binding.push(binding);
        }
        self.moves += 1;
        #[cfg(feature = "shadow")]
        self.twin.edges.push(Edge { from, to, binding });
    }

    /// Notes the parent of the next state admitted: `None` for an initial state, else the
    /// source and binding of the move about to be pushed, which reaches it.
    pub(crate) fn admit(&mut self, parent: Option<(u32, u32)>) {
        match &mut self.kept {
            Kept::Graph { parents, .. } => parents.push(parent.map_or(0, |_| self.moves + 1)),
            Kept::Parents { from, binding } => {
                let (f, b) = parent.unwrap_or((INITIAL, 0));
                from.push(f);
                binding.push(b);
            }
        }
        #[cfg(feature = "shadow")]
        self.twin
            .parents
            .push(parent.map(|_| id32(edge_index(self.moves))));
    }

    /// The move that first reached `states[at]`; `None` for an initial state.
    pub(crate) fn parent(&self, at: u32) -> Option<Edge> {
        let i = at as usize;
        let found = match &self.kept {
            Kept::Graph { edges, parents } => match parents.get(i) {
                0 => None,
                k => Some(edges.get(edge_index(k - 1))),
            },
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
        self.twin.parent(at, found);
        found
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

    /// Bits a full block of packed targets takes (`store::Shape::block_bits`); 0 on a run
    /// without an edge list.
    pub(crate) fn block_bits(&self) -> u32 {
        match &self.kept {
            Kept::Graph { edges, .. } => edges.to.block_bits(),
            Kept::Parents { .. } => 0,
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
            Kept::Graph { edges, parents } => {
                parents.bytes(more, list, self.moves + 1) + edges.bytes(list, self.moves)
            }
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
            block: None,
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
    /// The block of targets the last edge read was in (`Targets::get_near`).
    block: Option<(usize, targets::Block)>,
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
            to: (self.edges.list.to).get_near(k, self.from, &mut self.block),
            binding: self.edges.list.binding.get(k),
        };
        self.edges.check(k, e);
        Some(e)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.at.size_hint()
    }

    /// The edges a piece at a time, each piece in one block of the targets and one segment of
    /// the ids, and each piece a state at a time, its targets and binding ids read as slices:
    /// what `map`, `filter`, `for_each` and the folds over a whole graph call.
    fn fold<B, F: FnMut(B, Edge) -> B>(self, init: B, mut f: F) -> B {
        let EdgeIter {
            edges,
            at,
            mut from,
            mut next,
            block: _,
        } = self;
        let mut acc = init;
        let mut reader = edges.list.to.reader();
        let mut k = at.start;
        while k < at.end {
            let end = (at.end)
                .min(Buf::<u32>::segment_end(k))
                .min(Targets::block_end(k));
            let numbers = reader.numbers(k..end);
            let mut j = k;
            while j < end {
                while j >= next {
                    from += 1;
                    next = edges.list.first_after(from);
                }
                // A state's edges in the piece.
                let run = j..next.min(end);
                let z = &numbers[run.start - k..run.end - k];
                acc = match &edges.list.binding {
                    Ids::One(b) => {
                        fold_state(edges, z, b.run(run.clone()), from, run.clone(), acc, &mut f)
                    }
                    Ids::Two(b) => {
                        fold_state(edges, z, b.run(run.clone()), from, run.clone(), acc, &mut f)
                    }
                    Ids::Four(b) => {
                        fold_state(edges, z, b.run(run.clone()), from, run.clone(), acc, &mut f)
                    }
                };
                j = run.end;
            }
            k = end;
        }
        acc
    }
}

/// `f` over the edges `at`, all of which leave `states[from]`, with their targets' numbers
/// `z` and their binding ids `ids`.
fn fold_state<T: Copy + Into<u32>, B>(
    edges: Edges<'_>,
    z: &[u64],
    ids: &[T],
    from: u32,
    at: std::ops::Range<usize>,
    mut acc: B,
    f: &mut impl FnMut(B, Edge) -> B,
) -> B {
    for ((k, &z), &b) in at.zip(z).zip(ids) {
        let e = Edge {
            from,
            to: targets::target(from, z),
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
    /// Per distinct after-assert step of the system, its post aside: the step, and what the run
    /// saw of it.
    steps: Vec<(AfterStep, Ends)>,
}

/// What a run saw of the moves of one after-assert step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    /// A move of the step's action was read.
    pub ran: bool,
    /// One of those moves changes the state (`s' ≠ s`). A
    /// stuttering step is not checked against the assert (D17), so a step that only ever
    /// stutters leaves the assert saying nothing.
    pub moved: bool,
    /// The target of a move that changes the state has a row of every entity the step
    /// leaves unbound, rows that the state before says the step asks of (`AfterStep::of`).
    pub with_rows: bool,
}

impl StepEnds {
    pub(crate) fn new(ts: &TransitionSystem) -> Self {
        let mut out = StepEnds {
            by_act: vec![Vec::new(); ts.actions.len()],
            steps: Vec::new(),
        };
        for step in ts.after.iter().flat_map(|a| a.steps.iter()) {
            if !out.steps.iter().any(|(s, _)| s.asks_of_same(step)) {
                out.by_act[step.act.index()].push(out.steps.len());
                out.steps.push((step.clone(), Ends::default()));
            }
        }
        out
    }

    /// Notes a move of `act` into `to`; `moved` when it changes the state. `before` gives the
    /// state it leaves and its params, asked for where a step reads them.
    pub(crate) fn read<'s>(
        &mut self,
        ts: &TransitionSystem,
        act: ActId,
        to: &StateSlice,
        moved: bool,
        before: impl Fn() -> (crate::lifecycle::expr::State, &'s [u8]),
    ) {
        for &k in &self.by_act[act.index()] {
            let (step, ends) = &mut self.steps[k];
            ends.ran = true;
            if !moved {
                continue;
            }
            ends.moved = true;
            if ends.with_rows {
                continue;
            }
            ends.with_rows = match step.of {
                Pred::True => ts.meets(&step.binders, &Pred::True, to),
                _ => {
                    let (from, params) = before();
                    let some = ts.after_rows(step, params, &from, to).next().is_some();
                    some
                }
            };
        }
    }

    /// What the run saw of `step`.
    pub(crate) fn of(&self, step: &AfterStep) -> Ends {
        (self.steps.iter())
            .find(|(s, _)| s.asks_of_same(step))
            .map(|(_, ends)| *ends)
            .expect("an after-assert step of the run's system")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run that keeps no edge list numbers no edge: past `u32::MAX` moves it still admits
    /// states and reads their parents back (#699). Not under `shadow`, whose twin numbers
    /// every edge as a `u32`.
    #[cfg(not(feature = "shadow"))]
    #[test]
    fn a_run_without_an_edge_list_goes_past_u32_moves() {
        let mut steps = Steps::new(false);
        steps.admit(None);
        steps.moves = u64::from(u32::MAX) + 5;
        steps.admit(Some((0, 7)));
        steps.push(0, 1, 7);
        assert_eq!(steps.moves(), u64::from(u32::MAX) + 6);
        assert_eq!(steps.parent(0), None);
        assert_eq!(
            steps.parent(1),
            Some(Edge {
                from: 0,
                to: 1,
                binding: 7
            })
        );
    }

    /// The bytes a run is charged before it admits a state cover what it holds after, the
    /// admission that widens its parent edges to `u64` included (#699).
    #[test]
    fn the_charge_covers_the_widening_of_the_parents() {
        let mut steps = Steps::new(true);
        for at in 0..40 {
            steps.admit(None);
            steps.read(at);
        }
        steps.moves = u64::from(u32::MAX);
        let charged = steps.bytes_with(1);
        steps.admit(Some((39, 0)));
        let Kept::Graph { parents, .. } = &steps.kept else {
            unreachable!("a run with an edge list")
        };
        assert!(parents.is_wide());
        assert!(
            steps.bytes_with(0) <= charged,
            "{} > {charged}",
            steps.bytes_with(0)
        );
    }

    /// Edge numbers past `u32::MAX` read back as pushed, those before them too, and the
    /// searches over them find what a slice's find (#699).
    #[test]
    fn edge_numbers_past_u32_widen_and_read_back() {
        let n = 2 * super::super::segments::SEG + 3;
        let mut want: Vec<u64> = (0..n as u64).map(|i| 3 * i).collect();
        want.extend([
            u64::from(u32::MAX),
            u64::from(u32::MAX) + 1,
            1 << 40,
            u64::MAX - 1,
        ]);
        let mut nums = EdgeNums::default();
        for (i, &x) in want.iter().enumerate() {
            nums.push(x);
            assert_eq!(
                nums.is_wide(),
                cfg!(feature = "wide-edges") || x > u64::from(u32::MAX)
            );
            let read: Vec<u64> = (0..nums.len()).map(|k| nums.get(k)).collect();
            assert_eq!(read, want[..=i], "after {x}");
        }
        for probe in [
            0,
            1,
            3,
            4,
            u64::from(u32::MAX),
            u64::from(u32::MAX) + 1,
            1 << 40,
            u64::MAX,
        ] {
            assert_eq!(
                nums.partition_point(|x| x < probe),
                want.partition_point(|&x| x < probe)
            );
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
