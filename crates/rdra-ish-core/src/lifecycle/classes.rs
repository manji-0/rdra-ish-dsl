//! Value classes of create-chosen columns (rule Q1 of the reduction plan, 2026-12-07). A
//! column `c` is lumpable when
//!
//! - (W) every write of it is a `Choose` without `.when`, a literal `Assign`, or a delete's
//!   reset, and it starts at base;
//! - (R) every read of it, in every guard, rule, premise, after-assert and goal of the system,
//!   is a literal atom on one slot, `c = lit`, `c != lit`, `c in (lits)` or a number's order
//!   against a literal, or a copy into another lumpable column; and
//! - (S) no step checked by an after-assert writes it.
//!
//! The columns that copies join are one group, lumpable together or not at all. Two values are
//! equivalent when every atom on any column of the group gives them the same truth value; a
//! copy's target takes every value its source holds. The rewritten system keeps, in each `Choose` of the column, one value per class
//! the choice offers, base when it offers base. The choice a copy pins keeps every value. Relating two states that agree outside the
//! lumpable columns and hold equivalent values in them is a strong bisimulation (a copy takes
//! equivalent values to equivalent values) that keeps
//! each step's action and binding, and the rewritten system is a sub-system of the original
//! with the same initial states (`Lump.bisim` and `Lump.sub` in
//! proofs/lean/RdraIsh/Lump.lean). By (S), matching final steps of an after-assert either
//! both stutter or both change the state. So the rewrite reaches the same verdict on every rule and
//! after-assert, its counterexamples are runs of the original, and it reaches at most the
//! states the original reaches.
//!
//! For weak fairness the bisimulation is not enough: `WF_vars(A)` counts a step of `A` only
//! when it changes the state. A step that moves a lumpable column within one class, and
//! nothing else, changes the state in the original and stutters in the rewrite. So for an
//! `eventually` or `leads_to` the rewrite keeps every value of a column unless
//!
//! - (L) each action that writes it creates or deletes the row it writes.
//!
//! Such a step changes the row's existence on both sides (`ClassCut::KeepingSteps`).
//!
//! `verify` cuts each safety, entity and property cone before its reduction
//! (`cut_to_classes`, asked by `Caps::class_cut`), and the cone's line says so, since the count
//! it prints is the cut one's (decision of 2026-12-23, which replaced decision A1). A `verify`
//! that writes TLA+ modules runs the cones whole and tries the rewrite last, on a safety cone
//! no other route decides (`value_classes_cone`; docs/cli-reference.md, "Value classes").
//! `check` cuts the numbers alone (`ClassCut::Numbers`), whose nulls its readers tell apart. A
//! column read by anything else, slot against slot (`@unique`, an order of two columns), a sum,
//! the clock, or a property, is left alone.

use std::collections::{BTreeMap, BTreeSet};

use super::cone::{Cone, Seed};
use super::explore::{Caps, ClassCut};
use super::expr::compare_numbers;
use super::types::{
    Action, At, CmpOp, Domain, Effect, EntId, Guard, GuardWhy, Pred, Rhs, Start, Term, Value,
    VarId, VarKind,
};
use super::{EngineStop, OverWork};
use super::{QuotientCache, TransitionSystem};

/// One column whose choices the rewrite cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lumped {
    pub var: VarId,
    /// The values of its domain.
    pub values: usize,
    /// The classes the atoms on it tell apart.
    pub classes: usize,
    /// The choice values the rewrite dropped, over every `Choose` of it.
    pub dropped: usize,
}

/// A system with each lumpable column's choices cut to one value per class.
#[derive(Clone, Debug)]
pub struct ValueClasses {
    pub system: TransitionSystem,
    pub lumped: Vec<Lumped>,
}

/// What a value says to an atom: the number of an Int column's, `None` for null; of any other
/// column its index. Two columns a copy joins hold one of these.
type Key = Option<i64>;

fn key(domain: &Domain, value: usize) -> Key {
    match domain.is_numeric() {
        true => domain.number(Value::at(value)),
        false => Some(value as i64),
    }
}

/// An atom on one slot: the slot compares so with one of `lits`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Atom {
    op: CmpOp,
    lits: Vec<Key>,
}

impl Atom {
    fn holds(&self, key: Key) -> bool {
        self.lits.iter().any(|l| compare_numbers(key, self.op, *l))
    }
}

/// What the reads of a system say of each var: the atoms that read it, the copies that carry its
/// value into another column, or that something else reads it.
#[derive(Default)]
struct Reads {
    atoms: BTreeMap<VarId, Vec<Atom>>,
    /// `(target, source)`.
    copies: BTreeSet<(VarId, VarId)>,
    opaque: BTreeSet<VarId>,
}

impl Reads {
    fn atom(&mut self, var: VarId, atom: Atom) {
        let atoms = self.atoms.entry(var).or_default();
        if !atoms.contains(&atom) {
            atoms.push(atom);
        }
    }

