//! The hypotheses of Theorem A18, checked once per group against the classes it lets move
//! (claim A18 of docs/theory/claims.md, C17 of docs/design/certificate-plan.md). Written from
//! docs/theory/cones.md's list of (G1)–(G4) and (G6) as the proof reads them, and from
//! `proofs/lean/RdraIsh/SymActions.lean`'s `Hyp`, not from `breaks.rs`: it shares no helper
//! with the scan. It is a twin of the scan in its result only, and in one direction: every
//! class that moves must meet every clause. The scan may leave out more (`JointTooLarge`,
//! `Reduced`, `Observed`, a row id read on its own in `unchanged`), which only makes the
//! clauses easier.
//!
//! - (G1) A term naming rows of a class that moves (`Term::Index`, an owner) is compared only
//!   by `=` or `≠`, and only with a term naming rows of the same class, or, for an optional
//!   owner, with `null`; it appears in no `In`. Read on every guard, invariant, premise,
//!   `after` assertion, property predicate and `can_reach` predicate.
//! - (G2) An owner whose parent's class moves is written only from a parameter of that class
//!   or `null`, and chosen only over every row; no owner `Transition` names rows of a class
//!   that moves; a data column is not written from the slot of a parameter whose class moves.
//! - (G3) An identity start couples its child's class with its parent's (or neither moves),
//!   and the owner of a pre-existing row that starts at its base names no row of a class that
//!   moves.
//! - (G4) A creation writes every owner of the created row whose base names a row of a class
//!   that moves.
//! - (G6) No guard reads, before the step, an owner on a `New` parameter whose parent's class
//!   moves. Outside guards (G6) is the evaluators' presence gates, which no syntax shows.

use std::fmt;

use crate::lifecycle::types::{
    At, Birth, CmpOp, Domain, Effect, EntId, Param, ParamRole, Pred, Rhs, Start, Term, Value,
    VarId, VarKind,
};
use crate::lifecycle::TransitionSystem;

use super::Group;

/// A hypothesis of Theorem A18.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clause {
    G1,
    G2,
    G3,
    G4,
    G6,
}

/// A clause a class that moves fails, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpecFault {
    pub(crate) clause: Clause,
    pub(crate) what: String,
}

impl fmt::Display for SpecFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({:?}) {}", self.clause, self.what)
    }
}

struct Spec<'a> {
    ts: &'a TransitionSystem,
    g: &'a Group,
    out: Vec<SpecFault>,
}

/// Each clause of (G1)–(G4) and (G6) that `g`, as it lets classes move, fails on `ts`.
pub(crate) fn faults(ts: &TransitionSystem, g: &Group) -> Vec<SpecFault> {
    let mut spec = Spec {
        ts,
        g,
        out: Vec::new(),
    };
    for a in ts.actions() {
        for guard in &a.guards {
            let at = format!("a guard of {}", a.name);
            spec.g1(&guard.pred, &a.params, &mut Vec::new(), &at);
            spec.g6(&guard.pred, &a.params, &at);
        }
        for eff in &a.effects {
            spec.g2(eff, &a.params, &a.name);
        }
        spec.g4(&a.params, &a.effects, &a.name);
    }
    for inv in ts.invariants() {
        let at = format!("invariant {}", inv.name);
        let premises = inv.premises.iter().map(|p| &p.pred);
        for p in std::iter::once(&inv.body).chain(premises) {
            spec.g1(p, &[], &mut inv.binders.clone(), &at);
        }
    }
    for a in ts.after_asserts() {
        for step in &a.steps {
            let params = &ts.actions()[step.act.index()].params;
            let at = format!("after assertion {}", a.name);
            spec.g1(&step.post, params, &mut step.binders.clone(), &at);
        }
    }
    for p in ts.properties() {
        for pred in p.preds() {
            let at = format!("property {}", p.name);
            spec.g1(pred, &[], &mut p.binders.clone(), &at);
        }
    }
    for r in ts.reach_properties() {
        for pred in r.preds() {
            let at = format!("can_reach {}", r.name);
            spec.g1(pred, &[], &mut r.binders.clone(), &at);
        }
    }
    spec.g3();
    spec.out
}

