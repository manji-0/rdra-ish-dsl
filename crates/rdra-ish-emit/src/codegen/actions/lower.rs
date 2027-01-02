//! Lowering one action combination to a function: its inputs, rows, assignments, guards, and
//! the event payload it raises.

use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::collections::BTreeSet;

use rdra_ish_core::lifecycle::{Guard, ModelRef, Param, Site};
use rdra_ish_core::model::{ColumnChoice, ConditionKey, EntityKey, FkId, LinkKind, SetValue};
use rdra_ish_syntax::ast::ArithOp;

use super::each::{gather, one_target, Parts, Spread};
use super::pred::Given;
use super::*;
use crate::codegen::ir::{
    Addend, Ceiling, ChangedRows, Chosen, ColumnLimit, Distinct, EachTotal, EventIn, Limit, Local,
    LocalOf, MarkDecl, MarkIn, MarkOut, MarkSource, NamedBy, RaisedEvent, RowKey, StateCondition,
};

mod dates;

pub(in crate::codegen) use dates::date_marks;
pub(super) use dates::{dated, untracked_dates, DateWrite};
use dates::{is_date, ChosenDate, Dates};

/// What every combination of one action shares.
pub(super) struct ActionCx<'a> {
    pub(super) model: &'a SemanticModel,
    pub(super) ts: &'a TransitionSystem,
    pub(super) domain: &'a DomainModel,
    pub(super) action: &'a Action,
    pub(super) declared: &'a BTreeMap<String, Declared<'a>>,
    pub(super) raises: &'a [String],
    pub(super) site: &'a dyn Fn(&LocatedSpan) -> Option<String>,
    pub(super) usecase: &'a str,
    pub(super) steps: Option<(u8, u8)>,
    /// The type of the current time its guards read.
    pub(super) clock: Option<Scalar>,
    pub(super) names: &'a InputNames,
    /// The rows it changes several of (`.each`), whose params are the action's last.
    pub(super) each: Option<&'a Spread>,
}

/// The param of the row that a line of the use case on an entity, with the `.role(..)` selectors,
/// writes: the row of the role it names, else the use case's own.
pub(super) fn written_param(
    model: &SemanticModel,
    ts: &TransitionSystem,
    action: &Action,
    (uc, entity, by): (UseCaseKey, EntityKey, &[String]),
) -> Option<usize> {
    let role = model.role_written(uc, entity, by);
    (action.params.iter().enumerate()).position(|(p, param)| {
        ts.entity(param.entity).key == entity
            && match (role, param.role) {
                (Some(role), ParamRole::Parent { key }) => {
                    model.key_named(model.foreign_key(key), role)
                }
                (Some(_), _) => false,
                (None, of) => of.is_written() && !action.continues(p),
            }
    })
}

/// The arms a function takes of each param's state tag: `(from, to)` by value names.
pub(super) type TagArms = BTreeMap<usize, Vec<(String, String)>>;

/// The arms a function takes of each second lifecycle column it chose a target of, by
/// `(param, var)`.
pub(super) type ColumnArms = BTreeMap<(usize, VarId), Vec<(String, String)>>;

