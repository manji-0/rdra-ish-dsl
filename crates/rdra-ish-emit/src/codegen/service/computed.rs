//! The values of `@derived` columns in the rows the store check stores. A generated store leaves
//! such a column to the database, so the check compares what comes back with the value its
//! expression has, as SQL reads it: a null operand makes the result null, and an amount is rounded
//! to the scale of its column, half a unit away from zero.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;

use rdra_ish_core::model::{
    ArithExpr, ArithOperand, CheckExpr, CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr,
    EffectValue, EntityCondition,
};
use rdra_ish_syntax::ast::ArithOp;

use super::super::dates;
use super::super::ir::{DomainModel, Field, Scalar};
use super::EntityStore;
use crate::sql::{columns_read, MOST_DERIVED_DIGITS};

/// How the traces spell a null.
pub(super) const NULL: &str = "~";

/// Puts into `row`, one text per column, the value of every column a database computes. `None`
/// where a column does not hold its value: it has too many digits before the point, or after it
/// where the column declares no scale.
pub(in crate::codegen) fn compute(
    domain: &DomainModel,
    columns: &[Field],
    mut row: Vec<String>,
) -> Option<Vec<String>> {
    let given = Row {
        domain,
        columns,
        texts: &row,
        derived: RefCell::default(),
    };
    let mut values = Vec::new();
    for (i, column) in columns.iter().enumerate() {
        let Some(expr) = column.derived.as_ref().filter(|e| reads_no_clock(e)) else {
            continue;
        };
        match given.derived(expr) {
            // A type with no null holds none, and no store of a database is generated for it.
            None if !column.nullable => {}
            None => values.push((i, NULL.to_string())),
            Some(Value::Truth(truth)) => values.push((i, truth.to_string())),
            Some(Value::Text(text)) => values.push((i, text)),
            Some(Value::Number(number)) => {
                let detail = &column.detail;
                values.push((
                    i,
                    match domain.scalar(&column.ty) {
                        Some(Scalar::Int) => number.int()?.to_string(),
                        _ => number.stored(detail.precision, detail.scale)?,
                    },
                ));
            }
        }
    }
    for (i, value) in values {
        row[i] = value;
    }
    Some(row)
}

/// The columns the check compares of a row: not a column computed from the key where the store
/// updates rows, since the check then writes one row's values under another's key.
pub(super) fn compared<'a>(entity: &'a EntityStore<'_>) -> Vec<&'a Field> {
    let columns = &entity.port.columns;
    // Each pass finds the columns that read one of the last.
    let mut of_key: Vec<&str> = entity
        .port
        .key
        .parts
        .iter()
        .map(|f| f.wire.as_str())
        .collect();
    let keys = of_key.len();
    loop {
        let more: Vec<&str> = (columns.iter())
            .filter(|c| !of_key.contains(&c.wire.as_str()))
            .filter(|c| {
                let expr = c.derived.as_ref().filter(|e| reads_no_clock(e));
                expr.is_some_and(|e| columns_read(e).iter().any(|name| of_key.contains(name)))
            })
            .map(|c| c.wire.as_str())
            .collect();
        if more.is_empty() {
            break;
        }
        of_key.extend(more);
    }
    let of_key = &of_key[keys..];
    (columns.iter())
        .filter(|c| !entity.update || !of_key.contains(&c.wire.as_str()))
        .collect()
}

/// The columns that say what `column` holds: itself, or what its expression reads.
pub(in crate::codegen) fn sources(columns: &[Field], column: usize) -> Vec<usize> {
    let Some(expr) = (columns[column].derived.as_ref()).filter(|e| reads_no_clock(e)) else {
        return vec![column];
    };
    (columns_read(expr).iter())
        .filter_map(|name| columns.iter().position(|c| c.wire == *name))
        .flat_map(|of| sources(columns, of))
        .collect()
}

