//! Where explicit BFS can finish a cone or an S (owner decision 10 of
//! docs/design/symbolic-engine.md, "Where explicit BFS can finish"): the one rule that sends
//! to the engine what explicit BFS cannot run to its end. Explicit BFS gets a run only when it
//! holds at most `bfs_states()` states, the count it checks within minutes on a CI runner, and
//! its store, as `store_bytes` models it, takes at most `BFS_BYTES` and half the room of the
//! run's pool (`HEADROOM`). Both are counts, so the rule routes a run the same way on every
//! machine and at any `RDRA_JOBS`.
//!
//! A cone whose set the engine finished is decided from it, whatever the rule says (owner
//! decision 11). The rule reads the count, and the moves a run of that count reads. Where the
//! engine finished the set of an S, both are known: the count exactly, the moves from states
//! spread evenly over the set (`moves`). Where the cost guard stopped the engine, neither is:
//! explicit BFS then runs under `capped`, which stops it at the cost cap (`cost_cap`, the time term of a
//! run whose count is not known) or where the rule says it cannot finish, and past that the
//! engine runs again without the guard.

use std::sync::OnceLock;

use crate::fasthash::FastMap;
use crate::lifecycle::explore::{
    binding_bytes, packed_bits, store_bytes, Caps, Shape, MOST_STATES,
};
use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::types::Action;
use crate::lifecycle::TransitionSystem;
use crate::memory::MemoryPool;

use super::learn::Reached;
use super::mdd::{Mdd, EMPTY, ONE};
use super::meter::Part;

/// The most states explicit BFS gets a run of. Past it explicit BFS takes over ten minutes on
/// a 4-core, 16 GB machine, the size of GitHub's `ubuntu-latest` runner: there `verify
/// --no-prove` with the engine off took 70 s on a toggle panel of 16,781,313 states and 154 s
/// on its first 40,000,000 states, about 4 µs a state, so this count takes about 400 s;
/// food-permit-ops' reduced `PermitApplication` cone of 166,571,283 states at three instances
/// took 460 s at `RDRA_JOBS=1`.
const BFS_STATES: usize = 100_000_000;

/// `BFS_STATES`, or the count `RDRA_ISH_SYMBOLIC_BFS_CAP` names: a test sends a small run
/// past it. At most `MOST_STATES`, past which no explicit run ends.
pub(crate) fn bfs_states() -> usize {
    static AT: OnceLock<usize> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_BFS_CAP")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(BFS_STATES)
            .min(MOST_STATES)
    })
}

/// The most states explicit BFS runs a run the engine's cost guard stopped to, before the
/// engine takes it again without the guard: the guard stops the engine before it counts the
/// set, so the rule cannot tell whether explicit BFS ends the run, and past this count the
/// engine is the cheaper route on the samples and the larger models (owner decision 10, the
/// time term of a run whose count is not known). It is above the largest run the guard stops
/// at the samples' `// expect` flags, 4,580,087 states.
const COST_CAP: usize = 8_000_000;

/// `COST_CAP`, or the count `RDRA_ISH_SYMBOLIC_COST_CAP` names: a test sends a small run past
/// it.
pub(crate) fn cost_cap() -> usize {
    static AT: OnceLock<usize> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_COST_CAP")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(COST_CAP)
    })
}

/// The largest store explicit BFS gets a run of: a larger one goes to the engine, which holds
/// most sets in far less. `--memory` does not move it, so a limit ends a run or changes nothing.
/// It is the half of `verify`'s earlier default limit, 20 GiB, that the rule took, so a run at
/// the defaults goes the way it did.
const BFS_BYTES: u64 = 10 << 30;

/// The bytes `RDRA_ISH_SYMBOLIC_BFS_BYTES` names, in place of `BFS_BYTES` and of the share
/// `HEADROOM` gives of a pool's room, for a test that sends a small run past it.
fn bfs_bytes() -> Option<u64> {
    static AT: OnceLock<Option<u64>> = OnceLock::new();
    *AT.get_or_init(|| {
        std::env::var("RDRA_ISH_SYMBOLIC_BFS_BYTES")
            .ok()
            .and_then(|v| v.trim().parse().ok())
    })
}

/// The store explicit BFS may take, as a fraction of the pool's room: the process's memory
/// was 1.14 to 1.67 times the store a run charged (its physical footprint, release, macOS,
/// 2026-12-22; 1.67 on clinic-ops' S of `Charge` at three instances), so a run that takes half
/// the room stays within the pool's limit, with room for what the process holds beside it.
const HEADROOM: (u64, u64) = (1, 2);

