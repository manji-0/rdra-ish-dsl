//! The partition of S computed from the engine's set (docs/design/symbolic-engine.md, "Stage 3:
//! the partition"), by signature refinement over map diagrams (a quasi-reduced MDD whose
//! terminals are values). The partition is the unique coarsest one `reference::stable` accepts,
//! so it has the explicit run's blocks; `Classes::of`'s `shadow` twin holds it to them.
//!
//! A map gives each row of the engine's levels a leaf value. Node `ZERO` is the map to leaf 0
//! at any level. A node at level 0 has leaves as children.

use std::hash::BuildHasherDefault;

use crate::fasthash::{FastHasher, FastMap};
use crate::lifecycle::narrow::{id32, id8};
use crate::lifecycle::types::ActId;

use super::learn::Reached;
use super::meter::{boxed, table, table_with, Part, Slot, Spare};

mod ops;
#[cfg(any(test, feature = "shadow"))]
mod reference;
mod store;

use ops::*;
use store::*;

/// Per projection of a rise group's reads, its moves `(event, tuple)`.
type ByProjection = FastMap<Box<[u8]>, Vec<(usize, usize)>>;
type RiseIndex = Vec<(usize, ByProjection)>;
/// A silent event's action, params and `(from, to)` block pairs.
pub(crate) type EventMoves = (ActId, Box<[u8]>, Vec<(u32, u32)>);

/// The partition of S: a map from the engine's rows to blocks `1..=blocks`, with the engine's
/// set and relations it was refined over.
pub(crate) struct SymPartition {
    rf: Refine,
    r: Reached,
    root: u32,
    silent: Vec<usize>,
    /// Per silent event: its index, action, params and trie.
    event_tries: Vec<EventTrie>,
    is_rise: Vec<bool>,
    /// Per rise group: per projection, its moves (event, tuple), or a self-loop (`usize::MAX`).
    rise_index: Option<RiseIndex>,
    /// The blocks are `1..=blocks`.
    pub(crate) blocks: usize,
    /// The engine's count of S's states.
    pub(crate) count: u128,
    /// Whether the loop marks dropped their memos for want of room (`MarkMemos`).
    pub(crate) memos_dropped: bool,
}

impl SymPartition {
    /// The meter the set and the partition's stores are counted in.
    #[cfg(test)]
    pub(super) fn meter(&self) -> &std::sync::Arc<super::meter::Meter> {
        self.r.meter()
    }

    /// The block of `state`, 0 when the set does not hold it.
    pub(crate) fn block(&self, state: &[u8]) -> u32 {
        let mut n = self.root;
        for &c in &self.r.top_first {
            n = self.rf.m.kid(n, usize::from(state[c]));
            if n == ZERO {
                return 0;
            }
        }
        n
    }

    fn top(&self) -> usize {
        self.r.top_first.len() - 1
    }

    /// Each block with its first row in the order of the values, top level first, as a state
    /// (`width` bytes), in that order.
    pub(crate) fn reps(&self, width: usize) -> Vec<(u32, Box<[u8]>)> {
        let mut seen: Vec<bool> = vec![false; self.blocks + 1];
        let mut done: FastMap<u32, ()> = FastMap::default();
        let mut out = Vec::new();
        let mut row = vec![0u8; self.r.top_first.len()];
        #[allow(clippy::too_many_arguments)]
        fn walk(
            sp: &SymPartition,
            n: u32,
            lvl: usize,
            depth: usize,
            row: &mut Vec<u8>,
            seen: &mut Vec<bool>,
            done: &mut FastMap<u32, ()>,
            out: &mut Vec<(u32, Box<[u8]>)>,
            width: usize,
        ) {
            if n == ZERO || done.contains_key(&n) {
                return;
            }
            for v in 0..sp.rf.m.dom[lvl] {
                let k = sp.rf.m.kid(n, v);
                if k == 0 {
                    continue;
                }
                row[depth] = id8(v);
                if lvl == 0 {
                    if !seen[k as usize] {
                        seen[k as usize] = true;
                        let mut st = vec![0u8; width];
                        for (i, &c) in sp.r.top_first.iter().enumerate() {
                            st[c] = row[i];
                        }
                        out.push((k, st.into()));
                    }
                } else {
                    walk(sp, k, lvl - 1, depth + 1, row, seen, done, out, width);
                }
            }
            done.insert(n, ());
        }
        walk(
            self,
            self.root,
            self.top(),
            0,
            &mut row,
            &mut seen,
            &mut done,
            &mut out,
            width,
        );
        out
    }

