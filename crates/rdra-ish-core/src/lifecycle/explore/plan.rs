//! What the move generator reads of each action's guards, worked out once per system (#253):
//! which guards read the pre-state and which the successor, and which parts of the pre-state
//! guards test one row and so become byte tests on a param's candidate slots.

use std::sync::OnceLock;

use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::types::{Action, At, Effect, ParamRole, Pred, Term, VarId, VarKind};
use crate::lifecycle::TransitionSystem;

use super::compiled::Compiled;

/// Per action of a system, in action order.
pub(crate) struct Plan {
    /// Per param, the tests a slot must pass to be a candidate: the pre-state guard conjuncts
    /// that read that param's row and nothing else but literals.
    pub rows: Box<[Box<[RowTest]>]>,
    /// Per param, the slots it may bind before any guard reads them (`ParamSlots`); `None`
    /// when the action has more than `MASK_PARAMS` params or a param's entity more than
    /// `MASK_SLOTS` slots, and `each_planned` walks `bindings` instead.
    pub params: Option<Box<[ParamSlots]>>,
    /// Per param, when `params` is `Some`, the index of its `SlotTest` in `Planned::tests`:
    /// its `ParamSlots` and its row tests, shared with every param of any action that has
    /// the same, so a state computes each such mask once (#713).
    pub tests: Option<Box<[usize]>>,
    /// What is left of the pre-state guards once the row tests hold, in guard order: whole
    /// guards, or the conjuncts of a guard that the row tests do not decide.
    #[cfg(feature = "shadow")]
    pub pre: Box<[Pred]>,
    /// Those guards, compiled.
    pub pre_compiled: Box<[Compiled]>,
    /// The guards read on the pre-state and the successor together, as indices into
    /// `Action::guards`, in guard order.
    pub post: Box<[usize]>,
    /// The guards `post` names, compiled.
    pub post_compiled: Box<[Compiled]>,
    /// Per guard of `post`, how many of the action's effects have to be applied before the guard
    /// can be read: past the last effect that writes a var the guard reads in the successor.
    pub post_after: Box<[usize]>,
    /// Per `pre` item, what it reads (`perf::Kind`), for the evaluator counts of #300.
    #[cfg(feature = "perf")]
    pub pre_kinds: Box<[super::perf::Kind]>,
    /// Per state byte, whether a var of `action_writes` holds it: the cells a step of the
    /// action may change. Every write of a step is held to it (`successor::Successor`); a
    /// debug or `shadow` build also holds every whole step to it
    /// (`TransitionSystem::check_writes`).
    pub writes: Box<[bool]>,
    /// The state cells a step of the action reads (`step_reads`), as runs of adjacent cells,
    /// `(offset, length)`, in state order: the key of the step cache (`step_cache.rs`).
    pub reads: Box<[(usize, usize)]>,
}

/// A conjunct that reads one var of one param's row: it holds on a slot exactly when the
/// byte the var holds there is in `values`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowTest {
    pub var: VarId,
    /// `TransitionSystem::offset(var)`.
    pub offset: usize,
    /// Bit `b` is set when the conjunct holds on a slot whose byte is `b`.
    pub values: [u64; 4],
}

/// The most params, and the most slots of a param's entity, whose candidates `each_planned`
/// holds in one `u64` mask per param.
pub(crate) const MASK_PARAMS: usize = 16;
pub(crate) const MASK_SLOTS: usize = 64;

/// Where a param's candidate slots are read: the `exists` var of its entity, what that var
/// must hold for the param's role to bind a slot (`ParamRole::binds_exists`), and whether
/// only the lowest such slot is a candidate (`ParamRole::New`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParamSlots {
    /// `TransitionSystem::offset` of the entity's `exists` var.
    exists: usize,
    slots: usize,
    wanted: Option<u8>,
    lowest: bool,
}

impl ParamSlots {
    /// `TransitionSystem::candidate_slots` as a mask: bit `s` is set when slot `s` is a
    /// candidate.
    #[inline]
    pub fn candidates(&self, state: &StateSlice) -> u64 {
        let row = &state.0[self.exists..self.exists + self.slots];
        let mut mask = 0u64;
        for (s, &b) in row.iter().enumerate() {
            mask |= u64::from(self.wanted.is_none_or(|w| b == w)) << s;
        }
        if self.lowest {
            mask &= mask.wrapping_neg();
        }
        mask
    }
}

impl RowTest {
    pub fn admits(&self, byte: u8) -> bool {
        self.values[usize::from(byte >> 6)] >> (byte & 63) & 1 == 1
    }
}

