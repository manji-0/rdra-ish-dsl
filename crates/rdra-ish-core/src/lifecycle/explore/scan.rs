//! Scans a set of states for the guard checks that hold in none of them.

use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::symbolic::every_binding;
use crate::lifecycle::types::{
    ActId, Action, Arm, Choice, CmpOp, Domain, EachTo, Effect, EntId, Guard, GuardWhy, Ints,
    ParamRole, Pred, Rhs, Term, Value, VarId,
};
use crate::lifecycle::TransitionSystem;

use crate::lifecycle::distinct::{Answers, Distinct};
use std::ops::Range;
use std::rc::Rc;

use super::plan::{read_after_step, Masks};
use super::Scan;

#[cfg(feature = "shadow")]
mod reference;

pub(crate) enum FailedAction<'a> {
    Unbound(Vec<usize>),
    Guards(Vec<(&'a Guard, Vec<u8>)>),
    NoSuccessor,
}

/// The row a way out moves: the one a param binds, or, with no param, one the step's
/// `Effect::Each` matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pin {
    pub(crate) param: Option<usize>,
    pub(crate) slot: u8,
}

impl TransitionSystem {
    fn pin_entity(&self, act: ActId, pin: Pin) -> EntId {
        let action = &self.actions[act.index()];
        match (pin.param, action.each()) {
            (Some(p), _) => action.params[p].entity,
            (None, Some(each)) => each.child,
            (None, None) => unreachable!("a row no param binds is one of `.each()`"),
        }
    }

    /// Whether `act` bound to `params` in `s` moves the pinned row.
    fn binds_pin(&self, act: ActId, pin: Pin, params: &[u8], s: &StateSlice) -> bool {
        let Some(p) = pin.param else {
            return (self.actions[act.index()].each())
                .is_some_and(|e| self.each_matches(e, params, s, pin.slot));
        };
        params[p] == pin.slot
    }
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
    /// The actions that create a row and in that step write what the action reads (the row
    /// itself, or a number its parent counts down), each with a system that has one more absent
    /// row for it and for the action, and the wider Int range of `ints`.
    before: Vec<(ActId, TransitionSystem)>,
}

/// One bound that `WideExit` widens: the rows the action creates, the Int range, or the rows
/// of the action `before[i]`.
#[derive(Clone, Copy)]
enum Wider {
    Slots,
    Ints,
    Before(usize),
}

/// `WideExit::blocked_at` for one bound and one pinned row, asked once per distinct value of
/// the cells it reads.
pub(crate) struct BoundTest<'a> {
    ts: &'a TransitionSystem,
    wide: Rc<WideExit>,
    w: Wider,
    pin: Pin,
    to: (VarId, Option<Value>),
    known: Answers<bool>,
}

