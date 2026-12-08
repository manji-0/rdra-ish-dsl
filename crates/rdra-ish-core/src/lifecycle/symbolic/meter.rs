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

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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
    /// The memos the loop marks keep across their rounds (`SymPartition::cycle_blocks`), held
    /// as `Spare`.
    Marks,
}

const PARTS: usize = 10;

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
        }
    }
}

/// The bytes the engine's structures hold, against the pool of the run it runs for.
#[derive(Debug)]
pub(super) struct Meter {
    /// Per part, what its slots hold now, and the most they held at once.
    held: [AtomicU64; PARTS],
    peak: [AtomicU64; PARTS],
    /// What every slot holds now, and the most at once; what the `Spare`s hold is not in them.
    total: AtomicU64,
    most: AtomicU64,
    /// The charge of `total` to the run's pool; `None` with no pool.
    charge: Mutex<Option<Charge>>,
    /// The pool refused a growth.
    over: AtomicBool,
    /// What the `Spare`s hold, charged apart.
    spare: Mutex<Spared>,
}

/// The bytes the `Spare`s hold, and their own charge to the pool.
#[derive(Debug)]
struct Spared {
    charge: Option<Charge>,
    bytes: u64,
    /// How many times a slot's growth took the spare bytes back (`Meter::take_spare`).
    taken: u64,
}

impl Meter {
    /// A meter that charges `pool`, or counts alone with none.
    pub(super) fn new(pool: Option<&'static MemoryPool>) -> Arc<Meter> {
        Arc::new(Meter {
            held: Default::default(),
            peak: Default::default(),
            total: AtomicU64::new(0),
            most: AtomicU64::new(0),
            charge: Mutex::new(pool.map(Charge::new)),
            over: AtomicBool::new(false),
            spare: Mutex::new(Spared {
                charge: pool.map(Charge::new),
                bytes: 0,
                taken: 0,
            }),
        })
    }

    /// A spare holding of this meter for a structure of `part`, holding nothing yet.
    pub(super) fn spare(self: &Arc<Meter>, part: Part) -> Spare {
        let taken = self.spare.lock().expect("the meter's spare").taken;
        Spare {
            meter: Arc::clone(self),
            part,
            bytes: 0,
            taken,
        }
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
    #[cfg(test)]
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

    /// The stats line's figures: the most held at once, and the most each part held, in MiB.
    pub(super) fn summary(&self) -> String {
        let mib = |b: u64| b as f64 / MIB as f64;
        let mut out = format!("held_mib={:.1}", mib(self.most()));
        for (i, part) in Part::ALL.iter().enumerate() {
            let p = self.peak[i].load(Ordering::Relaxed);
            out.push_str(&format!(" {}_mib={:.1}", part.name(), mib(p)));
        }
        out
    }

    /// Moves `part`'s figure from `old` to `new` bytes; false when the pool refused the sum.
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
        self.peak[i].fetch_max(held, Ordering::Relaxed);
        self.most.fetch_max(total, Ordering::Relaxed);
        if self.over() {
            return false;
        }
        let mut charge = self.charge.lock().expect("the meter's charge");
        let Some(charge) = charge.as_mut() else {
            return true;
        };
        if new < old {
            // Gives back what the structures let go, but a mebibyte, so that a structure that
            // shrinks and grows again seldom touches the pool.
            charge.shrink_to(total + MIB);
            return true;
        }
        // The spare bytes give way to the slots: the pool takes them back before it refuses a
        // slot, so a slot is never refused for what the run could have done without. Asked
        // first, the pool's refusal would read as a crowded one (`Charge::cover`).
        if !charge.fits(total) {
            self.take_spare();
        }
        if charge.cover(total) {
            return true;
        }
        self.over.store(true, Ordering::Relaxed);
        false
    }

    /// Gives the spare bytes back to the pool. Each `Spare` learns it at its next `set`, and
    /// its structure lets them go there.
    fn take_spare(&self) {
        let mut spared = self.spare.lock().expect("the meter's spare");
        if spared.bytes == 0 {
            return;
        }
        spared.bytes = 0;
        spared.taken += 1;
        if let Some(charge) = spared.charge.as_mut() {
            charge.shrink_to(0);
        }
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

/// What a structure holds that the run can do without, such as a memo it can drop. It is
/// charged to the pool apart from the slots and out of `memory::watch`'s sight, so it is in
/// neither the run's peak nor its crowding, and a refusal sets no `over`: the structure lets
/// its bytes go and the run goes on. The pool takes the bytes back before it refuses a slot
/// (`Meter::take_spare`). Dropping it gives them back.
#[derive(Debug)]
pub(super) struct Spare {
    meter: Arc<Meter>,
    part: Part,
    bytes: u64,
    /// `Spared::taken` when this holding last counted its bytes.
    taken: u64,
}

impl Spare {
    /// Sets what the structure holds to `bytes`; false, holding nothing, when the pool refused
    /// them or took the bytes back since the last call: the structure must let them go.
    pub(super) fn set(&mut self, bytes: u64) -> bool {
        let meter = Arc::clone(&self.meter);
        let mut spared = meter.spare.lock().expect("the meter's spare");
        if spared.taken != self.taken {
            // `take_spare` gave the bytes back to the pool; the figures are this holding's.
            self.taken = spared.taken;
            meter.held[self.part as usize].fetch_sub(self.bytes, Ordering::Relaxed);
            self.bytes = 0;
            return bytes == 0;
        }
        let after = spared.bytes - self.bytes + bytes;
        let fits = bytes <= self.bytes
            || (!meter.over() && spared.charge.as_mut().is_none_or(|c| c.hold_to(after)));
        let bytes = if fits { bytes } else { 0 };
        let i = self.part as usize;
        if bytes >= self.bytes {
            let held = meter.held[i].fetch_add(bytes - self.bytes, Ordering::Relaxed);
            meter.peak[i].fetch_max(held + bytes - self.bytes, Ordering::Relaxed);
        } else {
            meter.held[i].fetch_sub(self.bytes - bytes, Ordering::Relaxed);
        }
        spared.bytes = spared.bytes - self.bytes + bytes;
        let now = spared.bytes;
        if let Some(charge) = spared.charge.as_mut() {
            charge.shrink_to(now);
        }
        self.bytes = bytes;
        fits
    }
}

impl Drop for Spare {
    fn drop(&mut self) {
        self.set(0);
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