/// What a param's candidate mask is a function of: where its candidates are read
/// (`ParamSlots`) and the row tests a candidate must pass, sorted by offset. Two params, of
/// one action or of two, with equal tests have equal masks in every state (#713).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SlotTest {
    slots: ParamSlots,
    rows: Box<[RowTest]>,
}

impl SlotTest {
    /// `Plan::row_mask` of `ParamSlots::candidates`: the param's candidates that pass its
    /// row tests. The tests are a conjunction, so their order does not change the mask.
    #[inline]
    fn mask(&self, state: &StateSlice) -> u64 {
        let mut mask = self.slots.candidates(state);
        for t in &self.rows {
            let mut left = mask;
            while left != 0 {
                let s = left.trailing_zeros() as usize;
                left &= left - 1;
                if !t.admits(state.0[t.offset + s]) {
                    mask &= !(1 << s);
                }
            }
        }
        mask
    }
}

/// The masks of a system's `SlotTest`s in one state, each computed when an action first
/// reads it: the enable mask that `each_masked` reads across actions (#713). The first
/// `HELD` tests are held; a test past them is computed at each read.
pub(crate) struct Masks<'a> {
    tests: &'a [SlotTest],
    /// Bit `i` is set once `masks[i]` holds test `i`'s mask.
    held: u64,
    masks: [u64; HELD],
}

/// The most tests whose masks `Masks` holds.
const HELD: usize = 64;

impl<'a> Masks<'a> {
    /// No mask of `planned`'s tests computed yet: for a state about to be expanded.
    #[inline]
    pub fn new(planned: &'a Planned) -> Self {
        Masks {
            tests: &planned.tests,
            held: 0,
            masks: [0; HELD],
        }
    }

    /// The mask of test `i` in `state`, the state every read of these masks is of.
    #[inline]
    pub fn of(&mut self, i: usize, state: &StateSlice) -> u64 {
        if i >= HELD {
            return self.tests[i].mask(state);
        }
        if self.held >> i & 1 == 0 {
            self.masks[i] = self.tests[i].mask(state);
            self.held |= 1 << i;
        }
        self.masks[i]
    }
}

/// A system's plans, built the first time the system generates moves. A clone starts empty,
/// so a system cloned and then edited (a mutant without a guard, an extended sub-lifecycle)
/// builds its own; `TransitionSystem::layout` empties it as well.
#[derive(Default)]
pub(crate) struct Plans(OnceLock<Planned>);

/// The plan of every action, and the `SlotTest`s their params share.
pub(crate) struct Planned {
    pub plans: Box<[Plan]>,
    tests: Box<[SlotTest]>,
}

impl Clone for Plans {
    fn clone(&self) -> Self {
        Plans::default()
    }
}

/// The plans are a function of the system's actions and vars, so two systems equal in
/// those are equal whatever their cells hold.
impl PartialEq for Plans {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Plans {}

impl std::fmt::Debug for Plans {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Plans")
    }
}

impl Plan {
    /// `mask`, slots of param `param`, less those that fail its row tests.
    #[cfg(any(debug_assertions, feature = "shadow"))]
    #[inline]
    pub fn row_mask(&self, param: usize, state: &StateSlice, mut mask: u64) -> u64 {
        for t in &self.rows[param] {
            let mut left = mask;
            while left != 0 {
                let s = left.trailing_zeros() as usize;
                left &= left - 1;
                if !t.admits(state.0[t.offset + s]) {
                    mask &= !(1 << s);
                }
            }
        }
        mask
    }
}

/// The vars `pred` reads in the successor.
pub(super) fn read_after_step(pred: &Pred) -> Vec<VarId> {
    (pred.terms())
        .filter_map(|t| match t {
            Term::Slot {
                var,
                at: At::Next(_),
            } => Some(*var),
            _ => None,
        })
        .collect()
}

/// The number of effects of `action` past which none writes a var that `pred` reads in the
/// successor. An effect that deletes a row writes every column of it, and is applied before any
/// choice is made (`each_successor`), so only effects that can be a choice are counted.
fn read_after(action: &Action, pred: &Pred) -> usize {
    let read = read_after_step(pred);
    let written = |eff: &Effect| match eff {
        Effect::Transition { var, .. } | Effect::Choose { var, .. } => read.contains(var),
        _ => false,
    };
    action
        .effects
        .iter()
        .rposition(written)
        .map_or(0, |i| i + 1)
}

impl TransitionSystem {
    /// The plan of every action, in action order.
    pub(crate) fn plans(&self) -> &[Plan] {
        &self.planned().plans
    }

