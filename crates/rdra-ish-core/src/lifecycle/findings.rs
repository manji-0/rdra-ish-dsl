//! What a cone's graph says about an entity's state models. A pure function of the system and
//! the graph, so any engine that produces the graph gets the same findings.

use super::diag::{Blocked, Entry, Exit, StateDiag};
use super::explore::{Adjacency, BoundTest, Edges, Graph, Pin, Scan, States, Unpacked};
use super::expr::StateSlice;
use super::trace::Trace;
use super::types::{
    ActId, ActionOrigin, Arm, Domain, Effect, EntId, ParamRole, Site, Value, VarId, VarKind,
};
use super::TransitionSystem;
use crate::lifecycle::narrow::{id32, id8};
use crate::model::ConditionKey;

#[cfg(feature = "shadow")]
mod reference;

/// A guarded arm `(from, to, site, conditions)`; a chosen value has no `from`.
type GuardedArm<'a> = (
    Option<Value>,
    Value,
    &'a Site,
    &'a Vec<(ConditionKey, String)>,
);

/// Whether a move (source, binding, concrete successor) takes a guarded arm.
pub(crate) type TakesArm<'a> = &'a dyn Fn(&StateSlice, &[u8], &StateSlice) -> bool;

/// What the graph says about one state of a state model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Witness {
    /// `states[at]` is the first state in discovery order where a present slot holds it.
    At(u32),
    /// No state of a complete graph holds it: a `NoWitness` error.
    Missing(Box<StateDiag>),
    /// No state holds it, but a cap stopped the exploration, so it may still be reachable.
    NotDecided,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueWitness {
    pub var: VarId,
    pub value: Value,
    pub witness: Witness,
}

/// What the graph says about one action the entity's cone keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// Some edge carries it, a self-loop included.
    Fired,
    /// No edge of a complete graph carries it: a `NeverRuns` warning.
    Never(Box<StateDiag>),
    /// No edge carries it, but a cap stopped the exploration, so it may still run.
    NotDecided,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRuns {
    pub act: ActId,
    pub runs: Runs,
}

/// What the graph says about one `transitions(..).when(Cond)` arm of a use case that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Some edge of the action moves an instance from the arm's `from` to its `to`.
    Yes,
    /// The action runs and some state holds the arm's `from`, but no edge of a complete
    /// graph takes the arm: an `ArmNeverTaken` warning.
    Never(Box<StateDiag>),
    /// The action never runs here or no state holds `from`: `NeverRuns` and the witnesses
    /// speak for the arm.
    Moot,
    /// No edge takes it, but a cap stopped the exploration, so it may still be taken.
    NotDecided,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmTaken {
    pub act: ActId,
    /// The arm's `transitions` declaration, or the value's `chooses` line.
    pub site: Site,
    /// `Entity.column`, `from`, and `to` as the model names them. A `chooses` value has no
    /// `from` and its value as `to`.
    pub column: String,
    pub from: Option<String>,
    pub to: String,
    pub taken: Taken,
}

/// What the graph says about one state of a state model that has a way out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Every present instance at it, in every reachable state, has a path that moves it.
    Leaves,
    /// `states[at]` is the first state at the highest severity with a present instance no
    /// path moves off it: a `Deadlock`, whose trace the caller fills in from its own run.
    Stuck { at: u32, diag: Box<StateDiag> },
    /// A cap stopped the exploration, so a state it did not expand may still move.
    NotDecided,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueProgress {
    pub var: VarId,
    pub value: Value,
    pub progress: Progress,
}

/// A way out of one state, as the system has it: the param it moves (`None` for a step on every
/// matching row, `Effect::Each`), and the state it enters (`None` for a deletion).
pub(crate) struct ExitArm {
    act: ActId,
    param: Option<usize>,
    to: Option<Value>,
    site: Site,
}

type Firsts = Vec<Option<(usize, usize)>>;

impl ExitArm {
    /// The action of this way out.
    pub(crate) fn act(&self) -> ActId {
        self.act
    }

    #[cfg(any(test, feature = "shadow"))]
    pub(crate) fn boundary<'a>(
        &'a self,
        ts: &'a TransitionSystem,
        var: VarId,
    ) -> Option<impl Fn(&StateSlice, u8) -> bool + 'a> {
        let wide = ts.wide_exit(self.act);
        wide.is_bounded().then_some(move |s: &StateSlice, k: u8| {
            wide.blocked_by(ts, s, self.pin(k), (var, self.to))
                .is_some()
        })
    }

    fn pin(&self, slot: u8) -> Pin {
        Pin {
            param: self.param,
            slot,
        }
    }

    /// Whether `other` leaves by the same action and row to the same state, so that the same
    /// bounds block both.
    fn same_way(&self, other: &ExitArm) -> bool {
        (self.act, self.param, self.to) == (other.act, other.param, other.to)
    }
}

