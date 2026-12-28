//! Scans a set of states for the guard checks that hold in none of them.

use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::types::{
    ActId, Action, Arm, Choice, Domain, Effect, Guard, GuardWhy, ParamRole, Value, VarId,
};
use crate::lifecycle::TransitionSystem;

use super::plan::{read_after_step, Masks};
use super::Scan;

#[cfg(feature = "shadow")]
mod reference;

pub(crate) enum FailedAction<'a> {
    Unbound(Vec<usize>),
    Guards(Vec<(&'a Guard, Vec<u8>)>),
    NoSuccessor,
}

/// An action at bounds one step wider than the run's: what tells a way out that only the
/// bounds close from one the model closes.
pub(crate) struct WideExit {
    act: ActId,
    /// With one more absent row per entity the action creates; `None` when it creates none.
    slots: Option<TransitionSystem>,
    /// `slots`, or the run's own system, with a wider Int range; `None` when the action reads
    /// no number.
    ints: Option<TransitionSystem>,
    /// The actions that create a row the action reads, each with a system that has one more
    /// absent row for it and for the action, and the wider Int range of `ints`.
    before: Vec<(ActId, TransitionSystem)>,
}

impl WideExit {
    /// The bound that alone keeps the pinned row from taking this exit in state `s` of `ts`.
    pub(crate) fn blocked_by(
        &self,
        ts: &TransitionSystem,
        s: &StateSlice,
        pin: (usize, u8),
        to: (VarId, Option<Value>),
    ) -> Option<Scan> {
        if let Some(room) = &self.slots {
            let missing = ts.missing_slots(&ts.actions[self.act.index()], s);
            if !missing.is_empty()
                && room.takes_exit(self.act, &ts.with_absent_rows(room, s), pin, to)
            {
                return Some(Scan::Crowded(missing));
            }
        }
        if let Some(room) = &self.ints {
            let mut state = ts.with_absent_rows(room, s);
            if room.takes_exit(self.act, &state, pin, to) {
                return Some(Scan::OutOfRange);
            }
            // The clock stops at the top of the range, so a way out that waits for a later
            // time is tried one tick on.
            if let Some(now) = room.now {
                state.0[room.offset(now)] += 1;
                if room.takes_exit(self.act, &state, pin, to) {
                    return Some(Scan::OutOfRange);
                }
            }
        }
        // One more row that some action would create, if it had a slot for it.
        self.before.iter().find_map(|(act, room)| {
            let missing = ts.missing_slots(&ts.actions[act.index()], s);
            if missing.is_empty() {
                return None;
            }
            let state = ts.with_absent_rows(room, s);
            let mut takes = false;
            room.each_step(
                *act,
                &mut Masks::new(room.planned()),
                &state,
                &mut state.clone(),
                None,
                |_, _, next| takes = takes || room.takes_exit(self.act, next, pin, to),
            );
            takes.then_some(Scan::CrowdedBefore(*act, missing))
        })
    }

    /// The system a guard scan of the way out runs on, for an action that creates rows.
    pub(crate) fn slots(&self) -> Option<&TransitionSystem> {
        self.slots.as_ref()
    }

    /// Whether some bound can close the way out at all.
    pub(crate) fn is_bounded(&self) -> bool {
        self.slots.is_some() || self.ints.is_some() || !self.before.is_empty()
    }

    /// The actions whose steps `blocked_by` runs, the way out first.
    pub(crate) fn acts(&self) -> impl Iterator<Item = ActId> + '_ {
        std::iter::once(self.act).chain(self.before.iter().map(|(act, _)| *act))
    }
}

