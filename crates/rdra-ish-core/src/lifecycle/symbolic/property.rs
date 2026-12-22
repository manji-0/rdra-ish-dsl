//! `always`, `stable`, `unchanged` and `precedes` read off the engine's set R (claims N6, N7),
//! without its graph; `liveness.rs` reads the two liveness forms.
//!
//! Each form fails iff R holds a state of a set pre-images and projections make, per binding:
//!
//! - `always(x)`: a triggered state where `x` fails.
//! - `stable(x)`: a triggered state where `x` holds with a step to one that holds the bound rows
//!   and not `x`. The two differ, so the step changes the state.
//! - `unchanged(c).when(w)`: per value `v` of `c`, a triggered state where `w` holds and
//!   `c = v` with a step to one that holds the bound rows and another value.
//! - `precedes(x, y)`: a triggered state where `y` holds, reached from an initial state through
//!   states where the trigger and `x` never hold together.
//!
//! `SetClosure.lean::LTS.stable_iff` and `LTS.precedes_iff` prove the two that read a step or a
//! path. The trace is as short as explicit BFS's, to one of the states that share its length,
//! so where explicit BFS can finish the cone it prints the violation (`Fallback::Found`).

use crate::lifecycle::diag::UnmetPremise;
use crate::lifecycle::explore::{Caps, PropertyVerdict};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::reduce::Step;
use crate::lifecycle::types::{At, Ltl, Pred, Property, Term};
use crate::lifecycle::TransitionSystem;

use super::deadlock::Ops;
use super::decide::{certify_set, counted, in_orders, within_nodes, Decided, Fallback, How, Left};
use super::learn::{Order, Reached};
use super::liveness::{holds, LivenessRead};
use super::mdd::EMPTY;
use super::reach::{select_present, set_where};
use super::read::{some_binding, Reader, Stop, View};
use super::saturate::IDENTITY;
use super::witness::{on_set, Search};

/// What the engine read of one property on a cone it decided.
#[derive(Clone, Debug)]
pub(crate) struct PropertyRead {
    /// The property's index in the cone.
    pub(crate) index: usize,
    pub(crate) said: Said,
    /// The premise no state of the cone meets (`TransitionSystem::unmet_of_property`).
    pub(crate) unmet: Option<UnmetPremise>,
}

/// What the engine reads of one property.
#[derive(Clone, Debug)]
pub(crate) enum Said {
    Safety(PropertyVerdict),
    Liveness(LivenessRead),
}

/// The run of `sys` for its `properties()[i]` alone, decided from the engine's set, or why it
/// runs explicitly (`decide::decide`).
pub(crate) fn decide_property(
    sys: &TransitionSystem,
    i: usize,
    caps: Caps,
    how: How,
) -> Result<Decided, Left> {
    in_orders(sys, how, |order, seen| {
        decide_in(sys, i, caps, how, order, seen)
    })
}

fn decide_in(
    sys: &TransitionSystem,
    i: usize,
    caps: Caps,
    how: How,
    order: Order,
    seen: &mut u128,
) -> Result<Decided, Fallback> {
    if caps.deadline.is_some() {
        return Err(Fallback::Deadline);
    }
    // A class move names no action, so the steps of a fair S action would be lost; a reduced
    // cone keeps no property with one (`drop_unreadable_checks`).
    crate::shadow_assert!(
        sys.reduction().is_none_or(|r| {
            let p = &sys.properties()[i];
            !(sys.action_ids()).any(|a| r.skips(a) && p.is_fair(&sys.actions()[a.index()]))
        }),
        "shadow: symbolic::property: a fair action of S"
    );
    let (mut reached, within) = counted(sys, caps, how, order, true, seen)?;
    let certified = certify_set(sys, &reached)?;
    let traced = !within || cfg!(feature = "shadow");
    let read = read_property(sys, &mut reached, i, caps, traced);
    #[cfg(feature = "shadow")]
    match &read {
        Ok(read) => twin(sys, i, caps, how, &reached, Some(read)),
        Err(Fallback::Lasso) => twin(sys, i, caps, how, &reached, None),
        Err(_) => {}
    }
    let read = read?;
    if within && matches!(read.said, Said::Safety(PropertyVerdict::Violated(_))) {
        return Err(Fallback::Found(Reader::Property));
    }
    let count = usize::try_from(reached.count).expect("a count within the state cap");
    let mut out = Decided::counted(count, certified, reached.work);
    out.property = Some(read);
    Ok(out)
}

