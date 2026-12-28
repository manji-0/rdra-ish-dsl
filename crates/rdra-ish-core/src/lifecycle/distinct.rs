//! States told apart by some of their cells, for a caller whose answer reads no other cell.

use crate::fasthash::FastSet;
use crate::lifecycle::expr::StateSlice;

/// The most distinct values kept: past them a new one is still answered as new, each time.
const MOST: usize = 1 << 18;

/// The distinct values that states showed on `cells`.
pub(crate) struct Distinct {
    cells: Vec<usize>,
    key: Vec<u8>,
    seen: FastSet<Vec<u8>>,
}

impl Distinct {
    pub(crate) fn on(cells: Vec<usize>) -> Self {
        Distinct {
            cells,
            key: Vec::new(),
            seen: FastSet::default(),
        }
    }

    /// Whether no earlier state is known to agree with `s` on the cells.
    pub(crate) fn is_new(&mut self, s: &StateSlice) -> bool {
        self.key.clear();
        self.key.extend(self.cells.iter().map(|&c| s.0[c]));
        if self.seen.contains(&self.key) {
            return false;
        }
        if self.seen.len() < MOST {
            self.seen.insert(self.key.clone());
        }
        true
    }
}