    /// The plans, and the `SlotTest`s of their params: each distinct one once, in the order
    /// the actions' params first name them.
    pub(crate) fn planned(&self) -> &Planned {
        self.plans.0.get_or_init(|| {
            fn index<T: PartialEq>(all: &mut Vec<T>, item: T) -> usize {
                all.iter().position(|t| *t == item).unwrap_or_else(|| {
                    all.push(item);
                    all.len() - 1
                })
            }
            let mut tests = Vec::new();
            let plans = (self.actions.iter())
                .map(|a| {
                    let mut plan = self.plan_of(a);
                    plan.tests = plan.params.as_deref().map(|params| {
                        (params.iter().zip(&plan.rows))
                            .map(|(p, rows)| {
                                let mut rows = rows.to_vec();
                                rows.sort_by_key(|t| t.offset);
                                let test = SlotTest {
                                    slots: p.clone(),
                                    rows: rows.into(),
                                };
                                index(&mut tests, test)
                            })
                            .collect()
                    });
                    plan
                })
                .collect();
            Planned {
                plans,
                tests: tests.into(),
            }
        })
    }

    fn plan_of(&self, action: &Action) -> Plan {
        let mut rows: Vec<Vec<RowTest>> = vec![Vec::new(); action.params.len()];
        let mut pre = Vec::new();
        let mut post = Vec::new();
        for (g, guard) in action.guards.iter().enumerate() {
            if guard.reads_successor() {
                post.push(g);
                continue;
            }
            let parts = conjuncts(&guard.pred);
            let mut left = Vec::new();
            for part in &parts {
                match one_row(part) {
                    Some((param, var)) => {
                        let test = self.row_test(action, part, param, var);
                        let tests = &mut rows[usize::from(param)];
                        match tests.iter_mut().find(|t| t.var == var) {
                            Some(t) => {
                                for (a, b) in t.values.iter_mut().zip(test.values) {
                                    *a &= b;
                                }
                            }
                            None => tests.push(test),
                        }
                    }
                    None => left.push(*part),
                }
            }
            if left.len() == parts.len() {
                pre.push(guard.pred.clone());
            } else {
                pre.extend(left.into_iter().cloned());
            }
        }
        for tests in &mut rows {
            tests.retain(|t| t.values != [u64::MAX; 4]);
        }
        let params = (action.params.len() <= MASK_PARAMS)
            .then(|| {
                (action.params.iter())
                    .map(|p| {
                        let slots = self.slots(p.entity);
                        (slots <= MASK_SLOTS).then(|| ParamSlots {
                            exists: self.offset(self.entity(p.entity).exists),
                            slots,
                            wanted: p.role.binds_exists().map(|v| v.0),
                            lowest: p.role == ParamRole::New,
                        })
                    })
                    .collect::<Option<Box<[ParamSlots]>>>()
            })
            .flatten();
        Plan {
            rows: rows.into_iter().map(Vec::into_boxed_slice).collect(),
            params,
            tests: None,
            #[cfg(feature = "perf")]
            pre_kinds: pre.iter().map(super::perf::Kind::of).collect(),
            pre_compiled: pre.iter().map(|p| Compiled::of(self, p)).collect(),
            #[cfg(feature = "shadow")]
            pre: pre.into(),
            post_compiled: (post.iter())
                .map(|&g| Compiled::guard(self, &action.guards[g]))
                .collect(),
            post_after: (post.iter())
                .map(|&g| read_after(action, &action.guards[g].pred))
                .collect(),
            post: post.into(),
            writes: self.written_cells(action),
            reads: self.read_cells(action),
        }
    }

    /// The cells of the vars of `step_reads(action)`, every slot of each, as runs of adjacent
    /// cells. A test or a `shadow` build that drops the rule `step_reads`
    /// (`planted::dropped`) leaves out the last var of each action's set that is not an
    /// entity's existence: the planted bug that shows the step cache's twin catches a key
    /// that misses a cell its step reads.
    fn read_cells(&self, action: &Action) -> Box<[(usize, usize)]> {
        let mut vars = self.step_reads(action);
        if crate::lifecycle::planted::dropped("step_reads") {
            let column = |v: &VarId| !matches!(self.var(*v).kind, VarKind::Exists(_));
            if let Some(&v) = vars.iter().rev().find(|v| column(v)) {
                vars.remove(&v);
            }
        }
        let mut cells: Vec<(usize, usize)> = (vars.iter())
            .map(|v| (self.offset(*v), self.slots_of(&self.var(*v).kind)))
            .collect();
        cells.sort_unstable();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (at, n) in cells {
            match runs.last_mut() {
                Some((start, len)) if *start + *len == at => *len += n,
                _ => runs.push((at, n)),
            }
        }
        runs.into()
    }