    /// The blocks that hold a row whose values on `cells` pass `keep`, given in the order of
    /// `cells`.
    pub(crate) fn blocks_where(
        &self,
        cells: &[usize],
        keep: &dyn Fn(&[u8]) -> bool,
    ) -> std::collections::BTreeSet<u32> {
        let top = self.top();
        // Where each level's cell sits in `cells`, if it is one of them.
        let at: Vec<Option<usize>> = (0..=top)
            .map(|lvl| cells.iter().position(|&c| c == self.r.top_first[top - lvl]))
            .collect();
        let mut out = std::collections::BTreeSet::new();
        let mut seen: std::collections::HashSet<(u32, Vec<u8>)> = Default::default();
        let mut done = FastMap::default();
        let mut stack = vec![(self.root, top, vec![0u8; cells.len()], 0usize)];
        while let Some((n, lvl, key, got)) = stack.pop() {
            if n == ZERO || !seen.insert((n, key.clone())) {
                continue;
            }
            if got == cells.len() {
                if keep(&key) {
                    self.leaves(n, lvl, &mut done, &mut out);
                }
                continue;
            }
            for v in 0..self.rf.m.dom[lvl] {
                let k = self.rf.m.kid(n, v);
                if k == ZERO {
                    continue;
                }
                let mut key = key.clone();
                let mut got = got;
                if let Some(i) = at[lvl] {
                    key[i] = id8(v);
                    got += 1;
                }
                match lvl {
                    0 if got == cells.len() && keep(&key) => {
                        out.insert(k);
                    }
                    0 => {}
                    _ => stack.push((k, lvl - 1, key, got)),
                }
            }
        }
        out
    }

    /// The distinct leaves of the map `n` at `lvl`.
    fn leaves(
        &self,
        n: u32,
        lvl: usize,
        done: &mut FastMap<u32, ()>,
        out: &mut std::collections::BTreeSet<u32>,
    ) {
        leaves_of(&self.rf, n, lvl, done, out);
    }

    /// Per silent event, in the order the engine learned them: its action, params and the
    /// `(from, to)` blocks of its moves between different blocks, ascending.
    pub(crate) fn moves(&mut self) -> Vec<EventMoves> {
        // Each event's pairs read the partition alone, so the helper threads share the store.
        let helpers = crate::parallel::Helpers::up_to(MOVES_THREADS - 1);
        let threads = helpers.count() + 1;
        let (rf, root, top) = (&self.rf, self.root, self.top());
        let got: Vec<EventMoves> = crate::parallel::in_parallel(
            self.event_tries.clone(),
            threads,
            |(_, act, params, t)| {
                let mut walk = PairWalk {
                    rf,
                    t,
                    seen: Default::default(),
                    pairs: Default::default(),
                };
                if rf.tries[t].root != END {
                    walk.walk(rf.tries[t].root, root, root, top);
                }
                (act, params, walk.pairs.into_iter().collect())
            },
        );
        drop(helpers);
        #[cfg(any(test, feature = "shadow"))]
        reference::check_moves(self, &got);
        got
    }