    /// Every read `pred` makes: an atom, or the var as opaque.
    fn walk(&mut self, ts: &TransitionSystem, pred: &Pred) {
        match pred {
            Pred::True | Pred::False => {}
            Pred::Cmp(..) | Pred::In(..) => match atom(ts, pred) {
                Some((var, atom)) => self.atom(var, atom),
                None => pred.each_term(&mut |t| {
                    if let Term::Slot { var, .. } = t {
                        self.opaque.insert(*var);
                    }
                }),
            },
            Pred::Not(body)
            | Pred::Forall { body, .. }
            | Pred::Exists { body, .. }
            | Pred::Count { body, .. } => self.walk(ts, body),
            // Every number of a column that is added up, or compared with a total, tells.
            Pred::Total(total) => {
                total.addends.iter().for_each(|a| self.walk(ts, &a.of));
                for t in total.numbers().flat_map(Term::leaves) {
                    if let Term::Slot { var, .. } = t {
                        self.opaque.insert(*var);
                    }
                }
            }
            Pred::And(parts) | Pred::Or(parts) => parts.iter().for_each(|p| self.walk(ts, p)),
        }
    }

    /// Whether `walk` saw a read of `var`, through an atom or otherwise.
    fn seen(&self, var: VarId) -> bool {
        self.atoms.contains_key(&var)
            || self.opaque.contains(&var)
            || (self.copies.iter()).any(|(to, from)| [*to, *from].contains(&var))
    }
}

/// The one slot a literal atom reads, and the atom: `slot = lit`, `slot != lit`, an order of a
/// number against a literal (either side), or `slot in (lits)`. `None` for any other comparison.
fn atom(ts: &TransitionSystem, pred: &Pred) -> Option<(VarId, Atom)> {
    let slot = |t: &Term| match t {
        Term::Slot { var, .. } => Some(*var),
        _ => None,
    };
    let lit = |var: VarId, t: &Term| match (&ts.var(var).domain, t) {
        (domain, Term::Lit(v)) => Some(key(domain, usize::from(v.0))),
        (domain, Term::Int(n)) if domain.is_numeric() => Some(Some(*n)),
        _ => None,
    };
    let (var, op, lits) = match pred {
        Pred::Cmp(a, op, b) => {
            let (var, op, other) = match (slot(a), slot(b)) {
                (Some(var), None) => (var, *op, b),
                (None, Some(var)) => (var, op.mirrored(), a),
                _ => return None,
            };
            (var, op, vec![lit(var, other)?])
        }
        Pred::In(a, values) => {
            let var = slot(a)?;
            let lits: Option<Vec<Key>> = values.iter().map(|t| lit(var, t)).collect();
            (var, CmpOp::Eq, lits?)
        }
        _ => return None,
    };
    let ordered = !matches!(op, CmpOp::Eq | CmpOp::Ne);
    (!ordered || ts.var(var).domain.is_numeric()).then_some((var, Atom { op, lits }))
}

/// `target' = source`, for a slot `(var, param)` of the successor that a copy gives the value of
/// `source`.
struct Pin {
    to: (VarId, u8),
    from: VarId,
}

/// Columns the copies join, whose values one set of atoms tells apart: `atoms` are those of
/// every one of them.
struct Group {
    vars: Vec<VarId>,
    atoms: Vec<Atom>,
}

impl Group {
    /// The truth of every atom at `key`: two keys with the same are one class.
    fn class(&self, key: Key) -> Vec<bool> {
        self.atoms.iter().map(|a| a.holds(key)).collect()
    }
}

impl TransitionSystem {
    /// The copy that `guard` of `a` is, when a step can follow the source from one value to any
    /// other: the target takes each value the source holds, and nothing else pins the one or the
    /// other in this step.
    fn pin(&self, a: &Action, guard: &Guard) -> Option<Pin> {
        let slots = |g: &Guard| match (&g.why, &g.pred) {
            (
                GuardWhy::Copy,
                Pred::Cmp(
                    Term::Slot {
                        var,
                        at: At::Next(p),
                    },
                    CmpOp::Eq,
                    Term::Slot { var: from, at },
                ),
            ) => Some(((*var, *p), (*from, *at))),
            _ => None,
        };
        let (to, (from, at)) = slots(guard)?;
        let pinned = |slot: (VarId, At)| {
            let same = |g: &&Guard| slots(g).is_some_and(|((v, p), _)| (v, At::Next(p)) == slot);
            a.guards.iter().filter(same).count()
        };
        let [target, source] = [to.0, from].map(|v| &self.var(v).domain);
        let null = |d: &Domain| matches!(d, Domain::NullableInt(_));
        let numbers = target.is_numeric() && source.is_numeric() && (null(target) || !null(source));
        let any = a.effects.iter().any(|e| {
            matches!(e, Effect::Choose { var, param, values, .. }
                if (*var, *param) == to && values.len() == self.var(to.0).offered(self).count())
        });
        let free = pinned((to.0, At::Next(to.1))) == 1 && pinned((from, at)) == 0;
        (any && free && (numbers || target == source)).then_some(Pin { to, from })
    }

