//! Which nullable column makes a `@derived` one null, as SQL reads the expression.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use rdra_ish_core::model::{
    ArithOperand, CheckExpr, CmpOpModel, CmpRhs, DerivedExpr, EffectValue, Entity, ModelColumn,
};

use super::columns_read;

/// The nullable columns an expression may read for the search below, which tries each set of them.
const MOST: usize = 10;

/// The values an expression can have while some columns are null: a set of the three below. A
/// value of another type than Bool is in both `TRUE` and `FALSE`.
type Outcomes = u8;
const TRUE: Outcomes = 1;
const FALSE: Outcomes = 2;
const NULL: Outcomes = 4;
const PRESENT: Outcomes = TRUE | FALSE;

/// Whether a column the database does not compute can hold a null.
type StoredNull<'a> = &'a dyn Fn(&ModelColumn) -> bool;

/// The first nullable column that is null where `expr` can be, or `None` where it never is null.
pub(crate) fn source<'e>(entity: &'e Entity, expr: &'e DerivedExpr) -> Option<&'e str> {
    first(entity, expr, &|c| c.is_nullable)
}

/// Whether the tables take a null in `column`: where the model says so, and where its expression
/// can be null. That is a null of a column that reads the time too, which the writer computes.
pub(super) fn may_be_null(entity: &Entity, column: &ModelColumn) -> bool {
    let expr = column.derived_expr.as_ref();
    column.is_nullable
        || expr.is_some_and(|e| first(entity, e, &|c| may_be_null(entity, c)).is_some())
}

fn first<'e>(entity: &'e Entity, expr: &'e DerivedExpr, stored: StoredNull) -> Option<&'e str> {
    let mut read = Vec::new();
    nullable(entity, expr, stored, &mut BTreeSet::new(), &mut read);
    if read.len() > MOST {
        return Some(read[0]);
    }
    let sets = 1..1usize << read.len();
    let mut nulls = sets.map(|set| -> Vec<&'e str> {
        let held = read.iter().enumerate();
        held.filter(|(i, _)| set >> i & 1 == 1)
            .map(|(_, c)| *c)
            .collect()
    });
    let found = nulls.find(|nulls| {
        let outcome = Outcome {
            entity,
            nulls: nulls.clone(),
            derived: RefCell::default(),
        };
        outcome.derived(expr) & NULL != 0
    })?;
    Some(found[0])
}

/// Adds the nullable columns `expr` reads, through the derived columns it reads too, each of which
/// `through` holds once it is read.
fn nullable<'e>(
    entity: &'e Entity,
    expr: &'e DerivedExpr,
    stored: StoredNull,
    through: &mut BTreeSet<&'e str>,
    out: &mut Vec<&'e str>,
) {
    for name in columns_read(expr) {
        let Some(column) = entity.columns.iter().find(|c| c.name == name) else {
            continue;
        };
        if !through.insert(name) {
            continue;
        }
        match computed(column) {
            Some(inner) => nullable(entity, inner, stored, through, out),
            None if stored(column) => out.push(name),
            None => {}
        }
    }
}

/// The expression the database computes the column by. One that reads the time is stored.
fn computed(column: &ModelColumn) -> Option<&DerivedExpr> {
    column.derived_expr.as_ref().filter(|e| match e {
        DerivedExpr::Arith(_) | DerivedExpr::Moved(_) => true,
        DerivedExpr::Logical(e) => e.comparisons().iter().all(|p| p.rhs != CmpRhs::Now),
    })
}

/// The outcomes of the columns of `entity` while those of `nulls` are null.
struct Outcome<'e> {
    entity: &'e Entity,
    nulls: Vec<&'e str>,
    derived: RefCell<BTreeMap<String, Outcomes>>,
}

impl Outcome<'_> {
    fn column(&self, name: &str) -> Outcomes {
        let column = self.entity.columns.iter().find(|c| c.name == name);
        let Some(expr) = column.and_then(computed) else {
            return if self.nulls.contains(&name) {
                NULL
            } else {
                PRESENT
            };
        };
        if let Some(known) = self.derived.borrow().get(name) {
            return *known;
        }
        let of = self.derived(expr);
        self.derived.borrow_mut().insert(name.to_string(), of);
        of
    }

    fn derived(&self, expr: &DerivedExpr) -> Outcomes {
        match expr {
            DerivedExpr::Arith(a) => {
                let of = |operand: &ArithOperand| match operand {
                    ArithOperand::Column(c) => self.column(c),
                    ArithOperand::Int(_) => PRESENT,
                };
                compared(of(&a.lhs), of(&a.rhs))
            }
            DerivedExpr::Moved(date) => self.column(&date.column),
            DerivedExpr::Logical(e) => self.logical(e),
        }
    }

    fn logical(&self, expr: &CheckExpr) -> Outcomes {
        match expr {
            CheckExpr::Not(inner) => not(self.logical(inner)),
            CheckExpr::Or(a, b) => or(self.logical(a), self.logical(b)),
            CheckExpr::And(a, b) => not(or(not(self.logical(a)), not(self.logical(b)))),
            CheckExpr::Cmp(p) => {
                let lhs = self.column(&p.lhs_column);
                let equal = |value: &EffectValue| match value {
                    EffectValue::Null => is_null(lhs),
                    EffectValue::Present => not(is_null(lhs)),
                    EffectValue::Bool(true) => lhs,
                    EffectValue::Bool(false) => not(lhs),
                    _ => compared(lhs, PRESENT),
                };
                let any = match &p.rhs {
                    CmpRhs::Column(c) => compared(lhs, self.column(c)),
                    CmpRhs::Value(v) => equal(v),
                    CmpRhs::Values(vs) => vs.iter().map(equal).fold(FALSE, or),
                    CmpRhs::IntLit(_) | CmpRhs::Now => compared(lhs, PRESENT),
                };
                match p.op {
                    CmpOpModel::Ne | CmpOpModel::NotIn => not(any),
                    _ => any,
                }
            }
        }
    }
}

/// What an operator gives that is null where an operand is.
fn compared(a: Outcomes, b: Outcomes) -> Outcomes {
    let null = (a | b) & NULL;
    let present = a & PRESENT != 0 && b & PRESENT != 0;
    null | if present { PRESENT } else { 0 }
}

fn is_null(of: Outcomes) -> Outcomes {
    let (null, present) = (of & NULL != 0, of & PRESENT != 0);
    (if null { TRUE } else { 0 }) | if present { FALSE } else { 0 }
}

fn not(a: Outcomes) -> Outcomes {
    let swapped = (a & TRUE) << 1 | (a & FALSE) >> 1;
    a & NULL | swapped
}

/// SQL's `OR` over every pair of the two sets.
fn or(a: Outcomes, b: Outcomes) -> Outcomes {
    let has = |set: Outcomes, value: Outcomes| set & value != 0;
    let mut out = (a | b) & TRUE;
    if has(a, FALSE) && has(b, FALSE) {
        out |= FALSE;
    }
    if has(a, NULL) && has(b, NULL | FALSE) || has(b, NULL) && has(a, NULL | FALSE) {
        out |= NULL;
    }
    out
}
