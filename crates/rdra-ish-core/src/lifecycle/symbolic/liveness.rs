//! `eventually` and `leads_to` decided on the engine's set (docs/design/symbolic-engine.md,
//! "Liveness on sets"), as `explore/liveness.rs` decides them on the explicit graph.
//!
//! Per binding, `N` is the states of R where the goal fails and `F` the least set that holds
//! the triggered states of `N` and is closed under the moves inside `N`. The property fails
//! when `F` holds a stop or a fair cycle. A move that changes nothing is no move here, as
//! there.
//!
//! Two searches look for a fair cycle, and a property holds only when neither finds one:
//!
//! - `Search::layers`, forward: layer `k` is the states of `F` a path reaches after `k` fair
//!   rounds, a round being a step or a disabled state of each fair instance and one move at
//!   least. An empty layer `k` proves that no path makes `k` rounds, which is what k-liveness
//!   (Claessen and Sorensson, FMCAD 2012) proves with a counter; a layer equal to the one
//!   before holds a cycle.
//! - `Search::fair_paths`, backward, the Emerson-Lei fixpoint for weak fairness: the greatest
//!   `Z` whose every state has a move into `Z` and, for each fair instance, a path inside `Z`
//!   to a state where it is disabled or steps into `Z`. The lasso of a violation is walked in
//!   it.
//!
//! Both take the moves that may lie on a cycle alone (`cyclic`), read off the learned tuples,
//! and close sets inside a constraint by saturation (`Closure`; Zhao and Ciardo, ATVA 2009).
//!
//! A lasso is a claim until `TransitionSystem::certified_lasso` replays it, holds it to fail
//! the property and to be fair, as it does an explicit run's.

use crate::fasthash::FastMap;
use crate::lifecycle::explore::{Caps, PropertyVerdict};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::lasso::{Fairness, Loop};
use crate::lifecycle::reduce::Step;
use crate::lifecycle::types::{ActId, Ltl, Pred, Property};
use crate::lifecycle::work::{EngineStop, OverWork};
use crate::lifecycle::TransitionSystem;

#[cfg(any(test, feature = "shadow"))]
use super::deadlock::reference::same;
use super::deadlock::{Moves, Ops};
use super::fit::Room;
use super::learn::{reach_seen, relation, Budget, Event, GaveUp, Reached};
use super::mdd::{Mdd, EMPTY, ONE};
use super::meter::{table_with, Part, Slot};
use super::read::{project_rows, Stop};
use super::saturate::{sources, Rels, IDENTITY};
use super::witness;

#[cfg(test)]
mod tests;

/// A path of a system from `first`, an initial state, and how it goes on: with `Loop::Back`
/// the last step returns to the state the loop starts at.
pub(crate) struct Lasso {
    pub(crate) first: State,
    pub(crate) steps: Vec<Step>,
    pub(crate) tail: Loop,
}

impl Lasso {
    /// Its states, the one a loop returns to once, and its actions
    /// (`TransitionSystem::certified_lasso`).
    pub(crate) fn path(&self) -> (Vec<State>, Vec<ActId>) {
        let mut states: Vec<State> = std::iter::once(self.first.clone())
            .chain(self.steps.iter().map(|s| s.2.clone()))
            .collect();
        if matches!(self.tail, Loop::Back { .. }) {
            states.pop();
        }
        (states, self.steps.iter().map(|s| s.0).collect())
    }
}

/// Where a behavior may stop, as `StopRule` of `explore/liveness.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stops {
    Fair(Fairness),
    /// `WF_vars(Next)` on a reduced system: also at a class that can loop inside itself
    /// (`Reduction::can_loop`).
    Looping,
}

/// A fair instance some event steps (`Property::fair_instance`), its relations merged, or one an
/// event while they are gathered.
struct Instance<M = Moves> {
    act: ActId,
    slots: Box<[u8]>,
    /// Its moves, and those that may lie on a cycle.
    moves: M,
    cyclic: M,
}

/// Why a liveness cone has no set to decide it on.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NoSet {
    /// The cost guard stopped the engine.
    Cost,
    /// The engine stopped elsewhere, or the set passes the run's state cap.
    Stop(EngineStop),
}

impl NoSet {
    const MEMORY: NoSet = NoSet::Stop(EngineStop {
        work: None,
        memory: true,
    });
    const OTHER: NoSet = NoSet::Stop(EngineStop {
        work: None,
        memory: false,
    });

    /// A stop at a work budget of `units`, on a set of at least `seen` states.
    fn at_work(units: u128, seen: u128) -> NoSet {
        NoSet::Stop(EngineStop {
            work: Some(OverWork {
                units,
                seen,
                tried: false,
            }),
            memory: false,
        })
    }
}

/// The engine's set of a liveness cone, certified.
pub(crate) struct LiveSet {
    reached: Reached,
    /// The work budget it was made under, in units.
    work: u128,
    /// The nodes the searches on it may make: what the budget has left, and on a cone that
    /// `fits`, no more than explicit BFS and its search would cost.
    room: usize,
    /// Explicit BFS can finish the cone (`fit::Room`), so a violation is its to print.
    fits: bool,
}

