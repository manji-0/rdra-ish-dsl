//! The `forbidden` and `invariant` rule predicates.

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use super::cross::{
    add_condition_entities_to_scope, along_scope, collect_cross_chain_conditions,
    collect_cross_scope_prefix, cross_scope_semantics_from_chain, resolve_cross_condition,
};
use super::entity_conditions::push_unique_entity;
use super::entity_scope::resolve_entity_scope_arg;
use super::guards::{
    forbidden_when_conditions, mark_lemma, push_rule_guards, rule_label, when_condition_ref,
};
use super::quantifier::resolve_related_quantifier;
use super::tally::{resolve_tally, split_tallies};
use super::{report_leading_by, selectors};

pub(crate) fn process_forbidden(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let before = diags.len();
    let (mut scope, first_condition) = collect_cross_scope_prefix(model, pred, ctx, diags);
    let mut conditions = Vec::new();
    for arg in pred.args.iter().skip(first_condition) {
        if let Some(cond) = resolve_cross_condition(model, &scope, &pred.name, arg, ctx, diags) {
            conditions.push(cond);
        }
    }
    let Ok(when) = forbidden_when_conditions(model, pred, ctx, diags) else {
        return;
    };

    if conditions.is_empty() && when.is_empty() {
        let err = RdraError::RuleWithoutCondition {
            pred: pred.name.clone(),
        };
        push_error_unless_reported(ctx, diags, before, pred.span.clone(), err);
        return;
    }

    add_condition_entities_to_scope(&mut scope, &conditions);
    let scope_semantics =
        cross_scope_semantics_from_chain(model, &pred.name, &pred.chain, ctx, diags);
    let label = rule_label(pred, ctx, diags);
    model
        .cross_forbidden_constraints
        .push(CrossForbiddenConstraint {
            label,
            site: Some(ctx.locate(pred.span.clone())),
            scope: scope.clone(),
            global: global_chain(&pred.name, &pred.chain, &scope_semantics, ctx, diags),
            scope_semantics,
            conditions,
        });
    let rule = RuleRef::CrossForbidden(model.cross_forbidden_constraints.len() - 1);
    push_rule_guards(model, rule, &when, ctx);
    mark_lemma(model, pred, rule);
}

pub(crate) fn process_invariant(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let before = diags.len();
    let mut scope = Vec::new();
    for arg in &pred.args {
        if let Some(entity) = resolve_entity_scope_arg(model, &pred.name, arg, ctx, diags) {
            push_unique_entity(&mut scope, entity);
        }
    }

    let mut guards = Vec::new();
    // `.when(Cond)` calls so far: their bodies join the guards after every predicate is read.
    let mut when: Vec<(ConditionKey, Span)> = Vec::new();
    let mut requireds = Vec::new();
    let mut quantified = false;
    let mut totals = false;
    let label = rule_label(pred, ctx, diags);
    let along = along_scope(model, &pred.name, &pred.chain, false, ctx, diags);
    for (at, cc) in pred.chain.iter().enumerate() {
        match cc.name.as_str() {
            "when" => match when_condition_ref(model, &pred.name, cc, ctx, diags) {
                Ok(Some(ck)) => when.push((ck, cc.span.clone())),
                Ok(None) => guards.extend(collect_cross_chain_conditions(
                    model, &scope, &pred.name, &cc.args, ctx, diags,
                )),
                Err(()) => return,
            },
            "then" => {
                let (tallies, plain) = split_tallies(&cc.args);
                requireds.extend(collect_cross_chain_conditions(
                    model, &scope, &pred.name, &plain, ctx, diags,
                ));
                totals |= !tallies.is_empty();
                let Some(&anchor) = scope.first() else {
                    continue;
                };
                for cmp in tallies {
                    let by = selectors(&pred.chain, None);
                    let Some(quantifier) = resolve_tally(model, Some(anchor), cmp, by, ctx, diags)
                    else {
                        continue;
                    };
                    model
                        .quantifier_constraints
                        .push(crate::model::QuantifierConstraint {
                            label: label.clone(),
                            anchor,
                            guards: guards.clone(),
                            quantifier,
                            along: along.clone(),
                        });
                    let rule = RuleRef::Quantifier(model.quantifier_constraints.len() - 1);
                    push_rule_guards(model, rule, &when, ctx);
                    mark_lemma(model, pred, rule);
                }
            }
            m if crate::model::QuantifierKind::METHODS.contains(&m) => {
                quantified = true;
                // The anchor is the first entity the scope names. An empty scope is a
                // leading entity that did not resolve, which is reported.
                let Some(&anchor) = scope.first() else {
                    continue;
                };
                let by = selectors(&pred.chain, Some(at));
                let Some(quantifier) =
                    resolve_related_quantifier(model, anchor, cc, by, ctx, diags)
                else {
                    continue;
                };
                model
                    .quantifier_constraints
                    .push(crate::model::QuantifierConstraint {
                        label: label.clone(),
                        anchor,
                        guards: guards.clone(),
                        quantifier,
                        along: along.clone(),
                    });
                let rule = RuleRef::Quantifier(model.quantifier_constraints.len() - 1);
                push_rule_guards(model, rule, &when, ctx);
                mark_lemma(model, pred, rule);
            }
            _ => {}
        }
    }

    // A `.role(..)` that follows no call picks the key of the totals.
    if !totals {
        report_leading_by(&pred.chain, ctx, diags);
    }
    if requireds.is_empty() {
        if !quantified && !totals {
            let err = RdraError::InvariantWithoutConsequence;
            push_error_unless_reported(ctx, diags, before, pred.span.clone(), err);
        }
        return;
    }
    if guards.is_empty() && when.is_empty() {
        let err = RdraError::InvariantWithoutWhen;
        push_error_unless_reported(ctx, diags, before, pred.span.clone(), err);
        return;
    }

    add_condition_entities_to_scope(&mut scope, &guards);
    add_condition_entities_to_scope(&mut scope, &requireds);
    let scope_semantics = along;
    model.cross_entity_invariants.push(CrossEntityInvariant {
        label,
        site: Some(ctx.locate(pred.span.clone())),
        scope: scope.clone(),
        global: global_chain(&pred.name, &pred.chain, &scope_semantics, ctx, diags),
        scope_semantics,
        guards,
        requireds,
    });
    let rule = RuleRef::CrossInvariant(model.cross_entity_invariants.len() - 1);
    push_rule_guards(model, rule, &when, ctx);
    mark_lemma(model, pred, rule);
}

/// `GlobalRequiresNoArguments` for each `.global(...)` of `chain` with an argument: nothing
/// reads one, so a name in it would otherwise go unresolved.
pub(crate) fn global_arguments(
    pred: &str,
    chain: &[ChainCall],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    for cc in chain
        .iter()
        .filter(|cc| cc.name == "global" && !cc.args.is_empty())
    {
        push_error(
            ctx,
            diags,
            cc.span.clone(),
            RdraError::GlobalRequiresNoArguments {
                pred: pred.to_string(),
            },
        );
    }
}

/// Whether the rule says `.global()`. With `.along(...)` too it is `GlobalWithAlong`: the
/// path already limits the rule to related rows.
pub(crate) fn global_chain(
    pred: &str,
    chain: &[ChainCall],
    scope: &CrossConstraintScope,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> bool {
    let Some(global) = chain.iter().find(|cc| cc.name == "global") else {
        return false;
    };
    if matches!(scope, CrossConstraintScope::RelationPath { .. }) {
        push_error(
            ctx,
            diags,
            global.span.clone(),
            RdraError::GlobalWithAlong {
                pred: pred.to_string(),
            },
        );
    }
    true
}