/// Whether the row, with its computed values, meets `condition` as a rule reads it: a null operand
/// satisfies `!=` and nothing else.
pub(super) fn meets(
    domain: &DomainModel,
    columns: &[Field],
    texts: &[String],
    condition: &EntityCondition,
) -> bool {
    let row = Row {
        domain,
        columns,
        texts,
        derived: RefCell::default(),
    };
    let comparison = match condition {
        EntityCondition::Comparison(prop) => prop.clone(),
        EntityCondition::Equals { column, value } => ComparisonProp {
            lhs_column: column.clone(),
            op: CmpOpModel::Eq,
            rhs: CmpRhs::Value(value.clone()),
        },
    };
    let none = matches!(comparison.op, CmpOpModel::Ne | CmpOpModel::NotIn);
    row.comparison(&comparison).unwrap_or(none)
}

/// Whether a `CHECK` of the database takes the row: it refuses a false one, and no unknown one.
pub(super) fn passes(
    domain: &DomainModel,
    columns: &[Field],
    texts: &[String],
    check: &CheckExpr,
) -> bool {
    let row = Row {
        domain,
        columns,
        texts,
        derived: RefCell::default(),
    };
    row.logical(check).unwrap_or(true)
}

/// The order of two decimal numbers.
pub(super) fn compare_numbers(a: &str, b: &str) -> Ordering {
    let [a, b] = [a, b].map(|text| Number::parse(text).expect("a number"));
    a.partial_cmp(&b).expect("numbers have an order")
}

/// The sum of decimal numbers, with no zero at the end of its fraction.
pub(super) fn sum<'a>(numbers: impl Iterator<Item = &'a str>) -> String {
    let sum = numbers.fold(Number::whole(0), |sum, text| {
        sum.calculate(ArithOp::Add, Number::parse(text).expect("a number"))
    });
    sum.stored(None, None)
        .expect("the sum of a few sample amounts")
}

/// Whether a database can compute `expr`: `now` is no value of the row.
fn reads_no_clock(expr: &DerivedExpr) -> bool {
    match expr {
        DerivedExpr::Arith(_) | DerivedExpr::Moved(_) => true,
        DerivedExpr::Logical(e) => e.comparisons().iter().all(|c| c.rhs != CmpRhs::Now),
    }
}

#[derive(Clone, Debug, PartialEq, PartialOrd)]
enum Value {
    Number(Number),
    Truth(bool),
    /// An enum's value, a text, or a day or a time, which the sample rows spell in one form, so
    /// their texts are in the order of the values.
    Text(String),
}

/// `units` of the `scale`-th decimal place. The lowest and the highest units stand for a number past
/// them, which no column holds.
#[derive(Clone, Copy, Debug)]
pub(in crate::codegen) struct Number {
    units: i128,
    scale: u32,
}

impl Number {
    fn whole(units: i64) -> Self {
        Self {
            units: units.into(),
            scale: 0,
        }
    }

    pub(in crate::codegen) fn parse(text: &str) -> Option<Self> {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        Some(Self {
            units: format!("{whole}{fraction}").parse().ok()?,
            scale: u32::try_from(fraction.len()).ok()?,
        })
    }

    /// The units of both at the finer scale of the two.
    fn aligned(self, other: Self) -> (i128, i128, u32) {
        let scale = self.scale.max(other.scale);
        let at = |n: Self| (n.units).saturating_mul(10i128.saturating_pow(scale - n.scale));
        (at(self), at(other), scale)
    }

    pub(in crate::codegen) fn calculate(self, op: ArithOp, other: Self) -> Self {
        let (a, b, scale) = self.aligned(other);
        let units = match op {
            ArithOp::Add => a.saturating_add(b),
            ArithOp::Sub => a.saturating_sub(b),
            ArithOp::Mul => {
                return Self {
                    units: self.units.saturating_mul(other.units),
                    scale: self.scale + other.scale,
                }
            }
        };
        Self { units, scale }
    }

