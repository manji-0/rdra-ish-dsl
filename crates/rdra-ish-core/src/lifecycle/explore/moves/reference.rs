//! The reference twins of the move generator's enabled bindings. A build with debug
//! assertions or the `shadow` feature holds every `each_enabled` call to both.
//!
//! - `each_planned` (#253, #296), the twin of `each_masked` (#713): each action's param
//!   masks computed for that action alone, as the generator did before the masks were
//!   shared across actions. Moved here unchanged.
//! - `enabled_bindings` (#253, #275), the twin of `each_planned`: the enabled bindings as
//!   their definition states them, every binding `bindings` lists whose pre-state guards
//!   hold, each guard read by `eval`.

use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::types::Action;
use crate::lifecycle::TransitionSystem;

use super::super::plan::{Plan, MASK_PARAMS};
use super::lowest;

/// `TransitionSystem::each_planned`, as the twin's entry point.
pub(super) fn each_planned(
    ts: &TransitionSystem,
    action: &Action,
    plan: &Plan,
    state: &StateSlice,
    found: impl FnMut(&[u8]),
) {
    ts.each_planned(action, plan, state, found);
}

impl TransitionSystem {
    /// `each_enabled` as `plan` reads the guards: a slot that fails its param's row tests is
    /// no candidate, and a candidate is enabled when the rest of the pre-state guards hold.
    /// The row tests are conjuncts of the guards that read that slot alone, so dropping the
    /// slot drops only bindings the guards reject, and the rest keep their order. It walks the
    /// choices in buffers on the stack, so a state where the action cannot run costs no
    /// allocation. Each param's candidates are one mask (`ParamSlots`), so an action that
    /// cannot run is turned down after a few byte compares, with nothing to clear first.
    pub(in super::super) fn each_planned(
        &self,
        action: &Action,
        plan: &Plan,
        state: &StateSlice,
        mut found: impl FnMut(&[u8]),
    ) {
        let Some(slots) = plan.params.as_deref() else {
            for params in self.bindings(action, state) {
                if self.pre_guards_hold(action, state, &params) {
                    found(&params);
                }
            }
            return;
        };
        let count = slots.len();
        // Per param: its candidate slots, bit `s` for slot `s`.
        let mut masks = [0u64; MASK_PARAMS];
        for (i, (p, mask)) in slots.iter().zip(&mut masks).enumerate() {
            *mask = plan.row_mask(i, state, p.candidates(state));
            if *mask == 0 {
                return;
            }
        }
        let masks = &masks[..count];
        let mut params = [0u8; MASK_PARAMS];
        for (param, mask) in params.iter_mut().zip(masks) {
            *param = lowest(*mask);
        }
        loop {
            if self.rest_holds(plan, state, &params[..count]) {
                found(&params[..count]);
            }
            // The last param varies fastest, as `bindings` lists them.
            let mut i = count;
            loop {
                if i == 0 {
                    return;
                }
                i -= 1;
                let above = masks[i] & (u64::MAX << params[i] << 1);
                if above != 0 {
                    params[i] = lowest(above);
                    break;
                }
                params[i] = lowest(masks[i]);
            }
        }
    }
}

/// The bindings of `action` in `state` whose pre-guards hold, in `bindings` order.
pub(super) fn enabled_bindings(
    ts: &TransitionSystem,
    action: &Action,
    state: &StateSlice,
) -> Vec<Box<[u8]>> {
    ts.bindings(action, state)
        .into_iter()
        .filter(|params| ts.pre_guards_hold(action, state, params))
        .map(Vec::into_boxed_slice)
        .collect()
}