/// The nodes the searches may make on a cone of `count` states that explicit BFS can finish. A
/// node costs about what explicit BFS and its search spend on a state, and the slack is the
/// cost guard's (`learn::over_cost`).
fn cheaper_than_bfs(count: u128) -> u128 {
    2_500 + count
}

impl LiveSet {
    /// The set of `ts` under `caps` and the cost guard, or without the guard once an explicit
    /// run stopped (`stopped`), as a cone explicit BFS cannot finish.
    pub(crate) fn of(ts: &TransitionSystem, caps: Caps, stopped: bool) -> Result<LiveSet, NoSet> {
        let room = Room::of(caps);
        let work = super::work_of(caps);
        let budget = Budget::run(work, caps.most_counted(), room.most_states(ts, true));
        let budget = if stopped { budget.unguarded() } else { budget };
        let mut seen = 0;
        let reached = match reach_seen(ts, budget, caps.memory, &mut seen) {
            Ok(reached) if reached.count > caps.most_counted() => return Err(NoSet::OTHER),
            Ok(reached) => reached,
            Err(GaveUp::Cost) => return Err(NoSet::Cost),
            Err(why) if why.at_work() => return Err(NoSet::at_work(work, seen)),
            Err(GaveUp::Memory) => return Err(NoSet::MEMORY),
            Err(_) => return Err(NoSet::OTHER),
        };
        let fits = !stopped
            && reached.count <= room.most_states(ts, true) as u128
            && super::fit::moves(ts, &reached)
                .is_some_and(|moves| room.fits(ts, reached.count, moves, true));
        let certified = super::certified(ts, &reached);
        if reached.meter().over() {
            return Err(NoSet::MEMORY);
        }
        if certified.is_err() {
            return Err(NoSet::OTHER);
        }
        if super::stats() {
            eprintln!(
                "symbolic: liveness count={} work={} reduced={} fits={fits} {}",
                reached.count,
                reached.work,
                ts.reduction().is_some(),
                reached.meter().summary()
            );
        }
        let mut left = work.saturating_sub(reached.work) / 2;
        if fits {
            left = left.min(cheaper_than_bfs(reached.count));
        }
        Ok(LiveSet {
            reached,
            work,
            room: usize::try_from(left).unwrap_or(usize::MAX),
            fits,
        })
    }

    pub(crate) fn fits(&self) -> bool {
        self.fits
    }

    pub(crate) fn count(&self) -> u128 {
        self.reached.count
    }

    /// `lasso` within the work budget. After an `Err` the set answers no further search.
    pub(crate) fn lasso(
        &mut self,
        ts: &TransitionSystem,
        i: usize,
        rule: Stops,
    ) -> Result<Option<Lasso>, NoSet> {
        let made = self.reached.mdd.made();
        self.reached
            .mdd
            .make_at_most(made.saturating_add(self.room));
        let found = lasso(ts, &mut self.reached, i, rule);
        self.room = (self.room).saturating_sub(self.reached.mdd.made() - made);
        self.reached.mdd.make_at_most(usize::MAX);
        if super::stats() {
            let what = match &found {
                Ok(None) => "holds",
                Ok(Some(_)) => "fails",
                Err(_) => "stopped",
            };
            let looping = match rule {
                Stops::Looping => " rule=looping",
                Stops::Fair(_) => "",
            };
            eprintln!("symbolic: liveness {what} fits={}{looping}", self.fits);
        }
        match found {
            _ if self.reached.meter().over() => Err(NoSet::MEMORY),
            Ok(found) => Ok(found),
            Err(_) if self.reached.mdd.past_made => {
                Err(NoSet::at_work(self.work, self.reached.count))
            }
            Err(Stop::NoTrace) if !self.reached.mdd.full => {
                crate::shadow_assert!(
                    false,
                    "shadow: symbolic::liveness: property {i} has a fair end and no lasso, or its two searches differ"
                );
                Err(NoSet::OTHER)
            }
            Err(_) => Err(NoSet::OTHER),
        }
    }

    /// The verdict on `properties()[i]`, a safety form (`property::read_property`), under the work
    /// budget of `caps`; `None` when the reader stopped, after which the set answers no further
    /// search.
    pub(crate) fn safety(
        &mut self,
        ts: &TransitionSystem,
        i: usize,
        caps: Caps,
    ) -> Option<PropertyVerdict> {
        let read = super::property::read_property(ts, &mut self.reached, i, caps, true);
        read.ok().map(|read| read.verdict)
    }

    /// `meets`; a predicate whose rows the pool has no room for counts as met.
    pub(crate) fn meets(&self, ts: &TransitionSystem, i: usize, pred: &Pred) -> bool {
        meets(ts, &self.reached, i, pred).unwrap_or(true)
    }
}

/// The cause and the goal of a liveness property.
fn parts(p: &Property) -> (Option<&Pred>, &Pred) {
    match &p.formula {
        Ltl::Eventually(goal) => (None, goal),
        Ltl::LeadsTo(cause, goal) => (Some(cause), goal),
        other => panic!("{:?} is not a liveness form", other.kind()),
    }
}

