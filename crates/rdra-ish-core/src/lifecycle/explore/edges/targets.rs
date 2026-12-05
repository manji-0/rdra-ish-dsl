//! The targets of a run's edges, packed (#719). BFS numbers states in the order it finds them,
//! so a move mostly reaches a state found shortly before or after the one it leaves: the
//! target is stored as `to - from`, zigzagged so that a small step back is a small number too.
//! The edges are cut into blocks of `BLOCK`; a block stores each of its edges' numbers at the
//! width its largest needs, so edge `k` is read in place from its block's start and width,
//! and a self-loop in a block of self-loops takes no bit. The block being filled keeps its
//! numbers whole until it is full.
//!
//! On the largest runs of the samples a target takes 2.0 to 2.6 bytes in place of 4.

use super::Buf;

/// Edges in a block.
const BLOCK: usize = 64;

/// The most words a block's numbers touch, 64 numbers of up to 33 bits from any bit of a
/// word, and one past them, which a read of the last number's next word finds 0.
const BLOCK_WORDS: usize = 35;

/// Bits of a block's entry (`Targets::blocks`) that hold its width.
const WIDTH_BITS: u32 = 6;

#[derive(Clone, Debug)]
pub(super) struct Targets {
    /// The full blocks' numbers end to end, low bit first, in whole words.
    words: Buf<u64>,
    /// The bits past the last whole word, low bit first: `tail_bits` of them.
    tail: u64,
    tail_bits: u32,
    /// Per full block: the bit its first number starts at, shifted past its width (`Block`).
    blocks: Buf<u64>,
    /// The numbers of the block being filled: `open_len` of them.
    open: [u64; BLOCK],
    open_len: usize,
    /// What `bytes` says, with the lists of segments and without: it changes only when a
    /// block fills, and a run asks for it at every state it admits.
    bytes: [u64; 2],
}

impl Default for Targets {
    fn default() -> Self {
        Targets {
            words: Buf::default(),
            tail: 0,
            tail_bits: 0,
            blocks: Buf::default(),
            open: [0; BLOCK],
            open_len: 0,
            bytes: [0; 2],
        }
    }
}

/// Where a full block's numbers start, and their width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Block {
    start: u64,
    w: u32,
}

impl Block {
    fn of(entry: u64) -> Block {
        // Below 64.
        #[allow(clippy::cast_possible_truncation)]
        let w = (entry & ((1 << WIDTH_BITS) - 1)) as u32;
        Block {
            start: entry >> WIDTH_BITS,
            w,
        }
    }

    fn entry(self) -> u64 {
        self.start << WIDTH_BITS | u64::from(self.w)
    }

    /// Where the number of the edge at `place` in the block starts.
    fn at(self, place: usize) -> u64 {
        self.start + place as u64 * u64::from(self.w)
    }
}

/// `to - from` as a number whose low bit is its sign: 0, -1, 1, -2, 2 ... map to 0, 1, 2, 3, 4.
fn zigzag(from: u32, to: u32) -> u64 {
    let d = i64::from(to) - i64::from(from);
    ((d << 1) ^ (d >> 63)) as u64
}

/// The target `zigzag` numbered from `from`.
#[inline]
fn unzigzag(from: u32, z: u64) -> u32 {
    let d = (z >> 1) as i64 ^ -((z & 1) as i64);
    // `zigzag` of two `u32`s: the sum is one of them.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let to = (i64::from(from) + d) as u32;
    to
}

/// The `w` low bits, `w` below 64.
#[inline]
fn mask(w: u32) -> u64 {
    (1u64 << w) - 1
}

impl Targets {
    pub(super) fn len(&self) -> usize {
        self.blocks.len() * BLOCK + self.open_len
    }

    /// Adds the target `to` of an edge from `from`.
    #[inline]
    pub(super) fn push(&mut self, from: u32, to: u32) {
        self.open[self.open_len] = zigzag(from, to);
        self.open_len += 1;
        if self.open_len == BLOCK {
            self.close();
        }
    }

