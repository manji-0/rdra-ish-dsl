//! `sets(...)` effect value parsing.

use crate::analysis_diag::{push_error, push_error_cmp};
use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::DiagCtxt;
use crate::model::{
    ColumnEffect, ColumnType, DerivedExpr, Duration, EffectValue, EntityKey, ModelColumn, Number,
    QualifiedModelColumnRef, SemanticModel, SetValue, TimeBase, Variation, VariationKey,
};
use crate::tx::{infer_usecase_transactions, UcWrite, WriteKind};
use rdra_ish_syntax::ast::{ArithOp, CmpOp, Comparison, Operand, QualifiedColumnRef};
use slotmap::SlotMap;

use super::comparison::type_category;
use super::constraint::{find_entity_column, resolve_entity_qref};
use super::qref_util::qref_id;

fn is_pg_special_type(s: &str) -> bool {
    matches!(
        s,
        "json"
            | "jsonb"
            | "uuid"
            | "timestamptz"
            | "timestamp"
            | "timetz"
            | "time"
            | "date"
            | "interval"
            | "inet"
            | "cidr"
            | "macaddr"
            | "macaddr8"
            | "bytea"
            | "tsvector"
            | "tsquery"
            | "xml"
            | "point"
            | "line"
            | "lseg"
            | "box"
            | "path"
            | "polygon"
            | "circle"
            | "money"
            | "bit"
            | "varbit"
            | "int4range"
            | "int8range"
            | "numrange"
            | "tsrange"
            | "tstzrange"
            | "daterange"
    )
}

pub(crate) fn parse_effect_value(
    variations: &SlotMap<VariationKey, Variation>,
    col: &ModelColumn,
    lit: &str,
) -> Result<EffectValue, RdraError> {
    match lit {
        "null" => {
            return if col.is_nullable {
                Ok(EffectValue::Null)
            } else {
                Err(RdraError::NullOnNonNullable {
                    col: col.name.clone(),
                })
            };
        }
        "present" => {
            return if col.is_nullable {
                Ok(EffectValue::Present)
            } else {
                Err(RdraError::NullOnNonNullable {
                    col: col.name.clone(),
                })
            };
        }
        _ => {}
    }

    if is_pg_special_type(lit) {
        return Err(RdraError::PgTypeNameInSets {
            name: lit.to_string(),
        });
    }

    match &col.col_type {
        ColumnType::Enum(variants) => {
            if variants.iter().any(|v| v == lit) {
                Ok(EffectValue::EnumVariant(lit.to_string()))
            } else {
                Err(RdraError::InvalidEnumVariant {
                    col: col.name.clone(),
                    value: lit.to_string(),
                    allowed: variants.join(", "),
                })
            }
        }
        ColumnType::Variation(key) => {
            let variation = variations.get(*key);
            let values = variation.map(|v| v.value_names()).unwrap_or_default();
            if values.iter().any(|v| v == lit) {
                Ok(EffectValue::EnumVariant(lit.to_string()))
            } else {
                Err(RdraError::InvalidVariationValue {
                    variation: variation.map(|v| v.id.clone()).unwrap_or_default(),
                    value: lit.to_string(),
                    allowed: values.join(", "),
                })
            }
        }
        ColumnType::Bool => match lit {
            "true" => Ok(EffectValue::Bool(true)),
            "false" => Ok(EffectValue::Bool(false)),
            _ => Err(RdraError::InvalidBoolValue {
                col: col.name.clone(),
                value: lit.to_string(),
            }),
        },
        ColumnType::Int
        | ColumnType::Money
        | ColumnType::Decimal
        | ColumnType::Date
        | ColumnType::DateTime => lit.parse::<i64>().map(EffectValue::Int).map_err(|_| {
            RdraError::EffectOnNonStateColumn {
                col: col.name.clone(),
                col_type: format!("{:?} (expected integer literal)", col.col_type),
            }
        }),
        _ => Err(RdraError::EffectOnNonStateColumn {
            col: col.name.clone(),
            col_type: format!("{:?}", col.col_type),
        }),
    }
}

