//! Value classes of create-chosen columns (rule Q1 of the reduction plan, 2026-12-07). A
//! column `c` is lumpable when
//!
//! - (W) every write of it is a `Choose` without `.when` and without numbers, a literal
//!   `Assign`, or a delete's reset, and it starts at base;
//! - (R) every read of it, in every guard, rule, premise, after-assert and goal of the system,
//!   is a literal atom on one slot: `c = lit`, `c != lit` or `c in (lits)`; and
//! - (S) no step checked by an after-assert writes it.
//!
//! Two values of a lumpable column are equivalent when every atom on it gives them the same
//! truth value. The rewritten system keeps, in each `Choose` of the column, one value per class
//! the choice offers, base when it offers base. Relating two states that agree outside the
//! lumpable columns and hold equivalent values in them is a strong bisimulation that keeps
//! each step's action and binding, and the rewritten system is a sub-system of the original
//! with the same initial states (`Lump.bisim` and `Lump.sub` in
//! proofs/lean/RdraIsh/Lump.lean). By (S), matching final steps of an after-assert either
//! both stutter or both change the state. So the rewrite reaches the same verdict on every rule and
//! after-assert, its counterexamples are runs of the original, and it reaches at most the
//! states the original reaches.
//!
//! The rewrite changes the count a cone prints, so `verify` runs it only on a safety cone
//! that no other route decides (decision A1), and the cone's line says so
//! (docs/cli-reference.md, "Value classes"). An entity cone prints no count, so `verify` runs
//! it on its value classes wherever the symbolic engine's cost guard leaves it to explicit BFS
//! (`TransitionSystem::entity_classes`; decision of 2026-12-23). A column read by anything that is not such an
//! atom, slot against slot (`@unique`, a copy, `sets(UC, E.c == F.src)`), an order, or a
//! property, is left alone.

use std::collections::{BTreeMap, BTreeSet};

use super::cone::{Cone, Seed};
use super::explore::Caps;
use super::types::{CmpOp, Domain, Effect, EntId, Pred, Rhs, Start, Term, VarId, VarKind};
use super::{EngineStop, OverWork};
use super::{QuotientCache, Target, TransitionSystem};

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

/// For one atom on one slot of `var`: the values under which it holds, by value index.
type Truth = Vec<bool>;

/// What the reads of a system say of each var: the atoms that read it, or that something
/// other than a literal atom reads it.
#[derive(Default)]
struct Reads {
    atoms: BTreeMap<VarId, BTreeSet<Truth>>,
    opaque: BTreeSet<VarId>,
}

impl Reads {
    /// Every read `pred` makes: an atom's truth per value, or the var as opaque.
    fn walk(&mut self, ts: &TransitionSystem, pred: &Pred) {
        match pred {
            Pred::True | Pred::False => {}
            Pred::Cmp(..) | Pred::In(..) => match atom(ts, pred) {
                Some((var, truth)) => {
                    self.atoms.entry(var).or_default().insert(truth);
                }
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
            Pred::And(parts) | Pred::Or(parts) => parts.iter().for_each(|p| self.walk(ts, p)),
        }
    }

    /// Whether `walk` saw a read of `var`, through an atom or otherwise.
    fn seen(&self, var: VarId) -> bool {
        self.atoms.contains_key(&var) || self.opaque.contains(&var)
    }
}

/// The one slot a literal atom reads and the values of it under which it holds: `slot = lit`,
/// `slot != lit` (either side), or `slot in (lits)`. `None` for any other comparison.
fn atom(ts: &TransitionSystem, pred: &Pred) -> Option<(VarId, Truth)> {
    let n = ts.var_domain_size(pred_slot(pred)?);
    match pred {
        Pred::Cmp(a, op @ (CmpOp::Eq | CmpOp::Ne), b) => {
            let (var, lit) = match (a, b) {
                (Term::Slot { var, .. }, Term::Lit(v)) | (Term::Lit(v), Term::Slot { var, .. }) => {
                    (*var, usize::from(v.0))
                }
                _ => return None,
            };
            let eq = *op == CmpOp::Eq;
            Some((var, (0..n).map(|x| (x == lit) == eq).collect()))
        }
        Pred::In(Term::Slot { var, .. }, values) => {
            let lits: Option<Vec<usize>> = (values.iter())
                .map(|t| match t {
                    Term::Lit(v) => Some(usize::from(v.0)),
                    _ => None,
                })
                .collect();
            let lits = lits?;
            Some((*var, (0..n).map(|x| lits.contains(&x)).collect()))
        }
        _ => None,
    }
}

/// The var of the first slot a comparison names.
fn pred_slot(pred: &Pred) -> Option<VarId> {
    pred.terms().find_map(|t| match t {
        Term::Slot { var, .. } => Some(*var),
        _ => None,
    })
}

impl TransitionSystem {
    fn var_domain_size(&self, var: VarId) -> usize {
        self.var(var).domain.size(self)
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
                own.walk(self, &g.pred);
            }
            // A var a step reads but no guard term of the action names (an existence that
            // selects a slot, a transition's source, the clock) is read by no atom.
            for v in self.step_reads(a) {
                if !own.seen(v) {
                    own.opaque.insert(v);
                }
            }
            for e in &a.effects {
                if let Effect::Transition { var, .. } = e {
                    own.opaque.insert(*var);
                }
            }
            reads.opaque.extend(own.opaque);
            for (v, atoms) in own.atoms {
                reads.atoms.entry(v).or_default().extend(atoms);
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

    /// Whether (W) holds of `c`: a column of a finite non-Int domain that starts at base,
    /// written only by choices without `.when` or numbers, literal assignments, and the reset
    /// of a delete.
    fn freely_written(&self, c: VarId) -> bool {
        let decl = self.var(c);
        let domain = matches!(
            decl.domain,
            Domain::Enum(_)
                | Domain::NullableEnum(_)
                | Domain::Bool
                | Domain::NullableBool
                | Domain::Nullable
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
            } => *var != c || (numbers.is_none() && values.iter().all(|v| v.conds.is_empty())),
            Effect::Assign { var, rhs, .. } => *var != c || matches!(rhs, Rhs::Lit(_)),
            Effect::Create { .. } | Effect::Delete { .. } | Effect::Tick => true,
        })
    }

