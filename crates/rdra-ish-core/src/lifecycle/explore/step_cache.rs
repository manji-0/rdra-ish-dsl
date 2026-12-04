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
//! run's memory pool (`--memory`), which counts the state stores alone so that a run stops at
//! the same state on any thread count (N3 of docs/theory/native.md). An action whose
//! cells take more than `WORDS` windows, or whose first `WARM` look-ups hit less than half the time,
//! is generated uncached for the rest of the run: an action that reads much of the state
//! gains little from a cache.
//!
//! The uncached generation stays as the twin: a debug or `shadow` build recomputes every hit
//! and compares the moves (`step_cache/reference.rs`).

use std::cell::RefCell;

use crate::fasthash::fx_step;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::{id32, id8};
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
    /// The look-ups that hit, missed, and found the action not cached, for the tests.
    #[cfg(test)]
    looked: [u64; 3],
}

/// Whether an action's moves are cached.
#[derive(Clone, Copy)]
enum Mode {
    /// Its first `WARM` look-ups, counting hits.
    Warm {
        looks: u32,
        hits: u32,
    },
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

// The 24 KiB per action that docs/cli-reference.md ("Memory limit") and native.md (N3) give
// the uncharged cache: `SETS * WAYS` entries of 48 bytes.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Entry>() * SETS * WAYS == 24 << 10);

impl Table {
    /// The table of an action whose key is the cells of `reads` (`Plan::reads`), in states of
    /// `width` bytes: off when they do not fit in `WORDS` windows of 8 bytes. A window
    /// starts at its first cell, or 8 bytes before the state's end when that is earlier, so
    /// that it lies within the state when the state has 8 bytes.
    fn new(reads: &[(usize, usize)], width: usize) -> Table {
        let mut windows: Vec<(usize, u64)> = Vec::new();
        for &(at, n) in reads {
            for cell in at..at + n {
                match windows.last_mut() {
                    Some((from, mask)) if cell < *from + 8 => *mask |= 0xff << ((cell - *from) * 8),
                    _ => {
                        let from = cell.min(width.saturating_sub(8));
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
            let word = match s.0.get(from..from + 8) {
                Some(word) => u64::from_le_bytes(word.try_into().expect("8 bytes")),
                // A state of fewer than 8 bytes.
                None => (s.0[from..].iter().rev()).fold(0, |w, &b| w << 8 | u64::from(b)),
            };
            *k = word & mask;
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
    #[inline(always)]
    pub(super) fn look(&mut self, a: usize, plan: &Plan, s: &StateSlice) -> Look<'_> {
        let table = self.tables[a].get_or_insert_with(|| Table::new(&plan.reads, s.0.len()));
        if let Mode::Off = table.mode {
            return Look::Off;
        }
        let key = table.key(s);
        let hash = key.iter().fold(0, |h, w| fx_step(h, *w)).rotate_left(26);
        // The low bits of the hash: the cast keeps them, and the mask keeps only them.
        #[allow(clippy::cast_possible_truncation)]
        let set = hash as usize & (SETS - 1);
        let ways = &table.entries[set * WAYS..(set + 1) * WAYS];
        let found = ways.iter().position(|e| e.key == key && e.moves.is_some());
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
        #[cfg(test)]
        {
            self.looked[usize::from(found.is_none())] += 1;
        }
        match found {
            Some(w) => Look::Hit(
                table.entries[set * WAYS + w]
                    .moves
                    .as_deref()
                    .unwrap_or(&[]),
            ),
            None => {
                let turn = &mut table.turn[set];
                self.pending = Some((a, set * WAYS + usize::from(*turn), key));
                *turn = id8((usize::from(*turn) + 1) % WAYS);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::types::ActId;
    use crate::lifecycle::{Bounds, Caps, Scope};

    fn system(rel: &str) -> TransitionSystem {
        let root = crate::lifecycle::tests::repo_root();
        let model = crate::load_project(&[root.join(rel)], None)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model;
        TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts
    }

    type Moves = Vec<(ActId, Vec<u8>, State)>;

    /// The moves from `s`, through `cache` or uncached.
    fn moves(ts: &TransitionSystem, s: &State, cache: Option<&mut StepCache>) -> Moves {
        let mut out = Vec::new();
        ts.each_raw_move(
            s,
            |_| false,
            &mut s.clone(),
            cache,
            |act, params, next| out.push((act, params.to_vec(), next.clone())),
        );
        out
    }

    /// From every state a run of each system stores, up to 20,000, the moves through one cache, kept from
    /// state to state, are the moves generated uncached: the same actions, params and
    /// successors in the same order. Most look-ups hit, and some miss.
    #[test]
    fn the_cache_hands_on_the_moves_generated_uncached() {
        for rel in ["samples/formal-verification/order.rdra", "samples/ec-site"] {
            let ts = system(rel);
            let run = ts.clone().run(Caps::new(usize::MAX, 20_000));
            let mut cache = StepCache::default();
            for i in 0..run.states.len() {
                let s = run.states.get(i).expect("a stored state").into_state();
                let want = moves(&ts, &s, None);
                assert_eq!(moves(&ts, &s, Some(&mut cache)), want, "{rel}, state {i}");
            }
            let [hits, misses, _] = cache.looked;
            assert!(
                hits > 0 && misses > 0,
                "{rel}: {hits} hits, {misses} misses"
            );
        }
    }

    /// A key that misses a cell its action reads (planted: each action's key leaves out the
    /// last var of its `step_reads` that is not an existence) gives a hit the moves of
    /// another state, and the twin that recomputes every hit stops the run.
    #[cfg(any(debug_assertions, feature = "shadow"))]
    #[test]
    fn a_key_that_misses_a_read_cell_is_caught_by_the_twin() {
        use super::super::symmetry::witnesses::dropping;
        let ts = system("samples/ec-site");
        let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dropping("step_reads", || {
                let mut cache = StepCache::default();
                let mut seen: std::collections::HashSet<State> =
                    ts.initial_states().into_iter().collect();
                let mut queue: Vec<State> = seen.iter().cloned().collect();
                while let Some(s) = queue.pop() {
                    for (_, _, next) in moves(&ts, &s, Some(&mut cache)) {
                        if seen.insert(next.clone()) {
                            queue.push(next);
                        }
                    }
                }
            })
        }))
        .expect_err("the twin panics");
        let fault = fault.downcast_ref::<String>().expect("a formatted panic");
        assert!(fault.starts_with("shadow: step_cache("), "{fault}");
    }
}
