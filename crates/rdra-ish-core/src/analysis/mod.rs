use crate::diagnostics::*;
use crate::location::{DiagCtxt, SourceId};
use crate::model::*;
use rdra_ish_syntax::ast::*;

mod arg_resolve;
mod column_expr;
mod comparison;
mod condition;
mod constraint;
mod declared_index;
mod dto_check;
mod dto_condition;
mod dto_list;
mod effect;
mod fk;
mod index_advice;
mod instance;
mod metadata;
pub(crate) mod per;
mod predicate_process;
pub(crate) mod property;
mod qref_util;
mod query;
mod sensitivity;

pub use condition::{
    applied_bodies, chosen_variation, condition_body_display, condition_edges, guard_labels,
    transition_guard_labels, AppliedBody,
};
pub(crate) use condition::{body_condition_display, effect_value_display};
use fk::{
    check_join_selectors, check_key_column_sets, check_peer_columns, resolve_along_links,
    resolve_foreign_keys,
};
use instance::register_instance;
use predicate_process::process_predicate;
pub(crate) use predicate_process::MAX_COUNTED;
use property::register_property;

pub fn build_model(ast: &Ast) -> (SemanticModel, Vec<Diagnostic>) {
    let items: Vec<(SourceId, Item)> = ast.items.iter().cloned().map(|item| (0, item)).collect();
    build_model_items_with_scopes(&items, crate::import_scope::ImportScopes::unrestricted(0))
}

pub fn build_model_items(items: &[(SourceId, Item)]) -> (SemanticModel, Vec<Diagnostic>) {
    build_model_items_with_scopes(items, crate::import_scope::ImportScopes::unrestricted(0))
}

pub fn build_model_items_with_scopes(
    items: &[(SourceId, Item)],
    import_scopes: crate::import_scope::ImportScopes,
) -> (SemanticModel, Vec<Diagnostic>) {
    build_model_layered(items, &[], import_scopes)
}

/// Builds the model of `items` with the columns an overlay adds to entities of its upper model
/// (`layer::Elaborated::extensions`), each read in the source of the overlay.
pub fn build_model_layered(
    items: &[(SourceId, Item)],
    extensions: &[(SourceId, InstanceDecl)],
    import_scopes: crate::import_scope::ImportScopes,
) -> (SemanticModel, Vec<Diagnostic>) {
    let mut model = SemanticModel {
        import_scopes,
        ..SemanticModel::default()
    };
    let mut diags: Vec<Diagnostic> = vec![];
    let (expanded, per_sites) = per::expand(items, &mut diags);
    let items: &[(SourceId, Item)] = &expanded;

    // Variations first: entity columns resolve their type name against them.
    for variations_pass in [true, false] {
        for (source_id, item) in items {
            if let Item::Instance(inst) = item {
                if (inst.kind == Kind::Variation) == variations_pass {
                    register_instance(&mut model, inst, DiagCtxt::new(*source_id), &mut diags);
                }
            }
        }
    }

    dto_list::resolve(&mut model, items, &mut diags);

    for (source_id, ext) in extensions {
        instance::register_extension(&mut model, ext, DiagCtxt::new(*source_id), &mut diags);
    }

    for (source_id, item) in items {
        match item {
            Item::Predicate(pred) => {
                process_predicate(&mut model, pred, DiagCtxt::new(*source_id), &mut diags);
            }
            Item::Property(prop) => {
                register_property(&mut model, prop, DiagCtxt::new(*source_id), &mut diags);
            }
            _ => {}
        }
    }

    crate::entity_lifecycle::derive_lifecycle_states(&mut model);
    column_expr::reject_derived_writes(&model, &mut diags);
    condition::derive_condition_links(&mut model, &mut diags);
    condition::check_write_guards(&mut model, &mut diags);
    constraint::resolve_rule_guards(&mut model, &mut diags);
    condition::check_choices(&model, &mut diags);
    condition::check_givens(&model, &mut diags);
    resolve_foreign_keys(&mut model, &mut diags);
    condition::check_choice_keys(&model, &mut diags);
    check_key_column_sets(&model, &mut diags);
    fk::resolve_links(&mut model, &mut diags);
    effect::reject_unread_roles(&model, &mut diags);
    effect::advance_versions(&mut model);
    query::resolve_queries(&mut model, items, &mut diags);
    declared_index::resolve_declared_indexes(&mut model, items, &mut diags);
    sensitivity::check(&model, &mut diags);
    dto_check::check(&model, &mut diags);
    dto_condition::check(&model, &mut diags);
    effect::reject_key_copies(&model, &mut diags);
    effect::reject_sets_outside_range(&model, &mut diags);
    effect::reject_copies_outside_condition(&model, &mut diags);
    constraint::check_quantifier_rules(&mut model, &mut diags);
    constraint::check_tallies(&mut model, &mut diags);
    resolve_along_links(&mut model, &mut diags);
    check_join_selectors(&model, &mut diags);
    check_peer_columns(&model, &mut diags);
    per::check(&mut model, &per_sites, &mut diags);
    diags.extend(crate::event_flow::api_route_diagnostics(&model));
    diags.extend(crate::publication::publication_diagnostics(&model));

    (model, diags)
}

#[cfg(test)]
mod integration_tests;