impl TransitionSystem {
    pub(crate) fn failed_checks<'a>(&'a self, act: ActId, s: &StateSlice) -> FailedAction<'a> {
        let action = &self.actions[act.index()];
        let unbound: Vec<usize> = action
            .params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| self.candidate_slots(p, s).next().is_none().then_some(i))
            .collect();
        if !unbound.is_empty() {
            return FailedAction::Unbound(unbound);
        }

        let mut guards = Vec::new();
        for binding in self.bindings(action, s) {
            let mut passes = true;
            let mut env = Env::new(&binding);
            for guard in action.guards.iter().filter(|g| !g.reads_successor()) {
                if !self.eval(&guard.pred, s, &mut env) {
                    guards.push((guard, binding.clone()));
                    passes = false;
                }
            }
            if passes {
                for guard in action.guards.iter().filter(|g| g.reads_successor()) {
                    if self.some_successor(act, &binding, s, guard, false) {
                        guards.push((guard, binding.clone()));
                    }
                }
            }
        }
        if guards.is_empty() {
            FailedAction::NoSuccessor
        } else {
            FailedAction::Guards(guards)
        }
    }

    /// Whether `guard`, read on its own, gives `holds` in some successor of `s` under `act` bound
    /// to `params`. A choice of a var the guard does not read keeps its first value: the others
    /// give the guard's answer again, and their product with the rest can be too many to list.
    fn some_successor(
        &self,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
        guard: &Guard,
        holds: bool,
    ) -> bool {
        let read = read_after_step(&guard.pred);
        let mut action = self.actions[act.index()].clone();
        for eff in &mut action.effects {
            match eff {
                Effect::Choose { var, values, .. } if !read.contains(var) => values.truncate(1),
                Effect::Transition { var, arms, .. } if !read.contains(var) => {
                    let mut from = Vec::new();
                    arms.retain(|arm| {
                        let first = !from.contains(&arm.from);
                        from.push(arm.from);
                        first
                    });
                }
                _ => {}
            }
        }
        let some = (self.successors_by(&action, act, params, s).iter()).any(|next| {
            let mut env = Env {
                next: Some(next),
                ..Env::new(params)
            };
            self.eval(&guard.pred, s, &mut env) == holds
        });
        #[cfg(feature = "shadow")]
        reference::check_some(self, act, params, s, guard, holds, some);
        some
    }

    /// Which of `act`'s checks in `moves` hold in no state of `states`. With `pin = (p, k)`,
    /// only the bindings that put param `p` on slot `k` count.
    pub(crate) fn scan_guards(
        &self,
        act: ActId,
        states: impl IntoIterator<Item = impl std::borrow::Borrow<StateSlice>>,
        pin: Option<(usize, u8)>,
    ) -> Scan {
        let action = &self.actions[act.index()];
        let mut bound = vec![false; action.params.len()];
        let mut held = vec![false; action.guards.len()];
        let mut any_binding = false;
        let mut crowded = vec![false; action.params.len()];
        let creates = action.params.iter().any(|p| p.role == ParamRole::New);
        for s in states {
            let s: &StateSlice = s.borrow();
            for (p, param) in action.params.iter().enumerate() {
                let exists = self.entity(param.entity).exists;
                // Any slot binds an `Earlier` param; its run guard says whether a run reached it.
                let Some(want) = param.role.binds_exists() else {
                    bound[p] = true;
                    continue;
                };
                let mut slots = match pin {
                    Some((q, k)) if q == p => usize::from(k)..usize::from(k) + 1,
                    _ => 0..self.slots(param.entity),
                };
                bound[p] |= slots.any(|slot| s.get(self, exists, slot) == want);
            }
            let pinned = |params: &Vec<u8>| pin.is_none_or(|(p, k)| params[p] == k);
            for params in self.bindings(action, s).into_iter().filter(pinned) {
                any_binding = true;
                for (g, guard) in action.guards.iter().enumerate() {
                    if held[g] {
                        continue;
                    }
                    held[g] = if guard.reads_successor() {
                        self.some_successor(act, &params, s, guard, true)
                    } else {
                        self.eval(&guard.pred, s, &mut Env::new(&params))
                    };
                }
            }
            if creates && pin.is_none() {
                for p in self.crowded_in(action, s) {
                    crowded[p] = true;
                }
            }
            // A creation keeps scanning: a later state may show the bound as what blocks it.
            if !creates && any_binding && held.iter().all(|b| *b) {
                return Scan::EachHeld;
            }
        }
        let unbound: Vec<usize> = (0..bound.len()).filter(|p| !bound[*p]).collect();
        if !unbound.is_empty() {
            return Scan::Unbound(unbound);
        }
        if !any_binding {
            return Scan::Apart;
        }
        let crowded: Vec<usize> = (0..crowded.len()).filter(|p| crowded[*p]).collect();
        if !crowded.is_empty() {
            // The crowded states read no post-guard, so one that never held under a real
            // binding still blocks; the pre-guards held there and are not the blocker.
            let post_never: Vec<usize> = (0..held.len())
                .filter(|g| !held[*g] && action.guards[*g].reads_successor())
                .collect();
            return if post_never.is_empty() {
                Scan::Crowded(crowded)
            } else {
                Scan::NeverHeld(post_never)
            };
        }
        let never: Vec<usize> = (0..held.len()).filter(|g| !held[*g]).collect();
        if never.is_empty() {
            Scan::EachHeld
        } else {
            Scan::NeverHeld(never)
        }
    }

    /// The wider bounds a deadlock's way out by `act` is tried at (`WideExit`). Only the raw
    /// step runs on these layouts, never a class move or a search at the larger bound.
    pub(crate) fn wide_exit(&self, act: ActId) -> WideExit {
        let slots = self.with_free_slots(&[act]);
        let ints = slots.as_ref().unwrap_or(self).with_more_ints(act);
        let reads = self.step_reads(&self.actions[act.index()]);
        let before = (0..self.actions.len())
            .map(ActId::at)
            .filter(|b| {
                *b != act
                    && (self.actions[b.index()].params.iter()).any(|p| {
                        p.role == ParamRole::New && reads.contains(&self.entity(p.entity).exists)
                    })
            })
            .filter_map(|b| {
                let room = self.with_free_slots(&[act, b])?;
                Some((b, room.with_more_ints(act).unwrap_or(room)))
            })
            .collect();
        WideExit {
            act,
            slots,
            ints,
            before,
        }
    }

    /// One extra absent row per row these actions create.
    fn with_free_slots(&self, acts: &[ActId]) -> Option<Self> {
        let mut new = (acts.iter())
            .flat_map(|act| &self.actions[act.index()].params)
            .filter(|p| p.role == ParamRole::New)
            .peekable();
        new.peek()?;
        let mut room = self.clone();
        room.reduction = None;
        for p in new {
            let decl = &mut room.entities[p.entity.index()];
            if let Some(slots) = decl.slots.checked_add(1) {
                decl.slots = slots;
                room.bounds.per_entity.insert(decl.id.clone(), slots);
            }
        }
        room.layout();
        Some(room)
    }

    /// The system with an Int range wide enough for one more run of `act` from any state of
    /// this one: by the most its `sets(.., E.col == E.col + k)` add, by the whole range where it
    /// adds a column, and by one where it only compares numbers. `None` when its step reads no number, or a wider range passes a byte.
    fn with_more_ints(&self, act: ActId) -> Option<Self> {
        let numeric = |v: &VarId| self.var(*v).domain.is_numeric();
        if !self
            .step_reads(&self.actions[act.index()])
            .iter()
            .any(numeric)
        {
            return None;
        }
        let more = (self.actions[act.index()].effects.iter())
            .filter_map(|eff| match eff {
                Effect::Transition { offset, .. } => *offset,
                _ => None,
            })
            .chain(
                (self.actions[act.index()].guards.iter())
                    .filter(|g| g.why == GuardWhy::Sum { minus: false })
                    .map(|_| i64::from(self.bounds.int_max)),
            )
            .fold(1, i64::max);
        let top = u8::try_from(i64::from(self.bounds.int_max) + more).ok()?;
        if !Domain::admits(Domain::int_values(top, true)) {
            return None;
        }
        let mut room = self.clone();
        room.reduction = None;
        room.bounds.int_max = top;
        let action = &mut room.actions[act.index()];
        // The range now holds every sum of the step.
        action.guards.retain(|g| g.why != GuardWhy::Room);
        for g in &mut action.guards {
            if let Some(sum) = g.sum() {
                g.pred = sum.pred(&room.bounds);
            }
        }
        for eff in &mut action.effects {
            match eff {
                Effect::Transition {
                    var,
                    arms,
                    offset: Some(k),
                    ..
                } if *k > 0 => {
                    let Some(site) = arms.first().map(|a| a.site.clone()) else {
                        continue;
                    };
                    let domain = &room.vars[var.index()].domain;
                    *arms = (0..=i64::from(self.bounds.int_max))
                        .filter_map(|n| {
                            Some(Arm {
                                from: domain.of_number(n, &room.bounds)?,
                                to: domain.of_number(n + *k, &room.bounds)?,
                                site: site.clone(),
                                conds: Vec::new(),
                            })
                        })
                        .collect();
                }
                Effect::Choose {
                    var,
                    values,
                    numbers: Some(numbers),
                    ..
                } => {
                    let domain = &room.vars[var.index()].domain;
                    values.extend(
                        (i64::from(self.bounds.int_max) + 1..=i64::from(top))
                            .filter_map(|n| domain.of_number(n, &room.bounds))
                            .map(|value| Choice {
                                value,
                                site: Some(numbers.site.clone()),
                                conds: numbers.conds.clone(),
                            }),
                    );
                }
                _ => {}
            }
        }
        room.layout();
        Some(room)
    }

    /// `s` on the layout of `room`, whose extra rows are absent.
    pub(crate) fn with_absent_rows(&self, room: &Self, s: &StateSlice) -> State {
        let mut out = room.base_state();
        for v in self.var_ids() {
            let len = self.slots_of(&self.var(v).kind);
            out.0[room.offset(v)..][..len].copy_from_slice(&s.0[self.offset(v)..][..len]);
        }
        out
    }

    /// Whether a single enabled step of `act` on `room` takes this exit on the pinned row.
    /// In particular the pre- and post-guards must hold together on that same step.
    fn takes_exit(
        &self,
        act: ActId,
        state: &StateSlice,
        (param, k): (usize, u8),
        (var, to): (VarId, Option<Value>),
    ) -> bool {
        let action = &self.actions[act.index()];
        let mut takes = false;
        self.each_step(
            act,
            &mut Masks::new(self.planned()),
            state,
            &mut state.to_owned(),
            None,
            |_, binding, next| {
                let slot = usize::from(k);
                let present = next.is_present(self, action.params[param].entity, slot);
                takes |= binding[param] == k
                    && match to {
                        Some(v) => present && next.get(self, var, slot) == v,
                        None => !present,
                    };
            },
        );
        takes
    }

    fn missing_slots(&self, action: &Action, s: &StateSlice) -> Vec<usize> {
        action
            .params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                (p.role == ParamRole::New && self.candidate_slots(p, s).next().is_none())
                    .then_some(i)
            })
            .collect()
    }

    /// For `NeverRuns`: the `New` params without a free slot when every other param
    /// binds and every pre-guard holds under some binding giving them any slot.
    /// This does not test post-guards and cannot justify a deadlock warning.
    fn crowded_in(&self, action: &Action, s: &StateSlice) -> Vec<usize> {
        let missing = self.missing_slots(action, s);
        if missing.is_empty() {
            return missing;
        }
        let holds = self
            .bindings_for(action, s, true)
            .into_iter()
            .any(|params| self.pre_guards_hold(action, s, &params));
        if holds {
            missing
        } else {
            Vec::new()
        }
    }
}
