//! Relations over an MDD's levels and the fixpoint of a set under them by saturation (Ciardo,
//! Marmorstein and Siminiceanu, TACAS 2001).
//!
//! A relation is a diagram over its support, the levels it reads or writes, from the top down;
//! every other level it leaves as it is. A node at a support level holds entries `(x, y,
//! child)`: from value `x` (any value when `x` is `None`, for a level the relation writes but
//! does not read) to value `y`, then `child` on the next support level, or `IDENTITY` below
//! the last.

use std::collections::{BTreeMap, HashMap};

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::{id32, id8};

use super::mdd::{Mdd, EMPTY, ONE};
use super::meter::{table, table_with, vec, Meter, Part, Slot};

/// The relation node below a relation's last support level: every level below as it is.
pub(super) const IDENTITY: u32 = 0;

/// One step at a support level: from `x` (any value when `None`) to `y`, then `child`.
pub(super) type Entry = (Option<u8>, u8, u32);

/// The relation nodes of a round, shared between its relations.
pub(super) struct Rels {
    /// Per relation node, its support level, and its entries.
    pub(super) lvl: Vec<usize>,
    pub(super) ents: Vec<Vec<Entry>>,
    unique: FastMap<(usize, Vec<Entry>), u32>,
    /// The bytes of the entries, each held twice: in `ents` and in its key in `unique`.
    heap: u64,
    /// What the relations hold of the engine's meter (`metered`).
    slot: Option<Slot>,
}

impl Rels {
    pub(super) fn new() -> Rels {
        Rels {
            lvl: vec![usize::MAX],
            ents: vec![Vec::new()],
            unique: HashMap::default(),
            heap: 0,
            slot: None,
        }
    }

    /// Relations counted in `meter`.
    pub(super) fn metered(meter: Option<&std::sync::Arc<Meter>>) -> Rels {
        Rels {
            slot: meter.map(|m| m.slot(Part::Relations)),
            ..Rels::new()
        }
    }

    /// The bytes the relations hold.
    fn bytes(&self) -> u64 {
        vec::<usize>(self.lvl.capacity())
            + vec::<Vec<Entry>>(self.ents.capacity())
            + table::<((usize, Vec<Entry>), u32)>(self.unique.capacity())
            + self.heap
    }

    /// Sets the relations' slot to what they hold; false when the meter refused it.
    pub(super) fn report(&mut self) -> bool {
        let bytes = self.bytes();
        self.slot.as_mut().is_none_or(|s| s.set(bytes))
    }

    /// The relation of `tuples`, each one `(x, y)` per level of `levels` (from the top down),
    /// sorted and without repeats.
    pub(super) fn build(&mut self, tuples: &[Vec<(Option<u8>, u8)>], levels: &[usize]) -> u32 {
        self.build_at(tuples, levels, 0)
    }

    fn build_at(
        &mut self,
        tuples: &[Vec<(Option<u8>, u8)>],
        levels: &[usize],
        depth: usize,
    ) -> u32 {
        if depth == levels.len() {
            return IDENTITY;
        }
        let mut ents = Vec::new();
        let mut lo = 0;
        while lo < tuples.len() {
            let v = tuples[lo][depth];
            let hi = lo + tuples[lo..].iter().take_while(|t| t[depth] == v).count();
            let child = self.build_at(&tuples[lo..hi], levels, depth + 1);
            ents.push((v.0, v.1, child));
            lo = hi;
        }
        self.intern(levels[depth], ents)
    }

    /// The node at support level `level` with entries `ents`, sorted, made once.
    fn intern(&mut self, level: usize, ents: Vec<Entry>) -> u32 {
        let key = (level, ents);
        if let Some(r) = self.unique.get(&key) {
            return *r;
        }
        let id = id32(self.lvl.len());
        self.heap += vec::<Entry>(key.1.capacity()) + vec::<Entry>(key.1.len());
        self.lvl.push(key.0);
        self.ents.push(key.1.clone());
        self.unique.insert(key, id);
        if self.unique.len() == self.unique.capacity() {
            // The next node doubles the table: count it before it does. A refusal stops the
            // engine at its next check (`Meter::over`).
            self.report();
        }
        id
    }

    /// The top support level of relation node `r`, which is not `IDENTITY`.
    pub(super) fn level(&self, r: u32) -> usize {
        self.lvl[r as usize]
    }

