//! The successor `each_successor` builds, behind the one handle it can write it through
//! (claims A1, B6 of docs/theory/claims.md). `each_successor` gets a `Successor`, never the
//! `State` under it: the state is a private field of this module, so every byte the effects
//! write goes through `Successor::set` (or `Successor::fork`'s choices), and each is held to
//! the cells of the action's `action_writes` (`Plan::writes`) as it is written. A write to a
//! cell outside them, a var `action_writes` misses or a slot past its var's last, stops the
//! run as a tool error naming the action and the var (a debug or `shadow` build panics with
//! `shadow:`).

use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::types::{Action, Value, VarId};
use crate::lifecycle::TransitionSystem;

use super::plan::Plan;

/// A successor of `s` under one action, started as a copy of `s`, and where it goes once its
/// effects are applied (`found`).
pub(super) struct Successor<'a, F: FnMut(&mut State)> {
    next: &'a mut State,
    action: &'a Action,
    writes: &'a [bool],
    found: F,
}

impl<'a, F: FnMut(&mut State)> Successor<'a, F> {
    /// The successor of `s` under `action`, whose plan is `plan`, built in `scratch`.
    pub fn start(
        s: &StateSlice,
        scratch: &'a mut State,
        action: &'a Action,
        plan: &'a Plan,
        found: F,
    ) -> Self {
        scratch.0.copy_from_slice(&s.0);
        Successor {
            next: scratch,
            action,
            writes: &plan.writes,
            found,
        }
    }

    /// Writes `value` to slot `slot` of `var`, once that cell is checked to be one the action
    /// writes.
    #[inline]
    pub fn set(&mut self, ts: &TransitionSystem, var: VarId, slot: usize, value: Value) {
        let cell = self.cell(ts, var, slot);
        self.next.0[cell] = value.0;
    }

    /// Hands the successor to `found`.
    pub fn finish(mut self) {
        (self.found)(self.next)
    }

    /// Hands `found` one successor per combination of the `choices`' values, each written as
    /// `set` writes: per choice, a var, a slot of it and the values it may take.
    pub fn fork(mut self, ts: &TransitionSystem, choices: Vec<(VarId, usize, Vec<Value>)>) {
        let mut out = vec![self.next.clone()];
        for (var, slot, values) in choices {
            let cell = self.cell(ts, var, slot);
            out = out
                .into_iter()
                .flat_map(|st| {
                    values.iter().map(move |v| {
                        let mut st = st.clone();
                        st.0[cell] = v.0;
                        st
                    })
                })
                .collect();
        }
        out.iter_mut().for_each(&mut self.found);
    }

    /// The state byte slot `slot` of `var` is held in, checked to be one `action_writes`
    /// names.
    #[inline]
    fn cell(&self, ts: &TransitionSystem, var: VarId, slot: usize) -> usize {
        let cell = ts.offset(var) + slot;
        if !self.writes.get(cell).copied().unwrap_or(false) {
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

    /// The successors a step of action `a` from `s` hands on after `write`, or the message
    /// it stops with.
    fn step(
        ts: &TransitionSystem,
        a: usize,
        s: &State,
        write: impl FnOnce(Successor<'_, &mut dyn FnMut(&mut State)>),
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
                next.fork(&ts, vec![(v, 0, vec![Value(1), Value(2)])])
            })
        };
        assert_eq!(fork(var(true)).map(|got| got.len()), Ok(2));
        let e = fork(var(false)).expect_err("a choice on a cell the action does not write");
        assert!(e.contains("which action_writes leaves out"), "{e}");
    }
}
