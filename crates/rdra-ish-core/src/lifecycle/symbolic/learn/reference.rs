//! The engine's groups as they were before groups per binding: one per action, reading the
//! cells of `Plan::reads`, with the class key on a reduced system (`Kind`). `learn.rs` splits
//! some of them into one group per binding (`Refine`) and orders the cells by these groups'
//! supports or their bindings' (`Order`). A `shadow` build learns every cone on these groups
//! too and holds the sets to each other (`twin`).

use std::collections::HashSet;

use crate::lifecycle::TransitionSystem;

use super::{Group, Kind};

impl Group {
    /// The groups of `ts`, each with its support: the cells it reads or writes, ascending.
    pub(super) fn of(ts: &TransitionSystem) -> Vec<(Group, Vec<usize>)> {
        let group = |kind, mut reads: Vec<usize>, mut support: Vec<usize>| {
            reads.sort_unstable();
            reads.dedup();
            support.extend(&reads);
            support.sort_unstable();
            support.dedup();
            let asked = HashSet::default();
            (Group { kind, reads, asked }, support)
        };
        let r = ts.reduction();
        let key = r.map(|r| r.key_cells(ts)).unwrap_or_default();
        let mut groups: Vec<(Group, Vec<usize>)> = (ts.action_ids())
            .zip(ts.plans())
            .filter(|(act, _)| r.is_none_or(|r| !r.skips(*act)))
            .map(|(act, plan)| {
                let mut reads: Vec<usize> = (plan.reads.iter())
                    .flat_map(|&(at, len)| at..at + len)
                    .collect();
                let mut writes: Vec<usize> = (plan.writes.iter().enumerate())
                    .filter(|(_, w)| **w)
                    .map(|(c, _)| c)
                    .collect();
                if r.is_some_and(|r| r.rises() && !r.is_steady(act)) {
                    reads.extend(&key);
                    writes.extend(&key);
                    group(Kind::Recanon(act), reads, writes)
                } else {
                    group(Kind::Step(act), reads, writes)
                }
            })
            .collect();
        if r.is_some() {
            groups.push(group(Kind::Class, key.clone(), key));
        }
        groups
    }
}

/// Holds the rows each group of `pass` cannot fire from (`blocked.rs`), those the closed set
/// projects onto, to the move generator, which finds no move from them. A group with over
/// `MOST` of them is left out.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn check_blocked(pass: &mut super::live::Live) {
    const MOST: u128 = 10_000;
    for (gi, rows) in pass.skipped(MOST) {
        for row in rows {
            let moves = pass.moves_from(gi, &row);
            assert!(
                moves == 0,
                "shadow: symbolic::blocked: group {gi} skipped {row:?}, which has {moves} moves"
            );
            #[cfg(feature = "shadow")]
            crate::shadow::compared(crate::shadow::Twin::SymbolicBlocked);
        }
    }
}

/// Holds what `Live::drop_unreached` left of `before`, the group and projection of every move
/// the pass knew, to the projections of the closed set: the moves of those it holds, no other.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn check_unreached(pass: &super::live::Live, before: &[(usize, super::Bytes)]) {
    let mut groups: Vec<usize> = before.iter().map(|(g, _)| *g).collect();
    groups.sort_unstable();
    groups.dedup();
    for gi in groups {
        let (Some((p, root)), kept) = pass.projected(gi) else {
            #[cfg(feature = "shadow")]
            crate::shadow::skipped(
                crate::shadow::Twin::SymbolicUnreached,
                crate::shadow::Skip::Stopped,
            );
            continue;
        };
        for (_, key) in before.iter().filter(|(g, _)| *g == gi) {
            let (kept, want) = (kept.contains(key), p.contains(root, key));
            assert!(
                kept == want,
                "shadow: symbolic::drop_unreached: group {gi} kept {key:?}: {kept}, the \
                 reference: {want}"
            );
        }
        #[cfg(feature = "shadow")]
        crate::shadow::compared(crate::shadow::Twin::SymbolicUnreached);
    }
}

/// Holds `got`, what `reach` made of `ts` in `order`, to each of its `shadow` twins.
#[cfg(feature = "shadow")]
pub(super) fn twins(
    ts: &TransitionSystem,
    budget: super::Budget,
    refine: super::Refine,
    lay: super::Lay,
    got: &Result<super::Reached, super::GaveUp>,
) {
    // The twins learn in rounds, whether or not `got` was closed in one pass.
    let rounds = super::Budget {
        live: false,
        ..budget
    };
    if budget.live {
        live_twin(ts, rounds, refine, lay, got);
    }
    twin(ts, rounds, lay, got);
    split_twin(ts, rounds, refine, lay, got);
}