    /// The state bytes the vars of `action_writes(action)` hold. A test that plants a writer
    /// `action_writes` misses (`dropped("action_writes")`) leaves the first var of each
    /// action's set out.
    fn written_cells(&self, action: &Action) -> Box<[bool]> {
        let mut cells = vec![false; self.width];
        let planted = usize::from(crate::lifecycle::planted::dropped("action_writes"));
        for var in self.action_writes(action).iter().skip(planted) {
            let at = self.offset(*var);
            let n = self.slots_of(&self.var(*var).kind);
            cells[at..at + n].fill(true);
        }
        cells.into()
    }

    /// Checks that a step of `act` from `s` to `next` changes only bytes of vars
    /// `action_writes` names (claims A1, B6 of docs/theory/claims.md): the cone's closure
    /// (Lemma 2 of docs/theory/cones.md) reads `Wr(a)` as every var a step of `a` can change,
    /// so a step that changes another var would make a cone drop a writer it needs. Panics,
    /// naming the action and the var, when one does.
    #[cfg(any(debug_assertions, feature = "shadow"))]
    pub(crate) fn check_writes(
        &self,
        act: crate::lifecycle::types::ActId,
        s: &StateSlice,
        next: &StateSlice,
    ) {
        let writes = &self.plans()[act.index()].writes;
        for (cell, (a, b)) in s.0.iter().zip(next.0.iter()).enumerate() {
            if a != b && !writes[cell] {
                let var = (self.var_ids())
                    .filter(|v| self.offset(*v) <= cell)
                    .max_by_key(|v| self.offset(*v))
                    .expect("a var holds every byte");
                panic!(
                    "shadow: step of {} changes {}, which action_writes leaves out",
                    self.actions[act.index()].name,
                    self.var_name(var)
                );
            }
        }
        #[cfg(feature = "shadow")]
        crate::shadow::compared(crate::shadow::Twin::Writes);
    }

    /// The test of a conjunct `one_row` maps to `(param, var)`: `eval` itself, run on every
    /// byte the var could hold, so the test agrees with it by construction.
    pub(super) fn row_test(&self, action: &Action, part: &Pred, param: u8, var: VarId) -> RowTest {
        let offset = self.offset(var);
        let mut state = vec![0u8; self.width];
        let params = vec![0u8; action.params.len()];
        debug_assert!(usize::from(param) < params.len());
        let mut values = [0u64; 4];
        for byte in 0..=u8::MAX {
            state[offset] = byte;
            if self.eval(part, StateSlice::new(&state), &mut Env::new(&params)) {
                values[usize::from(byte >> 6)] |= 1 << (byte & 63);
            }
        }
        RowTest {
            var,
            offset,
            values,
        }
    }
}

/// The conjuncts of `pred`: the parts of nested `And`s, left to right, and `pred` itself when
/// it is no `And`. `pred` holds exactly when all of them do.
pub(super) fn conjuncts(pred: &Pred) -> Vec<&Pred> {
    match pred {
        Pred::And(parts) => parts.iter().flat_map(conjuncts).collect(),
        _ => vec![pred],
    }
}

/// The one param and var `pred` reads, when every slot it reads is that var on that param's
/// row in the pre-state and the rest are literals: a function of one byte of the state.
/// Anything else, a quantifier or count, a bound or successor slot, a slot index, `now`, or no slot at
/// all, is `None`, and `eval` decides it.
pub(super) fn one_row(pred: &Pred) -> Option<(u8, VarId)> {
    // A quantifier, or a count, reads every row of its entity.
    let quantifier = |p: &Pred| {
        matches!(
            p,
            Pred::Forall { .. } | Pred::Exists { .. } | Pred::Count { .. } | Pred::Total(_)
        )
    };
    let mut read = None;
    let one = !pred.nodes().any(quantifier) && pred.terms().all(|t| term_on_row(t, &mut read));
    read.filter(|_| one)
}

fn term_on_row(term: &Term, read: &mut Option<(u8, VarId)>) -> bool {
    match *term {
        Term::Slot {
            var,
            at: At::Param(p),
        } => *read.get_or_insert((p, var)) == (p, var),
        Term::Slot {
            at: At::Bound(_) | At::Next(_),
            ..
        } => false,
        Term::Lit(_) | Term::Int(_) => true,
        Term::Index(_) | Term::Now | Term::Arith(_) => false,
    }
}