    /// The union of relations `a` and `b` over one support: it steps as either does. `memo`
    /// holds the pairs already joined.
    pub(super) fn unite(&mut self, a: u32, b: u32, memo: &mut FastMap<(u32, u32), u32>) -> u32 {
        if a == b {
            return a;
        }
        debug_assert!(
            a != IDENTITY && b != IDENTITY,
            "one support ends at one level"
        );
        let key = (a.min(b), a.max(b));
        if let Some(&r) = memo.get(&key) {
            return r;
        }
        debug_assert_eq!(self.level(a), self.level(b), "one support, level by level");
        let mut of: BTreeMap<(Option<u8>, u8), u32> = (self.ents[a as usize].iter())
            .map(|&(x, y, below)| ((x, y), below))
            .collect();
        for k in 0..self.ents[b as usize].len() {
            let (x, y, below) = self.ents[b as usize][k];
            let kid = match of.get(&(x, y)) {
                Some(&old) => self.unite(old, below, memo),
                None => below,
            };
            of.insert((x, y), kid);
        }
        let ents = of.into_iter().map(|((x, y), kid)| (x, y, kid)).collect();
        let r = self.intern(self.level(a), ents);
        memo.insert(key, r);
        r
    }

    /// The relation that steps as `a` or as `b` does, whatever their supports: a level outside
    /// one's support it leaves as it is, which the merge spells out where the other steps.
    /// `dom` gives each level's values, and `memo` holds the pairs already merged. A merged
    /// node that leaves every level as it is is `IDENTITY`, so a merge skips the levels both
    /// relations skip.
    pub(super) fn merge(
        &mut self,
        a: u32,
        b: u32,
        dom: &[usize],
        memo: &mut FastMap<(u32, u32), u32>,
    ) -> u32 {
        if a == b {
            return a;
        }
        let key = (a.min(b), a.max(b));
        if let Some(&r) = memo.get(&key) {
            return r;
        }
        let tops = [a, b].map(|r| (r != IDENTITY).then(|| self.level(r)));
        let l = (tops[0].max(tops[1])).expect("two relations, one not the identity");
        let mut of: BTreeMap<(u8, u8), u32> = BTreeMap::new();
        for (r, top) in [a, b].into_iter().zip(tops) {
            let ents: Vec<Entry> = match top == Some(l) {
                true => self.ents[r as usize].clone(),
                false => (0..dom[l]).map(|v| (Some(id8(v)), id8(v), r)).collect(),
            };
            for (x, y, below) in ents {
                for x in sources(x, dom[l]).map(id8) {
                    let kid = match of.get(&(x, y)) {
                        Some(&old) => self.merge(old, below, dom, memo),
                        None => below,
                    };
                    of.insert((x, y), kid);
                }
            }
        }
        let same = of.len() == dom[l] && of.iter().all(|(&(x, y), &k)| x == y && k == IDENTITY);
        let r = match same {
            true => IDENTITY,
            false => {
                let ents = (of.into_iter())
                    .map(|((x, y), kid)| (Some(x), y, kid))
                    .collect();
                self.intern(l, ents)
            }
        };
        memo.insert(key, r);
        r
    }

    /// The join of relations `a` and `b` over the union of their supports: a move steps each
    /// level of `a`'s support as `a` does and each level of `b`'s as `b` does, the two agreeing
    /// on the levels both hold, and leaves every other level as it is. `None` for the empty
    /// relation. `memo` holds the pairs already joined.
    pub(super) fn conjoin(
        &mut self,
        a: u32,
        b: u32,
        memo: &mut FastMap<(u32, u32), Option<u32>>,
    ) -> Option<u32> {
        if a == IDENTITY {
            return Some(b);
        }
        if b == IDENTITY {
            return Some(a);
        }
        if let Some(&r) = memo.get(&(a, b)) {
            return r;
        }
        let (la, lb) = (self.level(a), self.level(b));
        let mut ents: Vec<Entry> = Vec::new();
        if la != lb {
            // A level outside one relation's support is the other's alone to read and write.
            let (top, low) = if la > lb { (a, b) } else { (b, a) };
            for (x, y, below) in self.ents[top as usize].clone() {
                let kid = if la > lb {
                    self.conjoin(below, low, memo)
                } else {
                    self.conjoin(low, below, memo)
                };
                if let Some(kid) = kid {
                    ents.push((x, y, kid));
                }
            }
        } else {
            let (ea, eb) = (self.ents[a as usize].clone(), self.ents[b as usize].clone());
            for &(xa, ya, ca) in &ea {
                for &(xb, yb, cb) in &eb {
                    if ya != yb {
                        continue;
                    }
                    let x = match (xa, xb) {
                        (None, x) | (x, None) => x,
                        (Some(p), Some(q)) if p == q => Some(p),
                        _ => continue,
                    };
                    if let Some(kid) = self.conjoin(ca, cb, memo) {
                        ents.push((x, ya, kid));
                    }
                }
            }
        }
        let r = if ents.is_empty() {
            None
        } else {
            ents.sort_unstable();
            Some(self.intern(la.max(lb), ents))
        };
        memo.insert((a, b), r);
        r
    }
}

