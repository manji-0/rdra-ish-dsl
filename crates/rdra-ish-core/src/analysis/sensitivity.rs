//! `@personal` and `@secret`: the columns that cannot take a mark, and the marked values that
//! flow into a column without one.

use crate::analysis_diag::push_entity_error;
use crate::diagnostics::*;
use crate::location::LocatedSpan;
use crate::model::*;

/// `SensitiveKeyColumn`, `SensitiveStateColumn`, and the `SensitiveValueUnmarked` warning. Runs
/// once the keys and the DTO mappings are resolved: a key column has its parent column's mark by
/// then.
pub(super) fn check(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for (key, entity) in &model.entities {
        for column in &entity.columns {
            let Some(mark) = column.sensitivity else {
                report_derived(model, key, column, diags);
                continue;
            };
            let refused = |role: &str| RdraError::SensitiveKeyColumn {
                entity: entity.id.clone(),
                column: column.name.clone(),
                annotation: mark.annotation().to_string(),
                role: role.to_string(),
            };
            let err = if entity.primary_key.contains(&column.name) {
                Some(refused("part of the primary key"))
            } else if keeps_unmarked_key(model, key, &column.name) {
                Some(refused("the key of a column that has no mark"))
            } else if model.is_lifecycle_column(key, &column.name) {
                Some(RdraError::SensitiveStateColumn {
                    entity: entity.id.clone(),
                    column: column.name.clone(),
                    annotation: mark.annotation().to_string(),
                })
            } else {
                None
            };
            if let Some(err) = err {
                push_entity_error(model, diags, &entity.id, err);
            }
        }
    }

    for effect in &model.column_effects {
        if mark_of(model, effect.entity, &effect.column).is_some() {
            continue;
        }
        for source in effect.value.sources() {
            let reader = format!("{}.{}", model.entities[effect.entity].id, effect.column);
            let from = (source.entity, source.column.as_str());
            report_unmarked(model, from, &reader, effect.site.as_ref(), diags);
        }
    }

    for mapping in &model.dto_mappings {
        let dto = &model.dtos[mapping.dto];
        let marked = dto
            .fields
            .iter()
            .any(|f| f.name == mapping.field && f.sensitivity.is_some());
        if !marked {
            let reader = format!("{}.{}", dto.id, mapping.field);
            let from = (mapping.entity, mapping.column.as_str());
            report_unmarked(model, from, &reader, mapping.site.as_ref(), diags);
        }
    }

    // A path is in the logs of every server it passes, so no mark keeps its value from them.
    for mapping in &model.path_mappings {
        let reader = format!("{}.{}", model.apis[mapping.api].id, mapping.param);
        let from = (mapping.entity, mapping.column.as_str());
        report_unmarked(model, from, &reader, mapping.site.as_ref(), diags);
    }
}

fn mark_of(model: &SemanticModel, entity: EntityKey, column: &str) -> Option<Sensitivity> {
    let columns = &model.entities[entity].columns;
    columns.iter().find(|c| c.name == column)?.sensitivity
}

/// Whether `column` is a relate's key that holds the value of an unmarked parent column.
fn keeps_unmarked_key(model: &SemanticModel, child: EntityKey, column: &str) -> bool {
    model
        .foreign_keys()
        .filter(|(_, fk)| fk.child == child)
        .any(|(_, fk)| {
            fk.columns
                .iter()
                .any(|(c, parent)| c == column && mark_of(model, fk.parent, parent).is_none())
        })
}

/// An unmarked `@derived` column that reads a marked one. A test for `null` or `present` reads
/// no value: a mark hides what a column holds, not whether it holds anything.
fn report_derived(
    model: &SemanticModel,
    entity: EntityKey,
    column: &ModelColumn,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(expr) = &column.derived_expr else {
        return;
    };
    let read = derived_reads(expr)
        .into_iter()
        .find(|c| mark_of(model, entity, c).is_some());
    if let Some(source) = read {
        let id = &model.entities[entity].id;
        let site = model
            .decl_sites
            .located(rdra_ish_syntax::ast::Kind::Entity, id);
        let reader = format!("{id}.{}", column.name);
        report_unmarked(model, (entity, source), &reader, site.as_ref(), diags);
    }
}

fn derived_reads(expr: &DerivedExpr) -> Vec<&str> {
    match expr {
        DerivedExpr::Logical(expr) => expr
            .comparisons()
            .into_iter()
            .filter(|prop| !reads_presence_only(&prop.rhs))
            .flat_map(|prop| {
                let rhs = match &prop.rhs {
                    CmpRhs::Column(c) => Some(c.as_str()),
                    _ => None,
                };
                std::iter::once(prop.lhs_column.as_str()).chain(rhs)
            })
            .collect(),
        DerivedExpr::Arith(arith) => [&arith.lhs, &arith.rhs]
            .into_iter()
            .filter_map(|operand| match operand {
                ArithOperand::Column(c) => Some(c.as_str()),
                ArithOperand::Int(_) => None,
            })
            .collect(),
    }
}

fn reads_presence_only(rhs: &CmpRhs) -> bool {
    let presence = |v: &EffectValue| matches!(v, EffectValue::Null | EffectValue::Present);
    match rhs {
        CmpRhs::Value(v) => presence(v),
        CmpRhs::Values(vs) => vs.iter().all(presence),
        CmpRhs::Column(_) | CmpRhs::IntLit(_) | CmpRhs::Now => false,
    }
}

/// `SensitiveValueUnmarked` when `source` has a mark, which `reader` lacks.
fn report_unmarked(
    model: &SemanticModel,
    source: (EntityKey, &str),
    reader: &str,
    site: Option<&LocatedSpan>,
    diags: &mut Vec<Diagnostic>,
) {
    let (entity, column) = source;
    let Some(mark) = mark_of(model, entity, column) else {
        return;
    };
    let err = RdraError::SensitiveValueUnmarked {
        source_column: format!("{}.{column}", model.entities[entity].id),
        annotation: mark.annotation().to_string(),
        reader: reader.to_string(),
    };
    diags.push(match site {
        Some(site) => Diagnostic::warning_at(err, site.clone()),
        None => Diagnostic::warning(err),
    });
}
