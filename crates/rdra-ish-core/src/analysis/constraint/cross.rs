//! Cross-entity condition and scope resolution.

use crate::analysis::comparison::{
    is_order_op, resolve_bare_rhs, resolve_set_values, to_model_op, type_category, BareRhs,
};
use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use super::entity_conditions::{condition_entities, push_unique_entity};
use super::entity_scope::{find_entity_column, resolve_entity_qref, resolve_entity_scope_arg};
use super::temporal::{cross_column_named, temporal_equals_from_comparison};
use super::{report_leading_by, selectors};

fn resolve_cross_operand_column(
    model: &SemanticModel,
    scope: &[EntityKey],
    pred: &str,
    operand: &Operand,
    span: Span,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<(QualifiedModelColumnRef, ModelColumn)> {
    match operand {
        Operand::Column(column) if scope.len() == 1 => {
            let entity = scope[0];
            let model_col = find_entity_column(model, entity, column, span.clone(), ctx, diags)?;
            Some((
                QualifiedModelColumnRef {
                    entity,
                    column: column.clone(),
                    given: false,
                },
                model_col,
            ))
        }
        Operand::Column(column) => {
            push_error(
                ctx,
                diags,
                span,
                RdraError::CrossConstraintColumnNeedsEntity {
                    column: column.clone(),
                    example: format!("Entity.{}", column),
                },
            );
            None
        }
        Operand::QualifiedColumn(qcol) | Operand::Given(qcol) => {
            let entity = resolve_entity_qref(model, pred, &qcol.entity, ctx, diags)?;
            let model_col =
                find_entity_column(model, entity, &qcol.column, qcol.span.clone(), ctx, diags)?;
            Some((
                QualifiedModelColumnRef {
                    entity,
                    column: qcol.column.clone(),
                    given: matches!(operand, Operand::Given(_)),
                },
                model_col,
            ))
        }
        Operand::IntLit(_)
        | Operand::Now
        | Operand::Values(_)
        | Operand::Duration(_)
        | Operand::Tally(_) => None,
    }
}

fn resolve_cross_comparison(
    model: &SemanticModel,
    scope: &[EntityKey],
    pred: &str,
    cmp: &Comparison,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<CrossComparisonProp> {
    let (lhs, lhs_col) = match resolve_cross_operand_column(
        model,
        scope,
        pred,
        &cmp.lhs,
        cmp.span.clone(),
        ctx,
        diags,
    ) {
        Some(v) => v,
        None => {
            push_error_cmp(ctx, diags, cmp, RdraError::ComparisonLhsMustBeColumn);
            return None;
        }
    };
    if let Operand::Values(names) = &cmp.rhs {
        return match resolve_set_values(&model.variations, &lhs_col, names) {
            Ok(values) => Some(CrossComparisonProp {
                lhs,
                op: to_model_op(&cmp.op),
                rhs: CrossCmpRhs::Values(values),
            }),
            Err(err) => {
                push_error_cmp(ctx, diags, cmp, err);
                None
            }
        };
    }

    let lhs_cat = type_category(&lhs_col.col_type);

    if is_order_op(&cmp.op) && lhs_cat == "equality" {
        push_error_cmp(
            ctx,
            diags,
            cmp,
            RdraError::ComparisonOpNotOrdered {
                col: lhs.column.clone(),
                col_type: format!("{:?}", lhs_col.col_type),
                op: cmp.op.as_str().to_string(),
            },
        );
        return None;
    }

    if let Operand::Column(name) = &cmp.rhs {
        let qualified = |name: &str| cross_column_named(model, lhs.entity, scope, name);
        match resolve_bare_rhs(&model.variations, &lhs_col, &cmp.op, name, qualified) {
            Ok(BareRhs::Value(value)) => {
                return Some(CrossComparisonProp {
                    lhs,
                    op: to_model_op(&cmp.op),
                    rhs: CrossCmpRhs::Value(value),
                });
            }
            Ok(BareRhs::Column) => {}
            Err(e) => {
                push_error_cmp(ctx, diags, cmp, e);
                return None;
            }
        }
    }

    let rhs = match &cmp.rhs {
        Operand::Column(_) | Operand::QualifiedColumn(_) | Operand::Given(_) => {
            let (rhs_ref, rhs_col) = resolve_cross_operand_column(
                model,
                scope,
                pred,
                &cmp.rhs,
                cmp.span.clone(),
                ctx,
                diags,
            )?;
            let rhs_cat = type_category(&rhs_col.col_type);
            if lhs_cat != rhs_cat {
                push_error_cmp(
                    ctx,
                    diags,
                    cmp,
                    RdraError::ComparisonTypeMismatch {
                        lhs: lhs.column.clone(),
                        lhs_type: format!("{:?}", lhs_col.col_type),
                        rhs: rhs_ref.column.clone(),
                        rhs_type: format!("{:?}", rhs_col.col_type),
                    },
                );
                return None;
            }
            CrossCmpRhs::Column(rhs_ref)
        }
        Operand::IntLit(s) => {
            if lhs_cat != "numeric" {
                push_error_cmp(
                    ctx,
                    diags,
                    cmp,
                    RdraError::ComparisonTypeMismatch {
                        lhs: lhs.column.clone(),
                        lhs_type: format!("{:?}", lhs_col.col_type),
                        rhs: s.clone(),
                        rhs_type: "integer_literal".to_string(),
                    },
                );
                return None;
            }
            match s.parse::<i64>() {
                Ok(n) => CrossCmpRhs::IntLit(n),
                Err(_) => {
                    push_error_cmp(
                        ctx,
                        diags,
                        cmp,
                        RdraError::ComparisonInvalidIntLit { lit: s.clone() },
                    );
                    return None;
                }
            }
        }
        Operand::Now => {
            if lhs_cat != "temporal" {
                push_error_cmp(
                    ctx,
                    diags,
                    cmp,
                    RdraError::ComparisonNowRequiresTemporal {
                        col: lhs.column.clone(),
                        col_type: format!("{:?}", lhs_col.col_type),
                    },
                );
                return None;
            }
            CrossCmpRhs::Now
        }
        Operand::Values(_) => unreachable!("a set is resolved above"),
        Operand::Duration(_) => unreachable!("a length of time is an amount alone"),
        // The parser reports it here.
        Operand::Tally(_) => return None,
    };

    Some(CrossComparisonProp {
        lhs,
        op: to_model_op(&cmp.op),
        rhs,
    })
}

pub(crate) fn resolve_cross_condition(
    model: &SemanticModel,
    scope: &[EntityKey],
    pred: &str,
    arg: &PredicateArg,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<CrossEntityCondition> {
    match arg {
        PredicateArg::Expr(Expr::Mark(call)) => resolve_mark(model, pred, call, ctx, diags),
        PredicateArg::Expr(Expr::Cmp(cmp)) => {
            match temporal_equals_from_comparison(model, scope, pred, cmp, ctx, diags) {
                Ok(Some(cond)) => Some(cond),
                Ok(None) => resolve_cross_comparison(model, scope, pred, cmp, ctx, diags)
                    .map(CrossEntityCondition::Comparison),
                Err(()) => None,
            }
        }
        _ => {
            push_not_a_condition(ctx, diags, pred, arg);
            None
        }
    }
}

/// `E.in_run(UC)`, `E.in_run(UC, k)`, or `E.raised(Ev)`, its names resolved. Whether the rule
/// is a `.lemma()` is checked before (`marks_outside_lemma`), and whether the lifecycle has
/// the mark when it is built (`NoSuchMark`).
fn resolve_mark(
    model: &SemanticModel,
    pred: &str,
    call: &MarkCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<CrossEntityCondition> {
    let entity = resolve_entity_qref(model, pred, &call.entity, ctx, diags);
    let mark = match &call.mark {
        MarkKind::InRun { usecase, step } => {
            let usecase = match resolve_kind_qref(model, pred, usecase, Kind::UseCase, ctx, diags)?
            {
                NodeRef::UseCase(k) => k,
                _ => return None,
            };
            let step = match step {
                None => None,
                Some(text) => match text.parse::<u8>() {
                    Ok(k) if k >= 1 => Some(k),
                    _ => {
                        let err = RdraError::MarkStepOutOfRange {
                            mark: rdra_ish_syntax::format::format_mark(call),
                            step: text.clone(),
                        };
                        push_error(ctx, diags, call.span.clone(), err);
                        return None;
                    }
                },
            };
            RowMark::InRun { usecase, step }
        }
        MarkKind::Raised { event } => {
            match resolve_kind_qref(model, pred, event, Kind::Event, ctx, diags)? {
                NodeRef::Event(event) => RowMark::Raised { event },
                _ => return None,
            }
        }
    };
    Some(CrossEntityCondition::Mark {
        entity: entity?,
        mark,
    })
}

/// The node `qref` names, which must be of `kind`.
fn resolve_kind_qref(
    model: &SemanticModel,
    pred: &str,
    qref: &QRef,
    kind: Kind,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<NodeRef> {
    let id = qref.parts.last()?.clone();
    if let Some(node) = model.symbols.lookup_qualified(&kind, &id).cloned() {
        return Some(node);
    }
    let err = match model.symbols.lookup(&id) {
        LookupResult::Found(node) => RdraError::TypeMismatch {
            pred: pred.to_string(),
            id,
            actual: node.kind_tag().to_string(),
            expected: kind.name().to_string(),
        },
        LookupResult::NotFound => RdraError::UndefinedSymbol { id, import: None },
        LookupResult::Ambiguous(kinds) => RdraError::AmbiguousReference {
            id,
            kinds: kinds.join(", "),
        },
    };
    push_error_qref(ctx, diags, qref, err);
    None
}

pub(super) fn collect_cross_scope_prefix(
    model: &SemanticModel,
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> (Vec<EntityKey>, usize) {
    let mut scope = Vec::new();
    let mut first_condition = pred.args.len();
    for (idx, arg) in pred.args.iter().enumerate() {
        if matches!(arg, PredicateArg::Expr(_)) {
            first_condition = idx;
            break;
        }
        match arg {
            PredicateArg::Ref(_) => {
                if let Some(entity) = resolve_entity_scope_arg(model, &pred.name, arg, ctx, diags) {
                    push_unique_entity(&mut scope, entity);
                }
            }
            _ => {
                first_condition = idx;
                break;
            }
        }
    }
    (scope, first_condition)
}

pub(super) fn collect_cross_chain_conditions(
    model: &SemanticModel,
    scope: &[EntityKey],
    pred: &str,
    args: &[PredicateArg],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Vec<CrossEntityCondition> {
    let mut conditions = Vec::new();
    for arg in args {
        if let Some(cond) = resolve_cross_condition(model, scope, pred, arg, ctx, diags) {
            conditions.push(cond);
        }
    }
    conditions
}

pub(crate) fn add_condition_entities_to_scope(
    scope: &mut Vec<EntityKey>,
    conditions: &[CrossEntityCondition],
) {
    for cond in conditions {
        condition_entities(cond, scope);
    }
}

/// The `.along(..)` of `chain`: its call index, its entities, and how many of them a brace
/// at the end names (0 for a brace of one entity). A brace where `branching` is false, with
/// no entity before it, or naming an entity twice or one before it is reported, and its
/// entities are left out.
fn collect_cross_along_path(
    model: &SemanticModel,
    pred: &str,
    chain: &[ChainCall],
    branching: bool,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<(usize, Vec<EntityKey>, usize)> {
    let at = chain.iter().position(|cc| cc.name == "along")?;
    let mut path = Vec::new();
    let mut braced = Vec::new();
    for arg in &chain[at].args {
        let PredicateArg::Branches(refs) = arg else {
            if let Some(entity) = resolve_entity_scope_arg(model, pred, arg, ctx, diags) {
                path.push(entity);
            }
            continue;
        };
        for qref in refs {
            let arg = PredicateArg::Ref(qref.clone());
            braced.extend(resolve_entity_scope_arg(model, pred, &arg, ctx, diags));
        }
        let written = || {
            let args: Vec<String> = (chain[at].args.iter())
                .map(rdra_ish_syntax::format::format_predicate_arg)
                .collect();
            args.join(", ")
        };
        let err = if !branching {
            Some(RdraError::AlongBranchOutsideHolds {
                pred: pred.to_string(),
            })
        } else if path.is_empty() {
            Some(RdraError::AlongBranchWithoutStem { path: written() })
        } else {
            let mut seen = path.clone();
            braced
                .iter()
                .find(|ek| {
                    let again = seen.contains(ek);
                    seen.push(**ek);
                    again
                })
                .map(|ek| RdraError::AlongBranchRepeated {
                    path: written(),
                    entity: model.entities[*ek].id.clone(),
                })
        };
        if let Some(err) = err {
            push_error(ctx, diags, chain[at].span.clone(), err);
            braced.clear();
        }
    }
    let branches = if braced.len() > 1 { braced.len() } else { 0 };
    path.extend(braced);
    Some((at, path, branches))
}

/// The scope of a cross-entity `forbidden`, `invariant` or `property`, from the chain of the
/// statement `pred` names. A `.role(..)` that follows no `.along`, `.has` or `.none` is
/// reported here.
pub(crate) fn cross_scope_semantics_from_chain(
    model: &SemanticModel,
    pred: &str,
    chain: &[ChainCall],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> CrossConstraintScope {
    report_leading_by(chain, ctx, diags);
    along_scope(model, pred, chain, false, ctx, diags)
}

/// The `.along(..)` path of a statement and the selectors of its hops, or `GlobalProduct`
/// without one. `branching`: the statement is a `holds` body, whose path may end in a brace.
pub(crate) fn along_scope(
    model: &SemanticModel,
    pred: &str,
    chain: &[ChainCall],
    branching: bool,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> CrossConstraintScope {
    match collect_cross_along_path(model, pred, chain, branching, ctx, diags) {
        Some((at, path, branches)) => CrossConstraintScope::RelationPath {
            path,
            branches,
            by: selectors(chain, Some(at)),
            links: Vec::new(),
        },
        None => CrossConstraintScope::GlobalProduct,
    }
}