/// Lowers one combination of source states (`picked`) and chosen arms to the function `name`:
/// `arms` of each param's tag, `columns` of each second lifecycle column with a choice, and
/// `tag_choices` the params whose tag target is a choice among arms from one state.
/// Declares the run marks it takes and leaves in `marks`.
pub(super) fn function(
    cx: &ActionCx<'_>,
    picked: &[&Source<'_>],
    arms: &BTreeMap<usize, Vec<(String, String)>>,
    columns: &ColumnArms,
    tag_choices: &[usize],
    name: &str,
    marks: &mut Vec<MarkDecl>,
) -> Result<FnDecl, Skip> {
    // The fresh-name suffixes follow this order: marks, then the event, then the rows.
    let mut taken: Vec<String> = Vec::new();
    let (marks_in, mark_of) = cx.marks_in(marks, &mut taken)?;
    let (event_in, raised_on) = cx.event_in(&mut taken)?;
    let (rows, row_of) = cx.row_params(picked, &mut taken);
    cx.names.take(taken);
    let f = Frame {
        cx,
        picked,
        arms,
        columns,
        tag_choices,
        rows,
        row_of,
        mark_of,
        raised_on,
        dates: RefCell::default(),
    };
    let mut effects = cx.effects()?;
    // A second lifecycle column with a choice moves only by the arms to the chosen target.
    for ((p, var), a) in columns {
        if let VarKind::Column { column, .. } = &cx.ts.var(*var).kind {
            effects
                .writes
                .insert((*p, column.clone()), Write::Switch(a.clone()));
        }
    }

    let mut inputs: Vec<FnInput> = Vec::new();
    let mut checks: Vec<ArgCheck> = Vec::new();
    f.mark_row_checks(&mut checks)?;
    let mut doc = cx.doc();
    let drafts = f.outputs(&effects, &mut inputs, &mut checks)?;
    let (mut outputs, mut locals) = f.calculate(drafts, &mut inputs, &mut doc)?;
    f.check_lists(&outputs, &inputs)?;
    cx.limit_inputs(&outputs, &mut inputs);
    let targets = cx.targets(&outputs);
    // First, so that a value the model does not list is refused as one, not by the `.when` of
    // another.
    let mut conditions = cx.choice_conditions(&effects.choices, &mut inputs, &outputs)?;
    let (guards, elems) = f.conditions(&targets, &outputs, &locals, &mut inputs, &mut checks)?;
    // A sum is tested once it is known to be in its column's range, which every language holds.
    let (of_sums, guards): (Vec<_>, Vec<_>) =
        (guards.into_iter()).partition(|c| c.expr.reads_sum());
    conditions.extend(guards);
    conditions.extend(cx.number_ceilings(&effects.numbers, &inputs, &outputs)?);
    conditions.extend(f.sum_conditions(&outputs, &inputs, &locals));
    conditions.extend(cx.limit_conditions(&outputs, &inputs, &locals)?);
    conditions.extend(of_sums);
    // A number is calculated once the conditions that need none of them hold.
    conditions.sort_by_key(|c| locals.iter().any(|l| c.expr.reads_local(&l.name)));
    f.raised_on_checks(&mut checks)?;
    let distinct = f.distinct()?;
    let raised = f.raised(&effects.raised_at, &inputs, &outputs)?;
    let marks_out = f.marks_out(&effects.runs, &inputs, &outputs, marks)?;
    let chosen = f.chosen();
    let state_conditions = f.state_conditions();
    let of_rows = f.each_parts(&mut locals)?;
    let (mut rows, dates) = (f.rows, f.dates.into_inner().held);
    let mut elems = elems;
    let each = of_rows
        .zip(cx.each)
        .map(|((matches, keys, totals), spread)| {
            let parts = Parts {
                rows: &mut rows,
                outputs: &mut outputs,
                conditions: &mut conditions,
                inputs: &mut inputs,
            };
            let gathered = gather(spread, parts, matches, keys, totals);
            // The rows a quantifier binds are numbered after these, as they were.
            elems.splice(0..0, gathered.elems);
            gathered.each
        });
    if let Some(each) = &each {
        let of_list =
            |r: &dyn Fn(usize) -> bool| each.lists().any(|list: &ChangedRows| r(list.elem));
        let reads =
            |r| locals.iter().any(|l| l.reads_row(r)) || dates.iter().any(|d| d.reads_row(r));
        if of_list(&reads) {
            return Err(unsupported(
                "a number or a date it calculates for each row of `.each`",
            ));
        }
    }
    Ok(FnDecl {
        name: name.to_string(),
        usecase: cx.usecase.to_string(),
        action: cx.action.name.clone(),
        step: cx.steps,
        chosen,
        elems,
        marks_in,
        marks_out,
        doc,
        rows,
        inputs,
        checks,
        distinct,
        conditions,
        state_conditions,
        locals,
        dates,
        outputs,
        each,
        raises: raised,
        event_in,
        result: format!("{name}Result"),
    })
}

/// The value `wire` of a column's enum.
fn enum_value(wire: &str) -> EnumValue {
    EnumValue {
        ident: type_ident(wire),
        wire: wire.to_string(),
        label: None,
    }
}

/// The input that `outputs` write to `column` of row `param`, where they write one.
fn written_input(outputs: &[RowOut], param: usize, column: &str) -> Option<usize> {
    outputs.iter().find_map(|o| match &o.kind {
        OutKind::Row { fields, .. } if o.param == param => {
            fields.iter().find_map(|(t, a)| match a {
                Assigned::Input { input, .. } if t.wire == column => Some(*input),
                _ => None,
            })
        }
        _ => None,
    })
}

/// Whether a row of `outputs`, or one of `locals`, reads the local `name`.
fn read_local(name: &str, outputs: &[RowOut], locals: &[Local]) -> bool {
    let rows = outputs.iter().flat_map(|o| match &o.kind {
        OutKind::Row { fields, .. } => fields.as_slice(),
        OutKind::Deleted { .. } => &[],
    });
    (locals.iter()).any(|l| l.left.reads_local(name) || l.right.reads_local(name))
        || rows.into_iter().any(|(_, a)| match a {
            Assigned::Local { name: n, .. } => n == name,
            Assigned::SumOf { base, amount, .. } => {
                base.reads_local(name) || amount.reads_local(name)
            }
            Assigned::Derived { expr, fails, .. } => {
                expr.reads_local(name) || fails.as_ref().is_some_and(|e| e.reads_local(name))
            }
            _ => false,
        })
}

/// Why a use case that raises or handles a counted event is not printed: a pending count is
/// a runtime queue, not a fact of the model (docs/design/counted-events.md).
const COUNTED: &str = "a counted event (triggers(..).counted(k))";

fn unsupported(why: &str) -> Skip {
    Skip::Action(why.to_string())
}

/// `base`, or `base_2`, `base_3`, ... for the first not yet taken; marks it taken.
fn fresh(base: String, taken: &mut Vec<String>) -> String {
    let mut n = base.clone();
    let mut i = 2;
    while taken.contains(&n) {
        n = format!("{base}_{i}");
        i += 1;
    }
    taken.push(n.clone());
    n
}

/// What the effects write, per (param, column), and the marks they leave.
struct Effects {
    writes: BTreeMap<(usize, String), Write>,
    deleted: Vec<usize>,
    /// The run mark each param is left at: `(param, step)`, step 0 for none.
    runs: Vec<(usize, u8)>,
    /// The Int columns whose value the caller passes.
    numbers: Vec<(usize, String)>,
    /// The columns whose value the caller passes from a part of the values.
    choices: Vec<ListedChoice>,
    /// The rows each raise marks: `(event id, param)`.
    raised_at: Vec<(String, usize)>,
}

/// A column the caller gives one of some listed values (`chooses(UC, E.column, value)` lines).
struct ListedChoice {
    param: usize,
    column: String,
    values: Vec<String>,
}

/// `(param, event field holding its id)` per row an event was raised on.
type RaisedOn = Vec<(usize, String)>;

/// The id of the row the step creates at param `p`, by its key over several columns: where
/// Where a created row's key column `part` gets its value from in `outputs`; `None` when it is
/// not an input, a parent's id, a literal or a mark.
fn created_part(p: usize, part: &Field, outputs: &[RowOut]) -> Option<MarkSource> {
    let fields = outputs.iter().find_map(|o| match &o.kind {
        OutKind::Row { fields, .. } if o.param == p => Some(fields),
        _ => None,
    })?;
    let (_, assigned) = fields.iter().find(|(t, _)| t.wire == part.wire)?;
    match assigned {
        Assigned::Input { input, wrap: false } => Some(MarkSource::Input(*input)),
        Assigned::ParentId {
            row,
            field,
            wrap: false,
        } => Some(MarkSource::Row {
            row: *row,
            field: field.clone(),
        }),
        Assigned::Lit { lit, wrap: false } => Some(MarkSource::Lit {
            lit: lit.clone(),
            ty: part.ty.clone(),
        }),
        Assigned::MarkId { mark, wrap: false } => Some(MarkSource::Mark(*mark)),
        _ => None,
    }
}

/// The parts of a created row's composite key `key` for action param `p`, with the source
/// `outputs` takes each column from. `None` when one is not an input, a parent's id, a literal or
/// a mark.
fn created_key(p: usize, key: &RowKey, outputs: &[RowOut]) -> Option<MarkSource> {
    let parts = key
        .parts
        .iter()
        .map(|part| Some((part.clone(), created_part(p, part, outputs)?)))
        .collect::<Option<_>>()?;
    Some(MarkSource::Key {
        ty: key.ty.clone(),
        parts,
    })
}

/// The state and type a written row ends in.
struct Target {
    ty: String,
    tag: Option<(String, EnumValue)>,
    fields: Vec<Field>,
    /// The columns the state keeps null.
    null: Vec<Field>,
}

impl ActionCx<'_> {
    fn entity_id(&self, p: usize) -> String {
        self.model.entities[self.ts.entity(self.action.params[p].entity).key]
            .id
            .clone()
    }

    /// How a row of `entity` names itself in a run mark or an event. A key over several
    /// columns is one only when the system tracks no column of it but its keys to parents: a
    /// deleted row's mark or raise outlives what the state holds of the row.
    fn id_of(&self, entity: &str) -> Option<RowKey> {
        let fields = match self.declared.get(entity)? {
            Declared::Record(r) => &r.fields,
            Declared::Sum(s) => &s.row_fields,
        };
        let key = self.domain.row_key(entity, fields)?;
        let tracked = |f: &Field| {
            self.ts.var_ids().any(|v| {
                matches!(&self.ts.var(v).kind, VarKind::Column { entity: e, column, .. }
                    if self.ts.entity(*e).id == entity && *column == f.wire)
            })
        };
        (key.column().is_some() || !key.parts.iter().any(tracked)).then_some(key)
    }

    /// Whether `value` of `var` is a mark of the model's clock ([`time_column`]).
    fn is_mark(&self, var: VarId, value: Value) -> bool {
        time_column(self.model, self.ts, var).is_some()
            && self.ts.var(var).domain.number(value).is_some()
    }

    /// The marks the use case writes to the Date or DateTime column `column` of param `p`: its
    /// start value on a created row that no effect gives one.
    fn marks_written(&self, p: usize, column: &str) -> Vec<i64> {
        let ts = self.ts;
        let of_column = |var: &VarId| {
            matches!(&ts.var(*var).kind, VarKind::Column { entity, column: c, .. }
                if *entity == self.action.params[p].entity && c == column)
        };
        let Some(var) = ts.var_ids().find(of_column) else {
            return Vec::new();
        };
        let written = self.action.effects.iter().find_map(|e| match e {
            Effect::Assign {
                var: v,
                param,
                rhs: Rhs::Lit(x),
                ..
            } if *v == var && usize::from(*param) == p => Some(vec![*x]),
            Effect::Choose {
                var: v,
                param,
                values,
                ..
            } if *v == var && usize::from(*param) == p => {
                Some(values.iter().map(|c| c.value).collect())
            }
            _ => None,
        });
        written
            .unwrap_or_else(|| vec![ts.var(var).base])
            .into_iter()
            .filter(|v| self.is_mark(var, *v))
            .filter_map(|v| ts.var(var).domain.number(v))
            .collect()
    }

    /// The conditions on the values the caller picks from a list: each is one the model lists.
    /// Notes the list on the input.
    fn choice_conditions(
        &self,
        choices: &[ListedChoice],
        inputs: &mut [FnInput],
        outputs: &[RowOut],
    ) -> Result<Vec<CondGuard>, Skip> {
        let mut out = Vec::new();
        for choice in choices {
            // A copy into the column takes the place of the choice.
            let Some(input) = written_input(outputs, choice.param, &choice.column) else {
                continue;
            };
            let entity = self.entity_id(choice.param);
            let InputType::Value(FieldType::Enum(enum_ty)) = &inputs[input].ty else {
                return Err(unsupported("listed values of a column that has no values"));
            };
            let declared = self.domain.enums.iter().find(|e| e.name == *enum_ty);
            if declared.is_some_and(|e| e.values.len() == choice.values.len()) {
                continue;
            }
            let one_of = (choice.values.iter())
                .map(|wire| Expr::InputEnumEq {
                    input,
                    nullable: inputs[input].nullable,
                    enum_ty: enum_ty.clone(),
                    value: enum_value(wire),
                })
                .collect();
            out.push(CondGuard {
                id: format!("Choice_{entity}_{}", choice.column),
                label: format!(
                    "{entity}.{} is {}",
                    choice.column,
                    choice.values.join(" or ")
                ),
                expr: Expr::Or(one_of),
                site: None,
            });
            inputs[input].listed = choice.values.clone();
        }
        Ok(out)
    }

    /// The greatest number the model was checked with in `entity.column`.
    fn most_of(&self, entity: &str, column: &str) -> i64 {
        let of = (self.ts.vars().iter()).find(|v| {
            matches!(&v.kind, VarKind::Column { entity: e, column: c, .. }
                if self.ts.entity(*e).id == entity && c == column)
        });
        let ints = of.and_then(|v| v.ints());
        ints.map_or(i64::from(self.ts.bounds.int_max), |ints| ints.most())
    }

    /// The conditions on the numbers the caller passes: each is a value the model was checked
    /// with, or at most what the project raises the column's ceiling to.
    fn number_ceilings(
        &self,
        numbers: &[(usize, String)],
        inputs: &[FnInput],
        outputs: &[RowOut],
    ) -> Result<Vec<CondGuard>, Skip> {
        let mut out = Vec::new();
        for (p, column) in numbers {
            // Its own range is the condition, and no bound of the check is one.
            if self.has_range(&self.entity_id(*p), column) {
                continue;
            }
            let Some(input) = written_input(outputs, *p, column) else {
                continue;
            };
            let InputType::Value(FieldType::Scalar(
                ty @ (Scalar::Int | Scalar::Money | Scalar::Decimal),
            )) = inputs[input].ty
            else {
                return Err(unsupported(
                    "a value of a compared column that is not a number",
                ));
            };
            let entity = self.entity_id(*p);
            out.push(CondGuard {
                id: format!("Ceiling_{entity}_{column}"),
                label: format!("{entity}.{column} is from 0 to its ceiling"),
                expr: Expr::ValueCeiling {
                    value: Operand::Input {
                        input,
                        nullable: inputs[input].nullable,
                        ty,
                    },
                    ceiling: Ceiling {
                        entity,
                        column: column.clone(),
                        top: self.most_of(&self.entity_id(*p), column),
                        set: None,
                    },
                },
                site: None,
            });
        }
        Ok(out)
    }

    /// Whether the column `column` of `entity` has a `@range`.
    fn has_range(&self, entity: &str, column: &str) -> bool {
        (self.model.entities.iter().filter(|(_, e)| e.id == entity))
            .flat_map(|(_, e)| &e.columns)
            .any(|c| c.name == column && c.range.is_some())
    }

    /// Whether `pred` bounds a column with a `@range`.
    fn on_range(&self, pred: &Pred) -> bool {
        pred.terms().any(|t| match t {
            Term::Slot { var, .. } => match &self.ts.var(*var).kind {
                VarKind::Column { entity, column, .. } => {
                    self.has_range(&self.ts.entity(*entity).id, column)
                }
                _ => false,
            },
            _ => false,
        })
    }

    /// The columns the function writes that have a limit of their own, each with what it gets.
    /// A foreign key has none: the row it names meets its key's.
    fn limited<'o>(
        &'o self,
        outputs: &'o [RowOut],
    ) -> impl Iterator<Item = (&'o Limit, &'o Field, &'o Assigned, String)> {
        outputs.iter().flat_map(move |o| {
            let fields: &[(Field, Assigned)] = match &o.kind {
                OutKind::Row { fields, .. } => fields,
                OutKind::Deleted { .. } => &[],
            };
            let entity = self.entity_id(o.param);
            let key = self.ts.entity(self.action.params[o.param].entity).key;
            fields.iter().filter_map(move |(target, assigned)| {
                let foreign = (self.model.foreign_keys()).any(|(_, fk)| {
                    fk.child == key && fk.columns.iter().any(|(c, _)| *c == target.wire)
                });
                let limit = target.limit.as_ref().filter(|_| !foreign)?;
                Some((limit, target, assigned, entity.clone()))
            })
        })
    }

    /// What the names of the numbers a function calculates begin with. No row, input or event of
    /// any function begins with it, since those are named after the names of the model.
    fn local_prefix(&self) -> String {
        let entities = self.model.entities.values();
        let columns = (entities.clone()).flat_map(|e| e.columns.iter().map(|c| c.name.as_str()));
        let names: Vec<String> = (entities.map(|e| e.id.as_str()))
            .chain(self.model.events.values().map(|e| e.id.as_str()))
            .chain(columns)
            .map(|name| type_ident(name).to_lowercase())
            .collect();
        std::iter::once("written".to_string())
            .chain((2..).map(|n| format!("written{n}")))
            .find(|prefix| !names.iter().any(|name| name.starts_with(prefix)))
            .expect("the numbers do not end")
    }

    /// Says what each input takes: what every column it is written to does.
    fn limit_inputs(&self, outputs: &[RowOut], inputs: &mut [FnInput]) {
        for (limit, _, assigned, _) in self.limited(outputs) {
            if let Assigned::Input { input, .. } = assigned {
                let known = &mut inputs[*input].limit;
                *known = Some(
                    known
                        .as_ref()
                        .map_or_else(|| limit.clone(), |l| l.and(limit)),
                );
            }
        }
    }

    /// The conditions that each column the function writes holds a value of its `@range`, or a
    /// text of its length and its `@format`.
    fn limit_conditions(
        &self,
        outputs: &[RowOut],
        inputs: &[FnInput],
        locals: &[Local],
    ) -> Result<Vec<CondGuard>, Skip> {
        let int_max = self.ts.bounds.int_max;
        let mut out: Vec<CondGuard> = Vec::new();
        let parts = self
            .limited(outputs)
            .flat_map(|(limit, target, assigned, entity)| {
                let of = move |part| (part, target, assigned, entity.clone());
                limit.parts().into_iter().map(of)
            });
        for (limit, target, assigned, entity) in parts {
            let tracked = (self.ts.var_ids()).find(|v| {
                let v = *v;
                matches!(&self.ts.var(v).kind, VarKind::Column { entity: e, column, .. }
                    if self.ts.entity(*e).id == entity && *column == target.wire
                        && matches!(self.ts.var(v).domain, Domain::Int(_) | Domain::NullableInt(_)))
            });
            let numbers = || {
                let ints = tracked.and_then(|v| self.ts.var(v).ints());
                ints.into_iter()
                    .flat_map(|ints| ints.iter().collect::<Vec<_>>())
            };
            let most = || numbers().max().unwrap_or_default();
            let checked = match &limit {
                Limit::Range(range) if tracked.is_some() => match range.explored(numbers()) {
                    Some((_, max)) => max.unwrap_or(i64::MAX).min(most()),
                    // The model ran this step on numbers the column does not take.
                    None => {
                        return Err(Skip::Action(format!(
                            "a write to {entity}.{}, whose {range} holds none of the numbers 0..{int_max} the model was checked at (raise --int-range-max)",
                            target.wire
                        )))
                    }
                },
                _ => i64::MIN,
            };
            let column = ColumnLimit {
                entity,
                column: target.wire.clone(),
                limit,
                checked,
            };
            let (ty, id) = match &target.ty {
                FieldType::Scalar(s) => (*s, false),
                FieldType::Id(name) => (self.domain.id_repr(name), true),
                FieldType::Enum(_) => continue,
            };
            let takes = |value| Expr::Takes {
                value,
                ty,
                id,
                column: column.clone(),
            };
            let expr = match assigned {
                Assigned::Input { input, .. } => takes(Operand::Input {
                    input: *input,
                    nullable: inputs[*input].nullable,
                    ty,
                }),
                // Also from a column of a narrower limit: a row loaded from a store may be
                // outside it, and `[code.ceilings]` may lower this one.
                Assigned::From { row, field, .. } => takes(Operand::Field {
                    row: *row,
                    field: field.clone(),
                }),
                Assigned::Sum { row, field, k } => Expr::SumTaken {
                    base: Amount::Field {
                        row: *row,
                        field: field.clone(),
                    },
                    add: Addend::Number(*k),
                    column: column.clone(),
                },
                Assigned::SumOf {
                    base,
                    amount,
                    minus,
                } => Expr::SumTaken {
                    base: base.clone(),
                    add: Addend::Amount {
                        amount: amount.clone(),
                        minus: *minus,
                        signed: signed(amount, inputs, locals),
                    },
                    column: column.clone(),
                },
                Assigned::Local { name, .. } => takes(held(name, locals)),
                // `check` refuses a literal outside the limit.
                _ => continue,
            };
            let id = column.id();
            match out.iter_mut().find(|c| c.id == id) {
                // Two rows of one entity.
                Some(known) => {
                    let first = std::mem::replace(&mut known.expr, Expr::True);
                    known.expr = Expr::And(vec![first, expr]);
                }
                None => out.push(CondGuard {
                    id,
                    label: column.label(),
                    expr,
                    site: None,
                }),
            }
        }
        Ok(out)
    }

    /// Declares the mark of `entity` at `step` in `marks`; returns its type.
    fn declare_mark(
        &self,
        marks: &mut Vec<MarkDecl>,
        entity: &str,
        step: u8,
        id_ty: String,
    ) -> String {
        let ty = format!(
            "{}{}Mark{step}",
            type_ident(self.usecase),
            type_ident(entity)
        );
        marks.push(MarkDecl {
            name: ty.clone(),
            usecase: self.usecase.to_string(),
            entity: entity.to_string(),
            step,
            id_ty,
        });
        ty
    }

    /// The marks of earlier steps, each an argument; `mark_of` maps a param to its mark.
    fn marks_in(
        &self,
        marks: &mut Vec<MarkDecl>,
        taken: &mut Vec<String>,
    ) -> Result<(Vec<MarkIn>, BTreeMap<usize, usize>), Skip> {
        let mut marks_in: Vec<MarkIn> = Vec::new();
        let mut mark_of: BTreeMap<usize, usize> = BTreeMap::new();
        for (p, param) in self.action.params.iter().enumerate() {
            let of_run =
                matches!(param.role, ParamRole::Earlier { .. }) || self.action.continues(p);
            if let (true, Some((this, _))) = (of_run, self.steps) {
                // Every step takes the marks of the run with it: a row an earlier step wrote is
                // at the step before this one, whichever step wrote it.
                let step = this - 1;
                let entity = self.entity_id(p);
                let key = self.id_of(&entity).ok_or_else(|| {
                    unsupported("a run mark on an entity with no key to name its row by")
                })?;
                let ty = self.declare_mark(marks, &entity, step, key.ty);
                mark_of.insert(p, marks_in.len());
                marks_in.push(MarkIn {
                    name: fresh(format!("{}_mark", snake(&entity)), taken),
                    ty,
                    param: p,
                });
            }
        }
        Ok((marks_in, mark_of))
    }

    /// The event a triggered use case runs on: the `Raised` guard names it and its row.
    /// `raised_on` pairs each such row's param with the event field holding its id.
    fn event_in(&self, taken: &mut Vec<String>) -> Result<(Option<EventIn>, RaisedOn), Skip> {
        let mut event_in: Option<EventIn> = None;
        let mut raised_on: RaisedOn = Vec::new();
        for guard in &self.action.guards {
            let GuardWhy::Raised { event } = guard.why else {
                continue;
            };
            if let Pred::Cmp(Term::Slot { var, .. }, ..) = &guard.pred {
                if let VarKind::Raised {
                    handler: Some(_), ..
                } = &self.ts.var(*var).kind
                {
                    return Err(unsupported(COUNTED));
                }
            }
            let Pred::Cmp(
                Term::Slot {
                    at: At::Param(p), ..
                },
                TsCmp::Eq,
                _,
            ) = &guard.pred
            else {
                return Err(unsupported(
                    "an event guard in a form the generator does not print",
                ));
            };
            let id = self.model.events[event].id.clone();
            if event_in.as_ref().is_some_and(|e| e.event != id) {
                return Err(unsupported("a step that two events order"));
            }
            let name = fresh(snake(&id), taken);
            event_in.get_or_insert(EventIn {
                name,
                ty: type_ident(&id),
                event: id.clone(),
            });
            let entity = self.entity_id(usize::from(*p));
            if self.id_of(&entity).is_none() {
                return Err(unsupported(
                    "an event raised on an entity with no key to name its row by",
                ));
            }
            raised_on.push((usize::from(*p), format!("{}_id", snake(&entity))));
        }
        Ok((event_in, raised_on))
    }

    /// Row params: every param but a created one or an earlier step's is an argument.
    fn row_params(
        &self,
        picked: &[&Source<'_>],
        taken: &mut Vec<String>,
    ) -> (Vec<RowParam>, BTreeMap<usize, usize>) {
        let mut row_of: BTreeMap<usize, usize> = BTreeMap::new();
        let mut rows: Vec<RowParam> = Vec::new();
        for (p, param) in self.action.params.iter().enumerate() {
            if param.role == ParamRole::New
                || matches!(param.role, ParamRole::Earlier { .. }) && !self.guard_reads(p)
            {
                continue;
            }
            let base = match param.role {
                ParamRole::Parent { key } if self.action.writes_by_role(p) => self.role_name(key),
                ParamRole::Parent { .. } => format!("parent_{}", snake(&self.entity_id(p))),
                ParamRole::Triggered => format!("raised_{}", snake(&self.entity_id(p))),
                _ => snake(&self.entity_id(p)),
            };
            row_of.insert(p, rows.len());
            rows.push(RowParam {
                name: fresh(base, taken),
                param: Some(p),
                state: picked[p].variant.and_then(|v| {
                    let tag = match self.declared.get(&self.entity_id(p)) {
                        Some(Declared::Sum(sum)) => sum.tag.wire.clone(),
                        _ => return None,
                    };
                    Some((tag, v.value.wire.clone()))
                }),
                entity: self.entity_id(p),
                ty: picked[p].ty.clone(),
                fields: picked[p].fields.clone(),
                always_null: picked[p].always_null.clone(),
                any_state: false,
                named_by: None,
            });
        }
        for p in 0..self.action.params.len() {
            if let (Some(&r), Some(by)) = (row_of.get(&p), self.named_by(p, &rows, &row_of)) {
                rows[r].named_by = Some(by);
            }
        }
        (rows, row_of)
    }

    /// What the inputs of the columns of row `p` are named after: its role, where it has one, so
    /// that two rows of one entity take a value each.
    fn input_base(&self, p: usize) -> String {
        match self.action.params[p].role {
            ParamRole::Parent { key } if self.action.writes_by_role(p) => self.role_name(key),
            _ => self.entity_id(p),
        }
    }

    /// The name of a row written by the role of the key `fk`, which its column has too
    /// (`debit_id`).
    fn role_name(&self, fk: FkId) -> String {
        snake(self.model.key_role(self.model.foreign_key(fk)))
    }

    /// Where the id of the row `p` is, when the use case writes it by its role and a row it loads
    /// has that key.
    fn named_by(
        &self,
        p: usize,
        rows: &[RowParam],
        row_of: &BTreeMap<usize, usize>,
    ) -> Option<NamedBy> {
        if !self.action.writes_by_role(p) {
            return None;
        }
        self.action.guards.iter().find_map(|g| {
            let Pred::Cmp(Term::Slot { var, at }, TsCmp::Eq, Term::Index(At::Param(q))) = &g.pred
            else {
                return None;
            };
            let (VarKind::Owner { fk, .. }, At::Param(c)) = (&self.ts.var(*var).kind, at) else {
                return None;
            };
            let [(column, _)] = self.model.foreign_key(*fk).columns.as_slice() else {
                return None;
            };
            let row = *row_of.get(&usize::from(*c))?;
            let field = (rows[row].fields.iter()).find(|f| f.wire == *column && !f.wrapped)?;
            (g.why == GuardWhy::Owner && usize::from(*q) == p).then(|| NamedBy {
                row,
                field: field.clone(),
            })
        })
    }

    /// The param of the row that a line of the use case on `entity` with the selectors `by`
    /// writes: the one of its role, or the use case's own.
    fn row_written(&self, uc: UseCaseKey, entity: EntityKey, by: &[String]) -> Option<usize> {
        written_param(self.model, self.ts, self.action, (uc, entity, by))
    }

    /// Whether a guard other than the run mark reads param `p`: an earlier step's row it
    /// reads is an argument beside its mark, as it is now (the run's rows are read as they
    /// are when the step runs).
    fn guard_reads(&self, p: usize) -> bool {
        let at_p = |t: &Term| {
            matches!(t, Term::Slot { at: At::Param(q), .. } | Term::Index(At::Param(q))
                if usize::from(*q) == p)
        };
        self.action
            .guards
            .iter()
            .filter(|g| !matches!(g.why, GuardWhy::Run { .. }))
            .any(|g| g.pred.terms().any(at_p))
    }

    fn effects(&self) -> Result<Effects, Skip> {
        let ts = self.ts;
        let mut writes: BTreeMap<(usize, String), Write> = BTreeMap::new();
        let mut deleted: Vec<usize> = Vec::new();
        let mut runs: Vec<(usize, u8)> = Vec::new();
        let mut numbers: Vec<(usize, String)> = Vec::new();
        let mut choices: Vec<ListedChoice> = Vec::new();
        let mut raised_at: Vec<(String, usize)> = Vec::new();
        for effect in &self.action.effects {
            match effect {
                Effect::Create { .. } => {}
                Effect::Delete { param } => deleted.push(usize::from(*param)),
                Effect::Transition {
                    var,
                    param,
                    offset: Some(k),
                    ..
                } => {
                    let VarKind::Column { column, .. } = &ts.var(*var).kind else {
                        return Err(unsupported("an addition to a var that is not a column"));
                    };
                    writes.insert((usize::from(*param), column.clone()), Write::Add(*k));
                }
                Effect::Transition {
                    var,
                    param,
                    arms: a,
                    ..
                } => {
                    let p = usize::from(*param);
                    if let VarKind::Raised {
                        handler: Some(_), ..
                    } = &ts.var(*var).kind
                    {
                        return Err(unsupported(COUNTED));
                    }
                    let VarKind::Column { column, .. } = &ts.var(*var).kind else {
                        return Err(unsupported("a transition of a var that is not a column"));
                    };
                    // A flat row of a list holds its tag as any other column.
                    let in_list = self.each.is_some_and(|e| e.is_row(p));
                    if let Some(to) = one_target(a).filter(|_| in_list) {
                        let write = literal(&ts.var(*var).domain, to)
                            .ok_or_else(|| unsupported("a value the generator does not print"))?;
                        writes.insert((p, column.clone()), write);
                        continue;
                    }
                    let is_tag = !in_list
                        && matches!(self.declared.get(&self.entity_id(p)),
                        Some(Declared::Sum(sum)) if sum.tag.wire == *column);
                    if !is_tag {
                        let domain = &ts.var(*var).domain;
                        if domain.names().is_none() {
                            return Err(unsupported(
                                "a transition on a column that is not an enum",
                            ));
                        }
                        let named = a
                            .iter()
                            .map(|arm| {
                                let v = |x: Value| {
                                    domain
                                        .name(x)
                                        .expect("an arm names declared values")
                                        .to_string()
                                };
                                (v(arm.from), v(arm.to))
                            })
                            .collect();
                        writes.insert((p, column.clone()), Write::Switch(named));
                    }
                }
                Effect::Assign {
                    var, param, rhs, ..
                } => {
                    let p = usize::from(*param);
                    match (&ts.var(*var).kind, rhs) {
                        (VarKind::Column { column, .. }, Rhs::Lit(v)) if self.is_mark(*var, *v) => {
                            writes.insert((p, column.clone()), Write::Input);
                        }
                        (VarKind::Column { column, .. }, Rhs::Lit(v)) => {
                            let w = literal(&ts.var(*var).domain, *v).ok_or_else(|| {
                                unsupported("a value the generator does not print")
                            })?;
                            writes.insert((p, column.clone()), w);
                        }
                        (VarKind::Owner { fk, .. }, Rhs::Param(q)) => {
                            let fk = self.model.foreign_key(*fk);
                            let [(child_col, parent_col)] = fk.columns.as_slice() else {
                                return Err(unsupported("a key over several columns"));
                            };
                            writes.insert(
                                (p, child_col.clone()),
                                Write::Parent(usize::from(*q), parent_col.clone()),
                            );
                        }
                        // An optional key the step leaves or makes unlinked: its column is null.
                        (VarKind::Owner { fk, .. }, Rhs::Lit(v)) if *v == Value::NULL => {
                            let fk = self.model.foreign_key(*fk);
                            let [(child_col, _)] = fk.columns.as_slice() else {
                                return Err(unsupported("a key over several columns"));
                            };
                            writes.insert((p, child_col.clone()), Write::Null);
                        }
                        (VarKind::Run { .. }, Rhs::Lit(v)) => runs.push((p, v.0)),
                        (VarKind::Raised { event, .. }, Rhs::Lit(v)) if *v == Value::TRUE => {
                            raised_at.push((event.clone(), p));
                        }
                        (VarKind::Raised { .. }, _) => {}
                        (VarKind::Prop { .. }, _) => {
                            return Err(unsupported("drives a comparison proposition"))
                        }
                        _ => return Err(unsupported("an assignment the generator does not print")),
                    }
                }
                Effect::Choose {
                    var, param, values, ..
                } => {
                    let VarKind::Column { column, .. } = &ts.var(*var).kind else {
                        return Err(unsupported("a choice of a value that is not a column"));
                    };
                    let domain = &ts.var(*var).domain;
                    let offered = ts.var(*var).offered(ts).count();
                    let all = values.len() == offered;
                    let present = domain.has_null()
                        && values.len() + 1 == offered
                        && values.iter().all(|c| c.value != Value::NULL);
                    let marks = values
                        .iter()
                        .filter(|c| self.is_mark(*var, c.value))
                        .count();
                    let w = match domain {
                        _ if marks > 0 && marks == values.len() => Write::Input,
                        _ if marks > 0 => Write::InputOrNull,
                        Domain::Nullable if matches!(&values[..], [c] if c.value == Value::PRESENT) => {
                            Write::Input
                        }
                        Domain::Enum(_) | Domain::Bool if all => Write::Input,
                        Domain::NullableEnum(_) | Domain::NullableBool if present => Write::Input,
                        Domain::NullableInt(_) if present => {
                            numbers.push((usize::from(*param), column.clone()));
                            Write::Input
                        }
                        Domain::Int(_) if all => {
                            numbers.push((usize::from(*param), column.clone()));
                            Write::Input
                        }
                        Domain::NullableInt(_) if all => {
                            numbers.push((usize::from(*param), column.clone()));
                            Write::InputOrNull
                        }
                        // Every value, null among them: the caller may pass null.
                        Domain::Nullable | Domain::NullableEnum(_) | Domain::NullableBool
                            if all =>
                        {
                            Write::InputOrNull
                        }
                        // The one value on offer is what the function writes.
                        _ if values.len() == 1 => literal(domain, values[0].value)
                            .ok_or_else(|| unsupported("a value the generator does not print"))?,
                        // The values of `chooses(UC, E.column, value)` lines, none of them null.
                        Domain::Enum(_) | Domain::NullableEnum(_)
                            if values.iter().all(|c| domain.name(c.value).is_some()) =>
                        {
                            choices.push(ListedChoice {
                                param: usize::from(*param),
                                column: column.clone(),
                                values: (values.iter())
                                    .filter_map(|c| domain.name(c.value))
                                    .map(str::to_string)
                                    .collect(),
                            });
                            Write::Input
                        }
                        _ => return Err(unsupported("a choice among some values of a column")),
                    };
                    writes.insert((usize::from(*param), column.clone()), w);
                }
                Effect::Tick => return Err(unsupported("reads `now`")),
                Effect::Each(_) => return Err(unsupported("changes every matching row (`.each`)")),
            }
        }
        self.untracked_choices(&mut writes, &mut choices);
        self.untracked_versions(&mut writes);
        for (cell, line) in untracked_dates(self.model, ts, self.action) {
            writes.insert(cell, Write::Date(vec![line]));
        }
        for sum in self.each.iter().flat_map(|e| &e.added) {
            let (to, _) = self.added(sum)?;
            let total = Amount::Local(self.total_name(sum.param, &to));
            let write = Write::AddOf {
                base: None,
                amount: Box::new(Side::Held(total)),
                minus: sum.minus,
            };
            writes.insert((sum.param, to), write);
        }
        // `sets(UC, E.column == F.source)`: the column takes the source row's value, in place
        // of the choice the effect forks.
        for guard in &self.action.guards {
            if let Some(dated) = dated(self.model, ts, guard).map_err(Skip::Action)? {
                let lines = dated.lines.into_iter().map(|(line, _)| line).collect();
                writes.insert((dated.param, dated.column), Write::Date(lines));
                continue;
            }
            if let Some(sum) = guard.sum() {
                let column = |term: &Term| match self.column_read(term) {
                    Some((At::Next(p), column)) => Ok((usize::from(p), column, true)),
                    Some((At::Param(p), column)) => Ok((usize::from(p), column, false)),
                    Some(_) => Err(unsupported("a sum over rows the step does not bind")),
                    None => Err(unsupported("a sum of a term that is not a column")),
                };
                // `Side::Of` names the row either way until `assign` finds the argument.
                let side =
                    |term: &Term| column(term).map(|(param, column, _)| Side::Of { param, column });
                let (p, to, _) = column(&sum.after)?;
                let own = column(&sum.before)? == (p, to.clone(), false);
                let created = self.action.params[p].role == ParamRole::New;
                let write = Write::AddOf {
                    base: match (own, &sum.before) {
                        // A created row starts at its `@default`.
                        (true, Term::Slot { var, .. }) if created => {
                            let var = ts.var(*var);
                            let start = (var.domain.number(var.base)).ok_or_else(|| {
                                unsupported("a sum of a column that is no number")
                            })?;
                            Some(Box::new(Side::Held(Amount::Number(start))))
                        }
                        (true, _) => None,
                        (false, before) => Some(Box::new(side(before)?)),
                    },
                    amount: Box::new(side(&sum.amount)?),
                    minus: sum.minus,
                };
                writes.insert((p, to), write);
                continue;
            }
            if guard.why != GuardWhy::Copy {
                continue;
            }
            let Pred::Cmp(target, TsCmp::Eq, source) = &guard.pred else {
                return Err(unsupported(match guard.pred {
                    // `slots_eq` enumerates the common Bool or Enum values.
                    Pred::Or(_) => "a copy between a column that holds null and one that does not",
                    _ => "a copy that is not an equality between columns",
                }));
            };
            let (Some((At::Next(c), to)), Some((at, from))) =
                (self.column_read(target), self.column_read(source))
            else {
                return Err(unsupported("a copy of a var that is not a column"));
            };
            let s = match at {
                // A row the step creates holds what the step writes to it (`copied`).
                At::Param(s) | At::Next(s) => s,
                At::Bound(_) => return Err(unsupported("a copy from a quantified row")),
            };
            writes.insert((usize::from(c), to), Write::Copy(usize::from(s), from));
        }
        Ok(Effects {
            writes,
            deleted,
            runs,
            numbers,
            choices,
            raised_at,
        })
    }

    /// The column that matching rows add to, and the one of theirs they add.
    fn added(&self, sum: &super::each::Added) -> Result<(String, String), Skip> {
        let column = |var: VarId| match &self.ts.var(var).kind {
            VarKind::Column { column, .. } => Ok(column.clone()),
            _ => Err(unsupported("a sum of a var that is not a column")),
        };
        Ok((column(sum.var)?, column(sum.amount)?))
    }

    /// The name of what matching rows add to `column` of the row `p`.
    fn total_name(&self, p: usize, column: &str) -> String {
        let entity = snake(&self.entity_id(p));
        format!("{}_to_{entity}_{column}", self.local_prefix())
    }

    /// The column `term` reads, a `@derived` one among them, and of which row.
    fn column_read(&self, term: &Term) -> Option<(At, String)> {
        match term {
            Term::Slot { var, at } => match &self.ts.var(*var).kind {
                VarKind::Column { column, .. } => Some((*at, column.clone())),
                _ => None,
            },
            Term::Arith(a) => Some((term.row()?, a.column.clone())),
            _ => None,
        }
    }

    /// `chooses(UC, E.column)` on a column no rule reads: the system has no var for it, and no
    /// effect, but the caller still gives its value.
    fn untracked_choices(
        &self,
        writes: &mut BTreeMap<(usize, String), Write>,
        choices: &mut Vec<ListedChoice>,
    ) {
        let chosen = |c: &&ColumnChoice| self.model.use_cases[c.origin].id == self.usecase;
        for choice in self.model.column_choices.iter().filter(chosen) {
            let written = (self.action.params.iter().enumerate()).position(|(p, param)| {
                self.ts.entity(param.entity).key == choice.entity
                    && param.role.is_written()
                    && !self.action.continues(p)
            });
            let column = (self.model.entities[choice.entity].columns.iter())
                .find(|c| c.name == choice.column);
            let (Some(p), Some(column)) = (written, column) else {
                continue;
            };
            // A step that adds a row to a call binds the row and then the parent, whose values the
            // call gave when it created it: the step writes a total there and nothing else.
            if p == 1 && self.action.adds_a_row() {
                continue;
            }
            let Entry::Vacant(entry) = writes.entry((p, column.name.clone())) else {
                continue;
            };
            let mut listed: Vec<&str> = Vec::new();
            for value in &choice.values {
                if !listed.contains(&value.value.as_str()) {
                    listed.push(&value.value);
                }
            }
            entry.insert(match listed.as_slice() {
                [] if column.is_nullable => Write::InputOrNull,
                [] => Write::Input,
                [one] => Write::Enum(enum_value(one)),
                listed => {
                    choices.push(ListedChoice {
                        param: p,
                        column: column.name.clone(),
                        values: listed.iter().map(|v| v.to_string()).collect(),
                    });
                    Write::Input
                }
            });
        }
    }

    /// The start of a `@version` column no rule reads, and the 1 that each update adds to it: the
    /// system has no var for it. Nothing bounds the number, so it has no ceiling.
    fn untracked_versions(&self, writes: &mut BTreeMap<(usize, String), Write>) {
        for (p, param) in self.action.params.iter().enumerate() {
            if param.role != ParamRole::New {
                continue;
            }
            let entity = &self.model.entities[self.ts.entity(param.entity).key];
            for column in entity.columns.iter().filter(|c| c.is_version) {
                let start = column.default_val.as_deref().map(str::parse::<i64>);
                if let Some(Ok(n)) = start {
                    let entry = writes.entry((p, column.name.clone()));
                    entry.or_insert(Write::Lit(Lit::Int(n)));
                }
            }
        }
        for ce in &self.model.column_effects {
            let SetValue::Add(k) = ce.value else {
                continue;
            };
            let columns = &self.model.entities[ce.entity].columns;
            let version = columns.iter().any(|c| c.is_version && c.name == ce.column);
            if !version || self.model.use_cases[ce.origin].id != self.usecase {
                continue;
            }
            let written = self.row_written(ce.origin, ce.entity, &ce.by);
            if let Some(p) = written {
                let entry = writes.entry((p, ce.column.clone()));
                entry.or_insert(Write::Add(k));
            }
        }
    }

    /// The successor's tag of each param with a transition: `(tag var, target value)`.
    fn targets(&self, outputs: &[RowOut]) -> BTreeMap<usize, (VarId, Value)> {
        let ts = self.ts;
        let mut targets: BTreeMap<usize, (VarId, Value)> = BTreeMap::new();
        for effect in &self.action.effects {
            let Effect::Transition { var, param, .. } = effect else {
                continue;
            };
            let p = usize::from(*param);
            let domain = &ts.var(*var).domain;
            let Some(values) = domain.names() else {
                continue;
            };
            let to = outputs.iter().find_map(|o| match &o.kind {
                OutKind::Row {
                    tag: Some((tag, value)),
                    ..
                } if o.param == p
                    && matches!(&ts.var(*var).kind, VarKind::Column { column, .. } if column == tag) =>
                {
                    Some(value.wire.clone())
                }
                _ => None,
            });
            if let Some(to) = to {
                if let Some(i) = values.iter().position(|v| *v == to) {
                    targets.insert(p, (*var, domain.of_variant(i)));
                }
            }
        }
        targets
    }

    fn doc(&self) -> Vec<String> {
        let usecase = self.usecase;
        let mut doc = vec![format!(
            "One run of the use case, from the states of the arguments' types. It requires what `{usecase}` requires and writes what it writes; the values the model leaves open are the inputs."
        )];
        if let Some((i, k)) = self.steps {
            doc.push(format!(
                "Transaction {i} of {k} of {usecase}: a separate transaction. {}{}",
                if i > 1 {
                    "It continues the run its mark arguments name, on the rows as they are now. "
                } else {
                    "Call it only on rows that hold no mark of this use case. "
                },
                if i < k {
                    "Store the marks it returns with their rows, in the same transaction."
                } else {
                    "It ends the run: delete the marks it took, in the same transaction."
                }
            ));
        }
        doc
    }
}

