//! A quasi-reduced multi-valued decision diagram (MDD): a set of rows, one value per level.
//!
//! Level `k - 1` is the top and level 0 the bottom. A node at level `l` has one child per value
//! of the level's domain, each a node at level `l - 1` (or a terminal below level 0). No level
//! is skipped, so every path from the root names one value at every level. Equal nodes are one
//! node (the unique table), and a node whose children are all `EMPTY` is `EMPTY`.
//!
//! A node is made after its children, so its number is above theirs. `collect` drops the nodes
//! no root reaches and numbers the rest anew in the same order, so the nodes held follow the
//! sets kept, not every set made on the way.

use std::collections::HashMap;
use std::sync::Arc;

use hashbrown::HashTable;

use crate::fasthash::{fx_finish, fx_step, FastMap};
use crate::lifecycle::narrow::{id32, id8};

use super::meter::{table, table_with, vec, vec_with, Meter, Part, Slot};

/// The empty set.
pub(super) const EMPTY: u32 = 0;
/// The set of the one empty row: the terminal below level 0.
pub(super) const ONE: u32 = 1;

/// The most nodes a diagram over levels of `dom` values holds (`Mdd::full` past it): a node's
/// number and its children's offset in `kids` are `u32`s. A limit of the representation, not
/// of the engine's resources: the pool (`--memory`) bounds what the diagram holds, and the
/// work budget what the set's diagram makes (`Mdd::make_at_most`), long before it.
pub(super) fn id_room(dom: &[usize]) -> usize {
    let widest = dom.iter().copied().max().unwrap_or(1).max(1);
    u32::MAX as usize / widest
}

/// The most nodes a diagram whose meter charges no pool holds, as `read::ROW_CAP` bounds the
/// readers there: with no pool nothing else bounds what it holds. Every command of the CLI
/// charges its runs to a pool (`--memory`), so only the tests and a caller of the library
/// with no pool, such as `export`'s reduced cones, meet this cap.
pub(super) const NO_POOL_NODES: usize = 4_000_000;

pub(super) struct Mdd {
    /// Per level, how many values it has.
    dom: Vec<usize>,
    /// Per node, its level; the terminals' is `u32::MAX`.
    lvl: Vec<u32>,
    /// Per node, where its children start in `kids`.
    off: Vec<u32>,
    kids: Vec<u32>,
    /// Every node but the terminals, filed under `hash` of its level and children.
    unique: HashTable<u32>,
    union_memo: FastMap<(u32, u32), u32>,
    /// The cap of nodes held: `id_room`, `NO_POOL_NODES` when the meter charges no pool, or a
    /// test's.
    cap: usize,
    /// The most nodes the diagram may have made (`made`): what the work budget leaves the
    /// set's diagram while saturation runs (`make_at_most`), else `usize::MAX`.
    most_made: usize,
    /// The nodes `collect` dropped.
    dropped: usize,
    /// The most nodes held at once, as of the last `collect`.
    peak: usize,
    /// A node past `cap` or `most_made` was asked for, or the meter refused the memory one
    /// needed: `mk` gave `EMPTY` in its place, so every result since is wrong and the caller
    /// gives up.
    pub(super) full: bool,
    /// The diagram is `full` for a node past `most_made`, not for its cap or its meter.
    pub(super) past_made: bool,
    /// What the diagram holds of the engine's meter (`metered`), set before it grows.
    slot: Option<Slot>,
}

impl Mdd {
    pub(super) fn new(dom: Vec<usize>) -> Mdd {
        let cap = id_room(&dom);
        Mdd::with_cap(dom, cap)
    }

    /// A diagram that holds at most `cap` nodes, at most `id_room`.
    pub(super) fn with_cap(dom: Vec<usize>, cap: usize) -> Mdd {
        Mdd {
            cap: cap.min(id_room(&dom)),
            dom,
            lvl: vec![u32::MAX, u32::MAX],
            off: vec![0, 0],
            kids: Vec::new(),
            unique: HashTable::new(),
            union_memo: HashMap::default(),
            most_made: usize::MAX,
            dropped: 0,
            peak: 0,
            full: false,
            past_made: false,
            slot: None,
        }
    }

