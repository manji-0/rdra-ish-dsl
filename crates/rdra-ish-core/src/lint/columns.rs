//! Column and enum attribute lint rules.

use crate::analysis::applied_bodies;
use crate::model::{ColumnType, Reader, SemanticModel, SetValue};
use rdra_ish_syntax::ast::Kind;

use super::elements::push_element_info;
use super::naming::is_snake_caseish;
use super::{push_element_lint, LintIssue, LintSeverity};

pub(super) fn lint_column_names(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    for (_, entity) in &model.entities {
        for column in &entity.columns {
            if !is_snake_caseish(&column.name) {
                push_element_lint(
                    model,
                    issues,
                    Kind::Entity,
                    "entity-column",
                    &entity.id,
                    "naming-column",
                    format!(
                        "entity column '{}' does not follow snake_case project convention",
                        column.name
                    ),
                    "rename the column to snake_case or document the external naming constraint",
                );
            }
        }
    }

    for (_, dto) in &model.dtos {
        let names = dto.fields.iter().map(|f| &f.name);
        for name in names.chain(dto.lists.iter().map(|l| &l.name)) {
            if !is_snake_caseish(name) {
                push_element_lint(
                    model,
                    issues,
                    Kind::Dto,
                    "dto-field",
                    &dto.id,
                    "naming-dto-field",
                    format!(
                        "DTO field '{name}' does not follow snake_case project convention"
                    ),
                    "rename the DTO field to snake_case or document the external contract constraint",
                );
            }
        }
    }
}

/// An inline `Enum` that no `transitions` and no `sets` moves is an attribute, not a lifecycle.
pub(super) fn lint_enum_attributes(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    for (ek, entity) in &model.entities {
        for column in &entity.columns {
            if !matches!(column.col_type, ColumnType::Enum(_)) {
                continue;
            }
            let moved = model.is_lifecycle_column(ek, &column.name)
                || model
                    .column_effects
                    .iter()
                    .any(|e| e.entity == ek && e.column == column.name);
            if moved {
                continue;
            }
            push_element_lint(
                model,
                issues,
                Kind::Entity,
                "entity-column",
                &entity.id,
                "enum-attribute",
                format!(
                    "{}.{} is an inline Enum that no transitions or sets moves",
                    entity.id, column.name
                ),
                "type it by a variation if an actor chooses the value",
            );
        }
    }
}

/// A nullable column a screen field shows starts `null`, and `states` keeps it there unless a
/// `sets` or a `chooses` gives it a value, so the field shows nothing the model can produce.
pub(super) fn lint_unwritten_field_columns(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    for mapping in &model.field_mappings {
        let Some(entity) = model.entities.get(mapping.entity) else {
            continue;
        };
        let Some(field) = model.fields.get(mapping.field) else {
            continue;
        };
        let nullable = entity
            .columns
            .iter()
            .any(|c| c.name == mapping.column && c.is_nullable);
        let written = model
            .column_effects
            .iter()
            .any(|e| e.entity == mapping.entity && e.column == mapping.column)
            || model
                .column_choices
                .iter()
                .any(|c| c.entity == mapping.entity && c.column == mapping.column);
        if !nullable || written {
            continue;
        }
        push_element_lint(
            model,
            issues,
            Kind::Field,
            "field",
            &field.id,
            "field-column-unwritten",
            format!(
                "{} shows {}.{}, a nullable column that no use case sets, so it stays null",
                field.id, entity.id, mapping.column
            ),
            "add chooses(UseCase, Entity.column) where the caller gives the value, sets(UseCase, Entity.column == present) where it is always given, or drop the column's @null",
        );
    }
}

/// A use case that updates a row with a `@version` column and compares it with no version its
/// caller saw writes over what another caller changed in between. One that an event or a timer
/// starts has no caller who saw the row.
pub(super) fn lint_unchecked_versions(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    let bodies = applied_bodies(model);
    let started = crate::access::triggered_use_cases(model);
    for effect in &model.column_effects {
        let entity = &model.entities[effect.entity];
        let version = |c: &crate::model::ModelColumn| c.is_version && c.name == effect.column;
        if effect.value != SetValue::Add(1) || !entity.columns.iter().any(version) {
            continue;
        }
        let checked = bodies.iter().any(|b| {
            let mut seen = (b.body.conds.iter()).filter_map(|c| c.seen_version(model));
            b.usecase == effect.origin && seen.any(|c| c.entity == effect.entity)
        });
        if checked || started.contains(&effect.origin) {
            continue;
        }
        let (usecase, column) = (
            &model.use_cases[effect.origin].id,
            format!("{}.{}", entity.id, effect.column),
        );
        push_element_info(model, issues, Kind::UseCase,
            usecase,
            "version-unchecked",
            &format!("{usecase} updates {} whatever version its caller saw", entity.id),
            &format!("write `holds(<Condition>, {column} == given({column}))` and apply it to {usecase}, or leave it where the last write may win"),
        );
    }
}

