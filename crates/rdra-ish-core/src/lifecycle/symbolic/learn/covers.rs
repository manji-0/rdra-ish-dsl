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
pub(in super::super) struct Projector {
    /// Per tail, the level of the set it reads first, and the tail below it, `NONE` below the
    /// last, and every row of the tail.
    pub(super) tails: Vec<(usize, u32, u32)>,
    tail_of: FastMap<(usize, u32), u32>,
    pub(super) p: Mdd,
    /// Per node of the set's diagram, tail and rows done, the rest of its projection.
    pub(super) of: Memo<(u32, u32, u32), u32>,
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
    pub(super) fn tail(&mut self, m: &Mdd, levels: &[usize]) -> u32 {
        levels.iter().rev().fold(NONE, |below, &l| {
            if let Some(&t) = self.tail_of.get(&(l, below)) {
                return t;
            }
            let t = id32(self.p.add_level(m.dom(l)));
            let every = match below {
                NONE => ONE,
                t => self.tails[t as usize].2,
            };
            let every = self.p.mk(t as usize, &vec![every; m.dom(l)]);
            self.tails.push((l, below, every));
            self.tail_of.insert((l, below), t);
            t
        })
    }

    /// The projections `rows` onto the levels of `tail`, sorted.
    pub(super) fn of_rows(&mut self, rows: &[&[u8]], tail: u32) -> u32 {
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

    /// The set `n` projected onto the levels of `tail`, none above `n`'s own, but for the rows
    /// `done` of `tail`. A part of the diagram whose every projection `done` holds is not
    /// walked. Wrong once `p` is `full`.
    pub(super) fn missing(&mut self, m: &Mdd, n: u32, tail: u32, done: u32) -> u32 {
        if n == EMPTY {
            return EMPTY;
        }
        if tail == NONE {
            return if done == ONE { EMPTY } else { ONE };
        }
        let (at, below, every) = self.tails[tail as usize];
        if done == every {
            return EMPTY;
        }
        if let Some(&r) = self.of.get(&(n, tail, done)) {
            return r;
        }
        let l = m.level(n);
        let r = if l == at {
            let kids: Vec<u32> = (0..m.dom(l))
                .map(|v| {
                    let done = match done {
                        EMPTY => EMPTY,
                        d => self.p.kid(d, v),
                    };
                    self.missing(m, m.kid(n, v), below, done)
                })
                .collect();
            self.p.mk(tail as usize, &kids)
        } else {
            (0..m.dom(l)).fold(EMPTY, |acc, v| {
                let k = self.missing(m, m.kid(n, v), tail, done);
                self.p.union(acc, k)
            })
        };
        self.p.full |= !self.of.put((n, tail, done), r);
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
    /// A group that reads `levels`, descending, and asked the rows `asked` of the tail that
    /// reads them.
    pub(super) fn of(m: &Mdd, pj: &mut Projector, levels: &[usize], asked: u32) -> Asked {
        Asked::new(m, pj, levels).but(pj, asked)
    }

    /// The same group, having asked the rows `asked` instead.
    pub(super) fn but(&self, pj: &Projector, asked: u32) -> Asked {
        let done = match asked {
            EMPTY => vec![EMPTY; self.done.len()],
            n => pj.p.kids(n).to_vec(),
        };
        Asked { done, ..*self }
    }

    /// Takes `row`, over `whole`, the tail that reads every level of the group, as asked.
    pub(super) fn add(&mut self, pj: &mut Projector, whole: u32, row: &[u8]) {
        let one = pj.of_rows(&[row], whole);
        let v = usize::from(row[0]);
        self.done[v] = pj.p.union(self.done[v], pj.p.kid(one, v));
    }

    /// Whether the group asked `row`.
    pub(super) fn holds(&self, pj: &Projector, row: &[u8]) -> bool {
        let first = self.done[usize::from(row[0])];
        ONE == (row[1..].iter()).fold(first, |n, &v| match n {
            EMPTY => EMPTY,
            n => pj.p.kid(n, usize::from(v)),
        })
    }

    /// The rows asked, over `whole`, the tail that reads every level of the group.
    pub(super) fn rows(&self, pj: &mut Projector, whole: u32) -> u32 {
        pj.p.mk(whole as usize, &self.done)
    }

    /// Nothing asked yet of a group that reads `levels`, descending.
    pub(super) fn new(m: &Mdd, pj: &mut Projector, levels: &[usize]) -> Asked {
        Asked {
            top: levels[0],
            below: pj.tail(m, &levels[1..]),
            done: vec![EMPTY; m.dom(levels[0])],
        }
    }

    /// The projections of child `n` under value `v` of the top cell that were not asked, below
    /// it, taken as asked. Wrong once `pj.p` is `full`.
    pub(super) fn take(&mut self, m: &Mdd, pj: &mut Projector, (v, n): (usize, u32)) -> u32 {
        let done = self.done[v];
        let new = pj.missing(m, n, self.below, done);
        self.done[v] = pj.p.union(done, new);
        new
    }

    /// The projections `take` takes, each a row; `None` when the pool refused them (`scratch`)
    /// or a diagram is `full`.
    pub(super) fn fresh(
        &mut self,
        m: &Mdd,
        pj: &mut Projector,
        (v, n): (usize, u32),
        scratch: &mut Slot,
    ) -> Option<Vec<Vec<u8>>> {
        let new = self.take(m, pj, (v, n));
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
    pub(super) fn intern(
        &mut self,
        tails: &[(usize, u32, u32)],
        mut members: Vec<(u32, u32)>,
    ) -> u32 {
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
            let (l, below, _) = pj.tails[t as usize];
            if l < *top {
                out.push((t, asked));
                return true;
            }
            let k = pj.p.kid(asked, v);
            // What the member asked everything of covers any node.
            if k != EMPTY && below != NONE && k != pj.tails[below as usize].2 {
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

impl Covers {
    /// The way down from `n` to a row that `set` does not cover, its values by level in `row`:
    /// the node from which any way on will do. `None` when `set` covers `n`, or once `over`.
    pub(super) fn uncovered(
        &mut self,
        m: &Mdd,
        pj: &Projector,
        mut n: u32,
        mut set: u32,
        row: &mut [u8],
    ) -> Option<u32> {
        if self.covered(m, pj, n, set) {
            return None;
        }
        loop {
            let l = m.level(n);
            let reads = self.sets[set as usize].1 == l;
            let (v, below) = (0..m.dom(l))
                .filter(|&v| m.kid(n, v) != EMPTY)
                .find_map(|v| {
                    let below = if reads {
                        self.below(pj, set, v)
                    } else {
                        Some(set)
                    };
                    let covered = below.is_some_and(|d| self.covered(m, pj, m.kid(n, v), d));
                    (!covered).then_some((v, below))
                })?;
            row[l] = id8(v);
            n = m.kid(n, v);
            match below {
                Some(d) => set = d,
                None => return Some(n),
            }
        }
    }
}

/// The projections each group asked of the move generator, whose two calls passed the two-fill
/// check, or cannot fire from (`blocked.rs`).
pub(in super::super) enum Asks {
    /// Per group, its rows: the rounds'.
    Rows(Vec<FastSet<Bytes>>),
    /// Per group, the tail that reads its cells and its rows over it: the pass's (`live.rs`).
    /// A group that reads nothing has the tail `NONE`, and `ONE` once it asked.
    Sets(Box<Projector>, Vec<(u32, u32)>),
}

#[cfg(any(test, feature = "shadow"))]
impl Asks {
    /// Whether the `g`th group holds `row`.
    pub(in super::super) fn holds(&self, g: usize, row: &[u8]) -> bool {
        match self {
            Asks::Rows(rows) => rows[g].contains(row),
            Asks::Sets(pj, asked) => {
                let (_, n) = asked[g];
                ONE == (row.iter()).fold(n, |n, &v| match n {
                    EMPTY => EMPTY,
                    n => pj.p.kid(n, usize::from(v)),
                })
            }
        }
    }
}

/// Whether every projection of the set `root` of `m` onto the levels each of `groups` reads,
/// descending, is among those `asks` holds of it. Its structures are counted in `m`'s meter;
/// once that is `over` the answer may be wrong.
pub(in super::super) fn every_asked(
    m: &Mdd,
    root: u32,
    groups: impl Iterator<Item = Vec<usize>>,
    asks: &Asks,
) -> bool {
    let mut own = Projector::new(m);
    let (pj, asked): (&Projector, Vec<(u32, u32)>) = match asks {
        Asks::Sets(pj, asked) => (pj, asked.clone()),
        Asks::Rows(rows) => {
            let asked = (groups.zip(rows))
                .map(|(levels, asked)| {
                    let tail = own.tail(m, &levels);
                    let mut rows: Vec<&[u8]> = asked.iter().map(|k| &k[..]).collect();
                    rows.sort_unstable();
                    let none = rows.is_empty();
                    (
                        tail,
                        if none {
                            EMPTY
                        } else {
                            own.of_rows(&rows, tail)
                        },
                    )
                })
                .collect();
            (&own, asked)
        }
    };
    if root != EMPTY && asked.iter().any(|&(_, rows)| rows == EMPTY) {
        return false;
    }
    let mut covers = Covers::new(m);
    // Per level, the groups that read it first: each holds the projections of the nodes there.
    let mut members = vec![Vec::new(); m.levels()];
    for (tail, rows) in asked {
        if tail != NONE {
            members[pj.tails[tail as usize].0].push((tail, rows));
        }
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
        if pj.p.full || covers.over || !covers.covered(m, pj, n, sets[m.level(n)]) {
            return false;
        }
        left.extend_from_slice(m.kids(n));
    }
    true
}