    /// The successors of `state` by the rise moves the engine learned, self-loops included:
    /// per move, its successor.
    pub(crate) fn rise_successors(&mut self, state: &[u8]) -> Vec<Box<[u8]>> {
        if self.rise_index.is_none() {
            let act_of = |g: usize, params: &[u8]| match self.r.groups[g].0 {
                Some(a) => a,
                None => ActId::at(u32::from_le_bytes(params[..4].try_into().unwrap()) as usize),
            };
            // Per rise group: per projection, its moves (event, tuple) and self-loops.
            let mut index: FastMap<usize, ByProjection> = FastMap::default();
            for (ei, e) in self.r.events.iter().enumerate() {
                if !self.is_rise[act_of(e.group, &e.params).index()] {
                    continue;
                }
                let by = index.entry(e.group).or_default();
                for (ti, (k, _)) in e.tuples.iter().enumerate() {
                    by.entry(k.clone()).or_default().push((ei, ti));
                }
            }
            for (g, params, k) in &self.r.loops {
                if self.is_rise[act_of(*g, params).index()] {
                    let by = index.entry(*g).or_default();
                    by.entry(k.clone()).or_default().push((usize::MAX, 0));
                }
            }
            let mut groups: RiseIndex = index.into_iter().collect();
            groups.sort_by_key(|g| g.0);
            self.rise_index = Some(groups);
        }
        let mut out = Vec::new();
        for (g, by) in self.rise_index.as_ref().expect("built above") {
            let reads = &self.r.groups[*g].1;
            let key: Box<[u8]> = reads.iter().map(|&c| state[c]).collect();
            for &(ei, ti) in by.get(&key).into_iter().flatten() {
                let mut next: Box<[u8]> = state.into();
                if ei != usize::MAX {
                    let e = &self.r.events[ei];
                    for (c, v) in e.written.iter().zip(e.tuples[ti].1.iter()) {
                        next[*c] = *v;
                    }
                }
                out.push(next);
            }
        }
        out
    }

    /// The blocks that hold a cycle of silent moves between different states of the block.
    pub(crate) fn cycle_blocks(&mut self) -> std::collections::BTreeSet<u32> {
        let out = self.loop_marks();
        #[cfg(any(test, feature = "shadow"))]
        reference::check_cycle_blocks(self, &out);
        out
    }

    /// `cycle_blocks`, unchecked.
    ///
    /// The rows that stay are the greatest set in which each row has a silent move to another
    /// row of its block in the set; each round drops the rows with no such move. A round
    /// changes the set only below the nodes it dropped rows from, so the memos are kept
    /// across rounds (`MarkMemos`): a node pair a round leaves alone answers from them.
    pub(super) fn loop_marks(&mut self) -> std::collections::BTreeSet<u32> {
        let top = self.top();
        let silent: Vec<(usize, u32)> = (self.silent.iter())
            .map(|&t| (t, self.rf.tries[t].root))
            .filter(|&(_, root)| root != END)
            .collect();
        let mut memos = MarkMemos::new(silent.len(), self.r.meter().spare(Part::Marks));
        let mut x = self.root;
        loop {
            memos.round();
            let mut y = ZERO;
            for (i, &(t, root)) in silent.iter().enumerate() {
                let (memo, umemo) = (&mut memos.cyc[i], &mut memos.union);
                let c = (self.rf).cyc(t, root, x, x, top, false, memo, umemo);
                y = self.rf.union(y, c, top, umemo);
                memos.charge();
            }
            let next = self.rf.apply2(
                x,
                y,
                top,
                &mut |_, _, x, y| if y != 0 { x } else { 0 },
                &mut memos.kept,
            );
            memos.charge();
            if next == x {
                break;
            }
            x = next;
        }
        self.memos_dropped = memos.spare.is_none();
        drop(memos);
        let mut out = std::collections::BTreeSet::new();
        self.leaves(x, top, &mut FastMap::default(), &mut out);
        out
    }

    /// Why the stores stopped after `refine` returned, as `refine` would have: `cycle_blocks`
    /// makes maps in the store, and one made past `NODE_CAP` or the pool's refusal is `ZERO`,
    /// so its blocks may miss some that loop. `None` while every map is right.
    pub(crate) fn stopped(&self) -> Option<Stop> {
        (self.rf.m.over || self.r.meter().over()).then(|| stop(&self.r))
    }
}

/// The loop marks' memos: per silent event its memo of `Refine::cyc`, and those of the union
/// and the restriction. They are kept across the rounds while the pool has room for them, as
/// `Spare` bytes, charged after each event's check and after the restriction. When the pool
/// refuses them, or takes them back for the partition's stores, they are dropped, and from
/// then on each round starts on fresh memos, uncounted, as the marks were read before they
/// were kept: the marks are the same either way, only slower.
struct MarkMemos {
    cyc: Vec<CycMemo>,
    union: FastMap<(u32, u32), u32>,
    kept: FastMap<(u32, u32), u32>,
    /// `None` once the memos were dropped.
    spare: Option<Spare>,
}

