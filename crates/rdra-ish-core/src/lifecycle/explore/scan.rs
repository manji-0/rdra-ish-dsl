//! Scans a set of states for the guard checks that hold in none of them.

use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::types::{ActId, Action, Guard, ParamRole, Value, VarId};
use crate::lifecycle::TransitionSystem;

use super::plan::Masks;
use super::Scan;

pub(crate) enum FailedAction<'a> {
    Unbound(Vec<usize>),
    Guards(Vec<(&'a Guard, Vec<u8>)>),
    NoSuccessor,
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
                for next in self.successors(act, &binding, s) {
                    let mut env = Env {
                        next: Some(&next),
                        ..Env::new(&binding)
                    };
                    for guard in action.guards.iter().filter(|g| g.reads_successor()) {
                        if !self.eval(&guard.pred, s, &mut env) {
                            guards.push((guard, binding.clone()));
                        }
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

    /// Which of `act`'s checks in `moves` hold in no state of `states`. With `pin = (p, k)`,
    /// only the bindings that put param `p` on slot `k` count.
    pub(crate) fn scan_guards(
        &self,
        act: ActId,
        states: impl IntoIterator<Item = impl std::borrow::Borrow<StateSlice>>,
        pin: Option<(usize, u8)>,
    ) -> Scan {
        self.scan_guards_pinned(act, states.into_iter().map(|s| (s, pin)))
    }

    /// `scan_guards` with a pin per state: a run up to instance symmetry follows one
    /// instance through stored states that keep it on other slots (#212 phase 4).
    pub(crate) fn scan_guards_pinned(
        &self,
        act: ActId,
        states: impl IntoIterator<Item = (impl std::borrow::Borrow<StateSlice>, Option<(usize, u8)>)>,
    ) -> Scan {
        let action = &self.actions[act.index()];
        let mut bound = vec![false; action.params.len()];
        let mut held = vec![false; action.guards.len()];
        let mut any_binding = false;
        let mut crowded = vec![false; action.params.len()];
        let creates = action.params.iter().any(|p| p.role == ParamRole::New);
        for (s, pin) in states {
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
                        self.successors(act, &params, s).iter().any(|next| {
                            let mut env = Env {
                                next: Some(next),
                                ..Env::new(&params)
                            };
                            self.eval(&guard.pred, s, &mut env)
                        })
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

    /// One extra absent row per entity created by this action. Only the raw step runs
    /// on this layout, never a class move or a search at the larger bound.
    pub(crate) fn with_free_slots(&self, act: ActId) -> Option<Self> {
        let mut new = self.actions[act.index()]
            .params
            .iter()
            .filter(|p| p.role == ParamRole::New)
            .peekable();
        new.peek()?;
        let mut room = self.clone();
        room.reduction = None;
        for p in new {
            let decl = &mut room.entities[p.entity.index()];
            if let Some(slots) = self.entity(p.entity).slots.checked_add(1) {
                decl.slots = slots;
                room.bounds.per_entity.insert(decl.id.clone(), slots);
            }
        }
        room.layout();
        Some(room)
    }

    pub(crate) fn with_absent_rows(&self, room: &Self, s: &StateSlice) -> State {
        let mut out = room.base_state();
        for v in self.var_ids() {
            let len = self.slots_of(&self.var(v).kind);
            out.0[room.offset(v)..][..len].copy_from_slice(&s.0[self.offset(v)..][..len]);
        }
        out
    }

    /// The missing slots of a single enabled step that takes this exit on the pinned row.
    /// In particular the pre- and post-guards must hold together on that same step.
    pub(crate) fn slot_exit(
        &self,
        room: &Self,
        act: ActId,
        s: &StateSlice,
        (param, k): (usize, u8),
        (var, to): (VarId, Option<Value>),
    ) -> Option<Vec<usize>> {
        let action = &self.actions[act.index()];
        let missing = self.missing_slots(action, s);
        if missing.is_empty() {
            return None;
        }
        let state = self.with_absent_rows(room, s);
        let mut takes = false;
        room.each_step(
            act,
            &mut Masks::new(room.planned()),
            &state,
            &mut state.clone(),
            None,
            |_, binding, next| {
                let slot = usize::from(k);
                let present = next.is_present(room, action.params[param].entity, slot);
                takes |= binding[param] == k
                    && match to {
                        Some(v) => present && next.get(room, var, slot) == v,
                        None => !present,
                    };
            },
        );
        takes.then_some(missing)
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