/// One combination's arguments, which every phase after them reads.
struct Frame<'a> {
    cx: &'a ActionCx<'a>,
    picked: &'a [&'a Source<'a>],
    arms: &'a BTreeMap<usize, Vec<(String, String)>>,
    columns: &'a ColumnArms,
    /// The params whose tag target is a choice among arms from one state.
    tag_choices: &'a [usize],
    rows: Vec<RowParam>,
    /// The row of each param that is a row argument.
    row_of: BTreeMap<usize, usize>,
    /// The mark argument of each earlier step's param.
    mark_of: BTreeMap<usize, usize>,
    raised_on: RaisedOn,
    dates: RefCell<Dates>,
}

impl Frame<'_> {
    /// The name of the input that passes `entity`'s `column`, which the function takes.
    fn input_name(&self, entity: &str, column: &str) -> String {
        self.cx.names.of_input(entity, column)
    }

    /// The name such an input has, if the function takes one.
    fn name_of_input(&self, entity: &str, column: &str) -> String {
        self.cx.names.name(entity, column)
    }

    /// The targets the function chose among arms from one value, for its dispatcher: the tag
    /// of each param in `tag_choices`, then each second lifecycle column with a choice. A
    /// target whose row, type, or value is not found is left out.
    fn chosen(&self) -> Vec<Chosen> {
        let row = |p: usize| self.rows.iter().position(|row| row.param == Some(p));
        let mut out = Vec::new();
        for p in self.tag_choices {
            let Some(r) = row(*p) else {
                continue;
            };
            let Some(Declared::Sum(sum)) = self.cx.declared.get(&self.rows[r].entity) else {
                continue;
            };
            let FieldType::Enum(tag_enum) = &sum.tag.ty else {
                continue;
            };
            let target = &self.arms[p][0].1;
            if let Some(v) = sum.variants.iter().find(|v| v.value.wire == *target) {
                out.push(Chosen {
                    row: r,
                    column: None,
                    enum_ty: tag_enum.clone(),
                    value: v.value.clone(),
                });
            }
        }
        for ((p, var), a) in self.columns {
            let VarKind::Column { column, .. } = &self.cx.ts.var(*var).kind else {
                continue;
            };
            let Some(r) = row(*p) else {
                continue;
            };
            let Some(FieldType::Enum(enum_ty)) = self.rows[r]
                .fields
                .iter()
                .find(|x| x.wire == *column)
                .map(|x| x.ty.clone())
            else {
                continue;
            };
            let Some((_, target)) = a.first() else {
                continue;
            };
            out.push(Chosen {
                row: r,
                column: Some(column.clone()),
                enum_ty,
                value: EnumValue {
                    ident: type_ident(target),
                    wire: target.clone(),
                    label: None,
                },
            });
        }
        out
    }

    /// The event field holding the id of the row `p` an event was raised on.
    fn event_field_of(&self, p: usize) -> Option<String> {
        self.raised_on
            .iter()
            .find(|(q, _)| *q == p)
            .map(|(_, f)| f.clone())
    }

    /// The field named `wire` of row `r`.
    fn field(&self, r: usize, wire: &str) -> Option<&Field> {
        self.rows[r].fields.iter().find(|f| f.wire == wire)
    }

    /// The row and source state a guard's param reads.
    fn bind(&self, at: At) -> Option<(usize, Option<&VariantDecl>)> {
        match at {
            At::Param(p) => {
                let p = usize::from(p);
                Some((*self.row_of.get(&p)?, self.picked[p].variant))
            }
            _ => None,
        }
    }

    /// What a read of param `p`'s successor stands for in this function (`fold_next`): the
    /// target state, a value the effects write, the row a key is set to, the column as the
    /// argument holds it when the effects leave it, its start value on a created row, or the
    /// input a choice became. `None` for a second lifecycle column and a created row's own key.
    fn next_read(&self, t: &Term, targets: &BTreeMap<usize, (VarId, Value)>) -> Option<NextRead> {
        let action = self.cx.action;
        let created = |p: u8| action.params[usize::from(p)].role == ParamRole::New;
        let (var, p) = match t {
            Term::Index(At::Next(p)) if !created(*p) => {
                return Some(NextRead::Term(Term::Index(At::Param(*p))))
            }
            Term::Slot {
                var,
                at: At::Next(p),
            } => (*var, *p),
            _ => return None,
        };
        if let Some((tag, to)) = targets.get(&usize::from(p)) {
            if *tag == var {
                return Some(NextRead::Value(*to));
            }
        }
        // A copied column holds the source row's value.
        for guard in action.guards.iter().filter(|g| g.why == GuardWhy::Copy) {
            if let Pred::Cmp(
                Term::Slot {
                    var: target,
                    at: At::Next(c),
                },
                TsCmp::Eq,
                source @ Term::Slot { var: from, at },
            ) = &guard.pred
            {
                // A literal compared with the read is of the target's domain: only a source
                // of the same domain reads it the same way.
                if *target == var && *c == p {
                    let ts = self.cx.ts;
                    if ts.var(*from).domain != ts.var(var).domain {
                        return None;
                    }
                    return match at {
                        At::Param(_) => Some(NextRead::Term(source.clone())),
                        // A created row's column: the value the step writes there, or its input.
                        At::Next(_) => self.next_read(source, targets).map(|read| match read {
                            NextRead::Input => NextRead::Term(source.clone()),
                            read => read,
                        }),
                        At::Bound(_) => None,
                    };
                }
            }
        }
        for effect in &action.effects {
            match effect {
                Effect::Assign {
                    var: v, param, rhs, ..
                } if *v == var && *param == p => {
                    return Some(match rhs {
                        Rhs::Lit(x) if self.cx.is_mark(var, *x) => NextRead::Input,
                        Rhs::Lit(x) => NextRead::Value(*x),
                        Rhs::Param(q) => NextRead::Term(Term::Index(At::Param(*q))),
                    })
                }
                Effect::Choose {
                    var: v,
                    param,
                    values,
                    ..
                } if *v == var && *param == p => {
                    return Some(match values.as_slice() {
                        [one] if !self.cx.is_mark(var, one.value) => NextRead::Value(one.value),
                        _ => NextRead::Input,
                    })
                }
                // A second lifecycle column: its chosen target, when the function has one.
                Effect::Transition { var: v, param, .. } if *v == var && *param == p => {
                    let a = self.columns.get(&(usize::from(p), var))?;
                    let (_, to) = a.first()?;
                    if a.iter().any(|(_, t)| t != to) {
                        return None;
                    }
                    let domain = &self.cx.ts.var(var).domain;
                    let i = domain.names()?.iter().position(|n| n == to)?;
                    return Some(NextRead::Value(domain.of_variant(i)));
                }
                _ => {}
            }
        }
        Some(
            if created(p) && self.cx.is_mark(var, self.cx.ts.var(var).base) {
                NextRead::Input
            } else if created(p) {
                NextRead::Value(self.cx.ts.var(var).base)
            } else {
                NextRead::Term(Term::Slot {
                    var,
                    at: At::Param(p),
                })
            },
        )
    }

    /// A `TransitionFrom` guard of a second lifecycle column the function chose a target of,
    /// kept to the `from` values of the arms to that target.
    fn chosen_froms(&self, pred: &Pred) -> Pred {
        let Pred::Or(items) = pred else {
            return pred.clone();
        };
        let kept = items
            .iter()
            .filter(|item| {
                let Pred::Cmp(
                    Term::Slot {
                        var,
                        at: At::Param(p),
                    },
                    TsCmp::Eq,
                    Term::Lit(v),
                ) = item
                else {
                    return true;
                };
                let Some(a) = self.columns.get(&(usize::from(*p), *var)) else {
                    return true;
                };
                let domain = &self.cx.ts.var(*var).domain;
                domain
                    .name(*v)
                    .is_some_and(|from| a.iter().any(|(f, _)| f == from))
            })
            .cloned()
            .collect();
        Pred::Or(kept)
    }

    /// An `ArmCondition` guard for a date the caller passes: `next == mark and Cond`, one per
    /// guarded `sets`, asks only for some date, as no mark says which one it is.
    fn any_mark(&self, pred: &Pred) -> Pred {
        let written = |p: &Pred| -> Option<Pred> {
            let Pred::Cmp(
                next @ Term::Slot {
                    var,
                    at: At::Next(param),
                },
                TsCmp::Eq,
                Term::Lit(v),
            ) = p
            else {
                return None;
            };
            let chosen = self.cx.action.effects.iter().any(
                |e| matches!(e, Effect::Choose { var: w, param: q, .. } if w == var && q == param),
            );
            (chosen && self.cx.is_mark(*var, *v)).then(|| {
                if self.cx.ts.var(*var).domain.has_null() {
                    Pred::Cmp(next.clone(), TsCmp::Ne, Term::Lit(Value::NULL))
                } else {
                    Pred::True
                }
            })
        };
        match pred {
            Pred::Or(ps) => Pred::Or(ps.iter().map(|p| self.any_mark(p)).collect()),
            Pred::And(ps) => Pred::And(
                ps.iter()
                    .map(|p| written(p).unwrap_or_else(|| p.clone()))
                    .collect(),
            ),
            p => written(p).unwrap_or_else(|| p.clone()),
        }
    }

    /// A guard as a condition of the function: `None` when it always holds, a skipped
    /// combination when it never does. A read of a successor folds first (`next_read`).
    fn lower_guard(
        &self,
        pred: &Pred,
        targets: &BTreeMap<usize, (VarId, Value)>,
        quant: &mut Quant<'_>,
    ) -> Result<Option<Expr>, Skip> {
        let pred = fold_next(pred, &|t| self.next_read(t, targets)).ok_or_else(|| {
            let derived = |t: &&Term| matches!(t, Term::Arith(_)) && t.reads_next();
            unsupported(match pred.operands().find(derived) {
                Some(_) => "a condition on a derived column of the row the use case writes",
                None => "a condition on a second lifecycle column or a created row's own key after the use case",
            })
        })?;
        let bind = |at: At| self.bind(at);
        let e = expr(self.cx.ts, &pred, &self.rows, &bind, &mut Some(quant))
            .map_err(Skip::Action)?
            .simplify();
        match e {
            Expr::True => Ok(None),
            Expr::False => Err(Skip::Combination),
            e => Ok(Some(e)),
        }
    }

    fn condition(&self, guard: &Guard, id: String, label: String, expr: Expr) -> CondGuard {
        self.condition_at(&guard.site, id, label, expr)
    }

    fn condition_at(&self, site: &Site, id: String, label: String, expr: Expr) -> CondGuard {
        CondGuard {
            id,
            label,
            expr,
            site: site.span.as_ref().and_then(self.cx.site),
        }
    }

    /// The use case's conditions that a state of one row breaks, whatever the other columns and
    /// rows hold, each with those states.
    fn state_conditions(&self) -> Vec<StateCondition> {
        let cx = self.cx;
        let mut out: Vec<StateCondition> = Vec::new();
        for guard in &cx.action.guards {
            let GuardWhy::Condition { cond, .. } = guard.why else {
                continue;
            };
            let mut fails = Vec::new();
            for (r, row) in self.rows.iter().enumerate() {
                let Some(p) = row.param.and_then(|p| u8::try_from(p).ok()) else {
                    continue;
                };
                let (Some(_), Some(Declared::Sum(sum))) =
                    (&row.state, cx.declared.get(&row.entity))
                else {
                    continue;
                };
                for v in &sum.variants {
                    let state = TagState {
                        ts: cx.ts,
                        param: p,
                        tag: &sum.tag.wire,
                        value: &v.value.wire,
                    };
                    if state.decides(&guard.pred) == Some(false) {
                        fails.push((r, v.value.wire.clone()));
                    }
                }
            }
            if fails.is_empty() {
                continue;
            }
            let c = &cx.model.conditions[cond];
            // A condition over several rows is one guard for each binding of them.
            match out.iter_mut().find(|s| s.id == c.id) {
                Some(s) => {
                    fails.retain(|f| !s.fails.contains(f));
                    s.fails.extend(fails);
                }
                None => out.push(StateCondition {
                    id: c.id.clone(),
                    label: c.label.clone(),
                    site: guard.site.span.as_ref().and_then(cx.site),
                    fails,
                }),
            }
        }
        out
    }

    /// Where a mark's id comes from: the mark argument, else the row argument, else the id
    /// input of the created row (`no_input` when it has none).
    fn mark_source(
        &self,
        p: usize,
        key: &RowKey,
        inputs: &[FnInput],
        outputs: &[RowOut],
        no_input: &str,
    ) -> Result<MarkSource, Skip> {
        if let Some(m) = self.mark_of.get(&p) {
            return Ok(MarkSource::Mark(*m));
        }
        if let Some(r) = self.row_of.get(&p) {
            let part = |f: &Field| MarkSource::Row {
                row: *r,
                field: f.clone(),
            };
            return Ok(match key.column() {
                Some(id) => part(id),
                None => MarkSource::Key {
                    ty: key.ty.clone(),
                    parts: key.parts.iter().map(|f| (f.clone(), part(f))).collect(),
                },
            });
        }
        // Neither a mark nor a row: a created row.
        let Some(id_field) = key.column() else {
            return created_key(p, key, outputs).ok_or_else(|| unsupported(no_input));
        };
        if let Some(source) = created_part(p, id_field, outputs) {
            return Ok(source);
        }
        let name = self.name_of_input(&self.cx.entity_id(p), &id_field.wire);
        let i = inputs
            .iter()
            .position(|x| x.name == name)
            .ok_or_else(|| unsupported(no_input))?;
        Ok(MarkSource::Input(i))
    }

    /// The rows the function returns: each written row in its target state, or deleted.
    fn outputs(
        &self,
        effects: &Effects,
        inputs: &mut Vec<FnInput>,
        checks: &mut Vec<ArgCheck>,
    ) -> Result<Vec<RowOut<Draft>>, Skip> {
        let mut outputs: Vec<RowOut<Draft>> = Vec::new();
        for (p, param) in self.cx.action.params.iter().enumerate() {
            // A parent, an earlier step's row, and the row an event was raised on are read only.
            if !self.cx.action.writes_row(p) {
                continue;
            }
            let entity = self.cx.entity_id(p);
            if effects.deleted.contains(&p) {
                let r = self.row_of[&p];
                let id = self.cx.domain.row_key(&entity, &self.picked[p].fields);
                outputs.push(RowOut {
                    name: format!("deleted_{}", snake(&entity)),
                    param: p,
                    kind: OutKind::Deleted { row: r, id },
                });
                continue;
            }
            let target = self.target(p, param, &effects.writes)?;
            let mut fields = Vec::new();
            let in_list = self.in_list(p);
            for field in &target.fields {
                // A row of a list keeps what the call does not write.
                if in_list && !self.changes(p, field, &effects.writes)? {
                    continue;
                }
                // `calculate` gives a derived column its value, from what the others hold.
                let assigned = if field.derived.is_some() {
                    Draft::Derived
                } else {
                    self.assign(p, param, &entity, field, &effects.writes, inputs)?
                };
                fields.push((field.clone(), assigned));
            }
            self.check_null(p, param, &entity, &target.null, &effects.writes, checks)?;
            // Every effect on this param lands on a field of the target type.
            for (wp, column) in effects.writes.keys() {
                if *wp == p
                    && !target.fields.iter().any(|f| f.wire == *column)
                    && !target.null.iter().any(|f| f.wire == *column)
                    && target.tag.as_ref().is_none_or(|(t, _)| t != column)
                {
                    return Err(unsupported("a write to a column with no field"));
                }
            }
            outputs.push(RowOut {
                name: match param.role {
                    ParamRole::Parent { .. } => self.rows[self.row_of[&p]].name.clone(),
                    _ => snake(&entity),
                },
                param: p,
                kind: OutKind::Row {
                    ty: target.ty,
                    tag: target.tag,
                    fields,
                    always_null: target.null.iter().map(|f| f.wire.clone()).collect(),
                },
            });
        }
        Ok(outputs)
    }

    /// Gives each sum, each copy of a calculated number and each `@derived` column of the rows its
    /// value, each once those it reads have theirs. Returns the numbers the function calculates.
    fn calculate(
        &self,
        outputs: Vec<RowOut<Draft>>,
        inputs: &mut Vec<FnInput>,
        doc: &mut Vec<String>,
    ) -> Result<(Vec<RowOut>, Vec<Local>), Skip> {
        let prefix = self.cx.local_prefix();
        let totals = self.totals()?;
        let mut cells = Cells {
            frame: self,
            outputs,
            inputs,
            doc,
            prefix: &prefix,
            locals: totals.iter().map(|(_, total)| stand_in(total)).collect(),
            begun: BTreeSet::new(),
        };
        for derived in [false, true] {
            for o in 0..cells.outputs.len() {
                for i in 0..cells.fields(o).len() {
                    if cells.fields(o)[i].0.derived.is_some() == derived {
                        cells.settle((o, i))?;
                    }
                }
            }
        }
        let mut locals = cells.locals;
        let outputs = (cells.outputs.into_iter())
            .map(settled)
            .collect::<Result<Vec<_>, _>>()?;
        // A test may have folded without one it was to read.
        while let Some(unread) =
            (locals.iter()).position(|l| !read_local(&l.name, &outputs, &locals))
        {
            locals.remove(unread);
        }
        Ok((outputs, locals))
    }

    /// Whether the row of param `p` is one of a list (`.each`).
    fn in_list(&self, p: usize) -> bool {
        self.cx.each.is_some_and(|e| e.is_row(p))
    }

    /// Whether the call writes the column `field` of the rows of a list at param `p`.
    fn changes(
        &self,
        p: usize,
        field: &Field,
        writes: &BTreeMap<(usize, String), Write>,
    ) -> Result<bool, Skip> {
        let written = |column: &String| writes.contains_key(&(p, column.clone()));
        let Some(derived) = &field.derived else {
            return Ok(written(&field.wire));
        };
        match derived::reads(derived).iter().any(written) {
            true => Err(Skip::Action(format!(
                "{}.{} is calculated from what the call changes in each row of `.each`",
                self.cx.entity_id(p),
                field.wire
            ))),
            false => Ok(false),
        }
    }

    /// Refuses what the function cannot write to the rows of a list.
    fn check_lists(&self, outputs: &[RowOut], inputs: &[FnInput]) -> Result<(), Skip> {
        for o in outputs.iter().filter(|o| self.in_list(o.param)) {
            let entity = self.cx.entity_id(o.param);
            if let Some(Declared::Sum(sum)) = self.cx.declared.get(&entity) {
                if sum.tag.nullable {
                    return Err(unsupported("`.each` on rows whose state may be null"));
                }
            }
            let OutKind::Row { fields, .. } = &o.kind else {
                unreachable!("`.each` deletes no row");
            };
            let takes = |a: &Assigned| {
                !matches!(
                    a,
                    Assigned::From { .. }
                        | Assigned::ParentId { .. }
                        | Assigned::EventId { .. }
                        | Assigned::MarkId { .. }
                        | Assigned::Derived { .. }
                )
            };
            let given =
                |a: &Assigned| matches!(a, Assigned::Input { input, .. } if !inputs[*input].clock);
            if let Some((f, _)) = fields.iter().find(|(_, a)| given(a)) {
                return Err(Skip::Action(format!(
                    "the caller gives {entity}.{} of each row of `.each`",
                    f.wire
                )));
            }
            if !fields.iter().all(|(_, a)| takes(a)) {
                return Err(unsupported("a copy into each row of `.each`"));
            }
        }
        Ok(())
    }

    /// What the matching rows of a list add up to, each with the param of the row it goes to.
    fn totals(&self) -> Result<Vec<(usize, EachTotal)>, Skip> {
        let Some(each) = self.cx.each else {
            return Ok(Vec::new());
        };
        let amount = |column: &str| {
            (self.field(self.row_of[&each.child], column))
                .filter(|f| f.ty == FieldType::Scalar(Scalar::Int) && !f.nullable)
                .cloned()
                .ok_or_else(|| unsupported("a sum of a column that is not an Int without @null"))
        };
        (each.added.iter())
            .map(|sum| {
                let (to, from) = self.cx.added(sum)?;
                let total = EachTotal {
                    name: self.cx.total_name(sum.param, &to),
                    amount: amount(&from)?,
                };
                Ok((sum.param, total))
            })
            .collect()
    }

    /// What makes a row of the list match, that it names each row it adds to, and the totals,
    /// whose stand-ins leave `locals`.
    #[allow(clippy::type_complexity)]
    fn each_parts(
        &self,
        locals: &mut Vec<Local>,
    ) -> Result<Option<(Expr, Vec<Expr>, Vec<(usize, EachTotal)>)>, Skip> {
        let Some(each) = self.cx.each else {
            return Ok(None);
        };
        let bind = |at: At| self.bind(at);
        let read = |pred: &Pred| {
            // It binds no row and reads no written value: only the keys of the model.
            let mut quant = Quant {
                model: self.cx.model,
                row_type: &|_| None,
                next_input: &|_| None,
                next_value: &|_, _| None,
                base: 0,
                n_rows: self.rows.len(),
                elems: Vec::new(),
                stack: Vec::new(),
                lists: Vec::new(),
                clock: None,
            };
            let e = expr(self.cx.ts, pred, &self.rows, &bind, &mut Some(&mut quant));
            e.map(Expr::simplify).map_err(Skip::Action)
        };
        let matches = read(&each.matches)?;
        if matches == Expr::False {
            return Err(Skip::Combination);
        }
        let at = |p: usize| At::Param(u8::try_from(p).expect("an action binds few rows"));
        let keys = (each.named.iter())
            .map(|(p, var)| {
                let slot = Term::Slot {
                    var: *var,
                    at: at(each.child),
                };
                read(&Pred::Cmp(slot, TsCmp::Eq, Term::Index(at(*p))))
            })
            .collect::<Result<_, _>>()?;
        let totals = self.totals()?;
        locals.retain(|l| !totals.iter().any(|(_, t)| t.name == l.name));
        Ok(Some((matches, keys, totals)))
    }

    /// The state and type row `p` ends in.
    fn target(
        &self,
        p: usize,
        param: &Param,
        writes: &BTreeMap<(usize, String), Write>,
    ) -> Result<Target, Skip> {
        let cx = self.cx;
        if self.in_list(p) {
            return Ok(Target {
                ty: self.picked[p].ty.clone(),
                tag: None,
                fields: self.picked[p].fields.clone(),
                null: Vec::new(),
            });
        }
        match cx.declared.get(&cx.entity_id(p)) {
            Some(Declared::Sum(sum)) => {
                let value = if param.role == ParamRole::New {
                    let start = match writes.get(&(p, sum.tag.wire.clone())) {
                        Some(Write::Enum(value)) => value.wire.clone(),
                        _ => start_value(cx.ts, cx.action.params[p].entity, &sum.tag.wire)
                            .ok_or_else(|| unsupported("a created row with no start state"))?,
                    };
                    // A transition of the created row leaves its start state in the same
                    // step: the row ends where the arm from that state goes.
                    match self.arms.get(&p) {
                        Some(a) => a
                            .iter()
                            .find(|(f, _)| *f == start)
                            .map(|(_, t)| t.clone())
                            .ok_or(Skip::Combination)?,
                        None => start,
                    }
                } else {
                    let from = self.picked[p]
                        .variant
                        .map(|v| v.value.wire.clone())
                        .unwrap_or_default();
                    match self.arms.get(&p) {
                        Some(a) => a
                            .iter()
                            .find(|(f, _)| *f == from)
                            .map(|(_, t)| t.clone())
                            .unwrap_or(from),
                        None => from,
                    }
                };
                let variant = sum
                    .variants
                    .iter()
                    .find(|v| v.value.wire == value)
                    .ok_or_else(|| unsupported("a state the tag column does not declare"))?;
                Ok(Target {
                    ty: variant.name.clone(),
                    tag: Some((sum.tag.wire.clone(), variant.value.clone())),
                    fields: variant.fields.clone(),
                    null: variant.always_null.clone(),
                })
            }
            Some(Declared::Record(r)) => Ok(Target {
                ty: r.name.clone(),
                tag: None,
                fields: r.fields.clone(),
                null: Vec::new(),
            }),
            None => Err(unsupported("an entity with no generated type")),
        }
    }

    /// The argument row and field an addition to the column `target` of row `p` reads.
    fn added_to(&self, p: usize, target: &Field) -> Result<(usize, Field), Skip> {
        let r = *self
            .row_of
            .get(&p)
            .ok_or_else(|| unsupported("an addition to a row that is not an argument"))?;
        let source = self
            .field(r, &target.wire)
            .cloned()
            .ok_or_else(|| unsupported("an addition to a column with no field"))?;
        if source.ty != FieldType::Scalar(Scalar::Int) || source.nullable || target.nullable {
            return Err(unsupported(
                "an addition to a column that is not an Int without @null (Money and Decimal are decimal text)",
            ));
        }
        Ok((r, source))
    }

    /// The range each sum of two columns, and each copy of a calculated number, keeps its column
    /// in, as a condition on what is written.
    fn sum_conditions(
        &self,
        outputs: &[RowOut],
        inputs: &[FnInput],
        locals: &[Local],
    ) -> Vec<CondGuard> {
        let cx = self.cx;
        let mut out = Vec::new();
        // What each sum writes, whether it takes away (`None` for a copy), and its line.
        let mut sums: Vec<(usize, String, Option<bool>, &Site)> = Vec::new();
        for sum in cx.each.iter().flat_map(|e| &e.added) {
            if let Ok((column, _)) = cx.added(sum) {
                sums.push((sum.param, column, Some(sum.minus), &sum.site));
            }
        }
        for guard in &cx.action.guards {
            // A date has no ceiling.
            if matches!(self.dated(guard), Ok(Some(_))) {
                continue;
            }
            let sum = guard.sum();
            let to = match (&sum, guard.calculated_copy()) {
                (Some(sum), _) => &sum.after,
                (None, Some((Term::Slot { var, .. }, _))) if is_date(cx.model, cx.ts, *var) => {
                    continue;
                }
                (None, Some((to, _))) => to,
                (None, None) => continue,
            };
            if let Some((At::Next(p), column)) = cx.column_read(to) {
                let minus = sum.as_ref().map(|sum| sum.minus);
                sums.push((usize::from(p), column, minus, &guard.site));
            }
        }
        for (p, column, sum, site) in sums {
            let Some(assigned) = assigned_to(outputs, p, &column) else {
                continue;
            };
            let entity = cx.entity_id(p);
            // `limit_conditions` holds the number in the column's own range.
            if cx.has_range(&entity, &column) {
                continue;
            }
            let minus = sum == Some(true);
            let ceiling = Ceiling {
                entity: entity.clone(),
                column: column.clone(),
                top: cx.most_of(&entity, &column),
                set: None,
            };
            let within = |value| Expr::ValueCeiling {
                value,
                ceiling: ceiling.clone(),
            };
            let expr = match assigned.clone() {
                Assigned::SumOf { base, amount, .. } => Expr::Amount {
                    base_signed: signed(&base, inputs, locals),
                    base,
                    signed: signed(&amount, inputs, locals),
                    amount,
                    ceiling: (!minus).then_some(ceiling),
                },
                Assigned::Sum { row, field, k } if !minus => Expr::Ceiling {
                    row,
                    field,
                    k,
                    ceiling,
                },
                Assigned::Sum { row, field, k } => Expr::IntCmp {
                    row,
                    field,
                    op: CmpOp::Ge,
                    value: -k,
                },
                Assigned::Local { name, .. } => within(held(&name, locals)),
                Assigned::From { row, field, .. } => within(Operand::Field { row, field }),
                // `number_ceilings` holds an input to the ceiling. A literal is in it.
                _ => continue,
            };
            let (id, label) = match (&sum, &expr) {
                (None, _) => ("Ceiling", "is from 0 to its ceiling"),
                (Some(_), Expr::ValueCeiling { .. }) => {
                    ("Floor", "stays from 0 to its ceiling after the subtraction")
                }
                (Some(_), _) if minus => ("Floor", "stays at 0 or more after the subtraction"),
                (Some(_), _) => (
                    "Ceiling",
                    "stays at or below its ceiling after the addition",
                ),
            };
            out.push(self.condition_at(
                site,
                format!("{id}_{entity}_{column}"),
                format!("{entity}.{column} {label}"),
                expr,
            ));
        }
        out
    }

    /// What `target` holds when it copies column `from.1` of row `from.0`, which the step
    /// creates: the value the step writes there.
    fn copied(
        &self,
        mut from: (usize, String),
        target: &Field,
        writes: &BTreeMap<(usize, String), Write>,
        inputs: &mut Vec<FnInput>,
    ) -> Result<Draft, Skip> {
        let mut seen = BTreeSet::new();
        while let Some(Write::Copy(s, column)) = writes.get(&from) {
            if self.row_of.contains_key(s) {
                break;
            }
            if !seen.insert(from) {
                return Err(unsupported("a cycle of copies between created rows"));
            }
            from = (*s, column.clone());
        }
        let (s, column) = from;
        let param = &self.cx.action.params[s];
        if param.role != ParamRole::New {
            return Err(unsupported("a copy from a row that is not an argument"));
        }
        let row = self.target(s, param, writes)?;
        if row.null.iter().any(|f| f.wire == column) {
            return if target.nullable {
                Ok(Assigned::Null.into())
            } else {
                Err(Skip::Combination)
            };
        }
        let source = (row.fields.iter().find(|f| f.wire == column))
            .ok_or_else(|| unsupported("a copy from a column with no field"))?;
        if source.ty != target.ty {
            return Err(unsupported("a copy between columns of different types"));
        }
        if source.derived.is_some() {
            return Ok(Draft::Copy { param: s, column });
        }
        let mut value = self.assign(s, param, &self.cx.entity_id(s), source, writes, inputs)?;
        match (source.nullable, target.nullable) {
            (a, b) if a == b => Ok(value),
            (false, true) => {
                let Draft::Held(held) = &mut value else {
                    return Err(unsupported(
                        "a copy of a calculated value to a column that may be null",
                    ));
                };
                match held {
                    Assigned::Lit { wrap, .. }
                    | Assigned::Input { wrap, .. }
                    | Assigned::ParentId { wrap, .. }
                    | Assigned::EventId { wrap, .. }
                    | Assigned::MarkId { wrap, .. } => *wrap = true,
                    Assigned::From { adapt, .. } if *adapt == Adapt::Same => *adapt = Adapt::Wrap,
                    Assigned::Local { wrap, .. } => *wrap = true,
                    _ => {
                        return Err(unsupported(
                            "a copy of a calculated value to a column that may be null",
                        ))
                    }
                }
                Ok(value)
            }
            _ => Err(unsupported(
                "a copy from a column that may be null to one that may not",
            )),
        }
    }

    /// What row `p` of `entity` holds in `target` after the action; may add an input.
    fn assign(
        &self,
        p: usize,
        param: &Param,
        entity: &str,
        target: &Field,
        writes: &BTreeMap<(usize, String), Write>,
        inputs: &mut Vec<FnInput>,
    ) -> Result<Draft, Skip> {
        let cx = self.cx;
        Ok(Draft::Held(match writes.get(&(p, target.wire.clone())) {
            Some(Write::Lit(lit)) => Assigned::Lit {
                lit: lit.clone(),
                wrap: target.nullable,
            },
            Some(Write::Enum(value)) => Assigned::Lit {
                lit: enum_lit(value.clone(), target)
                    .ok_or_else(|| unsupported("an enum value on a column that is not an enum"))?,
                wrap: target.nullable,
            },
            Some(Write::Switch(named)) => {
                let r = *self
                    .row_of
                    .get(&p)
                    .ok_or_else(|| unsupported("a second lifecycle column of a created row"))?;
                let source = self.field(r, &target.wire).cloned();
                let (Some(source), FieldType::Enum(enum_ty)) = (source, &target.ty) else {
                    return Err(unsupported("a second lifecycle column with no enum field"));
                };
                if source.nullable || target.nullable {
                    return Err(unsupported("a nullable second lifecycle column"));
                }
                let value = |w: &String| EnumValue {
                    ident: type_ident(w),
                    wire: w.clone(),
                    label: None,
                };
                Assigned::Switch {
                    row: r,
                    field: source,
                    enum_ty: enum_ty.clone(),
                    arms: named.iter().map(|(f, t)| (value(f), value(t))).collect(),
                }
            }
            Some(Write::Date(lines)) => self.date(p, entity, target, lines, writes, inputs)?,
            Some(Write::Null) if target.nullable => Assigned::Null,
            Some(Write::Null) => return Err(Skip::Combination),
            Some(write @ (Write::Input | Write::InputOrNull)) => {
                // Null is the caller's to pass only where the target state lets the column be
                // null; a state that keeps it present takes a present value.
                let or_null = matches!(write, Write::InputOrNull) && target.nullable;
                // A child written first may already take its created parent's chosen key.
                let input = input_index(
                    inputs,
                    self.input_name(&self.cx.input_base(p), &target.wire),
                    InputType::Value(target.ty.clone()),
                    format!("The value the use case writes to {entity}.{}.", target.wire),
                );
                inputs[input].nullable = or_null;
                inputs[input].wrapped = target.wrapped;
                inputs[input].marks = cx.marks_written(p, &target.wire);
                Assigned::Input {
                    input,
                    wrap: target.nullable && !or_null,
                }
            }
            Some(Write::Add(k)) => {
                let (row, field) = self.added_to(p, target)?;
                Assigned::Sum { row, field, k: *k }
            }
            Some(Write::AddOf {
                base,
                amount,
                minus,
            }) => {
                let base = match base {
                    Some(_) if target.ty != FieldType::Scalar(Scalar::Int) => {
                        return Err(unsupported("a sum in a column that is a key"));
                    }
                    Some(base) => base.as_ref().clone(),
                    None => {
                        let (row, field) = self.added_to(p, target)?;
                        Side::Held(Amount::Field { row, field })
                    }
                };
                return Ok(Draft::Sum {
                    base,
                    amount: amount.as_ref().clone(),
                    minus: *minus,
                });
            }
            Some(Write::Copy(s, from)) => {
                let Some(&r) = self.row_of.get(s) else {
                    return self.copied((*s, from.clone()), target, writes, inputs);
                };
                let source = self
                    .field(r, from)
                    .cloned()
                    .ok_or_else(|| unsupported("a copy from a column with no field"))?;
                if source.ty != target.ty {
                    return Err(unsupported("a copy between columns of different types"));
                }
                let adapt = match (source.nullable, target.nullable) {
                    (a, b) if a == b => Adapt::Same,
                    (false, true) => Adapt::Wrap,
                    _ => {
                        return Err(unsupported(
                            "a copy from a column that may be null to one that may not",
                        ))
                    }
                };
                Assigned::From {
                    row: r,
                    field: source,
                    adapt,
                }
            }
            Some(Write::Parent(q, parent_col)) => {
                // Follow any chain of same-step created parents (such as a 1:1 shared-PK parent
                // whose own key comes from an existing ancestor) before falling back to a caller
                // input for the root created row.
                let mut cur_q = *q;
                let mut cur_col = parent_col.clone();
                let mut seen = BTreeSet::new();
                while !self.row_of.contains_key(&cur_q) {
                    if let Some(field) = self.event_field_of(cur_q) {
                        return Ok(Draft::Held(Assigned::EventId {
                            field,
                            param: cur_q,
                            wrap: target.nullable,
                        }));
                    }
                    if let Some(&mark) = self.mark_of.get(&cur_q) {
                        return Ok(Draft::Held(Assigned::MarkId {
                            mark,
                            wrap: target.nullable,
                        }));
                    }
                    if !seen.insert((cur_q, cur_col.clone())) {
                        return Err(unsupported("a cycle of created parent keys"));
                    }
                    match writes.get(&(cur_q, cur_col.clone())) {
                        Some(Write::Parent(next_q, next_col)) => {
                            cur_q = *next_q;
                            cur_col = next_col.clone();
                        }
                        Some(Write::Lit(lit)) => {
                            return Ok(Draft::Held(Assigned::Lit {
                                lit: lit.clone(),
                                wrap: target.nullable,
                            }));
                        }
                        _ => {
                            let parent = cx.entity_id(cur_q);
                            let i = input_index(
                                inputs,
                                self.input_name(&parent, &cur_col),
                                InputType::Value(target.ty.clone()),
                                format!("{parent}.{cur_col} of the created row."),
                            );
                            inputs[i].wrapped = target.wrapped;
                            return Ok(Draft::Held(Assigned::Input {
                                input: i,
                                wrap: target.nullable,
                            }));
                        }
                    }
                }
                let r = self.row_of[&cur_q];
                let field = self
                    .field(r, &cur_col)
                    .cloned()
                    .ok_or_else(|| unsupported("a parent key column with no field"))?;
                Assigned::ParentId {
                    row: r,
                    field,
                    wrap: target.nullable,
                }
            }
            None if param.role == ParamRole::New => {
                let start = start_literal(cx.ts, cx.action.params[p].entity, &target.wire, target);
                let is_time = matches!(
                    target.ty,
                    FieldType::Scalar(Scalar::Date | Scalar::DateTime)
                );
                match start {
                    // A mark of the model's clock, not a date: the caller passes one.
                    Some(Some(Lit::Int(_))) if is_time => {
                        let i = input_index(
                            inputs,
                            self.input_name(&self.cx.input_base(p), &target.wire),
                            InputType::Value(target.ty.clone()),
                            format!("{entity}.{} of the created row.", target.wire),
                        );
                        inputs[i].wrapped = target.wrapped;
                        inputs[i].marks = cx.marks_written(p, &target.wire);
                        Assigned::Input {
                            input: i,
                            wrap: target.nullable,
                        }
                    }
                    Some(Some(lit)) => Assigned::Lit {
                        lit,
                        wrap: target.nullable,
                    },
                    Some(None) if target.nullable => Assigned::Null,
                    Some(None) => return Err(Skip::Combination),
                    None => {
                        let i = input_index(
                            inputs,
                            self.input_name(&self.cx.input_base(p), &target.wire),
                            InputType::Value(target.ty.clone()),
                            format!("{entity}.{} of the created row.", target.wire),
                        );
                        inputs[i].nullable = target.nullable;
                        inputs[i].wrapped = target.wrapped;
                        inputs[i].marks = cx.marks_written(p, &target.wire);
                        Assigned::Input {
                            input: i,
                            wrap: false,
                        }
                    }
                }
            }
            None => {
                let r = self.row_of[&p];
                match self.field(r, &target.wire) {
                    Some(sf) => {
                        let adapt = match (sf.nullable, target.nullable) {
                            (a, b) if a == b => Adapt::Same,
                            (false, true) => Adapt::Wrap,
                            _ => Adapt::Unwrap(format!(
                                "rdra-ish: {entity}.{} is null, but the verified model keeps it present after {}",
                                target.wire, cx.usecase
                            )),
                        };
                        Assigned::From {
                            row: r,
                            field: sf.clone(),
                            adapt,
                        }
                    }
                    None if target.nullable => Assigned::From {
                        row: r,
                        field: target.clone(),
                        adapt: Adapt::AbsentNull,
                    },
                    None => return Err(Skip::Combination),
                }
            }
        }))
    }

    /// A column the target state keeps null: what the action leaves there must be null.
    fn check_null(
        &self,
        p: usize,
        param: &Param,
        entity: &str,
        null: &[Field],
        writes: &BTreeMap<(usize, String), Write>,
        checks: &mut Vec<ArgCheck>,
    ) -> Result<(), Skip> {
        let cx = self.cx;
        for target in null {
            match writes.get(&(p, target.wire.clone())) {
                None if param.role == ParamRole::New => {
                    if !matches!(
                        start_literal(cx.ts, cx.action.params[p].entity, &target.wire, target),
                        Some(None)
                    ) {
                        return Err(Skip::Combination);
                    }
                }
                None => {
                    let r = self.row_of[&p];
                    if let Some(sf) = self.field(r, &target.wire) {
                        if !sf.nullable {
                            return Err(Skip::Combination);
                        }
                        checks.push(ArgCheck::MustBeNull {
                            row: r,
                            field: sf.clone(),
                            message: format!(
                                "rdra-ish: {entity}.{} has a value, but the verified model keeps it null after {}",
                                target.wire, cx.usecase
                            ),
                        });
                    }
                }
                Some(Write::Null) => {}
                Some(_) => return Err(Skip::Combination),
            }
        }
        Ok(())
    }

    /// The version columns that `cond` compares with what the caller last saw, each with its
    /// row.
    fn seen_versions(&self, cond: ConditionKey) -> Result<Vec<(usize, Field)>, Skip> {
        let cx = self.cx;
        let body = cx.model.conditions[cond].body.as_ref();
        let conds = body.map_or(&[][..], |b| &b.conds);
        let by = body.map_or(&[][..], |b| &b.by);
        let ActionOrigin::UseCase { uc, .. } = cx.action.origin else {
            return Ok(Vec::new());
        };
        (conds.iter())
            .filter_map(|c| c.seen_version(cx.model))
            .map(|seen| {
                let written = cx.row_written(uc, seen.entity, by);
                let row = written.and_then(|p| self.row_of.get(&p).copied());
                let field = row.and_then(|r| Some((r, self.field(r, &seen.column)?.clone())));
                field.ok_or_else(|| unsupported("the version of a row the function does not take"))
            })
            .collect()
    }

    /// The guards as conditions and argument checks, and the quantifier elements they bind.
    /// A `.has` / `.none` ranges over a list of related rows, an input.
    fn conditions(
        &self,
        targets: &BTreeMap<usize, (VarId, Value)>,
        outputs: &[RowOut],
        locals: &[Local],
        inputs: &mut Vec<FnInput>,
        checks: &mut Vec<ArgCheck>,
    ) -> Result<(Vec<CondGuard>, Vec<RowParam>), Skip> {
        let cx = self.cx;
        let row_type = |entity: &str| -> Option<(String, Vec<Field>)> {
            match cx.declared.get(entity)? {
                Declared::Record(r) => {
                    let (ty, fields) = r.stored();
                    Some((ty.clone(), fields.clone()))
                }
                Declared::Sum(s) => Some((s.row.clone(), s.row_fields.clone())),
            }
        };
        // The input a choice of a written row's column became, by the column's var.
        let chosen: Vec<FnInput> = inputs.clone();
        let inputs_now = &chosen;
        let next_input = |var: VarId| -> Option<(usize, FnInput)> {
            let VarKind::Column { entity, column, .. } = &cx.ts.var(var).kind else {
                return None;
            };
            let name = self.name_of_input(&cx.ts.entity(*entity).id, column);
            let i = chosen.iter().position(|x| x.name == name)?;
            Some((i, chosen[i].clone()))
        };
        let next_value = |p: u8, column: &str| -> Option<Given> {
            let local = |name: &str| (self.date_named(name)).unwrap_or_else(|| held(name, locals));
            Some(match assigned_to(outputs, usize::from(p), column)? {
                Assigned::SumOf {
                    base,
                    amount,
                    minus,
                } => Given::Value(Operand::Sum {
                    base: Box::new(base.clone()),
                    amount: Box::new(amount.clone()),
                    minus: *minus,
                }),
                Assigned::Sum { row, field, k } => Given::Value(Operand::Sum {
                    base: Box::new(Amount::Field {
                        row: *row,
                        field: field.clone(),
                    }),
                    amount: Box::new(Amount::Number(k.abs())),
                    minus: *k < 0,
                }),
                Assigned::Local { name, .. } => Given::Value(local(name)),
                Assigned::From { row, field, .. } => Given::Value(Operand::Field {
                    row: *row,
                    field: field.clone(),
                }),
                Assigned::Input { input, .. } => match inputs_now[*input].ty {
                    InputType::Value(FieldType::Scalar(ty)) => Given::Value(Operand::Input {
                        input: *input,
                        nullable: inputs_now[*input].nullable,
                        ty,
                    }),
                    _ => return None,
                },
                Assigned::Lit {
                    lit: Lit::Int(n), ..
                } => Given::Number(*n),
                Assigned::Null => Given::Null,
                _ => return None,
            })
        };
        let mut quant = Quant {
            model: cx.model,
            row_type: &row_type,
            next_input: &next_input,
            next_value: &next_value,
            base: 0,
            n_rows: self.rows.len(),
            elems: Vec::new(),
            stack: Vec::new(),
            lists: Vec::new(),
            clock: cx.clock,
        };
        let mut conditions = Vec::new();
        // The conditions of the lines of a date, by the cell they write.
        let mut chosen_dates: Vec<ChosenDate> = Vec::new();
        for guard in &cx.action.guards {
            if let Some(dated) = self.dated(guard)? {
                // One date alone is a write (`effects`), not a condition.
                let bodies: Vec<&Pred> = dated.lines.iter().filter_map(|(_, w)| *w).collect();
                if bodies.is_empty() {
                    continue;
                }
                let mut when = Vec::new();
                for body in bodies {
                    when.push(match self.lower_guard(body, targets, &mut quant) {
                        Err(Skip::Combination) => Some(Expr::False),
                        other => other?,
                    });
                }
                if when.iter().all(Option::is_some) {
                    let any = Expr::Or(when.iter().flatten().cloned().collect()).simplify();
                    if any == Expr::False {
                        return Err(Skip::Combination);
                    }
                    let (id, label) = dated.when.clone();
                    conditions.push(self.condition(guard, id, label, any));
                }
                chosen_dates.push(((dated.param, dated.column), when));
                continue;
            }
            match guard.why {
                // The run mark: step 1 needs none (an obligation), a later step takes the mark
                // of the step before as an argument.
                // The event: the handler takes it as an argument (`event_in`).
                GuardWhy::Run { .. } | GuardWhy::Raised { .. } => {}
                // A copy is a write (`effects`), not a condition.
                GuardWhy::Copy => {}
                // `sum_conditions` reads the amount off the outputs.
                GuardWhy::Sum { .. } => {}
                // `limit_conditions` reads the range off the column each output writes.
                GuardWhy::Range => {}
                GuardWhy::Room | GuardWhy::Floor if cx.on_range(&guard.pred) => {}
                // The top of the model's Int range: the sum stays at or below the column's
                // ceiling, a constant of the module the project raises to its own limit.
                GuardWhy::Room => {
                    // Past the range the model checks the sum at its constants alone, which are no
                    // condition of the code: the numbers between them are like those beside them.
                    let within = match &guard.pred {
                        Pred::Or(parts) => &parts[0],
                        pred => pred,
                    };
                    if let Some(e) = self.lower_guard(within, targets, &mut quant)? {
                        let Expr::IntCmp {
                            row,
                            field,
                            op: CmpOp::Le,
                            ..
                        } = e
                        else {
                            return Err(unsupported(
                                "a ceiling on a column that is not a plain Int",
                            ));
                        };
                        let k = (cx.action.effects.iter())
                            .find_map(|eff| match eff {
                                Effect::Transition {
                                    var,
                                    offset: Some(k),
                                    ..
                                } if guard.pred.terms().any(
                                    |t| matches!(t, Term::Slot { var: v, .. } if v == var),
                                ) =>
                                {
                                    Some(*k)
                                }
                                _ => None,
                            })
                            .ok_or_else(|| unsupported("a ceiling with no addition"))?;
                        // `Floor` holds a subtraction.
                        if k < 0 {
                            continue;
                        }
                        let ceiling = Ceiling {
                            entity: self.rows[row].entity.clone(),
                            column: field.wire.clone(),
                            top: cx.most_of(&self.rows[row].entity, &field.wire),
                            set: None,
                        };
                        let id = format!("Ceiling_{}_{}", ceiling.entity, ceiling.column);
                        let label = format!(
                            "{}.{} stays at or below its ceiling after the addition",
                            ceiling.entity, ceiling.column
                        );
                        let e = Expr::Ceiling {
                            row,
                            field,
                            k,
                            ceiling,
                        };
                        conditions.push(self.condition(guard, id, label, e));
                    }
                }
                // Below 0 the column has no value: the subtraction runs only from `k` up.
                GuardWhy::Floor => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let (entity, column) = guard
                            .pred
                            .terms()
                            .find_map(|t| match t {
                                Term::Slot { var, .. } => match &cx.ts.var(*var).kind {
                                    VarKind::Column { entity, column, .. } => {
                                        Some((cx.ts.entity(*entity).id.clone(), column.clone()))
                                    }
                                    _ => None,
                                },
                                _ => None,
                            })
                            .ok_or_else(|| unsupported("a floor on a var that is not a column"))?;
                        conditions.push(self.condition(
                            guard,
                            format!("Floor_{entity}_{column}"),
                            format!("{entity}.{column} stays at 0 or more after the subtraction"),
                            e,
                        ));
                    }
                }
                // The from-states: the source state type holds the tag's; a second lifecycle
                // column's are a condition.
                // On a created row the arm from its start state was taken when its target was.
                GuardWhy::TransitionFrom if reads_only_created(&guard.pred, cx.action) => {}
                GuardWhy::TransitionFrom => {
                    let pred = self.chosen_froms(&guard.pred);
                    if let Some(e) = self.lower_guard(&pred, targets, &mut quant)? {
                        conditions.push(self.condition(
                            guard,
                            "TransitionFrom".to_string(),
                            "the use case moves the column only from these states".to_string(),
                            e,
                        ));
                    }
                }
                // `.when` on an arm: the successor's tag is the function's target, so the guard
                // folds to the conditions of the arm taken. On a chosen value it reads the input.
                GuardWhy::ArmCondition { .. } => {
                    let pred = self.any_mark(&guard.pred);
                    if let Some(e) = self.lower_guard(&pred, targets, &mut quant)? {
                        let (id, label) =
                            arm_conditions(cx.model, cx.ts, cx.action, self.arms, self.columns);
                        conditions.push(self.condition(guard, id, label, e));
                    }
                }
                // A key between rows an earlier step wrote, read as they are now: the step
                // waits (`Rejected`, a retry) until it holds, as `verify` explored it.
                // Every matching row of a list names a row that is there.
                GuardWhy::Owner if matches!(guard.pred, Pred::Forall { .. }) => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        // The other key it reads is the one a matching row names its parent by.
                        let matches = |var: &VarId| {
                            let of = |t: &Term| matches!(t, Term::Slot { var: v, .. } if v == var);
                            cx.each.is_some_and(|e| e.matches.terms().any(of))
                        };
                        let key = guard.pred.terms().find_map(|t| match t {
                            Term::Slot { var, .. } if !matches(var) => match cx.ts.var(*var).kind {
                                VarKind::Owner { fk, .. } => Some(fk),
                                _ => None,
                            },
                            _ => None,
                        });
                        let key = key.ok_or_else(|| {
                            unsupported("a link guard on a var that is not a key")
                        })?;
                        let fk = cx.model.foreign_key(key);
                        let (child, parent) = (
                            &cx.model.entities[fk.child].id,
                            &cx.model.entities[fk.parent].id,
                        );
                        conditions.push(self.condition(
                            guard,
                            format!("Key_{child}_{}", fk.role_or(parent)),
                            format!("each {child} names a {parent} that is there"),
                            e,
                        ));
                    }
                }
                GuardWhy::Owner if self.between_earlier_rows(guard) => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let Some(VarKind::Owner { fk, .. }) =
                            guard.pred.terms().find_map(|t| match t {
                                Term::Slot { var, .. } => Some(&cx.ts.var(*var).kind),
                                _ => None,
                            })
                        else {
                            return Err(unsupported("a link guard on a var that is not a key"));
                        };
                        let fk = cx.model.foreign_key(*fk);
                        let (child, parent) = (
                            &cx.model.entities[fk.child].id,
                            &cx.model.entities[fk.parent].id,
                        );
                        let role = fk.role_or(parent);
                        conditions.push(self.condition(
                            guard,
                            format!("Key_{child}_{role}"),
                            format!("the {child} still belongs to the {parent} of the run"),
                            e,
                        ));
                    }
                }
                GuardWhy::Owner => checks.push(self.link_check(guard)?),
                // `links` / `relinks` / `unlinks`: whether the child's key is set, a condition
                // `<Kind>_<Child>_<role>` of the step that writes the child.
                // A `links` on the row the step creates: a new row names no parent yet.
                GuardWhy::Link
                    if matches!(guard.pred, Pred::Cmp(_, TsCmp::Eq, Term::Lit(Value::NULL)))
                        && reads_only_created(&guard.pred, cx.action) => {}
                GuardWhy::Link => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let ModelRef::Link(i) = guard.site.fact else {
                            return Err(unsupported("a link guard with no `links` line"));
                        };
                        let link = &cx.model.links[i];
                        let (child, parent) = (
                            &cx.model.entities[link.child].id,
                            &cx.model.entities[link.parent].id,
                        );
                        let role = link
                            .key
                            .map(|fk| cx.model.foreign_key(fk).role_or(parent).to_string())
                            .unwrap_or_else(|| parent.clone());
                        let (kind, label) = match link.kind {
                            LinkKind::Links => {
                                ("Links", format!("the {child} is linked to no {parent} yet"))
                            }
                            LinkKind::Relinks => {
                                ("Relinks", format!("the {child} is linked to some {parent}"))
                            }
                            // Under the parent the step writes, when it writes one.
                            LinkKind::Unlinks
                                if matches!(
                                    guard.pred,
                                    Pred::Cmp(_, _, Term::Index(At::Param(_)))
                                ) =>
                            {
                                (
                                    "Unlinks",
                                    format!(
                                        "the {child} is linked to the {parent} the step writes"
                                    ),
                                )
                            }
                            LinkKind::Unlinks => {
                                ("Unlinks", format!("the {child} is linked to some {parent}"))
                            }
                        };
                        conditions.push(self.condition(
                            guard,
                            format!("{kind}_{child}_{role}"),
                            label,
                            e,
                        ));
                    }
                }
                GuardWhy::Condition { cond, .. } => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let c = &cx.model.conditions[cond];
                        conditions.push(self.condition(guard, c.id.clone(), c.label.clone(), e));
                    }
                    for (row, field) in self.seen_versions(cond)? {
                        let entity = &self.rows[row].entity;
                        let base = (self.rows[row].param)
                            .map_or_else(|| entity.clone(), |p| cx.input_base(p));
                        let input = input_index(
                            inputs,
                            self.input_name(&base, &field.wire),
                            InputType::Value(field.ty.clone()),
                            format!("The {entity}.{} the caller last saw.", field.wire),
                        );
                        inputs[input].seen = Some(row);
                        let c = &cx.model.conditions[cond];
                        let same = Expr::Compare {
                            left: Operand::Field { row, field },
                            op: CmpOp::Eq,
                            right: Operand::Input {
                                input,
                                nullable: false,
                                ty: Scalar::Int,
                            },
                        };
                        conditions.push(self.condition(guard, c.id.clone(), c.label.clone(), same));
                    }
                }
                // A delete the key's children reject: no listed child row names the row.
                GuardWhy::Restrict { fk } => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let fk = cx.model.foreign_key(fk);
                        let (child, parent) = (
                            &cx.model.entities[fk.child].id,
                            &cx.model.entities[fk.parent].id,
                        );
                        let role = fk.role_or(parent);
                        conditions.push(self.condition(
                            guard,
                            format!("Restrict_{child}_{role}"),
                            format!("no {child} names the deleted {parent}"),
                            e,
                        ));
                    }
                }
                // A raise or a run mark another call would have left on the parent: no row type holds
                // one, and `execute` adds the rows in the transaction that creates the parent.
                GuardWhy::AsCreated if reads_a_mark(cx.ts, &guard.pred) => {}
                GuardWhy::AsCreated => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let parent = &cx.ts.entity(cx.action.params[1].entity).id;
                        conditions.push(self.condition(
                            guard,
                            format!("AsCreated_{parent}"),
                            format!("the {parent} is as the call created it"),
                            e,
                        ));
                    }
                }
                // `distinct` reads it.
                GuardWhy::RolesDiffer => {}
                // A later row of one call under a key of another row of it.
                GuardWhy::RowsDiffer => {
                    if let Some(e) = self.lower_guard(&guard.pred, targets, &mut quant)? {
                        let child = &cx.ts.entity(cx.action.params[0].entity).id;
                        conditions.push(self.condition(
                            guard,
                            format!("RowsDiffer_{child}"),
                            format!("the {child} rows of one call have different keys"),
                            e,
                        ));
                    }
                }
                _ => return Err(unsupported("a guard the generator does not print")),
            }
        }

        // The lists the quantifiers range over are inputs: every row of the entity, which the
        // function filters by key.
        let mut list_input: Vec<usize> = Vec::new();
        for (name, ty) in &quant.lists {
            let entity = ty.trim_end_matches("Row");
            list_input.push(input_index(
                inputs,
                name.clone(),
                InputType::Rows(ty.clone()),
                format!("Every present {entity} row: the function keeps those its keys link."),
            ));
        }
        fn exprs<'e>(
            conditions: &'e mut [CondGuard],
            dates: &'e mut [ChosenDate],
        ) -> impl Iterator<Item = &'e mut Expr> {
            (conditions.iter_mut().map(|c| &mut c.expr))
                .chain(dates.iter_mut().flat_map(|(_, when)| when).flatten())
        }
        for e in exprs(&mut conditions, &mut chosen_dates) {
            remap_lists(e, &list_input);
        }
        // The current time, when a condition reads it.
        if exprs(&mut conditions, &mut chosen_dates).any(|e| !e.time_cmps().is_empty()) {
            let now = self.clock_input(inputs)?;
            for e in exprs(&mut conditions, &mut chosen_dates) {
                set_clock(e, now);
            }
        }
        for (cell, when) in chosen_dates {
            self.choose_dates(&cell, when);
        }
        Ok((conditions, quant.elems))
    }

    /// An `Owner` guard: the child row's key names the parent row, or the event's row.
    fn link_check(&self, guard: &Guard) -> Result<ArgCheck, Skip> {
        let cx = self.cx;
        let Pred::Cmp(
            Term::Slot {
                var,
                at: At::Param(c),
            },
            TsCmp::Eq,
            Term::Index(At::Param(q)),
        ) = &guard.pred
        else {
            return Err(unsupported("a link guard the generator does not print"));
        };
        let VarKind::Owner { fk, .. } = &cx.ts.var(*var).kind else {
            return Err(unsupported("a link guard on a var that is not a key"));
        };
        let fk = cx.model.foreign_key(*fk);
        let [(child_col, parent_col)] = fk.columns.as_slice() else {
            return Err(unsupported("a key over several columns"));
        };
        let (c, q) = (usize::from(*c), usize::from(*q));
        // A child of the row the event was raised on: its key is the event's id.
        if let (Some(&cr), Some(event_field)) = (self.row_of.get(&c), self.event_field_of(q)) {
            if !self.row_of.contains_key(&q) {
                let Some(child_field) = self.field(cr, child_col).cloned() else {
                    return Err(unsupported("a link guard on a column with no field"));
                };
                return Ok(ArgCheck::EventRow {
                    row: cr,
                    key: RowKey {
                        ty: String::new(),
                        parts: vec![child_field],
                    },
                    event_field,
                    message: format!(
                        "rdra-ish: the {} row is not a child of the row the event was raised on",
                        self.rows[cr].entity
                    ),
                });
            }
        }
        // An earlier step's row a guard reads is an argument beside its mark (`guard_reads`),
        // so a key between it and a row of this step is checked on the row as it is now.
        let mark_only = |p: usize| self.mark_of.contains_key(&p) && !self.row_of.contains_key(&p);
        if mark_only(c) || mark_only(q) {
            return Err(unsupported(
                "a key between rows an earlier step wrote, whose marks carry ids, not keys",
            ));
        }
        let (Some(&cr), Some(&qr)) = (self.row_of.get(&c), self.row_of.get(&q)) else {
            return Err(unsupported("a link guard on a created row"));
        };
        let child_field = self.field(cr, child_col).cloned();
        let parent_field = self.field(qr, parent_col).cloned();
        let (Some(child_field), Some(parent_field)) = (child_field, parent_field) else {
            return Err(unsupported("a link guard on a column with no field"));
        };
        Ok(ArgCheck::Link {
            child: cr,
            child_field,
            parent: qr,
            parent_field,
            message: match &self.rows[qr].named_by {
                Some(_) => format!(
                    "rdra-ish: the row `{}` is not the one the {} row names",
                    self.rows[qr].name, self.rows[cr].entity
                ),
                None => format!(
                    "rdra-ish: the {} row is not a child of the {} row",
                    self.rows[cr].entity, self.rows[qr].entity
                ),
            },
        })
    }

    /// The rows that the use case writes by two roles, or by a role beside its own row.
    fn distinct(&self) -> Result<Vec<Distinct>, Skip> {
        let of = |guard: &Guard| {
            let Pred::Cmp(Term::Index(a), TsCmp::Ne, Term::Index(b)) = &guard.pred else {
                return None;
            };
            let rows = (self.bind(*a)?.0, self.bind(*b)?.0);
            let row = &self.rows[rows.1];
            let key = self.cx.domain.row_key(&row.entity, &row.fields);
            Some(Distinct { rows, key: key? })
        };
        (self.cx.action.guards.iter())
            .filter(|g| g.why == GuardWhy::RolesDiffer)
            .map(|g| of(g).ok_or_else(|| unsupported("two rows by their roles it does not take")))
            .collect()
    }

    /// Whether an `Owner` guard joins two rows an earlier step wrote, each an argument.
    fn between_earlier_rows(&self, guard: &Guard) -> bool {
        let earlier = |t: &Term| match t {
            Term::Slot {
                at: At::Param(p), ..
            }
            | Term::Index(At::Param(p)) => {
                let p = usize::from(*p);
                self.mark_of.contains_key(&p) && self.row_of.contains_key(&p)
            }
            _ => false,
        };
        let terms: Vec<&Term> = guard.pred.terms().collect();
        !terms.is_empty() && terms.iter().all(|t| earlier(t))
    }

    /// An earlier step's row taken beside its mark is the row the mark names.
    fn mark_row_checks(&self, checks: &mut Vec<ArgCheck>) -> Result<(), Skip> {
        for (p, m) in &self.mark_of {
            let Some(&r) = self.row_of.get(p) else {
                continue;
            };
            let key = self.cx.id_of(&self.rows[r].entity).ok_or_else(|| {
                unsupported("a run mark on an entity with no key to name its row by")
            })?;
            checks.push(ArgCheck::MarkRow {
                row: r,
                key,
                mark: *m,
                message: format!(
                    "rdra-ish: the {} row is not the row its run mark names",
                    self.rows[r].entity
                ),
            });
        }
        Ok(())
    }

    /// A row the event was raised on is the event's row.
    fn raised_on_checks(&self, checks: &mut Vec<ArgCheck>) -> Result<(), Skip> {
        for (p, event_field) in &self.raised_on {
            if let Some(&r) = self.row_of.get(p) {
                let key = self.cx.id_of(&self.rows[r].entity).ok_or_else(|| {
                    unsupported("an event raised on an entity with no key to name its row by")
                })?;
                checks.push(ArgCheck::EventRow {
                    row: r,
                    key,
                    event_field: event_field.clone(),
                    message: format!(
                        "rdra-ish: the {} row is not the row the event was raised on",
                        self.rows[r].entity
                    ),
                });
            }
        }
        Ok(())
    }

    /// The events the use case raises, with the ids of the rows each raise marks.
    fn raised(
        &self,
        raised_at: &[(String, usize)],
        inputs: &[FnInput],
        outputs: &[RowOut],
    ) -> Result<Vec<RaisedEvent>, Skip> {
        let cx = self.cx;
        let mut raised: Vec<RaisedEvent> = Vec::new();
        for event in cx.raises {
            let mut ids = Vec::new();
            for field in event_fields(cx.ts, cx.domain, event) {
                let at = raised_at
                    .iter()
                    .find(|(e, p)| e == event && cx.entity_id(*p) == field.entity)
                    .map(|(_, p)| *p);
                let Some(p) = at else {
                    return Err(unsupported("raises an event without marking its row"));
                };
                let key = cx.id_of(&field.entity).ok_or_else(|| {
                    unsupported("an event raised on an entity with no key to name its row by")
                })?;
                let source = self.mark_source(
                    p,
                    &key,
                    inputs,
                    outputs,
                    "an event raised on a created row with no id input",
                )?;
                ids.push((field, source));
            }
            raised.push(RaisedEvent {
                ty: type_ident(event),
                ids,
            });
        }
        Ok(raised)
    }

    /// The marks the step leaves for the next one.
    fn marks_out(
        &self,
        runs: &[(usize, u8)],
        inputs: &[FnInput],
        outputs: &[RowOut],
        marks: &mut Vec<MarkDecl>,
    ) -> Result<Vec<MarkOut>, Skip> {
        let cx = self.cx;
        let mut marks_out: Vec<MarkOut> = Vec::new();
        let mut taken: Vec<String> = Vec::new();
        for &(p, step) in runs {
            if step == 0 {
                continue; // the run ends on this row: its mark is consumed
            }
            let entity = cx.entity_id(p);
            let key = cx.id_of(&entity).ok_or_else(|| {
                unsupported("a run mark on an entity with no key to name its row by")
            })?;
            let source = self.mark_source(
                p,
                &key,
                inputs,
                outputs,
                "a run mark on a created row with no id input",
            )?;
            let ty = cx.declare_mark(marks, &entity, step, key.ty);
            marks_out.push(MarkOut {
                // A run may hold two rows of one entity.
                name: fresh(format!("{}_mark", snake(&entity)), &mut taken),
                ty,
                param: p,
                step,
                from: self.mark_of.contains_key(&p).then(|| step - 1),
                source,
            });
        }
        Ok(marks_out)
    }
}