    /// Every read of the system: each action's guards and what else a step of it reads
    /// (`step_reads`: a transition's source, the clock), each rule's body and premises, each
    /// after-assert's posts and test for a state change, and each property and `can_reach`
    /// goal, which no lumpable column may be read by.
    fn class_reads(&self) -> Reads {
        let mut reads = Reads::default();
        for a in &self.actions {
            let mut own = Reads::default();
            for g in &a.guards {
                match self.pin(a, g) {
                    Some(pin) => {
                        own.copies.insert((pin.to.0, pin.from));
                    }
                    None => own.walk(self, &g.pred),
                }
            }
            // A var a step reads but no guard term of the action names (an existence that
            // selects a slot, a transition's source, the clock) is read by no atom.
            for v in self.step_reads(a) {
                if !own.seen(v) {
                    own.opaque.insert(v);
                }
            }
            for e in &a.effects {
                match e {
                    Effect::Transition { var, .. } => {
                        own.opaque.insert(*var);
                    }
                    Effect::Each(e) => {
                        self.pred_reads(&e.matches, &mut own.opaque);
                        own.opaque.extend(e.value_reads());
                    }
                    _ => {}
                }
            }
            reads.opaque.extend(own.opaque);
            reads.copies.extend(own.copies);
            for (v, atoms) in own.atoms {
                atoms.into_iter().for_each(|a| reads.atom(v, a));
            }
        }
        for inv in &self.invariants {
            reads.walk(self, &inv.body);
            for p in &inv.premises {
                reads.walk(self, &p.pred);
            }
        }
        for a in &self.after {
            for s in &a.steps {
                reads.walk(self, &s.post);
                self.pred_reads(&s.of, &mut reads.opaque);
                // D17 compares the two ends on every write. Even a literal write can
                // become a self-loop if an earlier choice loses the old value.
                reads
                    .opaque
                    .extend(self.action_writes(&self.actions[s.act.index()]));
            }
        }
        for p in &self.properties {
            reads.opaque.extend(self.property_reads(p));
        }
        for r in &self.reach {
            for p in r.preds() {
                self.pred_reads(p, &mut reads.opaque);
            }
        }
        reads
    }

    /// Whether (W) holds of `c`: a column that starts at base, written only by choices without
    /// `.when`, literal assignments, and the reset of a delete. A copy into it is such a choice,
    /// which a guard pins.
    fn freely_written(&self, c: VarId) -> bool {
        let decl = self.var(c);
        let domain = matches!(
            decl.domain,
            Domain::Enum(_)
                | Domain::NullableEnum(_)
                | Domain::Bool
                | Domain::NullableBool
                | Domain::Nullable
                | Domain::Int(_)
                | Domain::NullableInt(_)
        );
        if !matches!(decl.kind, VarKind::Column { .. }) || !domain || decl.start != Start::Base {
            return false;
        }
        (self.actions.iter().flat_map(|a| &a.effects)).all(|e| match e {
            Effect::Transition { var, .. } => *var != c,
            Effect::Choose {
                var,
                values,
                numbers,
                ..
            } => {
                let asked = numbers.iter().any(|n| !n.conds.is_empty());
                *var != c || (!asked && values.iter().all(|v| v.conds.is_empty()))
            }
            Effect::Assign { var, rhs, .. } => *var != c || matches!(rhs, Rhs::Lit(_)),
            Effect::Create { .. } | Effect::Delete { .. } | Effect::Tick => true,
            Effect::Each(e) => e.writes().all(|v| v != c),
        })
    }

    /// Whether (L) holds of `c`: each action that writes it creates or deletes the row it
    /// writes, and this system holds that row's existence.
    fn written_with_its_row(&self, c: VarId) -> bool {
        self.actions.iter().all(|a| {
            a.effects.iter().all(|e| match e {
                Effect::Choose { var, param, .. }
                | Effect::Assign { var, param, .. }
                | Effect::Transition { var, param, .. }
                    if *var == c =>
                {
                    a.effects.iter().any(|x| {
                        matches!(x, Effect::Create { param: p } | Effect::Delete { param: p } if p == param)
                    })
                }
                Effect::Each(e) => e.writes().all(|v| v != c),
                _ => true,
            })
        })
    }

