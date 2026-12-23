//! The variable order of a cone's diagram, by FORCE (Aloul, Markov and Sakallah, GLSVLSI
//! 2003): each cell moves to the mean of the centres of gravity of the actions that read or
//! write it, and the cells are sorted by where they moved, a fixed number of times.
//!
//! The order is a function of the supports alone: a fixed count of iterations, `f64` sums
//! taken in one order, and a stable sort whose ties keep the earlier order. Under the layout
//! order insurance-claim-ops' largest cone took 2,490 ms instead of 24.8 ms (#256).
//!
//! FORCE finds a local minimum of the supports' spans, and which one depends on the supports
//! it moves the cells by. `least` runs it twice, on the actions' supports and on their
//! bindings' supports, and keeps the order whose actions' supports span the fewest levels.

#[cfg(any(test, feature = "shadow"))]
mod reference;

/// How many times the cells move.
const ROUNDS: usize = 50;

/// The `width` cells, top first, ordered by FORCE over `supports`: per action, the cells it
/// reads or writes.
pub(super) fn force(width: usize, supports: &[Vec<usize>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..width).collect();
    #[allow(clippy::cast_precision_loss)] // a cell's position, at most a state's width
    let mut pos: Vec<f64> = (0..width).map(|c| c as f64).collect();
    for _ in 0..ROUNDS {
        let (mut sum, mut n) = (vec![0.0f64; width], vec![0u32; width]);
        for support in supports.iter().filter(|s| !s.is_empty()) {
            #[allow(clippy::cast_precision_loss)] // a support's size, at most a state's width
            let centre = support.iter().map(|&c| pos[c]).sum::<f64>() / support.len() as f64;
            for &c in support {
                sum[c] += centre;
                n[c] += 1;
            }
        }
        let mut moved: Vec<(f64, usize)> = (order.iter())
            .map(|&c| match n[c] {
                0 => (pos[c], c),
                k => (sum[c] / f64::from(k), c),
            })
            .collect();
        moved.sort_by(|a, b| a.0.total_cmp(&b.0));
        order = moved.into_iter().map(|(_, c)| c).collect();
        for (i, &c) in order.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // a position, at most a state's width
            {
                pos[c] = i as f64;
            }
        }
    }
    order
}

/// `order`, top first, with one cell at a time moved to where the levels between each support's
/// top and bottom cell, summed over `supports`, are fewest, until no move lowers the sum
/// (Rudell's sifting, ICCAD 1993, on the spans in place of the nodes). A tie keeps a cell where
/// it is, or moves it to the topmost of the best places. No support names a cell twice.
///
/// A pass over the cells takes time in `width * (width + supports)`: the sum at every place of
/// a cell is read off the ends of each support, not by swapping the cell through the order.
pub(super) fn sift(order: Vec<usize>, supports: &[Vec<usize>]) -> Vec<usize> {
    #[cfg(any(test, feature = "shadow"))]
    let from = order.clone();
    let out = sifted(order, supports);
    #[cfg(any(test, feature = "shadow"))]
    reference::check(from, supports, &out);
    out
}

fn sifted(mut order: Vec<usize>, supports: &[Vec<usize>]) -> Vec<usize> {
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
    // The places of the top and the bottom cell of `s` but `out`.
    let ends = |at: &[usize], s: &[usize], out: Option<usize>| -> Option<(usize, usize)> {
        let places = || s.iter().filter(|&&c| Some(c) != out).map(|&c| at[c]);
        places().min().zip(places().max())
    };
    let mut spans: Vec<Option<(usize, usize)>> =
        supports.iter().map(|s| ends(&at, s, None)).collect();
    // Per place `p` of the cell being moved, what the sum changes by from `p - 1` to `p`: `jump`
    // there alone, `slope` from there on.
    let (mut jump, mut slope) = (vec![0isize; width + 2], vec![0isize; width + 2]);
    let mut moved = true;
    while moved {
        moved = false;
        for c in 0..width {
            let from = at[c];
            // The ends of the supports that hold `c` are those of their other cells.
            for &i in &of[c] {
                if spans[i].is_some_and(|(lo, hi)| lo == from || hi == from) {
                    spans[i] = ends(&at, &supports[i], Some(c));
                }
            }
            // The order without `c`: every cell below it a place higher.
            for (lo, hi) in spans.iter_mut().flatten() {
                *lo -= usize::from(*lo > from);
                *hi -= usize::from(*hi > from);
            }
            jump.fill(0);
            slope.fill(0);
            // `c` between the ends of a support makes its span one longer.
            for &(lo, hi) in spans.iter().flatten() {
                jump[lo + 1] += 1;
                jump[hi + 1] -= 1;
            }
            // A support that holds `c` has that place anyway, and grows as `c` leaves its ends.
            for &(lo, hi) in of[c].iter().filter_map(|&i| spans[i].as_ref()) {
                jump[lo + 1] -= 1;
                jump[hi + 1] += 1;
                slope[1] -= 1;
                slope[lo + 1] += 1;
                slope[hi + 2] += 1;
            }
            let (mut sum, mut step, mut kept) = (0, 0, 0);
            let mut best = (0, 0);
            for p in 1..width {
                step += slope[p];
                sum += jump[p] + step;
                if sum < best.0 {
                    best = (sum, p);
                }
                if p == from {
                    kept = sum;
                }
            }
            let to = if best.0 < kept { best.1 } else { from };
            // `c` is back in the order, at `to`.
            for (lo, hi) in spans.iter_mut().flatten() {
                *lo += usize::from(*lo >= to);
                *hi += usize::from(*hi >= to);
            }
            for &i in &of[c] {
                let (lo, hi) = spans[i].unwrap_or((to, to));
                spans[i] = Some((lo.min(to), hi.max(to)));
            }
            match to < from {
                true => order[to..=from].rotate_right(1),
                false => order[from..=to].rotate_left(1),
            }
            for p in from.min(to)..=from.max(to) {
                at[order[p]] = p;
            }
            moved |= to != from;
        }
    }
    order
}

