//! The rises of a reduction's classes, laid out for the look-ups each reduced T step and each
//! class relation of the engine makes.

use std::collections::BTreeMap;

use crate::lifecycle::narrow::id32;

/// Per class and the input bytes a T step leaves, the class the representative is in under
/// those inputs: the entries by class, then by input bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rises {
    /// How many input bytes a key holds.
    width: usize,
    /// Per class, where its entries start; one more ends the last class's.
    start: Vec<u32>,
    /// The input bytes of the entries, end to end.
    inputs: Vec<u8>,
    to: Vec<u32>,
}

impl Rises {
    /// `rises` over `classes` classes.
    pub(super) fn of(rises: &BTreeMap<(u32, Box<[u8]>), u32>, classes: usize) -> Self {
        let width = rises.keys().next().map_or(0, |(_, k)| k.len());
        let mut start = vec![0u32; classes + 1];
        let mut inputs = Vec::with_capacity(rises.len() * width);
        let mut to = Vec::with_capacity(rises.len());
        for ((class, k), t) in rises {
            assert_eq!(k.len(), width, "every key holds all input bytes");
            start[*class as usize + 1] += 1;
            inputs.extend_from_slice(k);
            to.push(*t);
        }
        for c in 0..classes {
            start[c + 1] += start[c];
        }
        debug_assert_eq!(start[classes], id32(to.len()));
        Rises {
            width,
            start,
            inputs,
            to,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.to.len()
    }

    pub(super) fn width(&self) -> usize {
        self.width
    }

    fn key(&self, i: usize) -> &[u8] {
        &self.inputs[i * self.width..(i + 1) * self.width]
    }

    fn entries(&self, class: u32) -> std::ops::Range<usize> {
        let at = class as usize;
        self.start[at] as usize..self.start[at + 1] as usize
    }

    /// The class `class` rises to under `inputs`.
    pub(super) fn get(&self, class: u32, inputs: &[u8]) -> Option<u32> {
        let std::ops::Range {
            start: mut lo,
            end: mut hi,
        } = self.entries(class);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.key(mid).cmp(inputs) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Equal => return Some(self.to[mid]),
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }

    /// The entries of `class`, by input bytes.
    pub(super) fn from(&self, class: u32) -> impl Iterator<Item = (&[u8], u32)> {
        self.entries(class).map(|i| (self.key(i), self.to[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each entry is found under its class and input bytes, and no other pair is.
    #[test]
    fn the_table_answers_as_the_map_does() {
        let map: BTreeMap<(u32, Box<[u8]>), u32> = [
            ((0, [0, 1]), 3),
            ((0, [1, 0]), 2),
            ((0, [1, 1]), 1),
            ((2, [0, 0]), 0),
            ((3, [1, 1]), 3),
        ]
        .map(|((c, k), to)| ((c, Box::from(k)), to))
        .into();
        let table = Rises::of(&map, 5);
        assert_eq!((table.len(), table.width()), (5, 2));
        for c in 0..5u32 {
            for k in [[0, 0], [0, 1], [1, 0], [1, 1], [2, 0]] {
                let want = map.get(&(c, Box::from(k))).copied();
                assert_eq!(table.get(c, &k), want, "class {c} under {k:?}");
            }
            let of_class = (map.iter()).filter(|((m, _), _)| *m == c);
            assert!(table.from(c).eq(of_class.map(|((_, k), to)| (&**k, *to))));
        }
        let none = Rises::of(&BTreeMap::new(), 2);
        assert_eq!((none.len(), none.get(1, &[])), (0, None));
    }
}
