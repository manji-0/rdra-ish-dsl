//! The reference twin of the closure check's move buffers (`closure.rs`): the moves from a
//! stored state as `moves_from` returned them before, each in a `Move` of its own with its
//! params and successor allocated. A `shadow` build holds every `moves_from` call to it.

use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;

use super::super::{Move, Moves};

/// Panics, naming the call, when `got`, the moves `moves_from` wrote for `s`, are not the
/// moves `moves_from` below returns, in the same order.
pub(super) fn check_moves(ts: &TransitionSystem, s: &StateSlice, got: &Moves) {
    let want = moves_from(ts, s);
    let same = got.len() == want.len()
        && (want.iter().enumerate()).all(|(i, m)| {
            let (act, params, next) = got.get(i);
            act == m.act && *params == *m.params && *next == *m.next.0
        });
    assert!(
        same,
        "shadow: closure moves_from({:?}): {} moves, reference {}",
        &s.0,
        got.len(),
        want.len()
    );
    crate::shadow::compared(crate::shadow::Twin::ClosureMoves);
}

/// The moves from `s` the closure check read, as it read them before. On an unreduced system,
/// as D13 states them: every binding `bindings` lists whose pre-state guards hold, each
/// successor `successors` gives it whose post-state guards hold, each guard read by `eval`,
/// not through the guard plans. On a reduced one, the reduced step BFS takes (`moves`), whose
/// class moves have no such statement.
fn moves_from(ts: &TransitionSystem, s: &StateSlice) -> Vec<Move> {
    if ts.reduction().is_some() {
        return ts.moves(s).collect();
    }
    let mut out = Vec::new();
    for (ai, action) in ts.actions().iter().enumerate() {
        let act = ActId::at(ai);
        for params in ts.bindings(action, s) {
            if !ts.pre_guards_hold(action, s, &params) {
                continue;
            }
            for next in ts.successors(act, &params, s) {
                let mut env = Env {
                    next: Some(&next),
                    ..Env::new(&params)
                };
                let posts = (action.guards.iter())
                    .filter(|g| g.reads_successor())
                    .all(|g| ts.eval(&g.pred, s, &mut env));
                if posts {
                    out.push(Move {
                        act,
                        params: params.clone().into_boxed_slice(),
                        next,
                    });
                }
            }
        }
    }
    out
}
