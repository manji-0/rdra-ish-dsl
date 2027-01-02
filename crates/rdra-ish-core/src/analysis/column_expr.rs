//! `@check(expr)` and `@derived(expr)`: resolved against the columns of their own entity.

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use rdra_ish_syntax::ast::*;

use slotmap::SlotMap;

use super::comparison::{resolve_comparison, type_category};

type Variations = SlotMap<VariationKey, Variation>;

/// Fills `check_constraints` and `derived_expr` once every column of `inst` exists.
pub(super) fn resolve_column_exprs(
    variations: &Variations,
    inst: &InstanceDecl,
    columns: &mut [ModelColumn],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, col) in inst.columns.iter().enumerate() {
        let derived = col
            .annotations
            .iter()
            .any(|a| matches!(a, Annotation::Derived(_)));
        let mut checks = Vec::new();
        let mut derived_expr = None;
        for ann in &col.annotations {
            let refuse = match ann {
                Annotation::Check(_) => Some("@check"),
                Annotation::Range { .. } => Some("@range"),
                Annotation::Format(_) => Some("@format"),
                Annotation::Default { .. } | Annotation::DefaultCall(_) => Some("@default"),
                Annotation::Generated(_) => Some("@generated"),
                Annotation::OnUpdate(_) => Some("@on_update"),
                Annotation::Version => Some("@version"),
                Annotation::Pk | Annotation::PkComposite(_) => Some("@pk"),
                Annotation::Unique | Annotation::UniqueComposite(_) => Some("@unique"),
                _ => None,
            };
            if let (true, Some(annotation)) = (derived, refuse) {
                push_error(
                    ctx,
                    diags,
                    col.span.clone(),
                    RdraError::DerivedColumnAnnotation {
                        entity: inst.id.clone(),
                        column: col.name.clone(),
                        annotation: annotation.to_string(),
                    },
                );
                continue;
            }
            match ann {
                Annotation::Check(ColumnExpr::Logical(expr)) => {
                    if let Some(expr) =
                        resolve_logical(variations, columns, &inst.id, expr, ctx, diags)
                    {
                        checks.push(ColumnCheck {
                            expr,
                            site: Some(ctx.locate(col.span.clone())),
                        });
                    }
                }
                Annotation::Check(ColumnExpr::Arith(arith)) => push_error(
                    ctx,
                    diags,
                    arith.span.clone(),
                    RdraError::ArithNotInCheck {
                        entity: inst.id.clone(),
                        column: col.name.clone(),
                    },
                ),
                Annotation::Derived(expr) => {
                    derived_expr = resolve_derived(
                        variations,
                        columns,
                        inst,
                        col,
                        &columns[i],
                        expr,
                        ctx,
                        diags,
                    );
                }
                _ => {}
            }
        }
        columns[i].check_constraints = checks;
        columns[i].derived_expr = derived_expr;
    }
    check_derived_reads(inst, columns, ctx, diags);
}

/// The most comparisons a `@derived` expression that reads another derived column may hold
/// once every derived column it reads is substituted, each substituted comparison counted as
/// well. The lifecycle builds that substitution recursively, one nesting level of the
/// predicate per derived column passed through, and a chain of one-comparison links
/// overflowed a debug build's 2 MiB worker-thread stack between 550 and 700 links (a
/// three-comparison link near 350). The count also bounds the substitution's size, which
/// doubles per link when an expression reads one derived column twice, or reads it through
/// a comparison the lifecycle expands twice (`d == null`).
const DERIVED_CHAIN_LIMIT: u64 = 64;

/// The columns `col`'s `@derived` expression reads, one per mention.
fn derived_operands(col: &ModelColumn) -> Vec<&str> {
    match &col.derived_expr {
        Some(DerivedExpr::Logical(expr)) => expr
            .comparisons()
            .into_iter()
            .flat_map(|prop| {
                let rhs = match &prop.rhs {
                    CmpRhs::Column(c) => Some(c.as_str()),
                    _ => None,
                };
                std::iter::once(prop.lhs_column.as_str()).chain(rhs)
            })
            .collect(),
        Some(expr) => expr.operands().unwrap_or_default(),
        None => Vec::new(),
    }
}