    /// The number with at most `scale` decimal places, half a unit rounded away from zero.
    fn rounded(self, scale: u32) -> Self {
        let Some(places) = self.scale.checked_sub(scale).filter(|p| *p > 0) else {
            return self;
        };
        // A number past the highest units stays one.
        if [i128::MIN, i128::MAX].contains(&self.units) {
            return self;
        }
        let unit = 10i128.saturating_pow(places);
        let half = self.units.signum() * (unit / 2);
        Self {
            units: self.units.saturating_add(half) / unit,
            scale,
        }
    }

    /// The value of an `Int` column, which PostgreSQL may keep in 32 bits.
    fn int(self) -> Option<i32> {
        self.stored(None, Some(0))?.parse().ok()
    }

    /// The text of a column of this precision and scale, or `None` where it does not hold it.
    pub(in crate::codegen) fn stored(
        self,
        precision: Option<u32>,
        scale: Option<u32>,
    ) -> Option<String> {
        if [i128::MIN, i128::MAX].contains(&self.units) {
            return None;
        }
        let mut n = scale.map_or(self, |s| self.rounded(s));
        while n.scale > 0 && n.units % 10 == 0 {
            n.units /= 10;
            n.scale -= 1;
        }
        if n.scale > scale.unwrap_or(MOST_DERIVED_DIGITS) {
            return None;
        }
        let whole = precision.map(|p| p.saturating_sub(scale.unwrap_or(0)));
        let (sign, units) = (if n.units < 0 { "-" } else { "" }, n.units.unsigned_abs());
        let unit = 10u128.checked_pow(n.scale)?;
        if whole.is_some_and(|w| units / unit >= 10u128.saturating_pow(w)) {
            return None;
        }
        let digits = n.scale as usize;
        Some(if digits == 0 {
            format!("{sign}{units}")
        } else {
            format!("{sign}{}.{:0digits$}", units / unit, units % unit)
        })
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.partial_cmp(other) == Some(Ordering::Equal)
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let (a, b, _) = self.aligned(*other);
        a.partial_cmp(&b)
    }
}

struct Row<'a> {
    domain: &'a DomainModel,
    columns: &'a [Field],
    texts: &'a [String],
    /// The values of the derived columns read so far.
    derived: RefCell<BTreeMap<usize, Option<Value>>>,
}

