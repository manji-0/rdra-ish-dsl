//! What the engine holds, charged to the run's memory pool (`--memory`), the pool explicit BFS
//! charges its state store to.
//!
//! Each structure the engine grows owns a `Slot` of one `Meter` and sets it to the bytes it
//! holds, recomputed from its lengths and capacities (`table`, `vec`, `boxed`), before it grows
//! and at the engine's checkpoints. A slot only ever holds its own structure's last figure,
//! and dropping the structure drops its slot, so no figure outlives what it counts. The meter
//! charges the sum of its slots to the pool through `Charge::cover`, as explicit BFS charges
//! its store: a refusal within the pool's room marks the run crowded, so the cone runs again
//! alone, and the most it covered is the run's peak (`memory::watch`). When the pool refuses,
//! the meter is `over`, the structure that asked stops growing (`Mdd::full`), and the engine
//! gives up (`GaveUp::Memory`); its slots drop with it, so the cone's explicit run starts with
//! the engine's charge given back.

use std::hash::Hash;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::fasthash::FastMap;
use crate::memory::{Charge, MemoryPool};

const MIB: u64 = 1 << 20;

/// The structures a slot may count, for the stats line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The set's diagram: its nodes, the unique table and the memo of `union`.
    Diagram,
    /// The memos of saturation (`Sat`).
    Memos,
    /// A set's projection onto a group's reads, and its rows.
    Projection,
    /// The projections asked of the move generator (`Group::asked`).
    Asked,
    /// The moves learned: the events, their tuples, and the moves that write nothing.
    Learned,
    /// The relations of a round (`Rels`), and the tuples one is built from.
    Relations,
    /// The temporary tables of a count, a projection and a collection.
    Scratch,
    /// The partition's stores: its map nodes, its interned sets and tuples (`partition`).
    Partition,
    /// The partition's first labels and the memo of the walk that numbers them
    /// (`partition::Labels`).
    Labels,
    /// The memos of the loop marks' cycle checks, unions and restrictions
    /// (`SymPartition::cycle_blocks`).
    Marks,
    /// The refinement's tries and the rows they are built from, and the memos of its
    /// operations on maps (`apply2`, `union`, `pre`, `wstep`, `copy`).
    Refinement,
    /// The class moves: the walks that read them off the partition (`SymPartition::moves`),
    /// and the tables the classes are read into (`SymPartition::hold`).
    Classes,
}

const PARTS: usize = 12;

impl Part {
    pub(super) const ALL: [Part; PARTS] = [
        Part::Diagram,
        Part::Memos,
        Part::Projection,
        Part::Asked,
        Part::Learned,
        Part::Relations,
        Part::Scratch,
        Part::Partition,
        Part::Labels,
        Part::Marks,
        Part::Refinement,
        Part::Classes,
    ];

    fn name(self) -> &'static str {
        match self {
            Part::Diagram => "diagram",
            Part::Memos => "memos",
            Part::Projection => "projection",
            Part::Asked => "asked",
            Part::Learned => "learned",
            Part::Relations => "relations",
            Part::Scratch => "scratch",
            Part::Partition => "partition",
            Part::Labels => "labels",
            Part::Marks => "marks",
            Part::Refinement => "refinement",
            Part::Classes => "classes",
        }
    }
}

/// The bytes the engine's structures hold, against the pool of the run it runs for.
#[derive(Debug)]
pub(super) struct Meter {
    /// Per part, what its slots hold now, and the most they held at once that the pool
    /// covered.
    held: [AtomicU64; PARTS],
    peak: [AtomicU64; PARTS],
    /// What every slot holds now, and the most at once that the pool covered: a request the
    /// pool refused was never allocated, so it raises neither.
    total: AtomicU64,
    most: AtomicU64,
    /// The figure the pool refused: what the slots would have held at once.
    refused: AtomicU64,
    /// The charge of `total` to the run's pool; `None` with no pool.
    charge: Mutex<Option<Charge>>,
    /// The pool refused a growth.
    over: AtomicBool,
}

impl Meter {
    /// A meter that charges `pool`, or counts alone with none.
    pub(super) fn new(pool: Option<&'static MemoryPool>) -> Arc<Meter> {
        Arc::new(Meter {
            held: Default::default(),
            peak: Default::default(),
            total: AtomicU64::new(0),
            most: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            charge: Mutex::new(pool.map(Charge::new)),
            over: AtomicBool::new(false),
        })
    }