    /// This diagram, its memory counted in `meter` as `part`: a growth the meter refuses
    /// makes it `full`. With no pool to charge, it holds at most `NO_POOL_NODES` nodes.
    pub(super) fn metered(mut self, meter: Option<&Arc<Meter>>, part: Part) -> Mdd {
        if !meter.is_some_and(|m| m.pooled()) {
            self.cap = self.cap.min(NO_POOL_NODES);
        }
        self.slot = meter.map(|m| m.slot(part));
        let bytes = self.bytes_with(0, 0, 0);
        self.fits(bytes);
        self
    }

    /// The meter the diagram is counted in.
    pub(super) fn meter(&self) -> Option<&Arc<Meter>> {
        self.slot.as_ref().map(Slot::meter)
    }

    /// The bytes the diagram holds once it holds `nodes` more nodes of `kids` children in
    /// all and `memo` more entries in the memo of `union`.
    fn bytes_with(&self, nodes: usize, kids: usize, memo: usize) -> u64 {
        vec_with::<u32>(self.lvl.len(), self.lvl.capacity(), nodes)
            + vec_with::<u32>(self.off.len(), self.off.capacity(), nodes)
            + vec_with::<u32>(self.kids.len(), self.kids.capacity(), kids)
            + table_with::<u32>(self.unique.len(), self.unique.capacity(), nodes)
            + table_with::<((u32, u32), u32)>(
                self.union_memo.len(),
                self.union_memo.capacity(),
                memo,
            )
            + vec::<usize>(self.dom.capacity())
    }

    /// Sets the diagram's slot to `bytes`; false, making the diagram `full`, when the meter
    /// refuses it. A diagram with no meter always fits.
    fn fits(&mut self, bytes: u64) -> bool {
        let fits = self.slot.as_mut().is_none_or(|s| s.set(bytes));
        self.full |= !fits;
        fits
    }

    /// The bytes a walk of every node held takes for a memo of entries `T`: what `count`,
    /// `project` and the readers' walks hold beside the diagram.
    pub(super) fn walk_bytes<T>(&self) -> u64 {
        table::<T>(self.lvl.len())
    }

    /// Adds a level of `d` values and gives its number. A node names the level of each child, so
    /// a level need not lie above the ones before it (`learn/live.rs`).
    pub(super) fn add_level(&mut self, d: usize) -> usize {
        self.dom.push(d);
        self.cap = self.cap.min(id_room(&self.dom));
        self.dom.len() - 1
    }

    /// How many levels the diagram has.
    pub(super) fn levels(&self) -> usize {
        self.dom.len()
    }

    /// How many values level `l` has.
    pub(super) fn dom(&self, l: usize) -> usize {
        self.dom[l]
    }

    /// The level of node `n`, which is not a terminal.
    pub(super) fn level(&self, n: u32) -> usize {
        debug_assert!(n > ONE, "a terminal has no level");
        self.lvl[n as usize] as usize
    }

    /// How many nodes the diagram made, the terminals and those `collect` dropped included.
    pub(super) fn made(&self) -> usize {
        self.dropped + self.lvl.len()
    }

    /// Lets the diagram make nodes while `made` stays below `most`; past it `mk` makes the
    /// diagram `full`. `usize::MAX` lifts the limit, not `full`.
    pub(super) fn make_at_most(&mut self, most: usize) {
        self.most_made = most;
    }

    /// The cap of nodes held.
    #[cfg(test)]
    pub(super) fn cap(&self) -> usize {
        self.cap
    }

