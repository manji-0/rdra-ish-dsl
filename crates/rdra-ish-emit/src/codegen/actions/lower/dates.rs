//! The dates an action computes: `sets(UC, E.due == now + days(14))`, and `@default(now())` on a
//! row it creates. The transition system pins the column with a successor guard in marks of the
//! clock; the function computes the date itself, from the lengths the model writes.

use rdra_ish_core::model::{ColumnEffect, ColumnType, Duration, EffectValue, SetValue, TimeBase};

use super::*;
use crate::codegen::conformance::eval::column_var;
use crate::codegen::ir::{DateLine, DateLocal};

/// A column whose value a guard pins to a date.
pub(in crate::codegen::actions) struct Dated<'g> {
    pub(super) param: usize,
    pub(super) var: VarId,
    pub(super) column: String,
    /// The `sets` lines of the column, or the one `@default(now())`.
    pub(super) lines: Vec<(DateWrite, Option<&'g Pred>)>,
    /// The ids and labels of the lines' `.when`.
    pub(super) when: (String, String),
}

impl Dated<'_> {
    pub(in crate::codegen::actions) fn reads_now(&self) -> bool {
        (self.lines.iter()).any(|(line, _)| line.from == DateFrom::Now)
    }

    pub(in crate::codegen::actions) fn var(&self) -> VarId {
        self.var
    }
}

/// What one line writes: a date, moved by some time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::codegen::actions) struct DateWrite {
    pub(super) from: DateFrom,
    pub(super) minutes: i64,
    pub(super) marks: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DateFrom {
    Null,
    Now,
    /// A column of a row, before the step or (`At::Next`) as the step creates the row.
    Column(At, String),
}

