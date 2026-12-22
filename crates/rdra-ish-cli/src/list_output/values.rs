//! `list --kind value`: the values behind each enumerated column.

use anyhow::Result;
use rdra_ish_core::model::{ColumnType, EntityKey};
use rdra_ish_core::{LocatedSpan, ResolvedProgram, SemanticModel};
use rdra_ish_syntax::ast::{Item, Kind};

use crate::cli::ListFormat;

use super::render::{bool_cell, format_rows, site_cell};

/// One row per value of each `Enum` or variation column, by entity id, then column and value
/// in declaration order. `type` is the variation id, empty for an inline `Enum`; `label` is
/// empty when the value declares none; `is_default` marks the column's `@default`. `site` is
/// the column of an inline `Enum`, and the declaration of a variation.
pub(crate) fn format_values(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let headers = [
        "entity",
        "column",
        "type",
        "value",
        "label",
        "is_default",
        "site",
    ];
    let mut entities: Vec<_> = model.entities.iter().collect();
    entities.sort_by_key(|(_, entity)| entity.id.as_str());

    let mut rows: Vec<[String; 7]> = Vec::new();
    for (key, entity) in entities {
        for column in &entity.columns {
            let (type_id, values, site): (&str, Vec<(&str, &str)>, _) = match &column.col_type {
                ColumnType::Enum(values) => (
                    "",
                    values
                        .iter()
                        .map(|v| (v.as_str(), column.value_label(v).unwrap_or_default()))
                        .collect(),
                    column_site(model, program, key, &column.name),
                ),
                ColumnType::Variation(variation) => {
                    let variation = &model.variations[*variation];
                    (
                        &variation.id,
                        variation
                            .values
                            .iter()
                            .map(|v| (v.value.as_str(), v.label.as_deref().unwrap_or_default()))
                            .collect(),
                        model.decl_sites.located(Kind::Variation, &variation.id),
                    )
                }
                _ => continue,
            };
            let site = site_cell(program, site.as_ref());
            rows.extend(values.into_iter().map(|(value, label)| {
                [
                    entity.id.clone(),
                    column.name.clone(),
                    type_id.to_string(),
                    value.to_string(),
                    label.to_string(),
                    bool_cell(column.default_val.as_deref() == Some(value)),
                    site.clone(),
                ]
            }));
        }
    }
    format_rows(&headers, &rows, format, "values")
}

/// Where the column is written. The model keeps no column sites, so this reads the AST of the
/// entity's declaration.
fn column_site(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    entity: EntityKey,
    column: &str,
) -> Option<LocatedSpan> {
    let decl = model
        .decl_sites
        .get(Kind::Entity, &model.entities[entity].id)?;
    let (_, _, ast) = program?.sources.get(decl.source_id)?;
    ast.items.iter().find_map(|item| match item {
        Item::Instance(inst) if inst.span == decl.span => inst
            .columns
            .iter()
            .find(|c| c.name == column)
            .map(|c| LocatedSpan::new(decl.source_id, c.span.clone())),
        _ => None,
    })
}