impl BoundTest<'_> {
    /// The entities one of which must have no free slot for the bound to block, by the cells of
    /// their existence; `None` where the bound is not one of slots.
    pub(crate) fn full(&self) -> Option<Vec<Range<usize>>> {
        let act = self.wide.creator(self.w)?;
        let mut new: Vec<EntId> = (self.ts.actions[act.index()].params.iter())
            .filter(|p| p.role == ParamRole::New)
            .map(|p| p.entity)
            .collect();
        new.sort_unstable();
        new.dedup();
        let cells = |e: EntId| {
            let at = self.ts.offset(self.ts.entity(e).exists);
            at..at + self.ts.slots(e)
        };
        Some(new.into_iter().map(cells).collect())
    }

    /// The test a binding at a time (`BoundSteps`), its states already among those `full`
    /// leaves; `None` past `most` bindings of an action.
    pub(crate) fn steps(&self, most: usize) -> Option<BoundSteps<'_>> {
        let (first, room) = match self.w {
            Wider::Slots => (None, self.wide.slots.as_ref()?),
            Wider::Ints => (None, self.wide.ints.as_ref()?),
            Wider::Before(i) => (Some(self.wide.before[i].0), &self.wide.before[i].1),
        };
        let bindings = |act: ActId| {
            let params = &room.actions[act.index()].params;
            let sizes: Vec<usize> = params.iter().map(|p| room.slots(p.entity)).collect();
            (sizes.iter().product::<usize>() <= most).then(|| every_binding(&sizes))
        };
        let mut last = bindings(self.wide.act)?;
        // A row of `.each()` is bound by the state, which `leaves` reads.
        last.retain(|b| (self.pin.param).is_none_or(|p| b[p] == self.pin.slot));
        // The cells of `room` that are cells of `ts`, by both offsets.
        let mut back = vec![None; room.width];
        for v in self.ts.var_ids() {
            for slot in 0..self.ts.slots_of(&self.ts.var(v).kind) {
                back[room.offset(v) + slot] = Some(self.ts.offset(v) + slot);
            }
        }
        Some(BoundSteps {
            test: self,
            room,
            first: match first {
                Some(act) => Some((act, bindings(act)?)),
                None => None,
            },
            last,
            back,
        })
    }

    /// The cells the test reads, ascending.
    pub(crate) fn cells(&self) -> &[usize] {
        &self.known.cells
    }

    /// Whether the bound alone keeps the pinned row from its exit in `s`.
    pub(crate) fn blocks(&self, s: &StateSlice) -> bool {
        (self.wide.blocked_at(self.w, self.ts, s, self.pin, self.to)).is_some()
    }

    /// `blocks`, read off an earlier state that agrees with `s` on `cells` where there is one.
    pub(crate) fn blocks_kept(&mut self, s: &StateSlice) -> bool {
        if let Some(known) = self.known.get(s) {
            #[cfg(feature = "shadow")]
            {
                assert!(
                    known == self.blocks(s),
                    "shadow: BoundTest::blocks_kept({}): {known} on an earlier state, not on {:?}",
                    self.ts.actions[self.wide.act.index()].name,
                    &s.0
                );
                crate::shadow::compared(crate::shadow::Twin::BoundTest);
            }
            return known;
        }
        let blocks = self.blocks(s);
        self.known.keep(blocks);
        blocks
    }
}

/// A `BoundTest` as the steps of its wider system, each at one binding, which reads far fewer
/// cells than the step at any (`TransitionSystem::step_cells`).
pub(crate) struct BoundSteps<'a> {
    test: &'a BoundTest<'a>,
    pub(crate) room: &'a TransitionSystem,
    /// The action that creates the missing row, with its bindings.
    pub(crate) first: Option<(ActId, Vec<Vec<u8>>)>,
    /// The bindings of the way out that hold the pinned row.
    pub(crate) last: Vec<Vec<u8>>,
    back: Vec<Option<usize>>,
}

impl BoundSteps<'_> {
    /// The cells `cells` of the wider system that the run's has, by the run's offset and the
    /// wider's.
    fn both(&self, mut cells: Vec<usize>) -> Vec<(usize, usize)> {
        cells.sort_unstable();
        cells.dedup();
        (cells.into_iter())
            .filter_map(|c| Some((self.back[c]?, c)))
            .collect()
    }

    /// The cells the first step reads at `first`.
    pub(crate) fn first_cells(&self, first: (ActId, &[u8])) -> Vec<(usize, usize)> {
        let action = &self.room.actions[first.0.index()];
        self.both(self.room.step_cells(action, first.1))
    }

    /// The cells the way out reads at `last`, after the step `first` where there is one.
    pub(crate) fn cells(&self, first: Option<(ActId, &[u8])>, last: &[u8]) -> Vec<(usize, usize)> {
        let (room, test) = (self.room, self.test);
        let action = &room.actions[test.wide.act.index()];
        let mut cells = room.step_cells(action, last);
        if let Some((act, b)) = first {
            cells.extend(room.step_cells(&room.actions[act.index()], b));
        }
        let slot = usize::from(test.pin.slot);
        let entity = room.pin_entity(test.wide.act, test.pin);
        cells.push(room.offset(room.entity(entity).exists) + slot);
        cells.push(room.offset(test.to.0) + slot);
        self.both(cells)
    }

    /// Whether the first step runs at `first` in `s`, a state of the wider system.
    pub(crate) fn runs(&self, (act, b): (ActId, &[u8]), s: &State) -> bool {
        let mut runs = false;
        self.room
            .each_bound_move(act, b, s, &mut s.clone(), |_, _| runs = true);
        runs
    }

    /// Whether the way out runs at `last` in `s`, a state of the wider system, after the step
    /// `first` where there is one.
    pub(crate) fn takes(&self, first: Option<(ActId, &[u8])>, last: &[u8], s: &State) -> bool {
        let Some((act, b)) = first else {
            if self.leaves(last, s) {
                return true;
            }
            // As `WideExit::blocked_at`: a later tick.
            return match (self.test.w, self.room.now) {
                (Wider::Ints, Some(now)) => {
                    let mut s = s.clone();
                    s.0[self.room.offset(now)] += 1;
                    self.leaves(last, &s)
                }
                _ => false,
            };
        };
        let mut takes = false;
        self.room
            .each_bound_move(act, b, s, &mut s.clone(), |_, next| {
                takes = takes || self.leaves(last, next);
            });
        takes
    }

    fn leaves(&self, last: &[u8], s: &StateSlice) -> bool {
        let (room, test) = (self.room, self.test);
        if !room.binds_pin(test.wide.act, test.pin, last, s) {
            return false;
        }
        let entity = room.pin_entity(test.wide.act, test.pin);
        let slot = usize::from(test.pin.slot);
        let mut leaves = false;
        room.each_bound_move(test.wide.act, last, s, &mut s.to_owned(), |_, next| {
            let present = next.is_present(room, entity, slot);
            leaves |= match test.to.1 {
                Some(v) => present && next.get(room, test.to.0, slot) == v,
                None => !present,
            };
        });
        leaves
    }
}

