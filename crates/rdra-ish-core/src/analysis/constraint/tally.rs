//! `sum(..)` and `count(..)` in a comparison.

use crate::analysis::comparison::{to_model_op, type_category};
use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use super::cross::resolve_cross_condition;
use super::entity_conditions::{condition_entities, push_unique_entity};
use super::entity_scope::{find_entity_column, resolve_entity_qref};

/// `arg` as a comparison with a tally on a side.
pub(crate) fn tally_comparison(arg: &PredicateArg) -> Option<&Comparison> {
    let PredicateArg::Expr(Expr::Cmp(cmp)) = arg else {
        return None;
    };
    let tally = |o: &Operand| matches!(o, Operand::Tally(_));
    (tally(&cmp.lhs) || tally(&cmp.rhs)).then_some(cmp)
}

/// The comparisons of `args` that have a tally on a side, and the other arguments.
pub(crate) fn split_tallies(args: &[PredicateArg]) -> (Vec<&Comparison>, Vec<PredicateArg>) {
    let plain = args.iter().filter(|a| tally_comparison(a).is_none());
    let tallies = args.iter().filter_map(tally_comparison);
    (tallies.collect(), plain.cloned().collect())
}

/// The quantifier that `cmp`, which has a tally on a side, stands for. A bare column beside the
/// tally is one of `anchor`, the entity the rule is about. `None` only with an error reported.
pub(crate) fn resolve_tally(
    model: &SemanticModel,
    anchor: Option<EntityKey>,
    cmp: &Comparison,
    by: Vec<String>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<RelatedQuantifier> {
    let (call, op, other) = match (&cmp.lhs, &cmp.rhs) {
        (Operand::Tally(call), other) => (call, to_model_op(&cmp.op), other),
        (other, Operand::Tally(call)) => (call, mirrored(to_model_op(&cmp.op)), other),
        _ => return None,
    };
    let misfit = |diags: &mut Vec<Diagnostic>, reason: String| {
        let err = RdraError::TallyMisfit {
            call: call.word().to_string(),
            reason,
        };
        push_error_cmp(ctx, diags, cmp, err);
        None
    };
    if matches!(op, CmpOpModel::In | CmpOpModel::NotIn) {
        return misfit(
            diags,
            "compare it with `==`, `!=`, `<`, `<=`, `>` or `>=`".to_string(),
        );
    }
    if let (Operand::IntLit(n), None) = (other, &call.column) {
        return misfit(diags, format!(
            "a count beside a fixed number has a form of its own; write `.at_most({n}, ..)`, `.at_least({n}, ..)` or `.exactly({n}, ..)`, or `.none(..)` and `.has(..)`"
        ));
    }
    let related = resolve_entity_qref(model, call.word(), &call.entity, ctx, diags)?;
    let mut conditions = Vec::new();
    let rows = tally_rows(model, related, call, &mut conditions, ctx, diags)?;
    let than = match other {
        Operand::Tally(other) => {
            let second = resolve_entity_qref(model, other.word(), &other.entity, ctx, diags)?;
            if second != related {
                return misfit(diags, format!(
                        "both sides read rows of one entity, and here they read {} and {}; keep one of the totals in a column and compare that",
                        model.entities[related].id, model.entities[second].id
                    ));
            }
            TallyThan::Rows(tally_rows(
                model,
                related,
                other,
                &mut conditions,
                ctx,
                diags,
            )?)
        }
        Operand::IntLit(n) => match n.parse() {
            Ok(n) => TallyThan::Int(n),
            Err(_) => {
                let err = RdraError::ComparisonInvalidIntLit { lit: n.clone() };
                push_error_cmp(ctx, diags, cmp, err);
                return None;
            }
        },
        Operand::QualifiedColumn(column) => {
            let entity = resolve_entity_qref(model, call.word(), &column.entity, ctx, diags)?;
            let span = column.span.clone();
            number(model, entity, &column.column, span, call, ctx, diags)?;
            TallyThan::Column(QualifiedModelColumnRef {
                entity,
                column: column.column.clone(),
                given: false,
            })
        }
        Operand::Column(column) => {
            let Some(entity) = anchor else {
                let err = RdraError::CrossConstraintColumnNeedsEntity {
                    column: column.clone(),
                    example: format!("Entity.{column}"),
                };
                push_error_cmp(ctx, diags, cmp, err);
                return None;
            };
            number(model, entity, column, cmp.span.clone(), call, ctx, diags)?;
            TallyThan::Column(QualifiedModelColumnRef {
                entity,
                column: column.clone(),
                given: false,
            })
        }
        Operand::Given(_) | Operand::Now | Operand::Values(_) | Operand::Duration(_) => {
            return misfit(
                diags,
                "compare it with a number column, a number, or another `sum(..)` or `count(..)`"
                    .to_string(),
            )
        }
    };
    if let (Some(anchor), TallyThan::Column(column)) = (anchor, &than) {
        if column.entity != anchor {
            let id = &model.entities[anchor].id;
            return misfit(
                diags,
                format!("the rule is about {id}, so compare it with a column of {id}"),
            );
        }
    }
    Some(RelatedQuantifier {
        kind: QuantifierKind::Tally(TallyCmp { rows, op, than }),
        related,
        conditions,
        by,
        peers: Vec::new(),
        site: Some(ctx.locate(cmp.span.clone())),
    })
}

/// `a op b` as `b _ a`.
fn mirrored(op: CmpOpModel) -> CmpOpModel {
    match op {
        CmpOpModel::Lt => CmpOpModel::Gt,
        CmpOpModel::Gt => CmpOpModel::Lt,
        CmpOpModel::Le => CmpOpModel::Ge,
        CmpOpModel::Ge => CmpOpModel::Le,
        same => same,
    }
}

/// The column and the conditions of `call`, the latter put at the end of `conditions`.
fn tally_rows(
    model: &SemanticModel,
    related: EntityKey,
    call: &TallyCall,
    conditions: &mut Vec<CrossEntityCondition>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<TallyRows> {
    if let Some(column) = &call.column {
        number(model, related, column, call.span.clone(), call, ctx, diags)?;
    }
    let from = conditions.len();
    for c in &call.conditions {
        let arg = PredicateArg::Expr(Expr::Cmp(c.clone()));
        conditions.push(resolve_cross_condition(
            model,
            &[related],
            call.word(),
            &arg,
            ctx,
            diags,
        )?);
    }
    Some(TallyRows {
        column: call.column.clone(),
        conditions: from..conditions.len(),
    })
}

/// Reports a column that holds no number, or that may hold none.
fn number(
    model: &SemanticModel,
    entity: EntityKey,
    column: &str,
    span: Span,
    call: &TallyCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<()> {
    let found = find_entity_column(model, entity, column, span.clone(), ctx, diags)?;
    let nullable = found.is_nullable;
    if type_category(&found.col_type) == "numeric" && !nullable {
        return Some(());
    }
    let name = format!("{}.{column}", model.entities[entity].id);
    let reason = match nullable {
        true => format!("{name} is `@null`, and no row is without a number in a total; give it a `@default` in place of `@null`"),
        false => format!("{name} is no number"),
    };
    let call = call.word().to_string();
    push_error(ctx, diags, span, RdraError::TallyMisfit { call, reason });
    None
}

fn several_keys(model: &SemanticModel, rows: &str, of: &str, keys: &[FkId]) -> String {
    let roles: Vec<String> = (model.foreign_keys())
        .filter(|(id, _)| keys.contains(id))
        .map(|(_, fk)| fk.role_or(&model.entities[fk.parent].id).to_string())
        .collect();
    format!(
        "{} keys link {rows} to {of}: {}; name one with `.role({})`",
        roles.len(),
        roles.join(", "),
        roles[0]
    )
}

/// Once the keys exist: each tally reads the rows some key links to the row it is about. In a
/// `holds` body that names no row (`holds(Balanced, sum(..) == sum(..))`) that row is the one
/// parent of the summed rows, or the first of `.along(..)`.
pub(crate) fn check_tallies(model: &mut SemanticModel, diags: &mut Vec<Diagnostic>) {
    fn tally(q: &RelatedQuantifier) -> bool {
        matches!(q.kind, QuantifierKind::Tally(_))
    }
    let misfit = |q: &RelatedQuantifier, reason: String| {
        let call = q.kind.method().to_string();
        Diagnostic::error_at_opt(RdraError::TallyMisfit { call, reason }, q.site.clone())
    };
    for c in &model.quantifier_constraints {
        let (q, global) = (
            &c.quantifier,
            c.along == CrossConstraintScope::GlobalProduct,
        );
        if !tally(q) || !global {
            continue;
        }
        let [a, r] = [c.anchor, q.related].map(|e| &model.entities[e].id);
        match model.join_key(c.anchor, q.related, &q.by) {
            Join::Key(_) => {}
            Join::Unrelated => diags.push(misfit(
                q,
                format!(
                "no key links {r} to {a}; name the path between them with `.along({a}, .., {r})`"
            ),
            )),
            Join::Ambiguous(keys) => diags.push(misfit(q, several_keys(model, r, a, &keys))),
        }
    }
    let mut anchors = Vec::new();
    for (ck, condition) in &model.conditions {
        let Some(body) = &condition.body else {
            continue;
        };
        let tallies = || body.quantifiers.iter().filter(|q| tally(q));
        let Some(first) = tallies().next() else {
            continue;
        };
        let mut named = Vec::new();
        for c in &body.conds {
            condition_entities(c, &mut named);
        }
        // The row of a column beside a total is one the condition reads too.
        for q in tallies() {
            if let QuantifierKind::Tally(TallyCmp {
                than: TallyThan::Column(c),
                ..
            }) = &q.kind
            {
                if !named.contains(&c.entity) {
                    named.push(c.entity);
                    anchors.push((ck, c.entity));
                }
            }
        }
        if let CrossConstraintScope::RelationPath { path, .. } = &body.along {
            if named.is_empty() {
                anchors.extend(path.first().map(|e| (ck, *e)));
            }
            continue;
        }
        let id = |e: EntityKey| &model.entities[e].id;
        if named.is_empty() {
            let related = first.related;
            let mut parents = Vec::new();
            for (_, fk) in model.foreign_keys() {
                if fk.child == related && fk.parent != related {
                    push_unique_entity(&mut parents, fk.parent);
                }
            }
            let (r, c) = (id(related), &condition.id);
            let reason = match parents[..] {
                [parent] => {
                    anchors.push((ck, parent));
                    named.push(parent);
                    None
                }
                [] => Some(format!("no key links {r} to a parent, so nothing says whose {r} rows it reads; name the path to them with `.along(Entity, .., {r})`")),
                [parent, ..] => Some(format!("{r} has {} parents, so the condition has to name the row whose {r} rows it reads: `holds({c}, {}, ..)`", parents.len(), id(parent))),
            };
            if let Some(reason) = reason {
                diags.push(misfit(first, reason));
                continue;
            }
        }
        for q in tallies() {
            let linked =
                |e: &EntityKey| !matches!(model.join_key(*e, q.related, &body.by), Join::Unrelated);
            if !named.iter().any(linked) {
                let (r, row) = (id(q.related), id(named[0]));
                diags.push(misfit(q, format!("no key links {r} to {row}, the row the condition reads; name the path between them with `.along({row}, .., {r})`")));
            }
            for &e in &named {
                if let Join::Ambiguous(keys) = model.join_key(e, q.related, &body.by) {
                    let reason = several_keys(model, id(q.related), id(e), &keys);
                    diags.push(misfit(q, reason));
                }
            }
        }
    }
    for (ck, entity) in anchors {
        if let Some(body) = &mut model.conditions[ck].body {
            body.conds.push(CrossEntityCondition::Row { entity });
        }
    }
}