/// Whether FORCE's order over `fine`, the supports of the actions' bindings, makes `whole`,
/// the actions' supports, span fewer levels (`span`) than its order over `whole` does.
pub(super) fn least(width: usize, whole: &[Vec<usize>], fine: &[Vec<usize>]) -> bool {
    span(&force(width, fine), whole) < span(&force(width, whole), whole)
}

/// Over `supports`, the levels between each support's top and bottom cell under `order`,
/// summed: the cost FORCE lowers.
fn span(order: &[usize], supports: &[Vec<usize>]) -> usize {
    let mut at = vec![0; order.len()];
    for (i, &c) in order.iter().enumerate() {
        at[c] = i;
    }
    (supports.iter())
        .filter_map(|s| {
            let lo = s.iter().map(|&c| at[c]).min()?;
            let hi = s.iter().map(|&c| at[c]).max()?;
            Some(hi - lo)
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{force, least, sift, span};

    /// Cells that act together end side by side, whatever the layout put between them; the
    /// order is the same on every call.
    #[test]
    fn cells_that_act_together_end_side_by_side() {
        let supports = vec![vec![0, 3], vec![1, 4], vec![0, 3], vec![2, 5]];
        let order = force(6, &supports);
        let at = |c: usize| order.iter().position(|&x| x == c).unwrap();
        assert_eq!(at(0).abs_diff(at(3)), 1, "{order:?}");
        assert_eq!(at(1).abs_diff(at(4)), 1, "{order:?}");
        assert_eq!(at(2).abs_diff(at(5)), 1, "{order:?}");
        assert_eq!(order, force(6, &supports));
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..6).collect::<Vec<_>>());
    }

    /// The order over the bindings' supports is kept only when it spans fewer levels of the
    /// actions' supports, and the order over the actions' supports on a tie.
    #[test]
    fn least_keeps_the_order_that_spans_fewer_levels() {
        let whole = vec![vec![0, 1, 2, 3], vec![0, 1, 2, 3]];
        assert!(!least(4, &whole, &whole), "a tie keeps the actions' order");
        // Over these supports every cell moves to 1.5 and FORCE keeps the layout, where each
        // support spans its whole width: 3 + 3 + 1 levels.
        let whole = vec![vec![0, 3], vec![0, 3], vec![1, 2]];
        assert_eq!(span(&force(4, &whole), &whole), 7);
        // Over one binding's support, 0 and 3 meet in the middle: 1 + 1 + 3 levels.
        let fine = vec![vec![0, 3]];
        assert_eq!(force(4, &fine), [1, 0, 3, 2]);
        assert!(least(4, &whole, &fine));
        // The other way round the bindings' order spans more, and the actions' is kept.
        assert!(!least(4, &fine, &whole));
    }

    /// Sifting only ever shortens the span, and finds the order that FORCE's fixed point misses:
    /// over these supports FORCE keeps a layout of span 7, and the best has 3.
    #[test]
    fn sifting_shortens_the_span() {
        let supports = vec![vec![0, 3], vec![0, 3], vec![1, 2]];
        let from = force(4, &supports);
        let to = sift(from.clone(), &supports);
        assert_eq!((span(&from, &supports), span(&to, &supports)), (7, 3));
        let mut sorted = to.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..4).collect::<Vec<_>>());
        assert_eq!(sift(to.clone(), &supports), to, "a best order stays");
    }

    /// On random supports, the empty one and those of one cell included, `sift` moves the cells
    /// as the reference does (`reference::check`, which every call in a test build runs).
    #[test]
    fn sifting_moves_the_cells_as_swaps_do() {
        let mut seed = 7u64;
        let mut below = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            usize::try_from(seed >> 33).unwrap() % n
        };
        for _ in 0..300 {
            let width = 1 + below(12);
            let supports: Vec<Vec<usize>> = (0..below(9))
                .map(|_| (0..width).filter(|_| below(3) == 0).collect())
                .collect();
            let from = force(width, &supports);
            let to = sift(from.clone(), &supports);
            assert!(span(&to, &supports) <= span(&from, &supports));
        }
    }
}