/// `sets(UC, E.column == F.source)`: the target column of `E` and the column it copies, or
/// `None` when the comparison is no copy (another operator, or a right-hand side that is not
/// `Entity.column`). `Err` after reporting an unknown column or entity, or a source whose
/// values the target cannot hold.
pub(crate) fn resolve_copy(
    model: &SemanticModel,
    entity: EntityKey,
    cmp: &Comparison,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Result<Option<(String, QualifiedModelColumnRef)>, ()> {
    let Operand::QualifiedColumn(source) = &cmp.rhs else {
        return Ok(None);
    };
    if cmp.op != CmpOp::Eq {
        return Ok(None);
    }
    let entity_id = &model.entities[entity].id;
    let column = match &cmp.lhs {
        Operand::Column(name) => name.clone(),
        Operand::QualifiedColumn(q) if qref_id(&q.entity).as_ref() == Some(entity_id) => {
            q.column.clone()
        }
        _ => return Ok(None),
    };
    let target = find_entity_column(model, entity, &column, cmp.span.clone(), ctx, diags);
    let source_entity = resolve_entity_qref(model, "sets", &source.entity, ctx, diags);
    let (Some(target), Some(source_entity)) = (target, source_entity) else {
        return Err(());
    };
    let Some(source_col) = find_entity_column(
        model,
        source_entity,
        &source.column,
        source.span.clone(),
        ctx,
        diags,
    ) else {
        return Err(());
    };
    if !holds_state(&target) {
        let err = RdraError::EffectOnNonStateColumn {
            col: target.name.clone(),
            col_type: format!("{:?}", target.col_type),
        };
        push_error(ctx, diags, cmp.span.clone(), err);
        return Err(());
    }
    if let Err(reason) = copyable(&target, &source_col, &model.entities[source_entity].columns) {
        let source_id = &model.entities[source_entity].id;
        let err = RdraError::SetsCopyMismatch {
            target: format!(
                "{entity_id}.{} ({})",
                target.name,
                type_text(model, &target)
            ),
            copied: format!(
                "{source_id}.{} ({})",
                source_col.name,
                type_text(model, &source_col)
            ),
            reason: reason.to_string(),
        };
        push_error_cmp(ctx, diags, cmp, err);
        return Err(());
    }
    Ok(Some((
        column,
        QualifiedModelColumnRef {
            entity: source_entity,
            column: source.column.clone(),
            given: false,
        },
    )))
}

/// `sets(UC, E.column == now)`, and `now`, the column itself or another date with a length of
/// time after it (`+ days(14)`): the column and its value, or `None` when the comparison is
/// none of these. `Err` after reporting an unknown column or a form no step can follow
/// (`SetsDateUnsupported`): a column that is no date, a date of the other type, hours on a
/// `Date`, or a date that may be null for a column that may not.
pub(crate) fn resolve_time(
    model: &SemanticModel,
    entity: EntityKey,
    statement: &str,
    cmp: &Comparison,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Result<Option<(String, SetValue)>, ()> {
    let amount = cmp.offset.as_ref().map(|o| &o.amount);
    if cmp.rhs != Operand::Now && !matches!(amount, Some(Operand::Duration(_))) {
        return Ok(None);
    }
    let refuse = |diags: &mut Vec<Diagnostic>, reason: String| {
        let err = RdraError::SetsDateUnsupported {
            statement: statement.to_string(),
            reason,
        };
        push_error_cmp(ctx, diags, cmp, err);
        Err(())
    };
    let entity_id = &model.entities[entity].id;
    let column = match &cmp.lhs {
        Operand::Column(name) => name.clone(),
        Operand::QualifiedColumn(q) => q.column.clone(),
        _ => return refuse(diags, "the left-hand side is not a column".to_string()),
    };
    if cmp.op != CmpOp::Eq {
        let reason = "a step leaves one value, so the operator is `==`";
        return refuse(diags, reason.to_string());
    }
    let Some(target) = find_entity_column(model, entity, &column, cmp.span.clone(), ctx, diags)
    else {
        return Err(());
    };
    let is_date = |c: &ModelColumn| matches!(c.col_type, ColumnType::Date | ColumnType::DateTime);
    if !is_date(&target) {
        let ty = type_text(model, &target);
        let reason = format!("`{entity_id}.{column}` is {ty}, not a `Date` or `DateTime`");
        return refuse(diags, reason);
    }
    if target.derived_expr.is_some() {
        let reason = format!("`{entity_id}.{column}` is `@derived`, which no step writes");
        return refuse(diags, reason);
    }
    let shift = match &cmp.offset {
        None => None,
        Some(offset) => {
            let Operand::Duration(lit) = &offset.amount else {
                let reason =
                    "a date moves by a length of time: `days(14)`, `hours(4)`, `minutes(10)`";
                return refuse(diags, reason.to_string());
            };
            match Duration::read(lit, offset.op == ArithOp::Sub, &target.col_type) {
                Ok(shift) => Some(shift),
                Err(Some(reason)) => return refuse(diags, reason),
                // The parser reports a unit it does not know.
                Err(None) => return Err(()),
            }
        }
    };
    let base = match &cmp.rhs {
        Operand::Now => TimeBase::Now,
        Operand::QualifiedColumn(q)
            if qref_id(&q.entity).as_ref() == Some(entity_id) && q.column == column =>
        {
            TimeBase::Own
        }
        Operand::QualifiedColumn(q) => {
            let Some(source) = resolve_entity_qref(model, "sets", &q.entity, ctx, diags) else {
                return Err(());
            };
            let found = find_entity_column(model, source, &q.column, q.span.clone(), ctx, diags);
            let Some(read) = found else {
                return Err(());
            };
            let text = format!("{}.{}", model.entities[source].id, q.column);
            if read.col_type != target.col_type {
                let (from, to) = (type_text(model, &read), type_text(model, &target));
                let reason =
                    format!("`{text}` is {from} and `{entity_id}.{column}` is {to}: a date moves within one type");
                return refuse(diags, reason);
            }
            let columns = &model.entities[source].columns;
            if (read.is_nullable || null_operand(columns, &read).is_some()) && !target.is_nullable {
                let reason = format!(
                    "`{text}` may be null and `{entity_id}.{column}` may not: mark it `@null` too"
                );
                return refuse(diags, reason);
            }
            TimeBase::Column(QualifiedModelColumnRef {
                entity: source,
                column: q.column.clone(),
                given: false,
            })
        }
        _ => {
            let reason = "a length of time is added to `now` or to a date column";
            return refuse(diags, reason.to_string());
        }
    };
    Ok(Some((column, SetValue::Time { base, shift })))
}

/// `sets(UC, E.column == E.column + k)` or `- k`: the column and the addition (`k` negative for
/// `- k`; a column of another row stands for `k` too), or `None` when the comparison has no
/// offset. With two columns the base may be another column than the one written. `Err` after
/// reporting an unknown column, or any other form (`SetsOffsetUnsupported`): another operator, a
/// number added to another column, a column that is not an `Int`, `Money` or `Decimal`, one marked
/// `@null` or `@derived`, one read that may be null, or an amount column where one of the columns is not an `Int`.
pub(crate) fn resolve_offset(
    model: &SemanticModel,
    entity: EntityKey,
    statement: &str,
    cmp: &Comparison,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Result<Option<(String, SetValue)>, ()> {
    let Some(offset) = &cmp.offset else {
        return Ok(None);
    };
    let refuse = |diags: &mut Vec<Diagnostic>, reason: String| {
        let err = RdraError::SetsOffsetUnsupported {
            statement: statement.to_string(),
            reason,
        };
        push_error_cmp(ctx, diags, cmp, err);
        Err(())
    };
    let entity_id = &model.entities[entity].id;
    let column = match &cmp.lhs {
        Operand::Column(name) => name.clone(),
        Operand::QualifiedColumn(q) => q.column.clone(),
        _ => return refuse(diags, "the left-hand side is not a column".to_string()),
    };
    if cmp.op != CmpOp::Eq {
        return refuse(
            diags,
            "a step leaves one value, so the operator is `==`".to_string(),
        );
    }
    let Operand::QualifiedColumn(base) = &cmp.rhs else {
        return refuse(
            diags,
            format!("the base is not `{entity_id}.{column}` or another column"),
        );
    };
    let own = qref_id(&base.entity).as_ref() == Some(entity_id) && base.column == column;
    let minus = offset.op == ArithOp::Sub;
    // A column an addition reads: an `Int` that is never null.
    let read = |q: &QualifiedColumnRef, what: &str, diags: &mut Vec<Diagnostic>| {
        let Some(source) = resolve_entity_qref(model, "sets", &q.entity, ctx, diags) else {
            return Err(());
        };
        let found = find_entity_column(model, source, &q.column, q.span.clone(), ctx, diags);
        let Some(read) = found else {
            return Err(());
        };
        let text = format!("{}.{}", model.entities[source].id, q.column);
        if read.col_type != ColumnType::Int || read.is_nullable {
            let ty = type_text(model, &read);
            let reason = format!("the {what} `{text}` is {ty}, not an `Int` without `@null`");
            let _ = refuse(diags, reason);
            return Err(());
        }
        if let Some(null) = null_operand(&model.entities[source].columns, &read) {
            let reason = format!(
                "the {what} `{text}` is null while `{null}` is, and a null has no value to add"
            );
            let _ = refuse(diags, reason);
            return Err(());
        }
        if reads_no_column(&model.entities[source].columns, &read) {
            let reason = format!("the {what} `{text}` is the same number on every row");
            let _ = refuse(diags, reason);
            return Err(());
        }
        Ok(QualifiedModelColumnRef {
            entity: source,
            column: q.column.clone(),
            given: false,
        })
    };
    let value = match &offset.amount {
        Operand::QualifiedColumn(q) => SetValue::AddColumn {
            base: match own {
                true => None,
                false => Some(read(base, "base", diags)?),
            },
            amount: read(q, "amount", diags)?,
            minus,
        },
        Operand::IntLit(_) if !own => {
            return refuse(diags, format!(
                "a number is added to `{entity_id}.{column}` itself only; to number new rows, keep the next number on the row they belong to, copy it, and add 1 to it there"
            ))
        }
        Operand::IntLit(text) => match text.parse::<i64>() {
            Ok(k) => SetValue::Add(if minus { -k } else { k }),
            Err(_) => return refuse(diags, format!("`{text}` is too large")),
        },
        _ => unreachable!("the parser admits no other amount"),
    };
    let Some(target) = find_entity_column(model, entity, &column, cmp.span.clone(), ctx, diags)
    else {
        return Err(());
    };
    if !matches!(
        target.col_type,
        ColumnType::Int | ColumnType::Money | ColumnType::Decimal
    ) || (matches!(value, SetValue::AddColumn { .. }) && target.col_type != ColumnType::Int)
    {
        return refuse(
            diags,
            match value {
                _ if matches!(target.col_type, ColumnType::Date | ColumnType::DateTime) => format!(
                    "`{column}` is {}, which moves by a length of time: `days(14)`, `hours(4)`, `minutes(10)`",
                    type_text(model, &target)
                ),
                SetValue::AddColumn { .. } => format!(
                    "`{column}` is {}, and an amount read from a column goes to an `Int`",
                    type_text(model, &target)
                ),
                _ => format!(
                    "`{column}` is {}, not an `Int`, `Money` or `Decimal`",
                    type_text(model, &target)
                ),
            },
        );
    }
    if target.is_nullable {
        return refuse(diags, format!(
            "`{column}` is `@null`, and a null has no value to add to; drop `@null`, or set a literal first"
        ));
    }
    if target.derived_expr.is_some() {
        return refuse(
            diags,
            format!("`{column}` is `@derived`, which no step writes"),
        );
    }
    Ok(Some((column, value)))
}

/// After the foreign keys resolve: a copy from or into a relate's foreign key column, which
/// is the relate's owner rather than a state column, is `EffectOnNonStateColumn`.
pub(super) fn reject_key_copies(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for ce in &model.column_effects {
        let mut sources = ce.value.sources().peekable();
        if sources.peek().is_none() {
            continue;
        }
        let key = std::iter::once((ce.entity, &ce.column))
            .chain(sources.map(|source| (source.entity, &source.column)))
            .find(|(ek, column)| model.column_fk(*ek, column).is_some());
        let Some((_, column)) = key else {
            continue;
        };
        let err = RdraError::EffectOnNonStateColumn {
            col: column.clone(),
            col_type: "a relate's foreign key".to_string(),
        };
        diags.push(match &ce.site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    }
}

/// `RoleNotUpdated` for a `.role(..)` of a `sets` or `transitions` that names neither a row that
/// an `updates(..).role(..)` of the use case writes, nor the key of a copy.
pub(super) fn reject_unread_roles(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    let sets = (model.column_effects.iter())
        .filter(|ce| ce.value.sources().next().is_none())
        .map(|ce| ("sets", ce.origin, ce.entity, &ce.by, &ce.site));
    let transitions = (model.state_transitions.iter())
        .map(|t| ("transitions", t.usecase, t.entity, &t.by, &t.site));
    let mut reported = Vec::new();
    for (pred, uc, entity, by, site) in sets.chain(transitions) {
        let Some(role) = by.first() else { continue };
        if model.role_written(uc, entity, by).is_some() || reported.contains(&site) {
            continue;
        }
        reported.push(site);
        let err = RdraError::RoleNotUpdated {
            pred: pred.to_string(),
            usecase: model.use_cases[uc].id.clone(),
            entity: model.entities[entity].id.clone(),
            role: role.clone(),
        };
        diags.push(match site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    }
}

/// Each use case that updates a row of an entity with a `@version` column adds 1 to it, as
/// `sets(UC, E.version == E.version + 1)` does, unless a line of the use case gives the column
/// a value itself.
pub(super) fn advance_versions(model: &mut SemanticModel) {
    let mut advanced = Vec::new();
    for tx in infer_usecase_transactions(model) {
        let writes: Vec<&UcWrite> = tx.writes().collect();
        for e in writes.iter().map(|w| w.entity) {
            // A row the use case creates starts at the default, and one it deletes is gone.
            if (writes.iter()).any(|w| w.entity == e && w.kind != WriteKind::Updates) {
                continue;
            }
            let Some(version) = model.entities[e].columns.iter().find(|c| c.is_version) else {
                continue;
            };
            let gives = |uc, entity, column: &str| {
                (uc, entity, column) == (tx.usecase, e, version.name.as_str())
            };
            let given = (model.column_effects.iter())
                .any(|ce| gives(ce.origin, ce.entity, &ce.column))
                || (model.column_choices.iter()).any(|c| gives(c.origin, c.entity, &c.column));
            let added = (tx.usecase, e, version.name.clone());
            if !given && !advanced.contains(&added) {
                advanced.push(added);
            }
        }
    }
    let mut roles = Vec::new();
    for uc in model.use_cases.keys() {
        for (entity, role, _) in model.role_updates(uc) {
            let columns = &model.entities[entity].columns;
            let Some(version) = columns.iter().find(|c| c.is_version) else {
                continue;
            };
            let given = model.column_effects.iter().any(|ce| {
                (ce.origin, ce.entity, &ce.column) == (uc, entity, &version.name)
                    && model.role_written(uc, entity, &ce.by) == Some(role)
            });
            let added = (uc, entity, version.name.clone(), vec![role.to_string()]);
            if !given && !roles.contains(&added) {
                roles.push(added);
            }
        }
    }
    let own = advanced
        .into_iter()
        .map(|(uc, e, column)| (uc, e, column, Vec::new()));
    let lines: Vec<ColumnEffect> = own
        .chain(roles)
        .map(|(origin, entity, column, by)| ColumnEffect {
            origin,
            entity,
            column,
            value: SetValue::Add(1),
            by,
            guard: None,
            site: None,
        })
        .collect();
    model.column_effects.extend(lines);
}

/// `sets(UC, E.col == 0)` on a column whose `@range` leaves the number out is
/// `ValueOutsideRange`.
pub(super) fn reject_sets_outside_range(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for ce in &model.column_effects {
        let SetValue::Value(EffectValue::Int(n)) = ce.value else {
            continue;
        };
        let entity = &model.entities[ce.entity];
        let column = entity.columns.iter().find(|c| c.name == ce.column);
        let Some(range) = column.and_then(|c| c.range.as_ref()) else {
            continue;
        };
        if range.contains(&Number::from(n)) {
            continue;
        }
        let err = RdraError::ValueOutsideRange {
            usecase: model.use_cases[ce.origin].id.clone(),
            column: format!("{}.{}", entity.id, ce.column),
            value: n,
            range: range.to_string(),
        };
        diags.push(match &ce.site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    }
}

/// `sets(UC, E.col == F.source)` between columns whose conditions no value meets together is
/// `CopyOutsideCondition`: no call could write one.
pub(super) fn reject_copies_outside_condition(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for ce in &model.column_effects {
        let SetValue::Copy(source) = &ce.value else {
            continue;
        };
        let find = |entity, name: &str| {
            let columns: &[ModelColumn] = &model.entities[entity].columns;
            columns.iter().find(|c| c.name == name)
        };
        let (Some(to), Some(from)) = (
            find(ce.entity, &ce.column),
            find(source.entity, &source.column),
        ) else {
            continue;
        };
        if to.shares_a_value_with(from) {
            continue;
        }
        let named = |entity, column: &ModelColumn| {
            let conditions = column.conditions_display();
            match conditions.is_empty() {
                true => format!("{}.{}", model.entities[entity].id, column.name),
                false => format!(
                    "{}.{} ({conditions})",
                    model.entities[entity].id, column.name
                ),
            }
        };
        let err = RdraError::CopyOutsideCondition {
            usecase: model.use_cases[ce.origin].id.clone(),
            target: named(ce.entity, to),
            copied: named(source.entity, from),
        };
        diags.push(match &ce.site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    }
}

/// A column's type as the DSL writes it, `@null` included.
fn type_text(model: &SemanticModel, col: &ModelColumn) -> String {
    let base = match &col.col_type {
        ColumnType::Enum(values) => format!("Enum({})", values.join(", ")),
        ColumnType::Variation(key) => model
            .variations
            .get(*key)
            .map_or_else(|| "variation".to_string(), |v| v.id.clone()),
        other => format!("{other:?}"),
    };
    if col.is_nullable {
        format!("{base} @null")
    } else {
        base
    }
}

/// A column a `sets` may write: one with a finite set of values, or a nullable one.
fn holds_state(col: &ModelColumn) -> bool {
    col.is_nullable || !matches!(col.col_type, ColumnType::String)
}

/// Whether every value `source` may hold is a value of `target`: one Enum's variants, one
/// variation, Bool, two Int-typed (Int, Money, Decimal) or two Date-typed (Date, DateTime)
/// columns, or two Strings; a nullable source needs a nullable target. A `@derived` source is
/// arithmetic over the other `columns` of its entity, and null while one it reads is.
fn copyable(
    target: &ModelColumn,
    source: &ModelColumn,
    columns: &[ModelColumn],
) -> Result<(), &'static str> {
    if matches!(source.derived_expr, Some(DerivedExpr::Logical(_))) {
        return Err("have a @derived source that is a condition, which no step holds as a value");
    }
    if reads_no_column(columns, source) {
        return Err("have a @derived source that reads no column: set the number itself");
    }
    let same = match (&target.col_type, &source.col_type) {
        (ColumnType::Enum(a), ColumnType::Enum(b)) => a == b,
        (ColumnType::Variation(a), ColumnType::Variation(b)) => a == b,
        (ColumnType::Bool, ColumnType::Bool) | (ColumnType::String, ColumnType::String) => true,
        (a, b) => type_category(a) == type_category(b) && type_category(a) != "equality",
    };
    if !same {
        return Err("hold different sets of values");
    }
    if target.is_nullable {
        return Ok(());
    }
    if source.is_nullable {
        return Err("differ in nullability: the source may be null and the target may not");
    }
    if null_operand(columns, source).is_some() {
        return Err("differ in nullability: the source reads a column that may be null, and the target may not be");
    }
    Ok(())
}

/// The columns that the arithmetic or the date of the `@derived` column `of` reads, through other derived
/// ones too; none for a column with no such expression.
fn operands<'c>(columns: &'c [ModelColumn], of: &'c ModelColumn) -> Vec<&'c ModelColumn> {
    let mut seen: Vec<&ModelColumn> = Vec::new();
    let mut left = vec![of];
    while let Some(column) = left.pop() {
        let Some(reads) = column.derived_expr.as_ref().and_then(|e| e.operands()) else {
            continue;
        };
        for read in reads
            .into_iter()
            .filter_map(|name| columns.iter().find(|c| c.name == name))
        {
            if !seen.iter().any(|c| c.name == read.name) {
                seen.push(read);
                left.push(read);
            }
        }
    }
    seen
}

/// The column with `@null` that the `@derived` column `of` reads: `of` is null while it is.
fn null_operand<'c>(columns: &'c [ModelColumn], of: &'c ModelColumn) -> Option<&'c str> {
    (operands(columns, of).into_iter())
        .find(|read| read.is_nullable)
        .map(|read| read.name.as_str())
}

/// Whether the arithmetic of the `@derived` column `of` is of literals alone.
fn reads_no_column(columns: &[ModelColumn], of: &ModelColumn) -> bool {
    matches!(of.derived_expr, Some(DerivedExpr::Arith(_)))
        && !(operands(columns, of).iter()).any(|read| read.derived_expr.is_none())
}

#[cfg(test)]
mod tests {
    use crate::diagnostics::RdraError;
    use crate::model::{ColumnType, EffectValue, ModelColumn};
    use slotmap::SlotMap;

    use super::parse_effect_value;

    fn model_column(name: &str, col_type: ColumnType) -> ModelColumn {
        ModelColumn {
            name: name.to_string(),
            col_type,
            is_pk: false,
            is_unique: false,
            is_indexed: false,
            is_nullable: false,
            default_val: None,
            label: None,
            check_constraints: Vec::new(),
            range: None,
            format: None,
            is_soft_delete: false,
            is_history: false,
            is_tenant_scope: false,
            sensitivity: None,
            derived_expr: None,
            value_labels: Vec::new(),
            end_values: Vec::new(),
            detail: crate::model::TypeDetail::default(),
            generated: None,
            default_fn: None,
            on_update: None,
            is_version: false,
        }
    }

    #[test]
    fn parse_effect_value_maps_nullable_enum_and_bool_values() {
        let mut nullable = model_column("metadata", ColumnType::String);
        nullable.is_nullable = true;
        let enum_col = model_column(
            "status",
            ColumnType::Enum(vec!["open".to_string(), "closed".to_string()]),
        );
        let bool_col = model_column("active", ColumnType::Bool);

        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &nullable, "null").unwrap(),
            EffectValue::Null
        );
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &nullable, "present").unwrap(),
            EffectValue::Present
        );
        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &nullable, "jsonb"),
            Err(RdraError::PgTypeNameInSets { .. })
        ));
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &enum_col, "closed").unwrap(),
            EffectValue::EnumVariant("closed".to_string())
        );
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &bool_col, "true").unwrap(),
            EffectValue::Bool(true)
        );
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &bool_col, "false").unwrap(),
            EffectValue::Bool(false)
        );
    }

    #[test]
    fn parse_effect_value_rejects_invalid_state_effects() {
        let string_col = model_column("name", ColumnType::String);
        let enum_col = model_column("status", ColumnType::Enum(vec!["open".to_string()]));
        let bool_col = model_column("active", ColumnType::Bool);
        let int_col = model_column("count", ColumnType::Int);
        let date_col = model_column("due", ColumnType::Date);

        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &string_col, "null"),
            Err(RdraError::NullOnNonNullable { .. })
        ));
        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &enum_col, "closed"),
            Err(RdraError::InvalidEnumVariant { .. })
        ));
        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &bool_col, "yes"),
            Err(RdraError::InvalidBoolValue { .. })
        ));
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &int_col, "42").unwrap(),
            EffectValue::Int(42)
        );
        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &int_col, "nope"),
            Err(RdraError::EffectOnNonStateColumn { .. })
        ));
        assert_eq!(
            parse_effect_value(&SlotMap::with_key(), &date_col, "3").unwrap(),
            EffectValue::Int(3)
        );
        assert!(matches!(
            parse_effect_value(&SlotMap::with_key(), &date_col, "now"),
            Err(RdraError::EffectOnNonStateColumn { .. })
        ));
    }
}
