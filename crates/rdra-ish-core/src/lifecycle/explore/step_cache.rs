//! An exact cache of each action's steps, keyed by the cells the action reads (#709): LTSmin's
//! `--cache` on its read matrix, and everystate's step cache.
//!
//! A step of an action reads only the vars of `step_reads` (`cone.rs`): two states that agree
//! on their cells have the same enabled bindings, in the same order, and each binding writes
//! the same cells with the same values. So what the move generator hands on for the action
//! from a state, each move's params and the cells its successor writes with their values, is
//! a function of those cells' bytes (`Plan::reads`). The cache keys an action's moves by
//! those bytes and holds them as the writes each successor makes, the post-state guards
//! already passed; a hit hands on the state with each move's writes made, in the order the
//! move generator would have. An action with no move holds an empty list.
//!
//! The cache is exact: a hit compares the whole key, every byte of it, never only its hash.
//! A key is at most `WORDS` words, each the 8 state bytes of a window with the bytes that are
//! not the action's cells zeroed, so every cell the action reads is in the key and nothing
//! else is.
//!
//! Each thread that expands states for a BFS run keeps one (`bfs.rs`, `Scratch`), dropped with
//! the run. Per action it is a set-associative table of `SETS` sets of `WAYS` entries,
//! allocated at the action's first look-up, and the moves of all its entries together take
//! at most `BUDGET` bytes: an entry that would pass it is not kept. It is not charged to the
//! run's memory pool (`--memory`), which counts the state stores. An action whose
//! cells take more than `WORDS` windows, or whose first `WARM` look-ups hit less than half the time,
//! is generated uncached for the rest of the run: an action that reads much of the state
//! gains little from a cache.
//!
//! The uncached generation stays as the twin: a debug or `shadow` build recomputes every hit
//! and compares the moves (`step_cache/reference.rs`).

use std::cell::RefCell;

use crate::fasthash::fx_step;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::id32;
use crate::lifecycle::TransitionSystem;

use super::plan::Plan;

#[cfg(any(debug_assertions, feature = "shadow"))]
pub(super) mod reference;

/// The most words of a key.
const WORDS: usize = 4;
/// Sets per action's table; a power of two.
const SETS: usize = 128;
/// Entries per set.
const WAYS: usize = 4;
/// The look-ups an action's hit rate is measured on before the cache keeps it or drops it.
const WARM: u32 = 1024;
/// The most bytes of moves the entries of one cache hold, over all its actions.
const BUDGET: usize = 16 << 20;
/// The most bytes of moves one entry holds.
const ENTRY_MAX: usize = 4096;

type Key = [u64; WORDS];

/// One thread's step cache for the system it was last started on.
#[derive(Default)]
pub(crate) struct StepCache {
    /// The address of the system whose steps the tables hold.
    system: usize,
    /// Per action, its table once it has been looked up.
    tables: Vec<Option<Table>>,
    /// The bytes of moves the tables hold.
    held: usize,
    /// After a miss: the action, the entry its moves go to, and the key (`store`).
    pending: Option<(usize, usize, Key)>,
    /// The cells a recorded step wrote (`Successor::logged`).
    log: RefCell<Vec<u32>>,
    /// The moves a recorded step handed on, encoded as `each_cached` reads them.
    moves: Vec<u8>,
}

/// Whether an action's moves are cached.
#[derive(Clone, Copy)]
enum Mode {
    /// Its first `WARM` look-ups, counting hits.
    Warm { looks: u32, hits: u32 },
    On,
    Off,
}

/// One action's entries, set `i` the `WAYS` from `i * WAYS`.
struct Table {
    mode: Mode,
    /// The words of the key, in order: per word, the offset of the 8 state bytes it is read
    /// from, and the mask of the bytes of those that are cells of the key.
    windows: Box<[(usize, u64)]>,
    entries: Box<[Entry]>,
    /// Per set, the way the next miss replaces.
    turn: Box<[u8]>,
}

/// A key and the moves it holds; `None` when the entry holds nothing.
#[derive(Clone, Default)]
struct Entry {
    key: Key,
    moves: Option<Box<[u8]>>,
}

impl Table {
    /// The table of an action whose key is the cells of `reads` (`Plan::reads`), in states of
    /// `width` bytes: off when they do not fit in `WORDS` windows of 8 bytes.
    fn new(reads: &[(usize, usize)], width: usize) -> Table {
        let mut windows: Vec<(usize, u64)> = Vec::new();
        for &(at, n) in reads {
            for cell in at..at + n {
                match windows.last_mut() {
                    Some((from, mask)) if cell < *from + 8 => *mask |= 0xff << ((cell - *from) * 8),
                    _ => {
                        let Some(from) = width.checked_sub(8).map(|last| cell.min(last)) else {
                            return Table::off();
                        };
                        windows.push((from, 0xff << ((cell - from) * 8)));
                    }
                }
            }
        }
        if windows.len() > WORDS {
            return Table::off();
        }
        Table {
            mode: Mode::Warm { looks: 0, hits: 0 },
            windows: windows.into(),
            entries: vec![Entry::default(); SETS * WAYS].into(),
            turn: vec![0; SETS].into(),
        }
    }

    /// A table that caches nothing.
    fn off() -> Table {
        Table {
            mode: Mode::Off,
            windows: Box::default(),
            entries: Box::default(),
            turn: Box::default(),
        }
    }

