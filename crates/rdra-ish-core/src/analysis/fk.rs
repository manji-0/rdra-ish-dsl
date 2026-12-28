//! The key facts: one `ForeignKey` per relate whose child holds the key, and the key
//! columns each one generates on its child.

use super::constraint::arg_as_str;
use crate::analysis_diag::{push_entity_error, push_error};
use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::{DiagCtxt, LocatedSpan};
use crate::model::*;
use rdra_ish_syntax::ast::PredicateCall;
use std::collections::{BTreeMap, BTreeSet};

/// `.role(..)`, `.key(..)`, `.references(..)`, `.optional()`, `.on_delete(..)` and
/// `.on_update(..)` of a relate chain. `.role`, `.on_delete` and `.on_update` take one name and
/// `.key` and `.references` one or more; any other argument list is `RelateOptionArguments`
/// and leaves the option unset, so no argument goes unread.
pub(crate) fn relation_options(
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> RelationOptions {
    let mut options = RelationOptions::default();
    for cc in &pred.chain {
        let one = matches!(cc.name.as_str(), "role" | "on_delete" | "on_update");
        if !one && !matches!(cc.name.as_str(), "key" | "references") {
            if cc.name == "optional" {
                options.optional = true;
            }
            continue;
        }
        let names: Option<Vec<String>> = cc.args.iter().map(arg_as_str).collect();
        let mut names = match names {
            Some(names) if !names.is_empty() && (!one || names.len() == 1) => names,
            _ => {
                let err = RdraError::RelateOptionArguments {
                    method: cc.name.clone(),
                };
                push_error(ctx, diags, cc.span.clone(), err);
                continue;
            }
        };
        match cc.name.as_str() {
            "role" => options.role = names.pop(),
            "key" => options.key = names,
            "references" => options.references = names,
            method => {
                let text = names.pop().unwrap_or_default();
                let Some(action) = RefAction::parse(&text) else {
                    let err = RdraError::UnknownRefAction {
                        method: method.to_string(),
                        got: text,
                    };
                    push_error(ctx, diags, cc.span.clone(), err);
                    continue;
                };
                match method {
                    "on_delete" => options.on_delete = Some(action),
                    _ => options.on_update = Some(action),
                }
            }
        }
    }
    options
}

/// Writes `model.foreign_keys` and `model.junction_keys`, and appends each key's generated
/// columns to its child. A key the child cannot hold (a second key with the same role, no
/// parent `@pk`, a composite parent key, a name clash) is reported and keeps no columns.
pub(crate) fn resolve_foreign_keys(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    model.foreign_keys = model
        .relations
        .iter()
        .enumerate()
        .filter_map(|(relation, rel)| key_fact(relation, rel))
        .collect();

    let mut roles: BTreeSet<(EntityKey, String)> = BTreeSet::new();
    for index in 0..model.foreign_keys.len() {
        let fk = &model.foreign_keys[index];
        let role = fk.role_or(&model.entities[fk.parent].id).to_string();
        if !roles.insert((fk.child, role.to_lowercase())) {
            let err = RdraError::DuplicateRelateRole {
                child: model.entities[fk.child].id.clone(),
                role,
            };
            push_relate_error(model, diags, index, err);
            continue;
        }
        if let Some(columns) = key_columns(model, diags, index, &role.to_lowercase()) {
            model.foreign_keys[index].columns = columns;
        }
    }

    resolve_junction_keys(model, diags);
}

/// At the relate that yields key `index`, or at its child when the relate was synthesized.
fn push_relate_error(
    model: &SemanticModel,
    diags: &mut Vec<Diagnostic>,
    index: usize,
    err: RdraError,
) {
    let fk = &model.foreign_keys[index];
    match &fk.site {
        Some(site) => diags.push(Diagnostic::error_at(err, site.clone())),
        None => push_entity_error(model, diags, &model.entities[fk.child].id, err),
    }
}

fn key_fact(relation: usize, rel: &Relation) -> Option<ForeignKey> {
    let (NodeRef::Entity(from), NodeRef::Entity(to)) = (&rel.from, &rel.to) else {
        return None;
    };
    let (child, parent, max) = match rel.kind {
        RelKind::RelateManyToOne => (*from, *to, Max::Many),
        RelKind::RelateOneToMany => (*to, *from, Max::Many),
        RelKind::RelateOneToOne => (*from, *to, Max::One),
        _ => return None,
    };
    Some(ForeignKey {
        child,
        parent,
        role: rel.options.role.clone(),
        columns: Vec::new(),
        children: Multiplicity {
            min: rel.options.children_min,
            max,
            most: rel.options.children_most,
        },
        parent_min: if rel.options.optional {
            Min::Zero
        } else {
            Min::One
        },
        on_delete: rel.options.on_delete,
        on_update: rel.options.on_update,
        relation,
        site: rel.site.clone(),
    })
}

/// The `(child column, parent key column)` pairs of key `index`, one per parent key column:
/// the `.key(..)` columns when the relate names them, otherwise `{role}_{pk}` columns
/// appended to the child. `role` is lowercase.
fn key_columns(
    model: &mut SemanticModel,
    diags: &mut Vec<Diagnostic>,
    index: usize,
    role: &str,
) -> Option<Vec<(String, String)>> {
    let fk = &model.foreign_keys[index];
    let parent = &model.entities[fk.parent];
    let referenced = &model.relations[fk.relation].options.references;
    if !referenced.is_empty() && !is_unique_set(parent, referenced) {
        let err = RdraError::ReferencesNotUnique {
            parent: parent.id.clone(),
            columns: referenced.join(", "),
        };
        let child = model.entities[fk.child].id.clone();
        push_entity_error(model, diags, &child, err);
        return None;
    }
    let target = if referenced.is_empty() {
        &parent.primary_key
    } else {
        referenced
    };
    let pk: Option<Vec<(String, ColumnType)>> = target
        .iter()
        .map(|name| {
            let column = parent.columns.iter().find(|c| c.name == *name)?;
            Some((column.name.clone(), column.col_type.clone()))
        })
        .collect();
    let pk = match pk {
        Some(pk) if !pk.is_empty() => pk,
        _ => {
            let entity = parent.id.clone();
            let err = RdraError::MissingPk {
                entity: entity.clone(),
            };
            push_entity_error(model, diags, &entity, err);
            return None;
        }
    };
    let declared = &model.relations[fk.relation].options.key;
    if declared.is_empty() {
        generate_key_columns(model, diags, index, role, &pk)
    } else {
        let declared = declared.clone();
        adopt_key_columns(model, diags, index, &declared, &pk)
    }
}

/// Appends `{role}_{pk}` per parent key column, nullable for an optional key and unique for
/// a single-column 1:1 (a composite 1:1 is a `unique_keys` set).
fn generate_key_columns(
    model: &mut SemanticModel,
    diags: &mut Vec<Diagnostic>,
    index: usize,
    role: &str,
    pk: &[(String, ColumnType)],
) -> Option<Vec<(String, String)>> {
    let fk = &model.foreign_keys[index];
    let (child_key, optional, unique) = (fk.child, fk.optional(), fk.unique());
    let child = &model.entities[child_key];
    let names: Vec<String> = pk.iter().map(|(pk, _)| format!("{role}_{pk}")).collect();
    if let Some(col) = names
        .iter()
        .find(|name| child.columns.iter().any(|c| c.name == **name))
    {
        let err = RdraError::FkConflict {
            entity: child.id.clone(),
            col: col.clone(),
        };
        push_entity_error(model, diags, &child.id, err);
        return None;
    }

    let parent = &model.entities[model.foreign_keys[index].parent];
    // A key column stores what the parent's key column stores, and an enum's values keep
    // their labels.
    let copied: Vec<Option<ModelColumn>> = pk
        .iter()
        .map(|(pk, _)| parent.columns.iter().find(|c| c.name == *pk).cloned())
        .collect();
    for ((name, (_, col_type)), copied) in names.iter().zip(pk).zip(copied) {
        let (detail, range, format, value_labels, sensitivity) = copied
            .map(|c| (c.detail, c.range, c.format, c.value_labels, c.sensitivity))
            .unwrap_or_default();
        model.entities[child_key].columns.push(ModelColumn {
            name: name.clone(),
            col_type: col_type.clone(),
            is_pk: false,
            is_unique: unique && pk.len() == 1,
            is_indexed: false,
            is_nullable: optional,
            default_val: None,
            label: None,
            check_constraints: Vec::new(),
            range,
            format,
            is_soft_delete: false,
            is_history: false,
            is_tenant_scope: false,
            sensitivity,
            derived_expr: None,
            value_labels,
            end_values: Vec::new(),
            detail,
            generated: None,
            default_fn: None,
            on_update: None,
            is_version: false,
        });
    }
    Some(
        names
            .into_iter()
            .zip(pk.iter().map(|(pk, _)| pk.clone()))
            .collect(),
    )
}

/// Checks that `.key(..)` names one child column per parent key column, of the same type and
/// held by no other key, then gives those columns the key's nullability and 1:1 uniqueness.
fn adopt_key_columns(
    model: &mut SemanticModel,
    diags: &mut Vec<Diagnostic>,
    index: usize,
    declared: &[String],
    pk: &[(String, ColumnType)],
) -> Option<Vec<(String, String)>> {
    let fk = &model.foreign_keys[index];
    let (child_key, optional, unique) = (fk.child, fk.optional(), fk.unique());
    let child = &model.entities[child_key];
    let child_id = child.id.clone();
    let err = if declared.len() != pk.len() {
        Some(RdraError::KeyArity {
            child: child_id.clone(),
            parent: model.entities[fk.parent].id.clone(),
            got: declared.len(),
            want: pk.len(),
        })
    } else {
        declared
            .iter()
            .zip(pk)
            .find_map(|(name, (pk_name, pk_type))| {
                let Some(column) = child.columns.iter().find(|c| c.name == *name) else {
                    return Some(RdraError::KeyColumnUndefined {
                        child: child_id.clone(),
                        column: name.clone(),
                    });
                };
                if column.col_type != *pk_type {
                    return Some(RdraError::KeyTypeMismatch {
                        child: child_id.clone(),
                        column: name.clone(),
                        got: type_name(model, &column.col_type),
                        parent_column: pk_name.clone(),
                        want: type_name(model, pk_type),
                    });
                }
                model
                    .column_fk(child_key, name)
                    .map(|_| RdraError::KeyColumnShared {
                        child: child_id.clone(),
                        column: name.clone(),
                    })
            })
    };
    if let Some(err) = err {
        push_relate_error(model, diags, index, err);
        return None;
    }

    let parent = &model.entities[model.foreign_keys[index].parent];
    let marks: Vec<Option<Sensitivity>> = pk
        .iter()
        .map(|(pk, _)| parent.columns.iter().find(|c| c.name == *pk)?.sensitivity)
        .collect();
    for column in model.entities[child_key].columns.iter_mut() {
        if let Some(i) = declared.iter().position(|name| *name == column.name) {
            column.sensitivity = column.sensitivity.or(marks[i]);
            column.is_nullable = optional;
            column.is_unique |= unique && pk.len() == 1;
        }
    }
    Some(
        declared
            .iter()
            .cloned()
            .zip(pk.iter().map(|(pk, _)| pk.clone()))
            .collect(),
    )
}

fn type_name(model: &SemanticModel, col_type: &ColumnType) -> String {
    match col_type {
        ColumnType::Int => "Int".to_string(),
        ColumnType::String => "String".to_string(),
        ColumnType::Money => "Money".to_string(),
        ColumnType::DateTime => "DateTime".to_string(),
        ColumnType::Date => "Date".to_string(),
        ColumnType::Bool => "Bool".to_string(),
        ColumnType::Decimal => "Decimal".to_string(),
        ColumnType::Enum(values) => format!("Enum({})", values.join(", ")),
        ColumnType::Variation(key) => model
            .variations
            .get(*key)
            .map_or_else(|| "variation".to_string(), |v| v.id.clone()),
    }
}

/// Each N:M junction's two keys, which `unique_keys` reads as a composite unique set. A
/// junction shared by two N:M pairs is an error and gets none.
fn resolve_junction_keys(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    let mut ends: BTreeMap<EntityKey, Vec<(EntityKey, EntityKey)>> = BTreeMap::new();
    for rel in &model.relations {
        if let (
            RelKind::RelateManyToMany,
            NodeRef::Entity(a),
            NodeRef::Entity(b),
            Some(NodeRef::Entity(junction)),
        ) = (&rel.kind, &rel.from, &rel.to, rel.via.as_ref())
        {
            ends.entry(*junction).or_default().push((*a, *b));
        }
    }

    let mut junction_keys = Vec::new();
    for (junction, pairs) in &ends {
        let distinct: BTreeSet<(EntityKey, EntityKey)> = pairs
            .iter()
            .map(|&(a, b)| {
                if model.entities[a].id <= model.entities[b].id {
                    (a, b)
                } else {
                    (b, a)
                }
            })
            .collect();
        if distinct.len() > 1 {
            let junction_id = model.entities[*junction].id.clone();
            let pairs = distinct
                .iter()
                .map(|(a, b)| format!("{}×{}", model.entities[*a].id, model.entities[*b].id))
                .collect::<Vec<_>>()
                .join(", ");
            push_entity_error(
                model,
                diags,
                &junction_id,
                RdraError::SharedJunctionVia {
                    junction: junction_id.clone(),
                    pairs,
                },
            );
            continue;
        }
        let (a, b) = pairs[0];
        let key_to = |end: EntityKey| {
            model
                .foreign_keys()
                .find(|(_, fk)| fk.child == *junction && fk.parent == end && !fk.columns.is_empty())
                .map(|(id, _)| id)
        };
        if let (Some(fa), Some(fb)) = (key_to(a), key_to(b)) {
            junction_keys.push((*junction, fa, fb));
        }
    }
    model.junction_keys = junction_keys;
}

/// Fills each `.along(..)` path's `links` (of a `forbidden`, an `invariant`, a `holds`
/// body, or a `property`): the one key between each pair of neighbours, or
/// the one whose role `.role(..)` names when several join them.
pub(crate) fn resolve_along_links(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    let scopes = model
        .cross_forbidden_constraints
        .iter()
        .map(|c| (&c.scope_semantics, &c.site))
        .chain(
            model
                .cross_entity_invariants
                .iter()
                .map(|c| (&c.scope_semantics, &c.site)),
        )
        .chain(
            model
                .conditions
                .values()
                .filter_map(|c| c.body.as_ref())
                .map(|b| (&b.along, &b.site)),
        )
        .chain(
            model
                .quantifier_constraints
                .iter()
                .map(|c| (&c.along, &c.quantifier.site)),
        )
        .chain(
            model
                .temporal_properties
                .iter()
                .map(|p| (&p.scope_semantics, &p.site)),
        );
    let resolved: Vec<Vec<Option<FkId>>> = scopes
        .map(|(scope, site)| match scope {
            CrossConstraintScope::RelationPath {
                path, branches, by, ..
            } => along_links(model, path, *branches, by, site.as_ref(), diags),
            CrossConstraintScope::GlobalProduct => Vec::new(),
        })
        .collect();
    let scopes = model
        .cross_forbidden_constraints
        .iter_mut()
        .map(|c| &mut c.scope_semantics)
        .chain(
            model
                .cross_entity_invariants
                .iter_mut()
                .map(|c| &mut c.scope_semantics),
        )
        .chain(
            model
                .conditions
                .values_mut()
                .filter_map(|c| c.body.as_mut())
                .map(|b| &mut b.along),
        )
        .chain(
            model
                .quantifier_constraints
                .iter_mut()
                .map(|c| &mut c.along),
        )
        .chain(
            model
                .temporal_properties
                .iter_mut()
                .map(|p| &mut p.scope_semantics),
        );
    for (scope, resolved) in scopes.zip(resolved) {
        if let CrossConstraintScope::RelationPath { links, .. } = scope {
            *links = resolved;
        }
    }
}

fn along_links(
    model: &SemanticModel,
    path: &[EntityKey],
    branches: usize,
    by: &[String],
    site: Option<&LocatedSpan>,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Option<FkId>> {
    let push = |diags: &mut Vec<Diagnostic>, err| {
        diags.push(match site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    };
    let hops: Vec<[EntityKey; 2]> = along_hops(path.len(), branches)
        .map(|(a, b)| [path[a], path[b]])
        .collect();
    let mut links = Vec::new();
    for pair in &hops {
        links.push(match model.join_key(pair[0], pair[1], by) {
            Join::Unrelated => None,
            Join::Key(id) => Some(id),
            Join::Ambiguous(candidates) => {
                push(
                    diags,
                    ambiguous_owner_link(model, ".along(...)", pair[0], pair[1], &candidates),
                );
                None
            }
        });
    }
    let path_keys: Vec<&ForeignKey> = hops
        .iter()
        .flat_map(|pair| model.keys_between(pair[0], pair[1]).map(|(_, fk)| fk))
        .collect();
    for role in by {
        if path_keys.iter().any(|fk| model.key_named(fk, role)) {
            continue;
        }
        let roles: Vec<&str> = path_keys.iter().map(|fk| model.key_role(fk)).collect();
        push(
            diags,
            RdraError::UnknownOwnerRole {
                role: role.clone(),
                on: format!(
                    "on .along({})",
                    crate::rules::along_path_display(model, path, branches)
                ),
                roles: roles.join(", "),
            },
        );
    }
    links
}

/// After the keys exist: each `links`, `relinks` or `unlinks(UC, Child, Parent)` follows the
/// one key from the child to the parent (`SemanticModel::join_key` with its `.role`). A
/// `links` or `unlinks` needs an `.optional()` key, since a child of a mandatory key always
/// has its parent; a `relinks` moves a child on either. No key is `LinkWithoutKey`, a
/// mandatory one `LinkOnMandatoryKey`, several with no `.role` naming one
/// `AmbiguousOwnerLink`, and a second form of one use case on a key it already follows
/// `ConflictingLinks`; such a link keeps no key and the lifecycle leaves it out.
pub(crate) fn resolve_links(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    for index in 0..model.links.len() {
        let link = &model.links[index];
        let pred = link.kind.name();
        let (usecase, child, parent) = (
            model.use_cases[link.origin].id.clone(),
            model.entities[link.child].id.clone(),
            model.entities[link.parent].id.clone(),
        );
        let key = match model.join_key(link.child, link.parent, &link.by) {
            Join::Key(id) if model.foreign_key(id).child == link.child => Some(id),
            Join::Key(_) | Join::Unrelated => None,
            Join::Ambiguous(candidates) => {
                let err = ambiguous_owner_link(
                    model,
                    &format!("{pred}({usecase}, {child}, {parent})"),
                    link.child,
                    link.parent,
                    &candidates,
                );
                diags.push(Diagnostic::error_at_opt(err, link.site.clone()));
                continue;
            }
        };
        let Some(id) = key else {
            let err = RdraError::LinkWithoutKey {
                pred: pred.to_string(),
                usecase,
                child,
                parent,
            };
            diags.push(Diagnostic::error_at_opt(err, link.site.clone()));
            continue;
        };
        let fk = model.foreign_key(id);
        let role = model.key_role(fk).to_string();
        if !fk.optional() && link.kind != LinkKind::Relinks {
            let err = RdraError::LinkOnMandatoryKey {
                statement: format!("{pred}({usecase}, {child}, {parent})"),
                child,
                parent,
                role,
            };
            diags.push(Diagnostic::error_at_opt(err, link.site.clone()));
            continue;
        }
        let earlier = model.links[..index]
            .iter()
            .find(|l| l.origin == link.origin && l.key == Some(id));
        if let Some(first) = earlier {
            let err = RdraError::ConflictingLinks {
                statement: format!("{pred}({usecase}, {child}, {parent})"),
                role,
                first: format!("{}({usecase}, {child}, {parent})", first.kind.name()),
            };
            diags.push(Diagnostic::error_at_opt(err, link.site.clone()));
            continue;
        }
        model.links[index].key = Some(id);
    }
}

/// Each `.role(role)` of a `.has`/`.none`, a `holds` body, or a copy must name a key that
/// touches an entity whose join it picks the key for: the related entity of a quantifier,
/// an entity a body compares, the target or the source of a copy. Otherwise it is
/// `UnknownOwnerRole`. Which join a selector serves depends on the use case a body guards,
/// so the lifecycle reports a join it leaves ambiguous.
pub(crate) fn check_join_selectors(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    let mut sites: Vec<SelectorSite> = Vec::new();
    let quantifier = |q| quantifier_selectors(model, q);
    for c in &model.quantifier_constraints {
        sites.push(quantifier(&c.quantifier));
    }
    for (_, condition) in &model.conditions {
        let Some(body) = &condition.body else {
            continue;
        };
        let mut entities = Vec::new();
        super::constraint::add_condition_entities_to_scope(&mut entities, &body.conds);
        let on = format!("that joins an entity of holds({}, ...)", condition.id);
        sites.push((body.by.as_slice(), entities, on, body.site.as_ref()));
        sites.extend(body.quantifiers.iter().map(quantifier));
    }
    for ce in &model.column_effects {
        let sources: Vec<EntityKey> = ce.value.sources().map(|s| s.entity).collect();
        if !sources.is_empty() {
            let ids: Vec<&str> = (sources.iter())
                .map(|e| model.entities[*e].id.as_str())
                .collect();
            let on = format!(
                "that joins {} to {}",
                model.entities[ce.entity].id,
                ids.join(" or ")
            );
            let ends = std::iter::once(ce.entity).chain(sources).collect();
            sites.push((ce.by.as_slice(), ends, on, ce.site.as_ref()));
        }
    }
    for link in &model.links {
        let on = format!(
            "that joins {} to {} ({})",
            model.entities[link.child].id,
            model.entities[link.parent].id,
            link.kind.name()
        );
        let ends = vec![link.child, link.parent];
        sites.push((link.by.as_slice(), ends, on, link.site.as_ref()));
    }
    for (by, entities, on, site) in sites {
        let touching: Vec<&ForeignKey> = model
            .foreign_keys()
            .map(|(_, fk)| fk)
            .filter(|fk| entities.contains(&fk.child) || entities.contains(&fk.parent))
            .collect();
        for role in by {
            if touching.iter().any(|fk| model.key_named(fk, role)) {
                continue;
            }
            let roles: Vec<&str> = touching.iter().map(|fk| model.key_role(fk)).collect();
            let err = RdraError::UnknownOwnerRole {
                role: role.clone(),
                on: on.clone(),
                roles: if roles.is_empty() {
                    "(none)".to_string()
                } else {
                    roles.join(", ")
                },
            };
            diags.push(match site {
                Some(site) => Diagnostic::error_at(err, site.clone()),
                None => Diagnostic::error(err),
            });
        }
    }
}

/// The selectors of one statement, the entities whose joins they pick keys for, where the
/// key would be (for the message), and the statement's site.
type SelectorSite<'a> = (
    &'a [String],
    Vec<EntityKey>,
    String,
    Option<&'a LocatedSpan>,
);

fn quantifier_selectors<'a>(model: &SemanticModel, q: &'a RelatedQuantifier) -> SelectorSite<'a> {
    let method = q.kind.method();
    let on = format!(
        "that joins {} (.{method}(...))",
        model.entities[q.related].id
    );
    (q.by.as_slice(), vec![q.related], on, q.site.as_ref())
}

