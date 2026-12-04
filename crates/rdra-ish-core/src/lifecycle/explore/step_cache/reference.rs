//! The twin of a step cache hit (`step_cache.rs`, #709): the action's moves generated afresh,
//! uncached, as a run without the cache generates them (`TransitionSystem::each_step`).

use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;

use super::super::plan::Masks;

/// Panics, naming the action and the state, unless the moves of `act` from `s` that the
/// cache holds (`moves`) are those its uncached generation hands on: the same params and the
/// same successor, move by move, in the same order.
pub(in super::super) fn check_hit(
    ts: &TransitionSystem,
    act: ActId,
    masks: &mut Masks,
    s: &StateSlice,
    scratch: &mut State,
    moves: &[u8],
) {
    let action = &ts.actions()[act.index()];
    let mut fresh: Vec<(Box<[u8]>, State)> = Vec::new();
    ts.each_step(act, masks, s, scratch, None, |_, params, next| {
        fresh.push((params.into(), next.clone()))
    });
    let mut cached: Vec<(Box<[u8]>, State)> = Vec::new();
    super::each_cached(moves, action.params.len(), s, scratch, |params, next| {
        cached.push((params.into(), next.clone()))
    });
    assert!(
        cached == fresh,
        "shadow: step_cache({}) in state {:?}: cached {cached:?}, uncached {fresh:?}",
        action.name,
        &s.0
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::StepCache);
}