    /// Packs the open block, which is full: its numbers at the width the largest needs, from
    /// the first free bit of the tail on.
    fn close(&mut self) {
        // The largest number's width is that of all of them or-ed: at most 33.
        let all = self.open.iter().fold(0, |a, z| a | z);
        let w = u64::BITS - all.leading_zeros();
        let block = Block {
            start: self.bits(),
            w,
        };
        // The tail's bits, then the block's: below 64 + 64 * 33 bits, so the last word
        // written is `BLOCK_WORDS - 1`.
        let mut buf = [0u64; BLOCK_WORDS];
        buf[0] = self.tail;
        let held = u64::from(self.tail_bits);
        if w > 0 {
            for (i, z) in self.open.into_iter().enumerate() {
                let at = held + i as u64 * u64::from(w);
                let (idx, sh) = ((at / 64) as usize, (at % 64) as u32);
                buf[idx] |= z << sh;
                // The bits past the word, none when `sh` is 0.
                buf[idx + 1] |= (z >> 1) >> (63 - sh);
            }
        }
        let end = held + BLOCK as u64 * u64::from(w);
        let whole = (end / 64) as usize;
        for &word in &buf[..whole] {
            self.words.push(word);
        }
        // Below 64.
        #[allow(clippy::cast_possible_truncation)]
        let tail_bits = (end % 64) as u32;
        (self.tail, self.tail_bits) = (buf[whole], tail_bits);
        self.open_len = 0;
        self.blocks.push(block.entry());
        self.bytes =
            [true, false].map(|list| self.words.bytes(0, list) + self.blocks.bytes(0, list));
    }

    /// The bits a full block takes on the mean, rounded up; before a block fills, a block of
    /// 32-bit numbers, the widest a target of a run of up to 2^31 states needs.
    pub(super) fn block_bits(&self) -> u32 {
        let blocks = self.blocks.len() as u64;
        let bits = match blocks {
            0 => 32 * BLOCK as u64,
            blocks => self.bits().div_ceil(blocks),
        };
        // At most `33 * BLOCK`.
        #[allow(clippy::cast_possible_truncation)]
        let bits = bits as u32;
        bits
    }

    /// The bits the full blocks take.
    fn bits(&self) -> u64 {
        self.words.len() as u64 * 64 + u64::from(self.tail_bits)
    }

    /// Word `i` of the packed bits, the tail past the whole ones.
    #[inline]
    fn word(&self, i: usize) -> u64 {
        match i < self.words.len() {
            true => self.words.get(i),
            false => self.tail,
        }
    }

    /// The `w` bits from bit `at`.
    #[inline]
    fn read(&self, at: u64, w: u32) -> u64 {
        if w == 0 {
            return 0;
        }
        let (i, off) = ((at / 64) as usize, (at % 64) as u32);
        let mut z = self.word(i) >> off;
        if off + w > 64 {
            z |= self.word(i + 1) << (64 - off);
        }
        z & mask(w)
    }

    /// Full block `b`, or `None` for the open block.
    #[inline]
    fn block(&self, b: usize) -> Option<Block> {
        (b < self.blocks.len()).then(|| Block::of(self.blocks.get(b)))
    }

    /// The number of edge `k` in `block`, the full block it is in.
    #[inline]
    fn number_in(&self, block: Block, k: usize) -> u64 {
        self.read(block.at(k % BLOCK), block.w)
    }

    /// The target of edge `k`, which leaves `from`.
    #[inline]
    pub(super) fn get(&self, k: usize, from: u32) -> u32 {
        let z = match self.block(k / BLOCK) {
            Some(block) => self.number_in(block, k),
            None => self.open[k % BLOCK],
        };
        unzigzag(from, z)
    }

    /// `get`, for reads mostly in order: `last` holds the full block the last read was in, by
    /// its index, which a read in the same block reuses.
    #[inline]
    pub(super) fn get_near(&self, k: usize, from: u32, last: &mut Option<(usize, Block)>) -> u32 {
        let b = k / BLOCK;
        let block = match *last {
            Some((at, block)) if at == b => Some(block),
            _ => {
                let block = self.block(b);
                *last = block.map(|block| (b, block));
                block
            }
        };
        let z = match block {
            Some(block) => self.number_in(block, k),
            None => self.open[k % BLOCK],
        };
        unzigzag(from, z)
    }

    /// The numbers of `block`.
    fn decode(&self, block: Block, out: &mut [u64; BLOCK]) {
        let w = block.w;
        if w == 0 {
            *out = [0; BLOCK];
            return;
        }
        let first = (block.start / 64) as usize;
        let used = ((block.start % 64) as usize + BLOCK * w as usize).div_ceil(64);
        let mut words = [0u64; BLOCK_WORDS];
        let whole =
            first + used <= self.words.len() && Buf::<u64>::segment_end(first) >= first + used;
        match whole {
            true => words[..used].copy_from_slice(self.words.run(first..first + used)),
            false => {
                for (i, word) in words[..used].iter_mut().enumerate() {
                    *word = self.word(first + i);
                }
            }
        }
        // Number `i` starts at bit `at` of `words` and reaches into the next word at most;
        // the last word read is `BLOCK_WORDS - 1`, which stays 0 past `used`.
        let (off, m) = (block.start % 64, mask(w));
        for (i, z) in out.iter_mut().enumerate() {
            let at = off + i as u64 * u64::from(w);
            let (idx, sh) = ((at / 64) as usize, (at % 64) as u32);
            *z = (words[idx] >> sh | (words[idx + 1] << 1) << (63 - sh)) & m;
        }
    }

