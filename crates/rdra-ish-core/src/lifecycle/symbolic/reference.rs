//! The reference twins of the readers (`read.rs`). A `shadow` build holds every call of a
//! reader that has one to it.
//!
//! - `invariants`, the twin of `read::invariants` (#766's follow-up): every invariant read on
//!   one projection of R onto every slot of each var its body reads and of its binders'
//!   existence, as the reader did before it read each binding on its own. Moved here
//!   unchanged.
//! - `vacuous_twin`, the twin of `read::vacuous` on a rule: its premises read on one
//!   projection of R onto every slot of the cells they read and of the binders' existence, as
//!   the reader did before it read each premise per binding.

use crate::lifecycle::cone::Target;
use crate::lifecycle::explore::Checks;
use crate::lifecycle::types::Pred;
use crate::lifecycle::TransitionSystem;

use super::read::{pred_cells, Reader, SetRun, Stop, View};

/// Whether a state of R breaks an invariant `checks` reads.
pub(super) fn invariants(v: &View, checks: &Checks) -> Result<(), Stop> {
    let ts = v.ts;
    for (i, inv) in ts.invariants.iter().enumerate() {
        if !checks.reads(&inv.name) {
            continue;
        }
        let cells = pred_cells(ts, &inv.binders, &[&inv.body]);
        for s in v.states(&cells)?.iter() {
            if ts.invariant_violation(i, s).is_some() {
                return Err(Stop::Found(Reader::Invariant));
            }
        }
    }
    Ok(())
}

/// Why a reference that stopped short (`Stop::Wide`) left its call unchecked: the memory pool
/// refused its rows, a limit of the run (`Skip::Stopped`), or it passed `ROW_CAP` with no pool.
fn skip_of(v: &View) -> crate::shadow::Skip {
    match v.over() {
        true => crate::shadow::Skip::Stopped,
        false => crate::shadow::Skip::OverCap,
    }
}

/// Holds the per-binding reader's verdict, `found`, to `invariants`'; a reference past
/// `ROW_CAP` rows is skipped over its cap, and one the memory pool refused stopped
/// (`skip_of`).
pub(super) fn invariants_twin(v: &View, checks: &Checks, found: bool) {
    use crate::shadow::{compared, skipped, Twin};
    let reference = match invariants(v, checks) {
        Ok(()) => false,
        Err(Stop::Found(_)) => true,
        Err(Stop::Wide) => return skipped(Twin::SymbolicInvariants, skip_of(v)),
        Err(Stop::NoTrace) => unreachable!("the reference reads no trace"),
    };
    assert!(
        found == reference,
        "shadow: symbolic::read::invariants: the reader per binding found {}, the whole projection {}",
        if found { "a violation" } else { "none" },
        if reference { "one" } else { "none" },
    );
    compared(Twin::SymbolicInvariants);
}

/// Holds the per-binding vacuity of the rule `name`, target `t` of `whole`, `found`, to its
/// vacuity on one projection of R onto every premise's cells; a projection past `ROW_CAP` rows
/// is skipped over its cap.
pub(super) fn vacuous_twin(
    v: &View,
    checks: &Checks,
    whole: &TransitionSystem,
    t: Target,
    name: &str,
    found: bool,
) {
    use crate::shadow::{compared, skipped, Twin};
    let ts = v.ts;
    let inv = (ts.invariants.iter())
        .find(|x| x.name == name)
        .expect("a rule of the cone");
    let preds: Vec<&Pred> = inv.premises.iter().map(|p| &p.pred).collect();
    let stored = match v.stored(&pred_cells(ts, &inv.binders, &preds)) {
        Ok(stored) => stored.into_inner(),
        Err(_) => return skipped(Twin::SymbolicVacuity, skip_of(v)),
    };
    let reference = whole
        .vacuity(t, &SetRun::whole(v, checks, stored))
        .is_some();
    assert!(
        found == reference,
        "shadow: symbolic::read::vacuous: the rule {name} read per binding is {}, on its whole projection {}",
        if found { "vacuous" } else { "not vacuous" },
        if reference { "vacuous" } else { "not vacuous" },
    );
    compared(Twin::SymbolicVacuity);
}
