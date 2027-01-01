//! Initial states, bindings, successors, and the moves from a state.

use crate::lifecycle::narrow::id8;
use std::cell::RefCell;
use std::collections::HashSet;

use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::types::{
    ActId, Action, Each, EachTo, Effect, EntId, Param, ParamRole, Rhs, Start, SumRow, Value, VarId,
};
use crate::lifecycle::TransitionSystem;

use super::plan::{Masks, Plan, MASK_PARAMS};
use super::step_cache::{self, Look, StepCache};
use super::successor::{Fork, Successor, Values};
use super::{Move, Moves};

#[cfg(any(debug_assertions, feature = "shadow"))]
mod reference;

impl TransitionSystem {
    pub(crate) fn pattern_key(&self, state: &StateSlice, e: EntId, slot: usize) -> Box<[u8]> {
        self.entity(e)
            .columns
            .iter()
            .map(|v| state.get(self, *v, slot).0)
            .collect()
    }

    /// `pattern_key` written into `key`, which keeps its allocation.
    pub(crate) fn pattern_key_into(
        &self,
        state: &StateSlice,
        e: EntId,
        slot: usize,
        key: &mut Vec<u8>,
    ) {
        key.clear();
        key.extend(
            self.entity(e)
                .columns
                .iter()
                .map(|v| state.get(self, *v, slot).0),
        );
    }

    pub(crate) fn initial_states(&self) -> Vec<State> {
        let mut base = self.base_state();
        let mut free: Vec<(VarId, usize, usize)> = Vec::new();
        for decl in &self.entities {
            if decl.birth == crate::lifecycle::types::Birth::PreExisting {
                for slot in 0..usize::from(decl.slots.get()) {
                    base.set(self, decl.exists, slot, Value::PRESENT);
                    for &var in decl.columns.iter().chain(&decl.owners) {
                        let d = self.var(var);
                        match d.start {
                            Start::Base => {}
                            Start::Any => free.push((var, slot, d.domain.size(self))),
                            Start::Identity => {
                                base.set(self, var, slot, d.domain.of_slot(id8(slot)));
                            }
                        }
                    }
                }
            }
        }
        let mut out = vec![base];
        for (var, slot, size) in free {
            out = out
                .into_iter()
                .flat_map(|s| {
                    (0..size).map(move |v| {
                        let mut s = s.clone();
                        s.set(self, var, slot, Value::at(v));
                        s
                    })
                })
                .collect();
        }
        // A reduced system starts each S part at its class's representative.
        if let Some(r) = self.reduction() {
            let mut seen = HashSet::new();
            out = out
                .into_iter()
                .map(|s| {
                    r.canonical_initial(self, &s)
                        .expect("an initial S state has a class")
                })
                .filter(|s| seen.insert(s.clone()))
                .collect();
        }
        out
    }

