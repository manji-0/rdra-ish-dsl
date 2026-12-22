//! `can_reach(goal)` read off the engine's set R (claim N8), without its graph.
//!
//! `reach.rs` marks, per binding, the states a backward pass from the goal reaches through
//! states where the bound instances are present. On R that pass is a least fixed point of
//! pre-images (`deadlock::into`), which `SetClosure.lean::goalSet_iff` proves to be the same
//! states: the relations are exact on R (`deadlock.rs`). A triggered state outside it is one the
//! instance cannot finish from, and its trace is a shortest path to any such state, over
//! every binding (`witness::Search::path`), as `reach_failure` reports the first in discovery
//! order. Several states may share that length, so where explicit BFS can finish the cone it
//! prints the violation (`Fallback::Found`).

use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::TransitionSystem;

use super::deadlock::{into, Ops};
use super::learn::Reached;
use super::mdd::EMPTY;
use super::read::{pred_cells, project_rows, Reader, Stop, PRESENT};
use super::saturate::IDENTITY;
use super::witness::{on_set, reached_within, Search};

/// A violated `can_reach`: its diagnostic, with a trace, the binding it fails for and the
/// trace's last state.
pub(super) struct Unreached {
    pub(super) diag: StateDiag,
    #[cfg_attr(not(any(test, feature = "shadow")), allow(dead_code))]
    pub(super) binding: Vec<u8>,
    #[cfg_attr(not(any(test, feature = "shadow")), allow(dead_code))]
    pub(super) end: State,
}

/// The violation of `reach_properties()[i]` on R. Without `traced` a violation is
/// `Stop::Found`.
pub(super) fn unreached(
    ts: &TransitionSystem,
    r: &mut Reached,
    i: usize,
    traced: bool,
) -> Result<Option<Unreached>, Stop> {
    let p = &ts.reach_properties()[i];
    let roots: Vec<u32> = r.roots.iter().copied().filter(|&x| x != IDENTITY).collect();
    let search = Search::new(ts, r);
    let (level_of, fill) = (r.level_of.clone(), r.fill.clone());
    let present_levels = |b: &[u8]| -> Vec<usize> {
        (p.binders.iter().zip(b))
            .map(|(e, slot)| level_of[ts.offset(ts.entity(*e).exists) + usize::from(*slot)])
            .collect()
    };
    let found = on_set(r, |ops, whole| {
        let mut stuck = EMPTY;
        let mut sets: Vec<(Vec<u8>, u32)> = Vec::new();
        for b in ts.binder_slots(&p.binders) {
            let present = select_present(ops, whole, &present_levels(&b));
            let cells = |pred| {
                let mut cells = Vec::new();
                ts.pred_cells_bound(pred, &[], &b, &mut cells);
                cells
            };
            let link = |s: &StateSlice| ts.holds_for(&p.link, &b, s);
            let trigger = set_where(ops, present, &level_of, &fill, &cells(&p.link), link)?;
            if trigger == EMPTY {
                continue;
            }
            let goal = |s: &StateSlice| ts.holds_for(&p.goal, &b, s);
            let goals = set_where(ops, present, &level_of, &fill, &cells(&p.goal), goal)?;
            let can = into(ops, present, &roots, goals)?;
            let set = ops.minus(trigger, can);
            if set == EMPTY {
                continue;
            }
            if !traced && !ops.m.full {
                return Err(Stop::Found(Reader::Reach));
            }
            stuck = ops.m.union(stuck, set);
            sets.push((b, set));
        }
        if stuck == EMPTY {
            return Ok(None);
        }
        let (first, steps) = search.path(ts, ops, whole, stuck)?;
        let row = search.row(steps.last().map_or(&first, |s| &s.2));
        let (b, _) = (sets.into_iter())
            .find(|(_, set)| ops.m.contains(*set, &row))
            .ok_or(Stop::NoTrace)?;
        Ok(Some((b, first, steps)))
    })?;
    let Some((binding, first, steps)) = found else {
        return Ok(None);
    };
    let end = steps.last().map_or(&first, |s| &s.2).clone();
    // What the goal reads in the states the instance is confined to: the trace's end first, as
    // explicit BFS lists them from there.
    let goal_cells = pred_cells(ts, &p.binders, &[&p.goal]);
    let within = |ops: &mut Ops, whole| select_present(ops, whole, &present_levels(&binding));
    let (states, readings) = reached_within(r, &end, within, |m, held| {
        let rows = project_rows(m, held, &level_of, &goal_cells)?;
        let (cells, rows) = &*rows;
        let states = rows.iter().map(|row| {
            let mut s = end.clone();
            for (&c, &v) in cells.iter().zip(row) {
                s.0[c] = v;
            }
            s
        });
        let states = std::iter::once(end.clone()).chain(states);
        let n = m.count(held).and_then(|n| usize::try_from(n).ok());
        Ok((n.ok_or(Stop::Wide)?, ts.goal_readings(p, &binding, states)))
    })?;
    let mut diag = ts.goal_unreachable(p, &binding, states, readings);
    // A path that fails to replay is the engine's, not the model's (`stuck_diag`).
    let (trace, _) = ts.path_trace(&first, &steps).map_err(|_| Stop::NoTrace)?;
    *diag.trace_mut().expect("a failed can_reach has a trace") = trace;
    Ok(Some(Unreached { diag, binding, end }))
}