/// The tests of the bounds that alone keep slot `k` from one of `exits`, ways out of a value of
/// `var` (`WideExit::tests`).
pub(crate) fn bound_tests<'a>(
    ts: &'a TransitionSystem,
    exits: &[ExitArm],
    var: VarId,
    k: u8,
) -> Vec<BoundTest<'a>> {
    (exits.iter().enumerate())
        .filter(|(i, x)| !exits[..*i].iter().any(|y| y.same_way(x)))
        .flat_map(|(_, x)| ts.wide_exit(x.act).tests(ts, x.pin(k), (var, x.to)))
        .collect()
}

/// One state of a state model, with the names of the findings `state_model_findings` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelState {
    pub var: VarId,
    pub value: Value,
    /// The name of its `NoWitness` error.
    pub witness: String,
    /// The name of a `Deadlock` at it, for a state with a way out to another state; an end
    /// state has none.
    pub deadlock: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateModelFindings {
    /// Each state of the entity's state models, column by column in declared value order.
    pub witnesses: Vec<ValueWitness>,
    /// Each use case action with a param on the entity that it does not only point at as a
    /// parent, in action order. The entity's cone keeps exactly these, with every guard.
    pub runs: Vec<ActionRuns>,
    /// Each state of the entity's state models that is not an end state, in `witnesses` order.
    pub deadlocks: Vec<ValueProgress>,
    /// Each guarded `transitions` arm on the entity's columns, in action and arm order.
    pub arms: Vec<ArmTaken>,
}

impl TransitionSystem {
    /// The states of `e`'s state models: on each lifecycle column (variation columns are the
    /// actor's choice), the `transitions` endpoints and the values a fresh slot starts at. The
    /// null of a `@null` column is no state: no `transitions` arm leaves or enters it.
    pub(crate) fn state_model_values(&self, e: EntId) -> Vec<(VarId, Value)> {
        let mut out = Vec::new();
        for &var in &self.entity(e).columns {
            let decl = self.var(var);
            let lifecycle = matches!(
                decl.kind,
                VarKind::Column {
                    lifecycle: true,
                    variation: false,
                    ..
                }
            );
            if !lifecycle || decl.domain.names().is_none() {
                continue;
            }
            let mut values = self.start_values(e, var);
            for action in &self.actions {
                for effect in &action.effects {
                    if let Effect::Transition { var: v, arms, .. } = effect {
                        if *v == var {
                            values.extend(arms.iter().flat_map(|arm| [arm.from, arm.to]));
                        }
                    }
                    if let Effect::Each(each) = effect {
                        values.extend(each.arms_of(var).flat_map(|arm| [arm.from, arm.to]));
                    }
                }
            }
            values.retain(|v| decl.domain.name(*v).is_some());
            values.sort();
            values.dedup();
            out.extend(values.into_iter().map(|v| (var, v)));
        }
        out
    }

    /// The states of `e`'s state models in `state_model_findings` order: every state has a
    /// witness verdict, and every state with a way out to another state a deadlock verdict.
    pub fn state_model_states(&self, e: EntId) -> Vec<ModelState> {
        let entity = &self.entity(e).id;
        self.state_model_values(e)
            .into_iter()
            .map(|(var, value)| {
                let column = self.var_name(var);
                let open = self.may_deadlock(e, var, value);
                ModelState {
                    var,
                    value,
                    witness: StateDiag::witness_name(entity, &column, &self.value_text(var, value)),
                    deadlock: open.then(|| {
                        StateDiag::deadlock_name(entity, &column, &self.value_text(var, value))
                    }),
                }
            })
            .collect()
    }

    /// Some way out moves to another state; a state whose only way out deletes the instance is
    /// an end state.
    pub(crate) fn has_way_on(exits: &[ExitArm]) -> bool {
        exits.iter().any(|x| x.to.is_some())
    }

    /// Whether `value` has a way on and `@end` does not declare it an end state.
    fn may_deadlock(&self, e: EntId, var: VarId, value: Value) -> bool {
        !self.var(var).ends.contains(&value) && Self::has_way_on(&self.exits(e, var, value))
    }

