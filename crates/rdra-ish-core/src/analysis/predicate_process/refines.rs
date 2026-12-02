//! `refines("path").maps(low, high).stutter(UseCase, ...)` (#683): the low-level side of each
//! pair is resolved here, in this model; the high-level side is kept as written, for
//! `refines::check`, which loads the other model.

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use super::predicate_arg_display;

pub(super) fn process_refines_predicate(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let path = match pred.args.first() {
        Some(PredicateArg::Lit(path)) if !path.trim().is_empty() => path.clone(),
        Some(arg) => {
            push_error(
                ctx,
                diags,
                arg_span(arg),
                RdraError::RefinesPath {
                    got: predicate_arg_display(arg),
                },
            );
            return;
        }
        None => return,
    };
    if model.refines.is_some() {
        push_error(ctx, diags, pred.span.clone(), RdraError::RefinesTwice);
        return;
    }
    let mut maps: Vec<RefinesMap> = Vec::new();
    for cc in &pred.chain {
        match cc.name.as_str() {
            "maps" => {
                let [PredicateArg::Ref(low), PredicateArg::Ref(high)] = cc.args.as_slice() else {
                    push_error(
                        ctx,
                        diags,
                        cc.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: format!(
                                "`.maps(...)` takes two names, the one of this model first, got {} argument(s)",
                                cc.args.len()
                            ),
                        },
                    );
                    continue;
                };
                let Some(low_side) = low_name(model, low, ctx, diags) else {
                    continue;
                };
                let want = match low_side {
                    RefinesLow::Column(..) => 2,
                    _ => 1,
                };
                if high.kind_qualifier.is_some() || high.parts.len() != want {
                    let what = match want {
                        2 => "a column `Entity.column`",
                        _ => "an entity or a use case by name",
                    };
                    push_error(
                        ctx,
                        diags,
                        high.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: format!(
                                "`{}` maps to {what} of the refined model, got `{}`",
                                low.parts.join("."),
                                high.parts.join(".")
                            ),
                        },
                    );
                    continue;
                }
                maps.push(RefinesMap {
                    low: low_side,
                    high: Some(RefinesHigh {
                        parts: high.parts.clone(),
                    }),
                    site: Some(ctx.locate(cc.span.clone())),
                });
            }
            "stutter" => {
                if cc.args.is_empty() {
                    push_error(
                        ctx,
                        diags,
                        cc.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: "`.stutter(...)` takes at least one use case".into(),
                        },
                    );
                }
                for arg in &cc.args {
                    let PredicateArg::Ref(q) = arg else {
                        push_error(
                            ctx,
                            diags,
                            arg_span(arg),
                            RdraError::RefinesMapForm {
                                detail: format!(
                                    "`.stutter(...)` takes use cases, got `{}`",
                                    predicate_arg_display(arg)
                                ),
                            },
                        );
                        continue;
                    };
                    match low_name(model, q, ctx, diags) {
                        Some(RefinesLow::UseCase(uc)) => maps.push(RefinesMap {
                            low: RefinesLow::UseCase(uc),
                            high: None,
                            site: Some(ctx.locate(q.span.clone())),
                        }),
                        Some(_) => push_error(
                            ctx,
                            diags,
                            q.span.clone(),
                            RdraError::RefinesMapForm {
                                detail: format!(
                                    "`.stutter(...)` takes use cases, and `{}` is not one",
                                    q.parts.join(".")
                                ),
                            },
                        ),
                        None => {}
                    }
                }
            }
            // `process_predicate` reported any other method.
            _ => {}
        }
    }
    // Each low-level name is mapped at most once.
    for (i, m) in maps.iter().enumerate() {
        if maps[..i].iter().any(|n| n.low == m.low) {
            let name = match &m.low {
                RefinesLow::Entity(e) => model.entities[*e].id.clone(),
                RefinesLow::Column(e, c) => format!("{}.{c}", model.entities[*e].id),
                RefinesLow::UseCase(u) => model.use_cases[*u].id.clone(),
            };
            diags.push(Diagnostic::error_at(
                RdraError::RefinesMappedTwice { name },
                m.site
                    .clone()
                    .unwrap_or_else(|| ctx.locate(pred.span.clone())),
            ));
        }
    }
    model.refines = Some(RefinesDecl {
        path,
        site: Some(ctx.locate(pred.span.clone())),
        maps,
    });
}

/// The low-level side of a pair: `Entity`, `Entity.column` or `UseCase` of this model, by id.
fn low_name(
    model: &SemanticModel,
    q: &QRef,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<RefinesLow> {
    let entity = |id: &str| {
        model
            .entities
            .iter()
            .find(|(_, e)| e.id == id)
            .map(|(k, _)| k)
    };
    let use_case = |id: &str| {
        model
            .use_cases
            .iter()
            .find(|(_, u)| u.id == id)
            .map(|(k, _)| k)
    };
    let undefined = |diags: &mut Vec<Diagnostic>, id: String| {
        push_error(
            ctx,
            diags,
            q.span.clone(),
            RdraError::UndefinedSymbol { id, import: None },
        )
    };
    match q.parts.as_slice() {
        [e, c] => {
            let Some(key) = entity(e) else {
                undefined(diags, e.clone());
                return None;
            };
            if !model.entities[key].columns.iter().any(|col| &col.name == c) {
                push_error(
                    ctx,
                    diags,
                    q.span.clone(),
                    RdraError::UnknownColumn {
                        entity: e.clone(),
                        col: c.clone(),
                    },
                );
                return None;
            }
            Some(RefinesLow::Column(key, c.clone()))
        }
        [name] => {
            let as_entity = entity(name).filter(|_| q.kind_qualifier != Some(Kind::UseCase));
            let as_use_case = use_case(name).filter(|_| q.kind_qualifier != Some(Kind::Entity));
            match (as_entity, as_use_case) {
                (Some(e), None) => Some(RefinesLow::Entity(e)),
                (None, Some(u)) => Some(RefinesLow::UseCase(u)),
                (Some(_), Some(_)) => {
                    push_error(
                        ctx,
                        diags,
                        q.span.clone(),
                        RdraError::AmbiguousReference {
                            id: name.clone(),
                            kinds: "entity, usecase".into(),
                        },
                    );
                    None
                }
                (None, None) => {
                    undefined(diags, name.clone());
                    None
                }
            }
        }
        _ => {
            push_error(
                ctx,
                diags,
                q.span.clone(),
                RdraError::RefinesMapForm {
                    detail: format!(
                        "`{}` is not an entity, a column `Entity.column` or a use case",
                        q.parts.join(".")
                    ),
                },
            );
            None
        }
    }
}