/// `AmbiguousOwnerLink` for a join of `a` and `b` that `site` makes, which `candidates` could
/// follow. The hint rewrites `site` with a `.role(..)` naming the first candidate.
pub fn ambiguous_owner_link(
    model: &SemanticModel,
    site: &str,
    a: EntityKey,
    b: EntityKey,
    candidates: &[FkId],
) -> RdraError {
    let roles: Vec<&str> = candidates
        .iter()
        .map(|id| model.key_role(model.foreign_key(*id)))
        .collect();
    RdraError::AmbiguousOwnerLink {
        statement: site.to_string(),
        pair: format!("'{}' and '{}'", model.entities[a].id, model.entities[b].id),
        roles: roles.join(", "),
        first: roles[0].to_string(),
    }
}

/// Each column a `.same(..)`, `.below(..)` or `.above(..)` names is a column of the counted
/// entity or a key column a relate generates on it; another name is `UnknownColumn`. The last two
/// take one with an order.
pub(crate) fn check_peer_columns(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    let bodies = model.conditions.values().filter_map(|c| c.body.as_ref());
    for q in bodies.flat_map(|b| &b.quantifiers) {
        let entity = &model.entities[q.related];
        for PeerColumn { cmp, column } in &q.peers {
            let own = entity.columns.iter().find(|c| c.name == *column);
            let key = model.column_fk(q.related, column).is_some();
            let ordered = !key && own.is_some_and(|c| c.col_type.is_ordered());
            if own.is_none() && !key {
                let err = RdraError::UnknownColumn {
                    entity: entity.id.clone(),
                    col: column.clone(),
                };
                diags.push(Diagnostic::error_at_opt(err, q.site.clone()));
            } else if *cmp != PeerCmp::Same && !ordered {
                let err = RdraError::SameColumns {
                    method: cmp.method().to_string(),
                    reason: format!(
                        "{}.{column} has no order: it takes an Int, Money, Decimal, Date or DateTime column that is no key",
                        entity.id
                    ),
                };
                diags.push(Diagnostic::error_at_opt(err, q.site.clone()));
            }
        }
    }
}

