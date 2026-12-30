//! The value of a written row's `@derived` column, computed from what the function writes to
//! the columns its expression reads: a literal, a column of an argument row, a value the caller
//! passes, a value the state type fixes, or another derived column. A null operand makes a sum and
//! a comparison null, as SQL reads them. A column whose value the function cannot compute stays an
//! input, and the function's doc says why.

use rdra_ish_core::model::{
    ArithExpr, ArithOperand, CheckExpr, CmpOpModel, CmpRhs, ComparisonProp, DerivedExpr,
    EffectValue, Entity, EntityKey, ModelColumn, MovedDate,
};
use rdra_ish_syntax::ast::ArithOp;

use super::super::ir::{DateLine, DateLocal, Local, LocalOf};
use super::*;

/// What the function writes to one column the expression reads.
#[derive(Clone)]
enum Written {
    Null,
    Number(i64),
    Bool(bool),
    /// An enum value, as the model spells it.
    Enum(String),
    /// A number, a text, a time or an id, by where the function has it.
    Value(Operand),
    /// A Bool or an enum of an argument row.
    Tag {
        row: usize,
        field: Field,
    },
    /// A Bool or an enum the caller passes.
    Passed {
        input: usize,
        field: Field,
    },
    /// A second lifecycle column: the `to` of the arm whose `from` the row holds.
    Switch {
        row: usize,
        field: Field,
        arms: Vec<(EnumValue, EnumValue)>,
    },
    /// A logical `@derived` column.
    Truth(Box<Truth>),
    /// An id of an event or of a run mark.
    Present,
}

/// Where a logical expression is true and where it is false: neither where a null operand
/// decides it.
#[derive(Clone)]
struct Truth {
    holds: Expr,
    fails: Expr,
    /// Whether it may be neither.
    unknown: bool,
}

impl Truth {
    /// A test `holds`, false where `null` is true, that is no answer there.
    fn of(holds: Expr, null: Expr) -> Self {
        let null = null.simplify();
        let present = null.fails();
        Self {
            fails: Expr::And(vec![present, holds.fails()]).simplify(),
            holds: holds.simplify(),
            unknown: null != Expr::False,
        }
    }

    fn not(self) -> Self {
        Self {
            holds: self.fails,
            fails: self.holds,
            unknown: self.unknown,
        }
    }

    fn all(each: Vec<Self>) -> Self {
        let unknown = each.iter().any(|t| t.unknown);
        let (holds, fails) = each.into_iter().map(|t| (t.holds, t.fails)).unzip();
        Self {
            holds: Expr::And(once_each(holds, |x| match x {
                Expr::And(xs) => xs,
                other => vec![other],
            }))
            .simplify(),
            fails: Expr::Or(once_each(fails, |x| match x {
                Expr::Or(xs) => xs,
                other => vec![other],
            }))
            .simplify(),
            unknown,
        }
    }

    fn any(each: Vec<Self>) -> Self {
        Self::all(each.into_iter().map(Self::not).collect()).not()
    }
}

/// The tests of `each`, those of one `parts` takes apart in its place, and each only once.
fn once_each(each: Vec<Expr>, parts: impl Fn(Expr) -> Vec<Expr>) -> Vec<Expr> {
    let mut out = Vec::new();
    for x in each {
        for x in parts(x) {
            if !out.contains(&x) {
                out.push(x);
            }
        }
    }
    out
}

/// The columns `expr` reads.
pub(super) fn reads(expr: &DerivedExpr) -> Vec<String> {
    match expr {
        DerivedExpr::Arith(_) | DerivedExpr::Moved(_) => {
            let operands = expr.operands().unwrap_or_default();
            operands.into_iter().map(str::to_string).collect()
        }
        DerivedExpr::Logical(expr) => (expr.comparisons().into_iter())
            .flat_map(|prop| {
                let right = match &prop.rhs {
                    CmpRhs::Column(name) => Some(name.clone()),
                    _ => None,
                };
                std::iter::once(prop.lhs_column.clone()).chain(right)
            })
            .collect(),
    }
}

