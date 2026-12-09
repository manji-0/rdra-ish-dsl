//! The reference twin of `quotient_blocks` (#252, #275): the partition as it was computed
//! before the worklist, every block a splitter in each sweep, sweeps until one splits
//! nothing, and the rises' signatures as sets. A test build holds every quotient the tests
//! compute to it, and the random graphs of `the_worklist_partition_is_the_partition_of_
//! repeated_sweeps`. A `shadow` build holds the quotients of up to `SHADOW_CAP` states.
//! Every build certifies the worklist's partition (`certificate::stable`, whose twin is
//! `stable`) and falls back to the sweeps when the certificate fails, and certifies the sweeps'
//! partition with `stable`, with a marking of its own besides (`marking_splits_nothing`); a
//! fallback that fails too leaves the cone unreduced (claims A8, A9 of docs/theory/claims.md).

use crate::lifecycle::narrow::id32;
use std::collections::{BTreeSet, HashMap};

#[cfg(any(test, feature = "shadow"))]
use super::distinct;
use super::Adj;
#[cfg(any(test, feature = "shadow"))]
use crate::lifecycle::{cone::VarSet, explore::ComponentRun, expr::State, TransitionSystem};

/// The most states of a quotient a `shadow` build runs the sweeps on; larger ones pass
/// unchecked, and the certificate of #275's stage 2 is to check them. A test build checks
/// every quotient.
///
/// The cap sits just above the largest quotient `verify` computes on the samples at their
/// header flags (2,153,635 states), measured on main at 361ccec4 with the twins added, on an
/// 18-core machine, release build: the sweeps took 105 ms on 633,787 states, 369 ms on 2,153,635
/// and 1.2 s on 1,028,160 states with 388,928 blocks, against 135, 312 and 396 ms for the
/// worklist. Their time follows the number of sweeps, which the state count does not
/// bound, so nothing past the measured sizes is known to be cheap.
#[cfg(all(feature = "shadow", not(test)))]
pub(super) const SHADOW_CAP: usize = 2_500_000;

/// Whether `blocks` is a partition the reduction may use (claim A8): it refines `initial`, it is
/// divergence-blind stuttering stable under the silent edges (a sweep of
/// `stuttering_blocks` with every block a splitter splits nothing), and it is strongly
/// stable under the rises (the states of a block enter the same blocks by a rise). These are
/// what cone-soundness.md's bisimulation needs of the partition; coarseness is not. A sweep
/// that splits nothing returns at once, so a stable partition costs one sweep and one pass
/// over the rises.
pub(in crate::lifecycle::reduce) fn stable(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
) -> bool {
    if blocks.len() != n || initial.len() != n {
        return false;
    }
    // Numbered from 0 in order of first appearance, as the sweep's block table wants.
    let mut index: HashMap<u32, u32> = HashMap::new();
    let blocks: Vec<u32> = blocks
        .iter()
        .map(|b| {
            let len = id32(index.len());
            *index.entry(*b).or_insert(len)
        })
        .collect();
    let mut label: Vec<Option<u32>> = vec![None; index.len()];
    for (b, l) in blocks.iter().zip(initial) {
        if *label[*b as usize].get_or_insert(*l) != *l {
            return false;
        }
    }
    if !same_partition(&stuttering_blocks(n, silent, &blocks), &blocks) {
        return false;
    }
    let mut entered: Vec<(u32, u32)> = rises
        .iter()
        .map(|&(x, y)| (x, blocks[y as usize]))
        .collect();
    entered.sort_unstable();
    entered.dedup();
    let mut ends = vec![0usize; n + 1];
    for &(x, _) in &entered {
        ends[x as usize + 1] += 1;
    }
    for i in 0..n {
        ends[i + 1] += ends[i];
    }
    let of = |x: usize| entered[ends[x]..ends[x + 1]].iter().map(|e| e.1);
    let mut first: Vec<Option<usize>> = vec![None; index.len()];
    (0..n).all(|x| {
        let f = *first[blocks[x] as usize].get_or_insert(x);
        of(f).eq(of(x))
    })
}

