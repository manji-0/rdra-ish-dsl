//! Symbol resolution for predicate reference arguments.

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::import_scope::{FlatBinding, NamespacedResolveError};
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

/// The node `arg` names. `accepts` lists the kinds (`NodeRef::kind_tag`) the slot `arg` is
/// written in takes, or is empty for a slot that takes any kind. A bare name that several
/// declarations of different kinds share resolves to the one whose kind the slot takes: an
/// actor and an entity named `Member` are `performs(Member, ..)`'s actor and
/// `reads(.., Member)`'s entity. It is ambiguous only when the slot takes more than one of
/// them; `kind::Name` picks one anywhere.
pub(crate) fn resolve_arg(
    model: &SemanticModel,
    arg: &PredicateArg,
    accepts: &[&str],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<NodeRef> {
    match arg {
        PredicateArg::Lit(_) => None,
        PredicateArg::Transition { .. }
        | PredicateArg::Card(_)
        | PredicateArg::Int(_)
        | PredicateArg::Branches(_) => None,
        PredicateArg::Expr(_) => None,
        PredicateArg::Ref(qref) => resolve_qref(model, qref, accepts, ctx, diags),
    }
}

fn resolve_binding(
    model: &SemanticModel,
    binding: &FlatBinding,
    kind: Option<&Kind>,
) -> Option<NodeRef> {
    // When a module is bound (namespaced / selective / All import), do not fall
    // back to a different module's declaration.
    if let Some(kind) = kind {
        if let Some(bound_kind) = &binding.kind {
            if bound_kind != kind.name() {
                return None;
            }
        }
        if let Some(module) = &binding.module {
            return model
                .symbols
                .lookup_qualified_in_module(kind, &binding.canonical_id, module)
                .cloned();
        }
        return model
            .symbols
            .lookup_qualified(kind, &binding.canonical_id)
            .cloned();
    }

    if let Some(module) = &binding.module {
        return model
            .symbols
            .lookup_in_module(&binding.canonical_id, module)
            .cloned();
    }

    match model.symbols.lookup(&binding.canonical_id) {
        LookupResult::Found(n) => Some(n.clone()),
        _ => None,
    }
}

/// Resolve a bare name to a `variation` visible from `ctx`, without reporting.
pub(crate) fn resolve_variation(
    model: &SemanticModel,
    name: &str,
    ctx: DiagCtxt,
) -> Option<VariationKey> {
    let mut found = None;
    for binding in model
        .import_scopes
        .resolve_flat_bindings(ctx.source_id, name)
    {
        if let Some(NodeRef::Variation(key)) =
            resolve_binding(model, &binding, Some(&Kind::Variation))
        {
            if found.replace(key).is_some() {
                return None;
            }
        }
    }
    found
}

/// The DTO that `name` names where `ctx` is, unless it names several.
pub(crate) fn resolve_dto(model: &SemanticModel, name: &str, ctx: DiagCtxt) -> Option<DtoKey> {
    match only_of(model, name, &Kind::Dto, ctx)? {
        NodeRef::Dto(key) => Some(key),
        _ => None,
    }
}

/// The API that `name` names where `ctx` is, unless it names several.
pub(crate) fn resolve_api(model: &SemanticModel, name: &str, ctx: DiagCtxt) -> Option<ApiKey> {
    match only_of(model, name, &Kind::Api, ctx)? {
        NodeRef::Api(key) => Some(key),
        _ => None,
    }
}

fn only_of(model: &SemanticModel, name: &str, kind: &Kind, ctx: DiagCtxt) -> Option<NodeRef> {
    let bindings = (model.import_scopes).resolve_flat_bindings(ctx.source_id, name);
    let mut found =
        (bindings.iter()).filter_map(|binding| resolve_binding(model, binding, Some(kind)));
    let node = found.next()?;
    found.next().is_none().then_some(node)
}

/// Resolve `alias.Name` to a `variation` through the import scope, without reporting.
pub(crate) fn resolve_namespaced_variation(
    model: &SemanticModel,
    alias: &str,
    name: &str,
    ctx: DiagCtxt,
) -> Option<VariationKey> {
    let bindings = model
        .import_scopes
        .resolve_namespaced(ctx.source_id, alias, name)
        .ok()?;
    let mut found = None;
    for binding in bindings {
        if let Some(NodeRef::Variation(key)) =
            resolve_binding(model, &binding, Some(&Kind::Variation))
        {
            if found.replace(key).is_some() {
                return None;
            }
        }
    }
    found
}

/// Resolve a bare name to an `entity` visible from `ctx`, without reporting.
pub(crate) fn resolve_entity_name(
    model: &SemanticModel,
    name: &str,
    ctx: DiagCtxt,
) -> Option<EntityKey> {
    let mut found = None;
    for binding in model
        .import_scopes
        .resolve_flat_bindings(ctx.source_id, name)
    {
        if let Some(NodeRef::Entity(key)) = resolve_binding(model, &binding, Some(&Kind::Entity)) {
            if found.replace(key).is_some() {
                return None;
            }
        }
    }
    found
}

fn push_undefined(ctx: DiagCtxt, diags: &mut Vec<Diagnostic>, span: Span, id: String) {
    push_error(
        ctx,
        diags,
        span,
        RdraError::UndefinedSymbol { id, import: None },
    );
}

fn resolve_from_bindings(
    model: &SemanticModel,
    bindings: &[FlatBinding],
    qref: &QRef,
    display: &str,
    accepts: &[&str],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<NodeRef> {
    let kind = qref.kind_qualifier.as_ref();

    if kind.is_none() {
        match by_slot_kind(model, bindings, accepts).as_slice() {
            [] => {}
            [only] => return Some(only.clone()),
            several => {
                let kinds: Vec<&str> = several.iter().map(NodeRef::kind_tag).collect();
                push_error(
                    ctx,
                    diags,
                    qref.span.clone(),
                    RdraError::AmbiguousReference {
                        id: bindings[0].canonical_id.clone(),
                        kinds: kinds.join(", "),
                    },
                );
                return None;
            }
        }
    }

    if let Some(kind) = kind {
        let mut found = None;
        for binding in bindings {
            if let Some(n) = resolve_binding(model, binding, Some(kind)) {
                if found.is_some() {
                    // Same kind+id in multiple modules visible under this name.
                    push_error(
                        ctx,
                        diags,
                        qref.span.clone(),
                        RdraError::AmbiguousReference {
                            id: binding.canonical_id.clone(),
                            kinds: kind.name().to_string(),
                        },
                    );
                    return None;
                }
                found = Some(n);
            }
        }
        if found.is_some() {
            return found;
        }

        let id = format!("{}::{}", kind.name(), display);
        // Distinguish ambiguous vs missing when possible.
        match model.symbols.lookup(
            bindings
                .first()
                .map(|b| b.canonical_id.as_str())
                .unwrap_or(display),
        ) {
            LookupResult::Ambiguous(kinds) => {
                push_error(
                    ctx,
                    diags,
                    qref.span.clone(),
                    RdraError::AmbiguousReference {
                        id: bindings
                            .first()
                            .map(|b| b.canonical_id.clone())
                            .unwrap_or_else(|| display.to_string()),
                        kinds: kinds.join(", "),
                    },
                );
            }
            _ => {
                push_undefined(ctx, diags, qref.span.clone(), id);
            }
        }
        return None;
    }

    match bindings {
        [] => {
            push_undefined(ctx, diags, qref.span.clone(), display.to_string());
            None
        }
        [only] => match resolve_binding(model, only, None) {
            Some(n) => Some(n),
            None => {
                match model.symbols.lookup(&only.canonical_id) {
                    LookupResult::Ambiguous(kinds) => {
                        push_error(
                            ctx,
                            diags,
                            qref.span.clone(),
                            RdraError::AmbiguousReference {
                                id: only.canonical_id.clone(),
                                kinds: kinds.join(", "),
                            },
                        );
                    }
                    _ => {
                        push_undefined(ctx, diags, qref.span.clone(), display.to_string());
                    }
                }
                None
            }
        },
        many => {
            // Multiple visible kinds/modules: require kind:: or alias disambiguation.
            let mut kinds: Vec<String> = many
                .iter()
                .filter_map(|b| b.kind.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            if kinds.is_empty() {
                match model.symbols.lookup(&many[0].canonical_id) {
                    LookupResult::Ambiguous(k) => {
                        kinds = k.into_iter().map(str::to_string).collect();
                    }
                    LookupResult::Found(_) => {
                        // Unique symbol despite multiple bindings — try first that resolves.
                        for binding in many {
                            if let Some(n) = resolve_binding(model, binding, None) {
                                return Some(n);
                            }
                        }
                    }
                    LookupResult::NotFound => {}
                }
            }
            push_error(
                ctx,
                diags,
                qref.span.clone(),
                RdraError::AmbiguousReference {
                    id: many[0].canonical_id.clone(),
                    kinds: kinds.join(", "),
                },
            );
            None
        }
    }
}

/// The distinct nodes `bindings` name whose kind is one of `accepts`, each found as
/// `kind::Name` would find it. Empty when `accepts` is: the slot then resolves as before, and
/// so does a name no declaration of an accepted kind answers (reported as undefined, as an
/// ambiguity, or as a type mismatch, as without a slot kind).
fn by_slot_kind(model: &SemanticModel, bindings: &[FlatBinding], accepts: &[&str]) -> Vec<NodeRef> {
    let mut found: Vec<NodeRef> = Vec::new();
    for kind in accepts.iter().filter_map(|tag| Kind::from_name(tag)) {
        for binding in bindings {
            if let Some(node) = resolve_binding(model, binding, Some(&kind)) {
                if !found.contains(&node) {
                    found.push(node);
                }
            }
        }
    }
    found
}

fn resolve_qref(
    model: &SemanticModel,
    qref: &QRef,
    accepts: &[&str],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<NodeRef> {
    let bindings = match qref.parts.as_slice() {
        [] => {
            push_undefined(ctx, diags, qref.span.clone(), "<empty>".into());
            return None;
        }
        [name] => {
            let bindings = model
                .import_scopes
                .resolve_flat_bindings(ctx.source_id, name);
            if bindings.is_empty() {
                push_undefined(ctx, diags, qref.span.clone(), name.clone());
                return None;
            }
            bindings
        }
        [alias, name] => match model
            .import_scopes
            .resolve_namespaced(ctx.source_id, alias, name)
        {
            Ok(b) => {
                if b.is_empty() {
                    push_undefined(ctx, diags, qref.span.clone(), format!("{alias}.{name}"));
                    return None;
                }
                b
            }
            Err(NamespacedResolveError::UnknownAlias { alias }) => {
                push_undefined(ctx, diags, qref.span.clone(), format!("{alias}.{name}"));
                return None;
            }
            Err(NamespacedResolveError::UnknownModule { module })
            | Err(NamespacedResolveError::NotExported { module, .. }) => {
                push_undefined(ctx, diags, qref.span.clone(), format!("{module}.{name}"));
                return None;
            }
        },
        parts => {
            let name = parts.last().unwrap();
            if model.import_scopes.is_unrestricted(ctx.source_id) {
                vec![FlatBinding {
                    canonical_id: name.clone(),
                    module: None,
                    kind: None,
                }]
            } else {
                push_undefined(ctx, diags, qref.span.clone(), parts.join("."));
                return None;
            }
        }
    };

    let display = if qref.parts.len() > 1 {
        qref.parts.join(".")
    } else {
        bindings
            .first()
            .map(|b| b.canonical_id.clone())
            .unwrap_or_else(|| qref.parts.join("."))
    };

    let node = resolve_from_bindings(model, &bindings, qref, &display, accepts, ctx, diags)?;
    (model.resolved_refs).record(ctx.source_id, &qref.span, node.kind_tag());
    Some(node)
}