impl Row<'_> {
    /// The value of the column, `None` where it is null.
    fn column(&self, name: &str) -> Option<Value> {
        let at = self.columns.iter().position(|c| c.wire == name)?;
        if let Some(expr) = (self.columns[at].derived.as_ref()).filter(|e| reads_no_clock(e)) {
            if let Some(known) = self.derived.borrow().get(&at) {
                return known.clone();
            }
            let column = &self.columns[at];
            let scale = match self.domain.scalar(&column.ty) {
                Some(Scalar::Int) => Some(0),
                _ => column.detail.scale,
            };
            let value = match (self.derived(expr), scale) {
                (Some(Value::Number(n)), Some(scale)) => Some(Value::Number(n.rounded(scale))),
                (value, _) => value,
            };
            self.derived.borrow_mut().insert(at, value.clone());
            return value;
        }
        let text = self.texts[at].as_str();
        if text == NULL {
            return None;
        }
        Some(match self.domain.scalar(&self.columns[at].ty) {
            Some(Scalar::Int | Scalar::Money | Scalar::Decimal) => {
                Value::Number(Number::parse(text)?)
            }
            Some(Scalar::Bool) => Value::Truth(text == "true"),
            _ => Value::Text(text.to_string()),
        })
    }

    fn derived(&self, expr: &DerivedExpr) -> Option<Value> {
        match expr {
            DerivedExpr::Logical(expr) => self.logical(expr).map(Value::Truth),
            DerivedExpr::Arith(ArithExpr { lhs, op, rhs }) => {
                let number = |operand: &ArithOperand| match operand {
                    ArithOperand::Int(n) => Some(Number::whole(*n)),
                    ArithOperand::Column(c) => match self.column(c)? {
                        Value::Number(n) => Some(n),
                        _ => None,
                    },
                };
                Some(Value::Number(number(lhs)?.calculate(*op, number(rhs)?)))
            }
            DerivedExpr::Moved(date) => match self.column(&date.column)? {
                Value::Text(text) => {
                    dates::moved(&text, date.shift.signed_minutes()).map(Value::Text)
                }
                _ => None,
            },
        }
    }

    fn logical(&self, expr: &CheckExpr) -> Option<bool> {
        match expr {
            CheckExpr::Cmp(prop) => self.comparison(prop),
            CheckExpr::Not(inner) => self.logical(inner).map(|t| !t),
            CheckExpr::And(a, b) => match (self.logical(a), self.logical(b)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (a, b) => Some(a? && b?),
            },
            CheckExpr::Or(a, b) => match (self.logical(a), self.logical(b)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (a, b) => Some(a? || b?),
            },
        }
    }

    fn comparison(&self, prop: &ComparisonProp) -> Option<bool> {
        let lhs = self.column(&prop.lhs_column);
        let equal = |value: &EffectValue| match value {
            EffectValue::Null => Some(lhs.is_none()),
            EffectValue::Present => Some(lhs.is_some()),
            EffectValue::Int(n) => Some(lhs.clone()? == Value::Number(Number::whole(*n))),
            EffectValue::Bool(b) => Some(lhs.clone()? == Value::Truth(*b)),
            EffectValue::EnumVariant(v) => Some(lhs.clone()? == Value::Text(v.clone())),
        };
        let rhs = match &prop.rhs {
            CmpRhs::Now => return None,
            CmpRhs::Column(c) => self.column(c)?,
            CmpRhs::IntLit(n) => Value::Number(Number::whole(*n)),
            CmpRhs::Value(v) => {
                let same = equal(v)?;
                return Some(if prop.op == CmpOpModel::Ne {
                    !same
                } else {
                    same
                });
            }
            CmpRhs::Values(values) => {
                let each: Vec<Option<bool>> = values.iter().map(equal).collect();
                let any = if each.contains(&Some(true)) {
                    true
                } else if each.contains(&None) {
                    return None;
                } else {
                    false
                };
                return Some(if prop.op == CmpOpModel::NotIn {
                    !any
                } else {
                    any
                });
            }
        };
        let lhs = lhs?;
        Some(match prop.op {
            CmpOpModel::Lt => lhs < rhs,
            CmpOpModel::Gt => lhs > rhs,
            CmpOpModel::Le => lhs <= rhs,
            CmpOpModel::Ge => lhs >= rhs,
            CmpOpModel::Ne | CmpOpModel::NotIn => lhs != rhs,
            CmpOpModel::Eq | CmpOpModel::In => lhs == rhs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Number {
        Number::parse(text).unwrap()
    }

    #[test]
    fn a_number_past_its_column_is_not_stored() {
        let times = |a: &str, b: &str| number(a).calculate(ArithOp::Mul, number(b));
        let stored = |n: Number| n.stored(Some(4), Some(2));
        assert_eq!(stored(times("0.50", "0.30")).as_deref(), Some("0.15"));
        assert_eq!(stored(times("0.05", "0.03")).as_deref(), Some("0"));
        assert_eq!(stored(times("0.05", "0.1")).as_deref(), Some("0.01"));
        assert_eq!(stored(times("-0.05", "0.1")).as_deref(), Some("-0.01"));
        assert_eq!(times("1.5", "1").int(), Some(2));
        assert_eq!(
            stored(times("999.95", "0.1")),
            None,
            "a third digit once rounded"
        );
        assert_eq!(stored(times("50", "2")), None, "a third digit");
        let less = number("0.05").calculate(ArithOp::Sub, number("1.1"));
        assert_eq!(stored(less).as_deref(), Some("-1.05"));
        assert_eq!(number("7").int(), Some(7));
        assert_eq!(times("3", "2147483647").int(), None);

        let huge = Number {
            units: i128::MAX / 2,
            scale: 0,
        };
        assert_eq!(huge.calculate(ArithOp::Mul, huge).stored(None, None), None);
        let fine = Number {
            units: 1,
            scale: 60,
        };
        assert_eq!(fine.stored(None, None), None);
        assert!(fine < number("1"));
    }
}