/// Whether one sweep with every block of `blocks` as a splitter splits nothing, decided
/// without `stuttering_blocks` (`Sweep.lean`, `b2_of_marking`). For each splitter it marks the
/// states `Marked` holds by its two rules alone, so the set lies inside `Marked`: a state
/// outside the splitter with a silent edge into it, and a silent predecessor in its own block
/// of a marked state, self-loops left out. It then checks that the set is closed under the two
/// rules (`closedB`, on the edges either rule can apply to: those into the splitter and those
/// into a marked state) and holds every state of a block or none. `stable` reads the same fact
/// off `stuttering_blocks`; this is the second reading, for a partition whose first one is not
/// trusted.
pub(in crate::lifecycle::reduce) fn marking_splits_nothing(
    n: usize,
    silent: &[(u32, u32)],
    blocks: &[u32],
) -> bool {
    if blocks.len() != n
        || silent
            .iter()
            .any(|&(a, b)| a as usize >= n || b as usize >= n)
    {
        return false;
    }
    let nb = blocks.iter().max().map_or(0, |b| *b as usize + 1);
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); nb];
    for (i, b) in blocks.iter().enumerate() {
        members[*b as usize].push(id32(i));
    }
    let back: Vec<(u32, u32)> = (silent.iter())
        .filter(|(a, b)| a != b)
        .map(|&(a, b)| (b, a))
        .collect();
    let pred = Adj::new(n, &back);
    let blk = |x: u32| blocks[x as usize];
    let mut marked = vec![false; n];
    let mut count = vec![0usize; nb];
    let mut list: Vec<u32> = Vec::new();
    for sp in (0..nb).map(id32) {
        list.clear();
        for &t in &members[sp as usize] {
            for &p in pred.of(t) {
                if blk(p) != sp && !marked[p as usize] {
                    marked[p as usize] = true;
                    list.push(p);
                }
            }
        }
        let mut i = 0;
        while let Some(&x) = list.get(i) {
            i += 1;
            for &p in pred.of(x) {
                if blk(p) == blk(x) && !marked[p as usize] {
                    marked[p as usize] = true;
                    list.push(p);
                }
            }
        }
        let front = (members[sp as usize].iter()).all(|&t| {
            pred.of(t)
                .iter()
                .all(|&p| blk(p) == sp || marked[p as usize])
        });
        let back = (list.iter()).all(|&x| {
            pred.of(x)
                .iter()
                .all(|&p| blk(p) != blk(x) || marked[p as usize])
        });
        for &x in &list {
            count[blk(x) as usize] += 1;
        }
        let whole =
            (list.iter()).all(|&x| count[blk(x) as usize] == members[blk(x) as usize].len());
        for &x in &list {
            count[blk(x) as usize] = 0;
            marked[x as usize] = false;
        }
        if !(front && back && whole) {
            return false;
        }
    }
    true
}

/// Holds `blocks`, what `quotient_blocks` returned for these arguments, to the sweeps, and
/// panics naming the call when the two partitions differ beyond the numbering of blocks.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn check(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
) {
    #[cfg(all(feature = "shadow", not(test)))]
    if n > SHADOW_CAP {
        crate::shadow::skipped(crate::shadow::Twin::Partition, crate::shadow::Skip::OverCap);
        return;
    }
    let want = quotient_blocks(n, silent, rises, initial);
    assert!(
        marking_splits_nothing(n, silent, blocks),
        "shadow: quotient_blocks({n} states): a sweep of its {} blocks splits one, by a marking of its own",
        distinct(blocks)
    );
    assert!(
        same_partition(blocks, &want),
        "shadow: quotient_blocks({n} states, {} silent edges, {} rises): the worklist's {} blocks are not the reference's {}",
        silent.len(),
        rises.len(),
        distinct(blocks),
        distinct(&want)
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::Partition);
}

