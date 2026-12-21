//! The operations of one refinement round on the map diagrams: pointwise combination, union,
//! the preimage of a block map under a relation, the semi-naive step of `W`, and the cycle
//! check of the loop marks.

use std::hash::Hash;
use std::sync::Arc;

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;

use super::super::meter::{table_with, Meter, Part, Slot};
use super::store::*;

/// The signature refinement's state.
#[derive(Clone)]
pub(super) struct Refine {
    /// W's later steps read the inert successors alone.
    pub(super) inert_only: bool,
    pub(super) m: Maps,
    pub(super) sets: Sets,
    pub(super) tuples: Tuples,
    pub(super) tries: Vec<Trie>,
    pub(super) top: usize,
    /// The meter the refinement's memos are charged to (`Part::Refinement`); `None` for a
    /// reference's copy, which no meter counts.
    pub(super) meter: Option<Arc<Meter>>,
    /// What the tries hold, charged to `meter` (`Part::Refinement`).
    pub(super) _held: Option<Slot>,
}

impl Refine {
    /// A memo of the refinement's operations, charged to its meter as it grows.
    pub(super) fn memo<K>(&self) -> Charged<K> {
        Charged::new(self.meter.as_ref(), Part::Refinement)
    }

    /// Applies `f` to the leaves of `a` and `b` (maps at `lvl`), memoized in `memo`.
    pub(super) fn apply2(
        &mut self,
        a: u32,
        b: u32,
        lvl: usize,
        f: &mut dyn FnMut(&mut Sets, &mut Tuples, u32, u32) -> u32,
        memo: &mut impl Table<(u32, u32)>,
    ) -> u32 {
        if a == ZERO {
            // Leaf 0 of the partition: no state.
            return ZERO;
        }
        if self.m.over {
            return ZERO;
        }
        if let Some(r) = memo.find(&(a, b)) {
            return r;
        }
        let d = self.m.dom[lvl];
        let mut ch = Vec::with_capacity(d);
        for v in 0..d {
            let (x, y) = (self.m.kid(a, v), self.m.kid(b, v));
            let r = match lvl {
                0 => match x {
                    0 => 0,
                    _ => f(&mut self.sets, &mut self.tuples, x, y),
                },
                _ => self.apply2(x, y, lvl - 1, f, memo),
            };
            ch.push(r);
        }
        let r = self.m.mk(lvl, &ch);
        self.keep(memo, (a, b), r);
        r
    }

    /// The union of two set maps at `lvl`.
    pub(super) fn union(
        &mut self,
        a: u32,
        b: u32,
        lvl: usize,
        memo: &mut impl Table<(u32, u32)>,
    ) -> u32 {
        if a == b || b == ZERO {
            return a;
        }
        if a == ZERO {
            return b;
        }
        let key = (a.min(b), a.max(b));
        if self.m.over {
            return ZERO;
        }
        if let Some(r) = memo.find(&key) {
            return r;
        }
        let d = self.m.dom[lvl];
        let mut ch = Vec::with_capacity(d);
        for v in 0..d {
            let (x, y) = (self.m.kid(a, v), self.m.kid(b, v));
            ch.push(match lvl {
                0 => self.sets.union(x, y),
                _ => self.union(x, y, lvl - 1, memo),
            });
        }
        let r = self.m.mk(lvl, &ch);
        self.keep(memo, key, r);
        r
    }

    /// The map at `lvl` that gives each row the set of `lift`ed leaves `z` gives its
    /// successors by trie node `tn`.
    pub(super) fn pre(&mut self, t: usize, tn: u32, z: u32, lvl: usize, memo: &mut Memo) -> u32 {
        if z == ZERO || self.m.over {
            return ZERO;
        }
        if tn == END {
            if let Some(r) = memo.lift.find(&z) {
                return r;
            }
            let d = self.m.dom[lvl];
            let mut ch = Vec::with_capacity(d);
            for v in 0..d {
                let k = self.m.kid(z, v);
                ch.push(match lvl {
                    0 => match k {
                        0 => 0,
                        _ => self.sets.one(k),
                    },
                    _ => self.pre(t, END, k, lvl - 1, memo),
                });
            }
            let r = self.m.mk(lvl, &ch);
            self.keep(&mut memo.lift, z, r);
            return r;
        }
        if let Some(r) = memo.pre.find(&(id32(t), tn, z)) {
            return r;
        }
        let d = self.m.dom[lvl];
        let (tl, _) = &self.tries[t].nodes[tn as usize];
        let r = if *tl < lvl {
            let mut ch = Vec::with_capacity(d);
            for v in 0..d {
                let k = self.m.kid(z, v);
                ch.push(self.pre(t, tn, k, lvl - 1, memo));
            }
            self.m.mk(lvl, &ch)
        } else {
            debug_assert_eq!(*tl, lvl);
            let entries = self.tries[t].nodes[tn as usize].1.clone();
            let mut ch = vec![0u32; d];
            for (src, tgt, next) in entries {
                let vs = match src {
                    Some(v) => usize::from(v)..usize::from(v) + 1,
                    None => 0..d,
                };
                for v in vs {
                    let target = tgt.map_or(v, usize::from);
                    let k = self.m.kid(z, target);
                    let sub = match lvl {
                        0 => {
                            debug_assert_eq!(next, END);
                            match k {
                                0 => 0,
                                _ => self.sets.one(k),
                            }
                        }
                        _ => self.pre(t, next, k, lvl - 1, memo),
                    };
                    ch[v] = match lvl {
                        0 => self.sets.union(ch[v], sub),
                        _ => self.union(ch[v], sub, lvl - 1, &mut memo.union),
                    };
                }
            }
            self.m.mk(lvl, &ch)
        };
        self.keep(&mut memo.pre, (id32(t), tn, z), r);
        r
    }

