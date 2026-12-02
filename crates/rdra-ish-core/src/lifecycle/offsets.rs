//! Where each row of a list grouped by row starts: the prefix sums of a compressed adjacency
//! list over a run's edges, or over the pairs of a state and a binding they move between.
//! Each sum is a `u32` while the total fits one, and every one a `u64` past it (#699): a run
//! below 2^32 edges keeps the four bytes per row it always had, and one past it goes on
//! rather than stopping at a checked overflow. Under the `wide-edges` feature they are `u64`
//! from the first, so a small run reads the wide path.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Offsets {
    Four(Vec<u32>),
    Eight(Vec<u64>),
}

impl Offsets {
    /// The starts of `rows` rows from `counts`, the items of row `i` at `counts[i + 1]` and
    /// `counts[0] == 0`: `start[i]` is the sum of the rows before `i`, and `start[rows]` the
    /// total.
    pub(crate) fn from_counts(mut counts: Vec<u32>) -> Self {
        debug_assert_eq!(counts.first().copied(), Some(0), "counts[0] is 0");
        let total: u64 = counts.iter().map(|&c| u64::from(c)).sum();
        match u32::try_from(total) {
            Ok(_) if !cfg!(feature = "wide-edges") => {
                for i in 1..counts.len() {
                    counts[i] += counts[i - 1];
                }
                Offsets::Four(counts)
            }
            _ => {
                let mut sum = 0u64;
                let wide = (counts.iter())
                    .map(|&c| {
                        sum += u64::from(c);
                        sum
                    })
                    .collect();
                Offsets::Eight(wide)
            }
        }
    }

    /// The starts of a list built a row at a time, with room for `rows` rows: `[0]`, then
    /// `push` the length after each.
    pub(crate) fn with_rows(rows: usize) -> Self {
        match cfg!(feature = "wide-edges") {
            false => {
                let mut v = Vec::with_capacity(rows + 1);
                v.push(0);
                Offsets::Four(v)
            }
            true => {
                let mut v = Vec::with_capacity(rows + 1);
                v.push(0);
                Offsets::Eight(v)
            }
        }
    }

    pub(crate) fn push(&mut self, end: usize) {
        let end = end as u64;
        if let Offsets::Four(v) = self {
            match u32::try_from(end) {
                Ok(end) => return v.push(end),
                Err(_) => *self = Offsets::Eight(v.iter().map(|&x| u64::from(x)).collect()),
            }
        }
        if let Offsets::Eight(v) = self {
            v.push(end);
        }
    }

    /// The rows: one fewer than the starts.
    pub(crate) fn rows(&self) -> usize {
        match self {
            Offsets::Four(v) => v.len() - 1,
            Offsets::Eight(v) => v.len() - 1,
        }
    }

    /// The start of row `i`; `get(rows)` is the total.
    #[inline]
    pub(crate) fn get(&self, i: usize) -> usize {
        match self {
            Offsets::Four(v) => v[i] as usize,
            Offsets::Eight(v) => usize::try_from(v[i]).expect("a list in memory"),
        }
    }

    /// The items of row `i`.
    #[inline]
    pub(crate) fn row(&self, i: usize) -> Range<usize> {
        self.get(i)..self.get(i + 1)
    }

    /// Sets the start of row `i` to `at`, at most what it was: a row only shrinks in place.
    pub(crate) fn set(&mut self, i: usize, at: usize) {
        debug_assert!(at <= self.get(i), "a start only moves back");
        // `at` is at most a start already held, so it fits the width it is held in.
        #[allow(clippy::cast_possible_truncation)]
        match self {
            Offsets::Four(v) => v[i] = at as u32,
            Offsets::Eight(v) => v[i] = at as u64,
        }
    }

    /// The next free place in row `i` of a list being filled, which it then moves past: on a
    /// copy of the starts, it is where row `i`'s next item goes.
    #[inline]
    pub(crate) fn bump(&mut self, i: usize) -> usize {
        let at = self.get(i);
        match self {
            Offsets::Four(v) => v[i] += 1,
            Offsets::Eight(v) => v[i] += 1,
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::Offsets;

    /// Starts past `u32::MAX` read back as summed, and a list built a row at a time widens
    /// at the row that passes it, the starts before it unchanged (#699).
    #[test]
    fn starts_past_u32_widen() {
        let big = u32::MAX - 1;
        let o = Offsets::from_counts(vec![0, 3, big, 5, 0, 2]);
        let want = [0, 3, 3 + big as usize, 8 + big as usize, 8 + big as usize];
        for (i, &w) in want.iter().enumerate() {
            assert_eq!(o.get(i), w, "start {i}");
        }
        assert_eq!(o.row(2), want[2]..want[3]);
        assert!(matches!(o, Offsets::Eight(_)));

        let small = Offsets::from_counts(vec![0, 3, 0, 5]);
        assert_eq!((small.get(1), small.get(2), small.get(3)), (3, 3, 8));
        assert_eq!(
            matches!(small, Offsets::Eight(_)),
            cfg!(feature = "wide-edges")
        );

        let mut built = Offsets::with_rows(4);
        for end in [4, 9, u32::MAX as usize + 7, u32::MAX as usize + 9] {
            built.push(end);
        }
        assert_eq!(built.row(1), 4..9);
        assert_eq!(built.row(2), 9..u32::MAX as usize + 7);
        assert_eq!(built.get(4), u32::MAX as usize + 9);

        let mut fill = small.clone();
        assert_eq!((fill.bump(2), fill.bump(2), fill.get(2)), (3, 4, 5));
    }
}