/// A cycle among the `@derived` columns of `inst` is `DerivedColumnCycle`, reported once per
/// cycle from its first column in declaration order. An acyclic chain whose substitution
/// exceeds `DERIVED_CHAIN_LIMIT` is `DerivedChainTooLarge`, on the first column of the chain
/// over it. An expression resolves against its own entity only, so no cycle crosses
/// entities. The walk keeps its own stack, so a long chain cannot overflow it.
fn check_derived_reads(
    inst: &InstanceDecl,
    columns: &[ModelColumn],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let index = |name: &str| columns.iter().position(|c| c.name == name);
    let reads: Vec<Vec<usize>> = columns
        .iter()
        .map(|col| {
            derived_operands(col)
                .into_iter()
                .filter_map(index)
                .filter(|&j| columns[j].derived_expr.is_some())
                .fold(Vec::new(), |mut reads, j| {
                    if !reads.contains(&j) {
                        reads.push(j);
                    }
                    reads
                })
        })
        .collect();
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        New,
        Open,
        Done,
    }
    let mut mark = vec![Mark::New; columns.len()];
    let mut size = vec![0u64; columns.len()];
    for root in 0..columns.len() {
        if mark[root] != Mark::New || columns[root].derived_expr.is_none() {
            continue;
        }
        // (column, next read to visit): the open path from `root`.
        let mut path = vec![(root, 0usize)];
        mark[root] = Mark::Open;
        while let Some(&mut (i, ref mut next)) = path.last_mut() {
            if let Some(&j) = reads[i].get(*next) {
                *next += 1;
                match mark[j] {
                    Mark::New => {
                        mark[j] = Mark::Open;
                        path.push((j, 0));
                    }
                    Mark::Open => {
                        let from = path.iter().position(|&(k, _)| k == j).unwrap_or(0);
                        report_cycle(inst, columns, &path[from..], ctx, diags);
                    }
                    Mark::Done => {}
                }
                continue;
            }
            path.pop();
            mark[i] = Mark::Done;
            size[i] = substituted_size(columns, &columns[i], &size, index);
            let over = |k: usize| size[k] > DERIVED_CHAIN_LIMIT;
            if !reads[i].is_empty() && over(i) && !reads[i].iter().any(|&k| over(k)) {
                push_error(
                    ctx,
                    diags,
                    inst.columns[i].span.clone(),
                    RdraError::DerivedChainTooLarge {
                        entity: inst.id.clone(),
                        column: columns[i].name.clone(),
                        size: size[i],
                        limit: DERIVED_CHAIN_LIMIT,
                    },
                );
            }
        }
    }
}

/// The comparisons of `col`'s logical `@derived` expression, each derived column it reads
/// replaced by its own count as many times as the lifecycle builds it there, and at least
/// once: what the lifecycle builds when a predicate reads `col`. A comparison of a logical
/// derived column with values is read through its expression once or twice
/// (`DerivedReading::most_reads`: once for `d == true`, twice for `d == null`,
/// `d == present` or `d in (true, false)`), so a chain of those doubles per link. One that
/// is constant (`d in (true, false, null)`) reads it no time, but counts once, so the limit
/// still bounds the chain's length. A column on a cycle counts what is known of it so far;
/// the cycle is reported anyway.
fn substituted_size(
    columns: &[ModelColumn],
    col: &ModelColumn,
    size: &[u64],
    index: impl Fn(&str) -> Option<usize>,
) -> u64 {
    let Some(DerivedExpr::Logical(expr)) = &col.derived_expr else {
        return 0;
    };
    expr.comparisons()
        .into_iter()
        .map(|prop| {
            let rhs = match &prop.rhs {
                CmpRhs::Column(c) => Some(c.as_str()),
                _ => None,
            };
            let reads = |j: usize| match (&columns[j].derived_expr, prop.derived_outcomes()) {
                (Some(DerivedExpr::Logical(_)), Some(outcomes)) => {
                    DerivedReading::most_reads(outcomes).max(1)
                }
                _ => 1,
            };
            std::iter::once(prop.lhs_column.as_str())
                .chain(rhs)
                .filter_map(&index)
                .fold(1u64, |n, j| {
                    n.saturating_add(reads(j).saturating_mul(size[j]))
                })
        })
        .fold(0u64, u64::saturating_add)
}