    /// Sets the cap of nodes held.
    #[cfg(test)]
    pub(super) fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
    }

    /// How many nodes the diagram holds, the terminals included.
    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.lvl.len()
    }

    /// The most nodes the diagram held at once, the terminals included.
    pub(super) fn peak(&self) -> usize {
        self.peak.max(self.lvl.len())
    }

    pub(super) fn kids(&self, n: u32) -> &[u32] {
        let at = self.off[n as usize] as usize;
        &self.kids[at..at + self.dom[self.level(n)]]
    }

    pub(super) fn kid(&self, n: u32, value: usize) -> u32 {
        self.kids[self.off[n as usize] as usize + value]
    }

    /// The node at `level` with children `ch`: `EMPTY` when every child is.
    pub(super) fn mk(&mut self, level: usize, ch: &[u32]) -> u32 {
        debug_assert_eq!(ch.len(), self.dom[level]);
        if ch.iter().all(|c| *c == EMPTY) {
            return EMPTY;
        }
        let h = hash(id32(level), ch);
        if let Some(&n) = self.unique.find(h, |&n| self.holds(n, level, ch)) {
            return n;
        }
        if self.lvl.len() >= self.cap {
            self.full = true;
            return EMPTY;
        }
        if self.made() >= self.most_made {
            self.past_made |= !self.full;
            self.full = true;
            return EMPTY;
        }
        let grows = self.lvl.len() == self.lvl.capacity()
            || self.off.len() == self.off.capacity()
            || self.kids.len() + ch.len() > self.kids.capacity()
            || self.unique.len() == self.unique.capacity();
        if grows && !self.fits(self.bytes_with(1, ch.len(), 0)) {
            return EMPTY;
        }
        let id = id32(self.lvl.len());
        self.lvl.push(id32(level));
        self.off.push(id32(self.kids.len()));
        self.kids.extend_from_slice(ch);
        let (dom, lvl, off, kids) = (&self.dom, &self.lvl, &self.off, &self.kids);
        self.unique
            .insert_unique(h, id, |&n| node_hash(dom, lvl, off, kids, n));
        id
    }

    /// Whether node `n` is at `level` with children `ch`.
    fn holds(&self, n: u32, level: usize, ch: &[u32]) -> bool {
        self.lvl[n as usize] as usize == level && self.kids(n) == ch
    }

    /// Empties the memo of `union` if it holds over `most` entries.
    pub(super) fn trim_memo(&mut self, most: usize) {
        if self.union_memo.len() > most {
            self.union_memo = HashMap::default();
            let bytes = self.bytes_with(0, 0, 0);
            self.fits(bytes);
        }
    }

    /// Drops every node that no node of `roots` reaches and numbers the rest anew, in the
    /// order they were made, rewriting `roots` to the new numbers. Any other number of a node
    /// is void after it, and the memo of `union` is emptied.
    pub(super) fn collect(&mut self, roots: &mut [u32]) {
        #[cfg(feature = "shadow")]
        let before = (
            self.lvl.clone(),
            self.off.clone(),
            self.kids.clone(),
            roots.to_vec(),
        );
        let n = self.lvl.len();
        self.peak = self.peak.max(n);
        // The marks and the new numbers, beside the diagram while it is renumbered.
        let mut scratch = self.meter().map(|m| m.slot(Part::Scratch));
        if let Some(s) = scratch.as_mut() {
            self.full |= !s.set(5 * n as u64);
        }
        // A node's children are numbered below it, so one sweep down marks every node a root
        // reaches, and one sweep up numbers them anew and moves each down to its place.
        let mut keep = vec![false; n];
        keep[EMPTY as usize] = true;
        keep[ONE as usize] = true;
        for &r in roots.iter() {
            keep[r as usize] = true;
        }
        for id in (2..n).rev() {
            if keep[id] {
                for &k in self.kids(id32(id)) {
                    keep[k as usize] = true;
                }
            }
        }
        let mut new = vec![EMPTY; n];
        new[ONE as usize] = ONE;
        let (mut held, mut at) = (2usize, 0usize);
        for id in 2..n {
            if !keep[id] {
                continue;
            }
            let l = self.lvl[id];
            let d = self.dom[l as usize];
            let from = self.off[id] as usize;
            // `at <= from`, so each child is read before a write reaches its place.
            for j in 0..d {
                self.kids[at + j] = new[self.kids[from + j] as usize];
            }
            self.lvl[held] = l;
            self.off[held] = id32(at);
            new[id] = id32(held);
            held += 1;
            at += d;
        }
        self.dropped += n - held;
        self.lvl.truncate(held);
        self.off.truncate(held);
        self.kids.truncate(at);
        self.lvl.shrink_to(2 * held);
        self.off.shrink_to(2 * held);
        self.kids.shrink_to(2 * at);
        self.unique = HashTable::with_capacity(held - 2);
        let (dom, lvl, off, kids) = (&self.dom, &self.lvl, &self.off, &self.kids);
        for id in 2..id32(held) {
            let h = node_hash(dom, lvl, off, kids, id);
            self.unique
                .insert_unique(h, id, |&n| node_hash(dom, lvl, off, kids, n));
        }
        self.union_memo = HashMap::default();
        for r in roots.iter_mut() {
            *r = new[*r as usize];
        }
        drop(scratch);
        let bytes = self.bytes_with(0, 0, 0);
        self.fits(bytes);
        #[cfg(feature = "shadow")]
        self.collect_twin(&before, roots);
    }

    /// The `shadow` twin of `collect`: each root holds the set it held, and the unique table
    /// finds each node under its own level and children. `before` is the nodes and the roots
    /// before the call, `roots` the roots after it. Two quasi-reduced diagrams over one order
    /// hold one set exactly when their nodes match child for child.
    #[cfg(feature = "shadow")]
    fn collect_twin(&self, before: &(Vec<u32>, Vec<u32>, Vec<u32>, Vec<u32>), roots: &[u32]) {
        struct Old<'a> {
            lvl: &'a [u32],
            off: &'a [u32],
            kids: &'a [u32],
        }
        fn same(m: &Mdd, old: &Old, (o, n): (u32, u32), memo: &mut FastMap<u32, u32>) -> bool {
            if o <= ONE || n <= ONE {
                return o == n;
            }
            if let Some(&seen) = memo.get(&o) {
                return seen == n;
            }
            let l = old.lvl[o as usize];
            let at = old.off[o as usize] as usize;
            let old_kids = &old.kids[at..at + m.dom[l as usize]];
            let ok = l == m.lvl[n as usize]
                && (old_kids.iter().zip(m.kids(n))).all(|(&a, &b)| same(m, old, (a, b), memo));
            memo.insert(o, n);
            ok
        }
        let (lvl, off, kids, old_roots) = before;
        let old = Old { lvl, off, kids };
        let mut memo = FastMap::default();
        for (&o, &n) in old_roots.iter().zip(roots) {
            assert!(
                same(self, &old, (o, n), &mut memo),
                "shadow: symbolic::Mdd::collect: root {o}, now {n}, no longer holds its set"
            );
        }
        for id in 2..id32(self.lvl.len()) {
            let level = self.lvl[id as usize] as usize;
            let h = hash(id32(level), self.kids(id));
            assert!(
                self.unique
                    .find(h, |&n| self.holds(n, level, self.kids(id)))
                    == Some(&id),
                "shadow: symbolic::Mdd::collect: the unique table does not find node {id}"
            );
        }
        crate::shadow::compared(crate::shadow::Twin::SymbolicCollect);
    }

    pub(super) fn union(&mut self, a: u32, b: u32) -> u32 {
        if a == b || b == EMPTY {
            return a;
        }
        if a == EMPTY {
            return b;
        }
        let key = (a.min(b), a.max(b));
        if let Some(r) = self.union_memo.get(&key) {
            return *r;
        }
        let l = self.level(a);
        let ch: Vec<u32> = (0..self.dom[l])
            .map(|i| {
                let (x, y) = (self.kid(a, i), self.kid(b, i));
                self.union(x, y)
            })
            .collect();
        let r = self.mk(l, &ch);
        let len = self.union_memo.len();
        if len == self.union_memo.capacity() && !self.fits(self.bytes_with(0, 0, 1)) {
            return r;
        }
        self.union_memo.insert(key, r);
        r
    }

    /// The rows of `a` that `b` does not hold, two sets of one level. `memo` holds the pairs
    /// already walked.
    pub(super) fn minus(&mut self, a: u32, b: u32, memo: &mut FastMap<(u32, u32), u32>) -> u32 {
        if a == b || a == EMPTY {
            return EMPTY;
        }
        if b == EMPTY {
            return a;
        }
        if let Some(&r) = memo.get(&(a, b)) {
            return r;
        }
        let l = self.level(a);
        let ch: Vec<u32> = (0..self.dom[l])
            .map(|v| {
                let (x, y) = (self.kid(a, v), self.kid(b, v));
                self.minus(x, y, memo)
            })
            .collect();
        let r = self.mk(l, &ch);
        memo.insert((a, b), r);
        r
    }

    /// How many rows the set `n` holds, `None` past `u128::MAX`.
    pub(super) fn count(&self, n: u32) -> Option<u128> {
        self.count_in(n, &mut HashMap::default())
    }

    /// `count`, with `memo` holding the count of each node walked.
    pub(super) fn count_in(&self, n: u32, memo: &mut FastMap<u32, Option<u128>>) -> Option<u128> {
        match n {
            EMPTY => return Some(0),
            ONE => return Some(1),
            _ => {}
        }
        if let Some(c) = memo.get(&n) {
            return *c;
        }
        let mut total = Some(0u128);
        for &k in self.kids(n) {
            total = total.and_then(|t| t.checked_add(self.count_in(k, memo)?));
        }
        memo.insert(n, total);
        total
    }

    /// The set of `rows`, each one value per level from the top down, sorted.
    pub(super) fn of_rows(&mut self, rows: &[&[u8]]) -> u32 {
        self.of_rows_at(rows, 0)
    }

    fn of_rows_at(&mut self, rows: &[&[u8]], depth: usize) -> u32 {
        let k = self.dom.len();
        if rows.is_empty() {
            return EMPTY;
        }
        if depth == k {
            return ONE;
        }
        let level = k - 1 - depth;
        let mut ch = vec![EMPTY; self.dom[level]];
        let mut lo = 0;
        while lo < rows.len() {
            let v = rows[lo][depth];
            let hi = lo + rows[lo..].iter().take_while(|r| r[depth] == v).count();
            ch[usize::from(v)] = self.of_rows_at(&rows[lo..hi], depth + 1);
            lo = hi;
        }
        self.mk(level, &ch)
    }

    /// Whether the set `n` holds `row`, one value per level from the top down.
    pub(super) fn contains(&self, mut n: u32, row: &[u8]) -> bool {
        for &v in row {
            if n <= ONE {
                return false;
            }
            match self.kids(n).get(usize::from(v)) {
                Some(&k) => n = k,
                None => return false,
            }
        }
        n == ONE
    }

    /// Each row of the set `n`, from the top down, in the order of the values.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn rows(&self, n: u32) -> Vec<Vec<u8>> {
        self.rows_of(n, 0)
    }

    /// `rows`, of the set `n` of `count` rows, in a vector of exactly that capacity, as
    /// `learn::rows_bytes` charges it.
    pub(super) fn rows_of(&self, n: u32, count: u128) -> Vec<Vec<u8>> {
        let mut out = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        self.rows_into(n, &mut Vec::new(), &mut out);
        out
    }

    fn rows_into(&self, n: u32, cur: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        match n {
            EMPTY => {}
            ONE => out.push(cur.clone()),
            _ => {
                for (v, &k) in self.kids(n).iter().enumerate() {
                    cur.push(id8(v));
                    self.rows_into(k, cur, out);
                    cur.pop();
                }
            }
        }
    }

    /// The set `n` projected into `into` onto the levels `at` names: `at[l]` is the level of
    /// `into` that level `l` of this diagram goes to, or `None` for a level projected away.
    pub(super) fn project(&self, n: u32, into: &mut Mdd, at: &[Option<usize>]) -> u32 {
        self.project_in(n, into, at, &mut HashMap::default())
    }

    fn project_in(
        &self,
        n: u32,
        into: &mut Mdd,
        at: &[Option<usize>],
        memo: &mut FastMap<u32, u32>,
    ) -> u32 {
        if n <= ONE {
            return n;
        }
        if let Some(r) = memo.get(&n) {
            return *r;
        }
        let kids: Vec<u32> = self
            .kids(n)
            .iter()
            .map(|&k| self.project_in(k, into, at, memo))
            .collect();
        let r = match at[self.level(n)] {
            None => kids.into_iter().fold(EMPTY, |acc, k| into.union(acc, k)),
            Some(l) => into.mk(l, &kids),
        };
        memo.insert(n, r);
        r
    }
}

/// The hash a node of `level` with children `ch` is filed under in the unique table.
fn hash(level: u32, ch: &[u32]) -> u64 {
    fx_finish((ch.iter()).fold(u64::from(level), |h, &c| fx_step(h, u64::from(c))))
}

/// `hash` of node `n` of the diagram whose domains, levels, offsets and children these are.
fn node_hash(dom: &[usize], lvl: &[u32], off: &[u32], kids: &[u32], n: u32) -> u64 {
    let l = lvl[n as usize];
    let at = off[n as usize] as usize;
    hash(l, &kids[at..at + dom[l as usize]])
}
