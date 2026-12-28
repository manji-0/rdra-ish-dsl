//! Answers kept by the cells they read, so that a question is asked once of the states that
//! agree there.

use crate::fasthash::FastMap;
use crate::lifecycle::expr::StateSlice;

/// The most answers kept: past them a new one is worked out each time.
const MOST: usize = 1 << 16;

/// The answers kept before the first look at whether keeping them pays.
const TRIAL: usize = 1 << 14;

/// The answers to one question that reads only `cells`. Where most states differ on them it
/// drops the answers and keeps no more, as they would take memory and save nothing.
pub(crate) struct Answers<V> {
    pub(crate) cells: Vec<usize>,
    key: Vec<u8>,
    known: FastMap<Vec<u8>, V>,
    asked: usize,
    pays: bool,
}

impl<V: Copy> Answers<V> {
    pub(crate) fn on(cells: Vec<usize>) -> Self {
        Answers {
            cells,
            key: Vec::new(),
            known: FastMap::default(),
            asked: 0,
            pays: true,
        }
    }

    /// The answer kept from an earlier state that agrees with `s` on the cells.
    pub(crate) fn get(&mut self, s: &StateSlice) -> Option<V> {
        if !self.pays {
            return None;
        }
        self.asked += 1;
        self.key.clear();
        self.key.extend(self.cells.iter().map(|&c| s.0[c]));
        self.known.get(&self.key).copied()
    }

    /// Keeps `answer` for the state `get` was last asked of, which had none.
    pub(crate) fn keep(&mut self, answer: V) {
        let kept = self.known.len();
        if !self.pays || kept >= MOST {
            return;
        }
        // Looked at again each time the answers double.
        if kept >= TRIAL && kept.is_power_of_two() && self.asked < 2 * kept {
            self.pays = false;
            self.known = FastMap::default();
            return;
        }
        self.known.insert(self.key.clone(), answer);
    }
}

/// The distinct values that states showed on some cells, for a caller whose answer reads no
/// other cell.
pub(crate) type Distinct = Answers<()>;

impl Distinct {
    /// Whether no earlier state is known to agree with `s` on the cells.
    pub(crate) fn is_new(&mut self, s: &StateSlice) -> bool {
        let new = self.get(s).is_none();
        if new {
            self.keep(());
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::expr::State;

    /// Asks of `n` states whose cells take `values` values in turn; the most answers held.
    fn most_held(n: u32, values: u32) -> usize {
        let mut seen = Distinct::on(vec![0, 1, 2]);
        let mut most = 0;
        for i in 0..n {
            let [a, b, c, _] = (i % values).to_le_bytes();
            let s = State(vec![a, b, c].into());
            assert!(seen.is_new(&s) || i >= values, "state {i} is the first");
            most = most.max(seen.known.len());
        }
        most
    }

    #[test]
    fn states_that_seldom_agree_leave_no_answers_behind() {
        assert_eq!(most_held(1 << 18, 1 << 18), TRIAL);
        assert_eq!(most_held(1 << 18, 5000), 5000);
    }
}