impl WideExit {
    /// The bound that alone keeps the pinned row from taking this exit in state `s` of `ts`.
    #[cfg(any(test, feature = "shadow"))]
    pub(crate) fn blocked_by(
        &self,
        ts: &TransitionSystem,
        s: &StateSlice,
        pin: Pin,
        to: (VarId, Option<Value>),
    ) -> Option<Scan> {
        self.wider()
            .find_map(|w| self.blocked_at(w, ts, s, pin, to))
    }

    /// The bound that keeps the pinned row from taking this exit in some of `held`, the states
    /// it stays in: the first of `wider` that blocks in any of them, where the fewest rows lack
    /// a slot. Two states can lack different bounds, and the two engines list the states in
    /// different orders, so the answer does not read the order.
    ///
    /// The systems of `ints` and `before` have free slots for the way out too. A state where it
    /// lacks one lacks two bounds, and either alone leaves it stuck, so it counts only where no
    /// state lacks one bound alone.
    pub(crate) fn blocked_over(
        &self,
        ts: &TransitionSystem,
        held: &[impl std::borrow::Borrow<StateSlice>],
        pin: Pin,
        to: (VarId, Option<Value>),
    ) -> Option<Scan> {
        let own = &ts.actions[self.act.index()];
        let mut of_two = None;
        for w in self.wider() {
            // No state can lack less than the first row alone.
            let least = self.creator(w).map(|act| {
                let params = &ts.actions[act.index()].params;
                Vec::from_iter(params.iter().position(|p| p.role == ParamRole::New))
            });
            let mut read = Distinct::on(self.cells_of(w, ts, pin, to.0));
            // The least rows without a slot, in the states that lack `w` alone and in the others.
            let mut best: [Option<(Vec<usize>, Scan)>; 2] = [None, None];
            for s in held {
                let s = s.borrow();
                if !read.is_new(s) {
                    continue;
                }
                let Some(scan) = self.blocked_at(w, ts, s, pin, to) else {
                    continue;
                };
                let missing = match &scan {
                    Scan::Crowded(missing) | Scan::CrowdedBefore(_, missing) => missing.clone(),
                    _ => Vec::new(),
                };
                let two = !matches!(w, Wider::Slots) && !ts.missing_slots(own, s).is_empty();
                if !two && least.as_ref().is_none_or(|least| *least == missing) {
                    return Some(scan);
                }
                let best = &mut best[usize::from(two)];
                let fewer =
                    |(than, _): &(Vec<usize>, Scan)| (missing.len(), &missing) < (than.len(), than);
                if best.as_ref().is_none_or(fewer) {
                    *best = Some((missing, scan));
                }
            }
            let [alone, two] = best;
            if let Some((_, scan)) = alone {
                return Some(scan);
            }
            of_two = of_two.or(two);
        }
        of_two.map(|(_, scan)| scan)
    }