/// The dates `guard` pins a column to, if it does.
pub(in crate::codegen::actions) fn dated<'g>(
    model: &SemanticModel,
    ts: &TransitionSystem,
    guard: &'g Guard,
) -> Result<Option<Dated<'g>>, String> {
    let lines: Vec<&ColumnEffect> = match guard.site.fact {
        ModelRef::ColumnEffect(i) => {
            let of = |ce: &ColumnEffect| (ce.origin, ce.entity, ce.column.clone());
            let this = of(&model.column_effects[i]);
            (model.column_effects.iter())
                .filter(|ce| of(ce) == this)
                .collect()
        }
        _ => Vec::new(),
    };
    let timed = (lines.iter()).any(|l| matches!(l.value, SetValue::Time { .. }));
    let arms: Vec<(&Pred, Option<&Pred>)> = match (&guard.why, &guard.pred) {
        (GuardWhy::Copy, Pred::Cmp(_, TsCmp::Eq, Term::Now)) if !timed => {
            vec![(&guard.pred, None)]
        }
        _ if !timed => return Ok(None),
        (GuardWhy::Copy, date) => vec![(date, None)],
        (GuardWhy::ArmCondition { .. }, Pred::Or(arms)) => (arms.iter())
            .filter_map(|arm| match arm {
                Pred::And(ps) => match ps.as_slice() {
                    [date, body] => Some((date, Some(body))),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => return Ok(None),
    };
    let unread = || "a date line the generator does not read".to_string();
    if timed && arms.len() != lines.len() {
        return Err(unread());
    }
    let mut target = None;
    let mut out = Vec::new();
    for (i, (date, when)) in arms.into_iter().enumerate() {
        let Pred::Cmp(
            Term::Slot {
                var,
                at: At::Next(p),
            },
            _,
            value,
        ) = date
        else {
            return Err(unread());
        };
        target = Some((*var, usize::from(*p)));
        let write = |from, minutes, marks| DateWrite {
            from,
            minutes,
            marks,
        };
        let line = match lines.get(i).map(|l| &l.value) {
            None => write(DateFrom::Now, 0, 0),
            Some(SetValue::Value(EffectValue::Null)) => write(DateFrom::Null, 0, 0),
            Some(SetValue::Time { base, shift }) => {
                let from = match (base, innermost(value)) {
                    (TimeBase::Now, _) | (_, Term::Now) => DateFrom::Now,
                    // The column the line names, which may be a `@derived` date: the term then
                    // reads the date that one moves.
                    (TimeBase::Column(source), Term::Slot { at, .. }) => {
                        DateFrom::Column(*at, source.column.clone())
                    }
                    (TimeBase::Own, Term::Slot { var, at }) => {
                        let VarKind::Column { column, .. } = &ts.var(*var).kind else {
                            return Err(unread());
                        };
                        DateFrom::Column(*at, column.clone())
                    }
                    _ => return Err(unread()),
                };
                let minutes = shift.as_ref().map_or(0, Duration::signed_minutes);
                let marks = (shift.as_ref().zip(ts.clock_marks()))
                    .map_or(0, |(d, clock)| clock.of_duration(d));
                write(from, minutes, marks)
            }
            Some(_) => {
                return Err("a date that one `sets` line computes and another names".to_string())
            }
        };
        out.push((line, when));
    }
    let Some((var, param)) = target else {
        return Err(unread());
    };
    let VarKind::Column { column, .. } = &ts.var(var).kind else {
        return Err(unread());
    };
    let when = || (lines.iter()).filter_map(|l| Some(&model.conditions[l.guard?]));
    Ok(Some(Dated {
        param,
        var,
        column: column.clone(),
        lines: out,
        when: (
            Vec::from_iter(when().map(|c| c.id.as_str())).join(" or "),
            Vec::from_iter(when().map(|c| c.label.as_str())).join(" / "),
        ),
    }))
}

/// Whether the column of `var` holds a date.
pub(super) fn is_date(model: &SemanticModel, ts: &TransitionSystem, var: VarId) -> bool {
    let VarKind::Column { entity, column, .. } = &ts.var(var).kind else {
        return false;
    };
    let columns = &model.entities[ts.entity(*entity).key].columns;
    (columns.iter())
        .any(|c| c.name == *column && matches!(c.col_type, ColumnType::Date | ColumnType::DateTime))
}

/// The date a term moves, by one length of time or by several.
fn innermost(value: &Term) -> &Term {
    match value {
        Term::Arith(a) => innermost(&a.lhs),
        plain => plain,
    }
}

/// The marks of the clock that the lines of `guard` leave in its column, where it pins one to a
/// date: the var, and a term each.
pub(in crate::codegen) fn date_marks<'g>(
    model: &SemanticModel,
    ts: &TransitionSystem,
    guard: &'g Guard,
) -> Option<(VarId, Vec<&'g Term>)> {
    // A copy of a `@derived` date moves the date that one moves.
    if let Some((Term::Slot { var, .. }, from)) = guard.calculated_copy() {
        if is_date(model, ts, *var) {
            return Some((*var, vec![from]));
        }
    }
    let dated = dated(model, ts, guard).ok()??;
    let arms = match &guard.pred {
        Pred::Or(arms) => arms.iter().filter_map(|arm| match arm {
            Pred::And(ps) => ps.first(),
            _ => None,
        }),
        date => return Some((dated.var, Vec::from_iter(value(date)))),
    };
    Some((dated.var, arms.filter_map(value).collect()))
}

/// The value a date line leaves.
fn value(date: &Pred) -> Option<&Term> {
    match date {
        Pred::Cmp(_, TsCmp::Eq, value) => Some(value),
        _ => None,
    }
}

/// `sets(UC, E.sent_at == now)` on a column that no rule reads and that is never null: the
/// system has no var for it, and no guard, and the function still writes the date. Each with the
/// param and the column.
pub(in crate::codegen::actions) fn untracked_dates(
    model: &SemanticModel,
    ts: &TransitionSystem,
    action: &Action,
) -> Vec<((usize, String), DateWrite)> {
    let ActionOrigin::UseCase { uc, .. } = action.origin else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ce in model.column_effects.iter().filter(|ce| ce.origin == uc) {
        let SetValue::Time {
            base: TimeBase::Now,
            shift,
        } = &ce.value
        else {
            continue;
        };
        let param = (action.params.iter().enumerate()).position(|(i, p)| {
            ts.entity(p.entity).key == ce.entity && p.role.is_written() && !action.continues(i)
        });
        let id = &model.entities[ce.entity].id;
        if let (Some(p), None) = (param, column_var(ts, id, &ce.column)) {
            let line = DateWrite {
                from: DateFrom::Now,
                minutes: shift.as_ref().map_or(0, Duration::signed_minutes),
                marks: 0,
            };
            out.push(((p, ce.column.clone()), line));
        }
    }
    out
}

/// The cell a date is written to, its param and column, and the condition of each of its lines:
/// `None` for one that always holds.
pub(super) type ChosenDate = ((usize, String), Vec<Option<Expr>>);

/// The dates a function computes so far, each with the param and the column it is written to.
#[derive(Default)]
pub(super) struct Dates {
    of: Vec<(usize, String)>,
    pub(super) held: Vec<DateLocal>,
    /// Those whose bases are being read.
    begun: Vec<(usize, String)>,
}

impl Dates {
    /// Every date, those of row `param` with their columns.
    pub(super) fn by_column(&self, param: usize) -> Vec<(Option<String>, DateLocal)> {
        (self.of.iter().zip(&self.held))
            .map(|((p, column), d)| ((*p == param).then(|| column.clone()), d.clone()))
            .collect()
    }

    /// Adds those of `dates`, from [`Self::by_column`], that are new: `@derived` columns of row
    /// `param`.
    pub(super) fn add(&mut self, param: usize, dates: Vec<(Option<String>, DateLocal)>) {
        for (column, date) in dates.into_iter().skip(self.held.len()) {
            self.of
                .push((param, column.expect("a new date has a column")));
            self.held.push(date);
        }
    }
}

impl Frame<'_> {
    pub(super) fn dated<'g>(&self, guard: &'g Guard) -> Result<Option<Dated<'g>>, Skip> {
        dated(self.cx.model, self.cx.ts, guard).map_err(Skip::Action)
    }

    /// The input that passes the current time.
    pub(super) fn clock_input(&self, inputs: &mut Vec<FnInput>) -> Result<usize, Skip> {
        if let Some(i) = inputs.iter().position(|i| i.clock) {
            return Ok(i);
        }
        let cx = self.cx;
        let ty = (cx.clock).ok_or_else(|| unsupported("a comparison of `now` with no column"))?;
        // An input of a column named so may come later.
        let column = |n: &str| {
            let mut entities = cx.action.params.iter().map(|p| cx.ts.entity(p.entity).key);
            entities.any(|e| {
                let e = &cx.model.entities[e];
                (e.columns.iter()).any(|c| self.name_of_input(&e.id, &c.name) == n)
            })
        };
        let taken = |n: &str| {
            self.rows.iter().any(|r| r.name == n) || inputs.iter().any(|i| i.name == n) || column(n)
        };
        let name = if taken("now") { "current_time" } else { "now" };
        let now = input_index(
            inputs,
            name.to_string(),
            InputType::Value(FieldType::Scalar(ty)),
            "The current time.".to_string(),
        );
        inputs[now].clock = true;
        inputs[now].marks = (0..=i64::from(cx.ts.bounds.int_max)).collect();
        Ok(now)
    }

    /// The date `lines` give the column `target` of the row `p` of `entity`.
    pub(super) fn date(
        &self,
        p: usize,
        entity: &str,
        target: &Field,
        lines: &[DateWrite],
        writes: &BTreeMap<(usize, String), Write>,
        inputs: &mut Vec<FnInput>,
    ) -> Result<Assigned, Skip> {
        let FieldType::Scalar(ty @ (Scalar::Date | Scalar::DateTime)) = target.ty else {
            return Err(unsupported("a date in a column that is no date"));
        };
        if let [DateWrite {
            from: DateFrom::Now,
            minutes: 0,
            ..
        }] = lines
        {
            return Ok(Assigned::Input {
                input: self.clock_input(inputs)?,
                wrap: target.nullable,
            });
        }
        let cell = (p, target.wire.clone());
        let assigned = |d: &DateLocal| Assigned::Local {
            name: d.name.clone(),
            nullable: d.nullable,
            wrap: target.nullable && !d.nullable,
        };
        {
            let mut dates = self.dates.borrow_mut();
            if let Some(i) = dates.of.iter().position(|of| *of == cell) {
                return Ok(assigned(&dates.held[i]));
            }
            if dates.begun.contains(&cell) {
                return Err(unsupported("a cycle of dates between created rows"));
            }
            dates.begun.push(cell.clone());
        }
        let mut out = Vec::new();
        for line in lines {
            let base = self.date_base(line, target, writes, inputs)?;
            if !target.nullable && base.as_ref().is_none_or(Operand::nullable) {
                return Err(unsupported(
                    "a date that may be null in a column, or a state of the row, that holds one",
                ));
            }
            out.push(DateLine {
                when: None,
                base,
                minutes: line.minutes,
                marks: line.marks,
            });
        }
        let mut dates = self.dates.borrow_mut();
        let base = format!(
            "{}_{}_{}",
            self.cx.local_prefix(),
            snake(entity),
            target.wire
        );
        let free =
            |name: &String| (dates.held.iter()).all(|d| type_ident(&d.name) != type_ident(name));
        let name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}_{n}")))
            .find(free)
            .expect("the numbers do not end");
        let held = DateLocal {
            name,
            ty,
            nullable: (out.iter()).any(|l| l.base.as_ref().is_none_or(Operand::nullable)),
            lines: out,
            message: format!(
                "rdra-ish: {entity}.{} leaves the years 1 to 9999",
                target.wire
            ),
        };
        let value = assigned(&held);
        dates.held.push(held);
        dates.of.push(cell);
        Ok(value)
    }

    /// The date `line` moves; `None` for null.
    fn date_base(
        &self,
        line: &DateWrite,
        target: &Field,
        writes: &BTreeMap<(usize, String), Write>,
        inputs: &mut Vec<FnInput>,
    ) -> Result<Option<Operand>, Skip> {
        let input = |i: usize, inputs: &[FnInput]| match inputs[i].ty {
            InputType::Value(FieldType::Scalar(ty)) => Ok(Some(Operand::Input {
                input: i,
                nullable: inputs[i].nullable,
                ty,
            })),
            _ => Err(unsupported("a date from a value that is no date")),
        };
        let (at, column) = match &line.from {
            DateFrom::Null => return Ok(None),
            DateFrom::Now => {
                let now = self.clock_input(inputs)?;
                return input(now, inputs);
            }
            DateFrom::Column(at, column) => (*at, column),
        };
        let same = |field: &Field| {
            (field.ty == target.ty)
                .then_some(())
                .ok_or_else(|| unsupported("a date from a column of another type"))
        };
        match at {
            At::Param(s) => {
                let row = *self
                    .row_of
                    .get(&usize::from(s))
                    .ok_or_else(|| unsupported("a date of a row that is not an argument"))?;
                // The source state keeps the column null.
                let Some(field) = self.field(row, column) else {
                    return Ok(None);
                };
                same(field)?;
                Ok(Some(Operand::Field {
                    row,
                    field: field.clone(),
                }))
            }
            At::Next(s) => {
                let s = usize::from(s);
                let param = &self.cx.action.params[s];
                let row = self.target(s, param, writes)?;
                if row.null.iter().any(|f| f.wire == *column) {
                    return Ok(None);
                }
                let field = (row.fields.iter().find(|f| f.wire == *column))
                    .ok_or_else(|| unsupported("a date from a column with no field"))?;
                same(field)?;
                let from = self.cx.entity_id(s);
                let Draft::Held(held) = self.assign(s, param, &from, field, writes, inputs)? else {
                    return Err(unsupported(
                        "a date from a column the function does not hold",
                    ));
                };
                match held {
                    Assigned::Null => Ok(None),
                    Assigned::Input { input: i, .. } => input(i, inputs),
                    Assigned::From {
                        row,
                        field,
                        adapt: Adapt::Same | Adapt::Wrap,
                    } => Ok(Some(Operand::Field { row, field })),
                    Assigned::Local { name, .. } => Ok(self.date_named(&name)),
                    _ => Err(unsupported(
                        "a date from a column the function does not hold",
                    )),
                }
            }
            At::Bound(_) => Err(unsupported("a date from a quantified row")),
        }
    }

    /// The date the function computes as `name`.
    pub(super) fn date_named(&self, name: &str) -> Option<Operand> {
        let dates = self.dates.borrow();
        let held = dates.held.iter().find(|d| d.name == name)?;
        Some(held.operand())
    }

    /// Gives the lines of the date in `cell` their conditions: `None` where one always holds. A
    /// line that never holds goes, and so do those after one that always does.
    pub(super) fn choose_dates(&self, cell: &(usize, String), when: Vec<Option<Expr>>) {
        let mut dates = self.dates.borrow_mut();
        let Some(at) = dates.of.iter().position(|of| of == cell) else {
            return;
        };
        let held = &mut dates.held[at];
        let mut lines = Vec::new();
        for (mut line, when) in std::mem::take(&mut held.lines).into_iter().zip(when) {
            if when == Some(Expr::False) {
                continue;
            }
            let last = when.is_none();
            line.when = when;
            lines.push(line);
            if last {
                break;
            }
        }
        // The function's condition holds one of them.
        if let Some(last) = lines.last_mut() {
            last.when = None;
        }
        held.lines = lines;
    }
}
