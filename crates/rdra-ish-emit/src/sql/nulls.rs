//! Which nullable column makes a `@derived` one null, as SQL reads the expression.

use rdra_ish_core::model::{
    ArithOperand, CheckExpr, CmpOpModel, CmpRhs, DerivedExpr, EffectValue, Entity,
};

/// The nullable columns an expression may read for the search below, which tries each set of them.
const MOST: usize = 10;

/// The values an expression can have while some columns are null: a set of the three below. A
/// value of another type than Bool is in both `TRUE` and `FALSE`.
type Outcomes = u8;
const TRUE: Outcomes = 1;
const FALSE: Outcomes = 2;
const NULL: Outcomes = 4;
const PRESENT: Outcomes = TRUE | FALSE;

/// The first nullable column that is null where `expr` can be, or `None` where it never is null.
pub(super) fn source<'e>(entity: &'e Entity, expr: &DerivedExpr) -> Option<&'e str> {
    let mut read = Vec::new();
    nullable(entity, expr, &mut read);
    if read.len() > MOST {
        return Some(read[0]);
    }
    let sets = 1..1usize << read.len();
    let mut nulls = sets.map(|set| -> Vec<&str> {
        let held = read.iter().enumerate();
        held.filter(|(i, _)| set >> i & 1 == 1)
            .map(|(_, c)| *c)
            .collect()
    });
    let found = nulls.find(|nulls| derived(entity, expr, nulls) & NULL != 0)?;
    Some(found[0])
}

/// Adds the nullable columns `expr` reads, through the derived columns it reads too.
fn nullable<'e>(entity: &'e Entity, expr: &DerivedExpr, out: &mut Vec<&'e str>) {
    let mut names: Vec<&str> = Vec::new();
    match expr {
        DerivedExpr::Arith(a) => {
            for operand in [&a.lhs, &a.rhs] {
                if let ArithOperand::Column(c) = operand {
                    names.push(c);
                }
            }
        }
        DerivedExpr::Logical(e) => {
            for p in e.comparisons() {
                names.push(&p.lhs_column);
                if let CmpRhs::Column(c) = &p.rhs {
                    names.push(c);
                }
            }
        }
    }
    for column in names.iter().filter_map(|n| find(entity, n)) {
        match &column.derived_expr {
            Some(inner) => nullable(entity, inner, out),
            None if column.is_nullable && !out.contains(&column.name.as_str()) => {
                out.push(&column.name);
            }
            None => {}
        }
    }
}

fn find<'e>(entity: &'e Entity, name: &str) -> Option<&'e rdra_ish_core::model::ModelColumn> {
    entity.columns.iter().find(|c| c.name == name)
}

fn column(entity: &Entity, name: &str, nulls: &[&str]) -> Outcomes {
    match find(entity, name).and_then(|c| c.derived_expr.as_ref()) {
        Some(expr) => derived(entity, expr, nulls),
        None if nulls.contains(&name) => NULL,
        None => PRESENT,
    }
}

fn derived(entity: &Entity, expr: &DerivedExpr, nulls: &[&str]) -> Outcomes {
    match expr {
        DerivedExpr::Arith(a) => {
            let of = |operand: &ArithOperand| match operand {
                ArithOperand::Column(c) => column(entity, c, nulls),
                ArithOperand::Int(_) => PRESENT,
            };
            compared(of(&a.lhs), of(&a.rhs))
        }
        DerivedExpr::Logical(e) => logical(entity, e, nulls),
    }
}

/// What an operator gives that is null where an operand is.
fn compared(a: Outcomes, b: Outcomes) -> Outcomes {
    let null = (a | b) & NULL;
    let present = a & PRESENT != 0 && b & PRESENT != 0;
    null | if present { PRESENT } else { 0 }
}

fn logical(entity: &Entity, expr: &CheckExpr, nulls: &[&str]) -> Outcomes {
    match expr {
        CheckExpr::Not(inner) => not(logical(entity, inner, nulls)),
        CheckExpr::Or(a, b) => or(logical(entity, a, nulls), logical(entity, b, nulls)),
        CheckExpr::And(a, b) => not(or(
            not(logical(entity, a, nulls)),
            not(logical(entity, b, nulls)),
        )),
        CheckExpr::Cmp(p) => {
            let lhs = column(entity, &p.lhs_column, nulls);
            let equal = |value: &EffectValue| match value {
                EffectValue::Null => is_null(lhs),
                EffectValue::Present => not(is_null(lhs)),
                _ => compared(lhs, PRESENT),
            };
            let any = match &p.rhs {
                CmpRhs::Column(c) => compared(lhs, column(entity, c, nulls)),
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