/// The rows of R where `p` is triggered at binding `b`, with its cause.
fn triggered(ts: &TransitionSystem, r: &Reached, p: &Property, b: &[u8]) -> Result<Rows, Stop> {
    let (cause, _) = parts(p);
    let mut cells = Vec::new();
    ts.pred_cells_bound(&p.link, &[], b, &mut cells);
    if let Some(x) = cause {
        ts.pred_cells_bound(x, &[], b, &mut cells);
    }
    for (&e, &slot) in p.binders.iter().zip(b) {
        cells.push(ts.offset(ts.entity(e).exists) + usize::from(slot));
    }
    rows_where(r, &cells, |s| {
        ts.triggers(p, b, s) && cause.is_none_or(|x| ts.holds_bound(x, s, b))
    })
}

/// Whether some state of R holds the rows `properties()[i]` ranges over, linked, and `pred`
/// there: what `TransitionSystem::property_vacuity` asks of a run.
fn meets(ts: &TransitionSystem, r: &Reached, i: usize, pred: &Pred) -> Result<bool, Stop> {
    let p = Property {
        formula: Ltl::LeadsTo(pred.clone(), Pred::True),
        ..ts.properties()[i].clone()
    };
    for b in ts.binder_slots(&p.binders) {
        if triggered(ts, r, &p, &b)?.root != EMPTY {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The `shadow` twin of `LiveSet::lasso`: what explicit BFS decided of `properties()[i]` on
/// `run`'s graph. The engine may give up past a limit, as in `twin` of `symbolic/mod.rs`; on a
/// set it finished, the property fails exactly when it is `violated`, by a lasso that certifies
/// itself.
#[cfg(feature = "shadow")]
pub(crate) fn twin(run: &crate::lifecycle::ComponentRun, i: usize, rule: Stops, violated: bool) {
    let ts = &run.system;
    let read = rule != Stops::Fair(Fairness::WfNext) || ts.reduction().is_none();
    if !run.complete || !read || !super::enabled() {
        return;
    }
    let work = super::work_of(Caps::VERIFY);
    let budget = Budget::run(work, u128::MAX, super::bfs_states());
    let Ok(reached) = super::reach(ts, budget, None) else {
        return;
    };
    let room = usize::try_from(work).unwrap_or(usize::MAX);
    let Ok(found) = (LiveSet {
        reached,
        work,
        room,
        fits: false,
    })
    .lasso(ts, i, rule) else {
        return;
    };
    let name = &ts.properties()[i].name;
    assert!(
        found.is_some() == violated,
        "shadow: symbolic::liveness: {name} under {rule:?}: explicit BFS finds it violated={violated}, the engine's set does not agree",
    );
    // A lasso under `Looping` certifies itself once lifted, or is spurious.
    if let (Some(l), Stops::Fair(fairness)) = (found, rule) {
        let (states, actions) = l.path();
        let got = ts.certified_lasso(i, (states, &actions, l.tail), fairness);
        assert!(
            got.is_ok(),
            "shadow: symbolic::liveness: the lasso of {name} under {fairness:?} fails its check: {got:?}"
        );
    }
    crate::shadow::compared(crate::shadow::Twin::SymbolicLiveness);
}

/// `properties()[i]`, an `eventually` or a `leads_to`, on R under `rule`: a lasso that
/// breaks it, or `None` when it holds. With `Fairness::WfNext` `ts` is a plain system: on a
/// reduced one a class that loops inside itself is a stop too, which `Stops::Looping` reads.
fn lasso(
    ts: &TransitionSystem,
    r: &mut Reached,
    i: usize,
    rule: Stops,
) -> Result<Option<Lasso>, Stop> {
    assert!(match rule {
        Stops::Fair(Fairness::Plain) => true,
        Stops::Fair(Fairness::WfNext) => ts.reduction().is_none(),
        Stops::Looping => ts.reduction().is_some(),
    });
    let p = &ts.properties()[i];
    let kept = cyclic(ts, r);
    if r.meter().over() {
        return Err(Stop::Wide);
    }
    let mut fair: Vec<Instance<Vec<u32>>> = Vec::new();
    for ((e, &root), kept) in r.events.iter().zip(&r.roots).zip(&kept) {
        let Some(act) = r.groups[e.group].0.filter(|_| root != IDENTITY) else {
            continue;
        };
        let Some(slots) = p.fair_instance(&ts.actions()[act.index()], &e.params) else {
            continue;
        };
        let at = match (fair.iter()).position(|a| a.act == act && a.slots == slots) {
            Some(at) => at,
            None => {
                fair.push(Instance {
                    act,
                    slots,
                    moves: Vec::new(),
                    cyclic: Vec::new(),
                });
                fair.len() - 1
            }
        };
        fair[at].moves.push(root);
        fair[at].cyclic.extend(*kept);
    }
    let fair = (fair.into_iter())
        .map(|a| {
            Ok(Instance {
                act: a.act,
                slots: a.slots,
                moves: Moves::merged(r, a.moves)?,
                cyclic: Moves::merged(r, a.cyclic)?,
            })
        })
        .collect::<Result<Vec<_>, Stop>>()?;
    let looping = match (rule, ts.reduction()) {
        (Stops::Looping, Some(red)) => Some(rows_where(r, &red.class_cells(ts), |s| {
            red.class(ts, s).is_some_and(|c| red.can_loop(c))
        })?),
        _ => None,
    };
    let search = Search {
        ts,
        p,
        every: Moves::of(r)?,
        loops: Moves::merged(r, kept.into_iter().flatten().collect())?,
        fair,
        rule,
        looping,
        level_of: r.level_of.clone(),
        levels: r.level_of.len(),
        paths: witness::Search::new(ts, r)?,
    };
    let bindings: Vec<Vec<u8>> = ts.binder_slots(&p.binders).collect();
    for b in &bindings {
        let (_, goal) = parts(p);
        let mut cells = Vec::new();
        ts.pred_cells_bound(goal, &[], b, &mut cells);
        let fails = rows_where(r, &cells, |s| !ts.holds_bound(goal, s, b))?;
        let starts = triggered(ts, r, p, b)?;
        let level_of = r.level_of.clone();
        let found = witness::on_set(r, |ops, whole| {
            let n = within(ops, whole, &fails, &level_of);
            let start = within(ops, n, &starts, &level_of);
            search.binding(ops, whole, n, start)
        })?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The search of one property: its moves, and what it reads of R.
struct Search<'a> {
    ts: &'a TransitionSystem,
    p: &'a Property,
    /// Every move, and those that may lie on a cycle.
    every: Moves,
    loops: Moves,
    fair: Vec<Instance>,
    rule: Stops,
    /// The classes that can loop, under `Stops::Looping`.
    looping: Option<Rows>,
    level_of: Vec<usize>,
    levels: usize,
    paths: witness::Search,
}

impl Search<'_> {
    /// A lasso from a state of `start`, a subset of `n`, that stays in `n`. `whole` is R.
    fn binding(
        &self,
        ops: &mut Ops,
        whole: u32,
        n: u32,
        start: u32,
    ) -> Result<Option<Lasso>, Stop> {
        let mut steps = Steps::new(ops);
        let f = self.close(ops, &self.every, false, start, n);
        if f == EMPTY {
            return Ok(None);
        }
        // `F` rests on saturation alone, so it is held to one step of each move.
        let stepped = steps.post_any(ops, f, &self.every, n);
        if !ops.m.full && ops.minus(stepped, f) != EMPTY {
            return Err(Stop::NoTrace);
        }
        // Where each fair instance is enabled: a move of it leaves the state, wherever to.
        let enabled: Vec<u32> = (self.fair.iter())
            .map(|a| steps.pre_any(ops, whole, &a.moves, f))
            .collect();
        let idle = |ops: &mut Ops| enabled.iter().fold(f, |acc, &en| ops.minus(acc, en));
        let still = |ops: &mut Ops, steps: &mut Steps| {
            let on = steps.pre_any(ops, whole, &self.every, f);
            ops.minus(f, on)
        };
        let stops = match (self.rule, &self.looping) {
            (Stops::Fair(Fairness::Plain), _) => idle(ops),
            // A state with no move enables no fair instance.
            (Stops::Fair(Fairness::WfNext), _) | (Stops::Looping, None) => still(ops, &mut steps),
            (Stops::Looping, Some(looping)) => {
                let idle = idle(ops);
                let looping = within(ops, idle, looping, &self.level_of);
                let still = still(ops, &mut steps);
                ops.m.union(looping, still)
            }
        };
        let cycle = match stops == EMPTY && !self.loops.is_empty() {
            true => {
                let last = self.layers(ops, &mut steps, f, &enabled);
                // A cycle of `F` lies in the last layer, so an empty one leaves `F` to check.
                let within = if last == EMPTY { f } else { last };
                let z = self.fair_paths(ops, &mut steps, within, &enabled);
                if !ops.m.full && (z == EMPTY) != (last == EMPTY) {
                    return Err(Stop::NoTrace);
                }
                z
            }
            false => EMPTY,
        };
        if ops.m.full {
            return Err(Stop::Wide);
        }
        let ends = if stops != EMPTY { stops } else { cycle };
        if ends == EMPTY {
            return Ok(None);
        }
        // To a triggered state that reaches an end inside `F`, then to the nearest end.
        let avoid = self.close(ops, &self.every, true, ends, f);
        let from = ops.and(start, avoid);
        let (first, prefix) = self.paths.path(self.ts, ops, whole, from)?;
        let mut walk = Walk::new(first);
        walk.extend(prefix);
        walk.extend(self.paths.path_from(self.ts, ops, walk.at(), f, ends)?);
        if stops != EMPTY {
            return Ok(Some(walk.lasso(Loop::Stutter)));
        }
        self.go_round(ops, &mut steps, cycle, &enabled, walk)
            .map(Some)
    }

    /// The least set that holds `s`, a subset of `c`, closed inside `c` under `moves`, taken
    /// backward when `back`.
    fn close(&self, ops: &mut Ops, moves: &Moves, back: bool, s: u32, c: u32) -> u32 {
        let merged: Vec<u32> = moves.iter().collect();
        let got = Closure::new(ops, &merged, self.levels, back).close(ops, s, c);
        #[cfg(any(test, feature = "shadow"))]
        {
            let want = Closure::new(ops, &moves.roots, self.levels, back).close(ops, s, c);
            same(
                ops,
                got,
                want,
                "symbolic::liveness: the states of a closure",
            );
        }
        got
    }

    /// The last layer of `F`: empty when no path of `F` makes as many fair rounds as there are
    /// layers, else a set that holds every fair cycle of `F`, and one at least.
    fn layers(&self, ops: &mut Ops, steps: &mut Steps, f: u32, enabled: &[u32]) -> u32 {
        let mut z = f;
        loop {
            let before = z;
            for (a, &en) in self.fair.iter().zip(enabled) {
                let off = ops.minus(z, en);
                let stepped = steps.post_any(ops, z, &a.cyclic, z);
                let met = ops.m.union(off, stepped);
                z = self.close(ops, &self.loops, false, met, z);
            }
            let moved = steps.post_any(ops, z, &self.loops, z);
            z = self.close(ops, &self.loops, false, moved, z);
            if z == before || z == EMPTY || ops.m.full {
                return z;
            }
        }
    }

    /// The states of `z` from which a fair infinite path inside `z` starts, by moves that may
    /// lie on a cycle, and that such a path enters: empty exactly when `z` holds no fair cycle.
    fn fair_paths(&self, ops: &mut Ops, steps: &mut Steps, mut z: u32, enabled: &[u32]) -> u32 {
        loop {
            let before = z;
            // The fair instances first: one enabled all over `z` whose steps leave it empties
            // the set at once, where trimming takes a pass per move of the longest path.
            for (a, &en) in self.fair.iter().zip(enabled) {
                let off = ops.minus(z, en);
                let steps_in = steps.pre_any(ops, z, &a.cyclic, z);
                let met = ops.m.union(off, steps_in);
                z = self.close(ops, &self.loops, true, met, z);
            }
            // Drop the states with no move into the set or none out of it, until none is left.
            loop {
                let untrimmed = z;
                z = steps.pre_any(ops, z, &self.loops, z);
                z = steps.post_any(ops, z, &self.loops, z);
                if z == untrimmed || z == EMPTY || ops.m.full {
                    break;
                }
            }
            if z == before || z == EMPTY || ops.m.full {
                return z;
            }
        }
    }

    /// `walk`, which ends in `z`, a set `fair_paths` made, taken on inside `z` round a fair
    /// loop. Each round meets every fair instance, then returns to where it began when a path
    /// does; when none does, it has left that state's component for good, so the rounds end.
    fn go_round(
        &self,
        ops: &mut Ops,
        steps: &mut Steps,
        z: u32,
        enabled: &[u32],
        mut walk: Walk,
    ) -> Result<Lasso, Stop> {
        loop {
            let (from, entry) = (walk.at().clone(), walk.states());
            for (a, &en) in self.fair.iter().zip(enabled) {
                let off = ops.minus(z, en);
                let steps_in = steps.pre_any(ops, z, &a.moves, z);
                let met = ops.m.union(off, steps_in);
                walk.extend(self.paths.path_from(self.ts, ops, walk.at(), z, met)?);
                if !ops.m.contains(off, &self.paths.row(walk.at())) {
                    self.step(ops, z, &mut walk, |act, params| {
                        let action = &self.ts.actions()[act.index()];
                        act == a.act
                            && self.p.fair_instance(action, params).as_ref() == Some(&a.slots)
                    })?;
                }
            }
            if walk.states() == entry {
                self.step(ops, z, &mut walk, |_, _| true)?;
            }
            let home = ops.m.of_rows(&[&self.paths.row(&from)]);
            match self.paths.path_from(self.ts, ops, walk.at(), z, home) {
                Ok(back) => {
                    walk.extend(back);
                    return Ok(walk.lasso(Loop::Back { to: entry }));
                }
                Err(Stop::NoTrace) if !ops.m.full => {}
                Err(stop) => return Err(stop),
            }
        }
    }

    /// Takes `walk` one move into `z` that changes something and that `wanted` accepts.
    fn step(
        &self,
        ops: &Ops,
        z: u32,
        walk: &mut Walk,
        wanted: impl Fn(ActId, &[u8]) -> bool,
    ) -> Result<(), Stop> {
        let m = (self.ts.moves(walk.at()))
            .find(|m| {
                m.next != *walk.at()
                    && wanted(m.act, &m.params)
                    && ops.m.contains(z, &self.paths.row(&m.next))
            })
            .ok_or(Stop::NoTrace)?;
        walk.steps.push((m.act, m.params, m.next));
        Ok(())
    }
}

/// A lasso while it grows.
struct Walk {
    first: State,
    steps: Vec<Step>,
}

impl Walk {
    fn new(first: State) -> Walk {
        Walk {
            first,
            steps: Vec::new(),
        }
    }

    fn at(&self) -> &State {
        self.steps.last().map_or(&self.first, |s| &s.2)
    }

    fn states(&self) -> usize {
        self.steps.len() + 1
    }

    fn extend(&mut self, steps: Vec<Step>) {
        self.steps.extend(steps);
    }

    fn lasso(self, tail: Loop) -> Lasso {
        Lasso {
            first: self.first,
            steps: self.steps,
            tail,
        }
    }
}

/// Per event, the relation of its moves that may lie on a cycle; `None` when it has none.
///
/// Per cell, its values are joined by an edge per move that changes it. A cycle returns every
/// cell to its value, so a move on one changes each cell within a strongly connected part of
/// its values. A tuple that does not is dropped, and with it its edges, until none is. A cell
/// the event writes unread may hold any value before, so such a write joins every value to the
/// one written and drops nothing. On a reduced system the class moves and `recanon` write the
/// S cells beside what the tuples say, so those cells drop nothing, and an event learned split
/// keeps its composed relation whole or goes whole.
fn cyclic(ts: &TransitionSystem, r: &mut Reached) -> Vec<Option<u32>> {
    let mut opaque = vec![false; ts.width];
    if let Some(red) = ts.reduction() {
        for c in red.s_cells() {
            opaque[c] = true;
        }
    }
    let dom: Vec<usize> = (0..ts.width).map(|c| r.mdd.dom(r.level_of[c])).collect();
    // The written cells of an event that a tuple reads too: the position in the values
    // written, the cell, and the position in the key.
    let known: Vec<Vec<(usize, usize, Option<usize>)>> = (r.events.iter())
        .map(|e| {
            let reads = &r.groups[e.group].1;
            (e.written.iter().enumerate())
                .filter(|(_, &c)| !opaque[c])
                .map(|(i, &c)| (i, c, reads.iter().position(|&x| x == c)))
                .collect()
        })
        .collect();
    let mut live: Vec<Vec<bool>> = (r.events.iter())
        .map(|e| vec![true; e.tuples.len()])
        .collect();
    loop {
        // Per cell, whether value `x` leads to `y` by moves of it.
        let mut leads: Vec<Vec<bool>> = dom.iter().map(|&d| vec![false; d * d]).collect();
        for ((e, known), live) in r.events.iter().zip(&known).zip(&live) {
            for ((key, values), _) in e.tuples.iter().zip(live).filter(|(_, l)| **l) {
                for &(i, c, at) in known {
                    let y = usize::from(values[i]);
                    for x in sources(at.map(|at| key[at]), dom[c]) {
                        leads[c][x * dom[c] + y] = true;
                    }
                }
            }
        }
        for (leads, &d) in leads.iter_mut().zip(&dom) {
            for k in 0..d {
                for x in 0..d {
                    if leads[x * d + k] {
                        for y in 0..d {
                            leads[x * d + y] |= leads[k * d + y];
                        }
                    }
                }
            }
        }
        let mut dropped = false;
        for ((e, known), live) in r.events.iter().zip(&known).zip(&mut live) {
            for ((key, values), live) in e.tuples.iter().zip(live).filter(|(_, l)| **l) {
                *live = known.iter().all(|&(i, c, at)| match at {
                    None => true,
                    Some(at) => leads[c][usize::from(values[i]) * dom[c] + usize::from(key[at])],
                });
                dropped |= !*live;
            }
        }
        if !dropped {
            break;
        }
    }
    let mut out = Vec::with_capacity(r.events.len());
    for (k, live) in live.iter().enumerate() {
        let e = &r.events[k];
        let whole = r.roots[k];
        out.push(if whole == IDENTITY || !live.contains(&true) {
            None
        } else if r.split || !live.contains(&false) {
            Some(whole)
        } else {
            let tuples = (e.tuples.iter().zip(live))
                .filter(|(_, l)| **l)
                .map(|(t, _)| t.clone())
                .collect();
            let part = Event {
                group: e.group,
                params: e.params.clone(),
                written: e.written.clone(),
                tuples,
            };
            let reads = &r.groups[e.group].1;
            Some(relation(&mut r.rels, &part, reads, &r.level_of))
        });
    }
    r.rels.report();
    out
}

/// The rows of R on `cells` that `keep` accepts, as a diagram over those cells.
struct Rows {
    m: Mdd,
    root: u32,
    /// The cells, by descending level.
    cells: Vec<usize>,
}

fn rows_where(
    r: &Reached,
    cells: &[usize],
    keep: impl Fn(&StateSlice) -> bool,
) -> Result<Rows, Stop> {
    let p = project_rows(&r.mdd, r.root, &r.level_of, cells)?;
    let (cells, rows) = &*p;
    let mut s = r.fill.clone();
    let kept: Vec<&[u8]> = (rows.iter())
        .filter(|row| {
            for (&c, &v) in cells.iter().zip(*row) {
                s[c] = v;
            }
            keep(StateSlice::new(&s))
        })
        .map(Vec::as_slice)
        .collect();
    let dom = (cells.iter().rev())
        .map(|&c| r.mdd.dom(r.level_of[c]))
        .collect();
    let mut m = Mdd::new(dom).metered(r.mdd.meter(), Part::Projection);
    let root = m.of_rows(&kept);
    match m.full {
        true => Err(Stop::Wide),
        false => Ok(Rows {
            m,
            root,
            cells: cells.clone(),
        }),
    }
}

/// The states of `n` whose cells are a row of `rows`.
fn within(ops: &mut Ops, n: u32, rows: &Rows, level_of: &[usize]) -> u32 {
    fn at(
        ops: &mut Ops,
        rows: &Rows,
        top: &[usize],
        (n, q): (u32, u32),
        memo: &mut FastMap<(u32, u32), u32>,
    ) -> u32 {
        if n == EMPTY || q == EMPTY || ops.m.full {
            return EMPTY;
        }
        if q == ONE {
            return n;
        }
        if let Some(&x) = memo.get(&(n, q)) {
            return x;
        }
        let l = ops.m.level(n);
        let here = top[rows.m.level(q)] == l;
        let ch: Vec<u32> = (0..ops.m.dom(l))
            .map(|v| {
                let k = if here { rows.m.kid(q, v) } else { q };
                let kid = ops.m.kid(n, v);
                at(ops, rows, top, (kid, k), memo)
            })
            .collect();
        let x = ops.m.mk(l, &ch);
        memo.insert((n, q), x);
        x
    }
    // Per level of `rows`, the level of its cell in the set.
    let top: Vec<usize> = rows.cells.iter().rev().map(|&c| level_of[c]).collect();
    at(ops, rows, &top, (n, rows.root), &mut FastMap::default())
}

/// The images of a set under moves that change something, with their memos.
struct Steps<'a> {
    rels: &'a Rels,
    pre: FastMap<(u32, u32), u32>,
    post: FastMap<(u32, u32), u32>,
    slot: Option<Slot>,
}

impl<'a> Steps<'a> {
    fn new(ops: &Ops<'a>) -> Steps<'a> {
        Steps {
            rels: ops.rels,
            pre: FastMap::default(),
            post: FastMap::default(),
            slot: ops.m.meter().map(|m| m.slot(Part::Memos)),
        }
    }

    fn fits(&mut self, m: &mut Mdd) -> bool {
        let (p, q) = (&self.pre, &self.post);
        if p.len() < p.capacity() && q.len() < q.capacity() {
            return !m.full;
        }
        let bytes = table_with::<((u32, u32), u32)>(p.len(), p.capacity(), 1)
            + table_with::<((u32, u32), u32)>(q.len(), q.capacity(), 1);
        m.full |= !self.slot.as_mut().is_none_or(|s| s.set(bytes));
        !m.full
    }

    /// The states of `of` with a move of one of `rels` into `s`.
    fn pre_any(&mut self, ops: &mut Ops, s: u32, rels: &Moves, of: u32) -> u32 {
        self.any(ops, s, rels, of, true)
    }

    /// The states of `of` a move of one of `rels` leads to from `s`.
    fn post_any(&mut self, ops: &mut Ops, s: u32, rels: &Moves, of: u32) -> u32 {
        self.any(ops, s, rels, of, false)
    }

    /// `pre_any` (when `back`) or `post_any`.
    fn any(&mut self, ops: &mut Ops, s: u32, rels: &Moves, of: u32, back: bool) -> u32 {
        let got = self.each(ops, s, rels.iter(), of, back);
        #[cfg(any(test, feature = "shadow"))]
        {
            let want = self.each(ops, s, rels.roots.iter().copied(), of, back);
            same(ops, got, want, "symbolic::liveness: the states a step away");
        }
        got
    }

    /// The states of `of` a step of one of `rels` away from `s`, joined one relation at a time.
    fn each(
        &mut self,
        ops: &mut Ops,
        s: u32,
        rels: impl Iterator<Item = u32>,
        of: u32,
        back: bool,
    ) -> u32 {
        let mut out = EMPTY;
        for r in rels {
            let p = self.step(ops, s, r, back);
            let p = ops.and(p, of);
            out = ops.m.union(out, p);
        }
        out
    }

    /// `Ops::pre` (when `back`) or `Ops::post` of `s` under relation node `r`, by the moves
    /// that change a level alone: nothing above has changed yet, so `IDENTITY` moves nothing.
    fn step(&mut self, ops: &mut Ops, s: u32, r: u32, back: bool) -> u32 {
        if s == EMPTY || r == IDENTITY || ops.m.full {
            return EMPTY;
        }
        let memo = if back { &self.pre } else { &self.post };
        if let Some(&x) = memo.get(&(s, r)) {
            return x;
        }
        let l = ops.m.level(s);
        let d = ops.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (v, c) in ch.iter_mut().enumerate() {
                let k = ops.m.kid(s, v);
                *c = self.step(ops, k, r, back);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                let y = usize::from(y);
                for x in sources(x, d) {
                    let (from, to) = if back { (y, x) } else { (x, y) };
                    let k = ops.m.kid(s, from);
                    let got = match (x == y, back) {
                        (true, _) => self.step(ops, k, below, back),
                        (false, true) => ops.pre(k, below),
                        (false, false) => ops.post(k, below),
                    };
                    ch[to] = ops.m.union(ch[to], got);
                }
            }
        }
        let t = ops.m.mk(l, &ch);
        if self.fits(ops.m) {
            let memo = if back { &mut self.pre } else { &mut self.post };
            memo.insert((s, r), t);
        }
        t
    }
}

/// Constrained saturation: the least set that holds a set and is closed under the moves of
/// `roots`, taken backward when `back`, that stay inside a constraint.
struct Closure<'a> {
    rels: &'a Rels,
    by_top: Vec<Vec<u32>>,
    back: bool,
    /// Per set and constraint, the closure.
    closed: FastMap<(u32, u32), u32>,
    /// Per set, constraint and relation node, the image, closed.
    image: FastMap<(u32, u32, u32), u32>,
    slot: Option<Slot>,
}

impl<'a> Closure<'a> {
    fn new(ops: &Ops<'a>, roots: &[u32], levels: usize, back: bool) -> Closure<'a> {
        let rels = ops.rels;
        let mut by_top = vec![Vec::new(); levels];
        for &r in roots {
            by_top[rels.lvl[r as usize]].push(r);
        }
        Closure {
            rels,
            by_top,
            back,
            closed: FastMap::default(),
            image: FastMap::default(),
            slot: ops.m.meter().map(|m| m.slot(Part::Memos)),
        }
    }

    fn fits(&mut self, m: &mut Mdd) -> bool {
        let (c, i) = (&self.closed, &self.image);
        if c.len() + 2 <= c.capacity() && i.len() < i.capacity() {
            return !m.full;
        }
        let bytes = table_with::<((u32, u32), u32)>(c.len(), c.capacity(), 2)
            + table_with::<((u32, u32, u32), u32)>(i.len(), i.capacity(), 1);
        m.full |= !self.slot.as_mut().is_none_or(|s| s.set(bytes));
        !m.full
    }

    /// The closure of `s`, a subset of `c`, inside `c`.
    fn close(&mut self, ops: &mut Ops, s: u32, c: u32) -> u32 {
        if s <= ONE || s == c || ops.m.full {
            return s;
        }
        if let Some(&x) = self.closed.get(&(s, c)) {
            return x;
        }
        let l = ops.m.level(s);
        let within: Vec<u32> = ops.m.kids(c).to_vec();
        let mut ch: Vec<u32> = ops.m.kids(s).to_vec();
        for (k, &c) in ch.iter_mut().zip(&within) {
            *k = self.close(ops, *k, c);
        }
        let rels = self.rels;
        let roots = self.by_top[l].clone();
        let mut changed = !roots.is_empty();
        while changed && !ops.m.full {
            changed = false;
            for &r in &roots {
                for &(x, y, below) in &rels.ents[r as usize] {
                    let y = usize::from(y);
                    for x in sources(x, ch.len()) {
                        let (from, to) = if self.back { (y, x) } else { (x, y) };
                        if ch[from] == EMPTY || ch[to] == within[to] {
                            continue;
                        }
                        let got = self.step(ops, ch[from], within[to], below);
                        let u = ops.m.union(ch[to], got);
                        if u != ch[to] {
                            ch[to] = u;
                            changed = true;
                        }
                    }
                }
            }
        }
        let t = ops.m.mk(l, &ch);
        if self.fits(ops.m) {
            self.closed.insert((s, c), t);
            self.closed.insert((t, c), t);
        }
        t
    }

    /// The image of `s` under relation node `r` inside `c`, closed inside `c`.
    fn step(&mut self, ops: &mut Ops, s: u32, c: u32, r: u32) -> u32 {
        if s == EMPTY || c == EMPTY || ops.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            let t = ops.and(s, c);
            return self.close(ops, t, c);
        }
        if let Some(&x) = self.image.get(&(s, c, r)) {
            return x;
        }
        let l = ops.m.level(s);
        let d = ops.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (v, k) in ch.iter_mut().enumerate() {
                let (s, c) = (ops.m.kid(s, v), ops.m.kid(c, v));
                *k = self.step(ops, s, c, r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                let y = usize::from(y);
                for x in sources(x, d) {
                    let (from, to) = if self.back { (y, x) } else { (x, y) };
                    let (s, c) = (ops.m.kid(s, from), ops.m.kid(c, to));
                    let got = self.step(ops, s, c, below);
                    ch[to] = ops.m.union(ch[to], got);
                }
            }
        }
        let t = ops.m.mk(l, &ch);
        let t = self.close(ops, t, c);
        if self.fits(ops.m) {
            self.image.insert((s, c, r), t);
        }
        t
    }
}