    /// The leaf of W's step for a source in block `p` and a successor whose (block, W) is
    /// `pair`: the successor's W inside the block, its block outside it.
    pub(super) fn g(&mut self, p: u32, pair: u32) -> u32 {
        if p == 0 || pair == 0 {
            return 0;
        }
        let [q, wq, _] = self.tuples.of[pair as usize];
        match (q == p, self.inert_only) {
            (true, _) => wq,
            (false, false) => self.sets.one(q),
            (false, true) => 0,
        }
    }

    /// The map at `lvl` of the blocks each row with block map `ps` adds to its W by trie
    /// `t`'s node `tn`, its successors' (block, W) given by `z`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn wstep(
        &mut self,
        t: usize,
        tn: u32,
        ps: u32,
        z: u32,
        lvl: usize,
        memo: &mut impl Table<(u32, u32, u32, u32)>,
        umemo: &mut impl Table<(u32, u32)>,
    ) -> u32 {
        if ps == ZERO || z == ZERO || self.m.over {
            return ZERO;
        }
        if let Some(r) = memo.find(&(id32(t), tn, ps, z)) {
            return r;
        }
        let d = self.m.dom[lvl];
        let identity = tn == END || self.tries[t].nodes[tn as usize].0 < lvl;
        let r = if identity {
            let mut ch = Vec::with_capacity(d);
            for v in 0..d {
                let (a, b) = (self.m.kid(ps, v), self.m.kid(z, v));
                ch.push(match lvl {
                    0 => self.g(a, b),
                    _ => self.wstep(t, tn, a, b, lvl - 1, memo, umemo),
                });
            }
            self.m.mk(lvl, &ch)
        } else {
            let entries = self.tries[t].nodes[tn as usize].1.clone();
            let mut ch = vec![0u32; d];
            for (src, tgt, next) in entries {
                let vs = match src {
                    Some(v) => usize::from(v)..usize::from(v) + 1,
                    None => 0..d,
                };
                for v in vs {
                    let target = tgt.map_or(v, usize::from);
                    let (a, b) = (self.m.kid(ps, v), self.m.kid(z, target));
                    if a == 0 || b == 0 {
                        continue;
                    }
                    let sub = match lvl {
                        0 => self.g(a, b),
                        _ => self.wstep(t, next, a, b, lvl - 1, memo, umemo),
                    };
                    ch[v] = match lvl {
                        0 => self.sets.union(ch[v], sub),
                        _ => self.union(ch[v], sub, lvl - 1, umemo),
                    };
                }
            }
            self.m.mk(lvl, &ch)
        };
        self.keep(memo, (id32(t), tn, ps, z), r);
        r
    }

    /// The union over `which` tries of `pre` of `z`.
    pub(super) fn pre_all(&mut self, which: &[usize], z: u32) -> u32 {
        let mut memo = Memo {
            pre: self.memo(),
            lift: self.memo(),
            union: self.memo(),
        };
        let mut acc = ZERO;
        for &t in which {
            let root = self.tries[t].root;
            if root == END {
                continue;
            }
            let r = self.pre(t, root, z, self.top, &mut memo);
            acc = self.union(acc, r, self.top, &mut memo.union);
        }
        acc
    }
}

/// The memos of `Refine::pre`; by default charged to no meter.
#[derive(Default)]
pub(super) struct Memo {
    pub(super) pre: Charged<(u32, u32, u32)>,
    pub(super) lift: Charged<u32>,
    pub(super) union: Charged<(u32, u32)>,
}

/// A memo of the operations on maps: a plain table, or one charged to the meter (`Charged`).
pub(super) trait Table<K> {
    fn find(&self, key: &K) -> Option<u32>;
    /// Remembers `value` for `key`; false, remembering nothing, when the meter refused the
    /// table's growth.
    fn put(&mut self, key: K, value: u32) -> bool;
}

impl<K: Hash + Eq> Table<K> for FastMap<K, u32> {
    fn find(&self, key: &K) -> Option<u32> {
        self.get(key).copied()
    }