    /// The edges of the block edge `k` is in end here.
    pub(super) fn block_end(k: usize) -> usize {
        (k / BLOCK + 1) * BLOCK
    }

    /// Reads the targets of edges, a piece in one block at a time.
    pub(super) fn reader(&self) -> Reader<'_> {
        Reader {
            targets: self,
            loaded: usize::MAX,
            block: [0; BLOCK],
        }
    }

    /// The bytes the targets take: the packed bits and the blocks' entries, with the lists of
    /// their segments when `list`, and the block being filled as the 4-byte targets of a
    /// `Buf<u32>` of up to `BLOCK` of them. That is what a run of fewer than `BLOCK` edges was
    /// charged before #719, so a small run's charge, and the room a larger run is given from
    /// it, stay as they were; it never falls as the first block fills.
    pub(super) fn bytes(&self, list: bool) -> u64 {
        let open = match self.len().min(BLOCK) {
            0 => 0,
            k => 4 * k.max(4).next_power_of_two() as u64,
        };
        self.bytes[usize::from(!list)] + open
    }
}

/// Reads pieces of the targets, each within one block, for a walk over many edges: a piece
/// of most of a full block unpacks the block whole, and the next piece of the same block reads
/// it again from there.
pub(super) struct Reader<'a> {
    targets: &'a Targets,
    /// The full block `block` holds, if any.
    loaded: usize,
    block: [u64; BLOCK],
}

impl Reader<'_> {
    /// The numbers of edges `at`, which lie in one block (`Targets::block_end`); `target`
    /// with each edge's source reads its target.
    #[inline]
    pub(super) fn numbers(&mut self, at: std::ops::Range<usize>) -> &[u64] {
        let t = self.targets;
        let b = at.start / BLOCK;
        let base = b * BLOCK;
        let place = at.start - base..at.end - base;
        let Some(block) = t.block(b) else {
            return &t.open[place];
        };
        if self.loaded != b {
            match place.len() >= BLOCK / 4 {
                true => {
                    t.decode(block, &mut self.block);
                    self.loaded = b;
                }
                false => {
                    for k in place.clone() {
                        self.block[k] = t.read(block.at(k), block.w);
                    }
                    self.loaded = usize::MAX;
                }
            }
        }
        &self.block[place]
    }
}

/// The target `z`, a number `Reader::numbers` gave, of an edge from `from`.
#[inline]
pub(super) fn target(from: u32, z: u64) -> u32 {
    unzigzag(from, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each target reads back as it was pushed, by index and in order, at every width from a
    /// block of self-loops to one of the farthest moves, before and after its block fills.
    #[test]
    fn a_target_reads_back_as_pushed() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut t = Targets::default();
        let mut want: Vec<(u32, u32)> = Vec::new();
        for k in 0..40 * BLOCK + 17 {
            let from = (k / 3) as u32;
            // Per block a different spread: none, a few, or the whole `u32` range.
            let to = match (k / BLOCK) % 5 {
                0 => from,
                1 => from.wrapping_add((next() % 7) as u32).wrapping_sub(3),
                2 => (next() % 100_000) as u32,
                3 => [0, u32::MAX][(next() % 2) as usize],
                _ => next() as u32,
            };
            t.push(from, to);
            want.push((from, to));
            for (j, &(f, to)) in want.iter().enumerate() {
                assert_eq!(t.get(j, f), to, "edge {j} of {}", want.len());
            }
        }
        for start in [0, 5, BLOCK - 1, 3 * BLOCK + 2, want.len() - 20] {
            for len in [1, 3, BLOCK / 4, BLOCK] {
                let mut r = t.reader();
                let mut k = start;
                while k < (start + 3 * len).min(want.len()) {
                    let end = (k + len).min(Targets::block_end(k)).min(want.len());
                    let got: Vec<u32> = (r.numbers(k..end).iter())
                        .zip(&want[k..end])
                        .map(|(z, (f, _))| target(*f, *z))
                        .collect();
                    let expected: Vec<u32> = want[k..end].iter().map(|e| e.1).collect();
                    assert_eq!(got, expected, "edges {k}..{end}");
                    k = end;
                }
            }
        }
        assert_eq!(t.len(), want.len());
    }
}
