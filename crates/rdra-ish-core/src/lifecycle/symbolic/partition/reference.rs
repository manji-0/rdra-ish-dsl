//! The reference twins of `SymPartition::moves` and `SymPartition::cycle_blocks`. The first
//! reads each silent event's class moves as they were before `PairWalk`, by the preimage of
//! the whole partition under the event's trie, paired with the partition in a map of its own,
//! on a copy of the store per thread. The second marks the loops as they were before the
//! memos were kept across rounds. A test build holds every call to each, and so does a
//! `shadow` build.

use std::collections::BTreeSet;

use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;

use super::*;

/// Holds `got`, what `SymPartition::moves` returned on `sp`, to `moves`, and panics naming the
/// call when the two differ.
pub(super) fn check_moves(sp: &SymPartition, got: &[EventMoves]) {
    // A walk the pool refused stopped short (`SymPartition::stopped`).
    if sp.r.meter().over() {
        #[cfg(feature = "shadow")]
        crate::shadow::skipped(
            crate::shadow::Twin::SymbolicClassMoves,
            crate::shadow::Skip::Stopped,
        );
        return;
    }
    let want = moves(sp);
    assert!(
        got.len() == want.len(),
        "shadow: SymPartition::moves: {} events, the reference's {}",
        got.len(),
        want.len()
    );
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert!(
            g == w,
            "shadow: SymPartition::moves: event {i} of {} ({:?}, {} blocks): {} pairs, the reference's {}",
            want.len(),
            g.0,
            sp.blocks,
            g.2.len(),
            w.2.len()
        );
    }
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicClassMoves);
}

/// A copy of `sp`'s store for a reference to make its own nodes in, which the run's meter
/// does not count: a reference is a check beside the run, so its copy must neither take room
/// from the run's pool nor be refused by it (#775). It stops only at the most nodes its
/// numbers name (`store::id_room`); it runs on a partition the run finished within the pool.
fn store_copy(sp: &SymPartition) -> Refine {
    let rf = &sp.rf;
    Refine {
        inert_only: rf.inert_only,
        m: rf.m.unmetered(),
        sets: rf.sets.unmetered(),
        tuples: rf.tuples.unmetered(),
        tries: rf.tries.clone(),
        top: rf.top,
        meter: None,
        _held: None,
    }
}

/// Per silent event, in the order the engine learned them: its action, params and the
/// `(from, to)` blocks of its moves between different blocks, ascending.
fn moves(sp: &SymPartition) -> Vec<EventMoves> {
    // Each event's pairs read the partition alone; the events are split among helper
    // threads, each on its own copy of the store, since a preimage adds nodes to it.
    let helpers = crate::parallel::Helpers::up_to(MOVES_THREADS - 1);
    let threads = helpers.count() + 1;
    let events = sp.event_tries.clone();
    let chunks: Vec<Vec<(usize, EventTrie)>> = (0..threads)
        .map(|k| {
            (events.iter().cloned().enumerate())
                .filter(|(i, _)| i % threads == k)
                .collect()
        })
        .collect();
    let (root, top) = (sp.root, sp.top());
    let leaves = |rf: &Refine, n: u32| {
        let mut out = std::collections::BTreeSet::new();
        leaves_of(rf, n, top, &mut FastMap::default(), &mut out);
        out
    };
    let base = store_copy(sp);
    let per: Vec<Vec<(usize, EventMoves)>> =
        crate::parallel::in_parallel(chunks, threads, |chunk| {
            let mut rf = base.clone();
            let mut out = Vec::new();
            for (i, (_, act, params, t)) in chunk {
                let trie_root = rf.tries[t].root;
                let mut pairs = Vec::new();
                if trie_root != END {
                    let a = rf.pre(t, trie_root, root, top, &mut Memo::default());
                    let pa = rf.apply2(
                        root,
                        a,
                        top,
                        &mut |_, tu, p, a| tu.intern([p, a, 0]),
                        &mut FastMap::default(),
                    );
                    let mut set = std::collections::BTreeSet::new();
                    for l in leaves(&rf, pa) {
                        let [p, a, _] = rf.tuples.of[l as usize];
                        for &q in rf.sets.of[a as usize].iter() {
                            if q != p {
                                set.insert((p, q));
                            }
                        }
                    }
                    pairs = set.into_iter().collect();
                }
                out.push((i, (act, params, pairs)));
            }
            out
        });
    drop(helpers);
    let mut all: Vec<(usize, EventMoves)> = per.into_iter().flatten().collect();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, m)| m).collect()
}