/// The states the engine reads the moves of to estimate a set's (`moves`).
const SAMPLES: u128 = 1024;

/// The bytes a run's counts of the states at its first four depths take (`Layers`).
const FIRST_LAYERS: u64 = 32;

/// The bindings of `action`: one slot for each of its params.
fn count_bindings(ts: &TransitionSystem, action: &Action) -> u128 {
    (action.params.iter())
        .map(|p| ts.slots(p.entity) as u128)
        .product()
}

/// What explicit BFS may hold of a run under some caps: `states` states, and a store of
/// `bytes` bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    states: usize,
    bytes: u64,
}

impl Room {
    /// The room of a run under `caps`: `bfs_states()` states and `BFS_BYTES`, or less where half
    /// the room of the pool `caps.memory` is carved from (`MemoryPool::root`) is less: the root's,
    /// so that the rule does not depend on what ran beside the run or before it. With no pool,
    /// the states alone.
    pub(crate) fn of(caps: Caps) -> Room {
        let bytes = caps.memory.map(MemoryPool::root).map_or(u64::MAX, |p| {
            let (num, den) = HEADROOM;
            let share = u64::try_from(u128::from(p.room()) * u128::from(num) / u128::from(den))
                .expect("a part of a u64");
            bfs_bytes().unwrap_or(share.min(BFS_BYTES))
        });
        Room {
            states: bfs_states(),
            bytes,
        }
    }

    /// Whether explicit BFS can finish a run of `ts` of `count` states and `moves` moves,
    /// which keeps its edge list when `graph`.
    pub(crate) fn fits(
        &self,
        ts: &TransitionSystem,
        count: u128,
        moves: u128,
        graph: bool,
    ) -> bool {
        count <= self.states as u128 && self.store(ts, count, moves, graph) <= self.bytes
    }

    /// The store explicit BFS would keep for its run of `ts`, whose set is `reached`, with its
    /// edge list when `graph`. `None` when explicit BFS cannot finish that run, or the pool
    /// refused the count's table.
    pub(super) fn explicit_store(
        &self,
        ts: &TransitionSystem,
        reached: &Reached,
        graph: bool,
    ) -> Option<u64> {
        let count = reached.count;
        // Checked before the moves are sampled, which multiplies the count.
        if count > self.most_states(ts, graph) as u128 {
            return None;
        }
        let moves = if graph { moves(ts, reached)? } else { 0 };
        // What `store_bytes` leaves out: the state a run makes room for past its last one, its
        // table of bindings and its first layers, most of the store of a run of few states.
        let bindings: u128 = (ts.actions.iter())
            .map(|a| count_bindings(ts, a) * u128::from(binding_bytes(a.params.len())))
            .sum();
        let bindings = u64::try_from(bindings).unwrap_or(u64::MAX);
        (self.fits(ts, count, moves, graph)).then(|| {
            self.store(ts, count + 1, moves, graph)
                .saturating_add(bindings)
                .saturating_add(FIRST_LAYERS)
        })
    }

