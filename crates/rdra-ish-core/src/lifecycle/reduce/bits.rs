//! The input bits of a reduction read from tables. A bit group's bits are a function of the
//! cells its folds read (`Fold::reads`), a handful of small domains, and every reduced step
//! reads them of its state and of each successor of an action that may change them
//! (`moves_of_into`). So each group keeps the bits of every value those cells take, worked out
//! by `Fold::holds` the first time a state holds that value.
//!
//! An entry is a function of its index alone, so two threads that fill one write the same
//! word, and a reader sees that word or none. The tables hang off the system as its plans do
//! (`explore::Plans`): a clone, which may be edited, starts without them.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;

use crate::lifecycle::cone::VarSet;
use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::TransitionSystem;

use super::{Fold, Reduction};

/// The most entries of a group's table, 8 bytes each. A group with more is evaluated.
const MOST: usize = 1 << 18;
/// The mark of an entry worked out; the bits lie below it.
const KNOWN: u64 = 1 << 63;

/// A system's tables, one per bit group of its reduction in order, built at the first read.
#[derive(Default)]
pub(crate) struct BitTables(OnceLock<Box<[Option<Table>]>>);

/// A clone starts empty: it may be edited before it is read.
impl Clone for BitTables {
    fn clone(&self) -> Self {
        BitTables::default()
    }
}

/// The tables are a function of the system and its reduction, which their owner compares.
impl PartialEq for BitTables {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for BitTables {}

impl std::fmt::Debug for BitTables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BitTables")
    }
}

struct Table {
    /// Each cell the group's folds read: its place in the state, how many values it takes,
    /// and what one step of its value adds to the index.
    cells: Box<[(usize, usize, usize)]>,
    entries: Box<[AtomicU64]>,
}

impl Table {
    /// The table of `group` in `ts`; `None` past `MOST` entries or 63 slots.
    fn of(ts: &TransitionSystem, group: &[Fold]) -> Option<Table> {
        if slots(ts, group) >= 63 {
            return None;
        }
        let vars: VarSet = group.iter().flat_map(|f| f.reads(ts)).collect();
        let mut cells = Vec::new();
        let mut count = 1usize;
        for v in vars {
            let decl = ts.var(v);
            let size = decl.domain.size(ts).max(1);
            for slot in 0..ts.slots_of(&decl.kind) {
                cells.push((ts.offset(v) + slot, size, count));
                count = count.checked_mul(size).filter(|&n| n <= MOST)?;
            }
        }
        Some(Table {
            cells: cells.into(),
            entries: (0..count).map(|_| AtomicU64::new(0)).collect(),
        })
    }

    /// The entry of `s`; `None` when a cell holds a value outside its domain.
    #[inline]
    fn entry(&self, s: &StateSlice) -> Option<&AtomicU64> {
        let mut at = 0;
        for &(cell, size, step) in &self.cells {
            let value = usize::from(s.0[cell]);
            if value >= size {
                return None;
            }
            at += value * step;
        }
        self.entries.get(at)
    }
}

/// The slots of the group's key: one bit each.
fn slots(ts: &TransitionSystem, group: &[Fold]) -> usize {
    ts.slots(group[0].key_entity(ts))
}

/// The group's bits in `s`, bit `c` for slot `c`, by evaluating its folds.
fn evaluated(ts: &TransitionSystem, group: &[Fold], s: &StateSlice) -> u64 {
    (0..slots(ts, group)).fold(0, |bits, c| {
        bits | u64::from(group.iter().any(|f| f.holds(ts, s, id8(c)))) << c
    })
}

impl Reduction {
    /// Appends the input bits of a state to `out`: per bit group and slot of its key, whether
    /// some fold of the group holds there.
    pub(super) fn push_bits(&self, ts: &TransitionSystem, s: &StateSlice, out: &mut Vec<u8>) {
        if self.bits.is_empty() {
            return;
        }
        // The tables are of the system's own reduction.
        let own = ts.reduction().is_some_and(|r| std::ptr::eq(r, self));
        let tables = own.then(|| {
            (ts.bit_tables.0).get_or_init(|| self.bits.iter().map(|g| Table::of(ts, g)).collect())
        });
        for (g, group) in self.bits.iter().enumerate() {
            let entry = tables.and_then(|t| t[g].as_ref()).and_then(|t| t.entry(s));
            let Some(entry) = entry else {
                for c in 0..id8(slots(ts, group)) {
                    out.push(u8::from(group.iter().any(|f| f.holds(ts, s, c))));
                }
                continue;
            };
            let mut bits = entry.load(Relaxed);
            if bits == 0 {
                bits = evaluated(ts, group, s) | KNOWN;
                entry.store(bits, Relaxed);
            }
            #[cfg(feature = "shadow")]
            {
                let want = evaluated(ts, group, s) | KNOWN;
                assert!(
                    bits == want,
                    "shadow: Reduction::push_bits({:?}): group {g} table {bits:b}, evaluated {want:b}",
                    &s.0
                );
                crate::shadow::compared(crate::shadow::Twin::BitTable);
            }
            for c in 0..slots(ts, group) {
                out.push(u8::from(bits >> c & 1 == 1));
            }
        }
    }
}
