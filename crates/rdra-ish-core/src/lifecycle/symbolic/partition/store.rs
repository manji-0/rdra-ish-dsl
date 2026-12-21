//! The stores the refinement works in: interned sets and tuples, the relations as tries, and
//! the map diagrams (`Maps`) with their node cap.
//!
//! Each store is charged to the engine's meter, which bounds it by the run's pool
//! (`--memory`); the maps' node cap is the cost guard's (`refine_within`) or the most nodes
//! their numbers name (`id_room`).

use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Arc;

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;

use super::super::meter::{boxed, table_with, vec, vec_with, Meter, Part, Slot};

/// How many nodes or sets a store makes between two checks of what it holds, besides the
/// checks before its tables and vectors grow: each makes a boxed key.
pub(super) const CHECK_EVERY: usize = 4096;

/// Sets `slot` to `bytes`; false when the meter refused them. With no slot, true.
pub(super) fn fits(slot: &mut Option<Slot>, bytes: u64) -> bool {
    slot.as_mut().is_none_or(|s| s.set(bytes))
}

/// A trie entry `(source, target, next)`.
pub(super) type Entry = (Option<u8>, Option<u8>, u32);
/// A cell of a relation's row: `(source, target)`, `None` for any value or the same.
pub(super) type Cell = (Option<u8>, Option<u8>);

pub(super) const ZERO: u32 = 0;

/// The most map nodes any store numbers: a node's number leaves its top bit to the loop marks'
/// memo (`ops::DIFFERS`).
pub(super) const MOST_IDS: usize = (1 << 31) - 1;

/// The most nodes a map store over levels of `dom` values holds (`Maps::over` past it): within
/// `MOST_IDS`, and a node's children's offset in `kids` is a `u32`. A limit of the
/// representation, not of the refinement's resources: the pool (`--memory`) bounds the store
/// long before it (one store of 34 M nodes held 7.8 GB on food-permit-ops at three instances).
pub(super) fn id_room(dom: &[usize]) -> usize {
    let widest = dom.iter().copied().max().unwrap_or(1).max(1);
    MOST_IDS.min(u32::MAX as usize / widest)
}

/// The most nodes a map store whose meter charges no pool holds, as `read::ROW_CAP` bounds the
/// readers there: with no pool nothing else bounds what it holds. Every command of the CLI
/// charges its runs to a pool (`--memory`), so only the tests and a caller of the library
/// with no pool, such as `export`'s reduced cones, meet this cap.
pub(super) const NO_POOL_NODES: usize = 8_000_000;

/// The end of a relation's trie: every level below is left as it is.
pub(super) const END: u32 = u32::MAX;

/// Interned sorted sets of `u32`, set 0 the empty one.
#[derive(Clone, Default)]
pub(super) struct Sets {
    pub(super) of: Vec<Box<[u32]>>,
    pub(super) id: FastMap<Box<[u32]>, u32>,
    pub(super) union: FastMap<(u32, u32), u32>,
    /// The bytes of the sets, each boxed twice: in `of` and as its key in `id`.
    heap: u64,
    slot: Option<Slot>,
}