/// `DerivedColumnCycle` for the open path `cycle`, rotated to start at its first column.
fn report_cycle(
    inst: &InstanceDecl,
    columns: &[ModelColumn],
    cycle: &[(usize, usize)],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let mut order: Vec<usize> = cycle.iter().map(|&(k, _)| k).collect();
    let first = (0..order.len()).min_by_key(|&p| order[p]).unwrap_or(0);
    order.rotate_left(first);
    let names: Vec<&str> = order
        .iter()
        .chain(order.first())
        .map(|&k| columns[k].name.as_str())
        .collect();
    push_error(
        ctx,
        diags,
        inst.columns[order[0]].span.clone(),
        RdraError::DerivedColumnCycle {
            entity: inst.id.clone(),
            cycle: names.join(" -> "),
        },
    );
}

fn resolve_logical(
    variations: &Variations,
    columns: &[ModelColumn],
    entity: &str,
    expr: &Expr,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<CheckExpr> {
    let mut go = |e: &Expr| resolve_logical(variations, columns, entity, e, ctx, diags);
    Some(match expr {
        Expr::Cmp(cmp) => CheckExpr::Cmp(resolve_comparison(
            variations, columns, entity, cmp, ctx, diags,
        )?),
        Expr::Not(inner) => CheckExpr::Not(Box::new(go(inner)?)),
        Expr::And(a, b) => {
            let (a, b) = (go(a), go(b));
            CheckExpr::And(Box::new(a?), Box::new(b?))
        }
        Expr::Or(a, b) => {
            let (a, b) = (go(a), go(b));
            CheckExpr::Or(Box::new(a?), Box::new(b?))
        }
        Expr::Mark(_) => unreachable!("the parser reads a mark only as a rule's argument"),
    })
}

#[allow(clippy::too_many_arguments)]
fn resolve_derived(
    variations: &Variations,
    columns: &[ModelColumn],
    inst: &InstanceDecl,
    col: &Column,
    target: &ModelColumn,
    expr: &ColumnExpr,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<DerivedExpr> {
    let (kind, fits) = match expr {
        ColumnExpr::Logical(_) => ("a condition", matches!(target.col_type, ColumnType::Bool)),
        ColumnExpr::Arith(Arith {
            rhs: Operand::Duration(_),
            ..
        }) => ("a date", type_category(&target.col_type) == "temporal"),
        ColumnExpr::Arith(_) => ("arithmetic", type_category(&target.col_type) == "numeric"),
    };
    if !fits {
        push_error(
            ctx,
            diags,
            col.span.clone(),
            RdraError::DerivedTypeMismatch {
                entity: inst.id.clone(),
                column: col.name.clone(),
                kind: kind.to_string(),
                col_type: format!("{:?}", target.col_type),
            },
        );
        return None;
    }
    match expr {
        ColumnExpr::Logical(e) => {
            resolve_logical(variations, columns, &inst.id, e, ctx, diags).map(DerivedExpr::Logical)
        }
        ColumnExpr::Arith(
            arith @ Arith {
                rhs: Operand::Duration(lit),
                ..
            },
        ) => {
            let moved = moved_date(columns, target, arith, lit);
            let refuse = |reason: Option<String>| {
                // The parser reports a unit it does not know.
                let Some(reason) = reason else { return };
                let err = RdraError::DerivedDateUnsupported {
                    entity: inst.id.clone(),
                    column: col.name.clone(),
                    reason,
                };
                push_error(ctx, diags, arith.span.clone(), err);
            };
            moved.map_err(refuse).ok().map(DerivedExpr::Moved)
        }
        ColumnExpr::Arith(arith) => {
            let mut operand = |o: &Operand| match o {
                Operand::IntLit(s) => match s.parse::<i64>() {
                    Ok(n) => Some(ArithOperand::Int(n)),
                    Err(_) => {
                        push_error(
                            ctx,
                            diags,
                            arith.span.clone(),
                            RdraError::ComparisonInvalidIntLit { lit: s.clone() },
                        );
                        None
                    }
                },
                Operand::Column(name) => {
                    let Some(c) = columns.iter().find(|c| &c.name == name) else {
                        push_error(
                            ctx,
                            diags,
                            arith.span.clone(),
                            RdraError::UnknownColumn {
                                entity: inst.id.clone(),
                                col: name.clone(),
                            },
                        );
                        return None;
                    };
                    if type_category(&c.col_type) != "numeric" {
                        push_error(
                            ctx,
                            diags,
                            arith.span.clone(),
                            RdraError::ArithTypeMismatch {
                                entity: inst.id.clone(),
                                column: col.name.clone(),
                                operand: name.clone(),
                                operand_type: format!("{:?}", c.col_type),
                            },
                        );
                        return None;
                    }
                    Some(ArithOperand::Column(name.clone()))
                }
                // The parser admits only a column or an integer.
                Operand::QualifiedColumn(_)
                | Operand::Given(_)
                | Operand::Now
                | Operand::Values(_)
                | Operand::Duration(_)
                | Operand::Tally(_) => None,
            };
            let (lhs, rhs) = (operand(&arith.lhs), operand(&arith.rhs));
            Some(DerivedExpr::Arith(ArithExpr {
                lhs: lhs?,
                op: arith.op,
                rhs: rhs?,
            }))
        }
    }
}

/// `column + days(30)` as the date it gives `target`, or why it gives none; `Err(None)` for what
/// the parser reports.
fn moved_date(
    columns: &[ModelColumn],
    target: &ModelColumn,
    arith: &Arith,
    lit: &DurationLit,
) -> Result<MovedDate, Option<String>> {
    let shift = Duration::read(lit, arith.op == ArithOp::Sub, &target.col_type)?;
    if arith.op == ArithOp::Mul {
        return Err(Some("a date takes `+` or `-` a length of time".to_string()));
    }
    let Operand::Column(name) = &arith.lhs else {
        let reason = "a length of time is added to a date column";
        return Err(Some(reason.to_string()));
    };
    let Some(base) = columns.iter().find(|c| &c.name == name) else {
        return Err(Some(format!("the entity has no column `{name}`")));
    };
    if base.col_type != target.col_type {
        return Err(Some(format!(
            "`{name}` is {:?} and the column is {:?}: a date moves within one type",
            base.col_type, target.col_type
        )));
    }
    Ok(MovedDate {
        column: name.clone(),
        shift,
    })
}

/// A `sets` or a `chooses` naming a derived column: its value follows from its expression.
/// `transitions` drive an Enum column, which no `@derived` derives.
pub(super) fn reject_derived_writes(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    let sets = model
        .column_effects
        .iter()
        .map(|ce| (ce.entity, &ce.column, ce.origin, &ce.site));
    let choices = model
        .column_choices
        .iter()
        .map(|c| (c.entity, &c.column, c.origin, &c.site));
    for (entity, column, origin, site) in sets.chain(choices) {
        let derived = model.entities[entity]
            .columns
            .iter()
            .any(|c| c.name == *column && c.derived_expr.is_some());
        if !derived {
            continue;
        }
        let err = RdraError::DerivedColumnWritten {
            entity: model.entities[entity].id.clone(),
            column: column.clone(),
            usecase: model.use_cases[origin].id.clone(),
        };
        diags.push(match site {
            Some(site) => Diagnostic::error_at(err, site.clone()),
            None => Diagnostic::error(err),
        });
    }
}
