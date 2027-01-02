//! Exact cone-of-influence reduction. A var set S is closed when every action that writes a
//! var in S has all the vars it reads in S, where a copy's guard counts as read only when the
//! var it pins is in S. Then the reachable states of `restrict_to(S)` are the reachable states
//! of the whole system projected onto S, so a view or verdict that reads only S can be
//! computed on the smaller system. The one exception is an action that also creates an entity
//! outside S: `restrict_to` drops that creation, the entity never runs out of slots, and the
//! cone reaches a superset (`cone_frees_slots`; the `bounds:` line says such entities are
//! unbounded).

use crate::lifecycle::narrow::id8;
use std::collections::BTreeSet;

use super::cone_check::Exactness;
use super::expr::{State, StateSlice};
use super::types::{
    ActId, Action, At, Effect, EntId, Guard, GuardWhy, ParamRole, Pred, Property, SumRow, Term,
    VarId, VarKind,
};
use super::TransitionSystem;

/// The params a predicate names, in a slot or an index, in the pre-state or the successor.
pub(crate) fn named_params(pred: &Pred) -> Vec<u8> {
    let mut out = Vec::new();
    for t in pred.terms() {
        if let Term::Slot {
            at: At::Param(p) | At::Next(p),
            ..
        }
        | Term::Index(At::Param(p) | At::Next(p)) = t
        {
            if !out.contains(p) {
                out.push(*p);
            }
        }
    }
    out
}

pub type VarSet = BTreeSet<VarId>;
/// What a target reads and the actions it keeps: the seed of its cone.
pub type Seed = (VarSet, BTreeSet<ActId>);

/// What a view or verdict reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// The per-entity view: existence and state columns.
    Entity(EntId),
    /// Index into `invariants()`.
    Invariant(usize),
    /// Index into `after_asserts()`.
    AfterAssert(usize),
    /// Index into `reach_properties()`.
    Reach(usize),
}

/// A closed var set and the actions that must stay even when they write nothing in it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cone {
    pub vars: VarSet,
    pub keep: BTreeSet<ActId>,
}