    /// The lumpable columns, each with the atoms that read it.
    fn lumpable(&self) -> BTreeMap<VarId, BTreeSet<Truth>> {
        let mut reads = self.class_reads();
        self.var_ids()
            .filter(|c| !reads.opaque.contains(c) && self.freely_written(*c))
            .map(|c| (c, reads.atoms.remove(&c).unwrap_or_default()))
            .collect()
    }

    /// This system with each lumpable column's choices cut to one value per class of values no
    /// atom tells apart, base standing for its class where a choice offers it. `None` when the
    /// cut drops no choice value, so that the rewritten system would be this one.
    pub fn value_classes(&self) -> Option<ValueClasses> {
        let mut out = self.clone();
        let mut lumped = Vec::new();
        for (c, atoms) in self.lumpable() {
            let n = self.var_domain_size(c);
            let sig = |v: usize| -> Vec<bool> { atoms.iter().map(|t| t[v]).collect() };
            let classes = (0..n).map(sig).collect::<BTreeSet<_>>().len();
            if classes == n {
                continue;
            }
            let base = usize::from(self.var(c).base.0);
            let mut dropped = 0;
            for e in out.actions.iter_mut().flat_map(|a| &mut a.effects) {
                let Effect::Choose { var, values, .. } = e else {
                    continue;
                };
                if *var != c {
                    continue;
                }
                let mut seen: BTreeSet<Vec<bool>> = BTreeSet::new();
                if values.iter().any(|v| usize::from(v.value.0) == base) {
                    seen.insert(sig(base));
                }
                let before = values.len();
                values.retain(|v| {
                    let x = usize::from(v.value.0);
                    x == base || seen.insert(sig(x))
                });
                dropped += before - values.len();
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
        if lumped.is_empty() {
            return None;
        }
        // The move generator's plans read the choices. The semantic reference stays the
        // original's: a replay checks each step of a counterexample against it, so a trace of
        // the rewritten system is held to be a run of the original (`Lump.sub`).
        out.layout();
        Some(ValueClasses {
            system: out,
            lumped,
        })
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
        let mut classes = sys.value_classes()?;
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

    /// `cone` with value classes, for `shared`, the entity targets its run answers, reduced
    /// under `caps` as `reduced_cone_in` reduces it. The state-model findings of its complete run are the
    /// cone's: each reads which values a slot holds, which actions and arms a step takes, a
    /// self-loop included, or whether a path leaves a value, and a strong bisimulation that
    /// keeps each step's action and binding keeps all three on a column that is not cut.
    ///
    /// `None` when the rewrite drops no choice value, and when more than the findings is read of
    /// the run: view patterns (`Caps::views`), or the system and its count, printed for TLC
    /// (`Caps::cell_budget`). `None` too when it cuts a column of a state model of a target,
    /// which the language does not write today: `chooses` takes a variation column only
    /// (`ChoosesNotVariation`), and no state model is on one.
    pub(super) fn entity_classes(
        &self,
        cone: &Cone,
        shared: &[Target],
        caps: Caps,
        cache: &QuotientCache,
    ) -> Option<TransitionSystem> {
        if caps.views || caps.cell_budget {
            return None;
        }
        let entities = shared
            .iter()
            .map(|t| match t {
                Target::Entity(e) => Some(*e),
                _ => None,
            })
            .collect::<Option<Vec<EntId>>>()?;
        let (sys, seeds) = self.cone_system(cone, shared.iter().map(|t| self.target_seed(*t)));
        let classes = sys.value_classes()?;
        let cut = |e: &EntId| {
            (sys.state_model_values(sys.local_entity(self.entity(*e).key))
                .iter())
            .any(|(var, _)| classes.lumped.iter().any(|l| l.var == *var))
        };
        if entities.iter().any(cut) {
            return None;
        }
        if std::env::var_os("RDRA_ISH_NO_REDUCE").is_some() {
            return Some(classes.system);
        }
        Some(classes.system.reduced_in(&seeds, caps, cache).0)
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

/// The `shadow` twin of the rewrite (`TransitionSystem::value_classes_cone`): `run`, a plain
/// run of the cone's own system that ended before any cap, against a run of the cone with
/// value classes under the same caps. Both violate the same checks, both end the same way,
/// and a complete run of the rewritten cone holds at most as many states as the cone's
/// (`Lump.bisim`, `Lump.sub`). The twin is the cone itself, which the rewrite is held to on
/// every cone it changes and whose run ended; it is counted as `value_classes`.
#[cfg(feature = "shadow")]
impl TransitionSystem {
    pub fn value_classes_twin(
        &self,
        cone: &Cone,
        seeds: impl IntoIterator<Item = Seed>,
        caps: Option<Caps>,
        run: &super::ComponentRun,
    ) {
        use super::diag::StateDiag;
        use super::explore::RunEnd;
        use crate::shadow::{compared, skipped, Skip, Twin};

        // A run decided from the symbolic set stores no states to hold the twin's to.
        if run.end() == RunEnd::Capped || run.decided_from_set() {
            return;
        }
        // A run the entity pass shares runs to the end with every check, under no caps the
        // caller keeps: the rewritten cone is reduced and run likewise.
        let caps = caps.unwrap_or(Caps {
            views: false,
            ..Caps::new(usize::MAX, super::MOST_STATES)
        });
        let Some(classes) = self.value_classes_cone(cone, seeds, caps) else {
            return;
        };
        let lumped: Vec<String> = (classes.lumped.iter())
            .map(|l| classes.system.var_name(l.var))
            .collect();
        // No memory limit and no state cap: the rewritten cone reaches at most what the cone
        // reached, so a run of it that stops says the rewrite added states.
        let ran = (classes.system).run(Caps {
            memory: None,
            deadline: None,
            states: usize::MAX,
            ..caps
        });
        if ran.end() == RunEnd::Capped {
            skipped(Twin::ValueClasses, Skip::Stopped);
            return;
        }
        let violated = |r: &super::ComponentRun| -> BTreeSet<String> {
            (r.diags.iter())
                .filter(|d| {
                    matches!(
                        d.diag,
                        StateDiag::ConstraintViolated { .. }
                            | StateDiag::AfterAssertViolated { .. }
                    )
                })
                .map(|d| d.diag.name(&[]))
                .collect()
        };
        let names = || {
            (run.system.entities.iter())
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>()
        };
        let (mine, theirs) = (violated(&ran), violated(run));
        assert!(
            mine == theirs && ran.end() == run.end(),
            "shadow: value_classes: the cone over {:?} with value classes of {lumped:?} violates {mine:?} and ends {:?}; the cone violates {theirs:?} and ends {:?}",
            names(),
            ran.end(),
            run.end(),
        );
        // Counts compare in one form: both reduced, or both plain. The reduction of the
        // rewritten cone may fall back where the cone's did not, or the other way.
        let same_form = ran.system.reduction().is_some() == run.system.reduction().is_some();
        assert!(
            run.end() != RunEnd::Complete || !same_form || ran.states.len() <= run.states.len(),
            "shadow: value_classes: the cone over {:?} with value classes of {lumped:?} holds {} states, the cone {}",
            names(),
            ran.states.len(),
            run.states.len(),
        );
        compared(Twin::ValueClasses);
    }

    /// The `shadow` twin of `entity_classes`: the state-model findings of `shared` on `cone` with
    /// its value classes against those of its own system, `own`, both runs to the end.
    /// `run` is the cone's run under `caps`, on either system or decided from the engine's
    /// set, and stands for the side it ran. A cone that ran on its value classes is always
    /// compared. Of the others, which do not rest on the rewrite, a stopped one and one the
    /// engine decided past `SHADOW_CAP` states are not. Counted as `entity_classes`.
    pub(super) fn entity_classes_twin(
        &self,
        cone: &Cone,
        shared: &[Target],
        own: &TransitionSystem,
        caps: Caps,
        run: &super::ComponentRun,
    ) {
        use super::explore::Checks;
        use crate::shadow::{compared, Twin};

        let caps = Caps {
            memory: None,
            deadline: None,
            states: usize::MAX,
            cell_budget: false,
            ..caps
        };
        let on_classes = run.system != *own;
        let small = !run.decided_from_set() || run.state_count() <= SHADOW_CAP;
        if !on_classes && !(run.complete && small) {
            return;
        }
        let Some(system) = self.entity_classes(cone, shared, caps, &QuotientCache::new()) else {
            assert!(!on_classes, "shadow: entity_classes: a run on no classes");
            return;
        };
        let findings = |run: &super::ComponentRun| -> Vec<Vec<String>> {
            (shared.iter())
                .map(|t| {
                    let Target::Entity(e) = t else {
                        unreachable!("an entity cone")
                    };
                    named_findings(run, run.system.local_entity(self.entity(*e).key))
                })
                .collect()
        };
        let fresh = |system: TransitionSystem| findings(&system.run_checking(caps, Checks::none()));
        let (mine, theirs) = match (on_classes, run.decided_from_set()) {
            (true, _) => (findings(run), fresh(own.clone())),
            (false, true) => (fresh(system), fresh(own.clone())),
            (false, false) => (fresh(system), findings(run)),
        };
        assert!(
            mine == theirs,
            "shadow: entity_classes: the cone over {:?} with value classes finds {mine:?}, the cone {theirs:?}",
            (own.entities.iter()).map(|e| e.id.as_str()).collect::<Vec<_>>(),
        );
        compared(Twin::EntityClasses);
    }
}

/// The most states of a cone the engine decided that `entity_classes_twin` runs explicitly.
#[cfg(feature = "shadow")]
const SHADOW_CAP: u128 = 200_000;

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
    use std::collections::BTreeSet;

    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::tests::{corpus_case as corpus, ent};
    use crate::lifecycle::{Bounds, Caps, ComponentRun, QuotientCache, Target};

    /// `Request`'s entity cone in the corpus case `case` with value classes, and its findings
    /// there and on the cone itself.
    fn entity_cone(case: &str) -> Option<[(usize, Vec<String>); 2]> {
        let ts = corpus(case);
        let request = ent(&ts, "Request");
        let target = Target::Entity(request);
        let caps = Caps::new(usize::MAX, usize::MAX)
            .without_views()
            .with_cell_budget(false);
        let cone = ts.target_cone(target);
        let classes = ts.entity_classes(&cone, &[target], caps, &QuotientCache::new())?;
        let own = ts.reduced_cone(&cone, [ts.target_seed(target)], caps);
        Some([classes, own].map(|system| {
            let run = system.run(caps);
            let e = run.system.local_entity(ts.entity(request).key);
            (run.states.len(), super::named_findings(&run, e))
        }))
    }

    /// `classes_entity_cone` has each kind of finding: a value no state holds, an instance
    /// stuck, a use case that never runs, and an arm never taken.
    #[test]
    fn an_entity_cone_with_value_classes_finds_what_the_cone_finds() {
        let [(few, mine), (many, theirs)] =
            entity_cone("classes_entity_cone").expect("the channel lumps");
        assert_eq!(mine, theirs);
        assert!(few < many, "{few} states, the cone {many}");
        for found in ["held=false", "stuck=Some", "runs=false", " never"] {
            assert!(mine.iter().any(|f| f.contains(found)), "{found}: {mine:?}");
        }
    }

    fn violated(run: &ComponentRun) -> BTreeSet<String> {
        (run.diags.iter())
            .filter(|d| matches!(d.diag, StateDiag::ConstraintViolated { .. }))
            .map(|d| d.diag.name(&[]))
            .collect()
    }

    #[test]
    fn a_column_only_literal_atoms_read_keeps_one_value_per_class() {
        let ts = corpus("classes_choice_lumped");
        let classes = ts.value_classes().expect("the channel lumps");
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
        for case in [
            "classes_two_columns_differ",
            "classes_copied_column",
            "classes_guarded_choice",
        ] {
            assert!(
                corpus(case).value_classes().is_none(),
                "{case} lumps a column"
            );
        }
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
        let classes = ts.value_classes().expect("red and blue labels lump");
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
