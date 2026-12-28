//! The reference twin of `TransitionSystem::some_successor`: the guard read on every successor of
//! the step, each choice at each of its values, as the scans read it before they left out the
//! choices the guard does not read. A `shadow` build holds every scan of a step of up to `LISTED`
//! combinations to it, counted as `read_choices`.

use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::types::{ActId, Guard};
use crate::lifecycle::TransitionSystem;

/// The combinations past which the product is not listed: the memory it took is what the fast
/// side saves.
const LISTED: usize = 1 << 12;

/// Holds `got`, what `some_successor` answered, to the answer over every successor, and panics
/// naming the call when they differ.
pub(super) fn check_some(
    ts: &TransitionSystem,
    act: ActId,
    params: &[u8],
    s: &StateSlice,
    guard: &Guard,
    holds: bool,
    got: bool,
) {
    let action = &ts.actions[act.index()];
    if action.choices().is_none_or(|n| n > LISTED) {
        return;
    }
    let want = ts.successors(act, params, s).iter().any(|next| {
        let mut env = Env {
            next: Some(next),
            ..Env::new(params)
        };
        ts.eval(&guard.pred, s, &mut env) == holds
    });
    assert!(
        got == want,
        "shadow: some_successor({}, {:?}, {holds}): by the choices read {got}, reference {want}",
        action.name,
        guard.pred
    );
    crate::shadow::compared(crate::shadow::Twin::ReadChoices);
}
