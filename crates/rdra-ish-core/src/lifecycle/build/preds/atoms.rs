//! Column atoms: a slot read, an equality, a comparison, and a set membership over one entity.

use std::collections::BTreeSet;

use super::{cmp_op, columns_cmp, one_slot_set, present};
use crate::lifecycle::build::naming::is_driven;
use crate::lifecycle::build::Builder;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::types::{
    Arith, ArithOp, At, CmpOp, Domain, Pred, Site, Term, Value, ARITH_MOST,
};
use crate::model::{
    ArithOperand, CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr, Duration, EffectValue,
    EntityKey, FkId, ParentRef,
};

/// Why the lifecycle cannot work out an arithmetic `@derived` column.
enum Unheld {
    /// It reads this key column, whose value no var holds.
    Key(String),
    /// It reads this column, which has no var though it is no key.
    NoVar(String),
    /// Its value can pass `ARITH_MOST`.
    TooLarge,
    /// It holds more than `MOST_OPERATIONS`.
    TooLong,
}

/// The most operations a read of a `@derived` column may hold, each derived column it reads
/// put in as its expression: one that reads another twice doubles them.
const MOST_OPERATIONS: usize = 64;

/// The operation that adds `marks`, or takes them away where they are below 0.
pub(in crate::lifecycle::build) fn added(marks: i64) -> ArithOp {
    match marks < 0 {
        true => ArithOp::Sub,
        false => ArithOp::Add,
    }
}

impl<'m> Builder<'m> {
    /// The marks of the clock that `shift` adds, below 0 for one it takes away.
    pub(in crate::lifecycle::build) fn marks(&self, shift: &Duration) -> i64 {
        let clock = (self.ts.clock.as_ref()).expect("a date that is read has marks");
        clock.of_duration(shift)
    }

    /// The term that reads a column of the row `at`, and its domain: the slot of its var, or
    /// the arithmetic of a `@derived` column over the columns it reads.
    pub(in crate::lifecycle::build) fn slot(
        &self,
        ek: EntityKey,
        column: &str,
        at: At,
    ) -> Option<(Term, Domain)> {
        match self.derived(ek, column) {
            Some(expr @ (DerivedExpr::Arith(_) | DerivedExpr::Moved(_))) => {
                self.calculated(ek, column, expr, at, &mut 0).ok()
            }
            _ => self.var_slot(ek, column, at),
        }
    }

    /// The value of a `@derived` column that is a number, or a date in marks of the clock: `expr`
    /// over the columns it reads, a derived one of them read the same way, and `operations` the
    /// ones built so far. Analysis has rejected a cycle.
    fn calculated(
        &self,
        ek: EntityKey,
        column: &str,
        expr: &DerivedExpr,
        at: At,
        operations: &mut usize,
    ) -> Result<(Term, Domain), Unheld> {
        *operations += 1;
        if *operations > MOST_OPERATIONS {
            return Err(Unheld::TooLong);
        }
        let mut read = |column: &String| {
            if let Some(inner @ (DerivedExpr::Arith(_) | DerivedExpr::Moved(_))) =
                self.derived(ek, column)
            {
                return self.calculated(ek, column, inner, at, operations);
            }
            if self.model.column_fk(ek, column).is_some() {
                return Err(Unheld::Key(column.clone()));
            }
            self.var_slot(ek, column, at)
                .ok_or_else(|| Unheld::NoVar(column.clone()))
        };
        let ints = self.ts.ints.clone();
        let mut operand = |o: &ArithOperand| match o {
            ArithOperand::Int(n) => Ok((Term::Int(*n), Domain::Int(ints.clone()))),
            ArithOperand::Column(c) => read(c),
        };
        let ((lhs, ld), op, (rhs, rd)) = match expr {
            DerivedExpr::Arith(e) => (operand(&e.lhs)?, e.op, operand(&e.rhs)?),
            DerivedExpr::Moved(date) => {
                let marks = self.marks(&date.shift);
                let by = (Term::Int(marks.abs()), Domain::Int(ints.clone()));
                (read(&date.column)?, added(marks), by)
            }
            DerivedExpr::Logical(_) => unreachable!("a condition is no number"),
        };
        let term = Term::Arith(Box::new(Arith {
            column: column.to_string(),
            lhs,
            op,
            rhs,
        }));
        if term.span(self.bounds.int_max).is_none() {
            return Err(Unheld::TooLarge);
        }
        let null = ld.has_null() || rd.has_null();
        Ok((
            term,
            match null {
                true => Domain::NullableInt(ints),
                false => Domain::Int(ints),
            },
        ))
    }

    fn var_slot(&self, ek: EntityKey, column: &str, at: At) -> Option<(Term, Domain)> {
        let e = self.ent_of[&ek];
        let var = *self.col_var.get(&(e, column.to_string()))?;
        Some((
            Term::Slot { var, at },
            self.ts.vars[var.index()].domain.clone(),
        ))
    }

