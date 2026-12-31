//! The readers of stage 1.2 of docs/design/symbolic-engine.md: what a cone's checks read, read
//! off the engine's reachable set R (`learn::Reached`) instead of the explicit graph.
//!
//! A reader of states projects R onto the cells it reads, fills each distinct row into a whole
//! state (the cells it does not read from an initial state), and runs the existing reader code
//! on those states, so its semantics are the explicit run's. A reader of moves projects R onto
//! the cells the action reads and writes and the cells the reader reads, and steps each row by
//! the moves learned for its projection onto the action's reads: every projection of R onto
//! them was asked of the move generator (`learn.rs`), so these are the moves of every state of
//! R, the moves that write nothing included. A cell outside the projection is one the move
//! leaves as it is and the reader does not read, so a source and its successor agree on it.
//!
//! On a reduced system R is the reduced run's set, and an action's moves are those explicit BFS
//! labels with it (`moves_of_into`): a T action's are its group's, the recanon included. The
//! class moves, which explicit BFS labels with S actions, stand in no action's moves here:
//! `decide` lets no reader read an S action (`Fallback::SAction`). The deadlock reader reads
//! them through the relations.

use std::cmp::Reverse;

use crate::fasthash::FastMap;
use crate::lifecycle::cone::Target;
use crate::lifecycle::diag::Diag;
use crate::lifecycle::explore::{Checks, Ends, StoredRun};
use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::findings::{ActionRuns, ArmTaken, Runs, TakesArm, ValueWitness};
use crate::lifecycle::held::{HeldColumns, HeldValues, Seeing};
use crate::lifecycle::types::{ActId, Effect, EntId, Pred, Value, VarId};
use crate::lifecycle::{States, TransitionSystem};

use super::learn::{rows_bytes, Reached};
use super::mdd::Mdd;
use super::meter::{boxed, vec, Part, Slot};

#[cfg(test)]
mod guarded_arms;

/// The most distinct rows a reader reads of one projection when the run has no memory pool:
/// past it the cone runs explicitly. Under a pool the pool alone bounds them (`Held`). Every
/// command of the CLI charges its runs to a pool (`MemoryPool::unlimited`), so only the tests and a caller
/// of the library with no pool read this cap.
pub(super) const ROW_CAP: u128 = 1 << 20;

/// A projection's cells, by descending level, and its distinct rows on them.
pub(super) type Rows = (Vec<usize>, Vec<Vec<u8>>);

/// What a reader holds of R, charged to the engine's meter as a projection while it holds it.
pub(super) struct Held<T> {
    value: T,
    _slot: Option<Slot>,
}

impl<T> Held<T> {
    /// What it holds, no longer charged.
    pub(super) fn into_inner(self) -> T {
        self.value
    }
}

impl<T> std::ops::Deref for Held<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

/// A slot of `m`'s meter holding `bytes`, when the meter charges a pool; `None` with no pool.
/// A refusal stops the reader (`Stop::Wide`) and leaves the meter over, so the cone gives up
/// for memory (`decide`).
fn charge(m: &Mdd, bytes: u64) -> Result<Option<Slot>, Stop> {
    let Some(meter) = m.meter().filter(|m| m.pooled()) else {
        return Ok(None);
    };
    let mut slot = meter.slot(Part::Projection);
    match slot.set(bytes) {
        true => Ok(Some(slot)),
        false => Err(Stop::Wide),
    }
}

/// Why a reader stopped short of a verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// A projection passed the memory pool, or `ROW_CAP` rows with no pool, or a diagram the
    /// most nodes its numbers name.
    Wide,
    /// The reader found a finding, which explicit BFS reports with its trace.
    Found(Reader),
    /// The engine found no path to a finding's state (`witness::Search::path`): a bug of the
    /// engine, on which the cone runs explicitly.
    NoTrace,
}

