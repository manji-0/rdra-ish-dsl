//! The checks of a model `L` that its refinement of `H` decides, so that `verify` on `L` need
//! not check them itself (docs/theory/refinement.md, "Checks verify leaves to the
//! refinement").
//!
//! A check of `L` is *the same* as a check of `H` when it is, as built, `H`'s check with each
//! name of `H` replaced by the name of `L` the mapping reads it from: each var of `H` by the var
//! of `L` it reads (`Pair::source`, so a column by the column `.maps` names, never by its name),
//! each entity of `H` by the entity of `L` its rows are read from. Then the check of `L` at a
//! state `s` is the check of `H` at `π(s)`, slot for slot (Lean:
//! `Deep/RefinesSkip.lean::ruleHolds_ren` and the property lemmas there). Only these forms are
//! compared, each in full:
//!
//! - a state rule of one entity (`forbidden`, `required`, `invariant`, `exclusive`): the same
//!   kind, binders, body and premises. Its holding of `L` is `H`'s read through `π` (R2);
//! - a temporal property with no `.fair(...)`: the same binders, link, form and operands, the
//!   columns of `unchanged` included. `always` holds of `L` by R2, `stable` and `unchanged` by
//!   R3, `precedes` by R4a, `eventually` and `leads_to` under `WF_vars(Next)` by R15′.
//!
//! An `after` assertion is never the same: it reads the rows its step binds, and the
//! refinement matches a step of `L` with a step of `H` by its image, not by those rows. A rule
//! the keys add, a rule over two entities, a `@check`, a quantifier and a `can_reach` are not
//! compared, and are checked on `L` as before.

use super::refines::{LiveForm, Pair, Transfer};
use super::types::{EntId, InvKind, Invariant, Ltl, Pred, Premise, Property, Term, VarId, VarKind};
use super::TransitionSystem;

/// Which result carries `H`'s verdict on a check of this form to `L`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A state rule: R2.
    Rule,
    /// `always`: R2.
    Always,
    /// `stable` or `unchanged`: R3.
    Step,
    /// `precedes`: R4a.
    Precedes,
    /// `eventually` or `leads_to`, under `WF_vars(Next)`: R15′.
    Live,
}

impl Form {
    /// The result of docs/theory/refinement.md that carries it.
    pub fn result(self) -> &'static str {
        match self {
            Form::Rule | Form::Always => "R2",
            Form::Step => "R3",
            Form::Precedes => "R4a",
            Form::Live => "R15′",
        }
    }
}

/// A check of `L` that is, read through the mapping, a check of `H`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Same {
    /// Its name in `L`.
    pub low: String,
    /// The name of the check of `H` it is.
    pub high: String,
    pub form: Form,
}

/// Why `Pair::same_checks` compares nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCompared {
    /// The system `verify` built of `L` is not the one the pair built: their vars or entities
    /// differ, so the vars the mapping names are not the same vars.
    OtherSystem,
    /// An entity of `H` has another number of slots than the entity of `L` it is read from, or
    /// is not read from that entity's existence.
    Slots,
}

/// The kinds of state rule that are compared: a rule over the present rows of one entity.
fn compared(kind: InvKind) -> bool {
    matches!(
        kind,
        InvKind::Forbidden | InvKind::Invariant | InvKind::Required | InvKind::Exclusive
    )
}

/// A comparison by column name, not by the var the mapping reads: a planted fault of the
/// consistency check (`refines_same_by_name`), which a column mapped to another column of `H`
/// must catch.
fn planted_by_name() -> bool {
    crate::lifecycle::planted::dropped("refines_same_by_name")
}

/// `H`'s names replaced by `L`'s, as the mapping reads them.
struct Rename<'a> {
    pair: &'a Pair,
}