/// The partition of a run of the extended sub-lifecycle: the coarsest one that refines
/// `initial` (the states' `obs` and inputs), is divergence-blind stuttering stable under the
/// silent edges, and is strongly stable under the rise edges: two states of a block reach the
/// same blocks by a rise. The blocks refine the inputs, so the block a rise enters names the
/// inputs it set, and the second condition says that two equivalent states stay equivalent
/// under every rise. Returns each state's block.
pub(in crate::lifecycle::reduce) fn quotient_blocks(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
) -> Vec<u32> {
    let mut block = stuttering_blocks(n, silent, initial);
    if rises.is_empty() {
        return block;
    }
    loop {
        let mut signature: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); n];
        for &(x, y) in rises {
            signature[x as usize].insert(block[y as usize]);
        }
        let mut index: HashMap<(u32, &BTreeSet<u32>), u32> = HashMap::new();
        let refined: Vec<u32> = (0..n)
            .map(|i| {
                let len = id32(index.len());
                *index.entry((block[i], &signature[i])).or_insert(len)
            })
            .collect();
        let before = block.iter().collect::<BTreeSet<_>>().len();
        if index.len() == before {
            return block;
        }
        block = stuttering_blocks(n, silent, &refined);
    }
}

/// Divergence-blind stuttering equivalence of a graph whose moves are all silent, refining
/// `initial`, the block of each state: the coarsest partition in which, for any two blocks
/// B and B', either every state of B reaches B' through B or none does. Returns each state's
/// block.
pub(super) fn stuttering_blocks(n: usize, edges: &[(u32, u32)], initial: &[u32]) -> Vec<u32> {
    let mut block: Vec<u32> = initial.to_vec();
    let mut nblocks = block.iter().max().map_or(0, |b| *b as usize + 1);
    let inter: Vec<(u32, u32)> = edges.iter().copied().filter(|(a, b)| a != b).collect();
    let pred_pairs: Vec<(u32, u32)> = inter.iter().map(|&(a, b)| (b, a)).collect();
    let pred = Adj::new(n, &pred_pairs);
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); nblocks];
    for (i, &b) in block.iter().enumerate() {
        members[b as usize].push(id32(i));
    }
    let mut marked = vec![false; n];
    loop {
        let mut changed = false;
        let mut splitter = 0;
        while splitter < nblocks {
            let mut stack: Vec<u32> = Vec::new();
            let mut touched: Vec<u32> = Vec::new();
            for &t in &members[splitter] {
                for &p in pred.of(t) {
                    if block[p as usize] != id32(splitter) && !marked[p as usize] {
                        marked[p as usize] = true;
                        stack.push(p);
                        touched.push(p);
                    }
                }
            }
            while let Some(x) = stack.pop() {
                for &p in pred.of(x) {
                    if block[p as usize] == block[x as usize] && !marked[p as usize] {
                        marked[p as usize] = true;
                        stack.push(p);
                        touched.push(p);
                    }
                }
            }
            let mut by_block: HashMap<u32, Vec<u32>> = HashMap::new();
            for &x in &touched {
                by_block.entry(block[x as usize]).or_default().push(x);
            }
            let mut split: Vec<(u32, Vec<u32>)> = by_block.into_iter().collect();
            split.sort_unstable();
            for (b, xs) in split {
                if xs.len() < members[b as usize].len() {
                    let nb = id32(nblocks);
                    nblocks += 1;
                    for &x in &xs {
                        block[x as usize] = nb;
                    }
                    members.push(xs);
                    members[b as usize].retain(|m| block[*m as usize] == b);
                    changed = true;
                }
            }
            for &x in &touched {
                marked[x as usize] = false;
            }
            splitter += 1;
        }
        if !changed {
            return block;
        }
    }
}

/// The twin of `initial_labels` (#296): each state's bytes of `key_vars` projected into a
/// state of their own and numbered in a map of those states, as `partition` computed them
/// before. Panics naming the call when `labels`, what `initial_labels` returned, differ.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn check_labels(
    system: &TransitionSystem,
    run: &ComponentRun,
    key_vars: &VarSet,
    labels: &[u32],
) {
    let mut index: HashMap<State, u32> = HashMap::new();
    let want: Vec<u32> = run
        .states
        .iter()
        .map(|st| {
            let key = system.project(&st, key_vars);
            let len = id32(index.len());
            *index.entry(key).or_insert(len)
        })
        .collect();
    assert!(
        labels == want,
        "shadow: initial_labels({} states, {} labels): the labels are not the projections' ({})",
        run.states.len(),
        labels.iter().max().map_or(0, |l| l + 1),
        index.len()
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::Labels);
}