/// The `shadow` twin of the rounds `in_turns` skips: the rounds of the first of `given` under
/// `budget` again, which must give up for `why`, as they did before the search. A pool more
/// than half full compares nothing: whether the rounds try another order depends on its room.
#[cfg(feature = "shadow")]
pub(super) fn first_rounds(
    ts: &TransitionSystem,
    budget: super::Budget,
    given: &[super::Order],
    memory: Option<&'static crate::memory::MemoryPool>,
    why: super::GaveUp,
) {
    use crate::shadow::Twin::FirstRounds;
    if memory.is_some_and(|pool| pool.left() < pool.room() / 2) {
        return crate::shadow::skipped(FirstRounds, crate::shadow::Skip::Stopped);
    }
    let rivals = super::Order::rivals(given, given[0]);
    let refine = super::refinement();
    let again = super::rounds_among(ts, budget, refine, given[0], &rivals, memory, &mut 0).err();
    assert!(
        again == Some(why),
        "shadow: symbolic::in_turns: the first order gave up in its rounds for {why:?}, and again for {again:?}",
    );
    crate::shadow::compared(FirstRounds);
}

/// The `shadow` twin of the pass that learns as it saturates (`live.rs`): `reach` of `ts` in
/// rounds, which the pass replaces past the cost guard, without the guard and under at most
/// `TWIN_WORK`. Both are the least set closed under one relation, so when both finish they are
/// one set with one count over one order. A pass that gave up other than at a limit where the
/// rounds finished learned a wrong move.
#[cfg(feature = "shadow")]
fn live_twin(
    ts: &TransitionSystem,
    budget: super::Budget,
    refine: super::Refine,
    lay: super::Lay,
    got: &Result<super::Reached, super::GaveUp>,
) {
    use super::GaveUp;
    /// About ten seconds of the rounds.
    const TWIN_WORK: u128 = 10_000_000;
    let bug = |why: &GaveUp| matches!(why, GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class);
    match got {
        Ok(r) if r.live => {}
        Err(why) if bug(why) => {}
        _ => return,
    }
    let budget = super::Budget {
        work: TWIN_WORK,
        cost: false,
        ..budget
    };
    let names = || {
        (ts.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    match (got, super::reach_laid(ts, budget, refine, lay, None, &mut 0)) {
        (Ok(r), Ok(w)) => {
            assert!(
                r.count == w.count,
                "shadow: symbolic::live: the pass counted {} states of the cone over {:?}, the rounds {}",
                r.count,
                names(),
                w.count,
            );
            assert!(
                r.top_first == w.top_first
                    && same(&r.mdd, r.root, &w.mdd, w.root, &mut Default::default()),
                "shadow: symbolic::live: the pass's set of the cone over {:?} is not the rounds'",
                names(),
            );
            crate::shadow::compared(crate::shadow::Twin::SymbolicLive);
        }
        (Err(why), Ok(w)) => panic!(
            "shadow: symbolic::live: the pass gave up on the cone over {:?} ({why:?}), which the rounds finished at {} states",
            names(),
            w.count,
        ),
        _ => {}
    }
}

/// The `shadow` twin of the groups per binding: `reach` of `ts` on `Group::of`'s groups alone
/// (`Refine::Never`), held to `got`, the set `reach` learned, when it split a group or gave up
/// other than at a limit. Both are the least set closed under one relation, so when both
/// finish they are one set with one count; the reference lays its cells out as `lay` says, the
/// order `got` was learned in, so their diagrams are one diagram. A split set that gave up for a reason other than a limit where the reference
/// finished means a binding's group read a cell outside its reads. A set where no group split
/// is the reference's own, and limits leave nothing to compare, so neither runs the reference.
/// `RDRA_ISH_FORCE_SPLIT` splits every action (`learn::forced_split`).
#[cfg(feature = "shadow")]
fn twin(
    ts: &TransitionSystem,
    budget: super::Budget,
    lay: super::Lay,
    got: &Result<super::Reached, super::GaveUp>,
) {
    use super::GaveUp;
    match got {
        Ok(r) if r.refined == 0 => return,
        Err(
            GaveUp::Budget
            | GaveUp::States
            | GaveUp::Cost
            | GaveUp::Nodes
            | GaveUp::Ids
            | GaveUp::Count
            | GaveUp::Memory
            | GaveUp::Rows,
        ) => return,
        _ => {}
    }
    held(
        ts,
        got,
        &super::reach_laid(ts, budget, super::Refine::Never, lay, None, &mut 0),
    );
}

/// Holds `got`, a set learned on groups per binding, to `want`, the reference's.
#[cfg(feature = "shadow")]
fn held(
    ts: &TransitionSystem,
    got: &Result<super::Reached, super::GaveUp>,
    want: &Result<super::Reached, super::GaveUp>,
) {
    use super::GaveUp;
    let names = || {
        (ts.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    match (got, want) {
        (Ok(r), Ok(w)) if r.refined > 0 => {
            assert!(
                r.count == w.count,
                "shadow: symbolic::groups: the engine counted {} states of the cone over {:?} with {} actions refined, {} with one group per action",
                r.count,
                names(),
                r.refined,
                w.count,
            );
            assert!(
                r.top_first == w.top_first
                    && same(&r.mdd, r.root, &w.mdd, w.root, &mut Default::default()),
                "shadow: symbolic::groups: the engine's set of the cone over {:?} with {} actions refined is not its set with one group per action",
                names(),
                r.refined,
            );
            crate::shadow::compared(crate::shadow::Twin::SymbolicGroups);
        }
        (Err(why @ (GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class)), Ok(w)) => panic!(
            "shadow: symbolic::groups: the engine gave up on the cone over {:?} with its actions refined ({why:?}), which it finished with one group per action at {} states",
            names(),
            w.count,
        ),
        _ => {}
    }
}

/// Whether node `x` of `a` and node `y` of `b`, two quasi-reduced diagrams over the same
/// levels, hold one set: equal sets are equal diagrams.
#[cfg(feature = "shadow")]
fn same(
    a: &super::Mdd,
    x: u32,
    b: &super::Mdd,
    y: u32,
    memo: &mut crate::fasthash::FastMap<(u32, u32), bool>,
) -> bool {
    use super::super::mdd::ONE;
    if x <= ONE || y <= ONE {
        return x == y;
    }
    if a.level(x) != b.level(y) {
        return false;
    }
    if let Some(&s) = memo.get(&(x, y)) {
        return s;
    }
    let l = a.level(x);
    let s = (0..a.dom(l)).all(|v| same(a, a.kid(x, v), b, b.kid(y, v), memo));
    memo.insert((x, y), s);
    s
}

/// The `shadow` twin of the recanon split (`split.rs`): `reach` of `ts` with each non-steady
/// T action learned whole, on its reads plus the class key with `recanon` (`Kind::Recanon`),
/// under the whole work budget (`WORK`), held to `got`, the set learned split. Both are the least set closed
/// under one relation, so when both finish they are one set over one order. A split set that
/// gave up on a class, a cell read outside the reads or a value outside its domain where the
/// reference finished, or one that finished where the reference gave up so, means the class
/// part and the raw moves do not make the reduced moves.
#[cfg(feature = "shadow")]
fn split_twin(
    ts: &TransitionSystem,
    budget: super::Budget,
    refine: super::Refine,
    lay: super::Lay,
    got: &Result<super::Reached, super::GaveUp>,
) {
    use super::GaveUp;
    if !budget.split || !ts.reduction().is_some_and(|r| r.rises()) {
        return;
    }
    let bug = |why: &GaveUp| matches!(why, GaveUp::Inexact | GaveUp::OutOfDomain | GaveUp::Class);
    match got {
        Ok(_) => {}
        Err(why) if bug(why) => {}
        Err(_) => return,
    }
    let whole = super::Budget {
        work: crate::lifecycle::symbolic::WORK,
        states: u128::MAX,
        cost: false,
        bfs_most: 0,
        split: false,
        live: false,
    };
    let want = super::reach_laid(ts, whole, refine, lay, None, &mut 0);
    let names = || {
        (ts.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    match (got, &want) {
        (Ok(r), Ok(w)) => {
            assert!(
                r.count == w.count,
                "shadow: symbolic::recanon_split: the engine counted {} states of the cone over {:?} split, {} with each recanon group whole",
                r.count,
                names(),
                w.count,
            );
            assert!(
                r.top_first == w.top_first
                    && same(&r.mdd, r.root, &w.mdd, w.root, &mut Default::default()),
                "shadow: symbolic::recanon_split: the engine's set of the cone over {:?} split is not its set with each recanon group whole",
                names(),
            );
            crate::shadow::compared(crate::shadow::Twin::SymbolicRecanonSplit);
        }
        (Err(why), Ok(w)) if bug(why) => panic!(
            "shadow: symbolic::recanon_split: the engine gave up on the cone over {:?} split ({why:?}), which it finished with each recanon group whole at {} states",
            names(),
            w.count,
        ),
        (Ok(r), Err(why)) if bug(why) => panic!(
            "shadow: symbolic::recanon_split: the engine finished the cone over {:?} split at {} states, where with each recanon group whole it gave up ({why:?})",
            names(),
            r.count,
        ),
        (Err(a), Err(b)) if bug(a) && a == b => {
            crate::shadow::compared(crate::shadow::Twin::SymbolicRecanonSplit);
        }
        _ => {}
    }
}