/// What the expressions read of the row the function writes.
pub(super) struct RowValues<'a> {
    pub(super) model: &'a SemanticModel,
    pub(super) domain: &'a DomainModel,
    pub(super) key: EntityKey,
    /// The row's name in the result, which the locals are named after.
    pub(super) row: &'a str,
    /// What the locals' names begin with, and no name of the model does.
    pub(super) prefix: &'a str,
    pub(super) fields: &'a [(Field, Assigned)],
    pub(super) tag: Option<&'a (String, EnumValue)>,
    pub(super) null: &'a [String],
    pub(super) inputs: &'a [FnInput],
    /// The dates the function computes, those of this row with their columns.
    pub(super) dates: Vec<(Option<String>, DateLocal)>,
    /// The numbers the function calculates so far.
    pub(super) locals: Vec<Local>,
}

impl RowValues<'_> {
    /// The value of `column` (a `@derived` one), or why the function cannot compute it. The
    /// locals it needs are added to `locals`.
    pub(super) fn value(&mut self, column: &str) -> Result<Assigned, String> {
        let column = &self.column(column)?;
        let expr = (column.derived_expr.as_ref()).ok_or("the column is not derived")?;
        let target = (self.fields.iter())
            .find(|(f, _)| f.wire == column.name)
            .map(|(f, _)| f)
            .ok_or("the column has no field")?;
        let kept = (self.locals.len(), self.dates.len());
        let value = self.derived(column).and_then(|value| {
            let maybe_null = match &value {
                Written::Null => true,
                Written::Value(of) => of.nullable(),
                Written::Truth(t) => t.unknown,
                _ => false,
            };
            // What the operands can be together, which the tests alone do not show.
            let null = (crate::sql::null_source(self.entity(), expr)).filter(|_| maybe_null);
            if let (Some(source), false) = (null, target.nullable) {
                return Err(format!(
                    "it is null where {source} is null, and the column is not @null"
                ));
            }
            Ok(match value {
                Written::Null => Assigned::Null,
                Written::Number(n) => Assigned::Lit {
                    lit: Lit::Int(n),
                    wrap: target.nullable,
                },
                Written::Value(Operand::Local { name, nullable, .. }) => Assigned::Local {
                    name,
                    nullable,
                    wrap: target.nullable && !nullable,
                },
                Written::Truth(t) => match (t.holds.clone(), null) {
                    (Expr::True, _) => bool_lit(true, target.nullable),
                    (Expr::False, None) => bool_lit(false, target.nullable),
                    (Expr::False, _) if t.fails == Expr::False => Assigned::Null,
                    (expr, null) => Assigned::Derived {
                        expr,
                        fails: null.map(|_| Box::new(t.fails)),
                        wrap: target.nullable,
                    },
                },
                _ => return Err("its value has another type".to_string()),
            })
        });
        if value.is_err() {
            self.locals.truncate(kept.0);
            self.dates.truncate(kept.1);
        }
        value
    }

    /// The sum the function writes to `column`, in a local, or the literal it comes to.
    pub(super) fn number(&mut self, column: &str) -> Option<Amount> {
        match self.written(column).ok()? {
            Written::Number(n) => Some(Amount::Number(n)),
            Written::Value(Operand::Local { name, .. }) => Some(Amount::Local(name)),
            _ => None,
        }
    }

    /// The name of the local that holds `base` plus or minus `amount`, written to `column`.
    pub(super) fn sum_of(
        &mut self,
        column: &str,
        base: Amount,
        minus: bool,
        amount: Amount,
    ) -> String {
        let (of, by) = (self.side(base), self.side(amount));
        let local = self.sum((column, None), of, minus, by, Scalar::Int);
        match self.hold(local) {
            Written::Value(Operand::Local { name, .. }) => name,
            _ => unreachable!("`hold` gives a local"),
        }
    }

    /// A side of a sum, as a local reads it.
    fn side(&self, side: Amount) -> Operand {
        match side {
            Amount::Field { row, field } => Operand::Field { row, field },
            Amount::Input(input) => Operand::Input {
                input,
                nullable: self.inputs[input].nullable,
                ty: Scalar::Int,
            },
            Amount::Number(n) => number(n),
            Amount::Local(name) => self.held(&name).operand(),
            Amount::Written { .. } => unreachable!("lowering resolves it first"),
        }
    }

    fn held(&self, name: &str) -> &Local {
        (self.locals.iter().find(|l| l.name == name)).expect("a row holds a local of the function")
    }

    fn entity(&self) -> &Entity {
        &self.model.entities[self.key]
    }

    fn column(&self, name: &str) -> Result<ModelColumn, String> {
        (self.entity().columns.iter())
            .find(|c| c.name == name)
            .cloned()
            .ok_or_else(|| format!("it reads {name}, which the entity does not declare"))
    }

    fn derived(&mut self, column: &ModelColumn) -> Result<Written, String> {
        match &column.derived_expr {
            Some(DerivedExpr::Logical(expr)) => {
                self.truth(expr).map(|t| Written::Truth(Box::new(t)))
            }
            Some(DerivedExpr::Arith(expr)) => self.calculated(column, expr),
            Some(DerivedExpr::Moved(date)) => self.moved(column, date),
            None => Err("the column is not derived".to_string()),
        }
    }

    /// The number `expr` gives `column`, in a local.
    fn calculated(&mut self, column: &ModelColumn, expr: &ArithExpr) -> Result<Written, String> {
        let of = self.local_of(&column.name, None);
        if let Some(known) = self.locals.iter().find(|l| l.of == of) {
            return Ok(Written::Value(known.operand()));
        }
        let ty = match column.col_type {
            ColumnType::Int => Scalar::Int,
            ColumnType::Money => Scalar::Money,
            ColumnType::Decimal => Scalar::Decimal,
            _ => return Err("the column is not a number".to_string()),
        };
        let mut sides = Vec::new();
        for operand in [&expr.lhs, &expr.rhs] {
            sides.push(match operand {
                ArithOperand::Int(n) => number(*n),
                ArithOperand::Column(c) => match self.written(c)? {
                    Written::Null => return Ok(Written::Null),
                    Written::Number(n) => number(n),
                    Written::Value(of) if of.scalar().is_some_and(Scalar::is_number) => of,
                    _ => return Err(format!("it calculates with {c}, which is no plain number")),
                },
            });
        }
        let [left, right] = <[Operand; 2]>::try_from(sides).expect("two sides");
        let entity = &self.entity().id;
        let local = Local {
            message: format!(
                "{entity}.{}, {}, is past what its column holds",
                column.name,
                DerivedExpr::Arith(expr.clone()).display()
            ),
            name: self.local_name(&of),
            of,
            left,
            op: expr.op,
            right,
            ty,
            precision: column.detail.precision,
            scale: match ty {
                Scalar::Int => Some(0),
                _ => column.detail.scale,
            },
        };
        Ok(self.hold(local))
    }

    /// The date `date` gives `column`, in a local.
    fn moved(&mut self, column: &ModelColumn, date: &MovedDate) -> Result<Written, String> {
        let known = |(of, _): &&(Option<String>, DateLocal)| of.as_ref() == Some(&column.name);
        if let Some((_, known)) = self.dates.iter().find(known) {
            return Ok(Written::Value(known.operand()));
        }
        let ty = match column.col_type {
            ColumnType::Date => Scalar::Date,
            ColumnType::DateTime => Scalar::DateTime,
            _ => return Err("the column is not a date".to_string()),
        };
        let base = match self.written(&date.column)? {
            Written::Null => return Ok(Written::Null),
            Written::Value(of) if of.scalar() == Some(ty) => of,
            _ => return Err(format!("it moves {}, which is no plain date", date.column)),
        };
        let clock = self.model.clock_marks();
        let held = DateLocal {
            name: self.local_name(&self.local_of(&column.name, None)),
            ty,
            nullable: base.nullable(),
            lines: vec![DateLine {
                when: None,
                base: Some(base),
                minutes: date.shift.signed_minutes(),
                marks: clock.map_or(0, |c| c.of_duration(&date.shift)),
            }],
            message: format!(
                "rdra-ish: {}.{} leaves the years 1 to 9999",
                self.entity().id,
                column.name
            ),
        };
        let of = held.operand();
        self.dates.push((Some(column.name.clone()), held));
        Ok(Written::Value(of))
    }

    fn local_of(&self, column: &str, cast: Option<Scalar>) -> LocalOf {
        LocalOf {
            row: self.row.to_string(),
            column: column.to_string(),
            cast,
        }
    }

    /// A name no other local has in any language: a row and a column can spell what another two do.
    fn local_name(&self, of: &LocalOf) -> String {
        let mut base = format!("{}_{}_{}", self.prefix, of.row, of.column);
        if let Some(ty) = of.cast {
            base.push_str(&format!("_as_{}", snake(ty.name())));
        }
        let free = |name: &String| {
            let dates = self.dates.iter().map(|(_, d)| &d.name);
            (self.locals.iter().map(|l| &l.name).chain(dates))
                .all(|taken| type_ident(taken) != type_ident(name))
        };
        std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}_{n}")))
            .find(free)
            .expect("the numbers do not end")
    }

    /// The value `of`, of at most `digits` after the point where those are known, as the database
    /// stores it in `column` and reads it: an amount finer than the column is rounded first.
    fn stored(&mut self, column: &ModelColumn, of: Operand, digits: Option<u32>) -> Written {
        let amount = of
            .scalar()
            .filter(|ty| matches!(ty, Scalar::Money | Scalar::Decimal));
        match amount.zip(column.detail.scale) {
            Some((ty, scale)) if digits.is_none_or(|n| n > scale) => self.hold(Local {
                precision: column.detail.precision,
                scale: Some(scale),
                ..self.sum((&column.name, None), of, false, number(0), ty)
            }),
            _ => Written::Value(of),
        }
    }

    /// `left` plus or less `right`: what the column `name` holds.
    fn sum(
        &self,
        (name, cast): (&str, Option<Scalar>),
        left: Operand,
        minus: bool,
        right: Operand,
        ty: Scalar,
    ) -> Local {
        let of = self.local_of(name, cast);
        Local {
            name: self.local_name(&of),
            of,
            left,
            op: if minus { ArithOp::Sub } else { ArithOp::Add },
            right,
            ty,
            precision: None,
            scale: (ty == Scalar::Int).then_some(0),
            message: format!("{}.{name} is past what its column holds", self.entity().id),
        }
    }

    /// Both sides of a comparison as one type of number.
    fn aligned(&mut self, a: (Written, &str), b: (Written, &str)) -> (Written, Written) {
        let ty = |w: &Written| match w {
            Written::Value(of) => of.scalar().filter(|ty| ty.is_number()),
            _ => None,
        };
        let (Some(a_ty), Some(b_ty)) = (ty(&a.0), ty(&b.0)) else {
            return (a.0, b.0);
        };
        if a_ty == b_ty {
            return (a.0, b.0);
        }
        let mut as_type = |(w, name): (Written, &str), ty: Scalar| match w {
            Written::Value(of) => self.hold(self.sum((name, Some(ty)), of, false, number(0), ty)),
            other => other,
        };
        match b_ty {
            Scalar::Int => (a.0, as_type(b, a_ty)),
            _ => (as_type(a, b_ty), b.0),
        }
    }

    fn hold(&mut self, local: Local) -> Written {
        if let Some(known) = self.locals.iter().find(|l| l.of == local.of) {
            return Written::Value(known.operand());
        }
        let of = local.operand();
        self.locals.push(local);
        Written::Value(of)
    }

    /// What the function writes to the column `name`.
    fn written(&mut self, name: &str) -> Result<Written, String> {
        if let Some((_, value)) = self.tag.filter(|(tag, _)| tag == name) {
            return Ok(Written::Enum(value.wire.clone()));
        }
        if self.null.iter().any(|wire| wire == name) {
            return Ok(Written::Null);
        }
        let column = self.column(name)?;
        if column.derived_expr.is_some() {
            return (self.derived(&column))
                .map_err(|why| format!("it reads {name}, another derived column, and {why}"));
        }
        let (field, assigned) = (self.fields.iter())
            .find(|(f, _)| f.wire == name)
            .cloned()
            .ok_or_else(|| format!("it reads {name}, which the row type holds no field for"))?;
        let is_tag =
            |f: &Field| matches!(f.ty, FieldType::Enum(_) | FieldType::Scalar(Scalar::Bool));
        Ok(match assigned {
            Assigned::Null
            | Assigned::From {
                adapt: Adapt::AbsentNull,
                ..
            } => Written::Null,
            Assigned::Lit { lit, .. } => match lit {
                Lit::Int(n) => Written::Number(n),
                Lit::Bool(b) => Written::Bool(b),
                Lit::Enum { value, .. } => Written::Enum(value.wire),
            },
            Assigned::From { row, field, .. } | Assigned::ParentId { row, field, .. } => {
                match is_tag(&field) {
                    true => Written::Tag { row, field },
                    false => {
                        let digits = field.detail.scale;
                        self.stored(&column, Operand::Field { row, field }, digits)
                    }
                }
            }
            Assigned::Input { input, .. } => {
                let nullable = self.inputs[input].nullable;
                match self.domain.scalar(&field.ty) {
                    _ if is_tag(&field) => Written::Passed {
                        input,
                        field: Field { nullable, ..field },
                    },
                    Some(ty) if matches!(field.ty, FieldType::Scalar(_)) => {
                        let of = Operand::Input {
                            input,
                            nullable,
                            ty,
                        };
                        self.stored(&column, of, None)
                    }
                    _ if !nullable => Written::Present,
                    _ => return Err(format!("it reads {name}, a key the caller may leave out")),
                }
            }
            Assigned::Sum { row, field, k } => {
                let by = i64::try_from(k.unsigned_abs()).map_err(|_| "it reads a large sum")?;
                let of = Operand::Field { row, field };
                self.hold(self.sum((name, None), of, k < 0, number(by), Scalar::Int))
            }
            Assigned::SumOf {
                base,
                amount,
                minus,
            } => {
                let (of, by) = (self.side(base), self.side(amount));
                self.hold(self.sum((name, None), of, minus, by, Scalar::Int))
            }
            Assigned::Switch {
                row, field, arms, ..
            } => Written::Switch { row, field, arms },
            Assigned::EventId { .. } | Assigned::MarkId { .. } => Written::Present,
            // A copy of a calculated number, or a sum that needs both ends of its range tested.
            Assigned::Local { name, .. } if self.dates.iter().any(|(_, d)| d.name == name) => {
                let date = self.dates.iter().find(|(_, d)| d.name == name);
                Written::Value(date.expect("it is one of them").1.operand())
            }
            Assigned::Local { name, .. } => {
                let held = self.held(&name);
                let (of, digits) = (held.operand(), held.scale);
                self.stored(&column, of, digits)
            }
            Assigned::Derived { .. } => unreachable!("only a derived column holds one"),
            Assigned::Written { .. } => unreachable!("lowering resolves it first"),
        })
    }

    fn truth(&mut self, expr: &CheckExpr) -> Result<Truth, String> {
        Ok(match expr {
            CheckExpr::Cmp(prop) => self.cmp(prop)?,
            CheckExpr::Not(inner) => self.truth(inner)?.not(),
            CheckExpr::And(a, b) => Truth::all(vec![self.truth(a)?, self.truth(b)?]),
            CheckExpr::Or(a, b) => Truth::any(vec![self.truth(a)?, self.truth(b)?]),
        })
    }

    /// One comparison, `lhs op rhs`, on what the function writes to `lhs`.
    fn cmp(&mut self, prop: &ComparisonProp) -> Result<Truth, String> {
        // A comparison a `drives(..)` sets is a proposition of its own to the lifecycle, not
        // the comparison of the values.
        let key = prop.axis_key();
        if (self.model.proposition_effects.iter())
            .any(|pe| pe.entity == self.key && pe.prop.axis_key() == key)
        {
            return Err(format!("a drives(..) sets {}", prop.display()));
        }
        let column = self.column(&prop.lhs_column)?;
        if prop.rhs == CmpRhs::Now {
            return Err("it reads now".to_string());
        }
        let left = self.written(&prop.lhs_column)?;
        let values: Vec<EffectValue> = match &prop.rhs {
            CmpRhs::Now => unreachable!("refused above"),
            CmpRhs::Column(name) => {
                let other = self.column(name)?;
                let right = self.written(name)?;
                let (left, right) = self.aligned((left, &prop.lhs_column), (right, name));
                return self
                    .two(prop.op, (&left, &column), (&right, &other))
                    .map_err(|why| format!("{why} ({})", prop.display()));
            }
            CmpRhs::IntLit(n) => vec![EffectValue::Int(*n)],
            CmpRhs::Value(v) => vec![v.clone()],
            CmpRhs::Values(vs) => vs.clone(),
        };
        let ordered = |op: CmpOp| match values.as_slice() {
            [EffectValue::Int(n)] => {
                numbers(&left, op, &Written::Number(*n)).ok_or_else(|| not_compared(prop))
            }
            _ => Err(not_compared(prop)),
        };
        let equal =
            |v: &EffectValue| (self.equal(&left, &column, v)).ok_or_else(|| not_compared(prop));
        let any = || values.iter().map(equal).collect::<Result<_, _>>();
        Ok(match prop.op {
            CmpOpModel::Eq | CmpOpModel::In => Truth::any(any()?),
            CmpOpModel::Ne | CmpOpModel::NotIn => Truth::any(any()?).not(),
            CmpOpModel::Lt => ordered(CmpOp::Lt)?,
            CmpOpModel::Le => ordered(CmpOp::Le)?,
            CmpOpModel::Gt => ordered(CmpOp::Gt)?,
            CmpOpModel::Ge => ordered(CmpOp::Ge)?,
        })
    }

    /// `written == value`, or `None` for values of two types.
    fn equal(&self, written: &Written, column: &ModelColumn, value: &EffectValue) -> Option<Truth> {
        Some(match value {
            EffectValue::Null => Truth::of(null(written), Expr::False),
            EffectValue::Present => Truth::of(null(written), Expr::False).not(),
            EffectValue::Int(n) => numbers(written, CmpOp::Eq, &Written::Number(*n))?,
            EffectValue::Bool(b) => tag_is(written, &b.to_string())?,
            EffectValue::EnumVariant(v) => match self.spelled(column, v) {
                Some(wire) => tag_is(written, &wire)?,
                None => Truth::of(Expr::False, null(written)),
            },
        })
    }

    /// `a op b` of two columns.
    fn two(
        &self,
        op: CmpOpModel,
        (a, a_column): (&Written, &ModelColumn),
        (b, b_column): (&Written, &ModelColumn),
    ) -> Result<Truth, String> {
        let of_two = "the generated code does not compare two such columns";
        let either = Expr::Or(vec![null(a), null(b)]);
        if matches!(a, Written::Null) || matches!(b, Written::Null) {
            return Ok(Truth::of(Expr::False, Expr::True));
        }
        let op = match op {
            CmpOpModel::Eq => CmpOp::Eq,
            CmpOpModel::Ne => CmpOp::Ne,
            CmpOpModel::Lt => CmpOp::Lt,
            CmpOpModel::Le => CmpOp::Le,
            CmpOpModel::Gt => CmpOp::Gt,
            CmpOpModel::Ge => CmpOp::Ge,
            CmpOpModel::In | CmpOpModel::NotIn => return Err(of_two.to_string()),
        };
        // The values two enums, or two Bools, share.
        let shared: Option<Vec<String>> = match (&a_column.col_type, &b_column.col_type) {
            (ColumnType::Bool, ColumnType::Bool) => Some(vec!["true".into(), "false".into()]),
            _ => (self.model.column_values(a_column))
                .zip(self.model.column_values(b_column))
                .map(|(a, b)| {
                    (a.iter().filter(|v| b.contains(v)))
                        .map(|v| v.to_string())
                        .collect()
                }),
        };
        let Some(shared) = shared else {
            if a_column.detail.time_zone != b_column.detail.time_zone {
                return Err("it compares a local time with one that has an offset".to_string());
            }
            return numbers(a, op, b).ok_or_else(|| of_two.to_string());
        };
        let both = shared.iter().map(|v| {
            let (a, b) = (tag_is(a, v)?, tag_is(b, v)?);
            Some(Expr::And(vec![a.holds, b.holds]))
        });
        let same = Expr::Or(both.collect::<Option<Vec<_>>>().ok_or(of_two)?).simplify();
        let same = Truth::of(same, either);
        match op {
            CmpOp::Eq => Ok(same),
            CmpOp::Ne => Ok(same.not()),
            _ => Err(of_two.to_string()),
        }
    }

    /// `value` as the column declares it: the exact spelling, else one that differs in case
    /// only, as the lifecycle reads it.
    fn spelled(&self, column: &ModelColumn, value: &str) -> Option<String> {
        let declared = self.model.column_values(column)?;
        declared
            .iter()
            .find(|v| **v == value)
            .or_else(|| declared.iter().find(|v| v.eq_ignore_ascii_case(value)))
            .map(|v| v.to_string())
    }
}