/// Whether `columns` is the primary key of `entity`, one of its `@unique(..)` sets, or one
/// `@unique` column: a key a foreign key may refer to.
fn is_unique_set(entity: &Entity, columns: &[String]) -> bool {
    let same =
        |set: &[String]| set.len() == columns.len() && set.iter().all(|c| columns.contains(c));
    same(&entity.primary_key)
        || entity.unique_constraints.iter().any(|set| same(set))
        || matches!(columns, [one] if entity.columns.iter().any(|c| c.name == *one && c.is_unique))
}

/// Every column a composite `@pk(..)`, `@unique(..)` or `@index(..)` names is a column of its
/// entity or a key column a relate generates on it; another name is `UnknownColumn`. Run after
/// `resolve_foreign_keys`, which makes the key columns. Unchecked, a set naming no column was
/// left out of the system without a word (`build/preds/entity_rules.rs::unique_columns` skips a
/// set whose columns it does not hold), so renaming a parent, which renames its key column
/// `<parent>_id`, dropped a uniqueness rule silently.
pub(crate) fn check_key_column_sets(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for (key, entity) in &model.entities {
        let key_columns: BTreeSet<&str> = model
            .foreign_keys()
            .filter(|(_, fk)| fk.child == key)
            .flat_map(|(_, fk)| fk.columns.iter().map(|(c, _)| c.as_str()))
            .collect();
        let known =
            |c: &str| entity.columns.iter().any(|col| col.name == c) || key_columns.contains(c);
        let sets = std::iter::once(&entity.primary_key)
            .chain(&entity.unique_constraints)
            .chain(&entity.indexes);
        let mut reported = BTreeSet::new();
        for col in sets.flatten() {
            if !known(col) && reported.insert(col.as_str()) {
                push_entity_error(
                    model,
                    diags,
                    &entity.id,
                    RdraError::UnknownColumn {
                        entity: entity.id.clone(),
                        col: col.clone(),
                    },
                );
            }
        }
    }
}
