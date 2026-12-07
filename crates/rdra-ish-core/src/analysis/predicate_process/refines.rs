//! `refines("path").maps(low, high).stutter(UseCase, ...)` (#683): the low-level side of each
//! pair is resolved here, in this model; the high-level side is kept as written, for
//! `refines::check`, which loads the other model.
//!
//! `overlays("path").implements(U).by(S, ...).commit(C)` (#724) is read by the same code: the
//! model is already the whole lower model (`layer::elaborate`), each `.implements` gives the pairs
//! `.maps(C, U)` and `.stutter(S, ...)` it stands for, and the `Layer` says the rest is mapped by
//! name.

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
    let overlay = pred.name == crate::layer::BLOCK;
    let mut maps: Vec<RefinesMap> = Vec::new();
    let mut variant: Vec<VariantTerm> = Vec::new();
    let mut invariant: Vec<VariantTerm> = Vec::new();
    let mut variants = 0;
    // Each `.invariant(...)` and the `.when(...)` that follows it, if any.
    let mut pending: Vec<(&ChainCall, Option<&ChainCall>)> = Vec::new();
    let mut prev: Option<&str> = None;
    for cc in &pred.chain {
        let before = prev.replace(cc.name.as_str());
        match cc.name.as_str() {
            "variant" => {
                variants += 1;
                if variants > 1 {
                    push_error(
                        ctx,
                        diags,
                        cc.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: "a block takes one `.variant(...)`; list every condition in it, and their counts are summed".into(),
                        },
                    );
                    continue;
                }
                if cc.args.is_empty() {
                    push_error(
                        ctx,
                        diags,
                        cc.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: "`.variant(...)` takes at least one condition on the rows of an entity of this model".into(),
                        },
                    );
                }
                for arg in &cc.args {
                    if let Some(term) = row_condition(model, arg, "variant", ctx, diags) {
                        variant.push(term);
                    }
                }
            }
            "invariant" => {
                if cc.args.is_empty() {
                    push_error(
                        ctx,
                        diags,
                        cc.span.clone(),
                        RdraError::RefinesMapForm {
                            detail: "`.invariant(...)` takes at least one condition on the rows of an entity of this model".into(),
                        },
                    );
                }
                pending.push((cc, None));
            }
            "when" => match (pending.last_mut(), before) {
                (Some((_, when @ None)), Some("invariant")) => *when = Some(cc),
                _ => push_error(
                    ctx,
                    diags,
                    cc.span.clone(),
                    RdraError::RefinesMapForm {
                        detail: "`.when(...)` follows an `.invariant(...)` and gives the conditions under which its own hold".into(),
                    },
                ),
            },
            "implements" | "by" | "commit" | "retries" if overlay => {}
            "maps" if !overlay => {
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
            "stutter" if !overlay => {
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
    for (then, when) in pending {
        if let Some(term) = invariant_term(model, then, when, ctx, diags) {
            invariant.push(term);
        }
    }
    let layer = overlay.then(|| read_layer(model, pred, &mut maps, ctx, diags));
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
        variant,
        invariant,
        layer,
    });
}