fn bool_lit(value: bool, wrap: bool) -> Assigned {
    Assigned::Lit {
        lit: Lit::Bool(value),
        wrap,
    }
}

fn number(n: i64) -> Operand {
    Operand::Number { n, ty: Scalar::Int }
}

fn not_compared(prop: &ComparisonProp) -> String {
    format!(
        "the generated code does not compare {} with such a value ({})",
        prop.lhs_column,
        prop.display()
    )
}

/// Where the function writes a null.
fn null(written: &Written) -> Expr {
    match written {
        Written::Null => Expr::True,
        Written::Value(Operand::Field { row, field }) | Written::Tag { row, field }
            if field.nullable =>
        {
            Expr::IsNull {
                row: *row,
                field: field.clone(),
            }
        }
        Written::Value(Operand::Input {
            input,
            nullable: true,
            ..
        }) => Expr::InputIsNull { input: *input },
        Written::Value(Operand::Local {
            name,
            nullable: true,
            ..
        }) => Expr::LocalIsNull { name: name.clone() },
        Written::Passed { input, field } if field.nullable => Expr::InputIsNull { input: *input },
        Written::Truth(t) if t.unknown => Expr::And(vec![t.holds.fails(), t.fails.fails()]),
        _ => Expr::False,
    }
}

/// `written == value`, for a Bool or an enum and a value as the column spells it.
fn tag_is(written: &Written, value: &str) -> Option<Truth> {
    let known = |is: bool| if is { Expr::True } else { Expr::False };
    let named = || EnumValue {
        ident: type_ident(value),
        wire: value.to_string(),
        label: None,
    };
    let holds = match written {
        Written::Null => Expr::False,
        Written::Bool(b) => known(b.to_string() == value),
        Written::Enum(v) => known(v == value),
        Written::Tag { row, field } => match &field.ty {
            FieldType::Enum(_) => Expr::EnumEq {
                row: *row,
                field: field.clone(),
                value: named(),
            },
            _ => Expr::BoolEq {
                row: *row,
                field: field.clone(),
                value: value == "true",
            },
        },
        Written::Passed { input, field } => match &field.ty {
            FieldType::Enum(ty) => Expr::InputEnumEq {
                input: *input,
                nullable: field.nullable,
                enum_ty: ty.clone(),
                value: named(),
            },
            _ => Expr::InputBoolEq {
                input: *input,
                nullable: field.nullable,
                value: value == "true",
            },
        },
        Written::Switch { row, field, arms } => Expr::Or(
            (arms.iter())
                .filter(|(_, to)| to.wire == value)
                .map(|(from, _)| Expr::EnumEq {
                    row: *row,
                    field: field.clone(),
                    value: from.clone(),
                })
                .collect(),
        ),
        Written::Truth(t) => {
            return Some(match value {
                "true" => Truth::clone(t),
                _ => Truth::clone(t).not(),
            })
        }
        Written::Number(_) | Written::Value(_) | Written::Present => return None,
    };
    Some(Truth::of(holds, null(written)))
}