/// What the function writes to `column` of row `param`.
fn assigned_to<'o>(outputs: &'o [RowOut], param: usize, column: &str) -> Option<&'o Assigned> {
    outputs.iter().find_map(|o| match &o.kind {
        OutKind::Row { fields, .. } if o.param == param => {
            (fields.iter().find(|(f, _)| f.wire == column)).map(|(_, a)| a)
        }
        _ => None,
    })
}

/// The local `name` of `locals`.
fn held(name: &str, locals: &[Local]) -> Operand {
    (locals.iter().find(|l| l.name == name))
        .expect("a row holds a local of the function")
        .operand()
}

/// A total as a number the function calculates, for what reads its type and its sign. The
/// function has the total in [`EachDecl`] instead.
fn stand_in(total: &EachTotal) -> Local {
    let number = |n| Operand::Number { n, ty: Scalar::Int };
    let least = match takes_negatives(&total.amount.limit) {
        true => -1,
        false => 0,
    };
    Local {
        name: total.name.clone(),
        of: LocalOf {
            row: String::new(),
            column: total.name.clone(),
            cast: None,
        },
        left: number(0),
        op: ArithOp::Add,
        right: number(least),
        ty: Scalar::Int,
        precision: None,
        scale: None,
        message: String::new(),
    }
}