/// How `got`, the engine's violation of `reach_properties()[i]`, differs from explicit BFS's on
/// `run`, its complete run of `ts`, if it does: the trace is as short as explicit BFS's
/// shortest, and at its last state the violation is what explicit BFS reads there.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn differs(
    ts: &TransitionSystem,
    i: usize,
    run: &crate::lifecycle::ComponentRun,
    got: &Unreached,
) -> Option<String> {
    let name = &ts.reach_properties()[i].name;
    let Some((at, _)) = ts.reach_failure(i, &run.graph()) else {
        return Some(format!("explicit BFS finds {name} holds"));
    };
    let shortest = run.trace_to(at).map(|t| t.steps.len());
    let mut diag = got.diag.clone();
    let trace = std::mem::take(diag.trace_mut().expect("a violation has a trace"));
    if shortest.as_ref().ok() != Some(&trace.steps.len()) {
        return Some(format!(
            "the trace of {name} has {} steps, explicit BFS's shortest {shortest:?}",
            trace.steps.len()
        ));
    }
    let end = (0..run.states.len()).find(|&j| run.states.at(j) == *got.end);
    let Some(end) = end else {
        return Some(format!("the trace of {name} ends outside the run"));
    };
    let end = crate::lifecycle::narrow::id32(end);
    let mut there = ts.reach_failure_at(i, &run.graph(), end, &got.binding);
    // Which reading comes first after the trace's end is the order of discovery.
    for d in there.iter_mut().chain([&mut diag]) {
        if let StateDiag::GoalUnreachable { confined, .. } = d {
            confined.sort_unstable();
        }
    }
    (there.as_ref() != Some(&diag)).then(|| {
        format!("{name} at the trace's last state is {diag:?}, explicit BFS reads {there:?}")
    })
}

/// The rows of `s` with a row present at each of `levels`.
pub(super) fn select_present(ops: &mut Ops, s: u32, levels: &[usize]) -> u32 {
    (levels.iter()).fold(s, |s, &l| ops.select(s, l, PRESENT))
}

/// The states of `s` where `holds`, which reads `cells` alone.
pub(super) fn set_where(
    ops: &mut Ops,
    s: u32,
    level_of: &[usize],
    fill: &[u8],
    cells: &[usize],
    holds: impl Fn(&StateSlice) -> bool,
) -> Result<u32, Stop> {
    if s == EMPTY {
        return Ok(EMPTY);
    }
    let mut state = State(fill.to_vec().into_boxed_slice());
    let mut out = EMPTY;
    let p = project_rows(ops.m, s, level_of, cells)?;
    let (cells, rows) = &*p;
    for row in rows {
        for (&c, &v) in cells.iter().zip(row) {
            state.0[c] = v;
        }
        if holds(&state) {
            let mut n = s;
            for (&c, &v) in cells.iter().zip(row) {
                n = ops.select(n, level_of[c], v);
            }
            out = ops.m.union(out, n);
        }
    }
    match ops.m.full {
        true => Err(Stop::Wide),
        false => Ok(out),
    }
}
