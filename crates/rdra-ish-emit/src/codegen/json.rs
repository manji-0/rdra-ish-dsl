//! `codegen --format json`: the contract the printers print, as data (P0 of
//! docs/design/code-check.md). Types, states, use cases, functions, and obligations, each
//! with its model location and the names every language derives its own from. It is a view
//! of the [`DomainModel`], not the IR itself, so the IR can change without moving it. Keys
//! are only ever added to it under one `format`.

use rdra_ish_core::location::LocatedSpan;
use rdra_ish_core::model::Sensitivity;
use rdra_ish_core::SemanticModel;
use rdra_ish_syntax::ast::Kind;
use serde_json::{json, Value};

use super::ir::{
    DomainModel, EnumDecl, Field, FieldType, FnDecl, FnInput, InputType, RecordKind, UseCaseKind,
    VariantDecl,
};
use super::slice::{result_fields, Projection};
use super::{CheckStatus, Options};

/// The value of the `format` key; a consumer refuses another.
pub const JSON_FORMAT: &str = "rdra-ish codegen json 1";

/// The contract of `domain` as pretty-printed JSON.
pub fn print(
    model: &SemanticModel,
    domain: &DomainModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> String {
    let slice = options
        .slice
        .as_ref()
        .map(|roots| Projection::new(model, domain, roots));
    let keeps_type = |name: &str| slice.as_ref().is_none_or(|s| s.names.contains(name));
    let keeps_usecase = |id: &str| slice.as_ref().is_none_or(|s| s.usecases.contains(id));
    let keeps_event = |name: &str| slice.as_ref().is_none_or(|s| s.events.contains(name));
    let at = |kind: Kind, id: &str| model.decl_sites.located(kind, id).as_ref().and_then(site);
    let scope = options.slice.as_ref().map(|roots| {
        json!({
            "bucs": roots.bucs,
            "usecases": roots.usecases,
            "entities": roots.entities,
            "events": roots.events,
        })
    });
    let mut value = json!({
        "format": JSON_FORMAT,
        "generator": format!("rdra-ish {}", options.version),
        "model": options.model_path,
        "scope": scope,
        "check": match &options.check {
            CheckStatus::Passed { bounds, .. } => json!({ "passed": true, "bounds": bounds }),
            CheckStatus::Failed { errors } => json!({ "passed": false, "errors": errors }),
        },
        "types": types(model, domain, slice.as_ref(), &at),
        "states": domain.sums.iter().filter(|s| keeps_type(&s.name)).map(|s| json!({
            "name": s.name,
            "entity": s.entity,
            "site": at(Kind::Entity, &s.entity),
            "row": s.row,
            "kind": s.kind,
            "tag": field(&s.tag),
            "variants": s.variants.iter().map(variant).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "events": domain.events.iter().filter(|e| keeps_event(&e.name)).map(|e| json!({
            "name": e.name,
            "id": e.id,
            "doc": e.doc,
            "fields": e.fields.iter().map(|f| json!({
                "name": f.name,
                "entity": f.entity,
                "type": f.id_ty,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "usecases": domain.usecases.iter().filter(|uc| keeps_usecase(&uc.id)).map(|uc| json!({
            "id": uc.id,
            "label": uc.label,
            "site": uc.site,
            "error": uc.error,
            "actors": actors(model, &uc.id),
            "kind": match domain.usecase_kind(uc) {
                UseCaseKind::Functions => "functions",
                UseCaseKind::Unprinted => "unprinted",
                UseCaseKind::ReadOnly => "read-only",
            },
            "actions": reported_actions(domain, uc).iter().map(|a| {
                let skipped = domain.skipped.iter().find(|s| s.usecase == uc.id && s.action == *a);
                json!({
                    "name": a,
                    "functions": domain.fns.iter().filter(|f| f.action == *a).map(|f| f.name.clone()).collect::<Vec<_>>(),
                    "dispatcher": domain.dispatchers.iter().find(|d| domain.fns.iter().any(|f| f.action == *a && d.cases.iter().any(|c| c.function == f.name))).map(|d| d.name.clone()),
                    "unprinted": skipped.map(|s| s.reason.clone()),
                })
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "functions": domain.fns.iter().filter(|f| keeps_usecase(&f.usecase)).map(function).collect::<Vec<_>>(),
        "obligations": domain.obligations.iter().filter(|o| slice.as_ref().is_none_or(|s| s.keeps_obligation(o))).map(|o| json!({
            "name": o.name,
            "checked": o.checked,
            "text": o.text,
            "site": o.site,
            "kind": o.subject.kind,
            "entity": o.subject.entity,
            "columns": o.subject.columns,
            "parent": o.subject.parent,
            "usecases": o.subject.usecases,
        })).collect::<Vec<_>>(),
    });
    if let Some(hash) = &options.model_hash {
        value["model_hash"] = json!(hash);
    }
    serde_json::to_string_pretty(&value).expect("a JSON value prints")
}

/// Report an event-only use case under its own name, without inventing a transition
/// in the model used for verification and timer obligations.
fn reported_actions<'a>(domain: &DomainModel, uc: &'a super::ir::UseCaseDecl) -> &'a [String] {
    if uc.actions.is_empty() && domain.usecase_kind(uc) == UseCaseKind::Unprinted {
        std::slice::from_ref(&uc.id)
    } else {
        &uc.actions
    }
}

/// The ids of the actors that perform use case `id`, as the `Caller` of its contract takes
/// their capabilities: none for one an event or a timer starts.
fn actors(model: &SemanticModel, id: &str) -> Vec<String> {
    let Some((key, _)) = model.use_cases.iter().find(|(_, u)| u.id == id) else {
        return Vec::new();
    };
    rdra_ish_core::actors_for_usecase(model, key)
        .into_iter()
        .map(|a| model.actors[a].id.clone())
        .collect()
}

fn types(
    model: &SemanticModel,
    domain: &DomainModel,
    slice: Option<&Projection<'_>>,
    at: &dyn Fn(Kind, &str) -> Option<String>,
) -> Value {
    let keep = |name: &str| slice.is_none_or(|s| s.names.contains(name));
    let keep_usecase = |id: &str| slice.is_none_or(|s| s.usecases.contains(id));
    let mut out: Vec<Value> = Vec::new();
    for e in domain.enums.iter().filter(|e| keep(&e.name)) {
        let variation = model
            .variations
            .values()
            .find(|v| super::type_ident(&v.id) == e.name);
        let mut decl = enum_decl(e);
        decl["variation"] = json!(variation.map(|v| v.id.clone()));
        decl["site"] = json!(variation.and_then(|v| at(Kind::Variation, &v.id)));
        out.push(decl);
    }
    for id in domain.ids.iter().filter(|id| keep(&id.name)) {
        let mut v = json!({
            "kind": "id",
            "name": id.name,
            "entity": id.entity,
        });
        if id.parts.is_empty() {
            v["repr"] = json!(id.repr.name());
            if let Some(parent) = &id.alias {
                v["alias"] = json!(parent);
            }
        } else {
            v["fields"] = json!(id.parts.iter().map(field).collect::<Vec<_>>());
        }
        out.push(v);
    }
    for r in domain.records.iter().filter(|r| keep(&r.name)) {
        // An entity's columns say whether they are its key and whether `@unique` holds them.
        let entity = (r.kind == RecordKind::Entity)
            .then(|| model.entities.values().find(|e| e.id == r.id))
            .flatten();
        let fields = r
            .fields
            .iter()
            .map(|f| {
                let mut v = field(f);
                if let Some(column) =
                    entity.and_then(|e| e.columns.iter().find(|c| c.name == f.wire))
                {
                    v["primary_key"] = json!(column.is_pk);
                    v["unique"] = json!(column.is_unique);
                }
                v
            })
            .chain(r.lists.iter().map(|list| {
                json!({
                    "name": list.wire,
                    "ident": list.pascal,
                    "type": { "kind": "list", "of": list.of, "min": list.min, "max": list.max },
                    "nullable": list.nullable,
                })
            }))
            .collect::<Vec<_>>();
        let mut v = json!({
            "kind": match r.kind { RecordKind::Entity => "entity", RecordKind::Dto => "dto" },
            "name": r.name,
            "id": r.id,
            "site": at(match r.kind { RecordKind::Entity => Kind::Entity, RecordKind::Dto => Kind::Dto }, &r.id),
            "fields": fields,
        });
        // The type a store holds, where it is not the record itself.
        if let Some(row) = &r.row {
            v["row"] = json!(row.name);
        }
        out.push(v);
    }
    for event in domain
        .events
        .iter()
        .filter(|e| slice.is_none_or(|s| s.events.contains(e.name.as_str())))
    {
        out.push(json!({ "kind": "event", "name": event.name }));
    }
    for mark in domain.marks.iter().filter(|m| keep_usecase(&m.usecase)) {
        out.push(json!({
            "kind": "mark",
            "name": mark.name,
            "usecase": mark.usecase,
            "entity": mark.entity,
            "step": mark.step,
            "fields": [{ "name": "id", "type": mark.id_ty }],
        }));
    }
    let functions = domain.fns.iter().filter(|f| keep_usecase(&f.usecase));
    if functions.clone().any(|f| !f.outputs.is_empty()) {
        out.push(json!({
            "kind": "expected-source",
            "name": "ExpectedSource",
            "variants": ["Absent", "In", "Present"],
        }));
    }
    for f in functions {
        out.push(json!({
            "kind": "result",
            "name": f.result,
            "fields": result_fields(f).map(|(name, ty)| json!({ "name": name, "type": ty })).collect::<Vec<_>>(),
        }));
    }
    for e in domain.errors.iter().filter(|e| keep_usecase(&e.usecase)) {
        out.push(json!({
            "kind": "error",
            "name": e.name,
            "usecase": e.usecase,
            "rejects": e.rejects,
            "invalid_argument": e.invalid_argument,
        }));
    }
    Value::Array(out)
}

fn enum_decl(e: &EnumDecl) -> Value {
    json!({
        "kind": "enum",
        "name": e.name,
        "values": e.values.iter().map(|v| json!({
            "wire": v.wire,
            "ident": v.ident,
            "label": v.label,
        })).collect::<Vec<_>>(),
    })
}

fn variant(v: &VariantDecl) -> Value {
    json!({
        "name": v.name,
        "value": v.value.wire,
        "fields": v.fields.iter().map(field).collect::<Vec<_>>(),
        "always_null": v.always_null.iter().map(|f| f.wire.clone()).collect::<Vec<_>>(),
    })
}

/// `v` with the mark of a `@personal` or `@secret` column; as it is without one.
fn marked(mut v: Value, mark: Option<Sensitivity>) -> Value {
    if let Some(mark) = mark {
        v["sensitivity"] = json!(mark.as_str());
    }
    v
}

fn field(f: &Field) -> Value {
    let v = json!({
        "name": f.wire,
        "domain_name": f.name,
        "ident": f.pascal,
        "type": ty(&f.ty),
        "nullable": f.nullable,
    });
    marked(v, f.mark)
}

fn ty(t: &FieldType) -> Value {
    match t {
        FieldType::Scalar(s) => json!({ "kind": "scalar", "name": s.name() }),
        FieldType::Enum(n) => json!({ "kind": "enum", "name": n }),
        FieldType::Id(n) => json!({ "kind": "id", "name": n }),
    }
}

fn input_ty(t: &InputType) -> Value {
    match t {
        InputType::Value(t) => ty(t),
        InputType::Rows(n) => json!({ "kind": "rows", "name": n }),
    }
}

fn input(i: &FnInput) -> Value {
    let mut v = json!({
        "name": i.name,
        "type": input_ty(&i.ty),
        "nullable": i.nullable,
    });
    // The code takes it as `Sensitive`: a use case writes it to a marked column.
    if i.wrapped {
        v["sensitive"] = json!(true);
    }
    v
}

fn function(f: &FnDecl) -> Value {
    json!({
        "name": f.name,
        "usecase": f.usecase,
        "action": f.action,
        "step": f.step.map(|(i, n)| json!({ "step": i, "of": n })),
        "rows": f.rows.iter().map(|r| json!({
            "name": r.name,
            "entity": r.entity,
            "type": r.ty,
            "state": r.state.as_ref().map(|(column, value)| json!({ "column": column, "value": value })),
        })).collect::<Vec<_>>(),
        "marks": f.marks_in.iter().map(|m| json!({ "name": m.name, "type": m.ty })).collect::<Vec<_>>(),
        "event": f.event_in.as_ref().map(|e| json!({ "name": e.name, "type": e.ty, "event": e.event })),
        "inputs": f.inputs.iter().map(input).collect::<Vec<_>>(),
        "conditions": f.all_conditions().map(|c| json!({ "id": c.id, "site": c.site })).collect::<Vec<_>>(),
        "result": f.result,
        "writes": f.outputs.iter().map(|o| o.name.clone())
            .chain(f.each.iter().flat_map(|e| e.lists()).map(|l| l.field.clone()))
            .collect::<Vec<_>>(),
        "raises": f.raises.iter().map(|r| r.ty.clone()).collect::<Vec<_>>(),
    })
}