impl MarkMemos {
    fn new(events: usize, spare: Spare) -> MarkMemos {
        MarkMemos {
            cyc: (0..events).map(|_| CycMemo::default()).collect(),
            union: FastMap::default(),
            kept: FastMap::default(),
            spare: Some(spare),
        }
    }

    /// Drops the memos, their tables included, once they are no longer kept across rounds.
    fn round(&mut self) {
        if self.spare.is_none() {
            self.clear();
        }
    }

    /// Charges what the memos hold; drops them when the pool refuses.
    fn charge(&mut self) {
        let Some(spare) = self.spare.as_mut() else {
            return;
        };
        let bytes = (self.cyc.iter())
            .map(|m| table::<((u32, u32, u32), u32)>(m.capacity()))
            .sum::<u64>()
            + table::<((u32, u32), u32)>(self.union.capacity())
            + table::<((u32, u32), u32)>(self.kept.capacity());
        if !spare.set(bytes) {
            self.spare = None;
            self.clear();
        }
    }

    fn clear(&mut self) {
        self.cyc.iter_mut().for_each(|m| *m = CycMemo::default());
        self.union = FastMap::default();
        self.kept = FastMap::default();
    }
}

/// The first partition's labels, each reachable row's projection onto the key numbered from
/// 1, and the map of each engine node under a prefix of the key, made in `Refine::m`. Its
/// tables are charged to the meter as they grow (`Part::Labels`), and the walk stops at the
/// first label past `most`, at the store's stop (`Maps::over`), or at the meter's refusal:
/// past any of them `refine` would stop anyway, so walking on only holds more.
struct Labels {
    key_at: Vec<bool>,
    most: usize,
    of: FastMap<Vec<u8>, u32>,
    memo: FastMap<(u32, Vec<u8>), u32>,
    /// The bytes of the prefixes `of` and `memo` hold as keys.
    heap: u64,
    slot: Slot,
}

impl Labels {
    /// Charges the tables as they will be with `prefix` held once more, before they grow or
    /// every `CHECK_EVERY` entries.
    fn charge(&mut self, prefix: &[u8], r: &Reached) -> Result<(), Stop> {
        self.heap += boxed(prefix.len());
        let (of, memo) = (&self.of, &self.memo);
        let due = of.len() == of.capacity()
            || memo.len() == memo.capacity()
            || (of.len() + memo.len()).is_multiple_of(CHECK_EVERY);
        if !due {
            return Ok(());
        }
        let bytes = table_with::<(Vec<u8>, u32)>(of.len(), of.capacity(), 1)
            + table_with::<((u32, Vec<u8>), u32)>(memo.len(), memo.capacity(), 1)
            + self.heap;
        match self.slot.set(bytes) {
            true => Ok(()),
            false => Err(stop(r)),
        }
    }

    /// The map of engine node `n` at `lvl` under `prefix`, the key's values above it.
    fn walk(
        &mut self,
        r: &Reached,
        rf: &mut Refine,
        n: u32,
        lvl: usize,
        prefix: &mut Vec<u8>,
    ) -> Result<u32, Stop> {
        // Engine nodes: 0 empty, 1 the one row.
        if n == 0 {
            return Ok(0);
        }
        if let Some(x) = self.memo.get(&(n, prefix.clone())) {
            return Ok(*x);
        }
        let kids: Vec<u32> = r.mdd.kids(n).to_vec();
        let mut ch = Vec::with_capacity(kids.len());
        for (v, k) in kids.into_iter().enumerate() {
            if self.key_at[lvl] {
                prefix.push(id8(v));
            }
            let x = match (lvl, k) {
                (_, 0) => 0,
                (0, _) => match self.of.get(prefix.as_slice()) {
                    Some(x) => *x,
                    None => {
                        if self.of.len() >= self.most {
                            return Err(Stop::Blocks);
                        }
                        self.charge(prefix, r)?;
                        let label = id32(self.of.len()) + 1;
                        self.of.insert(prefix.clone(), label);
                        label
                    }
                },
                _ => self.walk(r, rf, k, lvl - 1, prefix)?,
            };
            if self.key_at[lvl] {
                prefix.pop();
            }
            ch.push(x);
        }
        let out = rf.m.mk(lvl, &ch);
        if rf.m.over {
            return Err(stop(r));
        }
        self.charge(prefix, r)?;
        self.memo.insert((n, prefix.clone()), out);
        Ok(out)
    }
}

