//! The reference twin of `first_breaks` (`explored.rs`): each formula of the kept set read on
//! every state of the run, up to the limit, until one breaks it. A `shadow` build holds every
//! call to it.

use super::{violation, Break, OnRun, Reached};

/// Panics when `got`, the states read and each formula's first break, is not what reading every
/// state finds.
pub(super) fn check(run: &Reached, formulas: &[OnRun], limit: usize, got: (usize, &[Break])) {
    let want: Vec<Break> = (formulas.iter())
        .map(|(_, binders, body, all_rows)| {
            (run.states.iter().take(limit).enumerate()).find_map(|(at, s)| {
                violation(&run.system, binders, body, &s, *all_rows).map(|rows| (at, rows))
            })
        })
        .collect();
    let states = run.states.len().min(limit);
    assert!(
        got == (states, &want[..]),
        "shadow: kept_faults on {states} states: found {got:?}, reference {want:?}"
    );
    crate::shadow::compared(crate::shadow::Twin::KeptFaults);
}