impl Sets {
    /// A copy that no meter counts: cloning `slot` would charge the copy to the run's meter.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn unmetered(&self) -> Sets {
        Sets {
            of: self.of.clone(),
            id: self.id.clone(),
            union: self.union.clone(),
            heap: self.heap,
            slot: None,
        }
    }

    pub(super) fn new(meter: Option<&Arc<Meter>>) -> Sets {
        let mut s = Sets {
            slot: meter.map(|m| m.slot(Part::Partition)),
            ..Sets::default()
        };
        s.intern(Vec::new());
        s
    }

    /// The bytes the sets hold once `sets` more are interned and `unions` more remembered.
    fn bytes_with(&self, sets: usize, unions: usize) -> u64 {
        vec_with::<Box<[u32]>>(self.of.len(), self.of.capacity(), sets)
            + table_with::<(Box<[u32]>, u32)>(self.id.len(), self.id.capacity(), sets)
            + table_with::<((u32, u32), u32)>(self.union.len(), self.union.capacity(), unions)
            + self.heap
    }

    pub(super) fn intern(&mut self, v: Vec<u32>) -> u32 {
        if let Some(i) = self.id.get(&v[..]) {
            return *i;
        }
        let i = id32(self.of.len());
        self.heap += 2 * boxed(4 * v.len());
        if self.of.len() == self.of.capacity() || self.of.len().is_multiple_of(CHECK_EVERY) {
            // A refusal stops the refinement at its next check (`Meter::over`).
            let bytes = self.bytes_with(1, 0);
            fits(&mut self.slot, bytes);
        }
        let b: Box<[u32]> = v.into();
        self.of.push(b.clone());
        self.id.insert(b, i);
        i
    }
    pub(super) fn one(&mut self, x: u32) -> u32 {
        self.intern(vec![x])
    }
    pub(super) fn diff(&mut self, a: u32, b: u32) -> u32 {
        if a == 0 || b == 0 {
            return a;
        }
        if a == b {
            return 0;
        }
        let y = &self.of[b as usize];
        let out: Vec<u32> = (self.of[a as usize].iter())
            .copied()
            .filter(|x| y.binary_search(x).is_err())
            .collect();
        self.intern(out)
    }
    pub(super) fn union(&mut self, a: u32, b: u32) -> u32 {
        if a == b || b == 0 {
            return a;
        }
        if a == 0 {
            return b;
        }
        let key = (a.min(b), a.max(b));
        if let Some(r) = self.union.get(&key) {
            return *r;
        }
        let (x, y) = (&self.of[a as usize], &self.of[b as usize]);
        let mut out = Vec::with_capacity(x.len() + y.len());
        let (mut i, mut j) = (0, 0);
        while i < x.len() || j < y.len() {
            if j == y.len() || (i < x.len() && x[i] < y[j]) {
                out.push(x[i]);
                i += 1;
            } else if i == x.len() || y[j] < x[i] {
                out.push(y[j]);
                j += 1;
            } else {
                out.push(x[i]);
                i += 1;
                j += 1;
            }
        }
        let r = self.intern(out);
        if self.union.len() == self.union.capacity() {
            let bytes = self.bytes_with(0, 1);
            fits(&mut self.slot, bytes);
        }
        self.union.insert(key, r);
        r
    }
}

/// Interned tuples of leaves, tuple 0 reserved.
#[derive(Clone, Default)]
pub(super) struct Tuples {
    pub(super) of: Vec<[u32; 3]>,
    pub(super) id: FastMap<[u32; 3], u32>,
    slot: Option<Slot>,
}

impl Tuples {
    /// A copy that no meter counts, as `Sets::unmetered`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn unmetered(&self) -> Tuples {
        Tuples {
            of: self.of.clone(),
            id: self.id.clone(),
            slot: None,
        }
    }

    pub(super) fn new(meter: Option<&Arc<Meter>>) -> Tuples {
        let mut t = Tuples {
            slot: meter.map(|m| m.slot(Part::Partition)),
            ..Tuples::default()
        };
        t.of.push([0; 3]);
        t
    }
    pub(super) fn intern(&mut self, x: [u32; 3]) -> u32 {
        if let Some(i) = self.id.get(&x) {
            return *i;
        }
        if self.of.len() == self.of.capacity() || self.id.len() == self.id.capacity() {
            let bytes = vec_with::<[u32; 3]>(self.of.len(), self.of.capacity(), 1)
                + table_with::<([u32; 3], u32)>(self.id.len(), self.id.capacity(), 1);
            fits(&mut self.slot, bytes);
        }
        let i = id32(self.of.len());
        self.of.push(x);
        self.id.insert(x, i);
        i
    }
}

/// A relation over the engine's levels as a trie: per node its level and entries `(source,
/// target, next)`; a source `None` takes any value, a target `None` keeps the source.
#[derive(Clone)]
pub(super) struct Trie {
    pub(super) nodes: Vec<(usize, Vec<Entry>)>,
    pub(super) root: u32,
}

impl Trie {
    /// The bytes the trie holds: its nodes, and their entries at `entries` bytes.
    fn bytes_with(&self, entries: u64, more: usize) -> u64 {
        vec_with::<(usize, Vec<Entry>)>(self.nodes.len(), self.nodes.capacity(), more) + entries
    }

    /// The bytes of `rows`, a relation's rows of `len` cells each, held in a vector of
    /// capacity `cap`.
    pub(super) fn rows_bytes(rows: usize, cap: usize, len: usize) -> u64 {
        vec::<Vec<Cell>>(cap) + rows as u64 * boxed(len * size_of::<Cell>())
    }