/// Why `refine` stopped.
pub(crate) enum Stop {
    /// The map store passed `NODE_CAP`.
    Nodes,
    /// The run's memory pool refused what the stores would hold (`meter.rs`).
    Memory,
    /// A round had more blocks than asked for.
    Blocks,
}

/// The partition of `r`, the engine's set of `ts`, refining the labels of `key` (cells), stable
/// under the silent moves (divergence-blind stuttering) and the rises (strongly); `is_rise`
/// per action.
/// Stops when the map store passes `NODE_CAP`, or once a round has more than `most_blocks`
/// blocks: each round only splits blocks, so the partition would have more too.
pub(super) fn refine(
    r: Reached,
    key: &[usize],
    is_rise: &[bool],
    most_blocks: usize,
) -> Result<SymPartition, Stop> {
    let w = r.top_first.len();
    let dom: Vec<usize> = (0..w).map(|l| r.mdd.dom(l)).collect();
    // One trie per group and side: silent or rise. A class group's events are silent unless
    // the action of the class move is a rise.
    let mut rows: Vec<Vec<Vec<Cell>>> = Vec::new();
    let mut supports: Vec<Vec<usize>> = Vec::new();
    let mut rise_of: Vec<bool> = Vec::new();
    let mut slot: FastMap<(usize, bool), usize> = FastMap::default();
    // Per (group, side), the support: reads and every cell any event writes.
    for e in &r.events {
        let (act, reads) = &r.groups[e.group];
        let act = act.unwrap_or_else(|| {
            ActId::at(u32::from_le_bytes(e.params[..4].try_into().unwrap()) as usize)
        });
        let rise = is_rise[act.index()];
        let i = *slot.entry((e.group, rise)).or_insert_with(|| {
            rows.push(Vec::new());
            supports.push(reads.clone());
            rise_of.push(rise);
            rows.len() - 1
        });
        for c in &e.written {
            if !supports[i].contains(c) {
                supports[i].push(*c);
            }
        }
    }
    for s in &mut supports {
        s.sort_by_key(|&c| std::cmp::Reverse(r.level_of[c]));
    }
    for e in &r.events {
        let (act, reads) = &r.groups[e.group];
        let act = act.unwrap_or_else(|| {
            ActId::at(u32::from_le_bytes(e.params[..4].try_into().unwrap()) as usize)
        });
        let i = slot[&(e.group, is_rise[act.index()])];
        for (k, vals) in &e.tuples {
            let row = (supports[i].iter())
                .map(|c| {
                    let src = reads.iter().position(|x| x == c).map(|p| k[p]);
                    let tgt = e.written.iter().position(|x| x == c).map(|p| vals[p]);
                    (src, tgt)
                })
                .collect();
            rows[i].push(row);
        }
    }
    let tries: Vec<Trie> = (rows.iter().zip(&supports))
        .map(|(rows, s)| {
            let levels: Vec<usize> = s.iter().map(|&c| r.level_of[c]).collect();
            let mut rows = rows.clone();
            rows.sort_unstable();
            rows.dedup();
            Trie::of(&levels, &rows)
        })
        .collect();
    let silent: Vec<usize> = (0..tries.len()).filter(|&i| !rise_of[i]).collect();
    let rise: Vec<usize> = (0..tries.len()).filter(|&i| rise_of[i]).collect();
    let mut tries = tries;
    // One trie per silent event, for the class moves.
    let mut event_tries: Vec<EventTrie> = Vec::new();
    for (ei, e) in r.events.iter().enumerate() {
        let (act, reads) = &r.groups[e.group];
        let (act, params): (ActId, Box<[u8]>) = match act {
            Some(a) => (*a, e.params.clone()),
            None => (
                ActId::at(u32::from_le_bytes(e.params[..4].try_into().unwrap()) as usize),
                e.params[4..].into(),
            ),
        };
        if is_rise[act.index()] {
            continue;
        }
        let mut support: Vec<usize> = reads.clone();
        support.extend(e.written.iter().filter(|c| !reads.contains(c)));
        support.sort_by_key(|&c| std::cmp::Reverse(r.level_of[c]));
        let mut rows: Vec<Vec<Cell>> = (e.tuples.iter())
            .map(|(k, vals)| {
                (support.iter())
                    .map(|c| {
                        let src = reads.iter().position(|x| x == c).map(|p| k[p]);
                        let tgt = e.written.iter().position(|x| x == c).map(|p| vals[p]);
                        (src, tgt)
                    })
                    .collect()
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let levels: Vec<usize> = support.iter().map(|&c| r.level_of[c]).collect();
        tries.push(Trie::of(&levels, &rows));
        event_tries.push((ei, act, params, tries.len() - 1));
    }
    let mut rf = Refine {
        inert_only: false,
        m: Maps::new(dom, Some(r.meter())),
        sets: Sets::new(Some(r.meter())),
        tuples: Tuples::new(Some(r.meter())),
        tries,
        top: w - 1,
    };
    // The labels: each reachable row's projection onto `key`, numbered from 1.
    let mut key_at = vec![false; w];
    for &c in key {
        key_at[r.level_of[c]] = true;
    }
    let mut labels = Labels {
        key_at,
        most: most_blocks,
        of: FastMap::default(),
        memo: FastMap::default(),
        heap: 0,
        slot: r.meter().slot(Part::Labels),
    };
    let mut p = labels.walk(&r, &mut rf, r.root, w - 1, &mut Vec::new())?;
    let mut blocks = labels.of.len();
    drop(labels);
    // Nodes in the store after the last compaction.
    let mut live = 0usize;
    loop {
        // W: per state, the blocks other than its own it enters by a silent move after a
        // silent path inside its block, a least fixpoint. The first step reads every
        // successor: it adds the exits, and an inert successor's W, still empty. Each later
        // step reads only the inert successors whose W grew in the step before (`delta`).
        let mut wmap = ZERO;
        let mut delta = ZERO;
        let mut first = true;
        loop {
            let z = match first {
                true => rf.apply2(
                    p,
                    ZERO,
                    w - 1,
                    &mut |_, tu, p, _| tu.intern([p, 0, 0]),
                    &mut FastMap::default(),
                ),
                false => rf.apply2(
                    p,
                    delta,
                    w - 1,
                    &mut |_, tu, p, d| if d == 0 { 0 } else { tu.intern([p, d, 0]) },
                    &mut FastMap::default(),
                ),
            };
            rf.inert_only = !first;
            let mut umemo = FastMap::default();
            let mut add = ZERO;
            for &t in &silent {
                let root = rf.tries[t].root;
                if root == END {
                    continue;
                }
                let a = rf.wstep(t, root, p, z, w - 1, &mut FastMap::default(), &mut umemo);
                add = rf.union(add, a, w - 1, &mut umemo);
            }
            delta = rf.apply2(
                add,
                wmap,
                w - 1,
                &mut |sets, _, a, w| sets.diff(a, w),
                &mut FastMap::default(),
            );
            wmap = rf.union(wmap, delta, w - 1, &mut FastMap::default());
            first = false;
            if rf.m.over || r.meter().over() {
                return Err(stop(&r));
            }
            // Compact when the store has grown well past what it held after the last one.
            if rf.m.nodes() > 4 * live.max(100_000) {
                let mut fresh = Maps::new(rf.m.dom.clone(), Some(r.meter()));
                p = copy(&rf.m, p, w - 1, &mut fresh, &mut FastMap::default());
                wmap = copy(&rf.m, wmap, w - 1, &mut fresh, &mut FastMap::default());
                delta = copy(&rf.m, delta, w - 1, &mut fresh, &mut FastMap::default());
                rf.m = fresh;
                live = rf.m.nodes();
            }
            if rf.m.over || r.meter().over() {
                return Err(stop(&r));
            }
            if delta == ZERO {
                break;
            }
        }
        // R: per state, the blocks one rise enters. The next block of a state is its
        // `(P, W, R)`, numbered from 1.
        let rz = rf.pre_all(&rise, p);
        let pw = rf.apply2(
            p,
            wmap,
            w - 1,
            &mut |_, t, p, w| t.intern([p, w, 0]),
            &mut FastMap::default(),
        );
        let mut fresh: FastMap<(u32, u32), u32> = FastMap::default();
        let np = rf.apply2(
            pw,
            rz,
            w - 1,
            &mut |_, _, pw, rz| {
                let len = id32(fresh.len()) + 1;
                *fresh.entry((pw, rz)).or_insert(len)
            },
            &mut FastMap::default(),
        );
        let now = fresh.len();
        let mut m2 = Maps::new(rf.m.dom.clone(), Some(r.meter()));
        p = copy(&rf.m, np, w - 1, &mut m2, &mut FastMap::default());
        if rf.m.over || m2.over || r.meter().over() {
            return Err(stop(&r));
        }
        if now > most_blocks {
            return Err(Stop::Blocks);
        }
        rf.m = m2;
        live = rf.m.nodes();
        // The next partition refines this one, so the same count is the same partition: no
        // block split, and the partition is stable.
        if now == blocks {
            break;
        }
        blocks = now;
    }
    Ok(SymPartition {
        root: p,
        blocks,
        count: r.count,
        rf,
        r,
        silent,
        event_tries,
        is_rise: is_rise.to_vec(),
        rise_index: None,
        memos_dropped: false,
    })
}

/// Why the stores stopped: the meter's refusal, or else `NODE_CAP`.
fn stop(r: &Reached) -> Stop {
    match r.meter().over() {
        true => Stop::Memory,
        false => Stop::Nodes,
    }
}

/// A silent event's trie: its group, action, params and trie.
type EventTrie = (usize, ActId, Box<[u8]>, usize);

/// The most threads `SymPartition::moves` reads the events on.
const MOVES_THREADS: usize = 8;

/// The walk that reads one silent event's class moves off the partition: the pairs of the
/// blocks of a row and of its successor by trie `t`, both rows walked down `rf`'s map at
/// once, the source by the trie's sources and the successor by its targets.
struct PairWalk<'a> {
    rf: &'a Refine,
    t: usize,
    /// The `(trie node, source map, successor map)` walked already.
    seen: std::collections::HashSet<(u32, u32, u32), BuildHasherDefault<FastHasher>>,
    pairs: std::collections::BTreeSet<(u32, u32)>,
}

impl PairWalk<'_> {
    /// Adds the pairs `(P(s), P(t))`, `P(s) != P(t)`, of the rows `s` under map node `ps` at
    /// `lvl` and their successors `t` under `z` by trie node `tn`.
    fn walk(&mut self, tn: u32, ps: u32, z: u32, lvl: usize) {
        // Past the trie's end each successor keeps the source's values, so the same map gives
        // each row its own block.
        if ps == ZERO || z == ZERO || (tn == END && ps == z) || !self.seen.insert((tn, ps, z)) {
            return;
        }
        let m = &self.rf.m;
        let d = m.dom[lvl];
        let trie = &self.rf.tries[self.t];
        if tn == END || trie.nodes[tn as usize].0 < lvl {
            for v in 0..d {
                self.step(tn, m.kid(ps, v), m.kid(z, v), lvl);
            }
            return;
        }
        for &(src, tgt, next) in &trie.nodes[tn as usize].1 {
            let vs = match src {
                Some(v) => usize::from(v)..usize::from(v) + 1,
                None => 0..d,
            };
            for v in vs {
                let target = tgt.map_or(v, usize::from);
                self.step(next, m.kid(ps, v), m.kid(z, target), lvl);
            }
        }
    }

    /// One level down from `lvl`: at level 0, `a` and `b` are the blocks.
    fn step(&mut self, tn: u32, a: u32, b: u32, lvl: usize) {
        match lvl {
            0 => {
                if a != ZERO && b != ZERO && a != b {
                    self.pairs.insert((a, b));
                }
            }
            _ => self.walk(tn, a, b, lvl - 1),
        }
    }
}

/// The distinct leaves of the map `n` at `lvl` of `rf`'s store.
fn leaves_of(
    rf: &Refine,
    n: u32,
    lvl: usize,
    done: &mut FastMap<u32, ()>,
    out: &mut std::collections::BTreeSet<u32>,
) {
    if n == ZERO || done.contains_key(&n) {
        return;
    }
    for v in 0..rf.m.dom[lvl] {
        let k = rf.m.kid(n, v);
        if k == 0 {
            continue;
        }
        match lvl {
            0 => {
                out.insert(k);
            }
            _ => leaves_of(rf, k, lvl - 1, done, out),
        }
    }
    done.insert(n, ());
}
