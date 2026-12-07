//! The reference twins of the readers (`read.rs`). A `shadow` build holds every call of a
//! reader that has one to it.
//!
//! - `invariants`, the twin of `read::invariants` (#766's follow-up): every invariant read on
//!   one projection of R onto every slot of each var its body reads and of its binders'
//!   existence, as the reader did before it read each binding on its own. Moved here
//!   unchanged.

use crate::lifecycle::explore::Checks;

use super::read::{pred_cells, Reader, Stop, View};

/// Whether a state of R breaks an invariant `checks` reads.
pub(super) fn invariants(v: &View, checks: &Checks) -> Result<(), Stop> {
    let ts = v.ts;
    for (i, inv) in ts.invariants.iter().enumerate() {
        if !checks.reads(&inv.name) {
            continue;
        }
        let cells = pred_cells(ts, &inv.binders, &[&inv.body]);
        for s in v.states(&cells)? {
            if ts.invariant_violation(i, &s).is_some() {
                return Err(Stop::Found(Reader::Invariant));
            }
        }
    }
    Ok(())
}

/// Holds the per-binding reader's verdict, `found`, to `invariants`'; a reference past
/// `ROW_CAP` rows is skipped over its cap.
pub(super) fn invariants_twin(v: &View, checks: &Checks, found: bool) {
    use crate::shadow::{compared, skipped, Skip, Twin};
    let reference = match invariants(v, checks) {
        Ok(()) => false,
        Err(Stop::Found(_)) => true,
        Err(Stop::Wide) => return skipped(Twin::SymbolicInvariants, Skip::OverCap),
    };
    assert!(
        found == reference,
        "shadow: symbolic::read::invariants: the reader per binding found {}, the whole projection {}",
        if found { "a violation" } else { "none" },
        if reference { "one" } else { "none" },
    );
    compared(Twin::SymbolicInvariants);
}
