//! The reference twin of `Successor::fork` (#296): the successors of a fork as `fork` built
//! them before it made them in place, each combination of the forks' values cloned into a
//! state of its own, the first fork's values varying slowest, and every guard read on the whole
//! successor. A `shadow` build holds every fork to it, counted as `fork`.

use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::types::{Action, Value};
use crate::lifecycle::TransitionSystem;

use super::{Fork, Values};

/// The values of `values`, read off the action as `each_successor` read them before: the `to`
/// of each arm from the slot's value, or each listed value.
fn read(values: Values<'_>) -> Vec<Value> {
    match values {
        Values::Arms { arms, from } => (arms.iter())
            .filter(|arm| arm.from == from)
            .map(|arm| arm.to)
            .collect(),
        Values::Listed(values) => values.iter().map(|c| c.value).collect(),
        #[cfg(test)]
        Values::Raw(values) => values.to_vec(),
    }
}

/// The successors of `base` under `forks` of which each of the `guards` guards holds by `admits`,
/// in the order `fork` hands them on.
pub(super) fn forked(
    ts: &TransitionSystem,
    base: &State,
    forks: &[Fork<'_>],
    guards: usize,
    admits: &impl Fn(usize, &StateSlice) -> bool,
) -> Vec<State> {
    let mut out = vec![base.clone()];
    for fork in forks {
        let cell = ts.offset(fork.var) + fork.slot;
        let values = read(fork.values);
        out = out
            .into_iter()
            .flat_map(|st| {
                values.iter().map(move |v| {
                    let mut st = st.clone();
                    st.0[cell] = v.0;
                    st
                })
            })
            .collect();
    }
    out.retain(|next| (0..guards).all(|g| admits(g, next)));
    out
}

/// Holds `got`, the successors `fork` handed on in place for a step of `action`, to `want`,
/// what `forked` builds, and panics naming the call when they differ.
pub(super) fn check_forked(action: &Action, got: &[State], want: &[State]) {
    assert!(
        got == want,
        "shadow: Successor::fork({}): in place {:?}, reference {:?}",
        action.name,
        got.iter().map(|s| &s.0).collect::<Vec<_>>(),
        want.iter().map(|s| &s.0).collect::<Vec<_>>()
    );
    crate::shadow::compared(crate::shadow::Twin::Fork);
}
