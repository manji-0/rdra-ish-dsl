//! What a cached quotient keeps for the lift of a trace (`lift.rs`): enough to name the class
//! of a state of S without exploring and partitioning S again.
//!
//! While the cache holds the run of S, a lift walks its graph. When the cache goes, before the
//! runs of the safety and property passes, it leaves the states of each such run with its
//! `Basis`, in the bytes `STATES_KEPT` allows, and drops the edges: a lift then generates the
//! moves and looks each state up. A lift that finds neither explores S again. The path it finds
//! is the same each way. The basis of a symbolic S takes nothing until a lift asks. Every lift
//! of a reduction made from the same classes shares one basis.

use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use super::extended::Extended;
use super::partition::key_cells;
use crate::lifecycle::explore::{Caps, ComponentRun, Lookup, States};
use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::symbolic::{self, partition::SymPartition};
use crate::lifecycle::TransitionSystem;

/// The part of the command's memory the states left with the bases may take, one
/// `STATES_KEPT`th: no pool counts them, as none counts the tables of a reduction.
const STATES_KEPT: u64 = 64;

/// The complete run of S the classes were read off, as much of it as is left.
#[derive(Clone)]
pub(super) enum OfRun {
    /// The run, while the cache holds it, and the class of each of its states.
    Graph(Weak<ComponentRun>, Arc<Vec<u32>>),
    States(Arc<ClassOf>),
    Gone,
}

/// The states of S and the class of each.
pub(super) struct ClassOf {
    stored: Arc<Stored>,
    class: Arc<Vec<u32>>,
}

struct Stored {
    states: States,
    /// Made by the first lift that asks.
    lookup: OnceLock<Lookup>,
}

impl ClassOf {
    /// The class of `s`, and `None` for a state S does not reach.
    pub(super) fn of(&self, s: &StateSlice) -> Option<u32> {
        let Stored { states, lookup } = &*self.stored;
        let lookup = lookup.get_or_init(|| Lookup::of(states));
        lookup.find(states, s).map(|i| self.class[i])
    }
}

/// Where the class of a state of S comes from.
pub(super) enum Basis {
    Run(Mutex<OfRun>),
    /// The classes were read off the engine's set. The first lift that asks computes its
    /// partition again; `None` when the engine then gave up.
    Set(OnceLock<Option<Box<SymPartition>>>),
}

impl Basis {
    pub(super) fn run(run: &Arc<ComponentRun>, class: Vec<u32>) -> Self {
        Basis::Run(Mutex::new(OfRun::Graph(
            Arc::downgrade(run),
            Arc::new(class),
        )))
    }

    pub(super) fn set() -> Self {
        Basis::Set(OnceLock::new())
    }

    /// The bytes it takes from the start, for the cache's charge. A partition computed for a
    /// lift is not counted, as no run of a lift is.
    pub(super) fn bytes(&self) -> u64 {
        match self {
            Basis::Run(of) => match &*lock(of) {
                OfRun::Graph(_, class) => std::mem::size_of_val(class.as_slice()) as u64,
                OfRun::States(_) | OfRun::Gone => 0,
            },
            Basis::Set(_) => 0,
        }
    }

    /// Drops what a run left: no cache holds the classes, so none holds the run for them.
    pub(super) fn forget_run(&self) {
        if let Basis::Run(of) = self {
            *lock(of) = OfRun::Gone;
        }
    }
}

pub(super) fn lock(of: &Mutex<OfRun>) -> std::sync::MutexGuard<'_, OfRun> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Leaves the states of `runs`, the runs a cache held, with those of `bases` whose classes
/// were read off them and that a reduction still holds, while `STATES_KEPT` allows; every
/// other basis of a run is `Gone`.
pub(super) fn leave_states(bases: Vec<Arc<Basis>>, runs: Vec<Arc<ComponentRun>>) {
    let mut of_run: Vec<(Arc<ComponentRun>, Vec<Arc<Basis>>)> =
        runs.into_iter().map(|run| (run, Vec::new())).collect();
    for basis in bases {
        let Basis::Run(of) = &*basis else { continue };
        let mut of = lock(of);
        let OfRun::Graph(run, _) = &*of else { continue };
        let at = (of_run.iter()).position(|(r, _)| std::ptr::eq(Arc::as_ptr(r), run.as_ptr()));
        match at {
            // The cache's own hold is one, and this one.
            Some(at) if Arc::strong_count(&basis) > 1 => {
                drop(of);
                of_run[at].1.push(basis);
            }
            _ => *of = OfRun::Gone,
        }
    }
    let mut kept = 0u64;
    for (run, bases) in of_run {
        let room = run
            .pool()
            .map_or(u64::MAX, |p| p.root().room() / STATES_KEPT);
        let states = &run.states;
        let bytes =
            (states.len() * (states.packed_width() + bases.len() * size_of::<u32>())) as u64;
        let stored = match !bases.is_empty() && bytes <= room.saturating_sub(kept) {
            true => Arc::try_unwrap(run).ok().map(|run| {
                Arc::new(Stored {
                    states: run.into_states().1,
                    lookup: OnceLock::new(),
                })
            }),
            false => None,
        };
        if stored.is_some() {
            kept += bytes;
        }
        for basis in bases {
            let Basis::Run(of) = &*basis else { continue };
            let mut of = lock(of);
            let OfRun::Graph(_, class) = &*of else {
                continue;
            };
            *of = match &stored {
                Some(stored) => OfRun::States(Arc::new(ClassOf {
                    stored: Arc::clone(stored),
                    class: Arc::clone(class),
                })),
                None => OfRun::Gone,
            };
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
pub(super) struct Kept(Option<Arc<Basis>>);

impl Kept {
    pub(super) fn of(basis: Option<&Arc<Basis>>) -> Self {
        Kept(basis.cloned())
    }

    pub(super) fn get(&self) -> Option<&Basis> {
        self.0.as_deref()
    }
}

#[cfg(test)]
impl Kept {
    /// What is left of the run the classes were read off, by name.
    pub(super) fn left(&self) -> &'static str {
        match self.get() {
            Some(Basis::Run(of)) => match &*lock(of) {
                OfRun::Graph(..) => "graph",
                OfRun::States(_) => "states",
                OfRun::Gone => "gone",
            },
            Some(Basis::Set(_)) => "set",
            None => "none",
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
