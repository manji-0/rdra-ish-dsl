//! The node table and the memo of `union` as they were before the arena: each a hash map that
//! forgets nothing. Kept beside a diagram in a `shadow` build, they hold `mk` to one number a
//! node and `union` to one result a pair, whatever the open table finds and the cache lost.

use super::{Mdd, ONE};
use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;
use crate::shadow::{compared, Twin};

#[derive(Default)]
pub(super) struct Nodes {
    unique: FastMap<(u32, Box<[u32]>), u32>,
    unions: FastMap<(u32, u32), u32>,
}

impl Nodes {
    /// Holds `n`, what `mk` gave for the node at `level` with children `ch`, not all empty:
    /// `made` just now, or found.
    pub(super) fn check_mk(&mut self, level: usize, ch: &[u32], n: u32, made: bool) {
        let key = (id32(level), Box::from(ch));
        let want = self.unique.get(&key).copied();
        assert!(
            want == (!made).then_some(n),
            "shadow: symbolic::Mdd::mk: level {level} {ch:?} is node {n} (new: {made}), the \
             reference's {want:?}"
        );
        if made {
            self.unique.insert(key, n);
        }
        compared(Twin::SymbolicNodes);
    }

    /// Holds `r`, what `union` gave for `pair`, to what it gave before.
    pub(super) fn check_union(&mut self, pair: (u32, u32), r: u32) {
        let want = *self.unions.entry(pair).or_insert(r);
        assert!(
            want == r,
            "shadow: symbolic::Mdd::union: {pair:?} is {r}, the reference's {want}"
        );
    }

    /// Files the nodes `m` holds anew, once `collect` numbered them.
    pub(super) fn renumbered(m: &Mdd) -> Nodes {
        let file = |n: u32| ((id32(m.level(n)), Box::from(m.kids(n))), n);
        Nodes {
            unique: m.each_node().filter(|&n| n > ONE).map(file).collect(),
            unions: FastMap::default(),
        }
    }
}
