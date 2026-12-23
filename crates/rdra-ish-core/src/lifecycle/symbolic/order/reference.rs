//! `sift` by swapping each cell through the whole order, the function `sifted` replaces: the
//! sum of the spans is kept from one swap to the next, at the cost of the ends of every support
//! that holds one of the two cells.

/// The most swaps the reference makes a pass, each reading whole supports: past it, as on 255
/// rows of 34 columns, a pass takes minutes.
const SWAP_CAP: usize = 1 << 20;

/// Holds `got` to the order the reference sifts `from` into.
pub(super) fn check(from: Vec<usize>, supports: &[Vec<usize>], got: &[usize]) {
    if from.len() * from.len() > SWAP_CAP {
        #[cfg(feature = "shadow")]
        crate::shadow::skipped(
            crate::shadow::Twin::SymbolicSift,
            crate::shadow::Skip::OverCap,
        );
        return;
    }
    assert!(
        got == sift(from, supports),
        "shadow: symbolic::order::sift: the order is not the reference's"
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicSift);
}

fn sift(mut order: Vec<usize>, supports: &[Vec<usize>]) -> Vec<usize> {
    let width = order.len();
    // Per cell, the supports that hold it.
    let mut of = vec![Vec::new(); width];
    for (i, s) in supports.iter().enumerate() {
        for &c in s {
            of[c].push(i);
        }
    }
    let mut at = vec![0; width];
    for (i, &c) in order.iter().enumerate() {
        at[c] = i;
    }
    let ends = |at: &[usize], s: &[usize]| -> usize {
        let lo = s.iter().map(|&c| at[c]).min();
        let hi = s.iter().map(|&c| at[c]).max();
        hi.zip(lo).map_or(0, |(hi, lo)| hi - lo)
    };
    // The spans of the supports that hold just one of two neighbours: all their swap changes.
    let near = |at: &[usize], a: usize, b: usize| -> usize {
        let only = |x: usize, y: usize| {
            (of[x].iter())
                .map(|&i| &supports[i])
                .filter(move |s| !s.contains(&y))
        };
        only(a, b).chain(only(b, a)).map(|s| ends(at, s)).sum()
    };
    let mut moved = true;
    while moved {
        moved = false;
        for c in 0..width {
            let from = at[c];
            // The cell goes down to the bottom, up to the top, and back to the best place; the
            // sum is kept as the change since it started.
            let swap = |order: &mut [usize], at: &mut [usize], i: usize| -> isize {
                let (a, b) = (order[i], order[i + 1]);
                let before = near(at, a, b);
                order.swap(i, i + 1);
                (at[a], at[b]) = (i + 1, i);
                near(at, a, b).cast_signed() - before.cast_signed()
            };
            let (mut sum, mut best) = (0isize, (0isize, from));
            for i in from..width - 1 {
                sum += swap(&mut order, &mut at, i);
                if sum < best.0 {
                    best = (sum, i + 1);
                }
            }
            for i in (0..width - 1).rev() {
                sum += swap(&mut order, &mut at, i);
                if sum < best.0 || (sum == best.0 && best.1 != from && i < best.1) {
                    best = (sum, i);
                }
            }
            for i in 0..best.1 {
                swap(&mut order, &mut at, i);
            }
            moved |= best.1 != from;
        }
    }
    order
}
