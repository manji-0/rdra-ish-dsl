//! Related-entity quantifiers (`.has` / `.none`) and their path checks.

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use super::cross::{add_condition_entities_to_scope, collect_cross_chain_conditions};
use super::entity_conditions::push_unique_entity;
use super::entity_scope::resolve_entity_scope_arg;

/// The related entity, conditions and kind of one `.has(...)` / `.none(...)` chain call. The
/// related entity is the one a bare first argument names (`.none(Permit)`, any row at all), or
/// else the first one the conditions name other than `anchor`. `by` holds the `.role(role)`
/// selectors that follow the call. `None` only with an error reported, so a quantifier is
/// never dropped silently.
pub(crate) fn resolve_related_quantifier(
    model: &SemanticModel,
    anchor: EntityKey,
    cc: &ChainCall,
    by: Vec<String>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<crate::model::RelatedQuantifier> {
    let before = diags.len();
    let quantifier = related_quantifier(model, anchor, cc, by, ctx, diags);
    if quantifier.is_none() {
        let err = RdraError::QuantifierWithoutCondition {
            method: cc.name.clone(),
        };
        push_error_unless_reported(ctx, diags, before, cc.span.clone(), err);
    }
    quantifier
}

/// The `.along` path of a `.has`/`.none` invariant chains the counted rows to the anchor's
/// when it runs from the anchor to the counted entity, each entity once. Any other shape is
/// `QuantifierAlongShape`, with the path rewritten as the shortest key path from the anchor to
/// the counted entity, or, with no key path, from the anchor to the counted entity through the
/// other path entities in order. A rule that compares an entity it binds no row of is
/// `QuantifierConditionScope` ([`quantifier_scope_misfit`]). Runs once the keys exist and the
/// `.when(Cond)` bodies are in the guards; a rule with either fault is dropped.
pub(crate) fn check_quantifier_rules(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    let constraints = std::mem::take(&mut model.quantifier_constraints);
    for c in constraints {
        let misfit =
            quantifier_path_misfit(model, &c).or_else(|| quantifier_scope_misfit(model, &c));
        match misfit {
            None => model.quantifier_constraints.push(c),
            Some(err) => diags.push(match &c.quantifier.site {
                Some(site) => Diagnostic::error_at(err, site.clone()),
                None => Diagnostic::error(err),
            }),
        }
    }
}

fn quantifier_path_misfit(
    model: &SemanticModel,
    c: &crate::model::QuantifierConstraint,
) -> Option<RdraError> {
    let CrossConstraintScope::RelationPath { path, .. } = &c.along else {
        return None;
    };
    let (anchor, q) = (c.anchor, &c.quantifier);
    let mut seen: Vec<EntityKey> = Vec::new();
    for ek in path {
        push_unique_entity(&mut seen, *ek);
    }
    let each_once = seen.len() == path.len();
    if path.len() >= 2 && path[0] == anchor && path[path.len() - 1] == q.related && each_once {
        return None;
    }
    let id = |ek: &EntityKey| model.entities[*ek].id.clone();
    let fix = model.key_path(&[anchor], q.related).unwrap_or_else(|| {
        let mut fix = vec![anchor];
        for ek in path {
            if *ek != anchor && *ek != q.related {
                push_unique_entity(&mut fix, *ek);
            }
        }
        fix.push(q.related);
        fix
    });
    Some(RdraError::QuantifierAlongShape {
        method: q.kind.method().to_string(),
        ends: format!("{} to {}", id(&anchor), id(&q.related)),
        path: path.iter().map(id).collect::<Vec<_>>().join(", "),
        fix: fix.iter().map(id).collect::<Vec<_>>().join(", "),
    })
}

/// A comparison of a `.has`/`.none`/counting invariant on an entity the rule has no row of. The
/// `.when(..)` reads the anchor's row alone; the quantifier's conditions read the counted row,
/// the anchor's, and one row of each entity between them on the `.along` path.
fn quantifier_scope_misfit(
    model: &SemanticModel,
    c: &crate::model::QuantifierConstraint,
) -> Option<RdraError> {
    let (anchor, q) = (c.anchor, &c.quantifier);
    let id = |ek: EntityKey| model.entities[ek].id.as_str();
    let ids = |path: &[EntityKey]| path.iter().map(|e| id(*e)).collect::<Vec<_>>().join(", ");
    // A total is an argument of the `.then(..)`, not a call of the chain.
    let (method, call) = match q.kind {
        QuantifierKind::Tally(_) => ("then", format!("{}(..)", q.kind.method())),
        _ => (q.kind.method(), format!(".{}(...)", q.kind.method())),
    };
    let mut guarded = Vec::new();
    add_condition_entities_to_scope(&mut guarded, &c.guards);
    if let Some(&other) = guarded.iter().find(|ek| **ek != anchor) {
        let fix = if other == q.related {
            format!(
                "to limit the {} rows the rule counts, write the comparison in `{call}`",
                id(other)
            )
        } else if let Some(path) = restated_path(model, c, &guarded, other) {
            format!(
                "start the rule at {0}: `invariant({0}).when(...).{method}(...).along({1})`",
                id(other),
                ids(&path)
            )
        } else {
            format!("compare columns of {} only", id(anchor))
        };
        return Some(RdraError::QuantifierConditionScope {
            call: ".when(...)".to_string(),
            other: id(other).to_string(),
            reads: format!("the {} row", id(anchor)),
            fix,
        });
    }

    let mut bound = vec![anchor, q.related];
    if let CrossConstraintScope::RelationPath { path, .. } = &c.along {
        bound.extend(path);
    }
    let mut compared = Vec::new();
    add_condition_entities_to_scope(&mut compared, &q.conditions);
    let other = *compared.iter().find(|ek| !bound.contains(ek))?;
    let through = model
        .key_path(&[anchor], other)
        .zip(model.key_path(&[other], q.related))
        .map(|(to, on)| [to, on[1..].to_vec()].concat())
        .filter(|path| {
            let mut seen = Vec::new();
            path.iter()
                .for_each(|ek| push_unique_entity(&mut seen, *ek));
            seen.len() == path.len()
        });
    let fix = match through {
        Some(path) => format!(
            "to read the {} row between {} and {}, add `.along({})`",
            id(other),
            id(anchor),
            id(q.related),
            ids(&path)
        ),
        None => format!("compare columns of {} only", id(q.related)),
    };
    Some(RdraError::QuantifierConditionScope {
        call,
        other: id(other).to_string(),
        reads: format!("the rows of {}", ids(&bound)),
        fix,
    })
}

/// The `.along` path of the same rule started at `other`, the one entity its `.when(..)`
/// compares: from `other` through the anchor to the counted entity. `None` where that rule
/// would say something else: each `other` row must have one anchor row (every hop to the
/// anchor goes from a child to its parent), since the rows of several anchors are counted
/// together.
fn restated_path(
    model: &SemanticModel,
    c: &crate::model::QuantifierConstraint,
    guarded: &[EntityKey],
    other: EntityKey,
) -> Option<Vec<EntityKey>> {
    if guarded.len() != 1 || !c.quantifier.by.is_empty() {
        return None;
    }
    let up = model.key_path(&[other], c.anchor)?;
    let to_one = up.windows(2).all(|hop| {
        model
            .foreign_keys()
            .any(|(_, fk)| fk.child == hop[0] && fk.parent == hop[1])
    });
    let down = match &c.along {
        CrossConstraintScope::RelationPath { path, .. } => path.clone(),
        CrossConstraintScope::GlobalProduct => model.key_path(&[c.anchor], c.quantifier.related)?,
    };
    let direct = down.len() == 2 || matches!(c.along, CrossConstraintScope::RelationPath { .. });
    let apart = down[1..].iter().all(|ek| !up.contains(ek));
    (to_one && direct && apart).then(|| [up, down[1..].to_vec()].concat())
}

fn related_quantifier(
    model: &SemanticModel,
    anchor: EntityKey,
    cc: &ChainCall,
    by: Vec<String>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<crate::model::RelatedQuantifier> {
    let (kind, args) = match cc.name.as_str() {
        "has" => (crate::model::QuantifierKind::Has, cc.args.as_slice()),
        "none" => (crate::model::QuantifierKind::None, cc.args.as_slice()),
        method => {
            let bound = crate::model::CountBound::of_method(method)?;
            let n = count_arg(cc, bound, ctx, diags)?;
            (
                crate::model::QuantifierKind::Count { bound, n },
                &cc.args[1..],
            )
        }
    };
    // `.none(Permit)` and `.none(Permit, Permit.status == x)` name the related entity first;
    // `.none(Permit.status == x)` names it in the conditions.
    // The diagnostics the preview pushed, which the second pass does not push again.
    let mut previewed = 0..0;
    let (related, related_args) = match args.first() {
        Some(PredicateArg::Ref(_)) => {
            let related = resolve_entity_scope_arg(model, &cc.name, &args[0], ctx, diags)?;
            (related, &args[1..])
        }
        _ => {
            // The preview finds the related entity, and the pass over its scope below reads
            // the same arguments again.
            let mut related_scope = Vec::new();
            let before = diags.len();
            let preview =
                collect_cross_chain_conditions(model, &related_scope, &cc.name, args, ctx, diags);
            previewed = before..diags.len();
            add_condition_entities_to_scope(&mut related_scope, &preview);
            let related = related_scope
                .iter()
                .copied()
                .find(|e| *e != anchor)
                .or_else(|| related_scope.first().copied())?;
            (related, args)
        }
    };

    let related_scope = vec![related];
    let mut again = Vec::new();
    let related_conditions = collect_cross_chain_conditions(
        model,
        &related_scope,
        &cc.name,
        related_args,
        ctx,
        &mut again,
    );
    let seen: Vec<String> = diags[previewed].iter().map(|d| format!("{d:?}")).collect();
    diags.extend(
        again
            .into_iter()
            .filter(|d| !seen.contains(&format!("{d:?}"))),
    );
    if related_conditions.is_empty() && !related_args.is_empty() {
        return None;
    }
    Some(crate::model::RelatedQuantifier {
        kind,
        related,
        conditions: related_conditions,
        by,
        peers: Vec::new(),
        site: Some(ctx.locate(cc.span.clone())),
    })
}

/// The count of `.at_most(n, ..)`, `.at_least(n, ..)` or `.exactly(n, ..)`: its first argument,
/// a whole number from 1 to 255. A count another form says (`at_least(1)` is `.has`,
/// `at_most(0)` and `exactly(0)` are `.none`, `at_least(0)` always holds) is
/// `QuantifierCountSpelling`; anything else is `QuantifierCountInvalid`. Each reports its
/// error and gives `None`.
fn count_arg(
    cc: &ChainCall,
    bound: crate::model::CountBound,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<u8> {
    use crate::model::CountBound::*;
    let invalid = |found: Option<String>| RdraError::QuantifierCountInvalid {
        method: cc.name.clone(),
        found,
    };
    let n = match cc.args.first() {
        Some(PredicateArg::Int(text)) => match text.parse::<u8>() {
            Ok(n) => n,
            Err(_) => {
                push_error(ctx, diags, cc.span.clone(), invalid(Some(text.clone())));
                return None;
            }
        },
        Some(PredicateArg::Ref(q)) => {
            let found = q.parts.join(".");
            push_error(ctx, diags, cc.span.clone(), invalid(Some(found)));
            return None;
        }
        Some(PredicateArg::Lit(text)) => {
            push_error(
                ctx,
                diags,
                cc.span.clone(),
                invalid(Some(format!("\"{text}\""))),
            );
            return None;
        }
        _ => {
            push_error(ctx, diags, cc.span.clone(), invalid(None));
            return None;
        }
    };
    let written = format!("{}({n}", cc.name);
    let respell = |meaning: &str, fix: &str| RdraError::QuantifierCountSpelling {
        written: written.clone(),
        meaning: meaning.to_string(),
        fix: fix.to_string(),
    };
    let err = match (bound, n) {
        (AtLeast, 0) => respell(
            "true of every row: no count is below 0",
            "remove it, or write the least count the rule asks for",
        ),
        (AtLeast, 1) => respell(
            "the rule `.has(...)` states",
            "write `.has(...)` with the same arguments after the count",
        ),
        (AtMost | Exactly, 0) => respell(
            "the rule `.none(...)` states",
            "write `.none(...)` with the same arguments after the count",
        ),
        _ => return Some(n),
    };
    push_error(ctx, diags, cc.span.clone(), err);
    None
}
