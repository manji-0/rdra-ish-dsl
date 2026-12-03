//! The reference twin of `Successor::fork` (#296): the successors of a fork as `fork` built
//! them before it made them in place, each combination of the forks' values cloned into a
//! state of its own, the first fork's values varying slowest. A `shadow` build holds every
//! fork to it, counted as `fork`.

use crate::lifecycle::expr::State;
use crate::lifecycle::types::Action;

use super::Fork;

/// The successors of `base` under `forks`, whose cells are `at`'s first fields, in the order
/// `fork` hands them on.
pub(super) fn forked(base: &State, forks: &[Fork<'_>], at: &[(usize, usize)]) -> Vec<State> {
    let mut out = vec![base.clone()];
    for (fork, &(cell, _)) in forks.iter().zip(at) {
        let values: Vec<_> = fork.values.iter().collect();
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
