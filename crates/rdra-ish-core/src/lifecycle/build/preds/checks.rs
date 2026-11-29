//! Column expressions (`@check`, logical `@derived`) as predicates, and the invariants they give.

use crate::lifecycle::build::naming::is_driven;
use crate::lifecycle::build::Builder;
use crate::lifecycle::types::{
    At, CmpOp, InvText, Invariant, ModelRef, Pred, Premise, Site, Term, Value,
};
use crate::model::{
    CheckExpr, CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr, EffectValue, EntityKey,
};

/// What a comparison of a logical `@derived` column `d` with values gives where `d` is true,
/// where it is false, and where it is null: `Some(holds)`, or `None` for unknown.
type Outcomes = [Option<bool>; 3];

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
                if let Some((inner, outcomes)) = self.derived_cmp(ek, prop) {
                    return self.derived_passes(ek, at, inner, outcomes, polarity, site);
                }
                let cmp = self.cmp_atom(ek, at, prop, site);
                let cmp = if polarity {
                    cmp
                } else {
                    Pred::Not(Box::new(cmp))
                };
                let mut unknown = self.null_operands(ek, at, prop);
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

    /// `d op v` over a logical `@derived` column `d` and values (`d == true`, `d != false`,
    /// `d in (true, present)`, `d == null`): `d`'s expression, and what the comparison gives
    /// where `d` is true, false, and null. `in` is the `or` of its equalities, `!=` and
    /// `not in` their negation: a Bool value is unknown on a null `d`, `null` holds there and
    /// `present` fails there, as for a column with a variable. `passes` reads the comparison
    /// through `d`'s expression, at most twice, which a chain of such columns repeats per link.
    fn derived_cmp(
        &self,
        ek: EntityKey,
        prop: &ComparisonProp,
    ) -> Option<(&'m CheckExpr, Outcomes)> {
        if is_driven(self.model, ek, prop) {
            return None;
        }
        let Some(DerivedExpr::Logical(inner)) = self.derived(ek, &prop.lhs_column) else {
            return None;
        };
        let values: &[EffectValue] = match &prop.rhs {
            CmpRhs::Value(v) => std::slice::from_ref(v),
            CmpRhs::Values(vs) => vs,
            CmpRhs::Column(_) | CmpRhs::IntLit(_) | CmpRhs::Now => return None,
        };
        if !values.iter().all(|v| {
            matches!(
                v,
                EffectValue::Bool(_) | EffectValue::Null | EffectValue::Present
            )
        }) {
            return None;
        }
        let negated = match prop.op {
            CmpOpModel::Eq | CmpOpModel::In => false,
            CmpOpModel::Ne | CmpOpModel::NotIn => true,
            CmpOpModel::Lt | CmpOpModel::Gt | CmpOpModel::Le | CmpOpModel::Ge => return None,
        };
        let present = values.contains(&EffectValue::Present);
        let on = |b: bool| Some(present || values.contains(&EffectValue::Bool(b)));
        let on_null = if values.contains(&EffectValue::Null) {
            Some(true)
        } else if values.iter().any(|v| matches!(v, EffectValue::Bool(_))) {
            None
        } else {
            Some(false)
        };
        let outcomes = [on(true), on(false), on_null].map(|o| o.map(|holds| holds != negated));
        Some((inner, outcomes))
    }

    /// `passes` for a comparison `derived_cmp` reads: `d` takes none of the values where the
    /// comparison is `not polarity`. `d` is not true where `passes(inner, false)` holds, not
    /// false where `passes(inner, true)` does, and null where both do.
    fn derived_passes(
        &mut self,
        ek: EntityKey,
        at: At,
        inner: &CheckExpr,
        outcomes: Outcomes,
        polarity: bool,
        site: &Site,
    ) -> Pred {
        let not = |p: Pred| Pred::Not(Box::new(p));
        let fails = outcomes.map(|o| o == Some(!polarity));
        match fails {
            [false, false, false] => Pred::True,
            [true, true, true] => Pred::False,
            // Not true.
            [true, false, false] => self.passes(ek, at, inner, false, site),
            // Not false.
            [false, true, false] => self.passes(ek, at, inner, true, site),
            // Null.
            [true, true, false] => Pred::And(vec![
                self.passes(ek, at, inner, true, site),
                self.passes(ek, at, inner, false, site),
            ]),
            // False.
            [true, false, true] => not(self.passes(ek, at, inner, true, site)),
            // True.
            [false, true, true] => not(self.passes(ek, at, inner, false, site)),
            // Not null.
            [false, false, true] => not(Pred::And(vec![
                self.passes(ek, at, inner, true, site),
                self.passes(ek, at, inner, false, site),
            ])),
        }
    }

    /// Whether `expr` can be neither true nor false: some comparison in it has a nullable
    /// operand, or is unknown on a null logical `@derived` column whose expression can be.
    /// Analysis rejects a cycle among derived columns, so this ends.
    fn may_be_unknown(&self, ek: EntityKey, at: At, expr: &CheckExpr) -> bool {
        expr.comparisons()
            .iter()
            .any(|prop| match self.derived_cmp(ek, prop) {
                Some((inner, [.., on_null])) => {
                    on_null.is_none() && self.may_be_unknown(ek, at, inner)
                }
                None => !self.null_operands(ek, at, prop).is_empty(),
            })
    }

    /// `operand = null` for each nullable operand of an undriven comparison: a nullable Int, or
    /// a nullable column (of any type) compared with another column. A logical `@derived`
    /// operand compared with values is `derived_cmp`'s; compared with a column it is the error
    /// `UnsupportedComparison`.
    fn null_operands(&self, ek: EntityKey, at: At, prop: &ComparisonProp) -> Vec<Pred> {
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
            .filter_map(|column| match self.slot(ek, column, at)? {
                (term, domain) if domain.has_null() => {
                    Some(Pred::Cmp(term, CmpOp::Eq, Term::Lit(Value::NULL)))
                }
                _ => None,
            })
            .collect()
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
