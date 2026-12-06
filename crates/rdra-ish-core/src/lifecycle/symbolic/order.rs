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
    use super::{force, least, span};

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
}