/// The verdict on `properties()[i]` and its unmet premise on R. Without `traced` a violation is
/// `Fallback::Found`.
fn read_property(
    sys: &TransitionSystem,
    r: &mut Reached,
    i: usize,
    caps: Caps,
    traced: bool,
) -> Result<PropertyRead, Fallback> {
    let p = &sys.properties()[i];
    let unmet = {
        let v = View::new(sys, r);
        let read = vec![true; p.binders.len()];
        sys.unmet_of_property(p, |pred| some_binding(&v, &p.binders, &read, pred, true))
    };
    if p.formula.kind().is_liveness() {
        let got = unmet.and_then(|unmet| Ok((unmet, within_nodes(r, caps, |r| holds(sys, r, p))?)));
        let (unmet, read) = got.map_err(|stop| Fallback::stopped(stop, r))?;
        return Ok(PropertyRead {
            index: i,
            said: Said::Liveness(read.ok_or(Fallback::Lasso)?),
            unmet,
        });
    }
    let got = unmet.and_then(|unmet| {
        let broken = within_nodes(r, caps, |r| breaks(sys, r, p, traced))?;
        Ok((unmet, broken))
    });
    let (unmet, broken) = got.map_err(|stop| Fallback::stopped(stop, r))?;
    let verdict = match broken {
        None => PropertyVerdict::Holds,
        Some((first, steps)) => {
            let states: Vec<State> = std::iter::once(first.clone())
                .chain(steps.iter().map(|s| s.2.clone()))
                .collect();
            // A path that fails to replay or to break the property is the engine's, not the
            // model's: explicit BFS runs the cone and prints its own.
            match sys.property_violated(p, &states, || sys.path_trace(&first, &steps)) {
                PropertyVerdict::Fault(_) => return Err(Fallback::stopped(Stop::NoTrace, r)),
                verdict => verdict,
            }
        }
    };
    Ok(PropertyRead {
        index: i,
        said: Said::Safety(verdict),
        unmet,
    })
}

/// A path of `ts` as its first state and its steps.
type Path = (State, Vec<Step>);