/// Whether a side of a sum may be below 0: one its column's `@range` lets be, or a calculated
/// number that is not a sum or a product of numbers from 0 up.
fn signed(amount: &Amount, inputs: &[FnInput], locals: &[Local]) -> bool {
    match amount {
        Amount::Field { field, .. } => field.derived.is_some() || takes_negatives(&field.limit),
        Amount::Input(input) => takes_negatives(&inputs[*input].limit),
        Amount::Number(n) => *n < 0,
        Amount::Local(name) => signed_local(name, inputs, locals),
    }
}

fn takes_negatives(limit: &Option<Limit>) -> bool {
    limit.as_ref().is_some_and(Limit::takes_negatives)
}

fn signed_local(name: &str, inputs: &[FnInput], locals: &[Local]) -> bool {
    let side = |o: &Operand| match o {
        Operand::Field { field, .. } => field.derived.is_some() || takes_negatives(&field.limit),
        Operand::Input { input, .. } => takes_negatives(&inputs[*input].limit),
        Operand::Number { n, .. } => *n < 0,
        Operand::Local { name, .. } => signed_local(name, inputs, locals),
        Operand::Choice { .. } | Operand::Sum { .. } => true,
    };
    (locals.iter().find(|l| l.name == name))
        .is_none_or(|l| l.op == ArithOp::Sub || side(&l.left) || side(&l.right))
}

