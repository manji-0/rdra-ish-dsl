//! The successor `each_successor` builds, behind the one handle it can write it through
//! (claims A1, B6 of docs/theory/claims.md). `each_successor` gets a `Successor`, never the
//! `State` under it: the state is a private field of this module, so every byte the effects
//! write goes through `Successor::set` (or `Successor::fork`'s choices), and each is held to
//! the cells of the action's `action_writes` (`Plan::writes`) as it is written. A write to a
//! cell outside them, a var `action_writes` misses or a slot past its var's last, stops the
//! run as a tool error naming the action and the var (a debug or `shadow` build panics with
//! `shadow:`).

use std::cell::RefCell;

use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::id32;
use crate::lifecycle::types::{Action, Arm, Choice, Value, VarId};
use crate::lifecycle::TransitionSystem;

use super::plan::Plan;

#[cfg(feature = "shadow")]
mod reference;

thread_local! {
    /// The state a fork puts back after each combination (`Successor::fork`), kept from one
    /// fork to the next.
    static BASE: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) };
}

/// A choice an action's effects leave open: a slot of a var, the param that binds it, and
/// the values it may take.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fork<'a> {
    /// The index of its effect in `Action::effects`. The forks of a step are in effect order.
    pub effect: usize,
    pub var: VarId,
    pub param: u8,
    pub slot: usize,
    pub values: Values<'a>,
}

impl Fork<'_> {
    /// A placeholder, for an array of forks not yet made.
    pub const NONE: Fork<'static> = Fork {
        effect: 0,
        var: VarId(0),
        param: 0,
        slot: 0,
        values: Values::Listed(&[]),
    };
}

/// The values of a `Fork`, read where the action holds them: the `to` of each arm of a
/// transition whose `from` is the slot's value, or the values of a choice, in order.
#[derive(Clone, Copy, Debug)]
pub(super) enum Values<'a> {
    Arms {
        arms: &'a [Arm],
        from: Value,
    },
    Listed(&'a [Choice]),
    #[cfg(test)]
    Raw(&'a [Value]),
}

impl<'a> Values<'a> {
    /// The index of the first value, `None` when there is none.
    fn first(self) -> Option<usize> {
        self.from(0)
    }

    /// The index of the value after the one at `i`.
    fn after(self, i: usize) -> Option<usize> {
        self.from(i + 1)
    }

    /// The index of the first value at `i` or past it.
    fn from(self, i: usize) -> Option<usize> {
        match self {
            Values::Arms { arms, from } => (arms.get(i..)?.iter())
                .position(|arm| arm.from == from)
                .map(|k| i + k),
            Values::Listed(values) => (i < values.len()).then_some(i),
            #[cfg(test)]
            Values::Raw(values) => (i < values.len()).then_some(i),
        }
    }

    /// The value at index `i`.
    fn at(self, i: usize) -> Value {
        match self {
            Values::Arms { arms, .. } => arms[i].to,
            Values::Listed(values) => values[i].value,
            #[cfg(test)]
            Values::Raw(values) => values[i],
        }
    }
}

/// A successor of `s` under one action, started as a copy of `s`, and where it goes once its
/// effects are applied (`found`) and every post-state guard holds of it (`admits`).
pub(super) struct Successor<'a, G: Fn(usize, &StateSlice) -> bool, F: FnMut(&mut State)> {
    next: &'a mut State,
    action: &'a Action,
    plan: &'a Plan,
    /// Whether the guard at this index of `Plan::post` holds of the successor.
    admits: G,
    found: F,
    /// When the step is being recorded for the step cache (`step_cache.rs`): every cell a
    /// write lands on, in order, a fork's cells included, so that `found` can read which
    /// cells the step wrote.
    log: Option<&'a RefCell<Vec<u32>>>,
}

impl<'a, G: Fn(usize, &StateSlice) -> bool, F: FnMut(&mut State)> Successor<'a, G, F> {
    /// The successor of `s` under `action`, whose plan is `plan`, built in `scratch`.
    pub fn start(
        s: &StateSlice,
        scratch: &'a mut State,
        action: &'a Action,
        plan: &'a Plan,
        admits: G,
        found: F,
    ) -> Self {
        scratch.0.copy_from_slice(&s.0);
        Successor {
            next: scratch,
            action,
            plan,
            admits,
            found,
            log: None,
        }
    }