    /// Each `@end` value of `e`'s state model columns with no way out to another state: the
    /// declaration changes nothing there, as `@end(..)` names a state that is already an end.
    pub fn redundant_end_values(&self, e: EntId) -> Vec<(VarId, Value)> {
        self.state_model_values(e)
            .into_iter()
            .filter(|&(var, value)| {
                self.var(var).ends.contains(&value) && !Self::has_way_on(&self.exits(e, var, value))
            })
            .collect()
    }

    /// Witnesses of `e`'s state models on `g`, a graph of this system.
    pub fn state_model_findings(&self, e: EntId, g: &Graph) -> StateModelFindings {
        let targets = self.state_model_values(e);
        StateModelFindings {
            witnesses: self.witnesses(e, &targets, g.states, g.complete),
            runs: self.runs(e, g),
            deadlocks: self.deadlocks(e, &targets, g),
            arms: self.guarded_arms(e, g),
        }
    }

    /// Per value of `targets`, the first state of `states` where a present slot of `e` holds
    /// it, or why there is none. A state predicate over every slot.
    pub(crate) fn witnesses(
        &self,
        e: EntId,
        targets: &[(VarId, Value)],
        states: &States,
        complete: bool,
    ) -> Vec<ValueWitness> {
        let mut first: Vec<Option<u32>> = vec![None; targets.len()];
        let mut open = targets.len();
        for (at, s) in states.iter().enumerate() {
            if open == 0 {
                break;
            }
            for slot in 0..self.slots(e) {
                if !s.is_present(self, e, slot) {
                    continue;
                }
                for (i, (var, value)) in targets.iter().enumerate() {
                    if first[i].is_none() && s.get(self, *var, slot) == *value {
                        first[i] = Some(id32(at));
                        open -= 1;
                    }
                }
            }
        }
        targets
            .iter()
            .copied()
            .zip(first)
            .map(|((var, value), at)| ValueWitness {
                var,
                value,
                witness: match at {
                    Some(at) => Witness::At(at),
                    None if complete => Witness::Missing(Box::new(self.no_witness(e, var, value))),
                    None => Witness::NotDecided,
                },
            })
            .collect()
    }

