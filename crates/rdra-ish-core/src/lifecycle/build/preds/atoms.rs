//! Column atoms: a slot read, an equality, a comparison, and a set membership over one entity.

use std::collections::BTreeSet;

use super::{cmp_op, columns_cmp, one_slot_set};
use crate::lifecycle::build::naming::is_driven;
use crate::lifecycle::build::Builder;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{At, CmpOp, Domain, Pred, Site, Term, Value};
use crate::model::{
    CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr, EffectValue, EntityKey, FkId, ParentRef,
};

impl<'m> Builder<'m> {
    pub(super) fn slot(&self, ek: EntityKey, column: &str, at: At) -> Option<(Term, Domain)> {
        let e = self.ent_of[&ek];
        let var = *self.col_var.get(&(e, column.to_string()))?;
        Some((
            Term::Slot { var, at },
            self.ts.vars[var.index()].domain.clone(),
        ))
    }

    /// The `@derived` expression of a column, if it has one.
    pub(super) fn derived(&self, ek: EntityKey, column: &str) -> Option<&'m DerivedExpr> {
        let model = self.model;
        model.entities[ek]
            .columns
            .iter()
            .find(|c| c.name == column)?
            .derived_expr
            .as_ref()
    }

    /// `slot`, after reporting a read of an arithmetic `@derived` column, which has no var. A
    /// read of any other column of the entity with no var, a key column included, is recorded
    /// for `unread_columns` (claim F4), unless the caller takes it back (`unchanged` of a
    /// column nothing writes): each caller reports what it cannot read (`eq_atom` reads a
    /// key's null through its owner var, `key_eq_atom`, and `unchanged` reads a key through
    /// it before it gets here). A name that is no column was reported by the front end.
    pub(super) fn read_slot(
        &mut self,
        ek: EntityKey,
        column: &str,
        at: At,
        site: &Site,
    ) -> Option<(Term, Domain)> {
        if let Some(DerivedExpr::Arith(_)) = self.derived(ek, column) {
            let column = format!("{}.{column}", self.model.entities[ek].id);
            let site = site.clone();
            self.diag(vec![ek], StateDiag::DerivedColumnRead { column, site });
            return None;
        }
        let found = self.slot(ek, column, at);
        let model = self.model;
        let plain = model.entities[ek]
            .columns
            .iter()
            .any(|c| c.name == column && c.derived_expr.is_none());
        if found.is_none() && plain {
            self.unread
                .push(format!("{}.{column}", model.entities[ek].id));
        }
        found
    }

    /// `column == value` on one entity slot.
    pub(super) fn eq_atom(
        &mut self,
        ek: EntityKey,
        at: At,
        column: &str,
        value: &EffectValue,
        site: &Site,
    ) -> Pred {
        if let Some(DerivedExpr::Logical(expr)) = self.derived(ek, column) {
            return self.derived_eq(ek, at, expr, value, site);
        }
        if let EffectValue::Int(n) = value {
            if !(0..=i64::from(self.bounds.int_max)).contains(n) {
                self.out_of_bounds(*n, site, ek);
            }
        }
        if let Some((fk, _)) = self.model.column_fk(ek, column) {
            return self.key_eq_atom(ek, at, column, fk, value, site);
        }
        let Some((term, domain)) = self.read_slot(ek, column, at, site) else {
            // Not a state var: a non-null column is always present and never null.
            return match value {
                EffectValue::Present => Pred::True,
                _ => Pred::False,
            };
        };
        let lit = |v: Value| Pred::Cmp(term.clone(), CmpOp::Eq, Term::Lit(v));
        match (&domain, value) {
            (Domain::Enum(_) | Domain::NullableEnum(_), EffectValue::EnumVariant(s)) => {
                domain.of_name(s).map_or(Pred::False, lit)
            }
            (Domain::Bool | Domain::NullableBool, EffectValue::Bool(b)) => lit(domain.of_bool(*b)),
            (Domain::NullableEnum(_) | Domain::NullableBool, EffectValue::Null) => lit(Value::NULL),
            (Domain::NullableEnum(_) | Domain::NullableBool, EffectValue::Present) => {
                Pred::Cmp(term, CmpOp::Ne, Term::Lit(Value::NULL))
            }
            (Domain::Nullable, EffectValue::Null) => lit(Value::NULL),
            (Domain::Nullable, EffectValue::Present | EffectValue::Int(_)) => lit(Value::PRESENT),
            (Domain::Int | Domain::NullableInt, EffectValue::Int(n)) => {
                Pred::Cmp(term, CmpOp::Eq, Term::Int(*n))
            }
            // A non-null column is always present (language reference, "Null").
            (Domain::Int | Domain::Enum(_) | Domain::Bool, EffectValue::Present) => Pred::True,
            (Domain::NullableInt, EffectValue::Null) => lit(Value::NULL),
            (Domain::NullableInt, EffectValue::Present) => {
                Pred::Cmp(term, CmpOp::Ne, Term::Lit(Value::NULL))
            }
            _ => Pred::False,
        }
    }

    /// `column == value` on a key column (one a relate's `.key(..)` adopts), which has no var:
    /// the relate's owner var holds the link, and the key is null exactly where an optional
    /// owner is unlinked; a mandatory owner always links. Only null and presence are read
    /// that way. The key's value is the parent's key, which no var holds, so a comparison
    /// with a value is `UnsupportedComparison` (claim F4), as is a key whose parent has no
    /// state.
    fn key_eq_atom(
        &mut self,
        ek: EntityKey,
        at: At,
        column: &str,
        fk: FkId,
        value: &EffectValue,
        site: &Site,
    ) -> Pred {
        let owner = self.owner_var(fk);
        if let (EffectValue::Null | EffectValue::Present, Some(var)) = (value, owner) {
            let unlinked = match self.ts.vars[var.index()].domain {
                Domain::Instance { optional: true, .. } => {
                    Pred::Cmp(Term::Slot { var, at }, CmpOp::Eq, Term::Lit(Value::NULL))
                }
                _ => Pred::False,
            };
            return match (value, unlinked) {
                (EffectValue::Null, unlinked) => unlinked,
                (_, Pred::False) => Pred::True,
                (_, unlinked) => Pred::Not(Box::new(unlinked)),
            };
        }
        let model = self.model;
        let reason = if owner.is_none() {
            let parent = &model.entities[model.foreign_key(fk).parent].id;
            format!("{column} is a key to {parent}, which has no lifecycle state")
        } else {
            format!("{column} is a relate's key: compare it with null or present only, or read the parent through the relate")
        };
        self.diag(
            vec![ek],
            StateDiag::UnsupportedComparison {
                comparison: format!("{}.{column} == {}", model.entities[ek].id, value.literal()),
                reason,
                site: site.clone(),
            },
        );
        Pred::False
    }

    /// `UnsupportedComparison`, and true, when both sides of a comparison are one column of one
    /// row: the comparison then holds always or never (`==` and `!=` apart from null), and says
    /// nothing of a second row or an earlier value, which its author may have meant.
    pub(super) fn compares_with_itself(
        &mut self,
        lhs: (EntityKey, &str, At),
        rhs: (EntityKey, &str, At),
        what: &str,
        site: &Site,
    ) -> bool {
        if lhs != rhs {
            return false;
        }
        let (ek, column, _) = lhs;
        let entity = &self.model.entities[ek].id;
        let diag = StateDiag::UnsupportedComparison {
            comparison: what.to_string(),
            reason: format!("both sides are {entity}.{column} of the same row, so the comparison says nothing; compare it with another column or a value (`{column} == present` or `!= null` asks whether a `@null` column is set)"),
            site: site.clone(),
        };
        self.diag(vec![ek], diag);
        true
    }

    /// `lhs == rhs` or `lhs != rhs` between two keys to one parent, or a key and the parent
    /// column it names (`SemanticModel::key_comparison`): whether both name one row, read off
    /// the owner vars. An unlinked key is null and equals nothing. `None` for an ordered
    /// comparison, for other columns, and for a parent with no state.
    pub(super) fn keys_cmp(
        &self,
        lhs: (EntityKey, &str, At),
        op: CmpOp,
        rhs: (EntityKey, &str, At),
    ) -> Option<Pred> {
        if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            return None;
        }
        let (l, r) = (self.model).key_comparison((lhs.0, lhs.1), (rhs.0, rhs.1))?;
        let mut same = Vec::new();
        let mut term = |parent: ParentRef, at: At| {
            let ParentRef::Key(fk) = parent else {
                return Some(Term::Index(at));
            };
            let var = self.owner_var(fk)?;
            let slot = Term::Slot { var, at };
            if let Domain::Instance { optional: true, .. } = self.ts.vars[var.index()].domain {
                same.push(Pred::Cmp(slot.clone(), CmpOp::Ne, Term::Lit(Value::NULL)));
            }
            Some(slot)
        };
        let (l, r) = (term(l, lhs.2)?, term(r, rhs.2)?);
        if same.is_empty() {
            return Some(Pred::Cmp(l, op, r));
        }
        same.push(Pred::Cmp(l, CmpOp::Eq, r));
        Some(match op {
            CmpOp::Eq => Pred::And(same),
            _ => Pred::Not(Box::new(Pred::And(same))),
        })
    }

    pub(super) fn numeric_term(
        &mut self,
        ek: EntityKey,
        column: &str,
        at: At,
        site: &Site,
        what: &str,
    ) -> Option<Term> {
        if let Some(DerivedExpr::Arith(_)) = self.derived(ek, column) {
            self.read_slot(ek, column, at, site);
            return None;
        }
        match self.slot(ek, column, at) {
            Some((term, domain)) if domain.is_numeric() => Some(term),
            _ => {
                self.diag(
                    vec![ek],
                    StateDiag::UnsupportedComparison {
                        comparison: what.to_string(),
                        reason: format!("{column} is not an Int-typed column"),
                        site: site.clone(),
                    },
                );
                None
            }
        }
    }

    pub(super) fn int_term(&mut self, n: i64, ek: EntityKey, site: &Site) -> Term {
        if !(0..=i64::from(self.bounds.int_max)).contains(&n) {
            self.out_of_bounds(n, site, ek);
        }
        Term::Int(n)
    }

    /// A local comparison: the proposition var when a `drives(.., cmp, bool)` names it,
    /// otherwise the comparison itself over the bounded Int domain.
    pub(super) fn cmp_atom(
        &mut self,
        ek: EntityKey,
        at: At,
        prop: &ComparisonProp,
        site: &Site,
    ) -> Pred {
        let e = self.ent_of[&ek];
        if let CmpRhs::Column(c) = &prop.rhs {
            let lhs = (ek, prop.lhs_column.as_str(), at);
            if self.compares_with_itself(lhs, (ek, c, at), &prop.display(), site) {
                return Pred::False;
            }
        }
        if is_driven(self.model, ek, prop) {
            let var = self.prop_var[&(e, prop.axis_key())];
            return Pred::Cmp(Term::Slot { var, at }, CmpOp::Eq, Term::Lit(Value::TRUE));
        }
        if let CmpRhs::Values(values) = &prop.rhs {
            return self.member_atom(ek, at, &prop.lhs_column, prop.op, values, site);
        }
        let what = prop.display();
        let op = cmp_op(prop.op);
        let rhs = match &prop.rhs {
            CmpRhs::Values(_) => unreachable!("a set is read above"),
            CmpRhs::Value(v) => return self.value_atom(ek, at, &prop.lhs_column, op, v, site),
            CmpRhs::Column(c) if matches!(op, CmpOp::Eq | CmpOp::Ne) => {
                return self.columns_eq(ek, at, &prop.lhs_column, op, c, site, what);
            }
            CmpRhs::Column(c) => match self.numeric_term(ek, c, at, site, &what) {
                Some(t) => t,
                None => return Pred::False,
            },
            CmpRhs::IntLit(n) => self.int_term(*n, ek, site),
            CmpRhs::Now => Term::Now,
        };
        match self.numeric_term(ek, &prop.lhs_column, at, site, &what) {
            Some(lhs) => Pred::Cmp(lhs, op, rhs),
            None => Pred::False,
        }
    }

    /// `lhs == rhs` / `lhs != rhs` over two columns of one entity: both Int-typed, or of one
    /// domain apart from null, as two Enum columns with the same values are. A null operand
    /// equals nothing.
    #[allow(clippy::too_many_arguments)]
    fn columns_eq(
        &mut self,
        ek: EntityKey,
        at: At,
        lhs: &str,
        op: CmpOp,
        rhs: &str,
        site: &Site,
        what: String,
    ) -> Pred {
        if let Some(keys) = self.keys_cmp((ek, lhs, at), op, (ek, rhs, at)) {
            return keys;
        }
        let l = self.read_slot(ek, lhs, at, site);
        let r = self.read_slot(ek, rhs, at, site);
        match (l, r) {
            (Some(l), Some(r)) if l.1.compares_with(&r.1) => columns_cmp(l, op, r),
            _ => {
                self.diag(
                    vec![ek],
                    StateDiag::UnsupportedComparison {
                        comparison: what,
                        reason: "operands are not both Int-typed or of one domain".to_string(),
                        site: site.clone(),
                    },
                );
                Pred::False
            }
        }
    }

    /// `column == value`, or its negation for `!=`.
    pub(super) fn value_atom(
        &mut self,
        ek: EntityKey,
        at: At,
        column: &str,
        op: CmpOp,
        value: &EffectValue,
        site: &Site,
    ) -> Pred {
        let eq = self.eq_atom(ek, at, column, value, site);
        if op == CmpOp::Ne {
            Pred::Not(Box::new(eq))
        } else {
            eq
        }
    }

    /// `column in (values)`: some `column == value` holds; its negation for `not in`. When
    /// each equality is one slot against one value, the set is one `Pred::In`.
    pub(super) fn member_atom(
        &mut self,
        ek: EntityKey,
        at: At,
        column: &str,
        op: CmpOpModel,
        values: &[EffectValue],
        site: &Site,
    ) -> Pred {
        let eqs: Vec<Pred> = values
            .iter()
            .map(|v| self.eq_atom(ek, at, column, v, site))
            .collect();
        let any = match one_slot_set(&eqs) {
            Some(set) if self.lists_whole_domain(&set) => Pred::True,
            Some(set) => set,
            None => Pred::Or(eqs),
        };
        match (op, any) {
            (CmpOpModel::NotIn, Pred::True) => Pred::False,
            (CmpOpModel::NotIn, any) => Pred::Not(Box::new(any)),
            (_, any) => any,
        }
    }

    /// `t in (v, ..)` names every value of the slot's domain. A slot always holds one of them,
    /// present, created, or deleted at base, so the set holds wherever it is read and no
    /// cone needs the column for it (`.none(Child.status in (<every value>))` says "no child").
    /// Only a domain the model fixes counts: an Int's values and an owner's slots are as many
    /// as the bounds say, and the proof (`verify --prove`) has no bound, so listing every Int
    /// up to `int_max` is no tautology there (#425).
    fn lists_whole_domain(&self, set: &Pred) -> bool {
        let Pred::In(Term::Slot { var, .. }, values) = set else {
            return false;
        };
        let domain = &self.ts.vars[var.index()].domain;
        match domain {
            Domain::Existence
            | Domain::Enum(_)
            | Domain::NullableEnum(_)
            | Domain::Bool
            | Domain::NullableBool
            | Domain::Nullable => {}
            Domain::Int | Domain::NullableInt | Domain::Instance { .. } => return false,
        }
        let listed: BTreeSet<Value> = values
            .iter()
            .filter_map(|v| match v {
                Term::Lit(v) => Some(*v),
                Term::Int(n) => domain.of_number(*n, &self.bounds),
                _ => None,
            })
            .collect();
        listed.len() == domain.size(&self.ts)
    }
}
