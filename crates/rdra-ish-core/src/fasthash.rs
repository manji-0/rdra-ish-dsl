//! A fast hasher for the explorer's maps, whose keys are the model's own states and patterns.
//! The default `SipHash` resists chosen keys, which these are not, and costs more per byte.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// A `HashMap` that hashes with [`FastHasher`]. Its iteration order is not the default map's,
/// so nothing that reaches the output may iterate one.
pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

/// A `HashSet` that hashes with [`FastHasher`]; like [`FastMap`], nothing that reaches the
/// output may iterate one.
pub(crate) type FastSet<T> = HashSet<T, BuildHasherDefault<FastHasher>>;

/// Multiply-rotate over 8-byte words (the FxHash scheme).
#[derive(Clone, Copy, Default)]
pub(crate) struct FastHasher(u64);

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

/// One step of the scheme: `h` with `word` mixed in, before `fx_finish`.
#[inline]
pub(crate) fn fx_step(h: u64, word: u64) -> u64 {
    (h.rotate_left(5) ^ word).wrapping_mul(SEED)
}

/// The multiply leaves the low bits weak, and the table indexes by them: the rotation
/// gives it the high 26 bits first. A table of more than 2^26 buckets indexes by the low
/// bits next, so the high half is folded into them. Unfolded, the lowest is the parity of
/// the words, which the rows of a store may all share: half the buckets then stayed empty,
/// and look-ups scanned the full half once it held 2^26 states. The fold leaves the high
/// 26 bits, and so the order of a smaller table, as they were.
#[inline]
pub(crate) fn fx_finish(h: u64) -> u64 {
    (h ^ (h >> 32)).rotate_left(26)
}

impl FastHasher {
    fn add(&mut self, word: u64) {
        self.0 = fx_step(self.0, word);
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.add(u64::from_le_bytes(*word));
        }
        if !rest.is_empty() {
            // The rest zero-padded to a little-endian word, built a byte at a time rather than
            // copied, a call to `memcpy` of a length known only at run time.
            self.add(rest.iter().rev().fold(0, |w, &b| w << 8 | u64::from(b)));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        fx_finish(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{FastHasher, FastMap};
    use std::hash::Hasher;

    /// Keys whose low bits are all alike still spread over every bit a table of up to 2^32
    /// buckets indexes by: each is set in about half of the keys.
    #[test]
    fn keys_alike_in_their_low_bits_spread_over_a_large_table() {
        const KEYS: u32 = 1 << 14;
        for words in [1, 2] {
            let mut set = [0u32; 32];
            for key in 0..KEYS {
                let mut hasher = FastHasher::default();
                for _ in 0..words {
                    hasher.write(&(u64::from(key) << 8).to_le_bytes());
                }
                let hash = hasher.finish();
                for (bit, n) in set.iter_mut().enumerate() {
                    *n += u32::from(hash >> bit & 1 == 1);
                }
            }
            for (bit, n) in set.into_iter().enumerate() {
                assert!(
                    (KEYS * 2 / 5..=KEYS * 3 / 5).contains(&n),
                    "{words} words: bit {bit} is set in {n} of {KEYS} keys"
                );
            }
        }
    }

    /// Keys that differ in one byte, at any position and of any length, stay distinct keys.
    #[test]
    fn keys_that_differ_in_one_byte_are_distinct() {
        let mut map: FastMap<Box<[u8]>, usize> = FastMap::default();
        let mut n = 0;
        for len in 0..20usize {
            for at in 0..len.max(1) {
                for value in 0..4u8 {
                    let mut key = vec![0u8; len];
                    if let Some(byte) = key.get_mut(at) {
                        *byte = value;
                    }
                    if map.insert(key.into(), n).is_none() {
                        n += 1;
                    }
                }
            }
        }
        // Per length: the all-zero key, and three more values at each position.
        let distinct: usize = (0..20usize).map(|len| 1 + 3 * len).sum();
        assert_eq!(map.len(), distinct);
        assert_eq!(map.get(&[0u8, 0, 3][..]), map.get(&[0u8, 0, 3][..]));
        assert!(map.contains_key(&[0u8; 19][..]));
        assert!(!map.contains_key(&[9u8; 19][..]));
    }
}