/// The readers, in the order they read (#256's gate order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reader {
    /// A state of a state model no reachable state holds (`NoWitness`).
    Witness,
    /// An action that never runs (`NeverRuns`).
    Runs,
    /// A violated invariant.
    Invariant,
    /// A violated after-assert.
    After,
    /// A `.when` arm never taken (`ArmNeverTaken`, `ValueNeverChosen`).
    Arm,
    /// An instance that can get stuck (`Deadlock`, N14).
    Deadlock,
    /// A rule or an assert no reachable state or step meets (`VacuousRule`).
    Vacuity,
    /// A `can_reach` some triggered instance cannot meet (`GoalUnreachable`, N8).
    Reach,
    /// A violated `always`, `stable`, `unchanged` or `precedes` (`property.rs`).
    Property,
}

impl Reader {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Reader::Witness => "witness",
            Reader::Runs => "runs",
            Reader::Invariant => "invariant",
            Reader::After => "after",
            Reader::Arm => "arm",
            Reader::Deadlock => "deadlock",
            Reader::Vacuity => "vacuity",
            Reader::Reach => "reach",
            Reader::Property => "property",
        }
    }
}

/// One learned move: its binding, the cells it writes, and the values it writes there.
type Mv<'a> = (&'a [u8], &'a [usize], &'a [u8]);
/// Per projection onto a group's reads, its moves.
type ByKey<'a> = FastMap<&'a [u8], Vec<Mv<'a>>>;

/// The moves of one action, as explicit BFS labels them.
#[derive(Default)]
struct ActMoves<'a> {
    /// Per group they were learned in, the action's one or one per binding (`learn::refine`):
    /// the group, and per projection onto its reads, the moves.
    groups: Vec<(usize, ByKey<'a>)>,
    /// The cells the groups read.
    reads: Vec<usize>,
    /// The cells the moves write.
    writes: Vec<usize>,
}

impl ActMoves<'_> {
    /// Whether the action has a move.
    fn any(&self) -> bool {
        self.groups.iter().any(|(_, by_key)| !by_key.is_empty())
    }
}

/// R and the moves learned from it, as the readers read them.
pub(super) struct View<'a> {
    pub(super) ts: &'a TransitionSystem,
    r: &'a Reached,
    /// Per action, its moves: on a reduced system, a T action's.
    acts: Vec<ActMoves<'a>>,
}

impl<'a> View<'a> {
    /// Whether the memory pool refused what a reader would hold, which voids the decision.
    #[cfg(feature = "shadow")]
    pub(super) fn over(&self) -> bool {
        self.r.meter().over()
    }

