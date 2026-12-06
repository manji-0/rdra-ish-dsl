//! The stores the refinement works in: interned sets and tuples, the relations as tries, and
//! the map diagrams (`Maps`) with their node cap.

use std::collections::HashMap;

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;

/// A trie entry `(source, target, next)`.
pub(super) type Entry = (Option<u8>, Option<u8>, u32);
/// A cell of a relation's row: `(source, target)`, `None` for any value or the same.
pub(super) type Cell = (Option<u8>, Option<u8>);

pub(super) const ZERO: u32 = 0;

/// The most nodes the map store holds before the refinement gives up. One store at 34 M nodes
/// held 7.8 GB on food-permit-ops at three instances.
pub(super) const NODE_CAP: usize = 40_000_000;

/// The end of a relation's trie: every level below is left as it is.
pub(super) const END: u32 = u32::MAX;

/// Interned sorted sets of `u32`, set 0 the empty one.
#[derive(Clone, Default)]
pub(super) struct Sets {
    pub(super) of: Vec<Box<[u32]>>,
    pub(super) id: FastMap<Box<[u32]>, u32>,
    pub(super) union: FastMap<(u32, u32), u32>,
}

impl Sets {
    pub(super) fn new() -> Sets {
        let mut s = Sets::default();
        s.intern(Vec::new());
        s
    }
    pub(super) fn intern(&mut self, v: Vec<u32>) -> u32 {
        if let Some(i) = self.id.get(&v[..]) {
            return *i;
        }
        let i = id32(self.of.len());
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
        self.union.insert(key, r);
        r
    }
}

/// Interned tuples of leaves, tuple 0 reserved.
#[derive(Clone, Default)]
pub(super) struct Tuples {
    pub(super) of: Vec<[u32; 3]>,
    pub(super) id: FastMap<[u32; 3], u32>,
}

impl Tuples {
    pub(super) fn new() -> Tuples {
        let mut t = Tuples::default();
        t.of.push([0; 3]);
        t
    }
    pub(super) fn intern(&mut self, x: [u32; 3]) -> u32 {
        if let Some(i) = self.id.get(&x) {
            return *i;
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
    /// The union of `rows`, each over `levels` (descending), each cell `(source, target)`.
    pub(super) fn of(levels: &[usize], rows: &[Vec<Cell>]) -> Trie {
        let mut t = Trie {
            nodes: Vec::new(),
            root: END,
        };
        if levels.is_empty() || rows.is_empty() {
            return t;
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
                                t.nodes.push((levels[k + 1], Vec::new()));
                                id32(t.nodes.len() - 1)
                            }
                        };
                        t.nodes[at as usize].1.push((s, g, next));
                        next
                    }
                };
                at = next;
            }
        }
        t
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
    /// A node past `NODE_CAP` was asked for: every map made since is wrong.
    pub(super) over: bool,
}

impl Maps {
    pub(super) fn new(dom: Vec<usize>) -> Maps {
        Maps {
            dom,
            lvl: vec![u32::MAX],
            off: vec![0],
            kids: Vec::new(),
            unique: HashMap::default(),
            scratch: Vec::new(),
            over: false,
        }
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
        if self.lvl.len() >= NODE_CAP {
            self.over = true;
            return ZERO;
        }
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

/// The signature refinement's state.

/// The map `n` of `from` at `lvl`, made again in `to`.
pub(super) fn copy(
    from: &Maps,
    n: u32,
    lvl: usize,
    to: &mut Maps,
    memo: &mut FastMap<u32, u32>,
) -> u32 {
    if n == ZERO {
        return ZERO;
    }
    if let Some(r) = memo.get(&n) {
        return *r;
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
    memo.insert(n, r);
    r
}
