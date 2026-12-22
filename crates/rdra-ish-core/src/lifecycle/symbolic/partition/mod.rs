//! The partition of S computed from the engine's set (docs/design/symbolic-engine.md, "Stage 3:
//! the partition"), by signature refinement over map diagrams (a quasi-reduced MDD whose
//! terminals are values). The partition is the unique coarsest one `reference::stable` accepts,
//! so it has the explicit run's blocks; `Classes::of`'s `shadow` twin holds it to them.
//!
//! A map gives each row of the engine's levels a leaf value. Node `ZERO` is the map to leaf 0
//! at any level. A node at level 0 has leaves as children.

use std::hash::BuildHasherDefault;
use std::mem::size_of;

use crate::fasthash::{FastHasher, FastMap};
use crate::lifecycle::narrow::{id32, id8};
use crate::lifecycle::types::ActId;
use crate::memory::{note, watch, Watched};

use super::learn::Reached;
use super::meter::{boxed, table_with, Part, Slot};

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
    /// What the tables the classes are read into hold (`hold`), and its slot.
    tables: u64,
    tables_slot: Slot,
}

impl SymPartition {
    /// The meter the set and the partition's stores are counted in.
    #[cfg(test)]
    pub(super) fn meter(&self) -> &std::sync::Arc<super::meter::Meter> {
        self.r.meter()
    }