/// A shortest path to the state or through the step of R that breaks `p`, if there is one.
/// Without `traced` one is `Stop::Found`.
pub(super) fn breaks(
    ts: &TransitionSystem,
    r: &mut Reached,
    p: &Property,
    traced: bool,
) -> Result<Option<Path>, Stop> {
    let roots: Vec<u32> = r.roots.iter().copied().filter(|&x| x != IDENTITY).collect();
    let search = Search::new(ts, r);
    let (level_of, fill) = (r.level_of.clone(), r.fill.clone());
    let bindings: Vec<Vec<u8>> = ts.binder_slots(&p.binders).collect();
    let path = on_set(r, |ops, whole| {
        // The states that break it or that a step of theirs does, over every binding, but for
        // `precedes`, whose paths stay where its binding lets them: its shortest path.
        let mut broken = EMPTY;
        let mut best: Option<Path> = None;
        for b in &bindings {
            let levels: Vec<usize> = (p.binders.iter().zip(b))
                .map(|(e, slot)| level_of[ts.offset(ts.entity(*e).exists) + usize::from(*slot)])
                .collect();
            let present = select_present(ops, whole, &levels);
            // The states of `s` where every one of `preds` holds, or, of the last, fails.
            let all = |ops: &mut Ops, s: u32, preds: &[&Pred], last: bool| {
                let mut cells = Vec::new();
                for pred in preds {
                    ts.pred_cells_bound(pred, &[], b, &mut cells);
                }
                let (end, rest) = preds.split_last().expect("a predicate");
                set_where(ops, s, &level_of, &fill, &cells, |s: &StateSlice| {
                    rest.iter().all(|x| ts.holds_bound(x, s, b))
                        && ts.holds_bound(end, s, b) == last
                })
            };
            let found = match &p.formula {
                Ltl::Always(x) => all(ops, present, &[&p.link, x], false)?,
                Ltl::Stable(x) => {
                    let from = all(ops, present, &[&p.link, x], true)?;
                    let to = all(ops, present, &[x], false)?;
                    steps_into(ops, from, to, &roots)
                }
                Ltl::Unchanged { when, columns } => {
                    let from = all(ops, present, &[&p.link, when], true)?;
                    let mut found = EMPTY;
                    for level in (columns.iter()).filter_map(|c| cell_of(ts, c, b)) {
                        let level = level_of[level];
                        for v in 0..ops.m.dom(level) {
                            let v = crate::lifecycle::narrow::id8(v);
                            let from = ops.select(from, level, v);
                            let same = ops.select(present, level, v);
                            let to = ops.minus(present, same);
                            let moved = steps_into(ops, from, to, &roots);
                            found = ops.m.union(found, moved);
                        }
                    }
                    found
                }
                Ltl::Precedes(x, y) => {
                    let latched = all(ops, present, &[&p.link, x], true)?;
                    let open = ops.minus(whole, latched);
                    let late = all(ops, present, &[&p.link, y], true)?;
                    let path = search.find(ts, ops, open, late)?;
                    if path.is_some() && !traced {
                        return Err(Stop::Found(Reader::Property));
                    }
                    if let Some(path) = path {
                        if (best.as_ref()).is_none_or(|b| path.1.len() < b.1.len()) {
                            best = Some(path);
                        }
                    }
                    continue;
                }
                Ltl::Eventually(_) | Ltl::LeadsTo(..) => {
                    unreachable!("a liveness form")
                }
            };
            if found != EMPTY && !traced && !ops.m.full {
                return Err(Stop::Found(Reader::Property));
            }
            broken = ops.m.union(broken, found);
        }
        match broken {
            EMPTY => Ok(best),
            _ => search.path(ts, ops, whole, broken).map(Some),
        }
    })?;
    let Some((first, mut steps)) = path else {
        return Ok(None);
    };
    if matches!(p.formula, Ltl::Stable(_) | Ltl::Unchanged { .. }) {
        let at = steps.last().map_or(&first, |s| &s.2);
        let breaking = (ts.moves(at))
            .filter(|m| *m.next != **at)
            .find(|m| bindings.iter().any(|b| ts.step_breaks(p, b, at, &m.next)));
        let m = breaking.ok_or(Stop::NoTrace)?;
        steps.push((m.act, m.params, m.next));
    }
    Ok(Some((first, steps)))
}

/// The states of `from` with a step into `to`.
fn steps_into(ops: &mut Ops, from: u32, to: u32, roots: &[u32]) -> u32 {
    if from == EMPTY || to == EMPTY {
        return EMPTY;
    }
    let mut out = EMPTY;
    for &root in roots {
        let p = ops.pre(to, root);
        let p = ops.and(from, p);
        out = ops.m.union(out, p);
    }
    out
}

/// The cell `term`, a column an `unchanged` names, reads at `binding`, as `term_unchanged`
/// reads it; `None` for one that never changes.
fn cell_of(ts: &TransitionSystem, term: &Term, binding: &[u8]) -> Option<usize> {
    match term {
        Term::Slot {
            var,
            at: At::Bound(k),
        } => Some(ts.offset(*var) + usize::from(binding[usize::from(*k)])),
        Term::Now => ts.now.map(|now| ts.offset(now)),
        _ => None,
    }
}