impl TransitionSystem {
    /// What a check reads: the existence of each entity it binds, and every var of `preds`.
    pub(crate) fn check_reads<'p>(
        &self,
        binders: &[EntId],
        preds: impl IntoIterator<Item = &'p Pred>,
    ) -> VarSet {
        let mut reads = VarSet::new();
        for e in binders {
            reads.insert(self.entity(*e).exists);
        }
        for p in preds {
            self.pred_reads(p, &mut reads);
        }
        reads
    }

    /// What a property reads: `check_reads` of its link and operands, and the columns of
    /// `unchanged`.
    pub(crate) fn property_reads(&self, p: &Property) -> VarSet {
        let mut reads = self.check_reads(&p.binders, p.preds());
        for t in p.formula.columns() {
            self.term_reads(t, &mut reads);
        }
        reads
    }

    /// The var a leaf term reads (`Term::leaves`).
    fn term_reads(&self, t: &Term, out: &mut impl Extend<VarId>) {
        match t {
            Term::Slot { var, .. } => out.extend([*var]),
            Term::Now => out.extend(self.now),
            Term::Lit(_) | Term::Int(_) | Term::Index(_) => {}
            Term::Arith(_) => unreachable!("`each_term` gives the leaves"),
        }
    }

    /// The vars a predicate reads, into any set: a `VarSet`, or a Kani harness's mask. The
    /// existence of each entity a quantifier ranges over, and what each term reads. It
    /// recurses over the tree, as `Pred::each_term` does, so a Kani harness can walk it.
    pub(crate) fn pred_reads(&self, pred: &Pred, out: &mut impl Extend<VarId>) {
        match pred {
            Pred::Forall { entity, body }
            | Pred::Exists { entity, body }
            | Pred::Count { entity, body, .. } => {
                out.extend([self.entity(*entity).exists]);
                self.pred_reads(body, out);
            }
            Pred::Total(total) => {
                out.extend([self.entity(total.entity).exists]);
                total
                    .addends
                    .iter()
                    .for_each(|a| self.pred_reads(&a.of, out));
                (total.numbers()).for_each(|t| t.each_leaf(&mut |t| self.term_reads(t, out)));
            }
            Pred::Not(body) => self.pred_reads(body, out),
            Pred::And(parts) | Pred::Or(parts) => {
                parts.iter().for_each(|p| self.pred_reads(p, out));
            }
            Pred::True | Pred::False | Pred::Cmp(..) | Pred::In(..) => {
                pred.each_term(&mut |t| self.term_reads(t, out));
            }
        }
    }

    /// Guards, slot selection, transition sources, and the clock. Selecting a present slot
    /// reads its entity's existence; taking a new slot does not count as a read, so an entity
    /// a target never reads is never out of slots (`restrict_to` drops that param), and an
    /// `Earlier` slot is selected by its run mark, a guard. A copy's guard is read only with
    /// the var it pins (`copy_reads`).
    pub(crate) fn action_reads(&self, action: &Action) -> VarSet {
        let mut out = self.plain_reads(action);
        for (mark, reads) in self.mark_reads(action) {
            out.insert(mark);
            out.extend(reads);
        }
        out
    }

    /// Everything one step of `action` reads, in any state and whatever cone it runs in:
    /// `action_reads`, every mark's reads with it, what each copy guard reads (`copy_reads`),
    /// and the existence of each param's entity whose role picks slots by it
    /// (`ParamRole::binds_exists`, a `New` param's lowest free slot included, which the cone
    /// does not count as a read). Two states that agree on these vars have the same enabled
    /// bindings, and each binding writes the same cells with the same values: every guard
    /// reads only what `pred_reads` returns (the read-locality harnesses below), and an
    /// effect reads only its transition's var or the clock. The key of the step cache
    /// (`explore/step_cache.rs`).
    pub(crate) fn step_reads(&self, action: &Action) -> VarSet {
        let mut out = self.action_reads(action);
        for (_, reads) in self.copy_reads(action) {
            out.extend(reads);
        }
        for p in action
            .params
            .iter()
            .filter(|p| p.role.binds_exists().is_some())
        {
            out.insert(self.entity(p.entity).exists);
        }
        out
    }

    /// The cells a predicate reads under `binding`, the slot of each action param, into any
    /// sequence: `pred_reads` a cell at a time. A slot term at a param, or at its slot in the
    /// successor, reads that one cell of its var; at a quantifier's binder it reads every slot
    /// of its var; `now` reads the clock. A quantifier reads every slot of its entity's
    /// existence. Two states, and two successors, that agree on these cells give the
    /// predicate one value under `binding` (the cell harnesses below). The symbolic engine
    /// reads one step of an action at one binding off them (`step_cells`).
    pub(crate) fn pred_cells_at(&self, pred: &Pred, binding: &[u8], out: &mut impl Extend<usize>) {
        self.pred_cells_bound(pred, binding, &[], out);
    }

    /// `pred_cells_at` with the first binders fixed at the slots `bound`, as a guard's
    /// quantifier is when the symbolic engine learns its step at one witness
    /// (`symbolic/lift.rs`): a slot term at one of them reads that one cell. A binder of a
    /// quantifier inside `pred` comes after them, and its terms read every slot.
    pub(crate) fn pred_cells_bound(
        &self,
        pred: &Pred,
        binding: &[u8],
        bound: &[u8],
        out: &mut impl Extend<usize>,
    ) {
        match pred {
            Pred::Forall { entity, body }
            | Pred::Exists { entity, body }
            | Pred::Count { entity, body, .. } => {
                let at = self.offset(self.entity(*entity).exists);
                out.extend(at..at + self.slots(*entity));
                self.pred_cells_bound(body, binding, bound, out);
            }
            Pred::Total(total) => {
                let at = self.offset(self.entity(total.entity).exists);
                out.extend(at..at + self.slots(total.entity));
                (total.addends.iter())
                    .for_each(|a| self.pred_cells_bound(&a.of, binding, bound, out));
                (total.numbers())
                    .for_each(|t| t.each_leaf(&mut |t| self.term_cells_at(t, binding, bound, out)));
            }
            Pred::Not(body) => self.pred_cells_bound(body, binding, bound, out),
            Pred::And(parts) | Pred::Or(parts) => {
                (parts.iter()).for_each(|p| self.pred_cells_bound(p, binding, bound, out));
            }
            Pred::True | Pred::False | Pred::Cmp(..) | Pred::In(..) => {
                pred.each_term(&mut |t| self.term_cells_at(t, binding, bound, out));
            }
        }
    }

    /// The cells a leaf term reads (`Term::leaves`).
    fn term_cells_at(&self, t: &Term, binding: &[u8], bound: &[u8], out: &mut impl Extend<usize>) {
        match t {
            Term::Slot {
                var,
                at: At::Param(p) | At::Next(p),
            } => out.extend([self.offset(*var) + usize::from(binding[usize::from(*p)])]),
            Term::Slot {
                var,
                at: At::Bound(b),
            } => match bound.get(usize::from(*b)) {
                Some(&slot) => out.extend([self.offset(*var) + usize::from(slot)]),
                None => {
                    let at = self.offset(*var);
                    out.extend(at..at + self.slots_of(&self.var(*var).kind));
                }
            },
            Term::Now => out.extend(self.now.map(|n| self.offset(n))),
            Term::Lit(_) | Term::Int(_) | Term::Index(_) => {}
            Term::Arith(_) => unreachable!("`each_term` gives the leaves"),
        }
    }

    /// The cells one step of `action` at `binding` reads, ascending: `step_reads` a cell at a
    /// time. A param of a role that binds a present or any slot reads its own slot's
    /// existence (`ParamRole::binds_exists`), a `New` param every slot of its entity's
    /// existence up to its own, since it takes the lowest absent one (`candidate_slots`), and
    /// an `Earlier` param none, its run mark being a guard. Every guard reads `pred_cells_at`,
    /// the link of a `Parent` (`GuardWhy::Owner`), the mark of an `Earlier` (`Run`) and of a
    /// `Triggered` (`Raised`) param among them; a transition reads its own cell and a tick the
    /// clock. Two states that agree on these cells have the same moves at `binding`, each
    /// writing the same cells with the same values.
    pub(crate) fn step_cells(&self, action: &Action, binding: &[u8]) -> Vec<usize> {
        self.step_cells_but(action, binding, |_| false)
    }

    /// The cells `is_candidate` reads of a state.
    pub(crate) fn candidate_cells(
        &self,
        param: &crate::lifecycle::types::Param,
        slot: u8,
    ) -> Vec<usize> {
        let exists = self.offset(self.entity(param.entity).exists);
        let slot = usize::from(slot);
        match param.role {
            ParamRole::New => (exists..=exists + slot).collect(),
            ParamRole::Earlier { .. } => Vec::new(),
            ParamRole::Existing | ParamRole::Parent { .. } | ParamRole::Triggered => {
                vec![exists + slot]
            }
        }
    }

    /// `step_cells` without the cells of the guards `skip` names: the symbolic
    /// engine adds those of the way it reads them (`symbolic/lift.rs`).
    pub(crate) fn step_cells_but(
        &self,
        action: &Action,
        binding: &[u8],
        skip: impl Fn(usize) -> bool,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        for (param, &slot) in action.params.iter().zip(binding) {
            out.extend(self.candidate_cells(param, slot));
        }
        for (i, g) in action.guards.iter().enumerate() {
            if !skip(i) {
                self.pred_cells_at(&g.pred, binding, &mut out);
            }
        }
        for eff in &action.effects {
            match eff {
                Effect::Transition { var, param, .. } => {
                    out.push(self.offset(*var) + usize::from(binding[usize::from(*param)]));
                }
                Effect::Tick => out.extend(self.now.map(|n| self.offset(n))),
                Effect::Each(e) => {
                    let all = |v: VarId| {
                        let at = self.offset(v);
                        at..at + self.slots_of(&self.var(v).kind)
                    };
                    out.extend(all(self.entity(e.child).exists));
                    self.pred_cells_at(&e.matches, binding, &mut out);
                    e.value_reads().for_each(|v| out.extend(all(v)));
                }
                _ => {}
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The `Triggered` params of an action, each with the mark its guard reads.
    pub(crate) fn triggered_params(&self, action: &Action) -> Vec<(u8, VarId)> {
        action
            .params
            .iter()
            .enumerate()
            .filter(|(_, param)| param.role == ParamRole::Triggered)
            .filter_map(|(p, _)| {
                let p = id8(p);
                let mark = action.guards.iter().find_map(|g| match (&g.why, &g.pred) {
                    (
                        GuardWhy::Raised { .. },
                        Pred::Cmp(
                            Term::Slot {
                                var,
                                at: At::Param(q),
                            },
                            ..,
                        ),
                    ) if *q == p => Some(*var),
                    _ => None,
                })?;
                Some((p, mark))
            })
            .collect()
    }

    /// The mark a guard belongs to: the one it reads, or the one that selects the `Triggered`
    /// param it names (its link).
    fn guard_mark(&self, action: &Action, g: &Guard) -> Option<VarId> {
        if let GuardWhy::Raised { .. } = g.why {
            let mut reads = VarSet::new();
            self.pred_reads(&g.pred, &mut reads);
            return reads.into_iter().next();
        }
        let triggered = self.triggered_params(action);
        if triggered.is_empty() {
            return None;
        }
        let named = named_params(&g.pred);
        triggered
            .into_iter()
            .find(|(p, _)| named.contains(p))
            .map(|(_, mark)| mark)
    }

    /// The reads other than those a mark brings (`mark_reads`).
    pub(crate) fn plain_reads(&self, action: &Action) -> VarSet {
        let mut out = VarSet::new();
        for p in action
            .params
            .iter()
            .filter(|p| matches!(p.role, ParamRole::Existing | ParamRole::Parent { .. }))
        {
            out.insert(self.entity(p.entity).exists);
        }
        for g in action
            .guards
            .iter()
            .filter(|g| g.copy_target().is_none() && self.guard_mark(action, g).is_none())
        {
            self.pred_reads(&g.pred, &mut out);
        }
        for eff in &action.effects {
            match eff {
                Effect::Transition { var, .. } => {
                    out.insert(*var);
                }
                Effect::Tick => out.extend(self.now),
                Effect::Each(e) => {
                    out.insert(self.entity(e.child).exists);
                    self.pred_reads(&e.matches, &mut out);
                    out.extend(e.value_reads());
                }
                _ => {}
            }
        }
        out
    }

    /// Per mark the action reads, what reading it brings besides the mark: the existence of
    /// a `Triggered` param it selects and what that param's link guard reads. A cone that
    /// leaves the mark out leaves these out with it (`cone`, `restrict_to`).
    pub(crate) fn mark_reads(&self, action: &Action) -> Vec<(VarId, VarSet)> {
        let mut out: Vec<(VarId, VarSet)> = Vec::new();
        let mut add = |mark: VarId, reads: VarSet| match out.iter_mut().find(|(m, _)| *m == mark) {
            Some((_, set)) => set.extend(reads),
            None => out.push((mark, reads)),
        };
        for (p, mark) in self.triggered_params(action) {
            let exists = self.entity(action.params[usize::from(p)].entity).exists;
            add(mark, VarSet::from([exists]));
        }
        for g in action.guards.iter().filter(|g| g.copy_target().is_none()) {
            let Some(mark) = self.guard_mark(action, g) else {
                continue;
            };
            let mut reads = VarSet::new();
            self.pred_reads(&g.pred, &mut reads);
            reads.remove(&mark);
            add(mark, reads);
        }
        out
    }

    pub(crate) fn effect_writes(&self, action: &Action, eff: &Effect) -> Vec<VarId> {
        let entity = |p: &u8| self.entity(action.params[usize::from(*p)].entity);
        match eff {
            Effect::Create { param } => vec![entity(param).exists],
            Effect::Delete { param } => {
                let d = entity(param);
                let mut v = vec![d.exists];
                v.extend(d.columns.iter().chain(d.owners.iter()));
                v
            }
            Effect::Assign { var, .. }
            | Effect::Transition { var, .. }
            | Effect::Choose { var, .. } => vec![*var],
            Effect::Tick => self.now.into_iter().collect(),
            Effect::Each(e) => e.writes().collect(),
        }
    }

    /// The entities of the rows `action` works on: those of its params that are no mere parent,
    /// and those of the rows it changes without a param (`Effect::Each`). One per row.
    pub(crate) fn worked_on(&self, action: &Action) -> Vec<EntId> {
        let params = (action.params.iter().enumerate()).filter(|(p, _)| action.writes_row(*p));
        let mut out: Vec<EntId> = params.map(|(_, p)| p.entity).collect();
        out.extend(self.unbound_rows(action));
        out
    }

    /// The entities of the rows `action` changes that no param binds: the child of an
    /// `Effect::Each`, and what each of its rows names by a key and adds to.
    pub(crate) fn unbound_rows(&self, action: &Action) -> Vec<EntId> {
        let mut out = Vec::new();
        if let Some(each) = action.each() {
            out.push(each.child);
            let named = (each.sums.iter()).filter(|s| matches!(s.of, SumRow::Key(_)));
            for e in named.filter_map(|s| self.var_entity(s.var)) {
                if !out.contains(&e) {
                    out.push(e);
                }
            }
        }
        out
    }

    pub(crate) fn action_writes(&self, action: &Action) -> VarSet {
        action
            .effects
            .iter()
            .flat_map(|e| self.effect_writes(action, e))
            .collect()
    }

    /// Each copy guard of the action: the var it pins and what it reads. Without the pinned var
    /// the guard always holds for some value of it, so the copy is read only with that var.
    pub(crate) fn copy_reads(&self, action: &Action) -> Vec<(VarId, VarSet)> {
        action
            .guards
            .iter()
            .filter_map(|g| {
                let target = g.copy_target()?;
                let mut reads = VarSet::new();
                self.pred_reads(&g.pred, &mut reads);
                Some((target, reads))
            })
            .collect()
    }

    /// Whether `v` is the counter of a counted edge (`triggers(Ev, UC).counted(k)`), which is
    /// not monotone and so is never havocked or taken as an input of a sub-lifecycle
    /// (docs/design/counted-events.md).
    pub(crate) fn is_counted(&self, v: VarId) -> bool {
        matches!(
            self.var(v).kind,
            VarKind::Raised {
                handler: Some(_),
                ..
            }
        )
    }

    /// The smallest closed set holding `seed` and everything the `keep` actions read, except
    /// that a latch is read exactly only by a `keep` action or when every action that sets it
    /// is in the set by its own writes; otherwise it stays out, with the raiser's lifecycle,
    /// and `restrict_to` drops the guards on it (docs/state-derivation.md, "Triggers"). A
    /// counter is always read exactly: dropping its guard would drop the handler's decrement
    /// with it, and the handler's and the raisers' transitions read it anyway.
    pub fn cone(&self, seed: &VarSet, keep: &BTreeSet<ActId>) -> VarSet {
        let reads: Vec<VarSet> = self.actions.iter().map(|a| self.plain_reads(a)).collect();
        let marks: Vec<Vec<(VarId, VarSet)>> =
            self.actions.iter().map(|a| self.mark_reads(a)).collect();
        let copies: Vec<(VarId, VarSet)> = self
            .actions
            .iter()
            .flat_map(|a| self.copy_reads(a))
            .collect();
        let writes: Vec<VarSet> = self.actions.iter().map(|a| self.action_writes(a)).collect();
        let mut s = seed.clone();
        let mut taken = vec![false; self.actions.len()];
        loop {
            let mut grew = false;
            for i in 0..self.actions.len() {
                let relevant = keep.contains(&ActId::at(i)) || !writes[i].is_disjoint(&s);
                if relevant && !taken[i] {
                    taken[i] = true;
                    grew = true;
                    s.extend(reads[i].iter().copied());
                }
            }
            for i in (0..self.actions.len()).filter(|&i| taken[i]) {
                for (mark, r) in &marks[i] {
                    let exact = keep.contains(&ActId::at(i))
                        || self.is_counted(*mark)
                        || (0..self.actions.len())
                            .filter(|&j| writes[j].contains(mark))
                            .all(|j| taken[j]);
                    if exact {
                        grew |= s.insert(*mark);
                        for v in r {
                            grew |= s.insert(*v);
                        }
                    }
                }
            }
            for (target, r) in &copies {
                if s.contains(target) && !r.is_subset(&s) {
                    s.extend(r.iter().copied());
                    grew = true;
                }
            }
            let existences: Vec<VarId> = s.iter().flat_map(|v| self.existences(*v)).collect();
            for e in existences {
                grew |= s.insert(e);
            }
            if !grew {
                return s;
            }
        }
    }

    /// The existence var of the entity a var belongs to; `None` for an existence or the clock.
    pub(crate) fn own_existence(&self, v: VarId) -> Option<VarId> {
        match self.var(v).kind {
            VarKind::Owner { child: entity, .. }
            | VarKind::Column { entity, .. }
            | VarKind::Prop { entity, .. }
            | VarKind::Run { entity, .. }
            | VarKind::Raised { entity, .. } => Some(self.entity(entity).exists),
            VarKind::Exists(_) | VarKind::Now => None,
        }
    }

    /// The existence vars a var means nothing without: a slot's vars need its existence, and
    /// an owner var's domain names its parent's slots.
    pub(crate) fn existences(&self, v: VarId) -> Vec<VarId> {
        match self.var(v).kind {
            VarKind::Owner { child, parent, .. } => {
                vec![self.entity(child).exists, self.entity(parent).exists]
            }
            VarKind::Column { entity, .. }
            | VarKind::Prop { entity, .. }
            | VarKind::Run { entity, .. }
            | VarKind::Raised { entity, .. } => vec![self.entity(entity).exists],
            VarKind::Exists(_) | VarKind::Now => Vec::new(),
        }
    }

    /// The cone a target reads.
    ///
    /// An entity's findings say that a state is reached, that a use case runs, or that a
    /// state can be left: a run the cone adds can make one of them hold where the whole
    /// system does not. So an entity's cone that would leave a raised mark out, and run the
    /// handler without its event, is its exact cone instead (`exact_target_cone`, claim A1 of
    /// docs/theory/claims.md). A check's cone stays small: only its `ok` is read off a
    /// superset, and a counterexample it cannot vouch for is decided on the exact cone
    /// (`recheck`).
    pub fn target_cone(&self, target: Target) -> Cone {
        let (seed, keep) = self.target_seed(target);
        let cone = Cone {
            vars: self.cone(&seed, &keep),
            keep,
        };
        let need = match target {
            Target::Entity(_) if self.cone_leaves_marks(&cone) => {
                return self.exact_target_cone(target, false)
            }
            Target::Entity(_) => Exactness {
                marks: true,
                slots: false,
            },
            Target::Reach(_) => Exactness {
                marks: true,
                slots: true,
            },
            Target::Invariant(_) | Target::AfterAssert(_) => Exactness::NONE,
        };
        self.certified(&seed, cone, need)
    }

    /// What a target reads directly, and the actions its cone keeps whatever they write.
    pub fn target_seed(&self, target: Target) -> Seed {
        let mut seed = VarSet::new();
        let mut keep = BTreeSet::new();
        match target {
            Target::Entity(e) => {
                let d = self.entity(e);
                seed.insert(d.exists);
                seed.extend(d.columns.iter().copied());
                // Actions that touch the entity without changing it stay, with every guard,
                // so this cone decides whether they run (`NeverRuns`, findings.rs).
                for (i, a) in self.actions.iter().enumerate() {
                    if self.worked_on(a).contains(&e) {
                        keep.insert(ActId::at(i));
                    }
                }
            }
            Target::Invariant(i) => {
                let inv = &self.invariants[i];
                for e in &inv.binders {
                    seed.insert(self.entity(*e).exists);
                }
                self.pred_reads(&inv.body, &mut seed);
            }
            Target::AfterAssert(i) => {
                for step in &self.after[i].steps {
                    for e in &step.binders {
                        seed.insert(self.entity(*e).exists);
                    }
                    self.pred_reads(&step.post, &mut seed);
                    self.pred_reads(&step.of, &mut seed);
                    // A step is checked only when it changes the state, so the cone keeps
                    // everything the step writes: without it a real step would stutter.
                    seed.extend(self.action_writes(&self.actions[step.act.index()]));
                    keep.insert(step.act);
                }
            }
            Target::Reach(i) => return self.reach_seed(i),
        }
        (seed, keep)
    }

    /// What a `can_reach` reads, grown until its cone is exact. `EF` is not monotone in the
    /// transitions: a step the cone allows and the whole model does not (a creation of an
    /// entity whose slots the cone does not count, or a use case run without its event's
    /// mark) could reach the goal where the whole model cannot. So every action that writes
    /// into the cone is kept, which brings in the marks it reads, and the existence of each
    /// entity it creates is read; with no such step left out, a path of the cone is a path of
    /// the whole model and the other way round.
    fn reach_seed(&self, i: usize) -> Seed {
        let r = &self.reach[i];
        let mut seed = self.check_reads(&r.binders, r.preds());
        let keep = self.keep_writers(&mut seed, BTreeSet::new(), true);
        (seed, keep)
    }

    /// The smallest set holding `seed` that decides whether a step can still change it: every
    /// action that writes into it is kept, so each mark such an action reads is in it, with
    /// what the mark brings, and so is every other var it reads. A step that leaves the set as
    /// it was then never enables a step that writes it: it changes nothing such a step reads,
    /// and a slot it takes is one fewer for a creation. `cone` alone leaves a mark out when
    /// the raiser is not in by its own writes, and the raiser's step, which changes nothing
    /// of the set, then enables a handler's step that does (#261).
    pub fn closed_cone(&self, seed: &VarSet) -> VarSet {
        let mut seed = seed.clone();
        let keep = self.keep_writers(&mut seed, BTreeSet::new(), false);
        self.cone(&seed, &keep)
    }

    /// `keep` and every action that writes into the cone of `seed` with them kept; with
    /// `new_slots`, `seed` also grows by the existence of each entity such an action creates.
    /// The actions of `keep` take part from the start: a var only their guards read brings
    /// in its writers too.
    pub(crate) fn keep_writers(
        &self,
        seed: &mut VarSet,
        mut keep: BTreeSet<ActId>,
        new_slots: bool,
    ) -> BTreeSet<ActId> {
        loop {
            let vars = self.cone(seed, &keep);
            let mut grew = false;
            for (k, a) in self.actions.iter().enumerate() {
                if !keep.contains(&ActId::at(k)) && self.action_writes(a).is_disjoint(&vars) {
                    continue;
                }
                grew |= keep.insert(ActId::at(k));
                if new_slots {
                    for p in a.params.iter().filter(|p| p.role == ParamRole::New) {
                        grew |= seed.insert(self.entity(p.entity).exists);
                    }
                }
            }
            if !grew {
                return keep;
            }
        }
    }

    /// The cone a temporal property is checked on: what its formula reads, and each action of
    /// its `.fair` use cases whole. A fair action's guards, param existences, transition
    /// sources, and the slots it creates decide `ENABLED` of the action, and its writes decide
    /// whether a step of it changes the cone; with all of them inside, weak fairness on the
    /// action restricted to the cone is weak fairness on the action in the whole model. Every
    /// other action outside the cone stutters for it (docs/formal-verification.md, "Temporal
    /// properties on a cone").
    pub fn property_cone(&self, i: usize) -> Cone {
        let (seed, keep) = self.property_seed(i);
        let cone = Cone {
            vars: self.cone(&seed, &keep),
            keep,
        };
        self.certified(&seed, cone, Exactness::NONE)
    }

    /// What a property reads directly, with its fair actions' writes and new slots, and those
    /// actions as kept.
    pub fn property_seed(&self, i: usize) -> Seed {
        let p = &self.properties[i];
        let mut seed = self.property_reads(p);
        let mut keep = BTreeSet::new();
        for (k, a) in self.actions.iter().enumerate() {
            if !p.is_fair(a) {
                continue;
            }
            keep.insert(ActId::at(k));
            seed.extend(self.action_writes(a));
            for param in a.params.iter().filter(|q| q.role == ParamRole::New) {
                seed.insert(self.entity(param.entity).exists);
            }
        }
        (seed, keep)
    }

    /// Every var an action writes is in `vars`: every step that changes the whole system
    /// changes the cone, so `WF_vars(Next)` on the cone is `WF_vars(Next)` on the whole
    /// system.
    pub fn cone_keeps_every_write(&self, vars: &VarSet) -> bool {
        self.actions
            .iter()
            .all(|a| self.action_writes(a).is_subset(vars))
    }

    /// Some action of the cone takes a new slot of an entity outside it. That entity is
    /// unbounded in the cone, so the cone reaches a superset of the whole system's projection.
    pub fn cone_frees_slots(&self, cone: &Cone) -> bool {
        self.actions.iter().enumerate().any(|(i, a)| {
            let inside = cone.keep.contains(&ActId::at(i))
                || self.action_writes(a).iter().any(|v| cone.vars.contains(v));
            inside
                && a.params.iter().any(|p| {
                    p.role == ParamRole::New && !cone.vars.contains(&self.entity(p.entity).exists)
                })
        })
    }

    /// Some action of the cone reads a raised mark the cone leaves out (`cone`). The action
    /// runs there without its event, so the cone reaches states the event order forbids at
    /// every bound: its `ok` holds, and its counterexample may be no run of the whole system.
    pub fn cone_leaves_marks(&self, cone: &Cone) -> bool {
        self.actions.iter().enumerate().any(|(i, a)| {
            let inside = cone.keep.contains(&ActId::at(i))
                || self.action_writes(a).iter().any(|v| cone.vars.contains(v));
            inside
                && self
                    .mark_reads(a)
                    .iter()
                    .any(|(mark, _)| !cone.vars.contains(mark))
        })
    }

    /// The cone of `target` grown until a counterexample on it is a run of the whole system:
    /// every action that writes into it is kept, so each mark it reads is in it
    /// (`closed_cone`); with `slots`, the existence of each entity such an action creates is
    /// in it too, so no entity runs out of slots later than in the whole system
    /// (`cone_frees_slots`). A check whose cone counterexample the cone cannot vouch for is
    /// decided again on it (`recheck`).
    pub fn exact_target_cone(&self, target: Target, slots: bool) -> Cone {
        let (mut seed, keep) = self.target_seed(target);
        let keep = self.keep_writers(&mut seed, keep, slots);
        let cone = Cone {
            vars: self.cone(&seed, &keep),
            keep,
        };
        // Checked in every build: closed (`cone_check.rs`), then it reads every mark and,
        // with `slots`, counts every slot (`vouch.rs`).
        let cone = self.certified(&seed, cone, Exactness::NONE);
        self.certified_exact(target, slots, cone)
    }

    pub(crate) fn screen_cone(&self, mut seed: VarSet, keep: BTreeSet<ActId>) -> Cone {
        for &act in &keep {
            let action = &self.actions[act.index()];
            seed.extend(self.step_reads(action));
            seed.extend(self.action_writes(action));
        }
        let keep = self.keep_writers(&mut seed, keep, true);
        let cone = Cone {
            vars: self.cone(&seed, &keep),
            keep,
        };
        self.certified(
            &seed,
            cone,
            Exactness {
                marks: true,
                slots: true,
            },
        )
    }

    /// The targets `check` and `states` explore: views and safety checks. A `can_reach` is a
    /// temporal property, which only `verify` decides (`reach_targets`).
    pub fn targets(&self) -> Vec<Target> {
        (0..self.entities.len())
            .map(|i| Target::Entity(EntId::at(i)))
            .chain((0..self.invariants.len()).map(Target::Invariant))
            .chain((0..self.after.len()).map(Target::AfterAssert))
            .collect()
    }

    /// One target per `can_reach` property, which `verify` explores beside the entity cones.
    pub fn reach_targets(&self) -> Vec<Target> {
        (0..self.reach.len()).map(Target::Reach).collect()
    }

    /// A state of this system projected onto `vars`, in the layout of `restrict_to(vars, ..)`.
    pub fn project(&self, state: &StateSlice, vars: &VarSet) -> State {
        let mut out = Vec::new();
        for &v in vars {
            let width = self.slots_of(&self.var(v).kind);
            let at = self.offset(v);
            out.extend_from_slice(&state.0[at..at + width]);
        }
        State(out.into_boxed_slice())
    }
}

#[cfg(any(kani, test))]
mod reads;
