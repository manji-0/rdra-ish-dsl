//! The sets of the deadlock reader and of the searches for a path or a fair cycle by the pre-image of each event's relation over all of R, which
//! the saturation of `Ops::closed` and the merged relations of `Moves` replace: the twin it is held to in a test or `shadow`
//! build.

use super::super::mdd::EMPTY;
use super::Ops;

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