/// What a column of a written row takes, before `Frame::calculate` works it out: a printer takes
/// an [`Assigned`] alone.
#[derive(Clone, Debug)]
pub(super) enum Draft {
    Held(Assigned),
    /// The `base` less `amount`, or plus it.
    Sum {
        base: Side,
        amount: Side,
        minus: bool,
    },
    /// What the step writes to `column` of the row it creates for action param `param`.
    Copy {
        param: usize,
        column: String,
    },
    /// A `@derived` column's value, from what the others hold.
    Derived,
}

impl From<Assigned> for Draft {
    fn from(held: Assigned) -> Self {
        Self::Held(held)
    }
}

/// A side of a sum, before `Cells::amount` finds it.
#[derive(Clone, Debug)]
pub(super) enum Side {
    Held(Amount),
    /// The column of the row of action param `param`.
    Of {
        param: usize,
        column: String,
    },
}

/// The row as it is printed; the function is refused where a column of it has no value.
fn settled(row: RowOut<Draft>) -> Result<RowOut, Skip> {
    let kind = match row.kind {
        OutKind::Deleted { row, id } => OutKind::Deleted { row, id },
        OutKind::Row {
            ty,
            tag,
            fields,
            always_null,
        } => OutKind::Row {
            ty,
            tag,
            fields: (fields.into_iter())
                .map(|(f, draft)| match draft {
                    Draft::Held(held) => Ok((f, held)),
                    _ => Err(unsupported("a column the function does not calculate")),
                })
                .collect::<Result<_, _>>()?,
            always_null,
        },
    };
    Ok(RowOut {
        name: row.name,
        param: row.param,
        kind,
    })
}