    /// The groups of lumpable columns `cut` takes: the columns that copies join, all of them
    /// lumpable, or none is.
    fn lumpable(&self, cut: ClassCut) -> Vec<Group> {
        if cut == ClassCut::Off {
            return Vec::new();
        }
        let reads = self.class_reads();
        // `chooses` takes no inline Enum (`ChoosesNotVariation`), so no choice writes a state
        // model's column, but a `sets` may. The findings read the values of a state model's column.
        let modelled: BTreeSet<VarId> = (0..self.entities.len())
            .flat_map(|e| self.state_model_values(EntId::at(e)))
            .map(|(var, _)| var)
            .collect();
        let takes = |c: VarId| {
            !reads.opaque.contains(&c)
                && self.freely_written(c)
                && !modelled.contains(&c)
                && match cut {
                    ClassCut::Off => false,
                    ClassCut::KeepingSteps => self.written_with_its_row(c),
                    ClassCut::Numbers => self.var(c).domain.is_numeric(),
                    ClassCut::Every => true,
                }
        };
        let mut groups: Vec<BTreeSet<VarId>> =
            self.var_ids().map(|c| BTreeSet::from([c])).collect();
        for (to, from) in &reads.copies {
            let (joined, rest): (Vec<_>, Vec<_>) =
                (groups.into_iter()).partition(|g| g.contains(to) || g.contains(from));
            groups = rest;
            groups.push(joined.into_iter().flatten().collect());
        }
        groups.retain(|g| g.iter().all(|c| takes(*c)));
        groups.sort();
        (groups.into_iter())
            .map(|vars| {
                let mut atoms: Vec<Atom> = (vars.iter())
                    .filter_map(|c| reads.atoms.get(c))
                    .flatten()
                    .cloned()
                    .collect();
                if cut == ClassCut::Numbers {
                    // Whether a row holds null is read off the states too (`HeldValues`).
                    atoms.push(Atom {
                        op: CmpOp::Eq,
                        lits: vec![None],
                    });
                }
                Group {
                    vars: vars.into_iter().collect(),
                    atoms,
                }
            })
            .collect()
    }

    /// This system with the choices of each lumpable column `cut` takes cut to one value per
    /// class of values no atom tells apart, base standing for its class where a choice offers
    /// it. A choice that a copy pins keeps every value: the source decides. `None` when the cut
    /// drops no choice value, so that the rewritten system would be this one.
    pub fn value_classes(&self, cut: ClassCut) -> Option<ValueClasses> {
        let mut out = self.clone();
        let mut lumped = Vec::new();
        let pins: Vec<BTreeSet<(VarId, u8)>> = (self.actions.iter())
            .map(|a| (a.guards.iter().filter_map(|g| self.pin(a, g)).map(|p| p.to)).collect())
            .collect();
        for group in self.lumpable(cut) {
            for &c in &group.vars {
                let decl = self.var(c);
                let class = |v: usize| group.class(key(&decl.domain, v));
                let offered = || decl.offered(self).map(|v| usize::from(v.0));
                let n = offered().count();
                let classes = offered().map(class).collect::<BTreeSet<_>>().len();
                if classes == n {
                    continue;
                }
                let base = usize::from(decl.base.0);
                let mut dropped = 0;
                for (a, pins) in out.actions.iter_mut().zip(&pins) {
                    for e in &mut a.effects {
                        let Effect::Choose {
                            var,
                            param,
                            values,
                            numbers,
                        } = e
                        else {
                            continue;
                        };
                        if *var != c || pins.contains(&(c, *param)) {
                            continue;
                        }
                        let mut seen: BTreeSet<Vec<bool>> = BTreeSet::new();
                        if values.iter().any(|v| usize::from(v.value.0) == base) {
                            seen.insert(class(base));
                        }
                        let before = values.len();
                        values.retain(|v| {
                            let x = usize::from(v.value.0);
                            x == base || seen.insert(class(x))
                        });
                        if values.len() < before {
                            // The choice is these values, and no longer every number.
                            *numbers = None;
                            dropped += before - values.len();
                        }
                    }
                }
                if dropped > 0 {
                    lumped.push(Lumped {
                        var: c,
                        values: n,
                        classes,
                        dropped,
                    });
                }
            }
        }
        if lumped.is_empty() {
            return None;
        }
        // The move generator's plans read the choices. The semantic reference stays the
        // original's: a replay checks each step of a counterexample against it, so a trace of
        // the rewritten system is held to be a run of the original (`Lump.sub`).
        out.layout();
        #[cfg(feature = "shadow")]
        self.value_classes_twin(&out, &lumped, cut);
        Some(ValueClasses {
            system: out,
            lumped,
        })
    }

    /// `value_classes`' system, or this one when it drops nothing, and whether it was cut.
    pub(super) fn cut_to_classes(self, cut: ClassCut) -> (TransitionSystem, bool) {
        match self.value_classes(cut) {
            Some(classes) => (classes.system, true),
            None => (self, false),
        }
    }

    /// The system of `cone` as `reduced_cone_in` takes it before the reduction, with its
    /// choices cut as `cut` says, and whether the cut dropped a value.
    pub fn cone_on_classes(&self, cone: &Cone, cut: ClassCut) -> (TransitionSystem, bool) {
        self.restrict_to(&cone.vars, &cone.keep).cut_to_classes(cut)
    }