impl Rename<'_> {
    fn var(&self, hv: VarId) -> VarId {
        let (l, h) = (&self.pair.low, &self.pair.high);
        if planted_by_name() {
            if let VarKind::Column { entity, column, .. } = &h.var(hv).kind {
                let le = self.pair.entity_of[entity.index()];
                let by_name = l.var_ids().find(|v| {
                    matches!(&l.var(*v).kind, VarKind::Column { entity: e, column: c, .. }
                        if *e == le && c == column)
                });
                if let Some(v) = by_name {
                    return v;
                }
            }
        }
        self.pair.source_of(hv)
    }

    fn ent(&self, he: EntId) -> EntId {
        self.pair.entity_of[he.index()]
    }

    fn term(&self, t: &Term) -> Term {
        t.map_leaves(&mut |t| match t {
            Term::Slot { var, at } => Term::Slot {
                var: self.var(*var),
                at: *at,
            },
            other => other.clone(),
        })
    }

    fn pred(&self, p: &Pred) -> Pred {
        match p {
            Pred::True => Pred::True,
            Pred::False => Pred::False,
            Pred::Cmp(a, op, b) => Pred::Cmp(self.term(a), *op, self.term(b)),
            Pred::In(t, ts) => Pred::In(self.term(t), ts.iter().map(|t| self.term(t)).collect()),
            Pred::Not(x) => Pred::Not(Box::new(self.pred(x))),
            Pred::And(xs) => Pred::And(xs.iter().map(|x| self.pred(x)).collect()),
            Pred::Or(xs) => Pred::Or(xs.iter().map(|x| self.pred(x)).collect()),
            Pred::Forall { entity, body } => Pred::Forall {
                entity: self.ent(*entity),
                body: Box::new(self.pred(body)),
            },
            Pred::Exists { entity, body } => Pred::Exists {
                entity: self.ent(*entity),
                body: Box::new(self.pred(body)),
            },
            Pred::Count {
                entity,
                body,
                op,
                n,
            } => Pred::Count {
                entity: self.ent(*entity),
                body: Box::new(self.pred(body)),
                op: *op,
                n: *n,
            },
            Pred::Total(t) => t.map(self.ent(t.entity), |p| self.pred(p), |t| self.term(t)),
        }
    }

    fn binders(&self, bs: &[EntId]) -> Vec<EntId> {
        bs.iter().map(|e| self.ent(*e)).collect()
    }

    /// `l` is `h` renamed: the same kind, binders, body and premises.
    fn same_rule(&self, l: &Invariant, h: &Invariant) -> bool {
        let premises =
            |ps: &[Premise]| -> Vec<Pred> { ps.iter().map(|p| p.pred.clone()).collect() };
        let renamed: Vec<Pred> = h.premises.iter().map(|p| self.pred(&p.pred)).collect();
        compared(h.text.kind())
            && l.text.kind() == h.text.kind()
            && l.binders.len() == 1
            && l.binders == self.binders(&h.binders)
            && l.body == self.pred(&h.body)
            && premises(&l.premises) == renamed
    }

    /// `l` is `h` renamed: the same binders, link, form and operands, and neither has a
    /// `.fair(...)`.
    fn same_property(&self, l: &Property, h: &Property) -> bool {
        l.fair.is_empty()
            && h.fair.is_empty()
            && l.binders == self.binders(&h.binders)
            && l.link == self.pred(&h.link)
            && l.formula == h.formula.map(|p| self.pred(p), |t| self.term(t))
    }
}

impl Pair {
    /// The checks of `ts`, the system of `L` that `verify` built at the pair's bounds, that are
    /// checks of `H` read through the mapping (the module's doc); `rules` picks the state rules
    /// to compare, by index into `ts.invariants()`. A name of `L` several rules share is the
    /// same as a name of `H` when each of them is one of its rules.
    pub fn same_checks(
        &self,
        ts: &TransitionSystem,
        rules: impl Fn(usize) -> bool,
    ) -> Result<Vec<Same>, NotCompared> {
        let (l, h) = (&self.low, &self.high);
        if ts.vars() != l.vars() || ts.entities() != l.entities() {
            return Err(NotCompared::OtherSystem);
        }
        let read_whole = h.entity_ids().all(|he| {
            let le = self.entity_of[he.index()];
            h.slots(he) == l.slots(le) && self.source_of(h.entity(he).exists) == l.entity(le).exists
        });
        if !read_whole {
            return Err(NotCompared::Slots);
        }
        let r = Rename { pair: self };
        let mut out: Vec<Same> = Vec::new();
        let lows = ts.invariants();
        for (i, inv) in lows.iter().enumerate() {
            if !rules(i) || out.iter().any(|s| s.low == inv.name) {
                continue;
            }
            let named: Vec<&Invariant> = (lows.iter().enumerate())
                .filter(|(k, x)| x.name == inv.name && rules(*k))
                .map(|(_, x)| x)
                .collect();
            // Every rule of `L` of the name, each one of the rules of `H` of one name.
            let high = h.invariants().iter().find(|hi| r.same_rule(inv, hi));
            let Some(high) = high else {
                continue;
            };
            let all = named.iter().all(|x| {
                (h.invariants().iter()).any(|hi| hi.name == high.name && r.same_rule(x, hi))
            });
            if all && named.len() == lows.iter().filter(|x| x.name == inv.name).count() {
                out.push(Same {
                    low: inv.name.clone(),
                    high: high.name.clone(),
                    form: Form::Rule,
                });
            }
        }
        for p in ts.properties() {
            let Some(high) = h.properties().iter().find(|hp| r.same_property(p, hp)) else {
                continue;
            };
            let form = match p.formula {
                Ltl::Always(_) => Form::Always,
                Ltl::Stable(_) | Ltl::Unchanged { .. } => Form::Step,
                Ltl::Precedes(..) => Form::Precedes,
                Ltl::Eventually(_) | Ltl::LeadsTo(..) => Form::Live,
            };
            out.push(Same {
                low: p.name.clone(),
                high: high.name.clone(),
                form,
            });
        }
        Ok(out)
    }
}

/// The checks of `same` that `t`, the transfer of `H`'s verdicts, decides: a rule or a safety
/// property of `H` that holds there, with the refinement; a liveness property of `H` that holds
/// under `WF_vars(Next)` and transfers under `L`'s `WF_vars(Next)` (R15′, not R14′, which says
/// less than `verify` decides).
pub fn decided<'s>(same: &'s [Same], t: &Transfer) -> Vec<&'s Same> {
    (same.iter())
        .filter(|s| match s.form {
            Form::Rule => t
                .transferred()
                .any(|c| c.name == s.high && c.after.is_none()),
            Form::Always | Form::Step | Form::Precedes => {
                t.props_transferred().any(|c| c.name == s.high)
            }
            Form::Live => t
                .live_transferred()
                .any(|(c, f)| c.name == s.high && f == LiveForm::WfNext),
        })
        .collect()
}