/// The columns of the rows a function writes, as `Frame::calculate` gives them their values: a
/// cell is the index of a row and of a field of it.
struct Cells<'f, 'c> {
    frame: &'f Frame<'c>,
    outputs: Vec<RowOut<Draft>>,
    inputs: &'f mut Vec<FnInput>,
    doc: &'f mut Vec<String>,
    /// What the names of the locals begin with.
    prefix: &'f str,
    locals: Vec<Local>,
    begun: BTreeSet<(usize, usize)>,
}

impl Cells<'_, '_> {
    fn fields(&self, o: usize) -> &[(Field, Draft)] {
        match &self.outputs[o].kind {
            OutKind::Row { fields, .. } => fields,
            OutKind::Deleted { .. } => &[],
        }
    }

    /// The cell of `column` of the row the function writes for `param`.
    fn cell(&self, param: usize, column: &str) -> Option<(usize, usize)> {
        let o = self.outputs.iter().position(|o| o.param == param)?;
        let i = self.fields(o).iter().position(|(f, _)| f.wire == column)?;
        Some((o, i))
    }

    /// Gives `cell` its value, after those it reads.
    fn settle(&mut self, cell: (usize, usize)) -> Result<(), Skip> {
        let (o, i) = cell;
        let (target, draft) = self.fields(o)[i].clone();
        if matches!(draft, Draft::Held(_)) {
            return Ok(());
        }
        if !self.begun.insert(cell) {
            return Err(unsupported("calculated columns that read each other"));
        }
        let value = match draft {
            Draft::Held(kept) => kept,
            Draft::Derived => {
                let param = self.outputs[o].param;
                for column in target.derived.iter().flat_map(|e| derived::reads(e)) {
                    if let Some(read) = self.cell(param, &column) {
                        self.settle(read)?;
                    }
                }
                self.derived(o, &target)
            }
            Draft::Sum {
                base,
                amount,
                minus,
            } => {
                let (base, amount) = (self.amount(base)?, self.amount(amount)?);
                self.sum(o, &target, (base, amount, minus))?
            }
            Draft::Copy { param, column } => self.copy(&target, param, &column)?,
        };
        if let OutKind::Row { fields, .. } = &mut self.outputs[o].kind {
            fields[i].1 = Draft::Held(value);
        }
        Ok(())
    }