    /// The slots param `p` may bind in `state` before any guard reads it, lowest first: those
    /// whose `exists` var holds what the param's role binds (`ParamRole::binds_exists`), and
    /// of those only the lowest for a `New` param.
    pub(super) fn candidate_slots<'a>(
        &'a self,
        p: &Param,
        state: &'a StateSlice,
    ) -> impl Iterator<Item = u8> + 'a {
        let exists = self.entity(p.entity).exists;
        let n = self.slots(p.entity);
        let wanted = p.role.binds_exists();
        let most = match p.role {
            ParamRole::New => 1,
            _ => n,
        };
        (0..n)
            .filter(move |&s| wanted.is_none_or(|w| state.get(self, exists, s) == w))
            .take(most)
            .map(|s| id8(s))
    }

    /// The bindings of `action` in `state` before any guard reads them: each param on one of
    /// its `candidate_slots`, the last param varying fastest. `each_planned` falls back to it
    /// past `MASK_SLOTS` slots or `MASK_PARAMS` params, and the guard scan reads it.
    pub(super) fn bindings(&self, action: &Action, state: &StateSlice) -> Vec<Vec<u8>> {
        self.bindings_for(action, state, false)
    }

    /// `bindings`, except that with `crowd` a `New` param with no free slot takes every slot,
    /// as if the bound left one free.
    pub(super) fn bindings_for(
        &self,
        action: &Action,
        state: &StateSlice,
        crowd: bool,
    ) -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = vec![Vec::new()];
        for p in &action.params {
            let mut slots: Vec<u8> = self.candidate_slots(p, state).collect();
            if slots.is_empty() && crowd && p.role == ParamRole::New {
                slots = (0..id8(self.slots(p.entity))).collect();
            }
            out = out
                .into_iter()
                .flat_map(|prefix| {
                    slots.iter().map(move |s| {
                        let mut b = prefix.clone();
                        b.push(*s);
                        b
                    })
                })
                .collect();
            if out.is_empty() {
                break;
            }
        }
        out
    }

    /// Whether every pre-state guard of `action` holds under `params`, each read by `eval`.
    pub(super) fn pre_guards_hold(
        &self,
        action: &Action,
        state: &StateSlice,
        params: &[u8],
    ) -> bool {
        let mut env = Env::new(params);
        action
            .guards
            .iter()
            .filter(|g| !g.reads_successor())
            .all(|g| self.eval(&g.pred, state, &mut env))
    }

    /// Calls `found` with each of the `bindings` of `action` in `state` whose pre-guards hold,
    /// in `bindings` order, reading the param masks of `masks`, all of `state` and of this
    /// system's tests. A build with
    /// debug assertions or the `shadow` feature checks the result against two twins: the
    /// masks of `action` alone (`each_planned`, `reference.rs`), and `bindings` filtered by
    /// `pre_guards_hold`.
    fn each_enabled(
        &self,
        action: &Action,
        plan: &Plan,
        masks: &mut Masks,
        state: &StateSlice,
        found: impl FnMut(&[u8]),
    ) {
        #[cfg(not(any(debug_assertions, feature = "shadow")))]
        self.each_masked(action, plan, masks, state, found);
        #[cfg(any(debug_assertions, feature = "shadow"))]
        {
            let mut found = found;
            let mut got: Vec<Box<[u8]>> = Vec::new();
            self.each_masked(action, plan, masks, state, |params| got.push(params.into()));
            let mut planned: Vec<Box<[u8]>> = Vec::new();
            reference::each_planned(self, action, plan, state, |params| {
                planned.push(params.into())
            });
            assert!(
                got == planned,
                "shadow: each_masked({}) in state {:?}: masked {got:?}, each_planned {planned:?}",
                action.name,
                &state.0
            );
            #[cfg(feature = "shadow")]
            crate::shadow::compared(crate::shadow::Twin::EnableMask);
            let want = reference::enabled_bindings(self, action, state);
            assert!(
                planned == want,
                "shadow: each_enabled({}) in state {:?}: planned {planned:?}, reference {want:?}",
                action.name,
                &state.0
            );
            #[cfg(feature = "shadow")]
            crate::shadow::compared(crate::shadow::Twin::EachEnabled);
            got.iter().for_each(|params| found(params));
        }
    }

    /// The enabled bindings of `action` as `plan` reads the guards, each param's candidates
    /// the mask of its `SlotTest` (#713): a slot that fails its param's row tests is no
    /// candidate, and a candidate is enabled when the rest of the pre-state guards hold. The
    /// masks are `masks`, shared by every action read in `state`, so a test two params have
    /// in common is computed once per state, and an action with a param no slot passes is
    /// turned down after reading one held mask. It walks the choices in buffers on the stack,
    /// so a state where the action cannot run costs no allocation.
    pub(super) fn each_masked(
        &self,
        action: &Action,
        plan: &Plan,
        masks: &mut Masks,
        state: &StateSlice,
        mut found: impl FnMut(&[u8]),
    ) {
        let Some(tests) = plan.tests.as_deref() else {
            for params in self.bindings(action, state) {
                if self.pre_guards_hold(action, state, &params) {
                    found(&params);
                }
            }
            return;
        };
        let count = tests.len();
        // Every param has a candidate, or the action cannot run: read before anything is
        // written, so an action that cannot run writes nothing.
        for &t in tests {
            if masks.of(t, state) == 0 {
                return;
            }
        }
        // Per param: its candidate slots, bit `s` for slot `s`, each now held.
        let mut of = [0u64; MASK_PARAMS];
        for (mask, &t) in of.iter_mut().zip(tests) {
            *mask = masks.of(t, state);
        }
        let of = &of[..count];
        let mut params = [0u8; MASK_PARAMS];
        for (param, mask) in params.iter_mut().zip(of) {
            *param = lowest(*mask);
        }
        loop {
            if self.rest_holds(plan, state, &params[..count]) {
                found(&params[..count]);
            }
            // The last param varies fastest, as `bindings` lists them.
            let mut i = count;
            loop {
                if i == 0 {
                    return;
                }
                i -= 1;
                let above = of[i] & (u64::MAX << params[i] << 1);
                if above != 0 {
                    params[i] = lowest(above);
                    break;
                }
                params[i] = lowest(of[i]);
            }
        }
    }

    /// Whether the pre-state guards `plan` leaves beside the row tests hold, read compiled.
    pub(super) fn rest_holds(&self, plan: &Plan, state: &StateSlice, params: &[u8]) -> bool {
        (plan.pre_compiled.iter().enumerate()).all(|(i, compiled)| {
            #[cfg(feature = "perf")]
            let holds = super::perf::evaluated(plan.pre_kinds[i], || {
                compiled.holds(self, state, params, None)
            });
            #[cfg(not(feature = "perf"))]
            let holds = compiled.holds(self, state, params, None);
            #[cfg(feature = "shadow")]
            {
                let pred = &plan.pre[i];
                let want = self.eval(pred, state, &mut Env::new(params));
                super::compiled::check(holds, want, pred, state, params);
            }
            let _ = i;
            holds
        })
    }

    /// Whether a step under `params` from `s` does what `e` says to the child row at `slot`.
    pub(super) fn each_matches(&self, e: &Each, params: &[u8], s: &StateSlice, slot: u8) -> bool {
        let mut env = Env::new(params);
        env.bound.push(slot);
        s.is_present(self, e.child, usize::from(slot)) && self.eval(&e.matches, s, &mut env)
    }

    /// The cells `e` writes from `s` under `params`, with their values; `None` where a sum is no
    /// number of its column.
    fn each_writes(
        &self,
        e: &Each,
        params: &[u8],
        s: &StateSlice,
    ) -> Option<Vec<(VarId, usize, Value)>> {
        let rows: Vec<usize> = (0..self.slots(e.child))
            .filter(|&x| self.each_matches(e, params, s, id8(x)))
            .collect();
        let mut out = Vec::new();
        for set in &e.sets {
            for &x in &rows {
                let to = match &set.to {
                    EachTo::Lit(v) => *v,
                    EachTo::Arms(arms) => {
                        let from = s.get(self, set.var, x);
                        arms.iter().find(|arm| arm.from == from)?.to
                    }
                };
                out.push((set.var, x, to));
            }
        }
        for sum in &e.sums {
            let mut gains: Vec<(usize, i64)> = Vec::new();
            for &x in &rows {
                let row = match sum.of {
                    SumRow::Param(p) => usize::from(params[usize::from(p)]),
                    SumRow::Key(key) => {
                        let parent = (0..self.most_slots())
                            .find(|&k| self.var(key).domain.of_slot(id8(k)) == s.get(self, key, x));
                        parent?
                    }
                };
                let amount = (self.var(sum.amount).domain).number(s.get(self, sum.amount, x))?;
                match gains.iter_mut().find(|(r, _)| *r == row) {
                    Some((_, n)) => *n += amount,
                    None => gains.push((row, amount)),
                }
            }
            let domain = &self.var(sum.var).domain;
            for (row, n) in gains {
                let before = domain.number(s.get(self, sum.var, row))?;
                let after = if sum.minus { before - n } else { before + n };
                out.push((sum.var, row, domain.of_number(after)?));
            }
        }
        Some(out)
    }

    pub(super) fn successors(&self, act: ActId, params: &[u8], s: &StateSlice) -> Vec<State> {
        self.successors_by(&self.actions[act.index()], act, params, s)
    }

    /// `successors` by the effects of `action`: `act`'s own, or some of its choices.
    pub(super) fn successors_by(
        &self,
        action: &Action,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
    ) -> Vec<State> {
        let plan = &self.plans()[act.index()];
        let mut out = Vec::new();
        let mut scratch = s.to_owned();
        let every = |_: usize, _: &StateSlice| true;
        let next = Successor::start(s, &mut scratch, action, plan, every, |next: &mut State| {
            out.push(next.clone())
        });
        self.each_successor(action, params, s, next);
        out
    }

    /// Applies the effects of `action` bound to `params` to `next`, a successor of `s`, and
    /// hands it on: one, or one per value of each choice the effects leave open, less those a
    /// post-guard given to `next` refuses. `next` is the only handle this function has that can write a state, and
    /// it holds every write to the cells of `action_writes` (`Successor`).
    fn each_successor<'a, G: Fn(usize, &StateSlice) -> bool, F: FnMut(&mut State)>(
        &self,
        action: &'a Action,
        params: &[u8],
        s: &StateSlice,
        mut next: Successor<'_, G, F>,
    ) {
        let slot = |p: u8| usize::from(params[usize::from(p)]);
        let deletes = || {
            (action.effects.iter()).filter_map(|eff| match eff {
                Effect::Delete { param } => Some(*param),
                _ => None,
            })
        };
        // The choices the effects leave open, in effect order: on the stack up to `FEW`.
        const FEW: usize = 8;
        let mut few = [Fork::NONE; FEW];
        let mut many: Vec<Fork<'_>> = Vec::new();
        let mut count = 0;
        let mut choose = |fork: Fork<'a>| {
            if count < FEW {
                few[count] = fork;
            } else {
                if many.is_empty() {
                    many.extend_from_slice(&few);
                }
                many.push(fork);
            }
            count += 1;
        };
        for (effect, eff) in action.effects.iter().enumerate() {
            match eff {
                Effect::Create { param } => {
                    let e = action.params[usize::from(*param)].entity;
                    next.set(self, self.entity(e).exists, slot(*param), Value::PRESENT);
                }
                Effect::Delete { .. } => {}
                Effect::Assign {
                    var, param, rhs, ..
                } => {
                    let v = match rhs {
                        Rhs::Lit(v) => *v,
                        Rhs::Param(q) => self.var(*var).domain.of_slot(params[usize::from(*q)]),
                    };
                    next.set(self, *var, slot(*param), v);
                }
                Effect::Transition {
                    var, param, arms, ..
                } => {
                    let from = s.get(self, *var, slot(*param));
                    let mut tos = arms.iter().filter(|arm| arm.from == from).map(|arm| arm.to);
                    match (tos.next(), tos.next()) {
                        (None, _) => {}
                        (Some(to), None) => next.set(self, *var, slot(*param), to),
                        // A choice forks after every other effect, so each arm carries them.
                        (Some(_), Some(_)) => choose(Fork {
                            effect,
                            var: *var,
                            param: *param,
                            slot: slot(*param),
                            values: Values::Arms { arms, from },
                        }),
                    }
                }
                Effect::Choose {
                    var, param, values, ..
                } => choose(Fork {
                    effect,
                    var: *var,
                    param: *param,
                    slot: slot(*param),
                    values: Values::Listed(values),
                }),
                Effect::Each(e) => {
                    let Some(writes) = self.each_writes(e, params, s) else {
                        return;
                    };
                    for (var, slot, v) in writes {
                        next.set(self, var, slot, v);
                    }
                }
                Effect::Tick => {
                    let now = self.now.expect("tick without a clock");
                    let v = s.get(self, now, 0);
                    next.set(self, now, 0, Value(v.0 + 1));
                }
            }
        }
        for p in deletes() {
            let e = action.params[usize::from(p)].entity;
            let decl = self.entity(e);
            // A deleted row keeps its keys: it names the rows it named, so a later step that
            // reads the key reads the parent the row had.
            for &var in decl.columns.iter() {
                next.set(self, var, slot(p), self.var(var).base);
            }
            next.set(self, decl.exists, slot(p), Value::DELETED);
        }
        let forks = match count {
            0..=FEW => &mut few[..count],
            _ => &mut many[..],
        };
        // A deleted row's choices are not made.
        let mut kept = 0;
        for i in 0..forks.len() {
            if !deletes().any(|p| p == forks[i].param) {
                forks[kept] = forks[i];
                kept += 1;
            }
        }
        if kept == 0 {
            return next.finish();
        }
        next.fork(self, &forks[..kept]);
    }

    /// Every move from `s`, in BFS order: actions by index, then `bindings`, then the
    /// successors of each binding whose pre-guards hold, keeping those whose post-guards hold.
    /// With a reduction, the S actions are left out and the class moves come last.
    pub(crate) fn moves(&self, s: &StateSlice) -> impl Iterator<Item = Move> {
        let mut out = Moves::default();
        self.moves_into(s, &mut s.to_owned(), &mut out);
        out.into_moves().into_iter()
    }

    /// `moves`, appended to `out`. `scratch` is any state of this system; it is overwritten.
    pub(crate) fn moves_into(&self, s: &StateSlice, scratch: &mut State, out: &mut Moves) {
        #[cfg(feature = "perf")]
        super::perf::expanded();
        self.moves_of_into(s, true, scratch, None, out);
    }

    /// `moves_into`, each action's moves taken from `cache` where it holds them and recorded
    /// in it where it does not (`step_cache.rs`): the same moves, in the same order.
    pub(super) fn moves_cached_into(
        &self,
        s: &StateSlice,
        scratch: &mut State,
        cache: &mut StepCache,
        out: &mut Moves,
    ) {
        #[cfg(feature = "perf")]
        super::perf::expanded();
        self.moves_of_into(s, true, scratch, Some(cache), out);
    }

    /// Calls `found` with each move from `s` of an action `skip` does not name, without the
    /// reduction: its action, its params, and its successor, which `found` may change. With
    /// `cache`, an action's moves are taken from it when it holds them, and recorded in it
    /// when it does not (`step_cache.rs`); either way `found` gets the moves `each_step`
    /// hands on, in its order. A debug or `shadow` build holds each hit to `each_step`
    /// (`step_cache/reference.rs`).
    pub(crate) fn each_raw_move(
        &self,
        s: &StateSlice,
        skip: impl Fn(ActId) -> bool,
        scratch: &mut State,
        mut cache: Option<&mut StepCache>,
        mut found: impl FnMut(ActId, &[u8], &mut State),
    ) {
        let (actions, plans) = (&self.actions, self.plans());
        let mut masks = Masks::new(self.planned());
        if let Some(cache) = cache.as_deref_mut() {
            cache.start(self);
        }
        // Over the actions and their plans together, as before the cache: a system whose
        // actions changed after its plans were made walks only the actions it has.
        for (ai, (action, plan)) in actions.iter().zip(plans).enumerate() {
            let act = ActId::at(ai);
            if skip(act) {
                continue;
            }
            let Some(cache) = cache.as_deref_mut() else {
                self.each_step(act, &mut masks, s, scratch, None, &mut found);
                continue;
            };
            let look = cache.look(ai, plan, s);
            #[cfg(feature = "perf")]
            super::perf::stepped(match look {
                Look::Hit(_) => 0,
                Look::Miss => 1,
                Look::Off => 2,
            });
            match look {
                Look::Hit(moves) => {
                    #[cfg(any(debug_assertions, feature = "shadow"))]
                    step_cache::reference::check_hit(self, act, &mut masks, s, scratch, moves);
                    let params = action.params.len();
                    step_cache::each_cached(moves, params, s, scratch, |params, next| {
                        found(act, params, next)
                    });
                }
                Look::Miss => {
                    let (log, moves) = cache.recorder();
                    self.each_step(
                        act,
                        &mut masks,
                        s,
                        scratch,
                        Some(log),
                        |act, params, next| {
                            step_cache::record(log, moves, params, next);
                            found(act, params, next)
                        },
                    );
                    cache.store();
                }
                Look::Off => self.each_step(act, &mut masks, s, scratch, None, &mut found),
            }
        }
    }

    /// Calls `found` with each move of `act` from `s`: each binding `each_enabled` finds, in
    /// its order, and each successor `each_successor` hands on whose post-state guards hold.
    /// With `log`, each binding's writes are logged there (`Successor::logged`), the log
    /// emptied before each binding.
    pub(super) fn each_step(
        &self,
        act: ActId,
        masks: &mut Masks,
        s: &StateSlice,
        scratch: &mut State,
        log: Option<&RefCell<Vec<u32>>>,
        mut found: impl FnMut(ActId, &[u8], &mut State),
    ) {
        let (action, plan) = (&self.actions[act.index()], &self.plans()[act.index()]);
        self.each_enabled(action, plan, masks, s, |params| {
            self.step_at(act, params, s, scratch, log, &mut found);
        });
    }

    /// Calls `found` with each successor of `act` at the enabled binding `params` from `s`
    /// whose post-state guards hold, in `each_successor`'s order. With `log`, the binding's
    /// writes are logged there, the log emptied first.
    fn step_at(
        &self,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
        scratch: &mut State,
        log: Option<&RefCell<Vec<u32>>>,
        found: &mut impl FnMut(ActId, &[u8], &mut State),
    ) {
        self.step_at_with(act, params, s, scratch, log, &|_, _, _| None, found);
    }

    /// `step_at`, with each post-state guard read by `over` where it answers.
    #[allow(clippy::too_many_arguments)]
    fn step_at_with(
        &self,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
        scratch: &mut State,
        log: Option<&RefCell<Vec<u32>>>,
        over: &impl Fn(usize, &StateSlice, Option<&StateSlice>) -> Option<bool>,
        found: &mut impl FnMut(ActId, &[u8], &mut State),
    ) {
        let (action, plan) = (&self.actions[act.index()], &self.plans()[act.index()]);
        if let Some(log) = log {
            log.borrow_mut().clear();
        }
        // Whether the `i`th post-state guard holds of the successor `next`.
        let admits = |i: usize, next: &StateSlice| {
            let (g, guard) = (plan.post[i], &plan.post_compiled[i]);
            if let Some(holds) = over(g, s, Some(next)) {
                return holds;
            }
            let read = || guard.holds(self, s, params, Some(next));
            #[cfg(feature = "perf")]
            let holds = super::perf::evaluated(super::perf::Kind::Post, read);
            #[cfg(not(feature = "perf"))]
            let holds = read();
            #[cfg(feature = "shadow")]
            {
                let want = super::compiled::eval_guard(self, &action.guards[g], s, params, next);
                super::compiled::check(holds, want, &action.guards[g].pred, s, params);
            }
            holds
        };
        let next = Successor::start(s, scratch, action, plan, admits, |next: &mut State| {
            #[cfg(any(debug_assertions, feature = "shadow"))]
            self.check_writes(act, s, next);
            found(act, params, next);
        })
        .logged(log);
        self.each_successor(action, params, s, next);
    }

    /// Calls `found` with each move of `act` at the one binding `params` from `s`: the moves
    /// of `each_step` whose binding is `params`, in its order, without walking the others.
    /// The binding is enabled when each param's slot is one of its `candidate_slots` and the
    /// pre-state guards hold (`pre_guards_hold`), as `bindings` and `each_enabled` read them.
    /// The symbolic engine asks one binding of an action at a time (`symbolic/learn.rs`). A
    /// debug or `shadow` build holds the moves to `each_step`'s at that binding.
    pub(crate) fn each_bound_move(
        &self,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
        scratch: &mut State,
        mut found: impl FnMut(&[u8], &mut State),
    ) {
        let action = &self.actions[act.index()];
        let enabled = self.binds(action, params, s) && self.pre_guards_hold(action, s, params);
        #[cfg(any(debug_assertions, feature = "shadow"))]
        let mut got: Vec<Box<[u8]>> = Vec::new();
        if enabled {
            self.step_at(act, params, s, scratch, None, &mut |_, params, next| {
                #[cfg(any(debug_assertions, feature = "shadow"))]
                got.push(next.0.clone());
                found(params, next)
            });
        }
        #[cfg(any(debug_assertions, feature = "shadow"))]
        {
            let mut want: Vec<Box<[u8]>> = Vec::new();
            let mut masks = Masks::new(self.planned());
            self.each_step(act, &mut masks, s, scratch, None, |_, at, next| {
                if at == params {
                    want.push(next.0.clone());
                }
            });
            assert!(
                got == want,
                "shadow: each_bound_move({}, {params:?}) in state {:?}: {got:?}, each_step {want:?}",
                action.name,
                &s.0
            );
        }
    }
}