    fn put(&mut self, key: K, value: u32) -> bool {
        self.insert(key, value);
        true
    }
}

/// A memo charged to the meter as `part` before its table grows, so the pool bounds it as it
/// does the stores. With no meter, a plain table.
pub(super) struct Charged<K> {
    map: FastMap<K, u32>,
    slot: Option<Slot>,
}

impl<K> Charged<K> {
    pub(super) fn new(meter: Option<&Arc<Meter>>, part: Part) -> Charged<K> {
        Charged {
            map: FastMap::default(),
            slot: meter.map(|m| m.slot(part)),
        }
    }
}

impl<K> Default for Charged<K> {
    fn default() -> Charged<K> {
        Charged {
            map: FastMap::default(),
            slot: None,
        }
    }
}

impl<K: Hash + Eq> Table<K> for Charged<K> {
    fn find(&self, key: &K) -> Option<u32> {
        self.map.get(key).copied()
    }

    fn put(&mut self, key: K, value: u32) -> bool {
        let (len, cap) = (self.map.len(), self.map.capacity());
        if len == cap {
            let bytes = table_with::<(K, u32)>(len, cap, 1);
            if !self.slot.as_mut().is_none_or(|s| s.set(bytes)) {
                return false;
            }
        }
        self.map.insert(key, value);
        true
    }
}

/// One silent event's memo of `Refine::cyc`, kept across the loop marks' rounds: per trie
/// node, source map, and successor map with the bit `DIFFERS` set when the row already moved
/// above.
pub(super) type CycMemo = Charged<(u32, u32, u32)>;

impl Refine {
    /// Remembers `r` for `key` in `memo`. A refusal of the memo's growth stops the store, as a
    /// refusal of the store's own does (`Maps::over`): every map made from then on is wrong,
    /// and the operations return at once.
    fn keep<K>(&mut self, memo: &mut impl Table<K>, key: K, r: u32) {
        if !memo.put(key, r) {
            self.m.over = true;
        }
    }
}

/// Above every map node: a store numbers at most `MOST_IDS` (`id_room`).
const DIFFERS: u32 = 1 << 31;
const _: () = assert!(MOST_IDS < DIFFERS as usize);

impl Refine {
    /// The map at `lvl` that holds set `{1}` where a row of `ps` (its block, 0 outside) has a
    /// successor by trie `t`'s node `tn` that differs from it and is in the same block by `z`.
    /// The memo is the event's alone, so a node pair keeps its answer across the loop marks'
    /// rounds while they shrink the set elsewhere.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cyc(
        &mut self,
        t: usize,
        tn: u32,
        ps: u32,
        z: u32,
        lvl: usize,
        differs: bool,
        memo: &mut impl Table<(u32, u32, u32)>,
        umemo: &mut impl Table<(u32, u32)>,
    ) -> u32 {
        if ps == ZERO || z == ZERO {
            return ZERO;
        }
        let key = (tn, ps, if differs { z | DIFFERS } else { z });
        if self.m.over {
            return ZERO;
        }
        if let Some(r) = memo.find(&key) {
            return r;
        }
        let d = self.m.dom[lvl];
        let identity = tn == END || self.tries[t].nodes[tn as usize].0 < lvl;
        let leaf =
            |sets: &mut Sets, a: u32, b: u32, differs: bool| match a != 0 && a == b && differs {
                true => sets.one(1),
                false => 0,
            };
        let r = if identity {
            let mut ch = Vec::with_capacity(d);
            for v in 0..d {
                let (a, b) = (self.m.kid(ps, v), self.m.kid(z, v));
                ch.push(match lvl {
                    0 => leaf(&mut self.sets, a, b, differs),
                    _ => self.cyc(t, tn, a, b, lvl - 1, differs, memo, umemo),
                });
            }
            self.m.mk(lvl, &ch)
        } else {
            let entries = self.tries[t].nodes[tn as usize].1.clone();
            let mut ch = vec![0u32; d];
            for (src, tgt, next) in entries {
                let vs = match src {
                    Some(v) => usize::from(v)..usize::from(v) + 1,
                    None => 0..d,
                };
                for v in vs {
                    let target = tgt.map_or(v, usize::from);
                    let (a, b) = (self.m.kid(ps, v), self.m.kid(z, target));
                    if a == 0 || b == 0 {
                        continue;
                    }
                    let now = differs || target != v;
                    let sub = match lvl {
                        0 => leaf(&mut self.sets, a, b, now),
                        _ => self.cyc(t, next, a, b, lvl - 1, now, memo, umemo),
                    };
                    ch[v] = match lvl {
                        0 => self.sets.union(ch[v], sub),
                        _ => self.union(ch[v], sub, lvl - 1, umemo),
                    };
                }
            }
            self.m.mk(lvl, &ch)
        };
        self.keep(memo, key, r);
        r
    }
}