/// The values an entry steps from at a level of `d` values.
pub(super) fn sources(x: Option<u8>, d: usize) -> std::ops::Range<usize> {
    match x {
        None => 0..d,
        Some(x) => usize::from(x)..usize::from(x) + 1,
    }
}

/// Saturation of sets under the relations of one round.
pub(super) struct Sat<'a> {
    rels: &'a Rels,
    /// Per level, the relations whose top support level it is, in the order given.
    by_top: Vec<Vec<u32>>,
    sat_memo: FastMap<u32, u32>,
    image_memo: FastMap<(u32, u32), u32>,
    /// What the memos hold of the engine's meter, as `Part::Memos`.
    slot: Option<Slot>,
}

impl<'a> Sat<'a> {
    pub(super) fn new(
        rels: &'a Rels,
        roots: &[u32],
        levels: usize,
        meter: Option<&std::sync::Arc<Meter>>,
    ) -> Sat<'a> {
        let mut by_top = vec![Vec::new(); levels];
        for &r in roots.iter().filter(|&&r| r != IDENTITY) {
            by_top[rels.level(r)].push(r);
        }
        Sat {
            rels,
            by_top,
            sat_memo: HashMap::default(),
            image_memo: HashMap::default(),
            slot: meter.map(|m| m.slot(Part::Memos)),
        }
    }

    /// Whether the memos may take `sat` and `image` more entries; when the meter refuses the
    /// growth, the diagram is made `full` and the caller stores nothing.
    fn fits(&mut self, m: &mut Mdd, sat: usize, image: usize) -> bool {
        let (s, i) = (&self.sat_memo, &self.image_memo);
        if s.len() + sat <= s.capacity() && i.len() + image <= i.capacity() {
            return !m.full;
        }
        let bytes = table_with::<(u32, u32)>(s.len(), s.capacity(), sat)
            + table_with::<((u32, u32), u32)>(i.len(), i.capacity(), image);
        let fits = self.slot.as_mut().is_none_or(|s| s.set(bytes));
        m.full |= !fits;
        fits
    }

    /// The least set that holds `p` and is closed under every relation of the round. Once the
    /// diagram is `full` every result is wrong and the caller gives up, so saturation stops
    /// there: the memos store nothing past that point (`fits`), and without them the rest of
    /// the walk would take time exponential in the levels.
    pub(super) fn saturate(&mut self, m: &mut Mdd, p: u32) -> u32 {
        if p <= ONE || m.full {
            return p;
        }
        if let Some(r) = self.sat_memo.get(&p) {
            return *r;
        }
        let l = m.level(p);
        let mut ch: Vec<u32> = m.kids(p).to_vec();
        for c in &mut ch {
            *c = self.saturate(m, *c);
        }
        // The relations whose top is this level, fired until none adds a row. A union of sets
        // closed under the relations below this level is closed under them too.
        let roots = self.by_top[l].clone();
        let rels = self.rels;
        let mut changed = !roots.is_empty();
        while changed && !m.full {
            changed = false;
            for &r in &roots {
                for &(x, y, below) in &rels.ents[r as usize] {
                    for from in sources(x, ch.len()) {
                        if ch[from] == EMPTY {
                            continue;
                        }
                        let image = self.image(m, ch[from], below);
                        let to = usize::from(y);
                        let u = m.union(ch[to], image);
                        if u != ch[to] {
                            ch[to] = u;
                            changed = true;
                        }
                    }
                }
            }
        }
        let r = m.mk(l, &ch);
        if self.fits(m, 2, 0) {
            self.sat_memo.insert(p, r);
            self.sat_memo.insert(r, r);
        }
        r
    }

    /// The image of `s`, a saturated set, under relation node `r`, saturated; `EMPTY` once the
    /// diagram is `full`, as `saturate` stops there.
    fn image(&mut self, m: &mut Mdd, s: u32, r: u32) -> u32 {
        if s == EMPTY || m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return s;
        }
        if let Some(x) = self.image_memo.get(&(s, r)) {
            return *x;
        }
        let l = m.level(s);
        let d = m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.level(r) {
            for (i, c) in ch.iter_mut().enumerate() {
                *c = self.image(m, m.kid(s, i), r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                for from in sources(x, d) {
                    let f = self.image(m, m.kid(s, from), below);
                    let to = usize::from(y);
                    ch[to] = m.union(ch[to], f);
                }
            }
        }
        let t = m.mk(l, &ch);
        let t = self.saturate(m, t);
        if self.fits(m, 0, 1) {
            self.image_memo.insert((s, r), t);
        }
        t
    }
}
