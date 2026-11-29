//! Column expressions (`@check`, logical `@derived`) as predicates, and the invariants they give.

use crate::lifecycle::build::naming::is_driven;
use crate::lifecycle::build::Builder;
use crate::lifecycle::types::{
    At, CmpOp, InvText, Invariant, ModelRef, Pred, Premise, Site, Term, Value,
};
use crate::model::{
    CheckExpr, CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr, EffectValue, EntityKey,
};

/// An operand that leaves a comparison unknown where it is null.
enum Unknown<'m> {
    /// `slot = null` for a nullable column with a variable.
    Null(Pred),
    /// A logical `@derived` column, null where its expression is neither true nor false.
    Derived(&'m CheckExpr),
}

impl<'m> Builder<'m> {
    /// `expr` as every rule reads a comparison: two-valued, so a null operand satisfies no
    /// comparison but `!=`, and `col == null` admits it.
    fn check_expr(&mut self, ek: EntityKey, at: At, expr: &CheckExpr, site: &Site) -> Pred {
        match expr {
            CheckExpr::Cmp(prop) => self.cmp_atom(ek, at, prop, site),
            CheckExpr::Not(inner) => Pred::Not(Box::new(self.check_expr(ek, at, inner, site))),
            CheckExpr::And(a, b) | CheckExpr::Or(a, b) => {
                let parts = vec![
                    self.check_expr(ek, at, a, site),
                    self.check_expr(ek, at, b, site),
                ];
                if matches!(expr, CheckExpr::And(..)) {
                    Pred::And(parts)
                } else {
                    Pred::Or(parts)
                }
            }
        }
    }

    /// `expr` under SQL semantics, where a comparison over a null operand is unknown, for a
    /// logical `@derived` column, whose value is then neither true nor false.
    /// `passes(expr, true)` holds unless `expr` is false; `passes(expr, false)` holds unless
    /// it is true. Without a nullable operand they are `expr` and `not expr`.
    fn passes(
        &mut self,
        ek: EntityKey,
        at: At,
        expr: &CheckExpr,
        polarity: bool,
        site: &Site,
    ) -> Pred {
        match expr {
            CheckExpr::Cmp(prop) => {
                if let Some((inner, on_true, on_false)) = self.derived_bool_cmp(ek, prop) {
                    return self.derived_passes(ek, at, inner, (on_true, on_false), polarity, site);
                }
                let cmp = self.cmp_atom(ek, at, prop, site);
                let cmp = if polarity {
                    cmp
                } else {
                    Pred::Not(Box::new(cmp))
                };
                let mut unknown = self.null_operands(ek, at, prop, site);
                if unknown.is_empty() {
                    return cmp;
                }
                unknown.push(cmp);
                Pred::Or(unknown)
            }
            CheckExpr::Not(inner) => self.passes(ek, at, inner, !polarity, site),
            CheckExpr::And(a, b) | CheckExpr::Or(a, b) => {
                let parts = vec![
                    self.passes(ek, at, a, polarity, site),
                    self.passes(ek, at, b, polarity, site),
                ];
                if matches!(expr, CheckExpr::And(..)) == polarity {
                    Pred::And(parts)
                } else {
                    Pred::Or(parts)
                }
            }
        }
    }

    /// `d op v` over a logical `@derived` column `d` and Bool values only (`d == true`,
    /// `d != false`, `d in (true)`): `d`'s expression, and whether the comparison holds where
    /// `d` is true and where it is false. It is unknown where `d` is null, so its three values
    /// follow `d`'s, and `passes` reads it through `d`'s expression without first building
    /// `d == null`: a chain of such columns then grows linearly, not by a factor per link.
    fn derived_bool_cmp(
        &self,
        ek: EntityKey,
        prop: &ComparisonProp,
    ) -> Option<(&'m CheckExpr, bool, bool)> {
        if is_driven(self.model, ek, prop) {
            return None;
        }
        let Some(DerivedExpr::Logical(inner)) = self.derived(ek, &prop.lhs_column) else {
            return None;
        };
        let bool_of = |v: &EffectValue| match v {
            EffectValue::Bool(b) => Some(*b),
            _ => None,
        };
        let values: Vec<bool> = match &prop.rhs {
            CmpRhs::Value(v) => vec![bool_of(v)?],
            CmpRhs::Values(vs) => vs.iter().map(bool_of).collect::<Option<_>>()?,
            CmpRhs::Column(_) | CmpRhs::IntLit(_) | CmpRhs::Now => return None,
        };
        let listed_holds = match prop.op {
            CmpOpModel::Eq | CmpOpModel::In => true,
            CmpOpModel::Ne | CmpOpModel::NotIn => false,
            CmpOpModel::Lt | CmpOpModel::Gt | CmpOpModel::Le | CmpOpModel::Ge => return None,
        };
        Some((
            inner,
            values.contains(&true) == listed_holds,
            values.contains(&false) == listed_holds,
        ))
    }

    /// `passes` for a comparison `derived_bool_cmp` reads, which holds where `d` is true
    /// (`on.0`) and where it is false (`on.1`): it fails where `d` takes a value it does not
    /// hold on (for `polarity`) or does hold on (for `not polarity`), and never where `d` is
    /// null. `d` is not true where `passes(inner, false)` holds, and not false where
    /// `passes(inner, true)` does.
    fn derived_passes(
        &mut self,
        ek: EntityKey,
        at: At,
        inner: &CheckExpr,
        on: (bool, bool),
        polarity: bool,
        site: &Site,
    ) -> Pred {
        let mut parts = Vec::new();
        if on.0 != polarity {
            parts.push(self.passes(ek, at, inner, false, site));
        }
        if on.1 != polarity {
            parts.push(self.passes(ek, at, inner, true, site));
        }
        match parts.len() {
            0 => Pred::True,
            1 => parts.remove(0),
            _ => Pred::And(parts),
        }
    }

