//! The reference twin of `SymPartition::moves`: each silent event's class moves read as they
//! were before `PairWalk`, by the preimage of the whole partition under the event's trie,
//! paired with the partition in a map of its own, on a copy of the store per thread. A test
//! build holds every call to it, and so does a `shadow` build.

use crate::fasthash::FastMap;

use super::*;

/// Holds `got`, what `SymPartition::moves` returned on `sp`, to `moves`, and panics naming the
/// call when the two differ.
pub(super) fn check_moves(sp: &SymPartition, got: &[EventMoves]) {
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
    let base = &sp.rf;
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
