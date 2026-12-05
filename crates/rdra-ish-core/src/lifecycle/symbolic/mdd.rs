//! A quasi-reduced multi-valued decision diagram (MDD): a set of rows, one value per level.
//!
//! Level `k - 1` is the top and level 0 the bottom. A node at level `l` has one child per value
//! of the level's domain, each a node at level `l - 1` (or a terminal below level 0). No level
//! is skipped, so every path from the root names one value at every level. Equal nodes are one
//! node (the unique table), and a node whose children are all `EMPTY` is `EMPTY`.

use std::collections::HashMap;

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::{id32, id8};

/// The empty set.
pub(super) const EMPTY: u32 = 0;
/// The set of the one empty row: the terminal below level 0.
pub(super) const ONE: u32 = 1;

/// The most nodes a diagram makes before it stops making them (`Mdd::full`). It bounds the
/// engine's memory, at about 100 bytes a node; it does not tell the cones that gain from those
/// that lose, which the call budget does (`CALL_BUDGET`). The largest diagram the gate
/// prototype built on the samples made 218 k nodes (#256).
pub(super) const NODE_CAP: usize = 4_000_000;

pub(super) struct Mdd {
    /// Per level, how many values it has.
    dom: Vec<usize>,
    /// Per node, its level; the terminals' is `u32::MAX`.
    lvl: Vec<u32>,
    /// Per node, where its children start in `kids`.
    off: Vec<u32>,
    kids: Vec<u32>,
    unique: FastMap<Box<[u32]>, u32>,
    union_memo: FastMap<(u32, u32), u32>,
    scratch: Vec<u32>,
    /// The cap of nodes, `NODE_CAP` but in tests.
    cap: usize,
    /// A node past `cap` was asked for: `mk` gave `EMPTY` in its place, so every result since
    /// is wrong and the caller gives up.
    pub(super) full: bool,
}

impl Mdd {
    pub(super) fn new(dom: Vec<usize>) -> Mdd {
        Mdd::with_cap(dom, NODE_CAP)
    }

    pub(super) fn with_cap(dom: Vec<usize>, cap: usize) -> Mdd {
        Mdd {
            dom,
            lvl: vec![u32::MAX, u32::MAX],
            off: vec![0, 0],
            kids: Vec::new(),
            unique: HashMap::default(),
            union_memo: HashMap::default(),
            scratch: Vec::new(),
            cap,
            full: false,
        }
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

    /// How many nodes the diagram made, the terminals included.
    pub(super) fn made(&self) -> usize {
        self.lvl.len()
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
        self.scratch.clear();
        self.scratch.push(id32(level));
        self.scratch.extend_from_slice(ch);
        if let Some(n) = self.unique.get(&self.scratch[..]) {
            return *n;
        }
        if self.lvl.len() >= self.cap {
            self.full = true;
            return EMPTY;
        }
        let id = id32(self.lvl.len());
        self.lvl.push(id32(level));
        self.off.push(id32(self.kids.len()));
        self.kids.extend_from_slice(ch);
        self.unique
            .insert(self.scratch.clone().into_boxed_slice(), id);
        id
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
        self.union_memo.insert(key, r);
        r
    }

    /// The memo of `union`, emptied: a round of saturation starts without it.
    pub(super) fn forget(&mut self) {
        self.union_memo.clear();
    }

    /// How many rows the set `n` holds, `None` past `u128::MAX`.
    pub(super) fn count(&self, n: u32) -> Option<u128> {
        self.count_in(n, &mut HashMap::default())
    }

    fn count_in(&self, n: u32, memo: &mut FastMap<u32, Option<u128>>) -> Option<u128> {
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
    #[cfg(any(test, feature = "shadow"))]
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
    pub(super) fn rows(&self, n: u32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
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