/// An `@end` value no `transitions` arm leaves and no `chooses` can move off is an end state
/// already, so the declaration changes nothing.
pub(super) fn lint_redundant_end_values(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    for (ek, entity) in &model.entities {
        for column in &entity.columns {
            let chosen = model
                .column_choices
                .iter()
                .any(|c| c.entity == ek && c.column == column.name);
            if chosen {
                continue;
            }
            for value in &column.end_values {
                let leaves = model.state_transitions.iter().any(|t| {
                    t.entity == ek && t.column == column.name && t.from == *value && t.to != *value
                });
                if leaves {
                    continue;
                }
                push_element_lint(
                    model,
                    issues,
                    Kind::Entity,
                    "entity-column",
                    &entity.id,
                    "end-redundant",
                    format!(
                        "@end({value}) on {}.{}: no transition leaves {value}, so it is an end state without @end",
                        entity.id, column.name
                    ),
                    "delete it from @end: @end is for a state a transition can leave but a row may also stay at for good",
                );
            }
        }
    }
}

/// A lookup that no key or `@index` serves: a declared read, a timer's use case that finds
/// rows by their state, or a `.has` / `.none` over a large entity. Names the index it wants,
/// as the `@index(...)` that declares it; one finding per index, at the first reader. An
/// entity whose `rows` is below `SMALL_TABLE_ROWS` draws none: a scan is cheap.
pub(super) fn lint_query_indexes(model: &SemanticModel, issues: &mut Vec<LintIssue>) {
    for suggestion in model.index_suggestions() {
        if suggestion.is_small() {
            continue;
        }
        let entity = &model.entities[suggestion.entity];
        let columns: Vec<String> = suggestion
            .columns
            .iter()
            .map(|k| k.column.clone())
            .collect();
        let readers: Vec<String> = suggestion
            .readers
            .iter()
            .map(|r| match r {
                Reader::Query(_) => format!("the read by {}", model.reader_name(r)),
                Reader::Batch { column, from, .. } => format!(
                    "{} (a timer starts it) finding the rows at {column} {}",
                    model.reader_name(r),
                    match from.as_slice() {
                        [one] => format!("== {one}"),
                        many => format!("in ({})", many.join(", ")),
                    }
                ),
                Reader::Quantifier { on } => format!("the .has/.none of {on}"),
                Reader::Guard { usecases, .. } => format!(
                    "the guard {} on {}, which no row they write joins",
                    model.reader_name(r),
                    usecases
                        .iter()
                        .map(|uc| model.use_cases[*uc].id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            })
            .collect();
        let shown: Vec<String> = suggestion
            .columns
            .iter()
            .map(|k| {
                if k.desc {
                    format!("{} DESC", k.column)
                } else {
                    k.column.clone()
                }
            })
            .collect();
        let mixed = suggestion.mixes_directions();
        // An index of every row serves a read with `.where` when it holds the compared columns.
        let mut whole: Vec<String> = columns.clone();
        for condition in suggestion.filter.iter().rev() {
            if !whole.iter().any(|c| c == condition.column()) {
                whole.insert(suggestion.equal, condition.column().to_string());
            }
        }
        let holds_filter = (suggestion.filter.iter())
            .all(|c| matches!(c, crate::model::EntityCondition::Equals { .. }));
        let hint = if !holds_filter || mixed {
            let mut keys = vec![entity.id.clone()];
            keys.extend(suggestion.columns.iter().map(|k| match k.desc {
                true => format!("{}.desc", k.column),
                false => k.column.clone(),
            }));
            let filter = match suggestion.filter.as_slice() {
                [] => String::new(),
                filter => format!(
                    ".where({})",
                    crate::model::EntityCondition::display_all(filter)
                ),
            };
            format!("declare `index({}){filter}`", keys.join(", "))
        } else {
            format!("declare `@index({})` on {}", whole.join(", "), entity.id)
        };
        let hint = if suggestion
            .readers
            .iter()
            .any(|r| matches!(r, Reader::Guard { .. }))
        {
            format!("{hint}; or, when the guard means a row related to the ones the use case writes, join it with `.along(...)`")
        } else {
            hint
        };
        let mut issue = LintIssue::new(
            LintSeverity::Warning,
            "query-index-missing",
            "entity",
            &entity.id,
            format!(
                "no index of {} serves {}: it wants ({}){}, so its rows are found by a full scan",
                entity.id,
                readers.join(", "),
                shown.join(", "),
                match suggestion.filter.as_slice() {
                    [] => String::new(),
                    filter => format!(
                        " where {}",
                        crate::model::EntityCondition::display_all(filter)
                    ),
                }
            ),
            hint,
        );
        if let Some(site) = model.reader_site(&suggestion.readers[0]) {
            issue = issue.with_location(site);
        }
        issues.push(issue);
    }
}