    /// The most states a run of `ts` may reach for explicit BFS to finish it, whatever its
    /// moves: the most whose store fits with no move. A run past it does not fit.
    pub(crate) fn most_states(&self, ts: &TransitionSystem, graph: bool) -> usize {
        let (mut lo, mut hi) = (0usize, self.states);
        if self.store(ts, hi as u128, 0, graph) <= self.bytes {
            return hi;
        }
        // The store only grows with the states (`store_bytes_only_grows`).
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            match self.store(ts, mid as u128, 0, graph) <= self.bytes {
                true => lo = mid,
                false => hi = mid - 1,
            }
        }
        lo
    }

    /// The caps explicit BFS runs a run of `ts` under, `caps` being its own, when the
    /// engine's cost guard stopped it before it counted the set: at most `cost_cap()` and
    /// `most_states` states, and a store of at most this room, within what the runs beside it
    /// leave of `caps`' own pool where it has one (`MemoryPool::part_with_room`). A run
    /// that stops at either (`ComponentRun::past_room`) cannot finish within the rule, and the engine runs
    /// it again without the guard; one that ends is the run's own.
    pub(crate) fn capped(&self, ts: &TransitionSystem, caps: Caps, graph: bool) -> Caps {
        let states = (caps.states)
            .min(cost_cap())
            .min(self.most_states(ts, graph));
        let memory = match caps.memory {
            Some(pool) if pool.room() > self.bytes => Some(pool.part_with_room(self.bytes)),
            memory => memory,
        };
        Caps {
            states,
            memory,
            ..caps
        }
    }

    /// The store explicit BFS keeps for a run of `ts` of `count` states and `moves` moves, as
    /// `store_bytes` models it: the states packed as the run packs them, a binding id as wide
    /// as the system's bindings can need, and each target in the bits the farthest one can
    /// take (`edges/targets.rs`), at most 32.
    fn store(&self, ts: &TransitionSystem, count: u128, moves: u128, graph: bool) -> u64 {
        let states = u64::try_from(count).unwrap_or(u64::MAX);
        let moves = u64::try_from(moves).unwrap_or(u64::MAX);
        let width = usize::try_from(packed_bits(ts).div_ceil(8)).unwrap_or(usize::MAX);
        let bindings: u128 = ts.actions.iter().map(|a| count_bindings(ts, a)).sum();
        let binding = match bindings {
            0..=256 => 1,
            257..=65_536 => 2,
            _ => 4,
        };
        // A target is stored as the zigzagged distance to its source, below `2 * count`.
        let bits = 129 - (2 * count).max(1).leading_zeros();
        let shape = Shape {
            binding,
            graph,
            block_bits: 64 * bits.min(32),
        };
        store_bytes(states, width, moves, shape)
    }
}

/// The moves explicit BFS reads on `reached`'s set: the moves of `SAMPLES` states spread
/// evenly over it by rank, scaled to its count, or of every state of a smaller set. Each
/// sample's moves are the move generator's, self-loops and repeats included, as explicit BFS
/// counts them. `None` when the pool refused the count's table.
pub(crate) fn moves(ts: &TransitionSystem, reached: &Reached) -> Option<u128> {
    let count = reached.count;
    if count == 0 {
        return Some(0);
    }
    let mut scratch = reached.meter().slot(Part::Scratch);
    if !scratch.set(reached.mdd.walk_bytes::<(u32, u128)>()) {
        return None;
    }
    let set = (&reached.mdd, reached.root, count);
    let samples = count.min(SAMPLES);
    let total = moves_of_samples(ts, set, &reached.top_first, &reached.fill, samples);
    Some((total * count).div_ceil(samples))
}

/// The moves explicit BFS reads on `samples` states of the set `root` of `m`, of `count`
/// states, spread evenly over it by rank. `top_first` is the cells by descending level, and
/// `fill` a state. The caller charges the count's table (`Mdd::walk_bytes`).
pub(super) fn moves_of_samples(
    ts: &TransitionSystem,
    (m, root, count): (&Mdd, u32, u128),
    top_first: &[usize],
    fill: &[u8],
    samples: u128,
) -> u128 {
    let mut counts: FastMap<u32, u128> = FastMap::default();
    let mut row = vec![0u8; top_first.len()];
    let mut state = fill.to_vec();
    let mut total = 0u128;
    for i in 0..samples {
        // The middle of the `i`th of `samples` equal slices of the ranks.
        let mut rank = (2 * i + 1) * count / (2 * samples);
        let mut n = root;
        for slot in row.iter_mut() {
            let mut picked = None;
            for (v, &k) in m.kids(n).iter().enumerate() {
                let c = count_of(m, k, &mut counts);
                if rank < c {
                    picked = Some((v, k));
                    break;
                }
                rank -= c;
            }
            let (v, k) = picked.expect("a rank below the count names a row");
            *slot = crate::lifecycle::narrow::id8(v);
            n = k;
        }
        debug_assert_eq!(n, ONE);
        for (d, &c) in top_first.iter().enumerate() {
            state[c] = row[d];
        }
        total += ts.moves(StateSlice::new(&state)).count() as u128;
    }
    total
}

/// How many rows the set `n` holds, memoized in `counts`; it fits `u128`, as the set's count
/// does.
fn count_of(m: &Mdd, n: u32, counts: &mut FastMap<u32, u128>) -> u128 {
    match n {
        EMPTY => return 0,
        ONE => return 1,
        _ => {}
    }
    if let Some(&c) = counts.get(&n) {
        return c;
    }
    let c = (m.kids(n).iter()).map(|&k| count_of(m, k, counts)).sum();
    counts.insert(n, c);
    c
}
