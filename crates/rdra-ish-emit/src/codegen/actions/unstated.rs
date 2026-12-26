//! Columns no line of the model gives a value: a creating function fills one without asking the
//! caller, so a `Bool` nobody mentions is false in every row, and a nullable column is null.

use std::collections::{BTreeMap, BTreeSet};

use rdra_ish_core::lifecycle::TransitionSystem;
use rdra_ish_core::model::{EntityKey, ModelColumn};
use rdra_ish_core::SemanticModel;

use crate::codegen::ir::{Assigned, DomainModel, OutKind, UnstatedColumn};

/// The columns the creating functions of `domain` fill and no use case writes, by entity and
/// column. One that some later use case writes is left out: `shipped_at` is null until the
/// order ships.
pub(super) fn unstated_columns(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &DomainModel,
) -> Vec<UnstatedColumn> {
    let mut found: BTreeMap<(String, String), UnstatedColumn> = BTreeMap::new();
    for f in &domain.fns {
        let Some(action) = ts.actions().iter().find(|a| a.name == f.action) else {
            continue;
        };
        for out in &f.outputs {
            let OutKind::Row { fields, .. } = &out.kind else {
                continue;
            };
            // A row the function takes is an update.
            if f.rows.iter().any(|r| r.param == Some(out.param)) {
                continue;
            }
            let key = ts.entity(action.params[out.param].entity).key;
            let entity = &model.entities[key];
            for (field, assigned) in fields {
                let value = match assigned {
                    Assigned::Null => None,
                    Assigned::Lit { lit, .. } => Some(lit.clone()),
                    _ => continue,
                };
                let column = entity.columns.iter().find(|c| c.name == field.wire);
                if column.is_none_or(|c| is_stated(model, key, c)) {
                    continue;
                }
                found
                    .entry((entity.id.clone(), field.wire.clone()))
                    .or_insert_with(|| UnstatedColumn {
                        entity: entity.id.clone(),
                        column: field.wire.clone(),
                        value,
                        usecases: BTreeSet::new(),
                    })
                    .usecases
                    .insert(f.usecase.clone());
            }
        }
    }
    found.into_values().collect()
}

/// Whether the declaration of `column` or some use case says what it holds.
fn is_stated(model: &SemanticModel, entity: EntityKey, column: &ModelColumn) -> bool {
    let is = |e: EntityKey, name: &str| e == entity && name == column.name;
    column.default_val.is_some()
        || column.default_fn.is_some()
        || column.on_update.is_some()
        || column.derived_expr.is_some()
        || column.generated.is_some()
        || column.is_soft_delete
        || column.is_history
        || column.is_version
        // A key to a parent: `relate` and `links` say which row it names.
        || model.column_fk(entity, &column.name).is_some()
        || model.column_effects.iter().any(|e| is(e.entity, &e.column))
        || model.column_choices.iter().any(|c| is(c.entity, &c.column))
        || model.state_transitions.iter().any(|t| is(t.entity, &t.column))
}
