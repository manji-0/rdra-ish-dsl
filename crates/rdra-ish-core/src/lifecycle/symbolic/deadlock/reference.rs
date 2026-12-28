//! The sets of the deadlock reader and of the searches for a path or a fair cycle by the pre-image of each event's relation over all of R, which
//! the saturation of `Ops::closed` and the merged relations of `Moves` replace: the twin it is held to in a test or `shadow`
//! build.

use super::super::mdd::EMPTY;
use super::super::read::{project_rows, Stop};
use super::{exit_cells, Ops};
use crate::lifecycle::findings::ExitArm;
use crate::lifecycle::types::VarId;
use crate::lifecycle::TransitionSystem;

/// The most rows of what a way out reads the twin of `boundary_set` tests.
const MOST_ROWS: u128 = 1 << 14;

/// Holds `got`, the states of `stuck` a wider bound frees, and the same set found a binding at
/// a time, to `boundary_set` below.
pub(super) fn check_boundary_set(
    ts: &TransitionSystem,
    ops: &mut Ops,
    stuck: u32,
    level_of: &[usize],
    exits: &[ExitArm],
    at: (VarId, u8),
    got: u32,
) -> Result<(), Stop> {
    if ops.m.count(stuck).is_none_or(|n| n > MOST_ROWS) {
        #[cfg(feature = "shadow")]
        crate::shadow::skipped(
            crate::shadow::Twin::SymbolicBounds,
            crate::shadow::Skip::OverCap,
        );
        return Ok(());
    }
    let split = super::boundary_set(ts, ops, stuck, level_of, exits, at, 0)?;
    let want = boundary_set(ts, ops, stuck, level_of, exits, at)?;
    if ops.m.full {
        return Ok(());
    }
    for (set, how) in [(got, "at once"), (split, "a binding at a time")] {
        assert!(
            set == want,
            "shadow: symbolic::deadlock: the states a wider bound frees, tested {how}, are not the reference's"
        );
    }
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicBounds);
    Ok(())
}

/// The stuck states with a direct exit at a wider bound: every bound tested at once
/// (`ExitArm::boundary`) on each row of all the way out reads, and the states of each row that
/// passes selected on their own.
fn boundary_set(
    ts: &TransitionSystem,
    ops: &mut Ops,
    stuck: u32,
    level_of: &[usize],
    exits: &[ExitArm],
    (var, k): (VarId, u8),
) -> Result<u32, Stop> {
    let mut seeds = EMPTY;
    if stuck == EMPTY {
        return Ok(seeds);
    }
    for x in exits {
        let Some(boundary) = x.boundary(ts, var) else {
            continue;
        };
        let p = project_rows(ops.m, stuck, level_of, &exit_cells(ts, x))?;
        let (cells, rows) = &*p;
        let mut state = ts.base_state();
        for row in rows {
            for (&c, &v) in cells.iter().zip(row) {
                state.0[c] = v;
            }
            if boundary(&state, k) {
                let mut matching = stuck;
                for (&c, &v) in cells.iter().zip(row) {
                    matching = ops.select(matching, level_of[c], v);
                }
                seeds = ops.m.union(seeds, matching);
                if ops.m.full {
                    return Err(Stop::Wide);
                }
            }
        }
    }
    Ok(seeds)
}

/// Holds `leave` to the rows of `a` with a step into `rest`.
pub(super) fn check_leave(ops: &mut Ops, (a, rest): (u32, u32), roots: &[u32], leave: u32) {
    let want = step_into(ops, a, roots, rest, EMPTY);
    compare(ops, leave, want, "the states that leave the value");
}

/// Holds `ring` to the rows of `a` with a step into `s`.
pub(in super::super) fn check_ring(ops: &mut Ops, (a, s): (u32, u32), roots: &[u32], ring: u32) {
    let want = step_into(ops, a, roots, s, EMPTY);
    same(
        ops,
        ring,
        want,
        "symbolic::witness: the states a step before a ring",
    );
}

/// Holds `got` to the rows of `a` with a path inside `a` to `to`: chaotic iteration, each
/// relation's pre-image joined at once.
pub(super) fn check_paths(ops: &mut Ops, (a, to): (u32, u32), roots: &[u32], got: u32) {
    let mut paths = to;
    loop {
        let before = paths;
        for root in roots {
            paths = step_into(ops, a, &[*root], paths, paths);
        }
        if paths == before || ops.m.full {
            break;
        }
    }
    compare(ops, got, paths, "the states with a path out");
}

/// `with` and the rows of `a` with a step by one of `roots` into `s`.
fn step_into(ops: &mut Ops, a: u32, roots: &[u32], s: u32, with: u32) -> u32 {
    roots.iter().fold(with, |acc, &root| {
        let p = ops.pre(s, root);
        let p = ops.and(a, p);
        ops.m.union(acc, p)
    })
}

/// Holds `got`, a set made through merged relations, to `want`, made through each of them.
/// Sets are made once, so equal sets are one node. A diagram past its room holds wrong ones,
/// and voids the read.
pub(in super::super) fn same(ops: &Ops, got: u32, want: u32, what: &str) {
    if ops.m.full {
        return;
    }
    assert!(got == want, "shadow: {what} are not the reference's");
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicMerged);
}

/// `same`, of a set of the deadlock reader.
fn compare(ops: &Ops, got: u32, want: u32, what: &str) {
    if ops.m.full {
        return;
    }
    assert!(
        got == want,
        "shadow: symbolic::deadlock: {what} are not the reference's"
    );
    #[cfg(feature = "shadow")]
    crate::shadow::compared(crate::shadow::Twin::SymbolicStuck);
}
