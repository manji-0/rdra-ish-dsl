//! The symbolic engine's work budget as `verify` sets it (`--work`, `work` under `[verify]`),
//! and what a cone left undecided after the engine stopped at it says
//! (docs/design/symbolic-engine.md, "The work budget").

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use super::diag::Diag;
use super::explore::MOST_STATES;
use super::targets::{stopped_in, UndecidedWhy};
use super::TransitionSystem;
use crate::memory::MemorySize;

/// How to raise the work budget. Only `verify` has the setting: `check` and `states` run the
/// engine on the cones of rules under the default.
const RAISE: &str = "--work or `work` under [verify] in rdra.toml";

/// A work budget of the symbolic engine, in its units (`symbolic::learn::work`): above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkBudget(NonZeroU64);

impl WorkBudget {
    pub fn units(self) -> u128 {
        self.0.get().into()
    }

    /// This budget's units, or those the engine spends in `secs` seconds when they are fewer: a
    /// unit is about a microsecond (`symbolic/learn.rs::work`). `None` for no second at all.
    pub(super) fn within_secs(units: u128, secs: u64) -> Option<WorkBudget> {
        const UNITS_A_SECOND: u64 = 1_000_000;
        let units = u64::try_from(units).unwrap_or(u64::MAX);
        NonZeroU64::new(units.min(secs.saturating_mul(UNITS_A_SECOND))).map(WorkBudget)
    }

    /// This budget's units, `units` at the most.
    pub(super) fn of_at_most(own: u128, units: u64) -> WorkBudget {
        let units = u64::try_from(own).map_or(units, |own| own.min(units));
        WorkBudget(NonZeroU64::new(units.max(1)).expect("above 0"))
    }

    fn refused(text: impl fmt::Display) -> String {
        format!(
            "`{text}` is not a work budget: a whole number of units above 0, such as 1000000000"
        )
    }
}

impl FromStr for WorkBudget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        s.parse().map(WorkBudget).map_err(|_| Self::refused(s))
    }
}

impl<'de> serde::Deserialize<'de> for WorkBudget {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let units = i64::deserialize(d)?;
        (u64::try_from(units).ok().and_then(NonZeroU64::new))
            .map(WorkBudget)
            .ok_or_else(|| serde::de::Error::custom(Self::refused(units)))
    }
}

/// The symbolic engine's stop at its work budget on a cone, which explicit BFS then runs
/// (`TransitionSystem::run_after_engine`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverWork {
    /// The budget, in units.
    pub units: u128,
    /// The most states the engine counted of the cone, each of them reachable: a lower bound
    /// of what an explicit run would store.
    pub seen: u128,
    /// The cost guard had stopped the engine before, and an explicit run under `guard_capped`
    /// had stopped there too (`ComponentRun::past_room`).
    pub tried: bool,
}

impl OverWork {
    /// This stop, after an explicit run of the cone under `guard_capped` stopped there when
    /// `past`: the run after it goes no further.
    pub fn after_capped(self, past: bool) -> OverWork {
        OverWork {
            tried: self.tried || past,
            ..self
        }
    }
}

/// Where the symbolic engine stopped on a cone it left to explicit BFS, when more work or more
/// memory may decide it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineStop {
    /// Its stop at its work budget.
    pub work: Option<OverWork>,
    /// Its last run stopped at the memory limit.
    pub memory: bool,
}

impl EngineStop {
    /// This stop, after an explicit run of the cone under `guard_capped` (`OverWork::after_capped`).
    pub fn after_capped(self, past: bool) -> EngineStop {
        EngineStop {
            work: self.work.map(|w| w.after_capped(past)),
            ..self
        }
    }
}

/// The engine's stop a run came after (`ComponentRun::work_stop`).
#[derive(Clone, Copy, Debug)]
pub(super) struct After {
    pub(super) units: u128,
    /// The states the run stored when the caps of a cone explicit BFS cannot finish stopped it
    /// (`guard_capped`); `None` when it ran under its own caps, or they stopped it.
    pub(super) capped: Option<usize>,
}

/// Why a cone is not decided when the symbolic engine stopped at its work budget on it, or on
/// the sub-lifecycle that would have reduced it: the budget, and where explicit BFS stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkStop {
    /// The budget, in units.
    pub units: u128,
    pub bfs: BfsStop,
}

/// Where explicit BFS stopped on a cone the engine left to it at the work budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BfsStop {
    /// At the memory limit; the str says how to raise it.
    Memory(MemorySize, &'static str),
    /// At the most states one run numbers (`MOST_STATES`).
    Numbers(usize),
    /// After this many states, under the caps of a cone it cannot finish: the engine had
    /// counted more states than explicit BFS runs to the end (`symbolic::Room::most_states`).
    CannotFinish(usize),
}

impl WorkStop {
    /// Why a run of `system` with `diags` stopped, when `engine`, the engine's stop at its
    /// budget on it, or its sub-lifecycle's (`TransitionSystem::s_over_work`) is a reason.
    /// A run `--max-states` stopped has its own: the set holds more states than the cap, so
    /// the engine would stop there under any budget.
    pub(super) fn of(
        engine: Option<After>,
        system: &TransitionSystem,
        diags: &[Diag],
    ) -> Option<WorkStop> {
        if let Some(After {
            units,
            capped: Some(states),
        }) = engine
        {
            let bfs = BfsStop::CannotFinish(states);
            return Some(WorkStop { units, bfs });
        }
        let units = engine.map(|e| e.units).or(system.s_over_work())?;
        let bfs = match stopped_in(diags)? {
            UndecidedWhy::MemoryCap(limit, raise) => BfsStop::Memory(limit, raise),
            UndecidedWhy::StateCap(at) if at >= MOST_STATES => BfsStop::Numbers(at),
            _ => return None,
        };
        Some(WorkStop { units, bfs })
    }

    /// Whether explicit BFS stopped under the caps of a cone it cannot finish.
    pub fn cannot_finish(&self) -> bool {
        matches!(self.bfs, BfsStop::CannotFinish(_))
    }

    /// The budget it stopped at, and how to raise it.
    pub fn budget(&self) -> String {
        format!("{} units; raise it with {RAISE}", self.units)
    }
}

/// `the symbolic engine stopped at its work budget (...), and explicit BFS at ...`.
impl fmt::Display for WorkStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the symbolic engine stopped at its work budget ({}), and explicit BFS at ",
            self.budget()
        )?;
        match self.bfs {
            BfsStop::Memory(limit, raise) => {
                write!(f, "the memory limit ({limit}; raise it with {raise})")
            }
            BfsStop::Numbers(at) => write!(f, "{at} states, the most one run numbers"),
            BfsStop::CannotFinish(at) => {
                write!(f, "{at} states, as it cannot finish the cone")
            }
        }
    }
}

/// The work budget the engine stopped at on the sub-lifecycle of a cone that runs unreduced
/// for it. A note for the message of a run that stops, not part of the system: two systems that
/// differ in it alone are equal.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SOverWork(pub(super) Option<u128>);

impl PartialEq for SOverWork {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for SOverWork {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_budget_is_a_whole_number_above_0() {
        assert_eq!("7".parse::<WorkBudget>().map(WorkBudget::units), Ok(7));
        for bad in ["0", "-1", "", "1e9", "lots", "1GiB", "18446744073709551616"] {
            let err = bad.parse::<WorkBudget>().unwrap_err();
            assert!(
                err.contains(&format!("`{bad}` is not a work budget")),
                "{err}"
            );
        }
    }
}