    /// The same successor, with every cell a write lands on appended to `log`.
    pub fn logged(self, log: Option<&'a RefCell<Vec<u32>>>) -> Self {
        Successor { log, ..self }
    }

    /// Writes `value` to slot `slot` of `var`, once that cell is checked to be one the action
    /// writes.
    #[inline]
    pub fn set(&mut self, ts: &TransitionSystem, var: VarId, slot: usize, value: Value) {
        let cell = self.cell(ts, var, slot);
        self.next.0[cell] = value.0;
        if let Some(log) = self.log {
            log.borrow_mut().push(id32(cell));
        }
    }

    /// Hands the successor to `found` when every guard holds of it.
    pub fn finish(mut self) {
        if (0..self.plan.post.len()).all(|g| (self.admits)(g, self.next)) {
            (self.found)(self.next)
        }
    }

    /// Hands `found` one successor per combination of the `forks`' values of which every guard
    /// holds, the first fork's varying slowest, each written as `set` writes. The combinations
    /// are made in place, in the one state under `self`, a fork's cell at a time: a guard is
    /// read as soon as the forks of every effect it reads are written (`Plan::post_after`), so a
    /// value it refuses is dropped with every combination of the later forks. A column a guard
    /// pins to others, as a copy or a sum, then costs its own values and not their product with
    /// the rest. Once handed on, the state as it was before the forks, which `found` may have
    /// changed, is put back. Every fork's cell is checked before any successor is handed on, and
    /// a fork with no values leaves none. A `shadow` build holds the successors to
    /// `successor/reference.rs`, which builds every combination in a state of its own and reads
    /// the guards of each.
    pub fn fork(mut self, ts: &TransitionSystem, forks: &[Fork<'_>]) {
        // Per fork: its cell, and the index of the value it holds now.
        const FEW: usize = 8;
        let mut few = [(0usize, 0usize); FEW];
        let mut many = Vec::new();
        let at = match forks.len() {
            n @ 0..=FEW => &mut few[..n],
            n => {
                many.resize(n, (0, 0));
                &mut many[..]
            }
        };
        let mut empty = false;
        for (fork, (cell, i)) in forks.iter().zip(at.iter_mut()) {
            *cell = self.cell(ts, fork.var, fork.slot);
            if let Some(log) = self.log {
                log.borrow_mut().push(id32(*cell));
            }
            match fork.values.first() {
                Some(first) => *i = first,
                None => empty = true,
            }
        }
        #[cfg(feature = "shadow")]
        let (want, mut got) = (
            reference::forked(ts, self.next, forks, self.plan.post.len(), &self.admits),
            Vec::new(),
        );
        let n = forks.len();
        if !empty && self.admitted(forks, 0) {
            let mut base = BASE.take();
            base.clear();
            base.extend_from_slice(&self.next.0);
            // The forks before `k` hold values their guards admit.
            let mut k = 0;
            loop {
                if k < n {
                    let (cell, i) = at[k];
                    self.next.0[cell] = forks[k].values.at(i).0;
                    if self.admitted(forks, k + 1) {
                        k += 1;
                        continue;
                    }
                } else {
                    #[cfg(feature = "shadow")]
                    got.push(self.next.clone());
                    (self.found)(self.next);
                    self.next.0.copy_from_slice(&base);
                    for (fork, &(cell, i)) in forks.iter().zip(at.iter()) {
                        self.next.0[cell] = fork.values.at(i).0;
                    }
                    if n == 0 {
                        break;
                    }
                    k -= 1;
                }
                // The next value of fork `k`, or of the last one before it that has one.
                let more = loop {
                    match forks[k].values.after(at[k].1) {
                        Some(next) => {
                            at[k].1 = next;
                            break true;
                        }
                        None if k == 0 => break false,
                        None => {
                            at[k].1 = forks[k].values.first().expect("a fork with values");
                            k -= 1;
                        }
                    }
                };
                if !more {
                    break;
                }
            }
            BASE.set(base);
        }
        #[cfg(feature = "shadow")]
        reference::check_forked(self.action, &got, &want);
    }

    /// Whether the guards hold that can be read once the first `k` of `forks` are written, and
    /// not before.
    #[inline]
    fn admitted(&self, forks: &[Fork<'_>], k: usize) -> bool {
        // The effects applied before fork `i` is written: every effect but the later choices.
        let before = |i: usize| forks.get(i).map_or(usize::MAX, |f| f.effect);
        let (from, to) = (k.checked_sub(1).map(before), before(k));
        (self.plan.post_after.iter().enumerate())
            .filter(|(_, &after)| after <= to && from.is_none_or(|from| after > from))
            .all(|(g, _)| (self.admits)(g, self.next))
    }

    /// The state byte slot `slot` of `var` is held in, checked to be one `action_writes`
    /// names.
    #[inline]
    fn cell(&self, ts: &TransitionSystem, var: VarId, slot: usize) -> usize {
        let cell = ts.offset(var) + slot;
        if !self.plan.writes.get(cell).copied().unwrap_or(false) {
            fault(ts, self.action, var, slot, cell);
        }
        cell
    }
}

#[cold]
#[inline(never)]
fn fault(ts: &TransitionSystem, action: &Action, var: VarId, slot: usize, cell: usize) -> ! {
    let held = (ts.var_ids())
        .find(|v| ts.offset(*v) <= cell && cell < ts.offset(*v) + ts.slots_of(&ts.var(*v).kind));
    let changes = match held {
        Some(v) if v == var => ts.var_name(var),
        Some(v) => format!(
            "{}, writing slot {slot} of {}",
            ts.var_name(v),
            ts.var_name(var)
        ),
        None => format!(
            "byte {cell}, past the state's {} bytes, writing slot {slot} of {}",
            ts.width,
            ts.var_name(var)
        ),
    };
    let fault = format!(
        "step of {} changes {changes}, which action_writes leaves out",
        action.name
    );
    crate::shadow_assert!(false, "shadow: {fault}");
    panic!("tool error: a {fault} (a tool bug, not a finding about the model)");
}

#[cfg(test)]
mod tests {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::*;
    use crate::lifecycle::{Bounds, Scope};

    /// The systems of samples/formal-verification/order.rdra and of samples/ec-site (whose
    /// vars hold several slots), each with an initial state.
    fn systems() -> Vec<(TransitionSystem, State)> {
        let root = crate::lifecycle::tests::repo_root();
        ["samples/formal-verification/order.rdra", "samples/ec-site"]
            .into_iter()
            .map(|rel| {
                let model = crate::load_project(&[root.join(rel)], None)
                    .unwrap_or_else(|e| panic!("{rel}: {e}"))
                    .model;
                let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
                let s = ts.initial_states().remove(0);
                (ts, s)
            })
            .collect()
    }

    /// The guards of a step these tests write: none refuses a successor.
    type Admits = fn(usize, &StateSlice) -> bool;
    const EVERY: Admits = |_, _| true;

    /// The successors a step of action `a` from `s` hands on after `write`, or the message
    /// it stops with.
    fn step(
        ts: &TransitionSystem,
        a: usize,
        s: &State,
        write: impl FnOnce(Successor<'_, Admits, &mut dyn FnMut(&mut State)>),
    ) -> Result<Vec<State>, String> {
        let mut got = Vec::new();
        let mut scratch = s.clone();
        let mut found = |n: &mut State| got.push(n.clone());
        let ran = catch_unwind(AssertUnwindSafe(|| {
            let found: &mut dyn FnMut(&mut State) = &mut found;
            write(Successor::start(
                s,
                &mut scratch,
                &ts.actions[a],
                &ts.plans()[a],
                EVERY,
                found,
            ))
        }));
        match ran {
            Ok(()) => Ok(got),
            Err(e) => Err(e.downcast_ref::<String>().cloned().unwrap_or_default()),
        }
    }

    /// A write through `Successor::set` lands exactly when its cell is one of the action's
    /// `action_writes`, and otherwise stops the step naming the action: on a var outside the
    /// set, on a slot one past its var's last, and past the state's end.
    #[test]
    fn a_write_is_caught_exactly_when_its_action_does_not_write_the_cell() {
        let (mut landed, mut var, mut overrun, mut past) = (0, 0, 0, 0);
        for (ts, s) in systems() {
            for (a, plan) in ts.plans().iter().enumerate() {
                for v in ts.var_ids() {
                    let n = ts.slots_of(&ts.var(v).kind);
                    for slot in 0..=n {
                        let cell = ts.offset(v) + slot;
                        let value = Value(s.0.get(cell).map_or(0, |b| b ^ 1));
                        let got = step(&ts, a, &s, |mut next| {
                            next.set(&ts, v, slot, value);
                            next.finish()
                        });
                        match (plan.writes.get(cell).copied(), got) {
                            (Some(true), Ok(got)) => {
                                let mut want = s.clone();
                                want.0[cell] = value.0;
                                assert_eq!(got, vec![want]);
                                landed += 1;
                            }
                            (Some(false) | None, Err(e)) => {
                                let name = &ts.actions[a].name;
                                assert!(
                                    e.contains(&format!("step of {name} changes"))
                                        && e.contains("which action_writes leaves out"),
                                    "{e}"
                                );
                                match (cell < ts.width, slot < n) {
                                    (true, true) => var += 1,
                                    (true, false) => overrun += 1,
                                    (false, _) => {
                                        assert!(e.contains("past the state's"), "{e}");
                                        past += 1
                                    }
                                }
                            }
                            (w, got) => panic!("cell {cell}: writes {w:?}, step {got:?}"),
                        }
                    }
                }
            }
        }
        assert!(
            landed > 0 && var > 0 && overrun > 0 && past > 0,
            "{landed} landed, {var} other-var, {overrun} overrun and {past} past-the-end writes"
        );
    }

    /// `Successor::fork` holds a choice to the same cells: on a cell the action writes it
    /// hands on one successor per value, and on another it stops the step.
    #[test]
    fn a_choice_is_held_to_the_cells_its_action_writes() {
        let (ts, s) = systems().remove(0);
        let writes = &ts.plans()[0].writes;
        let var = |written: bool| {
            (ts.var_ids())
                .find(|v| writes[ts.offset(*v)] == written)
                .expect("a var of each kind")
        };
        let fork = |v: VarId| {
            step(&ts, 0, &s, |next| {
                next.fork(&ts, &[raw(v, &[Value(1), Value(2)])])
            })
        };
        assert_eq!(fork(var(true)).map(|got| got.len()), Ok(2));
        let e = fork(var(false)).expect_err("a choice on a cell the action does not write");
        assert!(e.contains("which action_writes leaves out"), "{e}");
    }

    /// A fork on slot 0 of `var`, of `values`.
    fn raw(var: VarId, values: &[Value]) -> Fork<'_> {
        Fork {
            effect: 0,
            var,
            param: 0,
            slot: 0,
            values: Values::Raw(values),
        }
    }

    /// `Successor::fork` hands on every combination of its forks' values, the first fork's
    /// varying slowest, each from the state as it was before the forks whatever the one
    /// before it was changed to, and none when a fork has no values.
    #[test]
    fn a_fork_hands_on_each_combination_from_the_state_before_it() {
        let (ts, s) = systems().remove(1);
        let (a, plan) = (ts.plans().iter().enumerate())
            .find(|(_, p)| p.writes.iter().filter(|w| **w).count() >= 3)
            .expect("an action that writes three cells");
        let written: Vec<VarId> = (ts.var_ids())
            .filter(|v| plan.writes[ts.offset(*v)])
            .collect();
        let (x, y) = (written[0], written[1]);
        let other = (0..ts.width)
            .find(|&c| plan.writes[c] && c != ts.offset(x) && c != ts.offset(y))
            .expect("a third written cell");
        let run = |forks: &[Fork<'_>]| {
            let mut got = Vec::new();
            let mut scratch = s.clone();
            let found = |next: &mut State| {
                got.push((next.0[ts.offset(x)], next.0[ts.offset(y)], next.0[other]));
                // A change `found` makes is gone by the next combination.
                next.0[other] ^= 0x55;
            };
            Successor::start(&s, &mut scratch, &ts.actions[a], plan, EVERY, found).fork(&ts, forks);
            got
        };
        let b = s.0[other];
        let got = run(&[
            raw(x, &[Value(1), Value(2)]),
            raw(y, &[Value(3), Value(4), Value(5)]),
        ]);
        assert_eq!(
            got,
            [(1, 3), (1, 4), (1, 5), (2, 3), (2, 4), (2, 5)].map(|(p, q)| (p, q, b))
        );
        assert!(run(&[raw(x, &[Value(1)]), raw(y, &[])]).is_empty());
    }
}