    /// `reduced_cone`'s system with value classes: the cone as a system, rewritten
    /// (`value_classes`) before the reduction, then reduced under `caps` by what its targets
    /// read and keep. `None` when the rewrite drops no choice value of the cone.
    pub fn value_classes_cone(
        &self,
        cone: &Cone,
        seeds: impl IntoIterator<Item = Seed>,
        caps: Caps,
    ) -> Option<ValueClasses> {
        let (sys, local) = self.cone_system(cone, seeds);
        let mut classes = sys.value_classes(ClassCut::Every)?;
        if std::env::var_os("RDRA_ISH_NO_REDUCE").is_none() {
            // The reduction runs each sub-lifecycle without checks, so it takes the caller's
            // caps but not a stop once every check fails, which only a run of every check may
            // ask (`bfs_on`), as `reduced_cone_in` is given them.
            let caps = Caps {
                stop_when_all_violated: false,
                ..caps
            };
            classes.system = (classes.system)
                .reduced_in(&local, caps, &QuotientCache::new())
                .0;
        }
        Some(classes)
    }

    /// What the symbolic engine says of `sys`, a safety cone of this system for `targets`,
    /// plain or reduced, with every check of it (`symbolic::decide`, as `verify` decides an
    /// entity cone): decided when it finished within its budget, the set passed its
    /// certificate, and no reader found a violation or a vacuous check; else its count, when
    /// it finished the set, which it counts with the engine off (`RDRA_ISH_SYMBOLIC=0`) too.
    /// With the engine on, a count its cost guard stopped sends the cone explicitly under
    /// `guard_capped` first (`FromSet::Capped`).
    pub fn from_set(
        &self,
        sys: &TransitionSystem,
        caps: Caps,
        targets: &[super::Target],
    ) -> FromSet {
        // The count does not depend on `RDRA_ISH_SYMBOLIC`, so the line a retry prints does
        // not either: with the engine off the cone runs explicitly to the same count.
        let count = match super::symbolic::count(sys, caps) {
            Ok(count) => count,
            Err((why, seen)) => {
                return match why {
                    _ if !super::symbolic::enabled() => FromSet::Unknown(EngineStop::default()),
                    super::symbolic::GaveUp::Cost => FromSet::Capped,
                    why => FromSet::Unknown(EngineStop {
                        work: why.at_work().then(|| OverWork {
                            units: super::symbolic::work_of(caps),
                            seen,
                            tried: false,
                        }),
                        memory: why == super::symbolic::GaveUp::Memory,
                    }),
                };
            }
        };
        if !super::symbolic::enabled() {
            return FromSet::Counted(count);
        }
        // The engine's run is the count's, under the same guard, so the guard does not stop it.
        let checks = super::explore::Checks::All;
        let caps = caps.until_all_violated();
        match super::symbolic::decide(self, sys, caps, &checks, targets, true) {
            // A violation the engine traced, or a vacuous check, is no decision of a cone where
            // every check holds.
            Ok(d) if d.diags.is_empty() && d.vacuous.is_empty() => FromSet::Decided(d.count),
            _ => FromSet::Counted(count),
        }
    }

    /// `sys`, a cone whose run under `guard_capped` (`FromSet::Capped`) stopped where
    /// explicit BFS cannot finish it, decided from the symbolic engine's set without the cost
    /// guard, as `from_set` decides it: its count, or `Err` and the cone runs explicitly as
    /// when the engine gave up counting, with the engine's stop.
    pub fn from_set_past_room(
        &self,
        sys: &TransitionSystem,
        caps: Caps,
        targets: &[super::Target],
    ) -> Result<u128, EngineStop> {
        let checks = super::explore::Checks::All;
        let caps = caps.until_all_violated();
        let decided = super::symbolic::decide(self, sys, caps, &checks, targets, false);
        match decided {
            Ok(d) if d.diags.is_empty() && d.vacuous.is_empty() => Ok(d.count),
            Ok(_) => Err(EngineStop::default()),
            Err(left) => Err(EngineStop::of(left, caps)),
        }
    }

    /// The engine's count of this system, plain or reduced, within a cone's budget; `None`
    /// when it gave up, also when the pool of `caps` refused what it held. It counts
    /// with `RDRA_ISH_SYMBOLIC=0` too.
    pub fn count_from_set(&self, caps: Caps) -> Option<u128> {
        super::symbolic::count(self, caps).ok()
    }
}

/// What the symbolic engine says of a safety cone (`TransitionSystem::from_set`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromSet {
    /// Every check holds, none is vacuous, on a set of this many states.
    Decided(u128),
    /// The set holds this many states, and the engine did not decide the cone: it is off, or
    /// a reader found a violation or a vacuous check, or read too wide, or the count passed
    /// the state cap.
    Counted(u128),
    /// The engine gave up counting, and where.
    Unknown(EngineStop),
    /// The engine's cost guard stopped the count. The cone runs explicitly under
    /// `guard_capped`; a run those caps stop (`ComponentRun::past_room`) is dropped, and the
    /// cone goes to `TransitionSystem::from_set_past_room`.
    Capped,
}

