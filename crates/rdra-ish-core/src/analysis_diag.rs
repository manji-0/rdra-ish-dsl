//! Diagnostic push helpers shared by semantic analysis.

use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::DiagCtxt;
use crate::model::SemanticModel;
use rdra_ish_syntax::ast::Kind;
use rdra_ish_syntax::ast::{Comparison, Expr, PredicateArg, QRef, Span};

pub(crate) fn push_error(ctx: DiagCtxt, diags: &mut Vec<Diagnostic>, span: Span, err: RdraError) {
    diags.push(Diagnostic::error_at(err, ctx.locate(span)));
}

/// `TypeMismatch` for `arg`, written where `pred` takes a condition, which is no comparison:
/// nothing reads it, so a name in it would otherwise go unresolved.
pub(crate) fn push_not_a_condition(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    pred: &str,
    arg: &PredicateArg,
) {
    let actual = match arg {
        PredicateArg::Ref(_) => "name",
        PredicateArg::Lit(_) => "string",
        _ => "argument",
    };
    let err = RdraError::TypeMismatch {
        pred: pred.to_string(),
        id: rdra_ish_syntax::format::format_predicate_arg(arg),
        actual: actual.to_string(),
        expected: "comparison such as `Entity.column == value`".to_string(),
    };
    push_error(ctx, diags, arg_span(arg), err);
}

/// Reports `err` unless an error was pushed since `before`, the `diags.len()` taken when the
/// predicate started: a rule that records nothing says why, once.
pub(crate) fn push_error_unless_reported(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    before: usize,
    span: Span,
    err: RdraError,
) {
    if !diags[before..].iter().any(|d| !d.is_warning) {
        push_error(ctx, diags, span, err);
    }
}

pub(crate) fn push_error_cmp(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    cmp: &Comparison,
    err: RdraError,
) {
    push_error(ctx, diags, cmp.span.clone(), err);
}

pub(crate) fn push_error_qref(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    qref: &QRef,
    err: RdraError,
) {
    push_error(ctx, diags, qref.span.clone(), err);
}

pub(crate) fn push_error_parse_effect(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    value_arg: &PredicateArg,
    err: RdraError,
) {
    push_error(ctx, diags, arg_span(value_arg), err);
}

pub(crate) fn arg_span(arg: &PredicateArg) -> Span {
    match arg {
        PredicateArg::Ref(qref) => qref.span.clone(),
        PredicateArg::Expr(Expr::Cmp(cmp)) => cmp.span.clone(),
        PredicateArg::Expr(Expr::Mark(mark)) => mark.span.clone(),
        PredicateArg::Expr(Expr::Not(inner)) => expr_span(inner),
        PredicateArg::Expr(Expr::And(a, b)) | PredicateArg::Expr(Expr::Or(a, b)) => {
            let left = expr_span(a);
            let right = expr_span(b);
            left.start..right.end
        }
        PredicateArg::Branches(refs) => match (refs.first(), refs.last()) {
            (Some(first), Some(last)) => first.span.start..last.span.end,
            _ => 0..0,
        },
        PredicateArg::Lit(_)
        | PredicateArg::Transition { .. }
        | PredicateArg::Card(_)
        | PredicateArg::Int(_) => 0..0,
    }
}

fn expr_span(expr: &Expr) -> Span {
    match expr {
        Expr::Cmp(cmp) => cmp.span.clone(),
        Expr::Mark(mark) => mark.span.clone(),
        Expr::Not(inner) => expr_span(inner),
        Expr::And(a, b) | Expr::Or(a, b) => {
            let left = expr_span(a);
            let right = expr_span(b);
            left.start..right.end
        }
    }
}

pub(crate) fn push_error_arg(
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    args: &[PredicateArg],
    index: usize,
    err: RdraError,
) {
    let span = args.get(index).map(arg_span).unwrap_or(0..0);
    push_error(ctx, diags, span, err);
}

pub(crate) fn push_entity_error(
    model: &SemanticModel,
    diags: &mut Vec<Diagnostic>,
    entity_id: &str,
    err: RdraError,
) {
    if let Some(loc) = model.decl_sites.located(Kind::Entity, entity_id) {
        diags.push(Diagnostic::error_at(err, loc));
    } else {
        diags.push(Diagnostic::error(err));
    }
}