    /// The action whose rows `w` makes room for; `None` where `w` is the Int range.
    fn creator(&self, w: Wider) -> Option<ActId> {
        match w {
            Wider::Slots => Some(self.act),
            Wider::Before(i) => Some(self.before[i].0),
            Wider::Ints => None,
        }
    }

    /// The cells `blocked_at` reads for `w`, ascending: what the steps read (`step_reads`), and
    /// the pinned row, which `takes_exit` reads after them.
    fn cells_of(&self, w: Wider, ts: &TransitionSystem, pin: Pin, var: VarId) -> Vec<usize> {
        let row = ts.pin_entity(self.act, pin);
        let slot = usize::from(pin.slot);
        let mut cells = ts.cells_read(self.acts_of(w));
        cells.push(ts.offset(ts.entity(row).exists) + slot);
        cells.push(ts.offset(var) + slot);
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// The bounds this exit is tried at, in the order they are named.
    fn wider(&self) -> impl Iterator<Item = Wider> + '_ {
        (self.slots.iter().map(|_| Wider::Slots))
            .chain(self.ints.iter().map(|_| Wider::Ints))
            .chain((0..self.before.len()).map(Wider::Before))
    }

    /// The actions whose steps `blocked_at` runs for `w`.
    fn acts_of(&self, w: Wider) -> impl Iterator<Item = ActId> {
        let before = match w {
            Wider::Before(i) => Some(self.before[i].0),
            Wider::Slots | Wider::Ints => None,
        };
        std::iter::once(self.act).chain(before)
    }

    /// Whether the bound `w` alone keeps the pinned row from taking this exit.
    fn blocked_at(
        &self,
        w: Wider,
        ts: &TransitionSystem,
        s: &StateSlice,
        pin: Pin,
        to: (VarId, Option<Value>),
    ) -> Option<Scan> {
        match w {
            Wider::Slots => {
                let room = self.slots.as_ref()?;
                let missing = ts.missing_slots(&ts.actions[self.act.index()], s);
                (!missing.is_empty()
                    && room.takes_exit(self.act, &ts.with_absent_rows(room, s), pin, to))
                .then_some(Scan::Crowded(missing))
            }
            Wider::Ints => {
                let room = self.ints.as_ref()?;
                let mut state = ts.with_absent_rows(room, s);
                if room.takes_exit(self.act, &state, pin, to) {
                    return Some(Scan::OutOfRange);
                }
                // The clock stops at the top of the range, so a way out that waits for a later
                // time is tried one tick on.
                let now = room.now?;
                state.0[room.offset(now)] += 1;
                room.takes_exit(self.act, &state, pin, to)
                    .then_some(Scan::OutOfRange)
            }
            // One more row that some action would create, if it had a slot for it.
            Wider::Before(i) => {
                let (act, room) = &self.before[i];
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
            }
        }
    }

    /// One test per bound of `wider`, each with the cells it reads: the pinned row at
    /// `pin` takes the exit to `to` once that bound is wider.
    pub(crate) fn tests<'a>(
        self,
        ts: &'a TransitionSystem,
        pin: Pin,
        to: (VarId, Option<Value>),
    ) -> Vec<BoundTest<'a>> {
        let wide = Rc::new(self);
        (wide.wider())
            .map(|w| BoundTest {
                ts,
                wide: Rc::clone(&wide),
                w,
                pin,
                to,
                known: Answers::on(wide.cells_of(w, ts, pin, to.0)),
            })
            .collect()
    }

    /// The system a guard scan of the way out runs on, for an action that creates rows.
    pub(crate) fn slots(&self) -> Option<&TransitionSystem> {
        self.slots.as_ref()
    }

    /// Whether some bound can close the way out at all.
    pub(crate) fn is_bounded(&self) -> bool {
        self.slots.is_some() || self.ints.is_some() || !self.before.is_empty()
    }

    /// The actions whose steps `blocked_at` runs over all of `wider`, the way out first.
    pub(crate) fn acts(&self) -> impl Iterator<Item = ActId> + '_ {
        std::iter::once(self.act).chain(self.before.iter().map(|(act, _)| *act))
    }
}

