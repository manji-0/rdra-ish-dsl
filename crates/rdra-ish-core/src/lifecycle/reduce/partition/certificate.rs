//! The certificate of the worklist's partition (claim A8): the verdict of
//! `reference::stable`, its twin, read without a sweep's splits. The blocks are numbered into a
//! table, each splitter's marking is counted per block in one pass and the check stops at the
//! first block it touches in part, and each state's rises are read by source.

use super::Adj;
use crate::fasthash::FastMap;
use crate::lifecycle::narrow::id32;

/// Whether `blocks` is a partition the reduction may use (claim A8): (B1) it refines
/// `initial`; (B2) it is divergence-blind stuttering stable under the silent edges: for every
/// splitter, the states outside it that reach it through their own block, by silent edges
/// between different states, are all or none of each block; and (B3) it is strongly stable
/// under the rises: every state of a block enters by a rise the same set of blocks as the
/// block's first state. These are what cone-soundness.md's bisimulation needs of the
/// partition; coarseness is not. A test or `shadow` build holds each verdict to
/// `reference::stable`'s, which reads (B2) off a sweep of `stuttering_blocks`.
pub(in crate::lifecycle::reduce) fn stable(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
) -> bool {
    let stable = certify(n, silent, rises, initial, blocks);
    #[cfg(any(test, feature = "shadow"))]
    super::reference::check_stable(n, silent, rises, initial, blocks, stable);
    stable
}

fn certify(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
) -> bool {
    if blocks.len() != n || initial.len() != n {
        return false;
    }
    let (block, nb) = numbered(blocks);
    // (B1): the states of a block share their initial label.
    let mut label: Vec<Option<u32>> = vec![None; nb];
    for (b, l) in block.iter().zip(initial) {
        if *label[*b as usize].get_or_insert(*l) != *l {
            return false;
        }
    }
    drop(label);
    // Each block's states, by block.
    let members = Adj::by_source(nb, n, || {
        (block.iter().enumerate()).map(|(x, b)| (*b, id32(x)))
    });
    marks_whole_blocks(n, silent, &block, &members) && rises_alike(n, rises, &block, &members)
}

/// Each state's block numbered from 0 in order of first appearance, and how many blocks there
/// are.
fn numbered(blocks: &[u32]) -> (Vec<u32>, usize) {
    let max = blocks.iter().max().map_or(0, |b| *b as usize);
    let mut next = 0u32;
    let mut fresh = || {
        next += 1;
        next - 1
    };
    let block: Vec<u32> = match max <= 2 * blocks.len() {
        true => {
            let mut to = vec![u32::MAX; max + 1];
            (blocks.iter())
                .map(|b| {
                    let t = &mut to[*b as usize];
                    if *t == u32::MAX {
                        *t = fresh();
                    }
                    *t
                })
                .collect()
        }
        false => {
            let mut to: FastMap<u32, u32> = FastMap::default();
            (blocks.iter())
                .map(|b| *to.entry(*b).or_insert_with(&mut fresh))
                .collect()
        }
    };
    (block, next as usize)
}

/// (B2): for each block as a splitter, the states outside it with a silent edge into it and,
/// backwards, the states with a silent edge to a marked state of their own block, self-loops
/// left out, hold every state of a block they touch.
fn marks_whole_blocks(n: usize, silent: &[(u32, u32)], block: &[u32], members: &Adj) -> bool {
    let len = silent.iter().filter(|(a, b)| a != b).count();
    let pred = Adj::by_source(n, len, || {
        (silent.iter())
            .filter(|(a, b)| a != b)
            .map(|&(a, b)| (b, a))
    });
    let nb = members.start.rows();
    let mut marked = vec![false; n];
    let mut count = vec![0u32; nb];
    let mut list: Vec<u32> = Vec::new();
    for sp in (0..nb).map(id32) {
        list.clear();
        for &t in members.of(sp) {
            for &p in pred.of(t) {
                if block[p as usize] != sp && !marked[p as usize] {
                    marked[p as usize] = true;
                    list.push(p);
                }
            }
        }
        let mut i = 0;
        while let Some(&x) = list.get(i) {
            i += 1;
            let bx = block[x as usize];
            for &p in pred.of(x) {
                if block[p as usize] == bx && !marked[p as usize] {
                    marked[p as usize] = true;
                    list.push(p);
                }
            }
        }
        for &x in &list {
            count[block[x as usize] as usize] += 1;
        }
        let whole = (list.iter()).all(|&x| {
            let b = block[x as usize];
            count[b as usize] as usize == members.of(b).len()
        });
        for &x in &list {
            count[block[x as usize] as usize] = 0;
            marked[x as usize] = false;
        }
        if !whole {
            return false;
        }
    }
    true
}

/// (B3): every state enters by a rise the set of blocks its block's first state enters.
fn rises_alike(n: usize, rises: &[(u32, u32)], block: &[u32], members: &Adj) -> bool {
    if rises.is_empty() {
        return true;
    }
    let by_source = Adj::new(n, rises);
    // Each state's entered blocks, ascending and each once, end to end.
    let mut entered: Vec<u32> = Vec::with_capacity(rises.len());
    let mut ends: Vec<usize> = Vec::with_capacity(n + 1);
    ends.push(0);
    for x in 0..id32(n) {
        let start = entered.len();
        entered.extend(by_source.of(x).iter().map(|y| block[*y as usize]));
        entered[start..].sort_unstable();
        let mut kept = start;
        for k in start..entered.len() {
            if k == start || entered[k] != entered[kept - 1] {
                entered[kept] = entered[k];
                kept += 1;
            }
        }
        entered.truncate(kept);
        ends.push(kept);
    }
    let of = |x: u32| &entered[ends[x as usize]..ends[x as usize + 1]];
    (0..id32(members.start.rows())).all(|b| {
        let states = members.of(b);
        let first = of(states[0]);
        states[1..].iter().all(|x| of(*x) == first)
    })
}
