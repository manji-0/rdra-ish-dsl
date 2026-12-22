//! `eventually` and `leads_to` read off the engine's set R (claim N9), without its graph.
//!
//! Explicit BFS looks for a fair component of N, the states of R where the goal fails
//! (`explore/liveness.rs`). On sets, per binding, `Z` is the greatest set of states of N each
//! of which steps on inside it and, per fair instance, reaches inside it a state where the
//! instance is disabled or steps on inside it: its states are those that reach a fair component
//! (`SetSearch.lean::LTS.loop_iff`). The property fails when a triggered state of N has a path
//! inside N into `Z` or to a state a behavior may stop at (`LTS.setAccepts_iff`). `Z` does not
//! depend on where a behavior may stop, so one `Z` serves every rule.
//!
//! A step that changes nothing is no step of a component, so `Z` and where an instance is
//! enabled read `Ops::pre_moving`; a path may take one.
//!
//! The engine prints no lasso: a property that fails under the last rule its verdict asks for
//! runs explicitly (`Fallback::Lasso`).

use std::collections::BTreeMap;

use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::types::{ActId, Ltl, Pred, Property};
use crate::lifecycle::TransitionSystem;

use super::deadlock::{into, Ops};
use super::learn::Reached;
use super::mdd::EMPTY;
use super::reach::{select_present, set_where};
use super::read::Stop;
use super::saturate::IDENTITY;
use super::witness::on_set;

/// What the engine reads of an `eventually` or a `leads_to` that `verify` need not show a lasso
/// of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LivenessRead {
    /// It holds under its `.fair` alone (`Fairness::Plain`), so under every rule.
    Holds,
    /// It fails under its `.fair` alone and holds under `WF_vars(Next)`: on a reduced cone,
    /// with every class that can loop taken as a place to stop (`decide_liveness_reduced`).
    HoldsUnderWfNext,
}

/// What R says of `p`, an `eventually` or a `leads_to`; `None` when it fails under
/// `WF_vars(Next)` too.
pub(super) fn holds(
    ts: &TransitionSystem,
    r: &mut Reached,
    p: &Property,
) -> Result<Option<LivenessRead>, Stop> {
    let (cause, goal) = match &p.formula {
        Ltl::Eventually(g) => (None, g),
        Ltl::LeadsTo(x, g) => (Some(x), g),
        other => unreachable!("{:?} is no liveness form", other.kind()),
    };
    let roots: Vec<u32> = r.roots.iter().copied().filter(|&x| x != IDENTITY).collect();
    let fair = fair_roots(ts, r, p);
    let (level_of, fill) = (r.level_of.clone(), r.fill.clone());
    let looping = ts.reduction().map(|q| (q, q.class_cells(ts)));
    let mut read = LivenessRead::Holds;
    for b in ts.binder_slots(&p.binders) {
        let levels: Vec<usize> = (p.binders.iter().zip(&b))
            .map(|(e, slot)| level_of[ts.offset(ts.entity(*e).exists) + usize::from(*slot)])
            .collect();
        let found = on_set(r, |ops, whole| {
            let all = |ops: &mut Ops, s: u32, pred: &Pred| {
                let mut cells = Vec::new();
                ts.pred_cells_bound(pred, &[], &b, &mut cells);
                let holds = |s: &StateSlice| ts.holds_bound(pred, s, &b);
                set_where(ops, s, &level_of, &fill, &cells, holds)
            };
            let goals = all(ops, whole, goal)?;
            let n = ops.minus(whole, goals);
            let mut start = select_present(ops, n, &levels);
            for pred in std::iter::once(&p.link).chain(cause) {
                start = all(ops, start, pred)?;
            }
            if start == EMPTY {
                return Ok(Some(LivenessRead::Holds));
            }
            let enabled: Vec<u32> = (fair.iter()).map(|rs| pre_any(ops, whole, rs)).collect();
            let z = cycles(ops, n, &roots, &fair, &enabled)?;
            let stops = enabled.iter().fold(n, |s, &e| ops.minus(s, e));
            let fails = |ops: &mut Ops, stops: u32| {
                let ends = ops.m.union(z, stops);
                let avoid = into(ops, n, &roots, ends)?;
                Ok::<bool, Stop>(ops.and(avoid, start) != EMPTY)
            };
            if !fails(ops, stops)? {
                return Ok(Some(LivenessRead::Holds));
            }
            // Where a behavior may stop under `WF_vars(Next)` too.
            let moves = pre_any(ops, whole, &roots);
            let mut last = ops.minus(stops, moves);
            if let Some((q, cells)) = &looping {
                let can = |s: &StateSlice| q.class(ts, s).is_some_and(|c| q.can_loop(c));
                let loops = set_where(ops, stops, &level_of, &fill, cells, can)?;
                last = ops.m.union(last, loops);
            }
            Ok(match fails(ops, last)? {
                true => None,
                false => Some(LivenessRead::HoldsUnderWfNext),
            })
        })?;
        match found {
            None => return Ok(None),
            Some(LivenessRead::HoldsUnderWfNext) => read = LivenessRead::HoldsUnderWfNext,
            Some(LivenessRead::Holds) => {}
        }
    }
    Ok(Some(read))
}

/// Per fair instance of `p` some learned move is a step of, the relations of its moves.
fn fair_roots(ts: &TransitionSystem, r: &Reached, p: &Property) -> Vec<Vec<u32>> {
    let mut fair: BTreeMap<(ActId, Box<[u8]>), Vec<u32>> = BTreeMap::new();
    for (e, &root) in r.events.iter().zip(&r.roots) {
        let Some(act) = r.groups[e.group].0 else {
            continue;
        };
        if let Some(slots) = p.fair_instance(&ts.actions()[act.index()], &e.params) {
            fair.entry((act, slots)).or_default().push(root);
        }
    }
    fair.into_values().collect()
}

/// `Z`: the greatest set of states of `n` each of which steps to another state of it and, per
/// fair instance of `fair`, reaches inside it a state outside `enabled` or one the instance
/// steps from to another state of it.
fn cycles(
    ops: &mut Ops,
    n: u32,
    roots: &[u32],
    fair: &[Vec<u32>],
    enabled: &[u32],
) -> Result<u32, Stop> {
    let mut z = n;
    loop {
        let before = z;
        let on = pre_any(ops, z, roots);
        z = ops.and(z, on);
        for (steps, &e) in fair.iter().zip(enabled) {
            let off = ops.minus(z, e);
            let takes = pre_any(ops, z, steps);
            let takes = ops.and(z, takes);
            let met = ops.m.union(off, takes);
            z = into(ops, z, roots, met)?;
        }
        if ops.m.full {
            return Err(Stop::Wide);
        }
        if z == before {
            return Ok(z);
        }
    }
}

/// The rows with a step under one of `roots` into another row, of `s`.
fn pre_any(ops: &mut Ops, s: u32, roots: &[u32]) -> u32 {
    roots.iter().fold(EMPTY, |acc, &root| {
        let p = ops.pre_moving(s, root);
        ops.m.union(acc, p)
    })
}