    /// The union of `rows`, each over `levels` (descending), each cell `(source, target)`.
    /// `slot` is set to `held` and the trie's bytes before its nodes grow and every
    /// `CHECK_EVERY` nodes; `None` when it refused them.
    pub(super) fn of(
        levels: &[usize],
        rows: &[Vec<Cell>],
        slot: &mut Option<Slot>,
        held: u64,
    ) -> Option<Trie> {
        let mut t = Trie {
            nodes: Vec::new(),
            root: END,
        };
        if levels.is_empty() || rows.is_empty() {
            return Some(t);
        }
        // The bytes of the nodes' entries, at their vectors' capacities.
        let mut entries = 0u64;
        if !fits(slot, held + t.bytes_with(entries, 1)) {
            return None;
        }
        t.nodes.push((levels[0], Vec::new()));
        t.root = 0;
        for row in rows {
            let mut at = 0u32;
            for (k, &(s, g)) in row.iter().enumerate() {
                let last = k + 1 == levels.len();
                let found = (t.nodes[at as usize].1.iter()).find(|e| e.0 == s && e.1 == g);
                let next = match found {
                    Some(e) => e.2,
                    None => {
                        let next = match last {
                            true => END,
                            false => {
                                let n = t.nodes.len();
                                let due = n == t.nodes.capacity() || n.is_multiple_of(CHECK_EVERY);
                                if due && !fits(slot, held + t.bytes_with(entries, 1)) {
                                    return None;
                                }
                                t.nodes.push((levels[k + 1], Vec::new()));
                                id32(n)
                            }
                        };
                        let es = &mut t.nodes[at as usize].1;
                        let cap = es.capacity();
                        es.push((s, g, next));
                        entries += vec::<Entry>(es.capacity()) - vec::<Entry>(cap);
                        next
                    }
                };
                at = next;
            }
        }
        fits(slot, held + t.bytes_with(entries, 0)).then_some(t)
    }

    /// The bytes the trie holds.
    pub(super) fn bytes(&self) -> u64 {
        let entries = (self.nodes.iter()).map(|(_, es)| vec::<Entry>(es.capacity()));
        vec::<(usize, Vec<Entry>)>(self.nodes.capacity()) + entries.sum::<u64>()
    }
}

#[derive(Clone)]
pub(super) struct Maps {
    pub(super) dom: Vec<usize>,
    pub(super) lvl: Vec<u32>,
    pub(super) off: Vec<u32>,
    pub(super) kids: Vec<u32>,
    pub(super) unique: FastMap<Box<[u32]>, u32>,
    pub(super) scratch: Vec<u32>,
    /// A node past `cap` was asked for, or the meter refused the memory one needed: every map
    /// made since is wrong.
    pub(super) over: bool,
    /// The bytes of the boxed keys of `unique`.
    keys: u64,
    slot: Option<Slot>,
    /// The most nodes the store holds: `room`, or fewer under the cost guard of
    /// `refine_within`.
    pub(super) cap: usize,
    /// The most nodes it may hold at all: what its numbers name (`id_room`), and
    /// `NO_POOL_NODES` at the most when its meter charges no pool.
    pub(super) room: usize,
}