    /// The `@derived` expression of a column, if it has one.
    pub(in crate::lifecycle::build) fn derived(
        &self,
        ek: EntityKey,
        column: &str,
    ) -> Option<&'m DerivedExpr> {
        let model = self.model;
        model.entities[ek]
            .columns
            .iter()
            .find(|c| c.name == column)?
            .derived_expr
            .as_ref()
    }

    /// `slot`, after reporting a read of an arithmetic `@derived` column that cannot be worked
    /// out. A read of any other column of the entity with no var, a key column included, is recorded
    /// for `unread_columns` (claim F4), unless the caller takes it back (`unchanged` of a
    /// column nothing writes): each caller reports what it cannot read (`eq_atom` reads a
    /// key's null through its owner var, `key_eq_atom`, and `unchanged` reads a key through
    /// it before it gets here). A name that is no column was reported by the front end.
    pub(in crate::lifecycle::build) fn read_slot(
        &mut self,
        ek: EntityKey,
        column: &str,
        at: At,
        site: &Site,
    ) -> Option<(Term, Domain)> {
        let derived = self.derived(ek, column);
        if let Some(expr @ (DerivedExpr::Arith(_) | DerivedExpr::Moved(_))) = derived {
            let reason = match self.calculated(ek, column, expr, at, &mut 0) {
                Ok(found) => return Some(found),
                Err(Unheld::Key(key)) => {
                    format!("it reads {key}, a key, whose value the lifecycle does not hold")
                }
                Err(Unheld::TooLarge) => format!(
                    "its value can pass {ARITH_MOST} at this Int range; lower `--int-range-max`"
                ),
                Err(Unheld::TooLong) => format!(
                    "it holds more than {MOST_OPERATIONS} operations once the derived columns it reads are put in"
                ),
                Err(Unheld::NoVar(read)) => {
                    let id = &self.model.entities[ek].id;
                    self.unread.push(format!("{id}.{read}"));
                    return None;
                }
            };
            self.derived_read(ek, column, reason, site);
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

    /// `DerivedColumnRead` for `column`, an arithmetic `@derived` one.
    pub(in crate::lifecycle::build) fn derived_read(
        &mut self,
        ek: EntityKey,
        column: &str,
        reason: String,
        site: &Site,
    ) {
        let diag = StateDiag::DerivedColumnRead {
            column: format!("{}.{column}", self.model.entities[ek].id),
            reason,
            site: site.clone(),
        };
        self.diag(vec![ek], diag);
    }

    /// `term`, a number read by `slot`, is null: it, or an operand of its arithmetic, is.
    pub(super) fn is_null(&self, term: &Term) -> Pred {
        let mut nulls: Vec<Pred> = (present(&self.ts, term).into_iter())
            .map(|p| match p {
                Pred::Cmp(t, _, null) => Pred::Cmp(t, CmpOp::Eq, null),
                other => unreachable!("a slot is present when {other:?}"),
            })
            .collect();
        match nulls.len() {
            0 => Pred::False,
            1 => nulls.remove(0),
            _ => Pred::Or(nulls),
        }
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
        let calculated = self.derived(ek, column).is_some();
        if let (false, EffectValue::Int(n)) = (calculated, value) {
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
            (Domain::Int(_) | Domain::NullableInt(_), EffectValue::Int(n)) => {
                let n = match calculated {
                    true => self.int_term(*n, &term, ek, site),
                    false => Term::Int(*n),
                };
                Pred::Cmp(term, CmpOp::Eq, n)
            }
            // A non-null column is always present (language reference, "Null").
            (Domain::Int(_) | Domain::Enum(_) | Domain::Bool, EffectValue::Present) => Pred::True,
            (Domain::NullableInt(_), EffectValue::Null) => self.is_null(&term),
            (Domain::NullableInt(_), EffectValue::Present) => match present(&self.ts, &term) {
                mut one if one.len() == 1 => one.remove(0),
                all => Pred::And(all),
            },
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
        if let Some(DerivedExpr::Arith(_) | DerivedExpr::Moved(_)) = self.derived(ek, column) {
            return self.read_slot(ek, column, at, site).map(|(term, _)| term);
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

    /// The literal `n`, compared with `read`: `IntLiteralOutOfBounds` when it is no number `read`
    /// can be in this Int range.
    pub(super) fn int_term(&mut self, n: i64, read: &Term, ek: EntityKey, site: &Site) -> Term {
        let (least, most) = read.span(self.bounds.int_max).unwrap_or((0, 0));
        if !(least..=most).contains(&n) {
            self.past(n, least..=most, site, ek);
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
        match &prop.rhs {
            CmpRhs::Values(_) => unreachable!("a set is read above"),
            CmpRhs::Value(v) => return self.value_atom(ek, at, &prop.lhs_column, op, v, site),
            CmpRhs::Column(c) if matches!(op, CmpOp::Eq | CmpOp::Ne) => {
                return self.columns_eq(ek, at, &prop.lhs_column, op, c, site, what);
            }
            CmpRhs::Column(_) | CmpRhs::IntLit(_) | CmpRhs::Now => {}
        }
        let Some(lhs) = self.numeric_term(ek, &prop.lhs_column, at, site, &what) else {
            return Pred::False;
        };
        let rhs = match &prop.rhs {
            CmpRhs::Column(c) => self.numeric_term(ek, c, at, site, &what),
            CmpRhs::IntLit(n) => Some(self.int_term(*n, &lhs, ek, site)),
            _ => Some(Term::Now),
        };
        rhs.map_or(Pred::False, |rhs| Pred::Cmp(lhs, op, rhs))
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
            (Some(l), Some(r)) if l.1.compares_with(&r.1) => columns_cmp(&self.ts, l, op, r),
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
            Domain::Int(_) | Domain::NullableInt(_) | Domain::Instance { .. } => return false,
        }
        let listed: BTreeSet<Value> = values
            .iter()
            .filter_map(|v| match v {
                Term::Lit(v) => Some(*v),
                Term::Int(n) => domain.of_number(*n),
                _ => None,
            })
            .collect();
        listed.len() == domain.size(&self.ts)
    }
}
