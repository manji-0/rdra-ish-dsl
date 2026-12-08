//! The reference twins of `observe`'s two shortcuts (#251, #275), as `observe` read a
//! written slot before them. Under the `shadow` feature each shortcut is held to its twin.

use std::collections::BTreeSet;

use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::types::{EntId, Value};
use crate::lifecycle::TransitionSystem;

use super::EntityView;

/// The pattern id of `e`'s `slot` in `s`, looked up afresh: what `source` keeps for the
/// edges after the first from one state.
pub(super) fn source(
    ts: &TransitionSystem,
    view: &EntityView,
    s: &StateSlice,
    e: EntId,
    slot: usize,
) -> Option<usize> {
    view.id(&ts.pattern_key(s, e, slot))
}

/// The pattern ids of `e`'s `slot` before and after a move that leaves it present, as
/// `observe` read them on every such edge. Where the two are equal the edge recorded
/// nothing, which is what the skip of a row whose columns are unchanged assumes.
pub(super) fn row_ids(
    ts: &TransitionSystem,
    view: &EntityView,
    s: &StateSlice,
    s2: &StateSlice,
    e: EntId,
    slot: usize,
) -> (Option<usize>, Option<usize>) {
    (
        view.id(&ts.pattern_key(s, e, slot)),
        view.id(&ts.pattern_key(s2, e, slot)),
    )
}

/// Holds `got`, a chunk expanded into the buffers of one read before (`Scratch::spare`), to
/// `fresh`, the same chunk expanded into new buffers, as `expand` did before it reused them:
/// every move, successor, canonical form, permutation, end and probe alike.
pub(super) fn check_recycled(got: &super::Expanded, fresh: &super::Expanded) {
    let (a, b) = (&got.moves, &fresh.moves);
    let same = a.acts == b.acts
        && a.params == b.params
        && a.param_ends == b.param_ends
        && a.next == b.next
        && a.canon == b.canon
        && a.found == b.found
        && a.perm == b.perm
        && (a.width, a.perm_width) == (b.width, b.perm_width)
        && got.ends == fresh.ends
        && got.probes.same(&fresh.probes);
    assert!(
        same,
        "shadow: expand into reused buffers: {} moves, ends {:?}; into fresh ones: {} moves, ends {:?}",
        a.len(),
        got.ends,
        b.len(),
        fresh.ends
    );
    crate::shadow::compared(crate::shadow::Twin::Recycled);
}

/// The open rules of `rules` that `s` violates, each evaluated: what the admission check
/// found before it skipped a rule whose read cells the step left as they were (#710). As the
/// run reports one violation per name, a rule whose name an earlier one here took is left out.
pub(super) fn violated_rules(
    ts: &TransitionSystem,
    rules: &[usize],
    violated: &super::Violated,
    s: &StateSlice,
) -> Vec<usize> {
    let mut names: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for &i in rules {
        let name = ts.invariants[i].name.as_str();
        if violated.has(i) || names.contains(&name) {
            continue;
        }
        if ts.invariant_violation(i, s).is_some() {
            names.push(name);
            out.push(i);
        }
    }
    out
}

/// Per variable of `ts`, in `var_ids` order, how many distinct values its slots hold across
/// `states`, read as `Bfs::growth` read them before `reached_values`: var by var, each state
/// unpacked anew, the values gathered in a set.
pub(super) fn reached_values(ts: &TransitionSystem, states: &super::States) -> Vec<usize> {
    ts.var_ids()
        .map(|v| {
            let slots = ts.slots_of(&ts.var(v).kind);
            let reached: BTreeSet<Value> = states
                .iter()
                .flat_map(|s| (0..slots).map(move |slot| s.get(ts, v, slot)))
                .collect();
            reached.len()
        })
        .collect()
}