/// Holds `got`, what `SymPartition::cycle_blocks` returned on `sp`, to `cycle_blocks`, and
/// panics naming the call when the two differ. The reference runs on a copy of the store, so
/// the nodes it makes do not stay; past the copy's stop its maps are cut short, and the call
/// passes unchecked (`Skip::Stopped`).
pub(super) fn check_cycle_blocks(sp: &SymPartition, got: &BTreeSet<u32>) {
    let mut rf = store_copy(sp);
    let want = cycle_blocks(sp, &mut rf);
    if rf.m.over {
        #[cfg(feature = "shadow")]
        crate::shadow::skipped(
            crate::shadow::Twin::SymbolicLoopMarks,
            crate::shadow::Skip::Stopped,
        );
        return;
    }
    assert!(
        *got == want,
        "shadow: SymPartition::cycle_blocks: {} looping blocks of {}, the reference's {}; first difference at block {:?}",
        got.len(),
        sp.blocks,
        want.len(),
        got.symmetric_difference(&want).next()
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicLoopMarks);
}

/// The blocks that hold a cycle of silent moves between different states of the block, by
/// the whole cycle check of every silent event per round, each on fresh memos, in `rf`, a
/// copy of `sp`'s store.
fn cycle_blocks(sp: &SymPartition, rf: &mut Refine) -> BTreeSet<u32> {
    let top = sp.top();
    let mut x = sp.root;
    loop {
        let mut y = ZERO;
        let mut umemo = FastMap::default();
        for t in sp.silent.clone() {
            let root = rf.tries[t].root;
            if root == END {
                continue;
            }
            let mut memo = FastMap::default();
            let c = rf.reference_cyc(t, root, x, x, top, false, &mut memo, &mut umemo);
            y = rf.union(y, c, top, &mut umemo);
        }
        let mut m = FastMap::default();
        let next = rf.apply2(
            x,
            y,
            top,
            &mut |_, _, x, y| if y != 0 { x } else { 0 },
            &mut m,
        );
        if next == x {
            break;
        }
        x = next;
    }
    let mut out = BTreeSet::new();
    leaves_of(rf, x, top, &mut FastMap::default(), &mut out);
    out
}

impl Refine {
    /// The map at `lvl` that holds set `{1}` where a row of `ps` (its block, 0 outside) has a
    /// successor by trie `t`'s node `tn` that differs from it and is in the same block by `z`,
    /// memoized at every level per call.
    #[allow(clippy::too_many_arguments)]
    fn reference_cyc(
        &mut self,
        t: usize,
        tn: u32,
        ps: u32,
        z: u32,
        lvl: usize,
        differs: bool,
        memo: &mut FastMap<(u32, u32, u32, u32, bool), u32>,
        umemo: &mut FastMap<(u32, u32), u32>,
    ) -> u32 {
        if ps == ZERO || z == ZERO {
            return ZERO;
        }
        if let Some(r) = memo.get(&(id32(t), tn, ps, z, differs)) {
            return *r;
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
                    _ => self.reference_cyc(t, tn, a, b, lvl - 1, differs, memo, umemo),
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
                        _ => self.reference_cyc(t, next, a, b, lvl - 1, now, memo, umemo),
                    };
                    ch[v] = match lvl {
                        0 => self.sets.union(ch[v], sub),
                        _ => self.union(ch[v], sub, lvl - 1, umemo),
                    };
                }
            }
            self.m.mk(lvl, &ch)
        };
        memo.insert((id32(t), tn, ps, z, differs), r);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::symbolic::learn::{reach, Budget};
    use crate::lifecycle::{Bounds, Scope, TransitionSystem};
    use crate::memory::{MemoryPool, MemorySize};
    use std::num::NonZeroU8;

    /// The references run on copies of the store that the run's meter does not count (#775):
    /// they charge nothing to its pool, so a tight `--memory` neither refuses their maps,
    /// which made the moves' reference read no pairs and the twin report a mismatch that was
    /// none, nor sets the meter's `over`, which made the run itself fall back.
    #[test]
    fn the_references_charge_nothing_to_the_runs_meter() {
        let rel = "samples/formal-verification/int_stock.rdra";
        let root = crate::lifecycle::tests::repo_root();
        let model = crate::load_project(&[root.join(rel)], None)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model;
        let bounds = Bounds::uniform(NonZeroU8::new(4).unwrap(), 5);
        let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
        let rises = vec![false; ts.action_ids().count()];
        let pool = MemoryPool::for_command(MemorySize::from_bytes(1 << 30).unwrap(), "--memory");
        let set = reach(&ts, Budget::work(super::super::super::WORK), Some(pool))
            .expect("within the budget");
        let key: Vec<usize> = (0..set.level_of.len()).collect();
        let Ok(sp) = refine(set, &key, &rises, usize::MAX) else {
            panic!("{rel}: the partition finishes");
        };
        let meter = sp.meter().clone();
        let (held, most) = (meter.held(), meter.most());
        let want = moves(&sp);
        assert!(
            want.iter().any(|(_, _, pairs)| !pairs.is_empty()),
            "{rel}: some event moves"
        );
        let mut rf = store_copy(&sp);
        cycle_blocks(&sp, &mut rf);
        assert_eq!(
            meter.held(),
            held,
            "{rel}: the copies hold nothing of the meter"
        );
        drop(rf);
        assert_eq!(
            meter.most(),
            most,
            "{rel}: the copies never charged the meter"
        );
        assert!(!meter.over(), "{rel}");
    }
}
