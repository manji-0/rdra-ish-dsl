//! What a cached quotient keeps for the lift of a trace (`lift.rs`): enough to name the class
//! of a state of S without exploring and partitioning S again.
//!
//! A run's `Basis` lives as long as the cache's entry, which is charged for it: a reduction
//! made from its classes holds it weakly (`Kept`). A lift that finds it gone, or that finds the
//! run of S no longer held, explores S again; the path it finds is the same. The basis of a
//! symbolic S takes nothing until a lift asks, so the reduction holds it, and every lift of a
//! reduction made from the same classes shares one partition.

use std::sync::{Arc, OnceLock, Weak};

use super::extended::Extended;
use super::partition::key_cells;
use crate::lifecycle::explore::{Caps, ComponentRun};
use crate::lifecycle::symbolic::{self, partition::SymPartition};
use crate::lifecycle::TransitionSystem;

/// Where the class of a state of S comes from.
pub(super) enum Basis {
    /// The complete run of S the classes were read off, while the cache holds it, and the
    /// class of each of its states.
    Run {
        run: Weak<ComponentRun>,
        class: Arc<Vec<u32>>,
    },
    /// The classes were read off the engine's set. The first lift that asks computes its
    /// partition again; `None` when the engine then gave up.
    Set(OnceLock<Option<Box<SymPartition>>>),
}

impl Basis {
    pub(super) fn set() -> Self {
        Basis::Set(OnceLock::new())
    }

    /// The bytes it takes from the start, for the cache's charge. A partition computed for a
    /// lift is not counted, as no run of a lift is.
    pub(super) fn bytes(&self) -> u64 {
        match self {
            Basis::Run { class, .. } => std::mem::size_of_val(class.as_slice()) as u64,
            Basis::Set(_) => 0,
        }
    }
}

/// The symbolic partition of `sub`, the extended sub-lifecycle under its own reduction, in
/// `held`, computed on the first call.
pub(super) fn partition_of<'a>(
    held: &'a OnceLock<Option<Box<SymPartition>>>,
    ext: &Extended,
    sub: &TransitionSystem,
) -> Option<&'a SymPartition> {
    held.get_or_init(|| {
        let most = (0, u128::MAX, usize::MAX);
        let caps = Caps::new(usize::MAX, usize::MAX);
        let cells = key_cells(ext, sub);
        symbolic::s_partition_within(sub, &cells, &ext.rise, most, caps, false)
            .ok()
            .map(Box::new)
    })
    .as_deref()
}

/// A reduction's hold on the basis of its classes. Reductions are compared by what they reduce
/// to, which a basis has no part in.
#[derive(Clone)]
pub(super) enum Kept {
    Held(Arc<Basis>),
    Lent(Weak<Basis>),
}

impl Kept {
    pub(super) fn of(basis: Option<&Arc<Basis>>) -> Self {
        match basis {
            Some(basis) if matches!(**basis, Basis::Set(_)) => Kept::Held(Arc::clone(basis)),
            Some(basis) => Kept::Lent(Arc::downgrade(basis)),
            None => Kept::Lent(Weak::new()),
        }
    }

    pub(super) fn get(&self) -> Option<Arc<Basis>> {
        match self {
            Kept::Held(basis) => Some(Arc::clone(basis)),
            Kept::Lent(basis) => basis.upgrade(),
        }
    }
}

impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Kept {}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}