impl Maps {
    /// A copy that no meter counts, as `Sets::unmetered`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn unmetered(&self) -> Maps {
        Maps {
            dom: self.dom.clone(),
            lvl: self.lvl.clone(),
            off: self.off.clone(),
            kids: self.kids.clone(),
            unique: self.unique.clone(),
            scratch: Vec::new(),
            over: self.over,
            keys: self.keys,
            slot: None,
            cap: self.cap,
            room: self.room,
        }
    }

    pub(super) fn new(dom: Vec<usize>, meter: Option<&Arc<Meter>>) -> Maps {
        let room = match meter.is_some_and(|m| m.pooled()) {
            true => id_room(&dom),
            false => id_room(&dom).min(NO_POOL_NODES),
        };
        Maps {
            dom,
            lvl: vec![u32::MAX],
            off: vec![0],
            kids: Vec::new(),
            unique: HashMap::default(),
            scratch: Vec::new(),
            over: false,
            keys: 0,
            slot: meter.map(|m| m.slot(Part::Partition)),
            cap: room,
            room,
        }
    }

    /// This store, holding at most `cap` nodes, `room` at the most.
    pub(super) fn capped(mut self, cap: usize) -> Maps {
        self.cap = cap.min(self.room);
        self
    }

    /// Whether the store stopped at a cap below `room`: the cost guard's.
    pub(super) fn costly(&self) -> bool {
        self.over && self.cap < self.room && self.lvl.len() >= self.cap
    }

    /// The bytes the store holds once it holds one node more of `d` children.
    fn bytes_with(&self, d: usize) -> u64 {
        vec_with::<u32>(self.lvl.len(), self.lvl.capacity(), 1)
            + vec_with::<u32>(self.off.len(), self.off.capacity(), 1)
            + vec_with::<u32>(self.kids.len(), self.kids.capacity(), d)
            + table_with::<(Box<[u32]>, u32)>(self.unique.len(), self.unique.capacity(), 1)
            + self.keys
            + boxed(4 * (d + 1))
    }
    pub(super) fn kid(&self, n: u32, v: usize) -> u32 {
        match n {
            ZERO => 0,
            _ => self.kids[self.off[n as usize] as usize + v],
        }
    }
    pub(super) fn mk(&mut self, level: usize, ch: &[u32]) -> u32 {
        if ch.iter().all(|c| *c == 0) {
            return ZERO;
        }
        self.scratch.clear();
        self.scratch.push(id32(level));
        self.scratch.extend_from_slice(ch);
        if let Some(n) = self.unique.get(&self.scratch[..]) {
            return *n;
        }
        if self.lvl.len() >= self.cap {
            self.over = true;
            return ZERO;
        }
        let n = self.lvl.len();
        let grows = n == self.lvl.capacity()
            || self.kids.len() + ch.len() > self.kids.capacity()
            || self.unique.len() == self.unique.capacity()
            || n.is_multiple_of(CHECK_EVERY);
        if grows {
            let bytes = self.bytes_with(ch.len());
            if !fits(&mut self.slot, bytes) {
                self.over = true;
                return ZERO;
            }
        }
        self.keys += boxed(4 * (ch.len() + 1));
        let id = id32(self.lvl.len());
        self.lvl.push(id32(level));
        self.off.push(id32(self.kids.len()));
        self.kids.extend_from_slice(ch);
        self.unique
            .insert(self.scratch.clone().into_boxed_slice(), id);
        id
    }
    pub(super) fn nodes(&self) -> usize {
        self.lvl.len()
    }
}

/// The map `n` of `from` at `lvl`, made again in `to`. A refusal of the memo's growth stops
/// `to` (`Maps::over`).
pub(super) fn copy(
    from: &Maps,
    n: u32,
    lvl: usize,
    to: &mut Maps,
    memo: &mut impl super::ops::Table<u32>,
) -> u32 {
    if n == ZERO || to.over {
        return ZERO;
    }
    if let Some(r) = memo.find(&n) {
        return r;
    }
    let d = from.dom[lvl];
    let mut ch = Vec::with_capacity(d);
    for v in 0..d {
        let k = from.kid(n, v);
        ch.push(match lvl {
            0 => k,
            _ => copy(from, k, lvl - 1, to, memo),
        });
    }
    let r = to.mk(lvl, &ch);
    if !memo.put(n, r) {
        to.over = true;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{MemoryPool, MemorySize};

    /// With no pool to bound it, a store holds at most `NO_POOL_NODES` nodes, and the cost
    /// guard's cap stays within that; a meter that charges a pool lifts the cap to what the
    /// store's numbers name.
    #[test]
    fn a_store_with_no_pool_holds_at_most_no_pool_nodes() {
        let dom = vec![4; 3];
        assert!(NO_POOL_NODES < id_room(&dom));
        let alone = Meter::new(None);
        for meter in [None, Some(&alone)] {
            let m = Maps::new(dom.clone(), meter);
            assert_eq!(m.room, NO_POOL_NODES);
            assert_eq!(m.capped(usize::MAX).cap, NO_POOL_NODES);
        }
        let pool = MemoryPool::for_command(MemorySize::from_bytes(1 << 30).unwrap(), "--memory");
        let pooled = Meter::new(Some(pool));
        assert_eq!(Maps::new(dom.clone(), Some(&pooled)).room, id_room(&dom));
    }
}