/// The `.implements(U).by(S, ...).commit(C)` of an `overlays(...)` block: the pairs `.maps(C, U)`
/// and `.stutter(S)` each stands for, pushed to `maps`, and the layer.
fn read_layer(
    model: &SemanticModel,
    pred: &PredicateCall,
    maps: &mut Vec<RefinesMap>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Layer {
    let block = crate::layer::read_block(pred);
    for (span, detail) in &block.errors {
        let detail = detail.clone();
        push_error(ctx, diags, span.clone(), RdraError::OverlayForm { detail });
    }
    let mut implements = Vec::new();
    for imp in &block.implementations {
        let mut steps: Vec<(UseCaseKey, &QRef)> = Vec::new();
        for q in &imp.steps {
            match low_name(model, q, ctx, diags) {
                Some(RefinesLow::UseCase(uc)) => steps.push((uc, q)),
                Some(_) => push_error(
                    ctx,
                    diags,
                    q.span.clone(),
                    RdraError::OverlayForm {
                        detail: format!(
                            "`.by(...)` takes use cases, and `{}` is not one",
                            q.parts[0]
                        ),
                    },
                ),
                None => {}
            }
        }
        if steps.len() != imp.steps.len() {
            continue;
        }
        let commit = (steps.iter())
            .find(|(_, q)| q.parts == imp.commit.parts)
            .map(|(uc, _)| *uc)
            .expect("read_block checks that the commit step is one of the steps");
        maps.push(RefinesMap {
            low: RefinesLow::UseCase(commit),
            high: Some(RefinesHigh {
                parts: imp.upper.parts.clone(),
            }),
            site: Some(ctx.locate(imp.commit.span.clone())),
        });
        for (uc, q) in steps.iter().filter(|(uc, _)| *uc != commit) {
            maps.push(RefinesMap {
                low: RefinesLow::UseCase(*uc),
                high: None,
                site: Some(ctx.locate(q.span.clone())),
            });
        }
        implements.push(Implements {
            upper: imp.upper.parts[0].clone(),
            steps: steps.iter().map(|(uc, _)| *uc).collect(),
            commit,
            site: Some(ctx.locate(imp.span.clone())),
        });
    }
    Layer { implements }
}

/// One `.invariant(r, ...)` and its `.when(g, ...)`: every present row of the entity they read
/// that meets every `g` meets every `r`, as the rule `invariant(E).when(g...).then(r...)` reads;
/// lowered as the property operand `not (g and ...) or (r and ...)`.
fn invariant_term(
    model: &SemanticModel,
    then: &ChainCall,
    when: Option<&ChainCall>,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<VariantTerm> {
    let form = |detail: String| RdraError::RefinesMapForm { detail };
    let mut exprs = |cc: &ChainCall| -> Option<Option<Expr>> {
        let mut all: Option<Expr> = None;
        for arg in &cc.args {
            let text = rdra_ish_syntax::format::format_predicate_arg(arg);
            let expr = match arg {
                PredicateArg::Expr(e @ Expr::Cmp(_)) => e.clone(),
                PredicateArg::Expr(Expr::Mark(_)) => {
                    let err = form(format!(
                        "`.{}(...)` of an invariant reads columns, not run or raised marks: `{text}`",
                        cc.name
                    ));
                    push_error(ctx, diags, arg_span(arg), err);
                    return None;
                }
                _ => {
                    let err = form(format!(
                        "`.{}(...)` of an invariant takes conditions on the rows of an entity, such as `Order.paid == true`, got `{text}`",
                        cc.name
                    ));
                    push_error(ctx, diags, arg_span(arg), err);
                    return None;
                }
            };
            all = Some(match all {
                None => expr,
                Some(a) => Expr::And(Box::new(a), Box::new(expr)),
            });
        }
        Some(all)
    };
    let reqs = exprs(then)??;
    let guards = match when {
        Some(w) => exprs(w)?,
        None => None,
    };
    let text_of = |cc: &ChainCall| {
        (cc.args.iter())
            .map(rdra_ish_syntax::format::format_predicate_arg)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = match when {
        Some(w) => format!("{} when {}", text_of(then), text_of(w)),
        None => text_of(then),
    };
    let expr = match guards {
        Some(g) => Expr::Or(Box::new(Expr::Not(Box::new(g))), Box::new(reqs)),
        None => reqs,
    };
    let span = match when {
        Some(w) => then.span.start..w.span.end,
        None => then.span.clone(),
    };
    let (cond, entities) =
        match crate::analysis::property::lower_condition(model, &expr, "invariant") {
            Ok(lowered) => lowered,
            Err(Ok(column)) => {
                let err = form(format!(
                    "`.invariant(...)`: `{column}` is no column of an entity of this model"
                ));
                push_error(ctx, diags, span, err);
                return None;
            }
            Err(Err(err)) => {
                push_error(ctx, diags, span, err);
                return None;
            }
        };
    let [entity] = entities.as_slice() else {
        let err = form(format!(
            "an `.invariant(...)` and its `.when(...)` read the rows of one entity, and `{text}` reads {}",
            entities.len()
        ));
        push_error(ctx, diags, span, err);
        return None;
    };
    Some(VariantTerm {
        entity: *entity,
        cond,
        text,
        site: Some(ctx.locate(span)),
    })
}

/// One condition of `.variant(...)` (`method`): a comparison or a logical combination of
/// comparisons on the columns of one entity of this model, lowered as a property's operand is.
fn row_condition(
    model: &SemanticModel,
    arg: &PredicateArg,
    method: &str,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<VariantTerm> {
    let text = rdra_ish_syntax::format::format_predicate_arg(arg);
    let form = |detail: String| RdraError::RefinesMapForm { detail };
    let PredicateArg::Expr(expr) = arg else {
        let err = form(format!(
            "`.{method}(...)` takes conditions on the rows of an entity, such as `Order.request == idle`, got `{text}`"
        ));
        push_error(ctx, diags, arg_span(arg), err);
        return None;
    };
    fn has_mark(x: &Expr) -> bool {
        match x {
            Expr::Mark(_) => true,
            Expr::Cmp(_) => false,
            Expr::Not(a) => has_mark(a),
            Expr::And(a, b) | Expr::Or(a, b) => has_mark(a) || has_mark(b),
        }
    }
    if has_mark(expr) {
        let err = form(format!(
            "`.{method}(...)` reads columns, not run or raised marks: `{text}`"
        ));
        push_error(ctx, diags, arg_span(arg), err);
        return None;
    }
    let (cond, entities) = match crate::analysis::property::lower_condition(model, expr, method) {
        Ok(lowered) => lowered,
        Err(Ok(column)) => {
            let err = form(format!(
                "`.{method}(...)`: `{column}` is no column of an entity of this model"
            ));
            push_error(ctx, diags, arg_span(arg), err);
            return None;
        }
        Err(Err(err)) => {
            push_error(ctx, diags, arg_span(arg), err);
            return None;
        }
    };
    let [entity] = entities.as_slice() else {
        let err = form(format!(
            "each condition of `.{method}(...)` reads the rows of one entity, and `{text}` reads {}",
            entities.len()
        ));
        push_error(ctx, diags, arg_span(arg), err);
        return None;
    };
    Some(VariantTerm {
        entity: *entity,
        cond,
        text,
        site: Some(ctx.locate(arg_span(arg))),
    })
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

#[cfg(test)]
mod tests {
    use crate::analysis::build_model;
    use crate::model::{RefinesLow, SemanticModel};

    const DECLS: &str = "entity Order \"o\" {\n  id: Int @pk\n  status: Enum(a, b)\n}\nusecase Go \"g\"\nusecase Send \"s\"\n";

    fn read(block: &str) -> (SemanticModel, Vec<String>) {
        let (ast, errors) = rdra_ish_syntax::parse(&format!("{DECLS}{block}\n"));
        assert!(errors.is_empty(), "{errors:?}");
        let (model, diags) = build_model(&ast);
        let errors = (diags.iter())
            .filter(|d| !d.is_warning)
            .map(|d| d.error.to_string())
            .collect();
        (model, errors)
    }

    /// Each kind of name of this model resolves, the other model's names are kept as written,
    /// and `.stutter` maps to none.
    #[test]
    fn a_block_records_its_pairs() {
        let (model, errors) = read(
            "refines(\"h.rdra\").maps(Order, Ord).maps(Order.status, Ord.state).maps(Go, Place).stutter(Send)",
        );
        assert!(errors.is_empty(), "{errors:?}");
        let decl = model.refines.as_ref().expect("a block");
        assert_eq!(decl.path, "h.rdra");
        let pairs: Vec<(String, Option<String>)> = (decl.maps.iter())
            .map(|m| {
                let low = match &m.low {
                    RefinesLow::Entity(e) => model.entities[*e].id.clone(),
                    RefinesLow::Column(e, c) => format!("{}.{c}", model.entities[*e].id),
                    RefinesLow::UseCase(u) => model.use_cases[*u].id.clone(),
                };
                (low, m.high.as_ref().map(|h| h.text()))
            })
            .collect();
        let want: Vec<(String, Option<String>)> = [
            ("Order", Some("Ord")),
            ("Order.status", Some("Ord.state")),
            ("Go", Some("Place")),
            ("Send", None),
        ]
        .iter()
        .map(|(l, h)| (l.to_string(), h.map(str::to_string)))
        .collect();
        assert_eq!(pairs, want);
    }

    /// The block's forms are checked as it is read.
    #[test]
    fn a_malformed_block_is_an_error() {
        for (block, want) in [
            ("refines(Order)", "takes the path of the model"),
            (
                "refines(\"h.rdra\")\nrefines(\"g.rdra\")",
                "refines at most one other model",
            ),
            (
                "refines(\"h.rdra\").maps(Order)",
                "`.maps(...)` takes two names",
            ),
            (
                "refines(\"h.rdra\").maps(Order.status, Ord)",
                "maps to a column `Entity.column`",
            ),
            (
                "refines(\"h.rdra\").maps(Go, Ord.x)",
                "maps to an entity or a use case",
            ),
            ("refines(\"h.rdra\").stutter(Order)", "`Order` is not one"),
            (
                "refines(\"h.rdra\").stutter()",
                "takes at least one use case",
            ),
            (
                "refines(\"h.rdra\").maps(Nope, X)",
                "undefined symbol: Nope",
            ),
            (
                "refines(\"h.rdra\").maps(Order.nope, X.y)",
                "no column 'nope'",
            ),
            (
                "refines(\"h.rdra\").maps(Go, A).stutter(Go)",
                "'Go' is mapped twice",
            ),
            ("refines(\"h.rdra\").map(Go, A)", "unknown chain method"),
            (
                "refines(\"h.rdra\").variant(Order)",
                "takes conditions on the rows of an entity",
            ),
            (
                "refines(\"h.rdra\").variant()",
                "takes at least one condition",
            ),
            (
                "refines(\"h.rdra\").variant(Order.nope == a)",
                "`nope` is no column",
            ),
            (
                "refines(\"h.rdra\").variant(Order.status == a).variant(Order.status == b)",
                "a block takes one `.variant(...)`",
            ),
            (
                "refines(\"h.rdra\").invariant(Order)",
                "`.invariant(...)` of an invariant takes conditions on the rows of an entity",
            ),
            (
                "refines(\"h.rdra\").invariant()",
                "`.invariant(...)` takes at least one condition",
            ),
            (
                "refines(\"h.rdra\").invariant(Order.nope == a)",
                "`.invariant(...)`: `nope` is no column",
            ),
            (
                "refines(\"h.rdra\").when(Order.status == a)",
                "`.when(...)` follows an `.invariant(...)`",
            ),
            (
                "refines(\"h.rdra\").invariant(Order.status == a).when(Order.status == b).when(Order.status == c)",
                "`.when(...)` follows an `.invariant(...)`",
            ),
        ] {
            let (_, errors) = read(block);
            assert!(
                errors.iter().any(|e| e.contains(want)),
                "{block}: {errors:?} has no `{want}`"
            );
        }
    }
}
