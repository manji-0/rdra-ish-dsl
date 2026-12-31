//! Instance declaration registration into the semantic model.

use std::collections::HashSet;

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::{DeclSite, DiagCtxt};
use crate::model::*;
use rdra_ish_syntax::ast::*;
use rdra_ish_syntax::format::{format_range, format_type_arg};

use super::arg_resolve::resolve_variation;
use super::column_expr::resolve_column_exprs;
use super::metadata::{
    adr_metadata_is_empty, api_metadata_is_empty, field_metadata_is_empty, nfr_metadata_is_empty,
    requirement_metadata_is_empty, usecase_metadata_is_empty,
};

pub(crate) fn register_instance(
    model: &mut SemanticModel,
    inst: &InstanceDecl,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    if inst.kind != Kind::Requirement && !requirement_metadata_is_empty(&inst.requirement) {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::RequirementMetadataOnNonRequirement {
                id: inst.id.clone(),
            },
        );
    }
    if inst.kind != Kind::Adr && !adr_metadata_is_empty(&inst.adr) {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::AdrMetadataOnNonAdr {
                id: inst.id.clone(),
            },
        );
    }
    if inst.kind != Kind::Api && !api_metadata_is_empty(&inst.api) {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::ApiMetadataOnNonApi {
                id: inst.id.clone(),
            },
        );
    }
    if !matches!(inst.kind, Kind::Goal | Kind::Nfr | Kind::Constraint)
        && !nfr_metadata_is_empty(&inst.nfr)
    {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::NfrMetadataOnInvalidKind {
                id: inst.id.clone(),
            },
        );
    }
    if inst.kind != Kind::Field && !field_metadata_is_empty(&inst.field) {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::FieldMetadataOnNonField {
                id: inst.id.clone(),
            },
        );
    }
    if inst.kind != Kind::UseCase && !usecase_metadata_is_empty(&inst.usecase) {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::UseCaseMetadataOnNonUseCase {
                id: inst.id.clone(),
            },
        );
    }

    let module = model
        .import_scopes
        .module_for_source(ctx.source_id)
        .map(str::to_string);
    if model
        .symbols
        .declares(&inst.id, inst.kind.name(), module.as_deref())
    {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::DuplicateDefinition {
                id: inst.id.clone(),
            },
        );
        return;
    }

    let node = match inst.kind {
        Kind::Actor => {
            let k = model.actors.insert(Actor {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Actor(k)
        }
        Kind::ExtSystem => {
            let k = model.ext_systems.insert(ExtSystem {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::ExtSystem(k)
        }
        Kind::System => {
            let k = model.systems.insert(System {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::System(k)
        }
        Kind::Requirement => {
            let k = model.requirements.insert(Requirement {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                priority: inst.requirement.priority.clone(),
                sources: inst.requirement.sources.clone(),
                stakeholders: inst.requirement.stakeholders.clone(),
                owner: inst.requirement.owner.clone(),
                acceptance_criteria: inst.requirement.acceptance_criteria.clone(),
                status: inst.requirement.status.clone(),
                risk: inst.requirement.risk.clone(),
                rationale: inst.requirement.rationale.clone(),
            });
            NodeRef::Requirement(k)
        }
        Kind::Adr => {
            let k = model.adrs.insert(Adr {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                status: inst.adr.status.clone(),
                context: inst.adr.context.clone(),
                decision: inst.adr.decision.clone(),
                consequences: inst.adr.consequences.clone(),
                accepted_options: inst.adr.accepted_options.clone(),
                rejected_options: inst.adr.rejected_options.clone(),
                reasons: inst.adr.reasons.clone(),
            });
            NodeRef::Adr(k)
        }
        Kind::Goal => {
            let k = model.goals.insert(Goal {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                metric: inst.nfr.metric.clone(),
                baseline: inst.nfr.baseline.clone(),
                target: inst.nfr.target.clone(),
                window: inst.nfr.window.clone(),
            });
            NodeRef::Goal(k)
        }
        Kind::Nfr => {
            let k = model.nfrs.insert(Nfr {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                metric: inst.nfr.metric.clone(),
                target: inst.nfr.target.clone(),
                window: inst.nfr.window.clone(),
                slo: inst.nfr.slo.clone(),
                availability: inst.nfr.availability.clone(),
                resilience: inst.nfr.resilience.clone(),
                audit: inst.nfr.audit.clone(),
                logging: inst.nfr.logging.clone(),
                retention: inst.nfr.retention.clone(),
                privacy: inst.nfr.privacy.clone(),
            });
            NodeRef::Nfr(k)
        }
        Kind::Quality => {
            let k = model.qualities.insert(Quality {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Quality(k)
        }
        Kind::Constraint => {
            let k = model.constraints.insert(Constraint {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                metric: inst.nfr.metric.clone(),
                target: inst.nfr.target.clone(),
                window: inst.nfr.window.clone(),
                slo: inst.nfr.slo.clone(),
                availability: inst.nfr.availability.clone(),
                resilience: inst.nfr.resilience.clone(),
                audit: inst.nfr.audit.clone(),
                logging: inst.nfr.logging.clone(),
                retention: inst.nfr.retention.clone(),
                privacy: inst.nfr.privacy.clone(),
            });
            NodeRef::Constraint(k)
        }
        Kind::Business => {
            let k = model.businesses.insert(Business {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Business(k)
        }
        Kind::Buc => {
            let k = model.bucs.insert(Buc {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Buc(k)
        }
        Kind::Flow => {
            let k = model.flows.insert(Flow {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Flow(k)
        }
        Kind::Step => {
            let k = model.steps.insert(Step {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Step(k)
        }
        Kind::UseCase => {
            let k = model.use_cases.insert(UseCase {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                preconditions: inst.usecase.preconditions.clone(),
                postconditions: inst.usecase.postconditions.clone(),
                guards: inst.usecase.guards.clone(),
                alternatives: inst.usecase.alternatives.clone(),
                errors: inst.usecase.errors.clone(),
            });
            NodeRef::UseCase(k)
        }
        Kind::Screen => {
            let k = model.screens.insert(Screen {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Screen(k)
        }
        Kind::Field => {
            let k = model.fields.insert(Field {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                access: inst.field.access.clone(),
                required: inst.field.required,
                source: inst.field.source.clone(),
            });
            NodeRef::Field(k)
        }
        Kind::Event => {
            let k = model.events.insert(Event {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Event(k)
        }
        Kind::Entity => {
            report_duplicate_columns(inst, "entity", ctx, diags);
            let columns = model_columns(model, inst, ctx, diags);
            let primary_key = collect_primary_key(&inst.columns);
            let unique_constraints = collect_unique_constraints(&inst.columns);
            let indexes = collect_indexes(&inst.columns);
            let k = model.entities.insert(Entity {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                columns,
                primary_key,
                unique_constraints,
                indexes,
                table: inst.table.clone(),
                rows: row_estimate(inst, ctx, diags),
            });
            apply_primary_key_flags(&mut model.entities[k]);
            report_version_columns(inst, &model.entities[k], ctx, diags);
            NodeRef::Entity(k)
        }
        Kind::Api => {
            let k = model.apis.insert(Api {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                method: inst.api.method.clone(),
                path: inst.api.path.clone(),
                idempotency: inst.api.idempotency.clone(),
                mode: inst.api.mode.clone(),
                auth_scheme: inst.api.auth_scheme.clone(),
            });
            NodeRef::Api(k)
        }
        Kind::Dto => {
            report_duplicate_columns(inst, "dto", ctx, diags);
            let scalars = InstanceDecl {
                columns: (inst.columns.iter())
                    .filter(|c| super::dto_list::written(c).is_none())
                    .cloned()
                    .collect(),
                ..inst.clone()
            };
            let fields = model_columns(model, &scalars, ctx, diags);
            let k = model.dtos.insert(Dto {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                fields,
                // `dto_list::resolve`, once every DTO is there.
                lists: Vec::new(),
            });
            NodeRef::Dto(k)
        }
        Kind::Timer => {
            let k = model.timers.insert(Timer {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Timer(k)
        }
        Kind::Medium => {
            let k = model.media.insert(Medium {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Medium(k)
        }
        Kind::Permission => {
            let k = model.permissions.insert(Permission {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
            });
            NodeRef::Permission(k)
        }
        Kind::Condition => {
            let k = model.conditions.insert(Condition {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                body: None,
            });
            NodeRef::Condition(k)
        }
        Kind::Variation => {
            let k = model.variations.insert(Variation {
                id: inst.id.clone(),
                label: inst.label.clone(),
                description: inst.description.clone(),
                values: inst
                    .variation_values
                    .iter()
                    .map(|v| EnumValue {
                        value: v.value.clone(),
                        label: v.label.clone(),
                    })
                    .collect(),
            });
            NodeRef::Variation(k)
        }
    };

    model
        .symbols
        .insert_in_module(inst.id.clone(), node, module);
    model.decl_sites.insert(
        inst.kind,
        &inst.id,
        DeclSite {
            source_id: ctx.source_id,
            span: inst.span.clone(),
        },
    );
}

/// The columns an overlay adds to the entity `ext` names (`layer::Elaborated::extensions`),
/// read in the overlay's source. Each is a column of its own: it reads no column of the
/// entity it extends.
pub(crate) fn register_extension(
    model: &mut SemanticModel,
    ext: &InstanceDecl,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(key) = (model.entities.iter())
        .find(|(_, e)| e.id == ext.id)
        .map(|(k, _)| k)
    else {
        push_error(
            ctx,
            diags,
            ext.span.clone(),
            RdraError::UndefinedSymbol {
                id: ext.id.clone(),
                import: None,
            },
        );
        return;
    };
    report_duplicate_columns(ext, "entity", ctx, diags);
    if !collect_primary_key(&ext.columns).is_empty() {
        push_error(
            ctx,
            diags,
            ext.span.clone(),
            RdraError::OverlayUnsupported {
                detail: format!("a column an overlay adds to `{}` cannot be a key", ext.id),
            },
        );
    }
    let columns = model_columns(model, ext, ctx, diags);
    let unique = collect_unique_constraints(&ext.columns);
    let indexes = collect_indexes(&ext.columns);
    let entity = &mut model.entities[key];
    entity.columns.extend(columns);
    entity.unique_constraints.extend(unique);
    entity.indexes.extend(indexes);
}

fn model_columns(
    model: &SemanticModel,
    inst: &InstanceDecl,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Vec<ModelColumn> {
    let mut columns: Vec<ModelColumn> = inst
        .columns
        .iter()
        .map(|col| ast_column_to_model(model, inst, col, ctx, diags))
        .collect();
    resolve_column_exprs(&model.variations, inst, &mut columns, ctx, diags);
    columns
}

fn ast_column_to_model(
    model: &SemanticModel,
    inst: &InstanceDecl,
    col: &Column,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> ModelColumn {
    let col_type = match &col.col_type {
        ColType::Int => ColumnType::Int,
        ColType::String => ColumnType::String,
        ColType::Money => ColumnType::Money,
        ColType::DateTime => ColumnType::DateTime,
        ColType::Date => ColumnType::Date,
        ColType::Bool => ColumnType::Bool,
        ColType::Decimal => ColumnType::Decimal,
        ColType::Enum(vs) => ColumnType::Enum(vs.iter().map(|v| v.value.clone()).collect()),
        ColType::Named(name) => match resolve_variation(model, name, ctx) {
            Some(key) => ColumnType::Variation(key),
            None => {
                push_error(
                    ctx,
                    diags,
                    col.span.clone(),
                    RdraError::UnknownColumnType {
                        entity: inst.id.clone(),
                        col: col.name.clone(),
                        name: name.clone(),
                    },
                );
                // Keep the column so later passes still see it; it carries no values.
                ColumnType::Enum(Vec::new())
            }
        },
    };
    let mut mc = ModelColumn {
        name: col.name.clone(),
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
        value_labels: match &col.col_type {
            ColType::Enum(vs) => vs.iter().map(|v| v.label.clone()).collect(),
            _ => Vec::new(),
        },
        end_values: Vec::new(),
        detail: TypeDetail::default(),
        generated: None,
        default_fn: None,
        on_update: None,
        is_version: false,
    };
    for ann in &col.annotations {
        match ann {
            Annotation::Pk => mc.is_pk = true,
            Annotation::PkComposite(_) => {}
            Annotation::Unique => mc.is_unique = true,
            Annotation::UniqueComposite(_) => {}
            Annotation::Index => mc.is_indexed = true,
            Annotation::IndexComposite(_) => {}
            // Resolved against the whole column list by `resolve_column_exprs`.
            Annotation::Check(_) | Annotation::Derived(_) => {}
            Annotation::Range { min, max } => {
                let earlier = mc.range.is_some();
                match value_range(&mc.col_type, min.as_deref(), max.as_deref()) {
                    Ok(range) if !earlier => mc.range = Some(range),
                    other => push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::InvalidColumnCondition {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                            written: format_range(min.as_deref(), max.as_deref()),
                            reason: match other {
                                Ok(_) => "is the second on the column; keep one".to_string(),
                                Err(reason) => reason.to_string(),
                            },
                        },
                    ),
                }
            }
            Annotation::Format(name) => {
                let reason = match TextFormat::parse(name) {
                    _ if mc.format.is_some() => "is the second on the column; keep one",
                    None => "is not one of `email`, `uuid`, `guid`, `ulid`, `base64`",
                    Some(_) if mc.col_type != ColumnType::String => "needs a `String` column",
                    Some(format) => {
                        mc.format = Some(format);
                        continue;
                    }
                };
                push_error(
                    ctx,
                    diags,
                    col.span.clone(),
                    RdraError::InvalidColumnCondition {
                        entity: inst.id.clone(),
                        col: col.name.clone(),
                        written: format!("@format({name})"),
                        reason: reason.to_string(),
                    },
                );
            }
            Annotation::Null => mc.is_nullable = true,
            Annotation::Default { value: v, quoted } => {
                // A value of an Enum or a variation is a token; a quoted string is free text (#48).
                if *quoted && matches!(mc.col_type, ColumnType::Enum(_) | ColumnType::Variation(_))
                {
                    push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::QuotedValue {
                            place: format!("@default on '{}'", col.name),
                            value: v.clone(),
                            rewrite: format!("@default({v})"),
                        },
                    );
                }
                // A default is a value of the column, as a `sets` value is (#187). An Enum with
                // no values already drew `UnknownColumnType`.
                let outside = match &mc.col_type {
                    ColumnType::Variation(key) => model
                        .variations
                        .get(*key)
                        .filter(|variation| !variation.has_value(v))
                        .map(|variation| RdraError::InvalidVariationValue {
                            variation: variation.id.clone(),
                            value: v.clone(),
                            allowed: variation.value_names().join(", "),
                        }),
                    ColumnType::Enum(values) if !values.is_empty() && !values.contains(v) => {
                        Some(RdraError::InvalidEnumVariant {
                            col: col.name.clone(),
                            value: v.clone(),
                            allowed: values.join(", "),
                        })
                    }
                    ColumnType::Bool if v != "true" && v != "false" => {
                        Some(RdraError::InvalidBoolValue {
                            col: col.name.clone(),
                            value: v.clone(),
                        })
                    }
                    _ => None,
                };
                if let Some(error) = outside {
                    push_error(ctx, diags, col.span.clone(), error);
                }
                mc.default_val = Some(v.clone());
            }
            Annotation::Label(l) => mc.label = Some(l.clone()),
            Annotation::SoftDelete => mc.is_soft_delete = true,
            Annotation::History => mc.is_history = true,
            Annotation::Tenant => mc.is_tenant_scope = true,
            Annotation::Personal | Annotation::Secret => {
                let mark = match ann {
                    Annotation::Secret => Sensitivity::Secret,
                    _ => Sensitivity::Personal,
                };
                if mc.sensitivity.is_some_and(|m| m != mark) {
                    push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::SensitivityConflict {
                            owner: inst.id.clone(),
                            column: col.name.clone(),
                        },
                    );
                }
                mc.sensitivity = Some(mark);
            }
            Annotation::DefaultCall(f) => {
                let written = format!("@default({f}())");
                match column_function(f, &mc.col_type) {
                    Ok(func) => mc.default_fn = Some(func),
                    Err(reason) => push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::InvalidColumnFunction {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                            written,
                            reason,
                        },
                    ),
                }
            }
            Annotation::OnUpdate(f) => {
                let written = format!("@on_update({f}())");
                match column_function(f, &mc.col_type) {
                    Ok(DefaultFn::Now) => mc.on_update = Some(DefaultFn::Now),
                    Ok(DefaultFn::Uuid) | Err(_) => push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::InvalidColumnFunction {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                            written,
                            reason: "takes `now()` on a `Date` or `DateTime` column".to_string(),
                        },
                    ),
                }
            }
            Annotation::Version => {
                if mc.col_type == ColumnType::Int {
                    mc.is_version = true;
                } else {
                    push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::InvalidColumnFunction {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                            written: "@version".to_string(),
                            reason: "needs an `Int` column".to_string(),
                        },
                    );
                }
            }
            Annotation::Generated(how) => {
                let generated = match (how.as_str(), &mc.col_type) {
                    ("identity", ColumnType::Int) => Ok(IdGeneration::Identity),
                    ("uuid", ColumnType::String) => Ok(IdGeneration::Uuid),
                    ("ulid", ColumnType::String) => Ok(IdGeneration::Ulid),
                    ("identity", _) => Err("needs an `Int` column"),
                    ("uuid" | "ulid", _) => Err("needs a `String` column"),
                    _ => Err("is not one of `identity`, `uuid`, `ulid`"),
                };
                match generated {
                    Ok(g) => mc.generated = Some(g),
                    Err(reason) => push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::InvalidColumnFunction {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                            written: format!("@generated({how})"),
                            reason: reason.to_string(),
                        },
                    ),
                }
            }
            Annotation::End(values) => {
                let allowed = match &mc.col_type {
                    ColumnType::Enum(declared) => Some(declared.clone()),
                    ColumnType::Variation(key) => {
                        model.variations.get(*key).map(|v| v.value_names())
                    }
                    _ => None,
                };
                let Some(allowed) = allowed else {
                    push_error(
                        ctx,
                        diags,
                        col.span.clone(),
                        RdraError::EndOnNonEnumColumn {
                            entity: inst.id.clone(),
                            col: col.name.clone(),
                        },
                    );
                    continue;
                };
                for value in values {
                    if !allowed.contains(value) {
                        push_error(
                            ctx,
                            diags,
                            col.span.clone(),
                            RdraError::UnknownEndValue {
                                entity: inst.id.clone(),
                                col: col.name.clone(),
                                value: value.clone(),
                                allowed: allowed.join(", "),
                            },
                        );
                    } else if !mc.end_values.contains(value) {
                        mc.end_values.push(value.clone());
                    }
                }
            }
        }
    }
    if mc.is_version && mc.default_val.is_none() {
        mc.default_val = Some("1".to_string());
    }
    match type_detail(&mc.col_type, &col.type_args) {
        Ok(detail) => mc.detail = detail,
        Err(hint) => push_error(
            ctx,
            diags,
            col.span.clone(),
            RdraError::InvalidTypeArgs {
                entity: inst.id.clone(),
                col: col.name.clone(),
                written: written_type(col),
                hint,
            },
        ),
    }
    let unmeetable = (mc.range.as_ref())
        .filter(|range| !range.admits(mc.detail))
        .map(ValueRange::to_string)
        .or_else(|| {
            let format = (mc.format).filter(|format| !format.admits(mc.detail))?;
            Some(format.display())
        });
    if let Some(written) = unmeetable {
        push_error(
            ctx,
            diags,
            col.span.clone(),
            RdraError::InvalidColumnCondition {
                entity: inst.id.clone(),
                col: col.name.clone(),
                written,
                reason: format!("holds no value of `{}`", written_type(col)),
            },
        );
    } else if let Some((value, condition)) = broken_by_default(&mc) {
        push_error(
            ctx,
            diags,
            col.span.clone(),
            RdraError::DefaultOutsideCondition {
                entity: inst.id.clone(),
                col: col.name.clone(),
                value,
                condition,
            },
        );
    }
    mc
}

/// The first value the database or the application gives `column` that breaks its own condition,
/// as the model writes it, and the condition in words.
fn broken_by_default(column: &ModelColumn) -> Option<(String, String)> {
    let number = |value: String, n: &Number| {
        let range = (column.range.as_ref()).filter(|range| !range.contains(n))?;
        Some((value, range.words()))
    };
    let text = |value: String, characters: usize| {
        let held = column.detail.takes_characters(characters);
        Some((value, column.detail.length_words().filter(|_| !held)?))
    };
    let made = |value: String, id: TextFormat, characters: usize| {
        let other = column.format.filter(|format| format.and(id) != Some(id));
        let format = other.map(|format| (value.clone(), format.words().to_string()));
        text(value, characters).or(format)
    };
    if let Some(how) = column.generated {
        let written = format!("@generated({})", how.as_str());
        return match how {
            // The numbers start at the first positive one of the range.
            IdGeneration::Identity => (column.range.as_ref())
                .filter(|range| range.first_positive().is_none())
                .map(|range| (written, range.words())),
            IdGeneration::Uuid => made(written, TextFormat::Uuid, UUID_LENGTH),
            IdGeneration::Ulid => made(written, TextFormat::Ulid, ULID_LENGTH),
        };
    }
    if column.default_fn == Some(DefaultFn::Uuid) {
        let written = DefaultFn::Uuid.as_str().to_string();
        return made(written, TextFormat::Uuid, UUID_LENGTH);
    }
    match column.default_val.as_deref() {
        Some("null") if column.is_nullable => None,
        Some(value) => (Number::parse(value).and_then(|n| number(value.to_string(), &n)))
            .or_else(|| text(value.to_string(), value.chars().count()))
            .or_else(|| {
                let format = column.format.filter(|format| !format.takes(value))?;
                Some((value.to_string(), format.words().to_string()))
            }),
        None => None,
    }
}

/// The range of `@range(min..max)` on a column of `col_type`.
fn value_range(
    col_type: &ColumnType,
    min: Option<&str>,
    max: Option<&str>,
) -> Result<ValueRange, &'static str> {
    /// The largest integer every generated reader holds: 2^53 - 1.
    const LARGEST: u64 = 9_007_199_254_740_991;
    if !matches!(
        col_type,
        ColumnType::Int | ColumnType::Money | ColumnType::Decimal
    ) {
        return Err("needs an `Int`, `Money` or `Decimal` column");
    }
    let range = ValueRange {
        min: min.and_then(Number::parse),
        max: max.and_then(Number::parse),
    };
    if range == ValueRange::default() {
        return Err("has no bound; write a number at one end at least");
    }
    if range.is_empty() {
        return Err("holds no number: write the smaller bound first");
    }
    let bounds = || [&range.min, &range.max].into_iter().flatten();
    if *col_type == ColumnType::Int {
        if !bounds().all(Number::is_integer) {
            return Err("has a bound that is no integer, on an `Int` column");
        }
        let held = |n: &Number| n.as_i64().is_some_and(|n| n.unsigned_abs() <= LARGEST);
        if !bounds().all(held) {
            return Err(
                "has a bound past 9007199254740991, the largest integer JSON readers agree on",
            );
        }
    }
    Ok(range)
}

/// `rows 1000000`, `rows "1_000_000"`, or `rows "1e6"` as a count; anything else is
/// `InvalidRowEstimate`.
fn row_estimate(inst: &InstanceDecl, ctx: DiagCtxt, diags: &mut Vec<Diagnostic>) -> Option<u64> {
    let written = inst.rows.as_ref()?;
    let plain: String = written
        .chars()
        .filter(|c| !matches!(c, '_' | ','))
        .collect();
    let parsed = match plain.split_once(['e', 'E']) {
        Some((m, e)) => m
            .parse::<u64>()
            .ok()
            .zip(e.parse::<u32>().ok())
            .and_then(|(m, e)| 10u64.checked_pow(e).and_then(|p| m.checked_mul(p))),
        None => plain.parse::<u64>().ok(),
    };
    if parsed.is_none() {
        push_error(
            ctx,
            diags,
            inst.span.clone(),
            RdraError::InvalidRowEstimate {
                entity: inst.id.clone(),
                written: written.clone(),
            },
        );
    }
    parsed
}

/// One `@version` column per entity: an update advances one version.
fn report_version_columns(
    inst: &InstanceDecl,
    entity: &Entity,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let versions: Vec<&ModelColumn> = entity.columns.iter().filter(|c| c.is_version).collect();
    if let [_, second, ..] = versions.as_slice() {
        let span = inst
            .columns
            .iter()
            .find(|c| c.name == second.name)
            .map_or(inst.span.clone(), |c| c.span.clone());
        push_error(
            ctx,
            diags,
            span,
            RdraError::InvalidColumnFunction {
                entity: inst.id.clone(),
                col: second.name.clone(),
                written: "@version".to_string(),
                reason: format!(
                    "is the second on the entity, after '{}'; keep one",
                    versions[0].name
                ),
            },
        );
    }
}

/// `now()` on a `Date` / `DateTime` column, `uuid()` on a `String` column.
fn column_function(f: &str, col_type: &ColumnType) -> Result<DefaultFn, String> {
    match (f, col_type) {
        ("now", ColumnType::Date | ColumnType::DateTime) => Ok(DefaultFn::Now),
        ("uuid", ColumnType::String) => Ok(DefaultFn::Uuid),
        ("now", _) => Err("takes a `Date` or `DateTime` column".to_string()),
        ("uuid", _) => Err("takes a `String` column".to_string()),
        _ => Err("calls no known function; write `now()` or `uuid()`".to_string()),
    }
}

/// The detail a column type's arguments give: `String(n)`, `Decimal(p[, s])`,
/// `Money(p[, s])`, `DateTime(tz | local)`. Any other type takes none.
fn type_detail(col_type: &ColumnType, args: &[TypeArg]) -> Result<TypeDetail, String> {
    let int = |a: &TypeArg| match a {
        TypeArg::Int(s) => s.parse::<u32>().ok().filter(|n| *n > 0),
        TypeArg::Range(..) | TypeArg::Ident(_) => None,
    };
    let mut detail = TypeDetail::default();
    match (col_type, args) {
        (_, []) => {}
        (ColumnType::String, [TypeArg::Range(min, max)]) => {
            let bound = |s: &String| s.parse::<u32>().map_err(|_| "a length is below 4294967296");
            let min = bound(min)?;
            let max = max.as_ref().map(bound).transpose()?;
            if max.is_some_and(|max| max < min.max(1)) {
                return Err(
                    "the longest text has at least 1 character and no fewer than the shortest: `String(1..50)`"
                        .to_string(),
                );
            }
            if min == 0 && max.is_none() {
                return Err("`String(0..*)` is `String`".to_string());
            }
            detail.min_length = Some(min).filter(|min| *min > 0);
            detail.length = max;
        }
        (ColumnType::String, [n]) => {
            detail.length =
                Some(int(n).ok_or("`String(n)` takes a positive length, such as `String(255)`")?);
        }
        (ColumnType::Decimal | ColumnType::Money, [p, rest @ ..]) if rest.len() <= 1 => {
            let precision = int(p)
                .ok_or("`Decimal(p, s)` takes a positive precision, such as `Decimal(10, 2)`")?;
            let scale = match rest {
                [s] => match s {
                    TypeArg::Int(v) => v.parse::<u32>().ok(),
                    TypeArg::Range(..) | TypeArg::Ident(_) => None,
                }
                .filter(|s| *s <= precision)
                .ok_or("the scale is a number of digits no larger than the precision")?,
                _ => 0,
            };
            detail.precision = Some(precision);
            detail.scale = Some(scale);
        }
        (ColumnType::DateTime, [TypeArg::Ident(z)]) if z == "tz" || z == "local" => {
            detail.time_zone = Some(z == "tz");
        }
        (ColumnType::DateTime, _) => {
            return Err("`DateTime` takes `tz` or `local`: `DateTime(tz)`".to_string())
        }
        (ColumnType::String, _) => {
            return Err("`String` takes one length: `String(255)` or `String(1..255)`".to_string())
        }
        (ColumnType::Decimal | ColumnType::Money, _) => {
            return Err(
                "`Decimal` and `Money` take a precision and a scale: `Decimal(10, 2)`".to_string(),
            )
        }
        _ => {
            return Err(
                "only `String`, `Decimal`, `Money`, and `DateTime` take arguments".to_string(),
            )
        }
    }
    Ok(detail)
}

fn written_type(col: &Column) -> String {
    let args: Vec<String> = col.type_args.iter().map(format_type_arg).collect();
    let ty = match &col.col_type {
        ColType::Int => "Int",
        ColType::String => "String",
        ColType::Money => "Money",
        ColType::DateTime => "DateTime",
        ColType::Date => "Date",
        ColType::Bool => "Bool",
        ColType::Decimal => "Decimal",
        ColType::Enum(_) => "Enum",
        ColType::Named(name) => name.as_str(),
    };
    format!("{ty}({})", args.join(", "))
}

/// Apply composite PK membership onto column flags after entity assembly.
pub(crate) fn apply_primary_key_flags(entity: &mut Entity) {
    if entity.primary_key.is_empty() {
        return;
    }
    for col in &mut entity.columns {
        col.is_pk = entity.primary_key.iter().any(|pk| pk == &col.name);
    }
}

fn collect_primary_key(columns: &[Column]) -> Vec<String> {
    // Prefer an explicit composite `@pk(a, b)` if present.
    for col in columns {
        for ann in &col.annotations {
            if let Annotation::PkComposite(cols) = ann {
                return cols.clone();
            }
        }
    }
    columns
        .iter()
        .filter(|c| c.annotations.iter().any(|a| matches!(a, Annotation::Pk)))
        .map(|c| c.name.clone())
        .collect()
}

fn collect_unique_constraints(columns: &[Column]) -> Vec<Vec<String>> {
    let mut constraints = Vec::new();
    for col in columns {
        for ann in &col.annotations {
            match ann {
                Annotation::Unique => constraints.push(vec![col.name.clone()]),
                Annotation::UniqueComposite(cols) => constraints.push(cols.clone()),
                _ => {}
            }
        }
    }
    constraints
}

fn collect_indexes(columns: &[Column]) -> Vec<Vec<String>> {
    let mut indexes = Vec::new();
    for col in columns {
        for ann in &col.annotations {
            match ann {
                Annotation::Index => indexes.push(vec![col.name.clone()]),
                Annotation::IndexComposite(cols) => indexes.push(cols.clone()),
                _ => {}
            }
        }
    }
    indexes
}

fn report_duplicate_columns(
    inst: &InstanceDecl,
    kind: &str,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let mut seen = HashSet::new();
    for col in &inst.columns {
        if !seen.insert(col.name.as_str()) {
            push_error(
                ctx,
                diags,
                col.span.clone(),
                RdraError::DuplicateColumn {
                    kind: kind.to_string(),
                    id: inst.id.clone(),
                    col: col.name.clone(),
                },
            );
        }
    }
}