/// The `shadow` twin of the rewrite (`TransitionSystem::value_classes`): the system itself. Both
/// run explicitly to the end with every check. They violate the same checks, have the same
/// state-model findings on every entity and the same verdict on every property the cut keeps,
/// and the cut system reaches at most the states of the other (`Lump.bisim`, `Lump.sub`). A
/// system past `SHADOW_CAP` states is counted as skipped.
#[cfg(feature = "shadow")]
impl TransitionSystem {
    fn value_classes_twin(&self, cut: &TransitionSystem, lumped: &[Lumped], how: ClassCut) {
        use super::lasso::Fairness;
        use super::ComponentRun;
        use crate::shadow::{compared, skipped, Skip, Twin};

        let caps = Caps::new(usize::MAX, SHADOW_CAP).without_views();
        let own = self.clone().run(caps);
        if !own.complete {
            skipped(Twin::ValueClasses, Skip::OverCap);
            return;
        }
        let ran = cut.clone().run(caps);
        let says = |run: &ComponentRun| {
            let findings: Vec<Vec<String>> = (0..self.entities.len())
                .map(|e| named_findings(run, EntId::at(e)))
                .collect();
            let properties: Vec<String> = (0..self.properties.len())
                .flat_map(|i| {
                    if let Some(verdict) = run.decide_property(i) {
                        return vec![verdict_name(&verdict)];
                    }
                    if how != ClassCut::KeepingSteps {
                        return Vec::new();
                    }
                    [Fairness::Plain, Fairness::WfNext]
                        .map(|f| match run.decide_liveness(i, f) {
                            Ok(verdict) => verdict_name(&verdict),
                            Err(fault) => format!("{fault:?}"),
                        })
                        .to_vec()
                })
                .collect();
            (run.end(), violated(run), findings, properties)
        };
        let (mine, theirs) = (says(&ran), says(&own));
        let of = || {
            let cols: Vec<String> = lumped.iter().map(|l| self.var_name(l.var)).collect();
            let entities: Vec<&str> = self.entities.iter().map(|e| e.id.as_str()).collect();
            format!("the system over {entities:?} with value classes of {cols:?}")
        };
        assert!(
            mine == theirs,
            "shadow: value_classes: {} says {mine:?}, the system {theirs:?}",
            of(),
        );
        assert!(
            ran.states.len() <= own.states.len(),
            "shadow: value_classes: {} holds {} states, the system {}",
            of(),
            ran.states.len(),
            own.states.len(),
        );
        compared(Twin::ValueClasses);
    }
}

#[cfg(feature = "shadow")]
fn verdict_name(verdict: &super::PropertyVerdict) -> String {
    use super::PropertyVerdict;
    match verdict {
        PropertyVerdict::Holds => "holds".to_string(),
        PropertyVerdict::Violated(_) => "violated".to_string(),
        PropertyVerdict::Undecided => "undecided".to_string(),
        PropertyVerdict::Fault(fault) => format!("{fault:?}"),
    }
}

/// The checks `run` violates, by name.
#[cfg(any(test, feature = "shadow"))]
fn violated(run: &super::ComponentRun) -> BTreeSet<String> {
    use super::diag::StateDiag;
    (run.diags.iter())
        .filter(|d| {
            matches!(
                d.diag,
                StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
            )
        })
        .map(|d| d.diag.name(&[]))
        .collect()
}

/// The most states of a system `value_classes_twin` runs.
#[cfg(feature = "shadow")]
const SHADOW_CAP: usize = 200_000;

