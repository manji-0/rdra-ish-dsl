//! Structured element list formatters (requirements, APIs, entities, etc.).

use anyhow::Result;
use rdra_ish_core::actors_for_usecase;
use rdra_ish_core::model::{
    NodeRef, RefAction, RelKind, RequirementKey, SemanticModel, UseCaseKey,
};
use std::collections::HashMap;

use crate::cli::ListFormat;

use super::node_ref::adr_targets;
use super::render::{bool_cell, format_rows, optional_cell, repeated_cell, site_cell};

pub(crate) fn format_requirements(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut requirements: Vec<_> = model.requirements.iter().collect();
    requirements.sort_by_key(|(_, requirement)| requirement.id.as_str());
    let achieved = achieved_goals(model);

    let headers = [
        "id",
        "label",
        "priority",
        "sources",
        "stakeholders",
        "owner",
        "acceptance_criteria",
        "status",
        "risk",
        "rationale",
        "goals",
        "bucs",
        "description",
    ];
    let rows: Vec<[String; 13]> = requirements
        .into_iter()
        .map(|(key, requirement)| {
            [
                requirement.id.clone(),
                requirement.label.clone(),
                optional_cell(&requirement.priority),
                repeated_cell(&requirement.sources),
                repeated_cell(&requirement.stakeholders),
                optional_cell(&requirement.owner),
                repeated_cell(&requirement.acceptance_criteria),
                optional_cell(&requirement.status),
                optional_cell(&requirement.risk),
                optional_cell(&requirement.rationale),
                repeated_cell(achieved.get(&key).map_or(&[][..], Vec::as_slice)),
                repeated_cell(&targets(
                    model,
                    RelKind::Motivates,
                    &NodeRef::Requirement(key),
                    "buc",
                )),
                optional_cell(&requirement.description),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "requirements")
}

/// The ids of the goals each requirement achieves, sorted.
fn achieved_goals(model: &SemanticModel) -> HashMap<RequirementKey, Vec<String>> {
    let mut by_requirement: HashMap<RequirementKey, Vec<String>> = HashMap::new();
    for rel in &model.relations {
        if let (RelKind::Achieves, NodeRef::Requirement(req), NodeRef::Goal(goal)) =
            (&rel.kind, &rel.from, &rel.to)
        {
            if let Some(goal) = model.goals.get(*goal) {
                by_requirement
                    .entry(*req)
                    .or_default()
                    .push(goal.id.clone());
            }
        }
    }
    for ids in by_requirement.values_mut() {
        ids.sort();
        ids.dedup();
    }
    by_requirement
}

pub(crate) fn format_goals(model: &SemanticModel, format: &ListFormat) -> Result<String> {
    let mut goals: Vec<_> = model.goals.iter().collect();
    goals.sort_by_key(|(_, goal)| goal.id.as_str());

    let headers = [
        "id",
        "label",
        "metric",
        "baseline",
        "target",
        "window",
        "description",
        "requirements",
    ];
    let rows: Vec<[String; 8]> = goals
        .into_iter()
        .map(|(key, goal)| {
            let mut requirements: Vec<String> = model
                .relations
                .iter()
                .filter_map(|rel| match (&rel.kind, &rel.from, &rel.to) {
                    (RelKind::Achieves, NodeRef::Requirement(req), NodeRef::Goal(g))
                        if *g == key =>
                    {
                        model.requirements.get(*req).map(|r| r.id.clone())
                    }
                    _ => None,
                })
                .collect();
            requirements.sort();
            requirements.dedup();
            [
                goal.id.clone(),
                goal.label.clone(),
                optional_cell(&goal.metric),
                optional_cell(&goal.baseline),
                optional_cell(&goal.target),
                optional_cell(&goal.window),
                optional_cell(&goal.description),
                repeated_cell(&requirements),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "goals")
}

pub(crate) fn format_adrs(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut adrs: Vec<_> = model.adrs.iter().collect();
    adrs.sort_by_key(|(_, adr)| adr.id.as_str());

    let headers = [
        "id",
        "label",
        "status",
        "context",
        "decision",
        "consequences",
        "accepted_options",
        "rejected_options",
        "reasons",
        "target_kinds",
        "target_ids",
        "description",
    ];
    let rows: Vec<[String; 12]> = adrs
        .into_iter()
        .map(|(key, adr)| {
            let targets = adr_targets(model, key);
            let target_kinds = targets
                .iter()
                .map(|target| target.kind_tag().to_string())
                .collect::<Vec<_>>()
                .join("|");
            let target_ids = targets
                .iter()
                .filter_map(|target| model.node_id(target).map(str::to_string))
                .collect::<Vec<_>>()
                .join("|");
            [
                adr.id.clone(),
                adr.label.clone(),
                optional_cell(&adr.status),
                repeated_cell(&adr.context),
                optional_cell(&adr.decision),
                repeated_cell(&adr.consequences),
                repeated_cell(&adr.accepted_options),
                repeated_cell(&adr.rejected_options),
                repeated_cell(&adr.reasons),
                target_kinds,
                target_ids,
                optional_cell(&adr.description),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "ADRs")
}

pub(crate) fn format_adr_impacts(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let headers = [
        "adr_id",
        "adr_label",
        "adr_status",
        "target_kind",
        "target_id",
        "target_label",
    ];
    let mut rows = Vec::new();
    let mut adrs: Vec<_> = model.adrs.iter().collect();
    adrs.sort_by_key(|(_, adr)| adr.id.as_str());
    for (key, adr) in adrs {
        for target in adr_targets(model, key) {
            rows.push([
                adr.id.clone(),
                adr.label.clone(),
                optional_cell(&adr.status),
                target.kind_tag().to_string(),
                model.node_id(&target).unwrap_or_default().to_string(),
                model.node_label(&target).unwrap_or_default().to_string(),
            ]);
        }
    }
    rows.sort_by(|left, right| {
        left[0]
            .cmp(&right[0])
            .then_with(|| left[3].cmp(&right[3]))
            .then_with(|| left[4].cmp(&right[4]))
    });

    format_rows(&headers, &rows, format, "ADR impacts")
}

pub(crate) fn format_usecases(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut usecases: Vec<_> = model.use_cases.iter().collect();
    usecases.sort_by_key(|(_, usecase)| usecase.id.as_str());

    let headers = [
        "id",
        "label",
        "preconditions",
        "guards",
        "postconditions",
        "alternatives",
        "errors",
        "description",
        "bucs",
        "screens",
        "apis",
        "actors",
        "permissions",
        "media",
    ];
    let rows: Vec<[String; 14]> = usecases
        .into_iter()
        .map(|(key, usecase)| {
            let node = NodeRef::UseCase(key);
            [
                usecase.id.clone(),
                usecase.label.clone(),
                repeated_cell(&usecase.preconditions),
                repeated_cell(&usecase.guards),
                repeated_cell(&usecase.postconditions),
                repeated_cell(&usecase.alternatives),
                repeated_cell(&usecase.errors),
                optional_cell(&usecase.description),
                repeated_cell(&sources(model, RelKind::Contains, &node, "buc")),
                repeated_cell(&targets(model, RelKind::Displays, &node, "screen")),
                repeated_cell(&targets(model, RelKind::Invokes, &node, "api")),
                repeated_cell(&actor_ids(model, key)),
                repeated_cell(&targets(
                    model,
                    RelKind::RequiresPermission,
                    &node,
                    "permission",
                )),
                repeated_cell(&targets(model, RelKind::RequiresMedium, &node, "medium")),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "use cases")
}

const NFR_HEADERS: [&str; 13] = [
    "id",
    "label",
    "metric",
    "target",
    "window",
    "slo",
    "availability",
    "resilience",
    "audit",
    "logging",
    "retention",
    "privacy",
    "description",
];

fn nfr_row(
    id: &str,
    label: &str,
    description: &Option<String>,
    metadata: [&Option<String>; 10],
) -> [String; 13] {
    [
        id.to_string(),
        label.to_string(),
        optional_cell(metadata[0]),
        optional_cell(metadata[1]),
        optional_cell(metadata[2]),
        optional_cell(metadata[3]),
        optional_cell(metadata[4]),
        optional_cell(metadata[5]),
        optional_cell(metadata[6]),
        optional_cell(metadata[7]),
        optional_cell(metadata[8]),
        optional_cell(metadata[9]),
        optional_cell(description),
    ]
}

pub(crate) fn format_nfrs(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut nfrs: Vec<_> = model.nfrs.iter().collect();
    nfrs.sort_by_key(|(_, nfr)| nfr.id.as_str());

    let rows: Vec<[String; 13]> = nfrs
        .into_iter()
        .map(|(_, nfr)| {
            nfr_row(
                &nfr.id,
                &nfr.label,
                &nfr.description,
                [
                    &nfr.metric,
                    &nfr.target,
                    &nfr.window,
                    &nfr.slo,
                    &nfr.availability,
                    &nfr.resilience,
                    &nfr.audit,
                    &nfr.logging,
                    &nfr.retention,
                    &nfr.privacy,
                ],
            )
        })
        .collect();

    format_rows(&NFR_HEADERS, &rows, format, "NFRs")
}

pub(crate) fn format_constraints(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut constraints: Vec<_> = model.constraints.iter().collect();
    constraints.sort_by_key(|(_, constraint)| constraint.id.as_str());

    let rows: Vec<[String; 13]> = constraints
        .into_iter()
        .map(|(_, constraint)| {
            nfr_row(
                &constraint.id,
                &constraint.label,
                &constraint.description,
                [
                    &constraint.metric,
                    &constraint.target,
                    &constraint.window,
                    &constraint.slo,
                    &constraint.availability,
                    &constraint.resilience,
                    &constraint.audit,
                    &constraint.logging,
                    &constraint.retention,
                    &constraint.privacy,
                ],
            )
        })
        .collect();

    format_rows(&NFR_HEADERS, &rows, format, "constraints")
}

fn col_type_s(
    model: &rdra_ish_core::SemanticModel,
    ct: &rdra_ish_core::model::ColumnType,
) -> String {
    use rdra_ish_core::model::ColumnType;
    match ct {
        ColumnType::Int => "Int".to_string(),
        ColumnType::String => "String".to_string(),
        ColumnType::Money => "Money".to_string(),
        ColumnType::DateTime => "DateTime".to_string(),
        ColumnType::Date => "Date".to_string(),
        ColumnType::Bool => "Bool".to_string(),
        ColumnType::Decimal => "Decimal".to_string(),
        ColumnType::Enum(_) => "Enum".to_string(),
        ColumnType::Variation(key) => model
            .variations
            .get(*key)
            .map(|variation| variation.id.clone())
            .unwrap_or_else(|| "Variation".to_string()),
    }
}

pub(crate) fn format_apis(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut apis: Vec<_> = model.apis.iter().collect();
    apis.sort_by_key(|(_, api)| api.id.as_str());

    let headers = [
        "api_id",
        "api_label",
        "method",
        "path",
        "idempotency",
        "mode",
        "auth_scheme",
        "request",
        "responses",
        "errors",
        "permissions",
    ];
    let rows: Vec<[String; 11]> = apis
        .into_iter()
        .map(|(key, api)| {
            let node = NodeRef::Api(key);
            let linked = |rel, kind| repeated_cell(&targets(model, rel, &node, kind));
            [
                api.id.clone(),
                api.label.clone(),
                optional_cell(&api.method),
                optional_cell(&api.path),
                optional_cell(&api.idempotency),
                optional_cell(&api.mode),
                optional_cell(&api.auth_scheme),
                linked(RelKind::Request, "dto"),
                linked(RelKind::Response, "dto"),
                linked(RelKind::ErrorResponse, "dto"),
                linked(RelKind::RequiresPermission, "permission"),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "APIs")
}

pub(crate) fn format_dtos(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut dtos: Vec<_> = model.dtos.iter().collect();
    dtos.sort_by_key(|(_, dto)| dto.id.as_str());

    let headers = [
        "dto_id",
        "dto_label",
        "field_name",
        "field_type",
        "required",
        "sensitivity",
    ];
    let mut rows: Vec<[String; 6]> = Vec::new();
    for (_, dto) in dtos {
        if dto.fields.is_empty() && dto.lists.is_empty() {
            rows.push([
                dto.id.clone(),
                dto.label.clone(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ]);
            continue;
        }
        for field in &dto.fields {
            rows.push([
                dto.id.clone(),
                dto.label.clone(),
                field.name.clone(),
                col_type_s(model, &field.col_type),
                bool_cell(!field.is_nullable),
                field.sensitivity.map_or("", |s| s.as_str()).to_string(),
            ]);
        }
        for list in &dto.lists {
            rows.push([
                dto.id.clone(),
                dto.label.clone(),
                list.name.clone(),
                list.display(model),
                bool_cell(!list.is_nullable),
                String::new(),
            ]);
        }
    }

    format_rows(&headers, &rows, format, "DTOs")
}

pub(crate) fn format_fields(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut fields: Vec<_> = model.fields.iter().collect();
    fields.sort_by_key(|(_, field)| field.id.as_str());

    let headers = [
        "field_id",
        "field_label",
        "access",
        "required",
        "source",
        "entity_id",
        "column_name",
        "screens",
    ];
    let mut rows: Vec<[String; 8]> = Vec::new();
    for (field_key, field) in fields {
        let mappings: Vec<_> = model
            .field_mappings
            .iter()
            .filter(|mapping| mapping.field == field_key)
            .collect();
        let node = NodeRef::Field(field_key);
        let screens = repeated_cell(&sources(model, RelKind::Contains, &node, "screen"));
        if mappings.is_empty() {
            rows.push([
                field.id.clone(),
                field.label.clone(),
                optional_cell(&field.access),
                field.required.map(bool_cell).unwrap_or_default(),
                optional_cell(&field.source),
                String::new(),
                String::new(),
                screens,
            ]);
            continue;
        }
        for mapping in mappings {
            rows.push([
                field.id.clone(),
                field.label.clone(),
                optional_cell(&field.access),
                field.required.map(bool_cell).unwrap_or_default(),
                optional_cell(&field.source),
                model.entities[mapping.entity].id.clone(),
                mapping.column.clone(),
                screens.clone(),
            ]);
        }
    }

    format_rows(&headers, &rows, format, "fields")
}

pub(crate) fn format_entities(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    let mut ents: Vec<_> = model.entities.iter().collect();
    ents.sort_by_key(|(_, e)| e.id.as_str());

    let headers = [
        "entity_id",
        "entity_label",
        "column_name",
        "column_type",
        "is_pk",
        "is_unique",
        "is_indexed",
        "is_fk",
        "fk_target",
        "fk_optional",
        "fk_on_delete",
        "fk_on_update",
        "is_nullable",
        "default_val",
        "check_constraints",
        "is_soft_delete",
        "is_history",
        "is_tenant_scope",
        "derived_expr",
        "sensitivity",
    ];

    let mut rows: Vec<[String; 20]> = Vec::new();
    for (key, ent) in &ents {
        for col in &ent.columns {
            let fk = model.column_fk(*key, &col.name).map(|(_, fk)| fk);
            let action = |a: Option<RefAction>| a.map(RefAction::as_str).unwrap_or_default();
            rows.push([
                ent.id.clone(),
                ent.label.clone(),
                col.name.clone(),
                col_type_s(model, &col.col_type),
                if col.is_pk { "true" } else { "false" }.to_string(),
                if col.is_unique { "true" } else { "false" }.to_string(),
                if col.is_indexed { "true" } else { "false" }.to_string(),
                bool_cell(fk.is_some()),
                fk.map(|fk| model.entities[fk.parent].id.clone())
                    .unwrap_or_default(),
                bool_cell(fk.is_some_and(|fk| fk.optional())),
                action(fk.and_then(|fk| fk.on_delete)).to_string(),
                action(fk.and_then(|fk| fk.on_update)).to_string(),
                bool_cell(col.is_nullable),
                col.default_val.clone().unwrap_or_default(),
                col.checks_display(),
                bool_cell(col.is_soft_delete),
                bool_cell(col.is_history),
                bool_cell(col.is_tenant_scope),
                col.derived_display(),
                col.sensitivity.map_or("", |s| s.as_str()).to_string(),
            ]);
        }
    }

    format_rows(&headers, &rows, format, "entities")
}

/// One row per condition: the `holds` body and the links `condition_edges` derives from it
/// (or from `combines` when there is no body), plus the targets of `applies_to`.
pub(crate) fn format_conditions(
    model: &rdra_ish_core::SemanticModel,
    format: &ListFormat,
) -> Result<String> {
    use rdra_ish_core::analysis::{condition_body_display, condition_edges};
    use rdra_ish_core::model::{CombinesTarget, NodeRef, RelKind};

    let mut conditions: Vec<_> = model.conditions.iter().collect();
    conditions.sort_by_key(|(_, condition)| condition.id.as_str());

    let headers = [
        "id",
        "label",
        "body",
        "variations",
        "state_models",
        "applies_to",
    ];
    let rows: Vec<[String; 6]> = conditions
        .into_iter()
        .map(|(key, condition)| {
            let mut variations = Vec::new();
            let mut state_models = Vec::new();
            for edge in condition_edges(model, key) {
                match edge {
                    CombinesTarget::Variation(variation) => {
                        if let Some(variation) = model.variations.get(variation) {
                            variations.push(variation.id.clone());
                        }
                    }
                    CombinesTarget::StateModel { entity, column } => {
                        if let Some(entity) = model.entities.get(entity) {
                            state_models.push(format!("{}.{}", entity.id, column));
                        }
                    }
                }
            }
            let mut targets: Vec<String> = model
                .relations
                .iter()
                .filter(|rel| {
                    matches!(rel.kind, RelKind::AppliesTo | RelKind::Guards)
                        && rel.from == NodeRef::Condition(key)
                })
                .filter_map(|rel| model.node_id(&rel.to).map(str::to_string))
                .collect();
            targets.sort();
            targets.dedup();
            [
                condition.id.clone(),
                condition.label.clone(),
                condition_body_display(model, key).unwrap_or_default(),
                repeated_cell(&variations),
                repeated_cell(&state_models),
                repeated_cell(&targets),
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "conditions")
}

/// The business-rule table. `program` turns each rule's site into `file:line`; without it the
/// site column is empty.
pub(crate) fn format_rules(
    model: &rdra_ish_core::SemanticModel,
    program: Option<&rdra_ish_core::ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let headers = ["kind", "label", "entities", "rule", "applies_to", "site"];
    let rows: Vec<[String; 6]> = rdra_ish_core::business_rules(model)
        .into_iter()
        .map(|rule| {
            let site = site_cell(program, rule.site.as_ref());
            [
                rule.kind.to_string(),
                optional_cell(&rule.label),
                repeated_cell(&rule.entities),
                rule.text,
                repeated_cell(&rule.applies_to),
                site,
            ]
        })
        .collect();

    format_rows(&headers, &rows, format, "rules")
}

/// The ids of the actors who perform `usecase`, as `actors_for_usecase` finds them.
fn actor_ids(model: &SemanticModel, usecase: UseCaseKey) -> Vec<String> {
    actors_for_usecase(model, usecase)
        .into_iter()
        .map(|actor| model.actors[actor].id.clone())
        .collect()
}

/// The ids of the `kind` nodes `from` reaches by `rel` relations, in relation order.
pub(super) fn targets(
    model: &SemanticModel,
    rel: RelKind,
    from: &NodeRef,
    kind: &str,
) -> Vec<String> {
    linked(model, rel, kind, |r| (&r.from == from).then_some(&r.to))
}

/// The ids of the `kind` nodes that reach `to` by `rel` relations, in relation order.
pub(super) fn sources(
    model: &SemanticModel,
    rel: RelKind,
    to: &NodeRef,
    kind: &str,
) -> Vec<String> {
    linked(model, rel, kind, |r| (&r.to == to).then_some(&r.from))
}

fn linked<'a>(
    model: &'a SemanticModel,
    rel: RelKind,
    kind: &str,
    other_end: impl Fn(&'a rdra_ish_core::model::Relation) -> Option<&'a NodeRef>,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for node in model
        .relations
        .iter()
        .filter(|r| r.kind == rel)
        .filter_map(other_end)
        .filter(|node| node.kind_tag() == kind)
    {
        if let Some(id) = model.node_id(node).map(str::to_string) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

pub(crate) fn format_actors(model: &SemanticModel, format: &ListFormat) -> Result<String> {
    let mut actors: Vec<_> = model.actors.values().collect();
    actors.sort_by_key(|actor| actor.id.as_str());
    let headers = ["id", "label", "description"];
    let rows: Vec<[String; 3]> = actors
        .into_iter()
        .map(|actor| {
            [
                actor.id.clone(),
                actor.label.clone(),
                optional_cell(&actor.description),
            ]
        })
        .collect();
    format_rows(&headers, &rows, format, "actors")
}

pub(crate) fn format_bucs(model: &SemanticModel, format: &ListFormat) -> Result<String> {
    let mut bucs: Vec<_> = model.bucs.iter().collect();
    bucs.sort_by_key(|(_, buc)| buc.id.as_str());
    let headers = ["id", "label", "business", "usecases", "description"];
    let rows: Vec<[String; 5]> = bucs
        .into_iter()
        .map(|(key, buc)| {
            let node = NodeRef::Buc(key);
            [
                buc.id.clone(),
                buc.label.clone(),
                repeated_cell(&targets(model, RelKind::Belongs, &node, "business")),
                repeated_cell(&targets(model, RelKind::Contains, &node, "usecase")),
                optional_cell(&buc.description),
            ]
        })
        .collect();
    format_rows(&headers, &rows, format, "BUCs")
}