    /// A slot of this meter for a structure of `part`, holding nothing yet.
    pub(super) fn slot(self: &Arc<Meter>, part: Part) -> Slot {
        Slot {
            meter: Arc::clone(self),
            part,
            bytes: 0,
        }
    }

    /// Whether the pool refused a growth: every result since may be wrong.
    pub(super) fn over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    /// Whether the meter charges a pool, which then bounds what the structures hold.
    pub(super) fn pooled(&self) -> bool {
        self.charge.lock().expect("the meter's charge").is_some()
    }

    /// What the slots hold now.
    pub(super) fn held(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// Gives back what the charge holds ahead of the slots (`Charge::cover`), so that the next
    /// growth asks the pool.
    #[cfg(test)]
    pub(super) fn trim(&self) {
        if let Some(charge) = self.charge.lock().expect("the meter's charge").as_mut() {
            charge.shrink_to(self.total.load(Ordering::Relaxed));
        }
    }

    /// The most bytes the slots held at once.
    pub(super) fn most(&self) -> u64 {
        self.most.load(Ordering::Relaxed)
    }

    /// The most bytes the slots of `part` held at once.
    #[cfg(test)]
    pub(super) fn peak_of(&self, part: Part) -> u64 {
        self.peak[part as usize].load(Ordering::Relaxed)
    }

    /// The stats line's figures, in MiB: the most held at once, what the pool refused (0 when
    /// it refused nothing), and the most each part held.
    pub(super) fn summary(&self) -> String {
        let mib = |b: u64| b as f64 / MIB as f64;
        let mut out = format!(
            "held_mib={:.1} refused_mib={:.1}",
            mib(self.most()),
            mib(self.refused.load(Ordering::Relaxed))
        );
        for (i, part) in Part::ALL.iter().enumerate() {
            let p = self.peak[i].load(Ordering::Relaxed);
            out.push_str(&format!(" {}_mib={:.1}", part.name(), mib(p)));
        }
        out
    }

    /// Moves `part`'s figure from `old` to `new` bytes; false when the pool refused the sum.
    /// The peaks take the new figures only once the pool covered them.
    fn moved(&self, part: Part, old: u64, new: u64) -> bool {
        let i = part as usize;
        let (held, total) = if new >= old {
            let d = new - old;
            (
                self.held[i].fetch_add(d, Ordering::Relaxed) + d,
                self.total.fetch_add(d, Ordering::Relaxed) + d,
            )
        } else {
            let d = old - new;
            (
                self.held[i].fetch_sub(d, Ordering::Relaxed) - d,
                self.total.fetch_sub(d, Ordering::Relaxed) - d,
            )
        };
        if self.over() {
            return false;
        }
        let mut charge = self.charge.lock().expect("the meter's charge");
        let covered = match charge.as_mut() {
            None => true,
            Some(charge) if new < old => {
                // Gives back what the structures let go, but a mebibyte, so that a structure
                // that shrinks and grows again seldom touches the pool.
                charge.shrink_to(total + MIB);
                true
            }
            Some(charge) => charge.cover(total),
        };
        if covered {
            self.peak[i].fetch_max(held, Ordering::Relaxed);
            self.most.fetch_max(total, Ordering::Relaxed);
            return true;
        }
        self.refused.fetch_max(total, Ordering::Relaxed);
        self.over.store(true, Ordering::Relaxed);
        false
    }
}

thread_local! {
    /// Under `RDRA_ISH_SYMBOLIC_STATS`, the figures of the last meter dropped on this thread.
    static LAST: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Under `RDRA_ISH_SYMBOLIC_STATS`, the figures of the last run of the engine on this thread
/// whose structures are all gone, from `reach` through the readers or the partition, with a
/// space before them; empty when none is left to tell.
pub(crate) fn last_held() -> String {
    LAST.with(|l| l.borrow_mut().take())
        .map_or_else(String::new, |s| format!(" {s}"))
}

impl Drop for Meter {
    fn drop(&mut self) {
        if super::stats() {
            let figures = self.summary();
            LAST.with(|l| *l.borrow_mut() = Some(figures));
        }
    }
}

/// What one structure holds of a meter. Dropping it gives the bytes back; a copy of the
/// structure holds as much again.
#[derive(Debug)]
pub(super) struct Slot {
    meter: Arc<Meter>,
    part: Part,
    bytes: u64,
}

impl Slot {
    /// Sets what the structure holds to `bytes`; false when the pool refused it, or an earlier
    /// growth, and the structure must not grow.
    pub(super) fn set(&mut self, bytes: u64) -> bool {
        if bytes == self.bytes {
            return !self.meter.over();
        }
        let ok = self.meter.moved(self.part, self.bytes, bytes);
        self.bytes = bytes;
        ok
    }

    pub(super) fn meter(&self) -> &Arc<Meter> {
        &self.meter
    }
}

impl Clone for Slot {
    fn clone(&self) -> Slot {
        let mut copy = self.meter.slot(self.part);
        copy.set(self.bytes);
        copy
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.meter.moved(self.part, self.bytes, 0);
    }
}

/// A memo charged to the meter before its table grows. With no meter, a plain table.
pub(super) struct Memo<K, V> {
    map: FastMap<K, V>,
    slot: Option<Slot>,
}

impl<K: Hash + Eq, V> Memo<K, V> {
    /// An empty memo counted in `meter` as `part`.
    pub(super) fn new(meter: Option<&Arc<Meter>>, part: Part) -> Memo<K, V> {
        Memo {
            map: FastMap::default(),
            slot: meter.map(|m| m.slot(part)),
        }
    }

    pub(super) fn get(&self, key: &K) -> Option<&V> {
        self.map.get(key)
    }

    pub(super) fn len(&self) -> usize {
        self.map.len()
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        self.map.values()
    }

    /// Empties the memo if it holds over `most` entries; how many it dropped.
    pub(super) fn trim(&mut self, most: usize) -> usize {
        let n = self.map.len();
        if n <= most {
            return 0;
        }
        self.map = FastMap::default();
        if let Some(s) = self.slot.as_mut() {
            s.set(0);
        }
        n
    }

    /// Remembers `value` for `key`; false, remembering nothing, when the meter refused the
    /// growth it takes.
    #[must_use]
    pub(super) fn put(&mut self, key: K, value: V) -> bool {
        let (len, cap) = (self.map.len(), self.map.capacity());
        if len == cap {
            let bytes = table_with::<(K, V)>(len, cap, 1);
            if !self.slot.as_mut().is_none_or(|s| s.set(bytes)) {
                return false;
            }
        }
        self.map.insert(key, value);
        true
    }
}

/// The buckets hashbrown gives a table of `cap` entries (`capacity_to_buckets`): a power of
/// two with an eighth of them left free.
fn buckets(cap: usize) -> u64 {
    match cap {
        0 => 0,
        1..=3 => 4,
        4..=7 => 8,
        _ => (cap as u64 * 8 / 7).next_power_of_two(),
    }
}

/// The bytes of a hash table of entries `T` (`HashMap`, `HashSet`, `HashTable`) whose
/// `capacity()` is `cap`: an entry and a control byte per bucket, and a group of control
/// bytes past the end. Boxed keys are counted apart (`boxed`).
pub(super) fn table<T>(cap: usize) -> u64 {
    let b = buckets(cap);
    if b == 0 {
        return 0;
    }
    b * size_of::<T>() as u64 + b + 16
}

/// `table` of a table of `len` entries and capacity `cap` once it holds `more` entries more:
/// a full table doubles its buckets.
pub(super) fn table_with<T>(len: usize, cap: usize, more: usize) -> u64 {
    if len + more <= cap {
        return table::<T>(cap);
    }
    table::<T>((len + more).max(cap + 1))
}

/// The bytes of a vector of `T` whose `capacity()` is `cap`.
pub(super) fn vec<T>(cap: usize) -> u64 {
    (cap * size_of::<T>()) as u64
}

/// `vec` of a vector of `len` elements and capacity `cap` once it holds `more` more: a full
/// vector doubles.
pub(super) fn vec_with<T>(len: usize, cap: usize, more: usize) -> u64 {
    if len + more <= cap {
        return vec::<T>(cap);
    }
    vec::<T>((cap * 2).max(len + more).max(4))
}

/// The bytes the allocator takes for a boxed slice of `len` bytes: glibc's chunk, the length
/// and an 8-byte header rounded up to 16, at least 32. macOS's small allocator takes the
/// length rounded up to 16, so this over-counts there by up to 16 bytes a box.
pub(super) fn boxed(len: usize) -> u64 {
    match len {
        0 => 0,
        _ => (len as u64 + 8).next_multiple_of(16).max(32),
    }
}
