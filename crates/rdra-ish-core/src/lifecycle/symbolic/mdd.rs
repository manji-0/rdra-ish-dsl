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
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use crate::fasthash::{fx_step, FastMap};
use crate::lifecycle::narrow::{id32, id8};

use super::meter::{table, vec, vec_with, Meter, Part, Slot};

#[cfg(feature = "shadow")]
mod reference;
#[cfg(test)]
mod tests;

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
    (u32::MAX as usize - 2) / (widest + HEAD)
}

/// The most nodes a diagram whose meter charges no pool holds, as `read::ROW_CAP` bounds the
/// readers there: with no pool nothing else bounds what it holds. Every command of the CLI
/// charges its runs to a pool (`--memory`), so only the tests and a caller of the library
/// with no pool, such as `export`'s reduced cones, meet this cap.
pub(super) const NO_POOL_NODES: usize = 4_000_000;

pub(super) struct Mdd {
    /// Per level, how many values it has.
    dom: Vec<usize>,
    /// The terminals, one cell each, then each node: its level, its mark, its children. A
    /// node's number is where it starts.
    cells: Vec<u32>,
    /// The nodes held, the terminals included.
    nodes: usize,
    /// Every node but the terminals, filed under `hash` of its level and children: its number
    /// in the low half, the hash in the high one, 0 for a free place.
    unique: Vec<u64>,
    unions: Cache,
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
    /// The twin of `unique` and `unions`.
    #[cfg(feature = "shadow")]
    nodes_twin: reference::Nodes,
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
            cells: vec![u32::MAX, u32::MAX],
            nodes: 2,
            unique: Vec::new(),
            unions: Cache::new(MOST_UNIONS),
            most_made: usize::MAX,
            dropped: 0,
            peak: 0,
            full: false,
            past_made: false,
            slot: None,
            #[cfg(feature = "shadow")]
            nodes_twin: reference::Nodes::default(),
        }
    }

    /// This diagram, its memory counted in `meter` as `part`: a growth the meter refuses
    /// makes it `full`. With no pool to charge, it holds at most `NO_POOL_NODES` nodes.
    pub(super) fn metered(mut self, meter: Option<&Arc<Meter>>, part: Part) -> Mdd {
        if !meter.is_some_and(|m| m.pooled()) {
            self.cap = self.cap.min(NO_POOL_NODES);
        }
        self.slot = meter.map(|m| m.slot(part));
        let bytes = self.bytes_with(0);
        self.fits(bytes);
        self
    }

    /// The meter the diagram is counted in.
    pub(super) fn meter(&self) -> Option<&Arc<Meter>> {
        self.slot.as_ref().map(Slot::meter)
    }

    /// The bytes the diagram holds once it holds a node of `cells` cells more, if any.
    fn bytes_with(&self, cells: usize) -> u64 {
        let more = usize::from(cells > 0);
        vec_with::<u32>(self.cells.len(), self.cells.capacity(), cells)
            + vec::<u64>(places(self.nodes + more).max(self.unique.len()))
            + self.unions.bytes()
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
        table::<T>(self.nodes)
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
        self.cells[n as usize] as usize
    }

    /// The mark of node `n`, a number its user keeps on it: 0 until `set_mark` sets one, and
    /// after `collect`.
    pub(super) fn mark(&self, n: u32) -> u32 {
        self.cells[n as usize + 1]
    }

    pub(super) fn set_mark(&mut self, n: u32, mark: u32) {
        self.cells[n as usize + 1] = mark;
    }

    /// Runs `step` on every node held but the terminals, each after its children. `step` may
    /// overwrite the cells of the nodes it was given, not those of a later one.
    fn walk(&mut self, mut step: impl FnMut(&mut Mdd, u32)) {
        let mut n = 2;
        while n < self.cells.len() {
            let next = n + HEAD + self.dom[self.cells[n] as usize];
            step(self, id32(n));
            n = next;
        }
    }

    /// Every node held but the terminals, each after its children.
    pub(super) fn each_node(&self) -> impl Iterator<Item = u32> + '_ {
        let mut at = 2;
        std::iter::from_fn(move || {
            let n = at;
            let l = *self.cells.get(n)?;
            at += HEAD + self.dom[l as usize];
            Some(id32(n))
        })
    }

    /// How many nodes the diagram made, the terminals and those `collect` dropped included.
    pub(super) fn made(&self) -> usize {
        self.dropped + self.nodes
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
        self.nodes
    }

    /// The most nodes the diagram held at once, the terminals included.
    pub(super) fn peak(&self) -> usize {
        self.peak.max(self.nodes)
    }

    pub(super) fn kids(&self, n: u32) -> &[u32] {
        let at = n as usize + HEAD;
        &self.cells[at..at + self.dom[self.cells[n as usize] as usize]]
    }

    pub(super) fn kid(&self, n: u32, value: usize) -> u32 {
        self.cells[n as usize + HEAD + value]
    }

    /// The node at `level` with children `ch`: `EMPTY` when every child is.
    pub(super) fn mk(&mut self, level: usize, ch: &[u32]) -> u32 {
        debug_assert_eq!(ch.len(), self.dom[level]);
        if ch.iter().all(|c| *c == EMPTY) {
            return EMPTY;
        }
        if places(self.nodes + 1) > self.unique.len() && !self.rehash() {
            return EMPTY;
        }
        let (h, i) = match self.find(level, ch) {
            Ok(n) => {
                #[cfg(feature = "shadow")]
                self.nodes_twin.check_mk(level, ch, n, false);
                return n;
            }
            Err(free) => free,
        };
        if self.nodes >= self.cap {
            self.full = true;
            return EMPTY;
        }
        if self.made() >= self.most_made {
            self.past_made |= !self.full;
            self.full = true;
            return EMPTY;
        }
        let at = self.cells.len();
        let len = HEAD + ch.len();
        if at + len > self.cells.capacity() && !self.fits(self.bytes_with(len)) {
            return EMPTY;
        }
        self.cells.push(id32(level));
        self.cells.push(0);
        self.cells.extend_from_slice(ch);
        self.nodes += 1;
        self.unique[i] = u64::from(h) << 32 | at as u64;
        #[cfg(feature = "shadow")]
        self.nodes_twin.check_mk(level, ch, id32(at), true);
        id32(at)
    }

    /// The node at `level` with children `ch`, or its hash and the free place it would take.
    fn find(&self, level: usize, ch: &[u32]) -> Result<u32, (u32, usize)> {
        let h = hash(id32(level), ch);
        let mask = self.unique.len() - 1;
        let mut i = place(h, self.unique.len());
        loop {
            let e = self.unique[i];
            if e == 0 {
                return Err((h, i));
            }
            let (of, n) = halves(e);
            if of == h && self.holds(n, level, ch) {
                return Ok(n);
            }
            i = (i + 1) & mask;
        }
    }

    /// Doubles the unique table; false when the meter refused it.
    fn rehash(&mut self) -> bool {
        if !self.fits(self.bytes_with(HEAD)) {
            return false;
        }
        let old = std::mem::take(&mut self.unique);
        self.unique = vec![0; places(self.nodes + 1).max(old.len())];
        for e in old.into_iter().filter(|&e| e != 0) {
            self.file(e);
        }
        true
    }

    /// Files the entry `e`, which the unique table does not hold, in its first free place.
    fn file(&mut self, e: u64) {
        let mask = self.unique.len() - 1;
        let mut i = place(halves(e).0, self.unique.len());
        while self.unique[i] != 0 {
            i = (i + 1) & mask;
        }
        self.unique[i] = e;
    }

    /// Whether node `n` is at `level` with children `ch`.
    fn holds(&self, n: u32, level: usize, ch: &[u32]) -> bool {
        let at = n as usize;
        self.cells[at] as usize == level && self.cells[at + HEAD..at + HEAD + ch.len()] == *ch
    }

    /// Drops every node that no node of `roots` reaches and numbers the rest anew, in the
    /// order they were made, rewriting `roots` to the new numbers. Any other number of a node
    /// is void after it, and the memo of `union` is emptied.
    pub(super) fn collect(&mut self, roots: &mut [u32]) {
        #[cfg(feature = "shadow")]
        let before = (self.cells.clone(), roots.to_vec());
        self.peak = self.peak.max(self.nodes);
        self.unique = Vec::new();
        self.unions = Cache::new(MOST_UNIONS);
        // A mark of 1 tells a node some root reaches.
        self.walk(|m, n| m.set_mark(n, 0));
        let mut left: Vec<u32> = roots.to_vec();
        while let Some(n) = left.pop() {
            if n > ONE && self.mark(n) == 0 {
                self.set_mark(n, 1);
                left.extend_from_slice(self.kids(n));
            }
        }
        // Then a mark holds the node's new number, 0 for a node dropped. A node's children are
        // numbered below it, so their new numbers are there when its own are rewritten, and
        // every number is read before a node moves over it.
        let (mut held, mut at) = (2usize, 2usize);
        self.walk(|m, n| {
            if m.mark(n) != 0 {
                m.set_mark(n, id32(at));
                held += 1;
                at += HEAD + m.dom[m.level(n)];
            }
        });
        let new = |m: &Mdd, n: u32| match n {
            EMPTY | ONE => n,
            n => m.mark(n),
        };
        for r in roots.iter_mut() {
            *r = new(self, *r);
        }
        self.walk(|m, n| {
            if m.mark(n) != 0 {
                for v in 0..m.dom[m.level(n)] {
                    let k = new(m, m.kid(n, v));
                    m.cells[n as usize + HEAD + v] = k;
                }
            }
        });
        self.walk(|m, n| {
            let to = m.mark(n) as usize;
            if to != 0 {
                let from = n as usize;
                let len = HEAD + m.dom[m.level(n)];
                m.cells.copy_within(from..from + len, to);
                m.cells[to + 1] = 0;
            }
        });
        self.cells.truncate(at);
        self.cells.shrink_to(2 * at);
        self.dropped += self.nodes - held;
        self.nodes = held;
        self.unique = vec![0; places(held)];
        self.walk(|m, n| {
            let h = hash(m.cells[n as usize], m.kids(n));
            m.file(u64::from(h) << 32 | u64::from(n));
        });
        let bytes = self.bytes_with(0);
        self.fits(bytes);
        #[cfg(feature = "shadow")]
        {
            self.collect_twin(&before, roots);
            self.nodes_twin = reference::Nodes::renumbered(self);
        }
    }

    /// The `shadow` twin of `collect`: each root holds the set it held, and the unique table
    /// finds each node under its own level and children. `before` is the nodes and the roots
    /// before the call, `roots` the roots after it. Two quasi-reduced diagrams over one order
    /// hold one set exactly when their nodes match child for child.
    #[cfg(feature = "shadow")]
    fn collect_twin(&self, before: &(Vec<u32>, Vec<u32>), roots: &[u32]) {
        fn same(m: &Mdd, old: &[u32], (o, n): (u32, u32), memo: &mut FastMap<u32, u32>) -> bool {
            if o <= ONE || n <= ONE {
                return o == n;
            }
            if let Some(&seen) = memo.get(&o) {
                return seen == n;
            }
            let (at, l) = (o as usize + HEAD, old[o as usize]);
            let ok = l == m.cells[n as usize]
                && (old[at..at + m.dom[l as usize]].iter().zip(m.kids(n)))
                    .all(|(&a, &b)| same(m, old, (a, b), memo));
            memo.insert(o, n);
            ok
        }
        let (old, old_roots) = before;
        let mut memo = FastMap::default();
        for (&o, &n) in old_roots.iter().zip(roots) {
            assert!(
                same(self, old, (o, n), &mut memo),
                "shadow: symbolic::Mdd::collect: root {o}, now {n}, no longer holds its set"
            );
        }
        for id in self.each_node() {
            assert!(
                self.find(self.level(id), self.kids(id)) == Ok(id),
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
        if let Some(r) = self.unions.get(key) {
            return r;
        }
        let l = self.level(a);
        let mut ch = Row::new(self.dom[l]);
        for i in 0..self.dom[l] {
            let (x, y) = (self.kid(a, i), self.kid(b, i));
            ch[i] = self.union(x, y);
        }
        let r = self.mk(l, &ch);
        #[cfg(feature = "shadow")]
        if !self.full {
            self.nodes_twin.check_union(key, r);
        }
        if self.unions.crowded() && !self.fits(self.bytes_with(0) + self.unions.bytes()) {
            return r;
        }
        self.unions.put(key, r);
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
        let mut ch = Row::new(self.dom[l]);
        for v in 0..self.dom[l] {
            let (x, y) = (self.kid(a, v), self.kid(b, v));
            ch[v] = self.minus(x, y, memo);
        }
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

/// The cells of a node beside its children: its level and its mark.
const HEAD: usize = 2;

/// The most entries the cache of `union` holds.
const MOST_UNIONS: usize = 1 << 22;

/// The places of the unique table for `nodes` nodes, at most three quarters of them taken.
fn places(nodes: usize) -> usize {
    (nodes + nodes / 3 + 1).next_power_of_two().max(16)
}

/// The place of the `len` of a table, a power of two, where hash `h` goes.
fn place(h: u32, len: usize) -> usize {
    ((u64::from(h) * len as u64) >> 32) as usize
}

/// The place of `key` in a table of `len` places, a power of two.
pub(super) fn place3(key: [u32; 3], len: usize) -> usize {
    let h = key.iter().fold(0, |h, &k| fx_step(h, u64::from(k)));
    place(halves(h).0, len)
}

/// The high half of `e` and the low one.
#[allow(clippy::cast_possible_truncation)]
fn halves(e: u64) -> (u32, u32) {
    ((e >> 32) as u32, e as u32)
}

/// The hash a node of `level` with children `ch` is filed under in the unique table.
fn hash(level: u32, ch: &[u32]) -> u32 {
    halves((ch.iter()).fold(u64::from(level) + 1, |h, &c| fx_step(h, u64::from(c)))).0
}

/// The children of a node being made: on the stack for up to `FEW` of them.
pub(super) struct Row {
    few: [u32; FEW],
    many: Vec<u32>,
    len: usize,
}

const FEW: usize = 10;

impl Row {
    /// `len` empty children.
    pub(super) fn new(len: usize) -> Row {
        Row {
            few: [EMPTY; FEW],
            many: if len > FEW {
                vec![EMPTY; len]
            } else {
                Vec::new()
            },
            len,
        }
    }
}

impl Deref for Row {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        if self.len > FEW {
            &self.many
        } else {
            &self.few[..self.len]
        }
    }
}

impl DerefMut for Row {
    fn deref_mut(&mut self) -> &mut [u32] {
        if self.len > FEW {
            &mut self.many
        } else {
            &mut self.few[..self.len]
        }
    }
}

/// What an operation gave for two numbers, the first not 0, in one place a pair: a later pair
/// takes the place of an earlier one, whose result is then worked out again.
pub(super) struct Cache {
    /// The pair and its result, all 0 where none is.
    at: Vec<[u32; 3]>,
    /// The entries put since the cache last grew, and the most places it may have.
    puts: usize,
    most: usize,
}

impl Cache {
    pub(super) fn new(most: usize) -> Cache {
        Cache {
            at: Vec::new(),
            puts: 0,
            most,
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        vec::<[u32; 3]>(self.at.len())
    }

    fn place(&self, (a, b): (u32, u32)) -> usize {
        let h = fx_step(fx_step(0, u64::from(a)), u64::from(b));
        place(halves(h).0, self.at.len())
    }

    pub(super) fn get(&self, key: (u32, u32)) -> Option<u32> {
        if self.at.is_empty() {
            return None;
        }
        let e = self.at[self.place(key)];
        (e[0] == key.0 && e[1] == key.1).then_some(e[2])
    }

    /// Whether the next `put` doubles the cache.
    pub(super) fn crowded(&self) -> bool {
        self.puts >= self.at.len() && self.at.len() < self.most
    }

    pub(super) fn put(&mut self, key: (u32, u32), r: u32) {
        if self.crowded() {
            let len = (2 * self.at.len()).max(256);
            for e in std::mem::replace(&mut self.at, vec![[0; 3]; len]) {
                if e[0] != 0 {
                    let i = self.place((e[0], e[1]));
                    self.at[i] = e;
                }
            }
            self.puts = 0;
        }
        self.puts += 1;
        let i = self.place(key);
        self.at[i] = [key.0, key.1, r];
    }
}