/// The state-model findings of `e` on `run`, a complete run of its cone, by name: per state its
/// witness, per action whether it runs, per open state whether an instance gets stuck and how
/// severe that is, and per arm whether it is taken. Not the state a finding is at, which two
/// bisimilar runs number each its own way.
#[cfg(any(test, feature = "shadow"))]
fn named_findings(run: &super::ComponentRun, e: EntId) -> Vec<String> {
    use super::findings::{Progress, Runs, Taken, Witness};
    assert!(run.complete, "only a complete run decides the findings");
    let ts = &run.system;
    let found = ts.state_model_findings(e, &run.graph());
    let mut out = Vec::new();
    for w in found.witnesses {
        let held = matches!(w.witness, Witness::At(_));
        let value = ts.value_text(w.var, w.value);
        out.push(format!("{}={value} held={held}", ts.var_name(w.var)));
    }
    for a in found.runs {
        let fired = matches!(a.runs, Runs::Fired);
        out.push(format!("{} runs={fired}", ts.actions[a.act.index()].name));
    }
    for d in found.deadlocks {
        let stuck = match d.progress {
            Progress::Stuck { diag, .. } => Some((diag.name(&[]), diag.severity())),
            _ => None,
        };
        let value = ts.value_text(d.var, d.value);
        out.push(format!("{}={value} stuck={stuck:?}", ts.var_name(d.var)));
    }
    for a in found.arms {
        let taken = match a.taken {
            Taken::Yes => "yes",
            Taken::Never(_) => "never",
            Taken::Moot => "moot",
            Taken::NotDecided => "open",
        };
        let act = &ts.actions[a.act.index()].name;
        out.push(format!("{act} {} {:?}->{} {taken}", a.column, a.from, a.to));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::violated;
    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::tests::{corpus_case as corpus, ent};
    use crate::lifecycle::{
        Bounds, Caps, ClassCut, Fairness, PropertyVerdict, Target, TransitionSystem,
    };

    /// `Request`'s entity cone in the corpus case `case` with value classes, and its findings
    /// there and on the cone itself.
    fn entity_cone(case: &str) -> [(usize, Vec<String>); 2] {
        let ts = corpus(case);
        let request = ent(&ts, "Request");
        let target = Target::Entity(request);
        let caps = Caps::new(usize::MAX, usize::MAX).without_views();
        let cone = ts.target_cone(target);
        [ClassCut::Every, ClassCut::Off].map(|cut| {
            let caps = caps.with_class_cut(cut);
            let run = (ts.reduced_cone(&cone, [ts.target_seed(target)], caps)).run(caps);
            let e = run.system.local_entity(ts.entity(request).key);
            (run.states.len(), super::named_findings(&run, e))
        })
    }

    /// `classes_entity_cone` has each kind of finding: a value no state holds, an instance
    /// stuck, a use case that never runs, and an arm never taken.
    #[test]
    fn an_entity_cone_with_value_classes_finds_what_the_cone_finds() {
        let [(few, mine), (many, theirs)] = entity_cone("classes_entity_cone");
        assert_eq!(mine, theirs);
        assert!(few < many, "{few} states, the cone {many}");
        for found in ["held=false", "stuck=Some", "runs=false", " never"] {
            assert!(mine.iter().any(|f| f.contains(found)), "{found}: {mine:?}");
        }
    }

    #[test]
    fn a_column_only_literal_atoms_read_keeps_one_value_per_class() {
        let ts = corpus("classes_choice_lumped");
        let classes = ts
            .value_classes(ClassCut::Every)
            .expect("the channel lumps");
        let lumped: Vec<_> = (classes.lumped.iter())
            .map(|l| (ts.var_name(l.var), l.values, l.classes))
            .collect();
        assert_eq!(lumped, [("channel".to_string(), 6, 2)]);
        let caps = Caps::new(usize::MAX, usize::MAX);
        let (whole, lumps) = (ts.clone().run(caps), classes.system.run(caps));
        assert_eq!(violated(&whole), violated(&lumps));
        assert!(lumps.states.len() < whole.states.len());
    }

    #[test]
    fn a_column_another_column_or_a_guarded_choice_reads_keeps_every_value() {
        for case in ["classes_two_columns_differ", "classes_guarded_choice"] {
            assert!(
                corpus(case).value_classes(ClassCut::Every).is_none(),
                "{case} lumps a column"
            );
        }
    }

    /// A zone's `columns`, which `Price` picks, and what a ride asked for in the zone copies of them.
    fn rides(zone: &str, ride: &str, lines: &str) -> TransitionSystem {
        let src = format!(
            r#"
entity Zone "Zone" {{ id: Int @pk {zone} }}
entity Ride "Ride" {{ id: Int @pk status: Enum(open, done) @default(open) @end(done) {ride} }}
relate(Ride, Zone, N:1)
usecase Open "Open"
usecase Ask "Ask"
usecase Close "Close"
creates(Open, Zone)
creates(Ask, Ride)
transitions(Close, Ride.status, open -> done)
{lines}"#
        );
        crate::lifecycle::tests::system_from(&src, Bounds::STATES)
    }

    /// The columns `cut` lumps, each with its classes and values, once the classes are shown to
    /// break the rules the whole system breaks, and to have its findings.
    fn lumped(ts: &TransitionSystem, cut: ClassCut) -> Vec<String> {
        let Some(classes) = ts.value_classes(cut) else {
            return Vec::new();
        };
        let caps = Caps::new(usize::MAX, usize::MAX).without_views();
        let (whole, few) = (ts.clone().run(caps), classes.system.run(caps));
        assert_eq!(violated(&whole), violated(&few));
        assert!(few.states.len() < whole.states.len());
        for e in (0..ts.entities.len()).map(crate::lifecycle::types::EntId::at) {
            let of = |run| super::named_findings(run, e);
            assert_eq!(of(&whole), of(&few));
        }
        (classes.lumped.iter())
            .map(|l| {
                let e = ts.var(l.var).kind.entity().expect("a column");
                let column = ts.var_name(l.var);
                format!("{}.{column} {}/{}", ts.entity(e).id, l.classes, l.values)
            })
            .collect()
    }

    /// The rules and the guard read the fee where a copy took it, so the zone's keeps one number
    /// on each side of what they tell apart: 0 to 1, 2 to 3, 4 with 6, and 5.
    #[test]
    fn a_number_keeps_one_value_per_class_of_the_columns_it_is_copied_to() {
        let ts = rides(
            "fee: Int",
            "fee: Int",
            "sets(Ask, Ride.fee == Zone.fee)
chooses(Open, Zone.fee)
condition Cheap \"Cheap\"
holds(Cheap, Ride.fee < 4)
applies_to(Cheap, Close)
forbidden(Ride, status == done, fee >= 4)
forbidden(Ride, status == done, fee > 1)
forbidden(Ride, fee == 5)",
        );
        for cut in [ClassCut::Numbers, ClassCut::Every] {
            assert_eq!(lumped(&ts, cut), ["Zone.fee 4/7"]);
        }
    }

    /// Null is a number to no atom but `== null`, and a `@range` is an atom of the copy's target:
    /// a step that would leave it does not run.
    #[test]
    fn a_null_and_a_range_tell_the_numbers_a_copy_reads_apart() {
        let ts = rides(
            "cap: Int @null rate: Int",
            "cap: Int @null rate: Int @range(2..4)",
            "sets(Ask, Ride.cap == Zone.cap)
sets(Ask, Ride.rate == Zone.rate)
chooses(Open, Zone.cap)
chooses(Open, Zone.rate)
forbidden(Ride, cap == null)
forbidden(Ride, rate == 3)",
        );
        assert_eq!(
            lumped(&ts, ClassCut::Every),
            ["Zone.cap 2/7", "Zone.rate 4/6"]
        );
    }

    /// `check` reads off the states where a column is null, and no rule need ask it.
    #[test]
    fn the_numbers_of_check_keep_null_apart() {
        let lines = "chooses(Open, Zone.cap)\nforbidden(Zone, cap == 3)";
        let ts = rides("cap: Int @null", "", lines);
        assert_eq!(lumped(&ts, ClassCut::Numbers), ["Zone.cap 3/7"]);
        assert_eq!(lumped(&ts, ClassCut::Every), ["Zone.cap 2/7"]);
    }

    /// A sum, an order of two columns and the clock read every number.
    #[test]
    fn a_number_a_sum_or_another_column_reads_keeps_every_value() {
        let ts = rides(
            "fee: Int cap: Int",
            "fee: Int owed: Int tip: Int",
            "sets(Ask, Ride.fee == Zone.fee)
sets(Close, Ride.owed == Ride.owed + Zone.cap)
chooses(Open, Zone.fee)
chooses(Open, Zone.cap)
chooses(Ask, Ride.tip)
forbidden(Ride, fee < tip)",
        );
        assert!(lumped(&ts, ClassCut::Every).is_empty());
    }

    /// Edit moves a request between web and mail, one class, for ever: a step that weak
    /// fairness on Edit counts in the cone, so fax, which Finish needs, need never come. With
    /// the class cut that step stutters, Edit must pick fax, and the property would hold. A
    /// cut that keeps the steps takes the channel only where a creation alone writes it.
    #[test]
    fn a_class_cut_that_keeps_the_steps_keeps_a_fair_leads_to() {
        let ts = corpus("classes_fair_edit");
        let holds = |ts: &TransitionSystem| {
            let run = ts.clone().run(Caps::new(usize::MAX, usize::MAX));
            let verdict = run.decide_liveness(0, Fairness::Plain).expect("a lasso");
            matches!(verdict, PropertyVerdict::Holds)
        };
        let every = ts.value_classes(ClassCut::Every).expect("web and mail");
        assert!(!holds(&ts) && holds(&every.system));
        assert!(ts.value_classes(ClassCut::KeepingSteps).is_none());
        let created = corpus("classes_choice_lumped");
        assert!(created.value_classes(ClassCut::KeepingSteps).is_some());
    }

    #[test]
    fn an_after_assert_can_still_lump_a_column_it_only_reads() {
        let ts = crate::lifecycle::tests::system_from(
            r#"
variation Color "Color" {
  red
  blue
  green
}
entity Item "Item" { id: Int @pk color: Color label: Color }
usecase Make "Make"
usecase Pick "Pick"
creates(Make, Item)
sets(Pick, Item.color == red)
after(Pick).assert(Item.label == green)
"#,
            Bounds::STATES,
        );
        let classes = ts
            .value_classes(ClassCut::Every)
            .expect("red and blue labels lump");
        assert_eq!(classes.lumped.len(), 1);
        assert_eq!(ts.var_name(classes.lumped[0].var), "label");
        assert_eq!(classes.lumped[0].classes, 2);
        let run = classes.system.run(Caps::for_instances(1));
        assert!(run
            .diags
            .iter()
            .any(|d| matches!(d.diag, StateDiag::AfterAssertViolated { .. })));
    }

    /// The cone of a safety run that stops once every check fails is rewritten and reduced
    /// under that run's caps: the reduction's runs of the gate's sub-lifecycle check nothing,
    /// so they must not take the stop (`bfs_on` asserts so in a debug or `shadow` build).
    #[test]
    fn a_cone_reduced_under_caps_that_stop_at_every_violation_reduces() {
        let ts = corpus("classes_reduced_cone");
        let target = (ts.targets().into_iter())
            .find(|t| matches!(t, crate::lifecycle::Target::Invariant(_)))
            .expect("the rule");
        let cone = ts.target_cone(target);
        let caps = Caps::new(usize::MAX, usize::MAX).until_all_violated();
        let classes = (ts.value_classes_cone(&cone, [ts.target_seed(target)], caps))
            .expect("the channel lumps");
        assert!(classes.system.reduction().is_some(), "the gate is reduced");
        let ran = classes.system.run(caps);
        assert!(violated(&ran).is_empty());
    }
}