    /// The operands of an undriven comparison that leave it unknown where they are null: a
    /// nullable Int, a nullable column (of any type) compared with another column, or a
    /// logical `@derived` column read by a comparison `derived_bool_cmp` does not take.
    fn unknown_operands(&self, ek: EntityKey, at: At, prop: &ComparisonProp) -> Vec<Unknown<'m>> {
        if is_driven(self.model, ek, prop) {
            return Vec::new();
        }
        // A value (`k == red`, `f in (true)`, `qty in (1, 2)`) meets no null, as an integer
        // literal does; `n == null` / `n == present` ask about null itself, so null is no
        // unknown there. `in` is the `or` of its equalities (#374): a list with a value is
        // unknown on a null operand unless it lists `null`, which holds there.
        let value = |v: &EffectValue| !v.is_nullable_axis();
        let rhs = match &prop.rhs {
            CmpRhs::Column(c) => Some(c.as_str()),
            CmpRhs::IntLit(_) | CmpRhs::Now => None,
            CmpRhs::Value(v) if value(v) => None,
            CmpRhs::Values(vs) if vs.iter().any(value) && !vs.contains(&EffectValue::Null) => None,
            CmpRhs::Value(_) | CmpRhs::Values(_) => return Vec::new(),
        };
        std::iter::once(prop.lhs_column.as_str())
            .chain(rhs)
            .filter_map(|column| {
                if let Some(DerivedExpr::Logical(inner)) = self.derived(ek, column) {
                    return Some(Unknown::Derived(inner));
                }
                match self.slot(ek, column, at)? {
                    (term, domain) if domain.has_null() => Some(Unknown::Null(Pred::Cmp(
                        term,
                        CmpOp::Eq,
                        Term::Lit(Value::NULL),
                    ))),
                    _ => None,
                }
            })
            .collect()
    }

    /// Whether `expr` can be neither true nor false: some comparison in it has a nullable
    /// operand, or reads a logical `@derived` column whose expression can be. Analysis
    /// rejects a cycle among derived columns, so this ends.
    fn may_be_unknown(&self, ek: EntityKey, at: At, expr: &CheckExpr) -> bool {
        expr.comparisons().iter().any(|prop| {
            if let Some((inner, ..)) = self.derived_bool_cmp(ek, prop) {
                return self.may_be_unknown(ek, at, inner);
            }
            self.unknown_operands(ek, at, prop)
                .iter()
                .any(|operand| match operand {
                    Unknown::Null(_) => true,
                    Unknown::Derived(inner) => self.may_be_unknown(ek, at, inner),
                })
        })
    }

    /// `operand = null` for each operand of an undriven comparison that leaves it unknown
    /// (`unknown_operands`); for a logical `@derived` operand, its expression read as
    /// `== null`, so null passes through a chain of derived columns as inlining them would.
    fn null_operands(
        &mut self,
        ek: EntityKey,
        at: At,
        prop: &ComparisonProp,
        site: &Site,
    ) -> Vec<Pred> {
        let operands = self.unknown_operands(ek, at, prop);
        let mut out = Vec::new();
        for operand in operands {
            match operand {
                Unknown::Null(pred) => out.push(pred),
                Unknown::Derived(inner) if self.may_be_unknown(ek, at, inner) => {
                    out.push(self.derived_eq(ek, at, inner, &EffectValue::Null, site));
                }
                Unknown::Derived(_) => {}
            }
        }
        out
    }

    /// A logical `@derived` column read as `column == value`: its expression, substituted.
    pub(super) fn derived_eq(
        &mut self,
        ek: EntityKey,
        at: At,
        expr: &CheckExpr,
        value: &EffectValue,
        site: &Site,
    ) -> Pred {
        let not = |p: Pred| Pred::Not(Box::new(p));
        let nullable = self.may_be_unknown(ek, at, expr);
        match value {
            EffectValue::Bool(b) if !nullable => self.passes(ek, at, expr, *b, site),
            EffectValue::Bool(true) => not(self.passes(ek, at, expr, false, site)),
            EffectValue::Bool(false) => not(self.passes(ek, at, expr, true, site)),
            // Neither true nor false: a null operand left it unknown.
            EffectValue::Null => Pred::And(vec![
                self.passes(ek, at, expr, true, site),
                self.passes(ek, at, expr, false, site),
            ]),
            EffectValue::Present => not(Pred::And(vec![
                self.passes(ek, at, expr, true, site),
                self.passes(ek, at, expr, false, site),
            ])),
            _ => Pred::False,
        }
    }

    /// `Check_{entity}_{column}_{i}` per `@check`: every present slot satisfies the expression.
    pub(super) fn column_checks(&mut self) {
        let model = self.model;
        for (ek, entity) in &model.entities {
            for col in &entity.columns {
                for (i, check) in col.check_constraints.iter().enumerate() {
                    let fact = ModelRef::Column {
                        entity: ek,
                        column: col.name.clone(),
                    };
                    let site = Site::new(fact, &check.site);
                    let body = self.check_expr(ek, At::Bound(0), &check.expr, &site);
                    self.ts.invariants.push(Invariant {
                        name: format!("Check_{}_{}_{i}", entity.id, col.name),
                        binders: vec![self.ent_of[&ek]],
                        body,
                        premises: vec![Premise::rows()],
                        text: InvText::Check(check.expr.display()),
                        label: None,
                        site,
                    });
                }
            }
        }
    }
}
