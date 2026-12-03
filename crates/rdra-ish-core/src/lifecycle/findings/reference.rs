//! The reference twin of `first_stuck` (`findings.rs`): the stuck instances of an entity's
//! open states as `deadlocks` found them before, every cell read from the packed rows, per
//! edge (`can_leave`) and per state, and the states that can leave held for every column
//! and slot at once (`leave_columns`). A `shadow` build holds every `first_stuck` call to it.

use super::ExitArm;
use crate::lifecycle::explore::{Adjacency, Graph};
use crate::lifecycle::types::{EntId, Value, VarId};
use crate::lifecycle::TransitionSystem;

/// Panics, naming the call, when `got`, what `first_stuck` found on `open`, is not what
/// `first_stuck` below finds.
pub(super) fn check_first_stuck(
    ts: &TransitionSystem,
    e: EntId,
    open: &[(VarId, Value, Vec<ExitArm>)],
    g: &Graph,
    adjacency: &Adjacency,
    got: &[Option<(usize, usize)>],
) {
    let want = first_stuck(ts, e, open, g, adjacency);
    assert!(
        got == want,
        "shadow: first_stuck({e:?}) on {} states: found {got:?}, reference {want:?}",
        g.states.len()
    );
    crate::shadow::compared(crate::shadow::Twin::FirstStuck);
}

/// `deadlocks`' scan for the first stuck `(at, k)` of each entry of `open`, as it was.
fn first_stuck(
    ts: &TransitionSystem,
    e: EntId,
    open: &[(VarId, Value, Vec<ExitArm>)],
    g: &Graph,
    adjacency: &Adjacency,
) -> Vec<Option<(usize, usize)>> {
    let n = g.states.len();
    // Each cell read from the packed states alone.
    let exists = ts.offset(ts.entity(e).exists);
    let present = |at: usize, k: usize| g.states.cell(at, exists + k) == Value::PRESENT.0;
    let mut out = Vec::new();
    let columns = ts.leave_columns(e, open, g, adjacency);
    for &(var, value, _) in open {
        let (_, leave) = columns.iter().find(|(v, _)| *v == var).expect("a column");
        let stuck = |at: usize, k: usize| {
            present(at, k) && g.states.cell(at, ts.offset(var) + k) == value.0 && !leave[k][at]
        };
        let first = (0..ts.slots(e))
            .filter_map(|k| (0..n).find(|&at| stuck(at, k)).map(|at| (at, k)))
            .min();
        out.push(first);
    }
    out
}

impl TransitionSystem {
    /// Per column of `open`, in the order they first appear, and per slot `k` of `e`: which
    /// states can leave the column's value at `k` (`can_leave`). The columns and slots are
    /// independent, so they run side by side on the helpers the process has to spare
    /// (`parallel::Helpers`). A `shadow` build holds the result to the one computed a column
    /// and slot after another.
    fn leave_columns(
        &self,
        e: EntId,
        open: &[(VarId, Value, Vec<ExitArm>)],
        g: &Graph,
        adjacency: &Adjacency,
    ) -> Vec<(VarId, Vec<Vec<bool>>)> {
        let mut vars: Vec<VarId> = Vec::new();
        for &(var, _, _) in open {
            if !vars.contains(&var) {
                vars.push(var);
            }
        }
        let slots = self.slots(e);
        let pairs: Vec<(VarId, usize)> = (vars.iter())
            .flat_map(|&var| (0..slots).map(move |k| (var, k)))
            .collect();
        let helpers = crate::parallel::Helpers::take();
        let threads = helpers.count() + 1;
        let mut leave = crate::parallel::in_parallel(pairs, threads, |(var, k)| {
            self.can_leave(e, var, k, g, adjacency)
        })
        .into_iter();
        drop(helpers);
        let columns: Vec<(VarId, Vec<Vec<bool>>)> = (vars.into_iter())
            .map(|var| (var, leave.by_ref().take(slots).collect()))
            .collect();
        #[cfg(feature = "shadow")]
        {
            for (var, column) in &columns {
                for (k, states) in column.iter().enumerate() {
                    assert!(
                        *states == self.can_leave(e, *var, k, g, adjacency),
                        "shadow: leave_columns({e:?}): column {var:?} at slot {k} differs"
                    );
                }
            }
            crate::shadow::compared(crate::shadow::Twin::LeaveColumns);
        }
        columns
    }

    /// Which states have a path that changes `var` at slot `k` of `e` or deletes `k`: the
    /// sources of such edges, and, backwards, every state with `k` present that steps into one.
    pub(crate) fn can_leave(
        &self,
        e: EntId,
        var: VarId,
        k: usize,
        g: &Graph,
        adjacency: &Adjacency,
    ) -> Vec<bool> {
        let mut leave = vec![false; g.states.len()];
        let mut stack = Vec::new();
        // The two cells read, each from the packed states alone.
        let (exists, cell) = (self.offset(self.entity(e).exists) + k, self.offset(var) + k);
        let present = |at: u32| g.states.cell(at as usize, exists) == Value::PRESENT.0;
        // `for_each` folds a run's edges a state at a time (`EdgeIter::fold`).
        g.edges().for_each(|(from, to, _)| {
            if leave[from as usize] || !present(from) {
                return;
            }
            let value = |at: u32| g.states.cell(at as usize, cell);
            if !present(to) || value(to) != value(from) {
                leave[from as usize] = true;
                stack.push(from);
            }
        });
        adjacency.mark_backward(&mut leave, stack, present);
        leave
    }
}