/// `a op b` of two numbers, texts, times or ids; `None` for two of different types.
fn numbers(a: &Written, op: CmpOp, b: &Written) -> Option<Truth> {
    let either = Expr::Or(vec![null(a), null(b)]).simplify();
    let opposite = match op {
        CmpOp::Ne => return numbers(a, CmpOp::Eq, b).map(Truth::not),
        CmpOp::Eq => return Some(Truth::of(test(a, op, b)?, either)),
        CmpOp::Lt => CmpOp::Ge,
        CmpOp::Le => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Le,
        CmpOp::Ge => CmpOp::Lt,
    };
    Some(Truth {
        holds: test(a, op, b)?.simplify(),
        fails: test(a, opposite, b)?.simplify(),
        unknown: either != Expr::False,
    })
}

/// Where `a op b` is true: not where one of them is null, for an `op` other than `!=`.
fn test(a: &Written, op: CmpOp, b: &Written) -> Option<Expr> {
    Some(match (a, b) {
        (Written::Null, _) | (_, Written::Null) => Expr::False,
        (Written::Number(a), Written::Number(b)) => match op.holds(*a, *b) {
            true => Expr::True,
            false => Expr::False,
        },
        (Written::Value(of), Written::Number(n)) => with_number(of, *n, |left, right| {
            if let (Operand::Field { row, field }, Operand::Number { n, ty: Scalar::Int }) =
                (&left, &right)
            {
                if field.ty == FieldType::Scalar(Scalar::Int) {
                    return Expr::IntCmp {
                        row: *row,
                        field: field.clone(),
                        op,
                        value: *n,
                    };
                }
            }
            Expr::Compare { left, op, right }
        })?,
        (Written::Number(n), Written::Value(of)) => {
            with_number(of, *n, |right, left| Expr::Compare { left, op, right })?
        }
        (Written::Value(left), Written::Value(right)) => {
            let same = match (left, right) {
                (Operand::Field { field: a, .. }, Operand::Field { field: b, .. }) => a.ty == b.ty,
                _ => left.scalar().is_some() && left.scalar() == right.scalar(),
            };
            // Two texts have an order no two databases agree on, and a key none at all.
            let ordered = !matches!(left.scalar(), None | Some(Scalar::String));
            if !same || !(ordered || op == CmpOp::Eq) {
                return None;
            }
            Expr::Compare {
                left: left.clone(),
                op,
                right: right.clone(),
            }
        }
        _ => return None,
    })
}

/// `build(of, n)`, the number written as the type of `of`; `None` where that is no number.
fn with_number(of: &Operand, n: i64, build: impl Fn(Operand, Operand) -> Expr) -> Option<Expr> {
    let ty = of.scalar().filter(|ty| ty.is_number())?;
    Some(build(of.clone(), Operand::Number { n, ty }))
}
