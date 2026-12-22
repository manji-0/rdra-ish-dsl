//! `eventually` and `leads_to` on the engine's set (claim N9), without its graph.

use std::collections::BTreeMap;

use crate::lifecycle::lasso::Fairness;
use crate::lifecycle::types::{ActId, Ltl};
use crate::lifecycle::TransitionSystem;

use super::deadlock::Ops;
use super::learn::Reached;
use super::mdd::EMPTY;
use super::read::{pred_cells, project_rows, Stop};
use super::saturate::IDENTITY;
use super::witness::on_set;

/// Whether some fair behaviour of `ts` breaks `properties()[i]` under `fairness`.
pub(super) fn accepts(
    ts: &TransitionSystem,
    r: &mut Reached,
    i: usize,
    fairness: Fairness,
) -> Result<bool, Stop> {
    let p = &ts.properties()[i];
    let (cause, goal) = match &p.formula {
        Ltl::Eventually(g) => (None, g),
        Ltl::LeadsTo(x, g) => (Some(x), g),
        other => panic!("{:?} is no liveness form", other.kind()),
    };
    let roots: Vec<u32> = r.roots.iter().copied().filter(|&x| x != IDENTITY).collect();
    let mut fair: BTreeMap<(ActId, Box<[u8]>), Vec<u32>> = BTreeMap::new();
    for (e, &root) in r.events.iter().zip(&r.roots) {
        let Some(act) = r.groups[e.group].0 else { continue };
        if let Some(slots) = p.fair_instance(&ts.actions()[act.index()], &e.params) {
            fair.entry((act, slots)).or_default().push(root);
        }
    }
    let fair: Vec<Vec<u32>> = fair.into_values().collect();
    let level_of = r.level_of.clone();
    let fill = r.fill.clone();
    let preds: Vec<_> = std::iter::once(&p.link).chain(cause).collect();
    let trig_cells = pred_cells(ts, &p.binders, &preds);
    let goal_cells = pred_cells(ts, &p.binders, &[goal]);
    for b in ts.binder_slots(&p.binders) {
        let found = on_set(r, |ops, whole| {
            let goal_set = set_where(ops, whole, &level_of, &fill, &goal_cells, |s| {
                ts.holds_bound(goal, s, &b)
            })?;
            let n = ops.minus(whole, goal_set);
            let start = set_where(ops, n, &level_of, &fill, &trig_cells, |s| {
                ts.triggers(p, &b, s) && cause.is_none_or(|x| ts.holds_bound(x, s, &b))
            })?;
            if start == EMPTY {
                return Ok(false);
            }
            let enabled: Vec<u32> = (fair.iter())
                .map(|rs| {
                    let e = pre_any(ops, whole, rs);
                    ops.and(n, e)
                })
                .collect();
            // The states a behaviour may stay at forever.
            let mut stops = n;
            match fairness {
                Fairness::Plain => {
                    for &e in &enabled {
                        stops = ops.minus(stops, e);
                    }
                }
                Fairness::WfNext => {
                    let e = pre_any(ops, whole, &roots);
                    stops = ops.minus(stops, e);
                }
            }
            // The greatest set whose states each step on inside it, and reach inside it, per
            // fair instance, a state where it is disabled or a step of it.
            let mut z = n;
            loop {
                let before = z;
                let on = pre_any(ops, z, &roots);
                z = ops.and(z, on);
                for (rs, &e) in fair.iter().zip(&enabled) {
                    let off = ops.minus(z, e);
                    let takes = pre_any(ops, z, rs);
                    let takes = ops.and(z, takes);
                    let met = ops.m.union(off, takes);
                    z = into(ops, z, &roots, met)?;
                }
                if ops.m.full {
                    return Err(Stop::Wide);
                }
                if z == before {
                    break;
                }
            }
            let ends = ops.m.union(z, stops);
            let avoid = into(ops, n, &roots, ends)?;
            Ok(ops.and(avoid, start) != EMPTY)
        })?;
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The rows with a step under one of `roots` into another row of `s`.
fn pre_any(ops: &mut Ops, s: u32, roots: &[u32]) -> u32 {
    roots.iter().fold(EMPTY, |acc, &root| {
        let p = ops.pre_moving(s, root);
        ops.m.union(acc, p)
    })
}

/// The states of `a` with a path inside `a` into `to`, a subset of `a`.
fn into(ops: &mut Ops, a: u32, roots: &[u32], to: u32) -> Result<u32, Stop> {
    let mut x = to;
    loop {
        let before = x;
        for &root in roots {
            let p = ops.pre(x, root);
            let p = ops.and(a, p);
            x = ops.m.union(x, p);
        }
        if ops.m.full {
            return Err(Stop::Wide);
        }
        if x == before {
            return Ok(x);
        }
    }
}

/// The states of `s` where `holds`, which reads `cells` alone.
fn set_where(
    ops: &mut Ops,
    s: u32,
    level_of: &[usize],
    fill: &[u8],
    cells: &[usize],
    holds: impl Fn(&crate::lifecycle::expr::StateSlice) -> bool,
) -> Result<u32, Stop> {
    if s == EMPTY {
        return Ok(EMPTY);
    }
    let p = project_rows(ops.m, s, level_of, cells)?;
    let (cells, rows) = &*p;
    let mut state = crate::lifecycle::expr::State(fill.to_vec().into_boxed_slice());
    let mut out = EMPTY;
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
