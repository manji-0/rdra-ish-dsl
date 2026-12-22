//! The set's nodes projected onto what the groups read, and whether every projection was asked
//! of the move generator, read in one walk for every group. The pass that learns as it
//! saturates (`live.rs`) and the certificate (`certify.rs`) read them.

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::{id32, id8};

use super::super::mdd::{Mdd, EMPTY, ONE};
use super::super::meter::{vec, Memo, Part, Slot};
use super::{rows_bytes, Bytes, FastSet};

/// Below the last read of a tail.
pub(super) const NONE: u32 = u32::MAX;

/// The set's nodes projected onto the groups' reads, in one diagram the groups share. A level of
/// that diagram is a tail of some group's reads: the levels it reads from one down. Groups that
/// read the same cells below a node share the node's projection.
pub(super) struct Projector {
    /// Per tail, the level of the set it reads first, and the tail below it, `NONE` below the
    /// last.
    pub(super) tails: Vec<(usize, u32)>,
    tail_of: FastMap<(usize, u32), u32>,
    pub(super) p: Mdd,
    /// Per node of the set's diagram and tail, its projection.
    pub(super) of: Memo<(u32, u32), u32>,
}

impl Projector {
    pub(super) fn new(m: &Mdd) -> Projector {
        Projector {
            tails: Vec::new(),
            tail_of: FastMap::default(),
            p: Mdd::new(Vec::new()).metered(m.meter(), Part::Projection),
            of: Memo::new(m.meter(), Part::Projection),
        }
    }

    /// The tail that reads `levels`, descending.
    fn tail(&mut self, m: &Mdd, levels: &[usize]) -> u32 {
        levels.iter().rev().fold(NONE, |below, &l| {
            if let Some(&t) = self.tail_of.get(&(l, below)) {
                return t;
            }
            let t = id32(self.p.add_level(m.dom(l)));
            self.tails.push((l, below));
            self.tail_of.insert((l, below), t);
            t
        })
    }

    /// The projections `rows` onto the levels of `tail`, sorted.
    fn of_rows(&mut self, rows: &[&[u8]], tail: u32) -> u32 {
        if tail == NONE {
            return ONE;
        }
        let mut kids = vec![EMPTY; self.p.dom(tail as usize)];
        for same in rows.chunk_by(|a, b| a[0] == b[0]) {
            let below: Vec<&[u8]> = same.iter().map(|r| &r[1..]).collect();
            kids[usize::from(same[0][0])] = self.of_rows(&below, self.tails[tail as usize].1);
        }
        self.p.mk(tail as usize, &kids)
    }

    /// The set `n` projected onto the levels of `tail`, none above `n`'s own. Wrong once
    /// `p` is `full`.
    fn project(&mut self, m: &Mdd, n: u32, tail: u32) -> u32 {
        if n == EMPTY || tail == NONE {
            return n.min(ONE);
        }
        if let Some(&r) = self.of.get(&(n, tail)) {
            return r;
        }
        let l = m.level(n);
        let (at, below) = self.tails[tail as usize];
        let r = if l == at {
            let kids: Vec<u32> = (0..m.dom(l))
                .map(|v| self.project(m, m.kid(n, v), below))
                .collect();
            self.p.mk(tail as usize, &kids)
        } else {
            (0..m.dom(l)).fold(EMPTY, |acc, v| {
                let k = self.project(m, m.kid(n, v), tail);
                self.p.union(acc, k)
            })
        };
        self.p.full |= !self.of.put((n, tail), r);
        r
    }
}

/// The projections a group asked so far, or those of the class key taken up.
pub(super) struct Asked {
    /// The highest level read, where a node's projections are asked, and the tail below it.
    pub(super) top: usize,
    pub(super) below: u32,
    /// Per value of the top cell, the projections asked, below it.
    pub(super) done: Vec<u32>,
}

impl Asked {
    /// Nothing asked yet of a group that reads `levels`, descending.
    pub(super) fn new(m: &Mdd, pj: &mut Projector, levels: &[usize]) -> Asked {
        Asked {
            top: levels[0],
            below: pj.tail(m, &levels[1..]),
            done: vec![EMPTY; m.dom(levels[0])],
        }
    }

    /// The projections of child `n` under value `v` of the top cell that were not asked, taken
    /// as asked; `None` when the pool refused them (`scratch`) or a diagram is `full`.
    pub(super) fn fresh(
        &mut self,
        m: &Mdd,
        pj: &mut Projector,
        (v, n): (usize, u32),
        scratch: &mut Slot,
    ) -> Option<Vec<Vec<u8>>> {
        let all = pj.project(m, n, self.below);
        let done = self.done[v];
        let new = pj.p.minus(all, done, &mut FastMap::default());
        self.done[v] = pj.p.union(done, all);
        if pj.p.full {
            return None;
        }
        if new == EMPTY {
            return Some(Vec::new());
        }
        let count = pj.p.count(new)?;
        if !scratch.set(rows_bytes(count, m.levels())) {
            return None;
        }
        let mut rows = pj.p.rows_of(new, count);
        for row in &mut rows {
            row.insert(0, id8(v));
        }
        Some(rows)
    }
}

/// Members of a `Covers` set: a tail and the projections asked onto it.
type Members = Box<[(u32, u32)]>;