    /// The key of `s`: per window, its 8 bytes little-endian with every byte that is no cell
    /// of the key zero, and the words past the windows zero.
    #[inline]
    fn key(&self, s: &StateSlice) -> Key {
        let mut key = [0u64; WORDS];
        for (k, &(from, mask)) in key.iter_mut().zip(self.windows.iter()) {
            let word: [u8; 8] = s.0[from..from + 8].try_into().expect("8 bytes");
            *k = u64::from_le_bytes(word) & mask;
        }
        key
    }
}

/// What a look-up found.
pub(super) enum Look<'c> {
    /// The action's moves from a state with this key.
    Hit(&'c [u8]),
    /// Not held: generate the moves with `recorder` and `store` them.
    Miss,
    /// The action is not cached: generate its moves.
    Off,
}

impl StepCache {
    /// Readies the cache for `ts`: emptied when it held another system's steps.
    pub(super) fn start(&mut self, ts: &TransitionSystem) {
        let system = std::ptr::from_ref(ts) as usize;
        if self.system != system || self.tables.len() != ts.actions().len() {
            *self = StepCache {
                system,
                ..StepCache::default()
            };
            self.tables.resize_with(ts.actions().len(), || None);
        }
        self.pending = None;
    }

    /// Looks up the moves of action `a`, whose plan is `plan`, from `s`.
    #[inline]
    pub(super) fn look(&mut self, a: usize, plan: &Plan, s: &StateSlice) -> Look<'_> {
        let table = self.tables[a].get_or_insert_with(|| Table::new(&plan.reads, s.0.len()));
        if let Mode::Off = table.mode {
            return Look::Off;
        }
        let key = table.key(s);
        let set = key
            .iter()
            .fold(0, |h, w| fx_step(h, *w))
            .rotate_left(26) as usize
            & (SETS - 1);
        let ways = &table.entries[set * WAYS..(set + 1) * WAYS];
        let found = ways
            .iter()
            .position(|e| e.key == key && e.moves.is_some());
        if let Mode::Warm { looks, hits } = &mut table.mode {
            *looks += 1;
            *hits += u32::from(found.is_some());
            if *looks == WARM {
                if *hits * 2 >= WARM {
                    table.mode = Mode::On;
                } else {
                    let held: usize = (table.entries.iter())
                        .filter_map(|e| e.moves.as_ref().map(|m| m.len()))
                        .sum();
                    self.held -= held;
                    *table = Table::off();
                    return Look::Off;
                }
            }
        }
        match found {
            Some(w) => Look::Hit(table.entries[set * WAYS + w].moves.as_deref().unwrap_or(&[])),
            None => {
                let turn = &mut table.turn[set];
                self.pending = Some((a, set * WAYS + usize::from(*turn), key));
                *turn = (*turn + 1) % WAYS as u8;
                self.log.borrow_mut().clear();
                self.moves.clear();
                Look::Miss
            }
        }
    }

    /// Where a miss's step is recorded: the log `Successor::logged` writes the cells of each
    /// binding's writes into, and the moves `record` encodes.
    pub(super) fn recorder(&mut self) -> (&RefCell<Vec<u32>>, &mut Vec<u8>) {
        (&self.log, &mut self.moves)
    }

    /// Keeps the moves recorded since the last miss under its key, unless they pass
    /// `ENTRY_MAX` or would take the cache past `BUDGET`.
    pub(super) fn store(&mut self) {
        let Some((a, e, key)) = self.pending.take() else {
            return;
        };
        let table = self.tables[a].as_mut().expect("a table looked up");
        let old = table.entries[e].moves.as_ref().map_or(0, |m| m.len());
        let new = self.moves.len();
        if new > ENTRY_MAX || self.held - old + new > BUDGET {
            return;
        }
        table.entries[e] = Entry {
            key,
            moves: Some(self.moves.as_slice().into()),
        };
        self.held = self.held - old + new;
    }
}

/// Appends a move to `moves`: its params, then the cells `log` names, each once, with the
/// bytes `next` holds there, as `each_cached` reads them back.
pub(super) fn record(log: &RefCell<Vec<u32>>, moves: &mut Vec<u8>, params: &[u8], next: &State) {
    let mut log = log.borrow_mut();
    log.sort_unstable();
    log.dedup();
    moves.extend_from_slice(params);
    moves.extend_from_slice(&id32(log.len()).to_le_bytes());
    for &cell in log.iter() {
        moves.extend_from_slice(&cell.to_le_bytes());
        moves.push(next.0[cell as usize]);
    }
}

/// Hands `found` each move `moves` holds, in order: its params and its successor, `s` with
/// the move's writes made, built in `scratch`.
#[inline]
pub(super) fn each_cached(
    moves: &[u8],
    params: usize,
    s: &StateSlice,
    scratch: &mut State,
    mut found: impl FnMut(&[u8], &mut State),
) {
    let mut rest = moves;
    while !rest.is_empty() {
        let (p, after) = rest.split_at(params);
        let (count, after) = after.split_first_chunk::<4>().expect("a write count");
        let (writes, after) = after.split_at(u32::from_le_bytes(*count) as usize * 5);
        scratch.0.copy_from_slice(&s.0);
        for write in writes.chunks_exact(5) {
            let cell = u32::from_le_bytes(write[..4].try_into().expect("a cell"));
            scratch.0[cell as usize] = write[4];
        }
        found(p, scratch);
        rest = after;
    }
}