impl TransitionSystem {
    /// Whether each of `action`'s params can take its slot in `params` in `s`: the slot is one
    /// of its `candidate_slots`.
    fn binds(&self, action: &Action, params: &[u8], s: &StateSlice) -> bool {
        params.len() == action.params.len()
            && (action.params.iter().zip(params)).all(|(p, &slot)| self.is_candidate(p, slot, s))
    }

    /// Whether `slot` is one of `p`'s `candidate_slots` in `s`.
    pub(crate) fn is_candidate(&self, p: &Param, slot: u8, s: &StateSlice) -> bool {
        let exists = self.entity(p.entity).exists;
        let at = usize::from(slot);
        let wanted = p.role.binds_exists();
        at < self.slots(p.entity)
            && wanted.is_none_or(|w| s.get(self, exists, at) == w)
            && (p.role != ParamRole::New
                || (0..at).all(|j| s.get(self, exists, j) != Value::ABSENT))
    }

    /// The moves of `each_bound_move` at `params` for which `over` holds of each guard it
    /// answers for, in place of the guard: `over(guard, state, successor)`, the successor
    /// `None` for a pre-state guard. The symbolic engine asks one way a guard can hold at a
    /// time (`symbolic/lift.rs`); the moves are those labelled with the binding, and a debug
    /// or `shadow` build holds them to be among `each_bound_move`'s.
    pub(crate) fn each_lifted_move(
        &self,
        act: ActId,
        params: &[u8],
        over: &impl Fn(usize, &StateSlice, Option<&StateSlice>) -> Option<bool>,
        s: &StateSlice,
        scratch: &mut State,
        mut found: impl FnMut(&[u8], &mut State),
    ) {
        let action = &self.actions[act.index()];
        let pre = |(g, guard): (usize, &crate::lifecycle::types::Guard)| {
            over(g, s, None).unwrap_or_else(|| self.eval(&guard.pred, s, &mut Env::new(params)))
        };
        let enabled = self.binds(action, params, s)
            && (action.guards.iter().enumerate())
                .filter(|(_, g)| !g.reads_successor())
                .all(pre);
        #[cfg(any(debug_assertions, feature = "shadow"))]
        let mut got: Vec<Box<[u8]>> = Vec::new();
        if enabled {
            self.step_at_with(
                act,
                params,
                s,
                scratch,
                None,
                over,
                &mut |_, params, next| {
                    #[cfg(any(debug_assertions, feature = "shadow"))]
                    got.push(next.0.clone());
                    found(params, next)
                },
            );
        }
        #[cfg(any(debug_assertions, feature = "shadow"))]
        {
            let mut all: Vec<Box<[u8]>> = Vec::new();
            self.each_bound_move(act, params, s, scratch, |_, next| all.push(next.0.clone()));
            assert!(
                got.iter().all(|m| all.contains(m)),
                "shadow: each_lifted_move({}, {params:?}) in state {:?}: {got:?}, not among each_bound_move's {all:?}",
                action.name,
                &s.0
            );
        }
    }
}

/// The lowest slot of a mask that has one.
#[inline]
#[allow(clippy::cast_possible_truncation)]
pub(super) fn lowest(mask: u64) -> u8 {
    // At most 63.
    mask.trailing_zeros() as u8
}