    /// The ways out of `value` on `var` of `e`: each `transitions` arm `value -> w` with
    /// `w != value`, and each deletion of an `e`. A state with no such arm is an end state, a
    /// state whose only arm leads back to itself included.
    pub(crate) fn exits(&self, e: EntId, var: VarId, value: Value) -> Vec<ExitArm> {
        let mut out = Vec::new();
        for (ai, action) in self.actions.iter().enumerate() {
            for effect in &action.effects {
                match effect {
                    Effect::Transition {
                        var: v,
                        param,
                        arms,
                        ..
                    } if *v == var => {
                        for arm in arms {
                            if arm.from == value && arm.to != value {
                                out.push(ExitArm {
                                    act: ActId::at(ai),
                                    param: Some(usize::from(*param)),
                                    to: Some(arm.to),
                                    site: arm.site.clone(),
                                });
                            }
                        }
                    }
                    Effect::Delete { param } if action.params[usize::from(*param)].entity == e => {
                        out.push(ExitArm {
                            act: ActId::at(ai),
                            param: Some(usize::from(*param)),
                            to: None,
                            site: action.site.clone(),
                        });
                    }
                    Effect::Each(each) => {
                        for arm in each.arms_of(var) {
                            if arm.from == value && arm.to != value {
                                out.push(ExitArm {
                                    act: ActId::at(ai),
                                    param: None,
                                    to: Some(arm.to),
                                    site: arm.site.clone(),
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// The states of `targets` a `Deadlock` may be at, each with its ways out: not `@end`, and
    /// with a way on to another state.
    pub(crate) fn open_states(
        &self,
        e: EntId,
        targets: &[(VarId, Value)],
    ) -> Vec<(VarId, Value, Vec<ExitArm>)> {
        targets
            .iter()
            .filter(|&&(var, value)| !self.var(var).ends.contains(&value))
            .map(|&(var, value)| (var, value, self.exits(e, var, value)))
            .filter(|(_, _, exits)| Self::has_way_on(exits))
            .collect()
    }

    /// For each non-end state `v` of `targets`: whether some reachable state has a present
    /// slot `k` at `v` from which no path changes the column at `k` or deletes `k`. Per column
    /// and slot, the states that can leave are the backward closure of the sources of the
    /// edges that do; linear in the edges.
    fn deadlocks(&self, e: EntId, targets: &[(VarId, Value)], g: &Graph) -> Vec<ValueProgress> {
        let open = self.open_states(e, targets);
        if !g.complete {
            return open
                .into_iter()
                .map(|(var, value, _)| ValueProgress {
                    var,
                    value,
                    progress: Progress::NotDecided,
                })
                .collect();
        }
        if open.is_empty() {
            return Vec::new();
        }
        // The predecessors and the columns side by side are charged to the run's pool; where
        // it has less left, or the process nears its limit, the sweeps over the run's own
        // moves find the same states with neither, in more time.
        let bytes = self.backward_bytes(e, &open, g);
        let held = (crate::memory::process_spares(bytes)).then(|| g.hold(bytes));
        let (firsts, errors) = match (held.flatten(), g.run_edges()) {
            (None, Some(edges)) => {
                let firsts = self.first_stuck(e, &open, g, 1, |present, cells, leave| {
                    leave_sweeping(&edges, present, cells, leave)
                });
                #[cfg(feature = "shadow")]
                reference::check_first_stuck(self, e, &open, g, &g.backward(), &firsts.0);
                firsts
            }
            (_held, _) => {
                let adjacency = g.backward();
                let helpers = crate::parallel::Helpers::take();
                let threads = helpers.count() + 1;
                let firsts = self.first_stuck(e, &open, g, threads, |present, cells, leave| {
                    leave_cells(g, &adjacency, present, cells, leave)
                });
                drop(helpers);
                #[cfg(feature = "shadow")]
                {
                    reference::check_first_stuck(self, e, &open, g, &adjacency, &firsts.0);
                    // The sweeps the pool falls back to, held to the lists on every check.
                    if let Some(edges) = g.run_edges() {
                        let swept = self.first_stuck(e, &open, g, 1, |present, cells, leave| {
                            leave_sweeping(&edges, present, cells, leave)
                        });
                        assert!(
                            swept == firsts,
                            "shadow: leave_sweeping({e:?}) on {} states: found {swept:?}, the predecessor lists {firsts:?}",
                            g.states.len()
                        );
                        crate::shadow::compared(crate::shadow::Twin::LeaveSweeping);
                    }
                }
                firsts
            }
        };
        let mut out = Vec::new();
        for (((var, value, exits), first), error) in open.into_iter().zip(firsts).zip(errors) {
            let progress = match error.or(first) {
                None => Progress::Leaves,
                Some((at, k)) => {
                    let held = g.reach_from(id32(at));
                    let held: Vec<Unpacked> =
                        (held.iter()).map(|&i| g.states.at(i as usize)).collect();
                    Progress::Stuck {
                        at: id32(at),
                        diag: Box::new(self.deadlock(e, var, value, k, &exits, &held)),
                    }
                }
            };
            out.push(ValueProgress {
                var,
                value,
                progress,
            });
        }
        out
    }

    /// The pairs of a column of `open` and a slot of `e`, each column in the order it first
    /// appears.
    fn stuck_pairs(&self, e: EntId, open: &[(VarId, Value, Vec<ExitArm>)]) -> Vec<(VarId, usize)> {
        let mut vars: Vec<VarId> = Vec::new();
        for &(var, _, _) in open {
            if !vars.contains(&var) {
                vars.push(var);
            }
        }
        (vars.iter())
            .flat_map(|&var| (0..self.slots(e)).map(move |k| (var, k)))
            .collect()
    }

    /// What `first_stuck` holds beside the run on `g`'s predecessors (`Graph::backward`):
    /// those, and per pair of `stuck_pairs` its two columns and its marks, a byte per state
    /// each.
    fn backward_bytes(&self, e: EntId, open: &[(VarId, Value, Vec<ExitArm>)], g: &Graph) -> u64 {
        let pairs = self.stuck_pairs(e, open).len() as u64;
        g.backward_bytes() + pairs * 3 * g.states.len() as u64
    }

    /// Per entry `(var, value, _)` of `open`, the least `(at, k)`, by state and then slot,
    /// where slot `k` of `e` is present at `value` in `states[at]` and no path changes `var` at
    /// `k` or deletes `k` (`leave`, `can_leave` of a column and slot); `None` where every such
    /// instance leaves. The second result excludes pairs that can reach an exit at a wider
    /// bound (`WideExit`). Each column and slot runs on its own, side by side on `threads`
    /// threads: on the largest cone of food-permit-ops this runs after the BFS on its own, on
    /// the run's critical path (#296 item 3.1 part 3). It reads the two cells of a column and
    /// slot of every state once, into a byte per state (`States::column`), not a cell of a
    /// packed row per edge read. A `shadow` build holds the first result to
    /// `reference::first_stuck`, the cells read per edge and per state from the packed rows.
    fn first_stuck(
        &self,
        e: EntId,
        open: &[(VarId, Value, Vec<ExitArm>)],
        g: &Graph,
        threads: usize,
        mark: impl Fn(&[u8], &[u8], &mut [bool]) + Sync,
    ) -> (Firsts, Firsts) {
        let pairs = self.stuck_pairs(e, open);
        let exists = self.offset(self.entity(e).exists);
        let found = crate::parallel::in_parallel(pairs.clone(), threads, |(var, k)| {
            let present = g.states.column(exists + k);
            let cells = g.states.column(self.offset(var) + k);
            let mut leave = vec![false; present.len()];
            mark(&present, &cells, &mut leave);
            let holds =
                |at: usize, value: Value| present[at] == Value::PRESENT.0 && cells[at] == value.0;
            let mut first = vec![None; open.len()];
            let mut seeded = false;
            for (i, (v, value, exits)) in open.iter().enumerate() {
                if *v != var {
                    continue;
                }
                first[i] = (0..present.len()).find(|&at| holds(at, *value) && !leave[at]);
                let Some(start) = first[i] else { continue };
                let mut tests = bound_tests(self, exits, var, id8(k));
                if tests.is_empty() {
                    continue;
                }
                for (at, marked) in leave.iter_mut().enumerate().skip(start) {
                    if *marked || !holds(at, *value) {
                        continue;
                    }
                    let s = g.states.at(at);
                    if tests.iter_mut().any(|t| t.blocks_kept(&s)) {
                        *marked = true;
                        seeded = true;
                    }
                }
            }
            let mut errors = first.clone();
            if seeded {
                mark(&present, &cells, &mut leave);
                for (at, &(_, value, _)) in errors.iter_mut().zip(open) {
                    if let Some(start) = *at {
                        *at = (start..present.len()).find(|&j| holds(j, value) && !leave[j]);
                    }
                }
            }
            (first, errors)
        });
        let mut firsts: Firsts = vec![None; open.len()];
        let mut errors = firsts.clone();
        for (&(_, k), (any, permanent)) in pairs.iter().zip(found) {
            for (best, per) in [(&mut firsts, any), (&mut errors, permanent)] {
                for (first, at) in best.iter_mut().zip(per) {
                    if let Some(at) = at {
                        if first.is_none_or(|f| (at, k) < f) {
                            *first = Some((at, k));
                        }
                    }
                }
            }
        }
        (firsts, errors)
    }

    /// The `Deadlock` of slot `k` at `value`, each exit with what blocks it over `held`, the
    /// states the stuck instance stays in, in any order.
    pub(crate) fn deadlock(
        &self,
        e: EntId,
        var: VarId,
        value: Value,
        k: usize,
        exits: &[ExitArm],
        held: &[impl std::borrow::Borrow<StateSlice>],
    ) -> StateDiag {
        let exits = (exits.iter())
            .map(|x| self.exit_of(var, x, k, held))
            .collect();
        self.deadlock_of(e, var, value, k, exits)
    }

    /// The way out `x` of a state of `var` for slot `k`, with what blocks it over `held`, as
    /// `deadlock` reads it.
    pub(crate) fn exit_of(
        &self,
        var: VarId,
        x: &ExitArm,
        k: usize,
        held: &[impl std::borrow::Borrow<StateSlice>],
    ) -> Exit {
        let action = &self.actions[x.act.index()];
        let pin = x.pin(id8(k));
        let wide = self.wide_exit(x.act);
        let bound = (wide.is_bounded())
            .then(|| wide.blocked_over(self, held, pin, (var, x.to)))
            .flatten();
        let scan = match (bound, wide.slots()) {
            (Some(bound), _) => bound,
            (None, Some(room)) => room.scan_guards(
                x.act,
                (held.iter()).map(|s| self.with_absent_rows(room, s.borrow())),
                Some(pin),
            ),
            (None, None) => self.scan_guards(x.act, held.iter().map(|s| s.borrow()), Some(pin)),
        };
        Exit {
            action: action.name.clone(),
            origin: action.origin.clone(),
            to: x.to.map(|to| self.value_text(var, to)),
            site: x.site.clone(),
            why: self.blocked(x.act, scan),
        }
    }

    /// The `Deadlock` of slot `k` of `e` at `value` of `var`, with `exits`, each read by
    /// `exit_of`, and an empty trace.
    pub(crate) fn deadlock_of(
        &self,
        e: EntId,
        var: VarId,
        value: Value,
        k: usize,
        exits: Vec<Exit>,
    ) -> StateDiag {
        StateDiag::Deadlock {
            entity: self.entity(e).id.clone(),
            column: self.var_name(var),
            value: self.value_text(var, value),
            at: self.inst(e, k),
            exits,
            trace: Trace::default(),
            short: self.short.clone(),
        }
    }

    /// Whether each action the cone of `e` keeps labels an edge of `g`. `observe` sees a
    /// self-loop as any other move, so a self-loop counts.
    pub(crate) fn runs(&self, e: EntId, g: &Graph) -> Vec<ActionRuns> {
        let mut fired = vec![false; self.actions.len()];
        g.edges().for_each(|(_, _, act)| fired[act.index()] = true);
        self.kept_actions(e)
            .map(|act| ActionRuns {
                act,
                runs: if fired[act.index()] {
                    Runs::Fired
                } else if g.complete {
                    Runs::Never(Box::new(self.never_runs(act, g.states.iter())))
                } else {
                    Runs::NotDecided
                },
            })
            .collect()
    }

    /// The use case actions with a param on `e` that they do not only point at as a parent:
    /// the actions `runs` says whether they run, in action order.
    pub(crate) fn kept_actions(&self, e: EntId) -> impl Iterator<Item = ActId> + '_ {
        self.action_ids().filter(move |act| {
            let action = &self.actions[act.index()];
            matches!(action.origin, ActionOrigin::UseCase { .. })
                && self.worked_on(action).contains(&e)
        })
    }

    /// Whether each `.when` arm on a column of `e` labels an edge of `g`. The arm guard
    /// already filtered the successors: the bound row's `from` and `to` identify a transition,
    /// and its `to` alone a choice, even when the value stays the same. An arm of an action
    /// that never runs, or from a state no instance holds, is left to `NeverRuns` and the
    /// witnesses.
    fn guarded_arms(&self, e: EntId, g: &Graph) -> Vec<ArmTaken> {
        let taken_by = |act: ActId, takes: TakesArm<'_>| {
            let mut fired = false;
            for (a, b, by, params) in g.bound_edges() {
                if by != act {
                    continue;
                }
                fired = true;
                let s = g.states.at(a as usize);
                let t = g.states.at(b as usize);
                let taken = if params.is_empty() {
                    // `LabelledEdges` omits bindings. Only bindings that replay this edge count.
                    self.moves(&s)
                        .any(|m| m.act == act && m.next == *t && takes(&s, &m.params, &t))
                } else {
                    takes(&s, params, &t)
                };
                if taken {
                    return (true, true);
                }
            }
            (fired, false)
        };
        let any_state = |held: &dyn Fn(&StateSlice) -> bool| g.states.iter().any(|s| held(&s));
        self.guarded_arms_with(e, g.complete, taken_by, any_state)
    }

    /// `guarded_arms` on any reader of the moves and the states: `taken_by(act, takes)` says
    /// whether some move of `act` runs, and whether `takes(source, binding, successor)` holds of one,
    /// and `any_state(held)` whether `held` holds of some state. The readers of the symbolic
    /// engine's set read both off the set (`symbolic::read`).
    pub(crate) fn guarded_arms_with(
        &self,
        e: EntId,
        complete: bool,
        mut taken_by: impl FnMut(ActId, TakesArm<'_>) -> (bool, bool),
        mut any_state: impl FnMut(&dyn Fn(&StateSlice) -> bool) -> bool,
    ) -> Vec<ArmTaken> {
        let mut out = Vec::new();
        for act in self.action_ids() {
            let action = &self.actions[act.index()];
            for effect in &action.effects {
                // Each guarded arm: (from, to, site, conditions); a chosen value has no `from`.
                let (var, param, arms): (VarId, u8, Vec<GuardedArm>) = match effect {
                    Effect::Transition {
                        var, param, arms, ..
                    } => (
                        *var,
                        *param,
                        arms.iter()
                            .map(|arm| (Some(arm.from), arm.to, &arm.site, &arm.conds))
                            .collect(),
                    ),
                    // A creation's own choice has no line, so no `.when` guards it.
                    Effect::Choose {
                        var, param, values, ..
                    } => (
                        *var,
                        *param,
                        values
                            .iter()
                            .filter_map(|c| Some((None, c.value, c.site.as_ref()?, &c.conds)))
                            .collect(),
                    ),
                    _ => continue,
                };
                if action.params[usize::from(param)].entity != e {
                    continue;
                }
                for (from, to, site, conds) in arms {
                    if conds.is_empty() {
                        continue;
                    }
                    let takes = |s: &StateSlice, params: &[u8], t: &StateSlice| {
                        let k = usize::from(params[usize::from(param)]);
                        match from {
                            Some(from) => {
                                s.is_present(self, e, k)
                                    && s.get(self, var, k) == from
                                    && t.get(self, var, k) == to
                            }
                            None => t.is_present(self, e, k) && t.get(self, var, k) == to,
                        }
                    };
                    let (fired, taken) = taken_by(act, &takes);
                    let mut at_from = || {
                        let Some(from) = from else { return true };
                        any_state(&|s: &StateSlice| {
                            (0..self.slots(e))
                                .any(|k| s.is_present(self, e, k) && s.get(self, var, k) == from)
                        })
                    };
                    let (column, from_text, to_text) = (
                        format!("{}.{}", self.entity(e).id, self.var_name(var)),
                        from.map(|from| self.value_text(var, from)),
                        self.value_text(var, to),
                    );
                    let conditions = conds.iter().map(|(_, id)| id.clone()).collect();
                    let taken = if taken {
                        Taken::Yes
                    } else if !complete {
                        Taken::NotDecided
                    } else if fired && at_from() {
                        Taken::Never(Box::new(match &from_text {
                            Some(from) => StateDiag::ArmNeverTaken {
                                action: action.name.clone(),
                                column: column.clone(),
                                from: from.clone(),
                                to: to_text.clone(),
                                conditions,
                                site: site.clone(),
                                short: self.short.clone(),
                            },
                            None => StateDiag::ValueNeverChosen {
                                action: action.name.clone(),
                                column: column.clone(),
                                value: to_text.clone(),
                                conditions,
                                site: site.clone(),
                                short: self.short.clone(),
                            },
                        }))
                    } else {
                        Taken::Moot
                    };
                    out.push(ArmTaken {
                        act,
                        site: site.clone(),
                        column,
                        from: from_text,
                        to: to_text,
                        taken,
                    });
                }
            }
        }
        out
    }

    /// The `NeverRuns` of `act`: only the checks of `moves` that hold in no state of `states`,
    /// every reachable one, or each of their projections onto what a step of `act` reads.
    pub(crate) fn never_runs(
        &self,
        act: ActId,
        states: impl IntoIterator<Item = impl std::borrow::Borrow<StateSlice>>,
    ) -> StateDiag {
        let action = &self.actions[act.index()];
        let why = self.blocked(act, self.scan_guards(act, states, None));
        let unlinked = match why {
            Blocked::Guards(_) => self.unlinked_parents(act),
            _ => Vec::new(),
        };
        StateDiag::NeverRuns {
            action: action.name.clone(),
            origin: action.origin.clone(),
            site: action.site.clone(),
            why,
            unlinked,
            short: self.short.clone(),
        }
    }

    /// `(child, parent)` entity ids for each instance `act` creates under an `.optional()` key
    /// whose parent the action does not bind. The child is created unlinked, so a guard that
    /// reads the parent through that key finds none.
    fn unlinked_parents(&self, act: ActId) -> Vec<(String, String)> {
        let action = &self.actions[act.index()];
        let mut out: Vec<(String, String)> = Vec::new();
        for param in action.params.iter().filter(|p| p.role == ParamRole::New) {
            for &owner in &self.entity(param.entity).owners {
                let var = &self.vars[owner.index()];
                let (VarKind::Owner { parent, .. }, Domain::Instance { optional: true, .. }) =
                    (&var.kind, &var.domain)
                else {
                    continue;
                };
                if action.params.iter().any(|p| p.entity == *parent) {
                    continue;
                }
                let pair = (
                    self.entity(param.entity).id.clone(),
                    self.entity(*parent).id.clone(),
                );
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
        out
    }

    /// A scan of `act`'s checks in model terms: entities and roles, guards with their sites.
    fn blocked(&self, act: ActId, scan: Scan) -> Blocked {
        let action = &self.actions[act.index()];
        let need_of = |action: &super::types::Action, p: usize| {
            let param = action.params[p];
            super::Need {
                entity: self.entity(param.entity).id.clone(),
                role: param.role,
                via_api: param.via_api.map(|api| self.api_id(api)),
            }
        };
        let need = |p: usize| need_of(action, p);
        match scan {
            Scan::CrowdedBefore(before, params) => {
                let before = &self.actions[before.index()];
                Blocked::CrowdedBefore {
                    action: before.name.clone(),
                    needs: params.into_iter().map(|p| need_of(before, p)).collect(),
                }
            }
            Scan::Unbound(params) => Blocked::NoInstance(params.into_iter().map(need).collect()),
            Scan::Apart => Blocked::Apart((0..action.params.len()).map(need).collect()),
            Scan::NeverHeld(guards) => Blocked::Guards(
                guards
                    .into_iter()
                    .map(|i| (action.guards[i].why, action.guards[i].site.clone()))
                    .collect(),
            ),
            Scan::EachHeld => Blocked::Together,
            Scan::Crowded(params) => Blocked::Crowded(params.into_iter().map(need).collect()),
            Scan::OutOfRange => Blocked::OutOfRange {
                int_max: self.bounds.int_max,
            },
        }
    }

    fn no_witness(&self, e: EntId, var: VarId, value: Value) -> StateDiag {
        let text = |v: Value| match self.var(var).domain.name(v) {
            Some(name) => name.to_string(),
            None => v.0.to_string(),
        };
        let mut into = Vec::new();
        for action in &self.actions {
            for effect in &action.effects {
                let arms: Vec<&Arm> = match effect {
                    Effect::Transition { var: v, arms, .. } if *v == var => arms.iter().collect(),
                    Effect::Each(each) => each.arms_of(var).collect(),
                    _ => continue,
                };
                {
                    for arm in arms {
                        if arm.to == value && arm.from != value {
                            into.push(Entry {
                                action: action.name.clone(),
                                from: Some(text(arm.from)),
                                site: arm.site.clone(),
                            });
                        }
                    }
                }
            }
        }
        let base = self.var(var).base;
        for (action, param) in self.creations(e) {
            if !Self::created_value(action, var, param, base).contains(&value) {
                continue;
            }
            let assigned = action.effects.iter().find_map(|effect| match effect {
                Effect::Assign {
                    var: v,
                    param: p,
                    site,
                    ..
                } if *v == var && *p == param => Some(site.clone()),
                _ => None,
            });
            into.push(Entry {
                action: action.name.clone(),
                from: None,
                site: assigned.unwrap_or_else(|| action.site.clone()),
            });
        }
        let VarKind::Column { column, .. } = &self.var(var).kind else {
            unreachable!("a state model is on a column");
        };
        StateDiag::NoWitness {
            entity: self.entity(e).id.clone(),
            column: column.clone(),
            value: text(value),
            into,
            short: self.short.clone(),
        }
    }
}

/// `leave_cells` without the predecessors, on the run's own moves `edges`: sweeps the states
/// from the last to the first, marking a held state with a move that leaves the column's
/// value, leaves the slot, or enters a marked state, until a sweep marks none. Both mark the
/// least set closed under that rule. A sweep follows a path whose states ascend in discovery
/// order at once, so a breadth-first run mostly ends in a few sweeps. It holds a byte per
/// state besides the run, where `leave_cells` holds four per move.
fn leave_sweeping(edges: &Edges, present: &[u8], cells: &[u8], leave: &mut [bool]) {
    let held = |at: usize| present[at] == Value::PRESENT.0;
    loop {
        let mut marked = false;
        for from in (0..present.len()).rev() {
            if leave[from] || !held(from) {
                continue;
            }
            let at = cells[from];
            // `fold` reads a state's moves as a slice (`EdgeIter::fold`).
            let out = edges.from_state(id32(from)).fold(false, |out, e| {
                let to = e.to as usize;
                out || !held(to) || cells[to] != at || leave[to]
            });
            if out {
                leave[from] = true;
                marked = true;
            }
        }
        if !marked {
            return;
        }
    }
}

/// `can_leave` on the cells of one column and slot read into a byte per state: `present[at]`
/// is the slot's `exists` cell in `states[at]` and `cells[at]` the column's. Which states have
/// a path that changes the column at the slot, deletes it, or reaches an existing mark.
fn leave_cells(g: &Graph, adjacency: &Adjacency, present: &[u8], cells: &[u8], leave: &mut [bool]) {
    let mut stack = Vec::new();
    let held = |at: u32| present[at as usize] == Value::PRESENT.0;
    // `for_each` folds a run's edges a state at a time (`EdgeIter::fold`).
    g.pairs().for_each(|(from, to)| {
        if leave[from as usize] || !held(from) {
            return;
        }
        if !held(to) || cells[to as usize] != cells[from as usize] || leave[to as usize] {
            leave[from as usize] = true;
            stack.push(from);
        }
    });
    adjacency.mark_backward(leave, stack, held);
}