/// The `shadow` twin: explicit BFS on the same system, its set held to the engine's, and the
/// verdict, the length of the trace and the unmet premise to its own. `None` is a liveness form
/// the engine left to explicit BFS for its lasso.
#[cfg(feature = "shadow")]
fn twin(
    sys: &TransitionSystem,
    i: usize,
    caps: Caps,
    how: How,
    reached: &Reached,
    read: Option<&PropertyRead>,
) {
    use crate::shadow::{compared, skipped, Skip, Twin};
    let twin = match sys.properties()[i].formula.kind().is_liveness() {
        true => Twin::SymbolicLiveness,
        false => Twin::SymbolicProperty,
    };
    if how == How::MemoryLimit {
        return skipped(twin, Skip::Stopped);
    }
    if reached.count > super::bfs_states() as u128 {
        return skipped(twin, Skip::OverCap);
    }
    let caps = Caps {
        memory: None,
        deadline: None,
        ..caps.without_views()
    };
    let run = (sys.clone()).run_checking(caps, crate::lifecycle::explore::Checks::none());
    if !run.complete {
        return skipped(twin, Skip::Stopped);
    }
    super::set_twin(&run, reached);
    let why = match read {
        Some(read) => differs(sys, i, &run, read),
        None => explicit_liveness(sys, i, &run).map(|want| {
            let name = &sys.properties()[i].name;
            format!("{name} reads a counterexample, explicit BFS {want:?}")
        }),
    };
    if let Some(why) = why {
        panic!("shadow: symbolic::property: {why}");
    }
    compared(twin);
}

/// How `read` differs from what explicit BFS reads of `properties()[i]` on `run`, its complete
/// run of `sys`, if it does.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn differs(
    sys: &TransitionSystem,
    i: usize,
    run: &crate::lifecycle::ComponentRun,
    read: &PropertyRead,
) -> Option<String> {
    use crate::lifecycle::diag::StateDiag;
    let p = &sys.properties()[i];
    let unmet = sys.unmet_on_run(p, run);
    if read.unmet != unmet {
        let got = &read.unmet;
        return Some(format!(
            "{}'s premise reads {got:?}, explicit BFS {unmet:?}",
            p.name
        ));
    }
    let verdict = match &read.said {
        Said::Safety(verdict) => verdict,
        Said::Liveness(got) => {
            let want = explicit_liveness(sys, i, run);
            return (Some(*got) != want)
                .then(|| format!("{} reads {got:?}, explicit BFS {want:?}", p.name));
        }
    };
    let want = run.decide_property(i).expect("a safety form");
    // The states a trace takes: on a reduced system the lifted ones, which may be more.
    let steps = |d: &StateDiag| d.trace().map(|t| t.steps.len());
    let same = match (verdict, &want) {
        (PropertyVerdict::Holds, PropertyVerdict::Holds) => true,
        (PropertyVerdict::Violated(a), PropertyVerdict::Violated(b)) => {
            sys.reduction().is_some() || steps(a) == steps(b)
        }
        _ => false,
    };
    (!same).then(|| format!("{} reads {verdict:?}, explicit BFS {want:?}", p.name))
}

/// What explicit BFS finds of `properties()[i]`, an `eventually` or a `leads_to`, on `run`, as
/// `liveness::holds` says it.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn explicit_liveness(
    sys: &TransitionSystem,
    i: usize,
    run: &crate::lifecycle::ComponentRun,
) -> Option<LivenessRead> {
    use crate::lifecycle::Fairness;
    let holds = |fairness| {
        let verdict = run
            .decide_liveness(i, fairness)
            .expect("a certified search");
        matches!(verdict, PropertyVerdict::Holds)
    };
    if holds(Fairness::Plain) {
        return Some(LivenessRead::Holds);
    }
    let again = match sys.reduction() {
        Some(_) => run.holds_looping(i),
        None => holds(Fairness::WfNext),
    };
    again.then_some(LivenessRead::HoldsUnderWfNext)
}

/// `decide_property`'s read of `properties()[i]` of a set a test made.
#[cfg(test)]
pub(super) fn read_for_test(
    sys: &TransitionSystem,
    r: &mut Reached,
    i: usize,
    traced: bool,
) -> Result<PropertyRead, Fallback> {
    read_property(sys, r, i, Caps::new(usize::MAX, usize::MAX), traced)
}
