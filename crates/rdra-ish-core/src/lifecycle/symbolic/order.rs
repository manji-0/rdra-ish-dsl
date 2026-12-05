//! The variable order of a cone's diagram, by FORCE (Aloul, Markov and Sakallah, GLSVLSI
//! 2003): each cell moves to the mean of the centres of gravity of the actions that read or
//! write it, and the cells are sorted by where they moved, a fixed number of times.
//!
//! The order is a function of the supports alone: a fixed count of iterations, `f64` sums
//! taken in one order, and a stable sort whose ties keep the earlier order. Under the layout
//! order insurance-claim-ops' largest cone took 2,490 ms instead of 24.8 ms (#256).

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

#[cfg(test)]
mod tests {
    use super::force;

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
}