    /// Charges `n` entries more of `size` bytes, each with a boxed slice of `len` bytes, to
    /// the tables a caller reads the classes into (`of_symbolic`), before they grow, as
    /// `Part::Classes`. False when the pool refused them; `stopped` then tells why.
    pub(crate) fn hold(&mut self, n: usize, size: usize, len: usize) -> bool {
        let more = (n as u64).saturating_mul(size as u64 + boxed(len));
        self.tables = self.tables.saturating_add(more);
        self.tables_slot.set(self.tables)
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
    /// `(from, to)` blocks of its moves between different blocks, ascending. The walks are
    /// charged to the meter as they grow (`Part::Classes`); a refusal cuts them short, and
    /// `stopped` tells.
    pub(crate) fn moves(&mut self) -> Vec<EventMoves> {
        // Each event's pairs read the partition alone, so the helper threads share the store.
        let helpers = crate::parallel::Helpers::up_to(MOVES_THREADS - 1);
        let threads = helpers.count() + 1;
        let (rf, root, top) = (&self.rf, self.root, self.top());
        // A walk charges the meter on a helper thread, whose `memory::watch` the cone's run
        // does not see: each walk's is noted on this thread once it is back.
        let got: Vec<(EventMoves, Watched)> = crate::parallel::in_parallel(
            self.event_tries.clone(),
            threads,
            |(_, act, params, t)| {
                watch(|| {
                    let mut walk = PairWalk {
                        rf,
                        t,
                        seen: Default::default(),
                        pairs: Default::default(),
                        slot: rf.meter.as_ref().map(|m| m.slot(Part::Classes)),
                        stopped: false,
                    };
                    if rf.tries[t].root != END {
                        walk.walk(rf.tries[t].root, root, root, top);
                    }
                    (act, params, walk.pairs.into_iter().collect())
                })
            },
        );
        drop(helpers);
        let got: Vec<EventMoves> = (got.into_iter())
            .map(|(moves, seen)| {
                note(seen);
                moves
            })
            .collect();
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
    /// changes the set only below the nodes it dropped rows from, so each event's memo of
    /// `Refine::cyc` is kept across rounds, and so are those of the union and the
    /// restriction: a node pair a round leaves alone answers from the memo. The memos are
    /// charged to the meter as they grow (`Charged`); when it refuses them the store stops,
    /// and so does the read (`stopped`).
    pub(super) fn loop_marks(&mut self) -> std::collections::BTreeSet<u32> {
        let top = self.top();
        let silent: Vec<(usize, u32)> = (self.silent.iter())
            .map(|&t| (t, self.rf.tries[t].root))
            .filter(|&(_, root)| root != END)
            .collect();
        let meter = Some(self.r.meter());
        let mut memos: Vec<CycMemo> = (silent.iter())
            .map(|_| Charged::new(meter, Part::Marks))
            .collect();
        let mut umemo = Charged::new(meter, Part::Marks);
        let mut kept = Charged::new(meter, Part::Marks);
        let mut x = self.root;
        loop {
            let mut y = ZERO;
            for (&(t, root), memo) in silent.iter().zip(&mut memos) {
                let c = (self.rf).cyc(t, root, x, x, top, false, memo, &mut umemo);
                y = self.rf.union(y, c, top, &mut umemo);
            }
            let next = self.rf.apply2(
                x,
                y,
                top,
                &mut |_, _, x, y| if y != 0 { x } else { 0 },
                &mut kept,
            );
            if next == x || self.rf.m.over {
                break;
            }
            x = next;
        }
        drop((memos, umemo, kept));
        let mut out = std::collections::BTreeSet::new();
        self.leaves(x, top, &mut FastMap::default(), &mut out);
        out
    }

    /// Why the stores stopped after `refine` returned, as `refine` would have: `cycle_blocks`
    /// makes maps in the store and memos charged beside them, and once the store passes its
    /// cap or the pool refuses a map or a memo, every map made from then on is `ZERO`,
    /// so its blocks may miss some that loop; a walk of `moves` the pool refused misses
    /// pairs. `None` while every map and pair is right.
    pub(crate) fn stopped(&self) -> Option<Stop> {
        (self.rf.m.over || self.r.meter().over()).then(|| stop_at(&self.r, false))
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
            false => Err(stop_at(r, false)),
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
            return Err(stop_at(r, rf.m.costly()));
        }
        self.charge(prefix, r)?;
        self.memo.insert((n, prefix.clone()), out);
        Ok(out)
    }
}

/// Why `refine` stopped.
pub(crate) enum Stop {
    /// The map store passed the most nodes it may hold (`Maps::room`).
    Nodes,
    /// The run's memory pool refused what the stores would hold (`meter.rs`).
    Memory,
    /// A round had more blocks than asked for.
    Blocks,
    /// The map stores made more nodes than the cost guard of `refine_within` allows.
    Cost,
    /// The map stores made more nodes than the work budget had left.
    Work,
}

/// The partition of `r`, the engine's set of `ts`, refining the labels of `key` (cells), stable
/// under the silent moves (divergence-blind stuttering) and the rises (strongly); `is_rise`
/// per action.
/// Stops when the pool refuses a store or a memo, or once a round has more than `most_blocks`
/// blocks: each round only splits blocks, so the partition would have more too.
#[cfg(test)]
pub(super) fn refine(
    r: Reached,
    key: &[usize],
    is_rise: &[bool],
    most_blocks: usize,
) -> Result<SymPartition, Stop> {
    refine_within(r, key, is_rise, most_blocks, usize::MAX, usize::MAX)
}

/// `refine`, stopped once its map stores, counted over every round and compaction, have made
/// more nodes than one of two caps: with `Stop::Cost` past the cost guard's, `guarded`, and
/// with `Stop::Work` past what the work budget has left, `worked`.
pub(super) fn refine_within(
    r: Reached,
    key: &[usize],
    is_rise: &[bool],
    most_blocks: usize,
    guarded: usize,
    worked: usize,
) -> Result<SymPartition, Stop> {
    let most_made = guarded.min(worked);
    // Why a store stopped at its cap stopped the refinement.
    let past = |stop: Stop| match stop {
        Stop::Cost if worked < guarded => Stop::Work,
        stop => stop,
    };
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
    let mut rf = Refine {
        inert_only: false,
        m: Maps::new(dom, Some(r.meter())).capped(most_made),
        sets: Sets::new(Some(r.meter())),
        tuples: Tuples::new(Some(r.meter())),
        tries: Vec::new(),
        top: w - 1,
        meter: Some(std::sync::Arc::clone(r.meter())),
        _held: None,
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
    let mut p = (labels.walk(&r, &mut rf, r.root, w - 1, &mut Vec::new())).map_err(past)?;
    let mut blocks = labels.of.len();
    drop(labels);
    // The tries, after the labels, which may stop at the block limit first. They and the rows
    // they are built from are charged before they are built: each trie's rows at once, and
    // its nodes as they grow (`Trie::of`).
    let stop = || stop_at(&r, false);
    let mut held = Some(r.meter().slot(Part::Refinement));
    let side = |e: &super::learn::Event| {
        let (act, reads) = &r.groups[e.group];
        let act = act.unwrap_or_else(|| {
            ActId::at(u32::from_le_bytes(e.params[..4].try_into().unwrap()) as usize)
        });
        (slot[&(e.group, is_rise[act.index()])], reads)
    };
    let mut counts = vec![0usize; rows.len()];
    for e in &r.events {
        counts[side(e).0] += e.tuples.len();
    }
    let bytes_of = |i: usize| Trie::rows_bytes(counts[i], counts[i], supports[i].len());
    let mut rows_left: u64 = (0..rows.len()).map(bytes_of).sum();
    if !fits(&mut held, rows_left) {
        return Err(stop());
    }
    for (i, rows) in rows.iter_mut().enumerate() {
        rows.reserve_exact(counts[i]);
    }
    for e in &r.events {
        let (i, reads) = side(e);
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
    let mut tries: Vec<Trie> = Vec::with_capacity(rows.len());
    let mut tries_bytes = 0u64;
    for (i, mut rows) in rows.into_iter().enumerate() {
        let levels: Vec<usize> = supports[i].iter().map(|&c| r.level_of[c]).collect();
        rows.sort_unstable();
        rows.dedup();
        let t = Trie::of(&levels, &rows, &mut held, tries_bytes + rows_left).ok_or_else(stop)?;
        rows_left -= bytes_of(i);
        tries_bytes += t.bytes();
        tries.push(t);
    }
    let silent: Vec<usize> = (0..tries.len()).filter(|&i| !rise_of[i]).collect();
    let rise: Vec<usize> = (0..tries.len()).filter(|&i| rise_of[i]).collect();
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
        let rows_bytes = Trie::rows_bytes(e.tuples.len(), e.tuples.len(), support.len());
        if !fits(&mut held, tries_bytes + rows_bytes) {
            return Err(stop());
        }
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
        let t = Trie::of(&levels, &rows, &mut held, tries_bytes + rows_bytes).ok_or_else(stop)?;
        tries_bytes += t.bytes();
        tries.push(t);
        event_tries.push((ei, act, params, tries.len() - 1));
    }
    if !fits(&mut held, tries_bytes) {
        return Err(stop());
    }
    rf.tries = tries;
    rf._held = held;
    // Nodes in the store after the last compaction.
    let mut live = 0usize;
    // Nodes the stores replaced so far made, and the cap of the next store: what the guard
    // has left once the store in use is counted.
    let mut spent = 0usize;
    let left = |spent: usize, m: &Maps| most_made.saturating_sub(spent + m.nodes()).max(1);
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
                    &mut rf.memo(),
                ),
                false => rf.apply2(
                    p,
                    delta,
                    w - 1,
                    &mut |_, tu, p, d| if d == 0 { 0 } else { tu.intern([p, d, 0]) },
                    &mut rf.memo(),
                ),
            };
            rf.inert_only = !first;
            let mut umemo = rf.memo();
            let mut add = ZERO;
            for &t in &silent {
                let root = rf.tries[t].root;
                if root == END {
                    continue;
                }
                let a = rf.wstep(t, root, p, z, w - 1, &mut rf.memo(), &mut umemo);
                add = rf.union(add, a, w - 1, &mut umemo);
            }
            delta = rf.apply2(
                add,
                wmap,
                w - 1,
                &mut |sets, _, a, w| sets.diff(a, w),
                &mut rf.memo(),
            );
            wmap = rf.union(wmap, delta, w - 1, &mut rf.memo());
            first = false;
            if rf.m.over || r.meter().over() {
                return Err(past(stop_at(&r, rf.m.costly())));
            }
            // Compact when the store has grown well past what it held after the last one.
            if rf.m.nodes() > 4 * live.max(100_000) {
                let mut fresh =
                    Maps::new(rf.m.dom.clone(), Some(r.meter())).capped(left(spent, &rf.m));
                p = copy(&rf.m, p, w - 1, &mut fresh, &mut rf.memo());
                wmap = copy(&rf.m, wmap, w - 1, &mut fresh, &mut rf.memo());
                delta = copy(&rf.m, delta, w - 1, &mut fresh, &mut rf.memo());
                spent += rf.m.nodes();
                rf.m = fresh;
                live = rf.m.nodes();
            }
            if rf.m.over || r.meter().over() {
                return Err(past(stop_at(&r, rf.m.costly())));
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
            &mut rf.memo(),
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
            &mut rf.memo(),
        );
        let now = fresh.len();
        let mut m2 = Maps::new(rf.m.dom.clone(), Some(r.meter())).capped(left(spent, &rf.m));
        p = copy(&rf.m, np, w - 1, &mut m2, &mut rf.memo());
        if rf.m.over || m2.over || r.meter().over() {
            return Err(past(stop_at(&r, rf.m.costly() || m2.costly())));
        }
        if now > most_blocks {
            return Err(Stop::Blocks);
        }
        spent += rf.m.nodes();
        rf.m = m2;
        live = rf.m.nodes();
        // The next partition refines this one, so the same count is the same partition: no
        // block split, and the partition is stable.
        if now == blocks {
            break;
        }
        blocks = now;
    }
    // The readers make maps in the last store: the caps held the refinement alone.
    rf.m.cap = rf.m.room;
    Ok(SymPartition {
        root: p,
        blocks,
        count: r.count,
        tables: 0,
        tables_slot: r.meter().slot(Part::Classes),
        rf,
        r,
        silent,
        event_tries,
        is_rise: is_rise.to_vec(),
        rise_index: None,
    })
}