    /// What the function writes to row `o`, for the expressions that read it.
    fn with_row<T>(&mut self, o: usize, read: impl FnOnce(&mut derived::RowValues<'_>) -> T) -> T {
        let cx = self.frame.cx;
        let row = &self.outputs[o];
        let OutKind::Row {
            tag,
            fields,
            always_null,
            ..
        } = &row.kind
        else {
            unreachable!("a deleted row has no cells");
        };
        let param = row.param;
        let dates = self.frame.dates.borrow().by_column(param);
        let mut values = derived::RowValues {
            model: cx.model,
            domain: cx.domain,
            key: cx.ts.entity(cx.action.params[row.param].entity).key,
            row: &row.name,
            prefix: self.prefix,
            fields,
            tag: tag.as_ref(),
            null: always_null,
            inputs: self.inputs,
            dates,
            locals: std::mem::take(&mut self.locals),
        };
        let out = read(&mut values);
        self.locals = values.locals;
        self.frame.dates.borrow_mut().add(param, values.dates);
        out
    }

    /// The value of the `@derived` column `field` of row `o`, or an input where the function
    /// cannot compute it.
    fn derived(&mut self, o: usize, field: &Field) -> Assigned {
        let value = self.with_row(o, |row| row.value(&field.wire));
        value.unwrap_or_else(|why| {
            let entity = self.frame.cx.entity_id(self.outputs[o].param);
            let base = self.frame.cx.input_base(self.outputs[o].param);
            let name = self.frame.input_name(&base, &field.wire);
            let input = input_index(
                self.inputs,
                name.clone(),
                InputType::Value(field.ty.clone()),
                format!("{entity}.{} of the written row.", field.wire),
            );
            self.inputs[input].nullable = field.nullable;
            self.inputs[input].wrapped = field.wrapped;
            let expr = field.derived.as_ref().map(|e| e.display());
            self.doc.push(format!(
                "`{name}` is an input: {entity}.{} is derived ({}), and this function does not compute it because {why}. Pass the value it has on the written row.",
                field.wire,
                expr.unwrap_or_default()
            ));
            Assigned::Input { input, wrap: false }
        })
    }

    /// Where a side of a sum comes from: the argument row's field, or for a row the step creates
    /// what the function writes to the column.
    fn amount(&mut self, side: Side) -> Result<Amount, Skip> {
        let (param, column) = match &side {
            Side::Held(amount) => return Ok(amount.clone()),
            Side::Of { param, column } => (param, column),
        };
        let frame = self.frame;
        let refused = || unsupported("a sum of a column the function does not hold as a number");
        let whole = |f: &Field| f.ty == FieldType::Scalar(Scalar::Int);
        if frame.cx.action.params[*param].role != ParamRole::New {
            let row = *frame.row_of.get(param).ok_or_else(refused)?;
            let field = (frame.field(row, column))
                .filter(|f| whole(f) && !f.nullable)
                .ok_or_else(refused)?;
            return Ok(Amount::Field {
                row,
                field: field.clone(),
            });
        }
        let (o, i) = self.cell(*param, column).ok_or_else(refused)?;
        if !whole(&self.fields(o)[i].0) {
            return Err(refused());
        }
        self.settle((o, i))?;
        let Draft::Held(held) = self.fields(o)[i].1.clone() else {
            return Err(refused());
        };
        match held {
            Assigned::Input { input, .. } if !self.inputs[input].nullable => {
                Ok(Amount::Input(input))
            }
            Assigned::From { row, field, .. } if whole(&field) && !field.nullable => {
                Ok(Amount::Field { row, field })
            }
            Assigned::Lit {
                lit: Lit::Int(n), ..
            } => Ok(Amount::Number(n)),
            Assigned::Local {
                name,
                nullable: false,
                ..
            } => Ok(Amount::Local(name)),
            // A sum of the same step, calculated once for both.
            Assigned::Sum { .. } | Assigned::SumOf { .. } => {
                (self.with_row(o, |row| row.number(column))).ok_or_else(refused)
            }
            _ => Err(refused()),
        }
    }

    /// The sum the function writes to `target` of row `o`.
    fn sum(
        &mut self,
        o: usize,
        target: &Field,
        (base, amount, minus): (Amount, Amount, bool),
    ) -> Result<Assigned, Skip> {
        let top = i64::from(self.frame.cx.ts.bounds.int_max);
        let by = |n: i64| if minus { n.checked_neg() } else { Some(n) };
        let calculated = match &amount {
            Amount::Field { field, .. } => field.derived.is_some(),
            Amount::Local(_) => true,
            _ => false,
        };
        // A number below 0 taken away adds, so the result needs both ends of the range tested.
        if minus && calculated && signed(&amount, self.inputs, &self.locals) {
            let name = self.with_row(o, |row| row.sum_of(&target.wire, base, minus, amount));
            return Ok(Assigned::Local {
                name,
                nullable: false,
                wrap: target.nullable,
            });
        }
        Ok(match (base, amount) {
            // Past the checked range, or on a column with a limit of its own, it stays a sum,
            // which `sum_conditions` or `limit_conditions` holds to what the column takes.
            (Amount::Number(a), Amount::Number(b))
                if target.limit.is_none()
                    && by(b)
                        .and_then(|b| a.checked_add(b))
                        .is_some_and(|n| (0..=top).contains(&n)) =>
            {
                Assigned::Lit {
                    lit: Lit::Int(if minus { a - b } else { a + b }),
                    wrap: target.nullable,
                }
            }
            (Amount::Field { row, field }, Amount::Number(n)) if by(n).is_some() => Assigned::Sum {
                row,
                field,
                k: by(n).unwrap_or_default(),
            },
            (base, amount) => Assigned::SumOf {
                base,
                amount,
                minus,
            },
        })
    }

    /// What `target` holds as a copy of the calculated `column` of the row created for `param`.
    fn copy(&mut self, target: &Field, param: usize, column: &str) -> Result<Assigned, Skip> {
        let refused = || unsupported("a copy of a column the function does not calculate");
        let cell = self.cell(param, column).ok_or_else(refused)?;
        self.settle(cell)?;
        let may_be_null = |nullable: bool| match nullable && !target.nullable {
            true => Err(unsupported(
                "a copy from a column that may be null to one that may not",
            )),
            false => Ok(target.nullable && !nullable),
        };
        let Draft::Held(held) = self.fields(cell.0)[cell.1].1.clone() else {
            return Err(refused());
        };
        Ok(match held {
            Assigned::Null if target.nullable => Assigned::Null,
            Assigned::Null => return Err(Skip::Combination),
            Assigned::Lit { lit, .. } => Assigned::Lit {
                lit,
                wrap: target.nullable,
            },
            Assigned::Input { input, .. } => Assigned::Input {
                input,
                wrap: may_be_null(self.inputs[input].nullable)?,
            },
            Assigned::Local { name, nullable, .. } => Assigned::Local {
                name,
                nullable,
                wrap: may_be_null(nullable)?,
            },
            _ => return Err(refused()),
        })
    }
}