/// The twin of telling a rise's source `x` to be its class's representative by its index
/// (`Classes::of_graph`): its bytes against the representative's, as `of_graph` compared
/// them before. Panics naming the call when the two answers differ.
#[cfg(feature = "shadow")]
pub(super) fn check_rep(run: &ComponentRun, rep: &[u8], x: usize, by_index: bool) {
    let by_bytes = *rep == run.states.at(x).0;
    assert!(
        by_bytes == by_index,
        "shadow: Classes::of_graph: state {x} is its class's representative by its bytes: {by_bytes}, by its index: {by_index}"
    );
    crate::shadow::compared(crate::shadow::Twin::RepIndex);
}

/// Holds `fast`, `certificate::stable`'s verdict on these arguments, to `stable`'s, and panics
/// naming the call when the two differ.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn check_stable(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
    fast: bool,
) {
    #[cfg(all(feature = "shadow", not(test)))]
    if n > SHADOW_CAP {
        crate::shadow::skipped(crate::shadow::Twin::Stable, crate::shadow::Skip::OverCap);
        return;
    }
    let want = stable(n, silent, rises, initial, blocks);
    assert!(
        fast == want,
        "shadow: certificate::stable({n} states, {} silent edges, {} rises, {} blocks): {fast}, reference::stable: {want}",
        silent.len(),
        rises.len(),
        blocks.iter().collect::<BTreeSet<_>>().len()
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::Stable);
}

/// The twin of `draft`'s count of the blocks: the blocks collected into a `BTreeSet`, as
/// `draft` counted them before. Panics naming the call when `got`, what `distinct` returned,
/// differs.
#[cfg(feature = "shadow")]
pub(super) fn check_distinct(blocks: &[u32], got: usize) {
    let want = blocks.iter().collect::<BTreeSet<_>>().len();
    assert!(
        got == want,
        "shadow: draft: {got} distinct blocks of {} states, by a BTreeSet {want}",
        blocks.len()
    );
    crate::shadow::compared(crate::shadow::Twin::DraftMoves);
}

/// The twin of `draft`'s class moves: each `(class, action, params, class)` of the run's
/// silent edges between two classes kept once by a `BTreeSet`, in the order the edges first
/// show it, as `draft` kept them before. Panics naming the call when `moves` differ.
#[cfg(feature = "shadow")]
pub(super) fn check_moves(
    ext: &super::Extended,
    run: &ComponentRun,
    class: &[u32],
    moves: &[Vec<super::ClassMove>],
) {
    let mut want: Vec<Vec<super::ClassMove>> = vec![Vec::new(); moves.len()];
    let mut seen: BTreeSet<(u32, super::ActId, &[u8], u32)> = BTreeSet::new();
    for e in run.edges() {
        let (x, y) = (class[e.from as usize], class[e.to as usize]);
        let (act, params) = run.step(e);
        if ext.rise[act.index()] || x == y {
            continue;
        }
        if seen.insert((x, act, params, y)) {
            want[x as usize].push((act, params.into(), y));
        }
    }
    assert!(
        moves == want.as_slice(),
        "shadow: draft: the class moves of {} classes ({} in all) are not the BTreeSet's ({})",
        moves.len(),
        moves.iter().map(Vec::len).sum::<usize>(),
        want.iter().map(Vec::len).sum::<usize>()
    );
    crate::shadow::compared(crate::shadow::Twin::DraftMoves);
}

/// Two partitions are the same up to the numbering of their blocks.
pub(super) fn same_partition(a: &[u32], b: &[u32]) -> bool {
    let mut ab: HashMap<u32, u32> = HashMap::new();
    let mut ba: HashMap<u32, u32> = HashMap::new();
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| *ab.entry(*x).or_insert(*y) == *y && *ba.entry(*y).or_insert(*x) == *x)
}