/// Why the stores stopped: the meter's refusal, else the cap of `refine_within` when a store
/// stopped at it (`costly`), else the most nodes a store may hold (`Maps::room`).
fn stop_at(r: &Reached, costly: bool) -> Stop {
    match (r.meter().over(), costly) {
        (true, _) => Stop::Memory,
        (false, true) => Stop::Cost,
        (false, false) => Stop::Nodes,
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
    /// What `seen` and `pairs` hold, charged before `seen` doubles and as `pairs` doubles.
    slot: Option<Slot>,
    /// The meter refused the walk's growth: the pairs miss some.
    stopped: bool,
}

impl PairWalk<'_> {
    /// Adds the pairs `(P(s), P(t))`, `P(s) != P(t)`, of the rows `s` under map node `ps` at
    /// `lvl` and their successors `t` under `z` by trie node `tn`.
    fn walk(&mut self, tn: u32, ps: u32, z: u32, lvl: usize) {
        // Past the trie's end each successor keeps the source's values, so the same map gives
        // each row its own block.
        if self.stopped || ps == ZERO || z == ZERO || (tn == END && ps == z) {
            return;
        }
        if self.seen.len() == self.seen.capacity() && !self.charge(1, 0) {
            return;
        }
        if !self.seen.insert((tn, ps, z)) {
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

    /// Sets the walk's slot to what `seen` holds with `more` entries more and `pairs` with
    /// `pairs` more, a B-tree's entry counted twice for its nodes' room; false, and the walk
    /// stops, when the meter refused it.
    fn charge(&mut self, more: usize, pairs: usize) -> bool {
        let (len, cap) = (self.seen.len(), self.seen.capacity());
        let bytes = table_with::<(u32, u32, u32)>(len, cap, more)
            + 2 * ((self.pairs.len() + pairs) * size_of::<(u32, u32)>()) as u64;
        self.stopped = !store::fits(&mut self.slot, bytes);
        !self.stopped
    }

    /// One level down from `lvl`: at level 0, `a` and `b` are the blocks.
    fn step(&mut self, tn: u32, a: u32, b: u32, lvl: usize) {
        match lvl {
            0 => {
                let new = a != ZERO && b != ZERO && a != b && self.pairs.insert((a, b));
                if new && self.pairs.len().is_power_of_two() {
                    self.charge(0, 0);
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