impl Spec<'_> {
    fn fault(&mut self, clause: Clause, what: String) {
        self.out.push(SpecFault { clause, what });
    }

    fn moves(&self, e: EntId) -> bool {
        self.g.moves(e)
    }

    fn class(&self, e: EntId) -> usize {
        self.g.class_of[e.index()]
    }

    /// The parent of an owner var and whether value 0 is `null`; `None` for any other var.
    fn owner(&self, var: VarId) -> Option<(EntId, bool)> {
        match (&self.ts.var(var).kind, &self.ts.var(var).domain) {
            (VarKind::Owner { parent, .. }, Domain::Instance { optional, .. }) => {
                Some((*parent, *optional))
            }
            _ => None,
        }
    }

    /// The entity whose rows `t` names, when its class moves, and whether `t` is an optional
    /// owner.
    fn moving_row(&self, t: &Term, params: &[Param], bound: &[EntId]) -> Option<(EntId, bool)> {
        let named = match t {
            Term::Index(At::Param(p) | At::Next(p)) => {
                params.get(usize::from(*p)).map(|q| (q.entity, false))
            }
            Term::Index(At::Bound(b)) => bound.get(usize::from(*b)).map(|e| (*e, false)),
            Term::Slot { var, .. } => self.owner(*var),
            Term::Lit(_) | Term::Int(_) | Term::Now => None,
        };
        named.filter(|(e, _)| self.moves(*e))
    }

    fn g1(&mut self, p: &Pred, params: &[Param], bound: &mut Vec<EntId>, at: &str) {
        match p {
            Pred::True | Pred::False => {}
            Pred::Cmp(x, op, y) => {
                let (rx, ry) = (
                    self.moving_row(x, params, bound),
                    self.moving_row(y, params, bound),
                );
                if rx.is_none() && ry.is_none() {
                    return;
                }
                let eq = matches!(op, CmpOp::Eq | CmpOp::Ne);
                let null = |r: Option<(EntId, bool)>, other: &Term| {
                    r.is_some_and(|(_, optional)| optional) && *other == Term::Lit(Value::NULL)
                };
                let same = match (rx, ry) {
                    (Some((a, _)), Some((b, _))) => self.class(a) == self.class(b),
                    _ => false,
                };
                if !(eq && (same || null(rx, y) || null(ry, x))) {
                    self.fault(
                        Clause::G1,
                        format!("{at} compares a row of a class that moves by {op:?} with another value"),
                    );
                }
            }
            Pred::In(x, ys) => {
                if std::iter::once(x)
                    .chain(ys)
                    .any(|t| self.moving_row(t, params, bound).is_some())
                {
                    self.fault(
                        Clause::G1,
                        format!("{at} lists a row of a class that moves in an In"),
                    );
                }
            }
            Pred::Not(q) => self.g1(q, params, bound, at),
            Pred::And(qs) | Pred::Or(qs) => {
                for q in qs {
                    self.g1(q, params, bound, at);
                }
            }
            Pred::Forall { entity, body }
            | Pred::Exists { entity, body }
            | Pred::Count { entity, body, .. } => {
                bound.push(*entity);
                self.g1(body, params, bound, at);
                bound.pop();
            }
        }
    }

    fn g6(&mut self, p: &Pred, params: &[Param], at: &str) {
        for t in p.terms() {
            let Term::Slot {
                var,
                at: At::Param(q),
            } = t
            else {
                continue;
            };
            let new = params
                .get(usize::from(*q))
                .is_some_and(|q| q.role == ParamRole::New);
            if let (true, Some((parent, _))) = (new, self.owner(*var)) {
                if self.moves(parent) {
                    self.fault(
                        Clause::G6,
                        format!(
                            "{at} reads the key {} of the row it creates",
                            self.ts.var_name(*var)
                        ),
                    );
                }
            }
        }
    }

    fn g2(&mut self, eff: &Effect, params: &[Param], action: &str) {
        let ent = |q: &u8| params.get(usize::from(*q)).map(|p| p.entity);
        let bad = match eff {
            Effect::Assign { var, rhs, .. } => match (self.owner(*var), rhs) {
                (Some((parent, optional)), Rhs::Lit(v)) => {
                    self.moves(parent) && !(optional && *v == Value::NULL)
                }
                (Some((parent, _)), Rhs::Param(q)) => match ent(q) {
                    Some(e) => {
                        self.class(e) != self.class(parent) && (self.moves(e) || self.moves(parent))
                    }
                    None => true,
                },
                (None, Rhs::Param(q)) => ent(q).is_none_or(|e| self.moves(e)),
                (None, Rhs::Lit(_)) => false,
            },
            Effect::Choose { var, values, .. } => match self.owner(*var) {
                Some((parent, optional)) if self.moves(parent) => {
                    let rows = self.ts.slots(parent);
                    !(0..rows).all(|k| {
                        let v = Value::at(k + usize::from(optional));
                        values.iter().any(|c| c.value == v)
                    })
                }
                _ => false,
            },
            Effect::Transition { var, .. } => self.owner(*var).is_some_and(|(p, _)| self.moves(p)),
            Effect::Create { .. } | Effect::Delete { .. } | Effect::Tick => false,
        };
        if bad {
            self.fault(
                Clause::G2,
                format!(
                    "{action} writes {} from a value a permutation does not carry",
                    self.written(eff)
                ),
            );
        }
    }

    fn written(&self, eff: &Effect) -> String {
        match eff {
            Effect::Assign { var, .. }
            | Effect::Choose { var, .. }
            | Effect::Transition { var, .. } => self.ts.var_name(*var),
            _ => String::new(),
        }
    }

    fn g3(&mut self) {
        let ts = self.ts;
        for v in ts.var_ids() {
            let d = ts.var(v);
            let VarKind::Owner { child, parent, .. } = &d.kind else {
                continue;
            };
            let optional = matches!(d.domain, Domain::Instance { optional: true, .. });
            let bad = match d.start {
                Start::Any => false,
                Start::Identity => {
                    self.class(*child) != self.class(*parent)
                        && (self.moves(*child) || self.moves(*parent))
                }
                Start::Base => {
                    ts.entity(*child).birth == Birth::PreExisting
                        && !(optional && d.base == Value::NULL)
                        && self.moves(*parent)
                }
            };
            if bad {
                self.fault(
                    Clause::G3,
                    format!(
                        "the start of {} pins a row of a class that moves",
                        ts.var_name(v)
                    ),
                );
            }
        }
    }

    fn g4(&mut self, params: &[Param], effects: &[Effect], action: &str) {
        let ts = self.ts;
        for eff in effects {
            let Effect::Create { param } = eff else {
                continue;
            };
            let Some(created) = params.get(usize::from(*param)) else {
                continue;
            };
            for &o in &ts.entity(created.entity).owners {
                let Some((parent, optional)) = self.owner(o) else {
                    continue;
                };
                if !self.moves(parent) || (optional && ts.var(o).base == Value::NULL) {
                    continue;
                }
                let writes = effects.iter().any(|e| match e {
                    Effect::Assign {
                        var,
                        param: p,
                        rhs: Rhs::Param(_),
                        ..
                    }
                    | Effect::Choose { var, param: p, .. } => *var == o && p == param,
                    _ => false,
                });
                if !writes {
                    self.fault(
                        Clause::G4,
                        format!(
                            "{action} creates a row and leaves its key {} at its base",
                            ts.var_name(o)
                        ),
                    );
                }
            }
        }
    }
}
