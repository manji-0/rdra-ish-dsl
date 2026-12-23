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

use std::cell::Cell;

/// How many times the cells move.
const ROUNDS: usize = 50;

/// How many cells of supports `sift` reads before it stops moving cells.
const SIFT_WORK: usize = 500_000_000;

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
/// it is, or moves it to the topmost of the best places. Past [`SIFT_WORK`] cells read, the order
/// stays as the last moved cell left it: a cell's move costs its width times its supports, and
/// a state of 8,670 cells took hours.
pub(super) fn sift(order: Vec<usize>, supports: &[Vec<usize>]) -> Vec<usize> {
    sift_within(order, supports, SIFT_WORK)
}

/// [`sift`], stopped past `most` cells read.
fn sift_within(mut order: Vec<usize>, supports: &[Vec<usize>], most: usize) -> Vec<usize> {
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
    let read = Cell::new(0usize);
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
                .inspect(|s| read.set(read.get() + s.len()))
                .filter(move |s| !s.contains(&y))
        };
        only(a, b).chain(only(b, a)).map(|s| ends(at, s)).sum()
    };
    let mut moved = true;
    while moved {
        moved = false;
        for c in 0..width {
            if read.get() >= most {
                return order;
            }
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
    use super::{force, least, sift, sift_within, span};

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

    /// A pass over a wide state costs its width squared times its supports: the count stops it,
    /// and what it returns is still an order of every cell, spanning no more than before.
    #[test]
    fn sifting_a_wide_state_stops_at_its_work() {
        let supports: Vec<Vec<usize>> = (0..40).map(|i| vec![i, 79 - i]).collect();
        let from: Vec<usize> = (0..80).collect();
        let full = sift_within(from.clone(), &supports, usize::MAX);
        let cut = sift_within(from.clone(), &supports, 10_000);
        let mut sorted = cut.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, from);
        let spans = [&from, &cut, &full].map(|o| span(o, &supports));
        assert!(spans[0] > spans[1] && spans[1] > spans[2], "{spans:?}");
    }
}