/// The numbers past `top` that one more run of an action whose steps add `by` may need in a column
/// of `held`: those it has, and what the steps make of them, as many as a byte holds beside
/// `0..=top`.
fn sums_past(held: &Ints, by: &[i64], top: u8) -> Vec<i64> {
    if by.is_empty() && held.is_run() {
        return Vec::new();
    }
    let wanted = |n: &i64| *n > i64::from(top) && *n < i64::from(i32::MAX);
    let mut past: Vec<i64> = held.iter().filter(wanted).collect();
    for n in by.iter().flat_map(|k| held.iter().map(move |n| n + k)) {
        let fits = Domain::admits(usize::from(top) + 3 + past.len());
        if wanted(&n) && fits && !past.contains(&n) {
            past.push(n);
        }
    }
    past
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

    /// Which of `act`'s checks in `moves` hold in no state of `states`. With `pin`,
    /// only the bindings that move that row count.
    pub(crate) fn scan_guards(
        &self,
        act: ActId,
        states: impl IntoIterator<Item = impl std::borrow::Borrow<StateSlice>>,
        pin: Option<Pin>,
    ) -> Scan {
        let action = &self.actions[act.index()];
        let mut bound = vec![false; action.params.len()];
        let mut held = vec![false; action.guards.len()];
        let mut any_binding = false;
        let mut crowded = vec![false; action.params.len()];
        let creates = action.params.iter().any(|p| p.role == ParamRole::New);
        // Every check below reads only what a step of `act` reads, and only ever adds to what
        // has held, so a state that agrees with an earlier one there shows nothing new.
        let mut read = Distinct::on(self.cells_read([act]));
        for s in states {
            let s: &StateSlice = s.borrow();
            let repeated = !read.is_new(s);
            #[cfg(not(feature = "shadow"))]
            if repeated {
                continue;
            }
            #[cfg(feature = "shadow")]
            let before =
                repeated.then(|| (bound.clone(), held.clone(), any_binding, crowded.clone()));
            for (p, param) in action.params.iter().enumerate() {
                let exists = self.entity(param.entity).exists;
                // Any slot binds an `Earlier` param; its run guard says whether a run reached it.
                let Some(want) = param.role.binds_exists() else {
                    bound[p] = true;
                    continue;
                };
                let mut slots = match pin {
                    Some(Pin {
                        param: Some(q),
                        slot: k,
                    }) if q == p => usize::from(k)..usize::from(k) + 1,
                    _ => 0..self.slots(param.entity),
                };
                bound[p] |= slots.any(|slot| s.get(self, exists, slot) == want);
            }
            let pinned =
                |params: &Vec<u8>| pin.is_none_or(|pin| self.binds_pin(act, pin, params, s));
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
            #[cfg(feature = "shadow")]
            if let Some(before) = before {
                assert!(
                    before == (bound.clone(), held.clone(), any_binding, crowded.clone()),
                    "shadow: scan_guards({}): a state passed over shows a check to hold: {:?}",
                    action.name,
                    &s.0
                );
                crate::shadow::compared(crate::shadow::Twin::GuardScan);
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

    /// The cells a step of any of `acts` reads (`Plan::reads`), ascending.
    pub(crate) fn cells_read(&self, acts: impl IntoIterator<Item = ActId>) -> Vec<usize> {
        let mut cells: Vec<usize> = (acts.into_iter())
            .flat_map(|act| self.plans()[act.index()].reads.iter())
            .flat_map(|&(at, len)| at..at + len)
            .collect();
        cells.sort_unstable();
        cells.dedup();
        cells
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
                let action = &self.actions[b.index()];
                *b != act
                    && action.params.iter().any(|p| p.role == ParamRole::New)
                    && !self.action_writes(action).is_disjoint(&reads)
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

    /// Every number column holds `0..=top` and what `sums_past` gives for its numbers: what the
    /// vars and `act` hold is the same numbers. Joined columns still have the same ones.
    fn widen(&mut self, top: u8, act: ActId) {
        let steps = self.steps_past(act);
        let old = self.vars.clone();
        for (var, old) in self.vars.iter_mut().zip(&old) {
            if let Domain::Int(held) | Domain::NullableInt(held) = &mut var.domain {
                // A read of the clock takes its value for the number.
                *held = match var.kind {
                    crate::lifecycle::VarKind::Now => Ints::up_to(top),
                    _ => Ints::with(top, sums_past(held, &steps, top)),
                };
            }
            let to = |v: &mut Value| *v = old.domain.value_in(*v, &var.domain);
            to(&mut var.base);
        }
        let vars = &self.vars;
        let to = |var: &VarId, v: &mut Value| {
            *v = old[var.index()]
                .domain
                .value_in(*v, &vars[var.index()].domain);
        };
        for eff in &mut self.actions[act.index()].effects {
            match eff {
                Effect::Assign {
                    var,
                    rhs: Rhs::Lit(v),
                    ..
                } => to(var, v),
                Effect::Choose { var, values, .. } => {
                    values.iter_mut().for_each(|c| to(var, &mut c.value));
                }
                Effect::Transition { var, arms, .. } => {
                    for arm in arms {
                        to(var, &mut arm.from);
                        to(var, &mut arm.to);
                    }
                }
                Effect::Each(e) => {
                    for set in &mut e.sets {
                        match &mut set.to {
                            EachTo::Lit(v) => to(&set.var, v),
                            EachTo::Arms(arms) => arms.iter_mut().for_each(|arm| {
                                to(&set.var, &mut arm.from);
                                to(&set.var, &mut arm.to);
                            }),
                        }
                    }
                }
                _ => {}
            }
        }
        let all = self
            .vars
            .iter()
            .filter_map(|v| v.ints())
            .flat_map(Ints::iter);
        self.ints = Ints::with(top, all);
    }

    /// What the additions and sums of `act` add to a number where the model has constants.
    fn steps_past(&self, act: ActId) -> Vec<i64> {
        if self.ints.is_run() {
            return Vec::new();
        }
        let action = &self.actions[act.index()];
        let offsets = action.effects.iter().filter_map(|eff| match eff {
            Effect::Transition { offset, .. } => *offset,
            _ => None,
        });
        let mut by: Vec<i64> = offsets.collect();
        for sum in action.guards.iter().filter_map(Guard::sum) {
            by.extend(
                sum.ints(self)
                    .iter()
                    .map(|n| if sum.minus { -n } else { n }),
            );
        }
        for (e, sum) in action
            .each()
            .iter()
            .flat_map(|e| e.sums.iter().map(move |s| (e, s)))
        {
            let rows = i64::try_from(self.slots(e.child)).unwrap_or(i64::MAX);
            let ints = self.var(sum.amount).ints();
            let most = ints.map_or(0, Ints::most).saturating_mul(rows);
            by.push(if sum.minus { -most } else { most });
        }
        by
    }

    /// The system with an Int range wide enough for one more run of `act` from any state of
    /// this one: by the most its `sets(.., E.col == E.col + k)` add, by the whole range where it
    /// adds a column, and by one where it only compares numbers. A column that takes a calculated
    /// number goes as far as the number can, or as a byte holds. `None` when its step reads no
    /// number, or a wider range passes a byte.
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
                    .filter(|g| g.why == GuardWhy::Sum { minus: false } && g.reads_bound())
                    .map(|_| i64::from(self.bounds.int_max)),
            )
            .chain(self.actions[act.index()].each().iter().flat_map(|e| {
                let rows = i64::try_from(self.slots(e.child)).unwrap_or(i64::MAX);
                let most = i64::from(self.bounds.int_max).saturating_mul(rows);
                e.sums.iter().filter(|s| !s.minus).map(move |_| most)
            }))
            .fold(1, i64::max);
        let top = u8::try_from(i64::from(self.bounds.int_max) + more).ok()?;
        let admits = |top: u8| Domain::admits(Ints::up_to(top).len() + 1);
        if !admits(top) {
            return None;
        }
        let calculated: Vec<(VarId, u8)> = (self.actions[act.index()].guards.iter())
            .flat_map(|g| match (&g.why, &g.pred) {
                // The arms of dates, each `next = date and Cond`.
                (GuardWhy::ArmCondition { .. }, Pred::Or(arms)) => (arms.iter())
                    .filter_map(|arm| match arm {
                        Pred::And(parts) => parts.first(),
                        _ => None,
                    })
                    .collect(),
                (GuardWhy::Copy | GuardWhy::Sum { .. }, pred) => vec![pred],
                _ => Vec::new(),
            })
            .filter_map(|pred| {
                let Pred::Cmp(Term::Slot { var, .. }, CmpOp::Eq, from @ Term::Arith(_)) = pred
                else {
                    return None;
                };
                let (_, most) = from.span(self)?;
                // The way out may wait one tick (`WideExit::blocked_at`).
                let most = most + i64::from(from.leaves().any(|t| *t == Term::Now));
                let most = u8::try_from(most.max(0)).unwrap_or(u8::MAX);
                Some((*var, (top..=most).rev().find(|n| admits(*n)).unwrap_or(top)))
            })
            .collect();
        let mut room = self.clone();
        room.reduction = None;
        let widest = calculated.iter().map(|c| c.1).fold(top, u8::max);
        room.bounds.int_max = widest;
        room.widen(widest, act);
        let sums: Vec<Option<Pred>> = (room.actions[act.index()].guards.iter())
            .map(|g| g.sum().map(|sum| sum.pred(sum.ints(&room))))
            .collect();
        let action = &mut room.actions[act.index()];
        for (g, sum) in action.guards.iter_mut().zip(sums) {
            g.pred = sum.unwrap_or_else(|| g.pred.clone());
        }
        // The range now holds every sum of the step's columns.
        action.guards.retain(|g| g.why != GuardWhy::Room);
        for eff in &mut action.effects {
            match eff {
                Effect::Transition {
                    var,
                    arms,
                    offset: Some(k),
                    ..
                } if *k > 0 || !self.ints.is_run() => {
                    let Some(site) = arms.first().map(|a| a.site.clone()) else {
                        continue;
                    };
                    let domain = &room.vars[var.index()].domain;
                    *arms = (self.var(*var).ints().into_iter().flat_map(Ints::iter))
                        .filter_map(|n| {
                            Some(Arm {
                                from: domain.of_number(n)?,
                                to: domain.of_number(n + *k)?,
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
                    let top = (calculated.iter().filter(|c| c.0 == *var))
                        .map(|c| c.1)
                        .fold(top, u8::max);
                    let offered: Vec<Value> = values.iter().map(|c| c.value).collect();
                    values.extend(
                        (i64::from(self.bounds.int_max) + 1..=i64::from(top))
                            .chain(
                                domain
                                    .ints()
                                    .into_iter()
                                    .flat_map(Ints::iter)
                                    .filter(|n| *n > i64::from(widest)),
                            )
                            .filter_map(|n| domain.of_number(n))
                            .filter(|v| !offered.contains(v))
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
            let cells = &mut out.0[room.offset(v)..][..len];
            cells.copy_from_slice(&s.0[self.offset(v)..][..len]);
            let (from, to) = (&self.var(v).domain, &room.var(v).domain);
            if from.is_numeric() && !self.ints.is_run() {
                (cells.iter_mut()).for_each(|c| *c = from.value_in(Value(*c), to).0);
            }
        }
        out
    }

    /// Whether a single enabled step of `act` on `room` takes this exit on the pinned row.
    /// In particular the pre- and post-guards must hold together on that same step.
    fn takes_exit(
        &self,
        act: ActId,
        state: &StateSlice,
        pin: Pin,
        (var, to): (VarId, Option<Value>),
    ) -> bool {
        let entity = self.pin_entity(act, pin);
        let mut takes = false;
        self.each_step(
            act,
            &mut Masks::new(self.planned()),
            state,
            &mut state.to_owned(),
            None,
            |_, binding, next| {
                let slot = usize::from(pin.slot);
                let present = next.is_present(self, entity, slot);
                takes |= self.binds_pin(act, pin, binding, state)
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