    pub(super) fn new(ts: &'a TransitionSystem, r: &'a Reached) -> View<'a> {
        let mut acts: Vec<ActMoves> = (0..ts.actions.len()).map(|_| ActMoves::default()).collect();
        let mut add = |g: usize, params: &'a [u8], key: &'a [u8], written: &'a [usize], values| {
            // The class moves are no action's (`Fallback::SAction`).
            let Some(act) = r.groups[g].0 else { return };
            let a = &mut acts[act.index()];
            let at = match a.groups.iter().position(|(h, _)| *h == g) {
                Some(at) => at,
                None => {
                    a.groups.push((g, FastMap::default()));
                    a.reads.extend_from_slice(&r.groups[g].1);
                    a.groups.len() - 1
                }
            };
            (a.groups[at].1)
                .entry(key)
                .or_default()
                .push((params, written, values));
            a.writes.extend_from_slice(written);
        };
        for e in &r.events {
            for (key, values) in &e.tuples {
                add(e.group, &e.params, key, &e.written, values);
            }
        }
        for (g, params, key) in &r.loops {
            add(*g, params, key, &[], &[]);
        }
        for a in &mut acts {
            a.groups.sort_unstable_by_key(|(g, _)| *g);
            a.reads.sort_unstable();
            a.reads.dedup();
            a.writes.sort_unstable();
            a.writes.dedup();
        }
        View { ts, r, acts }
    }

    /// Whether some state of R has a move of `act`, one that writes nothing included.
    pub(super) fn runs(&self, act: ActId) -> bool {
        self.no_s_action(act);
        self.acts[act.index()].any()
    }

    /// `decide` lets no reader read an S action of a reduced system, whose moves are the class
    /// moves it labels (`Fallback::SAction`).
    fn no_s_action(&self, act: ActId) {
        debug_assert!(
            !self.ts.reduction().is_some_and(|r| r.skips(act)),
            "a reader read the S action {}",
            self.ts.actions[act.index()].name
        );
    }

    /// Whether `act` is learned split and `extra` holds an S cell.
    fn reads_split_s(&self, act: ActId, extra: &[usize]) -> bool {
        let Some(r) = self.ts.reduction() else {
            return false;
        };
        let split = r.rises() && !r.skips(act) && !r.is_steady(act);
        split && r.s_cells().iter().any(|c| extra.contains(c))
    }

    /// R on `cells`: its distinct rows, each filled into a whole state.
    pub(super) fn states(&self, cells: &[usize]) -> Result<Held<Vec<State>>, Stop> {
        let p = self.project(cells)?;
        let (cells, rows) = &*p;
        let n = rows.len();
        let bytes = vec::<State>(n) + n as u64 * boxed(self.r.fill.len());
        let slot = charge(&self.r.mdd, bytes)?;
        let fill = |row: &Vec<u8>| {
            let mut s = self.r.fill.clone();
            for (&c, &v) in cells.iter().zip(row) {
                s[c] = v;
            }
            State(s.into_boxed_slice())
        };
        Ok(Held {
            value: rows.iter().map(fill).collect(),
            _slot: slot,
        })
    }

    /// `states`, stored.
    pub(super) fn stored(&self, cells: &[usize]) -> Result<Held<States>, Stop> {
        let Held { value, _slot } = self.states(cells)?;
        Ok(Held {
            value: value.into_iter().collect(),
            _slot,
        })
    }

    /// The distinct rows of R on `cells`, by descending level, and the cells in that order.
    fn project(&self, cells: &[usize]) -> Result<Held<Rows>, Stop> {
        project_rows(&self.r.mdd, self.r.root, &self.r.level_of, cells)
    }

    /// Each move of `act` from a state of R: `f(cells, source, binding, successor)` until it
    /// returns true, where the source is R's row on `cells`, filled. Returns whether it did. A state's moves are those of its projection onto each
    /// group's reads, so the moves are read group by group, and within a group by the cells
    /// they write: per group and written cells, on R's projection onto the cells the group
    /// reads, those it writes and `extra`. `f` reads `extra`, the written cells and whether the
    /// successor differs, which it can only on a written cell, so the cells outside that
    /// projection, filled from an initial state, change nothing it returns. A move writes the
    /// cells of its binding's slots, so a projection per written cells has fewer rows than one
    /// onto every slot the action's moves write. A move two groups of one binding share
    /// (`lift.rs`) may be read once per group.
    pub(super) fn each_move(
        &self,
        act: ActId,
        extra: &[usize],
        mut f: impl FnMut(&[usize], &StateSlice, &[u8], &StateSlice) -> bool,
    ) -> Result<bool, Stop> {
        self.no_s_action(act);
        // A split action's moves here are its raw moves (`learn/split.rs`): their S cells are
        // the source's, not the representative a move that changes the inputs enters. A
        // reader that reads an S cell reads them on no projection here.
        if self.r.split && self.reads_split_s(act, extra) {
            return Err(Stop::Wide);
        }
        let a = &self.acts[act.index()];
        let mut key = Vec::new();
        for (g, by_key) in &a.groups {
            let reads = &self.r.groups[*g].1;
            let mut writes: Vec<&[usize]> = (by_key.values().flatten())
                .map(|(_, written, _)| *written)
                .collect();
            writes.sort_unstable();
            writes.dedup();
            for w in writes {
                let mut cells = reads.clone();
                cells.extend_from_slice(w);
                cells.extend_from_slice(extra);
                for s in self.states(&cells)?.iter() {
                    key.clear();
                    key.extend(reads.iter().map(|&c| s.0[c]));
                    let Some(moves) = by_key.get(&key[..]) else {
                        continue;
                    };
                    for &(params, written, values) in moves {
                        if written != w {
                            continue;
                        }
                        let mut t = s.clone();
                        for (&c, &v) in written.iter().zip(values) {
                            t.0[c] = v;
                        }
                        if f(&cells, s, params, &t) {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        Ok(false)
    }
}

/// The distinct rows of the set `root` of `m`, R's diagram whose levels `level_of` gives per
/// cell, on `cells`, by descending level, and the cells in that order, charged to `m`'s meter
/// while held. Past what its pool lets the rows hold, or past `ROW_CAP` rows with no pool,
/// `Stop::Wide`.
pub(super) fn project_rows(
    m: &Mdd,
    root: u32,
    level_of: &[usize],
    cells: &[usize],
) -> Result<Held<Rows>, Stop> {
    let mut cells = cells.to_vec();
    cells.sort_by_key(|&c| Reverse(level_of[c]));
    cells.dedup();
    let k = cells.len();
    let mut at = vec![None; m.levels()];
    for (i, &c) in cells.iter().enumerate() {
        at[level_of[c]] = Some(k - 1 - i);
    }
    let dom = (0..k).map(|l| m.dom(level_of[cells[k - 1 - l]])).collect();
    // The projection's diagram is charged as the set's is; a refusal leaves it full.
    let mut p = Mdd::new(dom).metered(m.meter(), Part::Projection);
    let root = m.project(root, &mut p, &at);
    let Some(n) = p.count(root).filter(|_| !p.full) else {
        return Err(Stop::Wide);
    };
    let slot = charge(m, rows_bytes(n, k))?;
    if slot.is_none() && n > ROW_CAP {
        return Err(Stop::Wide);
    }
    Ok(Held {
        value: (cells, p.rows_of(root, n)),
        _slot: slot,
    })
}

/// The cells of every slot of `var`.
fn cells_of(ts: &TransitionSystem, var: VarId, out: &mut Vec<usize>) {
    let at = ts.offset(var);
    out.extend(at..at + ts.slots_of(&ts.var(var).kind));
}

/// The cells of every slot of each var `pred` reads and of each binder's existence.
pub(super) fn pred_cells(ts: &TransitionSystem, binders: &[EntId], preds: &[&Pred]) -> Vec<usize> {
    let mut vars = crate::lifecycle::cone::VarSet::new();
    for pred in preds {
        ts.pred_reads(pred, &mut vars);
    }
    vars.extend(binders.iter().map(|e| ts.entity(*e).exists));
    let mut out = Vec::new();
    for &v in vars.iter() {
        cells_of(ts, v, &mut out);
    }
    out
}

/// The cells the arms of `e` read of a state and its successor (`guarded_arms_with`): every
/// slot of `e`'s existence and of each column a transition or a choice on `e` sets.
fn arm_cells(ts: &TransitionSystem, e: EntId) -> Vec<usize> {
    let mut vars: Vec<VarId> = Vec::new();
    for action in &ts.actions {
        for effect in &action.effects {
            let (Effect::Transition { var, param, .. } | Effect::Choose { var, param, .. }) =
                effect
            else {
                continue;
            };
            if action.params[usize::from(*param)].entity == e && !vars.contains(var) {
                vars.push(*var);
            }
        }
    }
    let mut out = Vec::new();
    cells_of(ts, ts.entity(e).exists, &mut out);
    for v in vars {
        cells_of(ts, v, &mut out);
    }
    out
}

/// `state_model_findings`' witnesses of `e` on R, a `NoWitness` among them a finding.
pub(super) fn witnesses(v: &View, e: EntId) -> Result<Vec<ValueWitness>, Stop> {
    let ts = v.ts;
    let targets = ts.state_model_values(e);
    let mut cells = Vec::new();
    cells_of(ts, ts.entity(e).exists, &mut cells);
    for &(var, _) in &targets {
        cells_of(ts, var, &mut cells);
    }
    Ok(ts.witnesses(e, &targets, &*v.stored(&cells)?, true))
}

/// The values the rows of `e` hold on R (`TransitionSystem::held_values`): a projection per
/// slot, enum column and nullable column.
pub(super) fn held(v: &View, e: EntId) -> Result<HeldValues, Stop> {
    let ts = v.ts;
    let columns = HeldColumns::of(ts, e);
    let mut seeing = Seeing::new(ts, &columns);
    for slot in 0..ts.slots(e) {
        let cell = |var: VarId| ts.offset(var) + slot;
        let exists = cell(ts.entity(e).exists);
        for (i, &column) in columns.enums.iter().enumerate() {
            for s in v.states(&[exists, cell(column)])?.iter() {
                if s.is_present(ts, e, slot) {
                    seeing.value(i, s.get(ts, column, slot));
                }
            }
            for (j, &nullable) in columns.nullable.iter().enumerate() {
                for s in v.states(&[exists, cell(column), cell(nullable)])?.iter() {
                    if s.is_present(ts, e, slot) {
                        let at = seeing.value(i, s.get(ts, column, slot));
                        at[j].insert(s.get(ts, nullable, slot));
                    }
                }
            }
        }
    }
    Ok(seeing.done())
}

/// `state_model_findings`' runs of `e` on R. Why an action never runs is read on R's projection
/// onto the cells a step of it reads, which is all the scan of its guards reads of a state.
pub(super) fn runs(v: &View, e: EntId) -> Result<Vec<ActionRuns>, Stop> {
    let ts = v.ts;
    let read = |act: ActId| {
        let runs = match v.runs(act) {
            true => Runs::Fired,
            false => {
                let states = v.states(&ts.cells_read([act]))?;
                Runs::Never(Box::new(ts.never_runs(act, states.iter().map(|s| &**s))))
            }
        };
        Ok(ActionRuns { act, runs })
    };
    ts.kept_actions(e).map(read).collect()
}

/// Whether some state of R has a binding of `binders` whose slots are present and where `pred`
/// is `holds`. Only the binders `read` marks range over their slots; the others stay at slot
/// 0 and need not be present, as in `TransitionSystem::meets`. Each binding is read on its own:
/// on R's projection onto the read binders' existence at their slots and the cells `pred`
/// reads with the binders fixed there (`pred_cells_bound`), a slot term at a binder one cell
/// where the whole of `pred` reads every slot of its var. The cells outside that projection,
/// filled from an initial state, change nothing `pred` reads at that binding.
pub(super) fn some_binding(
    v: &View,
    binders: &[EntId],
    read: &[bool],
    pred: &Pred,
    holds: bool,
) -> Result<bool, Stop> {
    Ok(binding_at(v, binders, read, pred, holds)?.is_some())
}

/// `some_binding`, with where it found one: the cells read there and R's row on them.
fn binding_at(
    v: &View,
    binders: &[EntId],
    read: &[bool],
    pred: &Pred,
    holds: bool,
) -> Result<Option<Seen>, Stop> {
    let ts = v.ts;
    let mut binding = vec![0u8; binders.len()];
    let mut env = Env::new(&[]);
    loop {
        let rows = || (binders.iter().zip(&binding).zip(read)).filter(|(_, r)| **r);
        let mut cells: Vec<usize> = rows()
            .map(|((e, &slot), _)| ts.offset(ts.entity(*e).exists) + usize::from(slot))
            .collect();
        ts.pred_cells_bound(pred, &[], &binding, &mut cells);
        for s in v.states(&cells)?.iter() {
            let present = rows().all(|((e, &slot), _)| s.is_present(ts, *e, usize::from(slot)));
            env.bound.clone_from(&binding);
            if present && ts.eval(pred, s, &mut env) == holds {
                return Ok(Some(seen(&cells, s)));
            }
        }
        // The next binding, the last read binder first.
        let Some(k) = (0..binding.len())
            .rev()
            .find(|&k| read[k] && usize::from(binding[k]) + 1 < ts.slots(binders[k]))
        else {
            return Ok(None);
        };
        binding[k] += 1;
        for later in (k + 1..binding.len()).filter(|&l| read[l]) {
            binding[later] = 0;
        }
    }
}

/// Where a reader saw a finding: cells, and R's row on them.
pub(super) type Seen = (Vec<usize>, Vec<u8>);

fn seen(cells: &[usize], s: &StateSlice) -> Seen {
    (cells.to_vec(), cells.iter().map(|&c| s.0[c]).collect())
}

/// A state of R that breaks `invariants()[inv]`: the cells it was read on, and its row there.
pub(super) struct RuleBroken {
    pub(super) inv: usize,
    pub(super) at: Seen,
}

/// A step from a state of R that changes the state and breaks `after_asserts()[after]`: its
/// action and binding, the cells its source was read on, and the source's row there.
pub(super) struct AssertBroken {
    pub(super) after: usize,
    pub(super) act: ActId,
    pub(super) params: Box<[u8]>,
    pub(super) from: Seen,
}

/// Whether a state of R breaks an invariant `checks` reads: its body fails at some binding of
/// present slots of its binders (`find_violation`), each binding read on its own
/// (`some_binding`). With `every`, each rule broken, where it was seen; without, the first
/// is `Stop::Found`.
pub(super) fn invariants(v: &View, checks: &Checks, every: bool) -> Result<Vec<RuleBroken>, Stop> {
    let ts = v.ts;
    let mut out = Vec::new();
    for (i, inv) in ts.invariants.iter().enumerate() {
        if !checks.reads(&inv.name) {
            continue;
        }
        let read = vec![true; inv.binders.len()];
        if let Some(at) = binding_at(v, &inv.binders, &read, &inv.body, false)? {
            if !every {
                #[cfg(feature = "shadow")]
                super::reference::invariants_twin(v, checks, true);
                return Err(Stop::Found(Reader::Invariant));
            }
            out.push(RuleBroken { inv: i, at });
        }
    }
    // The twin compares a call only where the reader read a rule.
    #[cfg(feature = "shadow")]
    if (ts.invariants.iter()).any(|inv| checks.reads(&inv.name)) {
        super::reference::invariants_twin(v, checks, !out.is_empty());
    }
    Ok(out)
}

/// Whether a step of R that changes the state breaks an after-assert `checks` reads. With
/// `every`, each assert broken, at its first step read; without, the first is
/// `Stop::Found`.
pub(super) fn afters(v: &View, checks: &Checks, every: bool) -> Result<Vec<AssertBroken>, Stop> {
    let ts = v.ts;
    let mut out = Vec::new();
    for (i, a) in ts.after.iter().enumerate() {
        if !checks.reads(&a.name) {
            continue;
        }
        let mut acts: Vec<ActId> = a.steps.iter().map(|s| s.act).collect();
        acts.sort_unstable();
        acts.dedup();
        for act in acts {
            // `after_violation` reads every step of `act`.
            let mut cells = Vec::new();
            for step in a.steps.iter().filter(|s| s.act == act) {
                cells.extend(pred_cells(ts, &step.binders, &[&step.post]));
            }
            let mut found = None;
            let broken = v.each_move(act, &cells, |read, s, params, t| {
                let broken = s != t && ts.after_violation(i, act, params, t).is_some();
                if broken {
                    found = Some((params.into(), seen(read, s)));
                }
                broken
            })?;
            if broken && !every {
                return Err(Stop::Found(Reader::After));
            }
            if let Some((params, from)) = found {
                out.push(AssertBroken {
                    after: i,
                    act,
                    params,
                    from,
                });
                break;
            }
        }
    }
    Ok(out)
}

/// `state_model_findings`' arms of `e` on R, an arm never taken among them a finding.
pub(super) fn arms(v: &View, e: EntId) -> Result<Vec<ArmTaken>, Stop> {
    let ts = v.ts;
    let cells = arm_cells(ts, e);
    let stop = std::cell::Cell::new(None);
    let taken_by =
        |act: ActId, takes: TakesArm<'_>| match v
            .each_move(act, &cells, |_, s, params, t| takes(s, params, t))
        {
            Ok(taken) => (v.runs(act), taken),
            Err(why) => {
                stop.set(Some(why));
                (true, true)
            }
        };
    let any_state = |held: &dyn Fn(&StateSlice) -> bool| match v.states(&cells) {
        Ok(states) => states.iter().any(|s| held(s)),
        Err(why) => {
            stop.set(Some(why));
            true
        }
    };
    let found = ts.guarded_arms_with(e, true, taken_by, any_state);
    match stop.get() {
        Some(why) => Err(why),
        None => Ok(found),
    }
}

/// What the vacuity of a rule or an assert reads of a run (`TransitionSystem::vacuity`), read
/// off R: each premise of a rule per binding, and the ends of an assert's steps.
pub(super) struct SetRun<'a> {
    view: &'a View<'a>,
    checks: &'a Checks,
    /// One state of R, which no premise reads; or, for the `shadow` twin, R on the cells of
    /// every premise of the rule, which `whole` reads them on.
    stored: States,
    whole: bool,
    ends: Vec<(ActId, Vec<EntId>, Ends)>,
    /// Why a premise could not be read, which voids the verdict (`vacuous`).
    stop: std::cell::Cell<Option<Stop>>,
}

impl<'a> SetRun<'a> {
    /// The `shadow` twin's run: the premises read on `stored`, R on every premise's cells.
    #[cfg(feature = "shadow")]
    pub(super) fn whole(view: &'a View<'a>, checks: &'a Checks, stored: States) -> SetRun<'a> {
        SetRun {
            view,
            checks,
            stored,
            whole: true,
            ends: Vec::new(),
            stop: std::cell::Cell::new(None),
        }
    }
}

impl StoredRun for SetRun<'_> {
    fn system(&self) -> &TransitionSystem {
        self.view.ts
    }
    fn stored(&self) -> &States {
        &self.stored
    }
    fn whole(&self) -> bool {
        true
    }
    fn diagnostics(&self) -> &[Diag] {
        &[]
    }
    fn evaluated(&self) -> &Checks {
        self.checks
    }
    fn step_ends(&self, act: ActId, binders: &[EntId]) -> Ends {
        (self.ends.iter())
            .find(|(a, b, _)| *a == act && b == binders)
            .map(|(_, _, ends)| *ends)
            .expect("the ends of each step of the assert were read")
    }
    /// Each premise read per binding (`some_binding`): a projection past `ROW_CAP` rows is
    /// noted, and the verdict read with it is void.
    fn meets_some(&self, binders: &[EntId], pred: &Pred) -> bool {
        if self.whole {
            let ts = self.view.ts;
            return (self.stored.iter()).any(|s| ts.meets(binders, pred, &s));
        }
        let read = TransitionSystem::premise_rows(binders.len(), pred);
        match some_binding(self.view, binders, &read, pred, true) {
            Ok(met) => met,
            Err(why) => {
                self.stop.set(Some(why));
                true
            }
        }
    }
}

/// The `VacuousRule` of the rule or assert of the cone named `name`, target `t` of `whole`, on
/// R (`TransitionSystem::vacuity`), when it is vacuous: the premises of a rule are read per
/// binding (`SetRun::meets_some`), the ends of an assert's steps by its moves. `None` when the
/// cone holds neither.
pub(super) fn vacuous(
    v: &View,
    checks: &Checks,
    whole: &TransitionSystem,
    t: Target,
    name: &str,
) -> Result<Option<Diag>, Stop> {
    let ts = v.ts;
    let mut ends = Vec::new();
    let rule = ts.invariants.iter().any(|x| x.name == name);
    if let Some(a) = ts.after.iter().find(|x| !rule && x.name == name) {
        for step in &a.steps {
            let rows = pred_cells(ts, &step.binders, &[]);
            let mut moved = false;
            let with_rows = v.each_move(step.act, &rows, |_, s, _, t| {
                moved |= s != t;
                s != t && ts.meets(&step.binders, &Pred::True, t)
            })?;
            let ran = v.runs(step.act);
            ends.push((
                step.act,
                step.binders.clone(),
                Ends {
                    ran,
                    moved,
                    with_rows,
                },
            ));
        }
    } else if !rule {
        return Ok(None);
    }
    let run = SetRun {
        view: v,
        checks,
        stored: v.stored(&[])?.into_inner(),
        whole: false,
        ends,
        stop: std::cell::Cell::new(None),
    };
    let vacuous = whole.vacuity(t, &run);
    if let Some(why) = run.stop.get() {
        return Err(why);
    }
    #[cfg(feature = "shadow")]
    if rule {
        super::reference::vacuous_twin(v, checks, whole, t, name, vacuous.is_some());
    }
    Ok(vacuous)
}

/// `Value::PRESENT` as a cell's byte.
pub(super) const PRESENT: u8 = Value::PRESENT.0;