/// Whether every group asked every projection of a node, read in one walk down the node beside
/// all that the groups asked.
///
/// A set of members `(tail, asked)` stands for the groups still to read a cell below. A node is
/// covered by a set when each member's `asked` holds the node's projection onto the member's
/// tail. What a group asked is named by its node in the projections' diagram, so a memo entry
/// stays right when the group asks more: that is another set.
pub(super) struct Covers {
    /// Per set, its members, sorted, and the highest level a member reads. Set 0 is empty.
    sets: Vec<(Members, usize)>,
    id: Memo<Members, u32>,
    /// Per set and value of its highest level, the set below; `None` when a member asked
    /// nothing under the value.
    down: Memo<(u32, u8), Option<u32>>,
    /// Per node and set, whether the set covers the node.
    pub(super) memo: Memo<(u32, u32), bool>,
    /// The bytes of the members, each boxed twice, in `sets` and in `id`.
    heap: u64,
    slot: Option<Slot>,
    /// The meter refused a growth: the caller gives up.
    pub(super) over: bool,
}

impl Covers {
    pub(super) fn new(m: &Mdd) -> Covers {
        let mut c = Covers {
            sets: Vec::new(),
            id: Memo::new(m.meter(), Part::Memos),
            down: Memo::new(m.meter(), Part::Memos),
            memo: Memo::new(m.meter(), Part::Memos),
            heap: 0,
            slot: m.meter().map(|m| m.slot(Part::Memos)),
            over: false,
        };
        c.intern(&[], Vec::new());
        c
    }

    /// The set of `members`, whose tails are `tails`.
    pub(super) fn intern(&mut self, tails: &[(usize, u32)], mut members: Vec<(u32, u32)>) -> u32 {
        members.sort_unstable();
        members.dedup();
        let members: Members = members.into();
        if let Some(&i) = self.id.get(&members) {
            return i;
        }
        let top = (members.iter())
            .map(|&(t, _)| tails[t as usize].0)
            .max()
            .unwrap_or(0);
        let i = id32(self.sets.len());
        self.heap += 2 * vec::<(u32, u32)>(members.len());
        self.sets.push((members.clone(), top));
        let bytes = self.heap + vec::<(Members, usize)>(self.sets.capacity());
        self.over |= !self.slot.as_mut().is_none_or(|s| s.set(bytes));
        self.over |= !self.id.put(members, i);
        i
    }

    /// The set below `set` at value `v` of its highest level.
    fn below(&mut self, pj: &Projector, set: u32, v: usize) -> Option<u32> {
        let key = (set, id8(v));
        if let Some(&d) = self.down.get(&key) {
            return d;
        }
        let (members, top) = &self.sets[set as usize];
        let mut out = Vec::with_capacity(members.len());
        let asked = members.iter().all(|&(t, asked)| {
            let (l, below) = pj.tails[t as usize];
            if l < *top {
                out.push((t, asked));
                return true;
            }
            let k = pj.p.kid(asked, v);
            if k != EMPTY && below != NONE {
                out.push((below, k));
            }
            k != EMPTY
        });
        let d = asked.then(|| self.intern(&pj.tails, out));
        self.over |= !self.down.put(key, d);
        d
    }

    /// Whether `set` covers `n`, a node at or above every level a member reads.
    pub(super) fn covered(&mut self, m: &Mdd, pj: &Projector, n: u32, set: u32) -> bool {
        if n == EMPTY || set == 0 || self.over {
            return true;
        }
        if let Some(&c) = self.memo.get(&(n, set)) {
            return c;
        }
        let l = m.level(n);
        let reads = self.sets[set as usize].1 == l;
        let c = (0..m.dom(l)).all(|v| {
            let k = m.kid(n, v);
            if k == EMPTY {
                return true;
            }
            let below = if reads {
                self.below(pj, set, v)
            } else {
                Some(set)
            };
            below.is_some_and(|d| self.covered(m, pj, k, d))
        });
        self.over |= !self.memo.put((n, set), c);
        c
    }
}

/// Whether every projection of the set `root` of `m` onto the levels each of `groups` reads,
/// descending, is among those it asked. Its structures are counted in `m`'s meter; once that is
/// `over` the answer may be wrong.
pub(in super::super) fn every_asked<'a>(
    m: &Mdd,
    root: u32,
    groups: impl Iterator<Item = (Vec<usize>, &'a FastSet<Bytes>)>,
) -> bool {
    let mut pj = Projector::new(m);
    let mut covers = Covers::new(m);
    // Per level, the groups that read it first: each holds the projections of the nodes there.
    let mut members = vec![Vec::new(); m.levels()];
    for (levels, asked) in groups {
        if asked.is_empty() && root != EMPTY {
            return false;
        }
        let Some(&top) = levels.first() else {
            continue;
        };
        let tail = pj.tail(m, &levels);
        let mut rows: Vec<&[u8]> = asked.iter().map(|k| &k[..]).collect();
        rows.sort_unstable();
        members[top].push((tail, pj.of_rows(&rows, tail)));
    }
    let sets: Vec<u32> = (members.into_iter())
        .map(|members| covers.intern(&pj.tails, members))
        .collect();
    let mut seen = FastSet::default();
    let mut left = vec![root];
    while let Some(n) = left.pop() {
        if n <= ONE || !seen.insert(n) {
            continue;
        }
        if pj.p.full || covers.over || !covers.covered(m, &pj, n, sets[m.level(n)]) {
            return false;
        }
        left.extend_from_slice(m.kids(n));
    }
    true
}
