//! `index(Entity, column, ...).where(...)`, `unique(Entity, column, ...).where(...)` and
//! `no_overlap(Entity, start, end).by(...).where(...)`, read after the foreign keys exist so they can name a key column (`customer_id`).

use crate::analysis::arg_resolve::resolve_arg;
use crate::analysis::constraint::collect_entity_conditions;
use crate::analysis::query::{arg_words, has_column, unknown_column};
use crate::analysis_diag::push_error;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use crate::predicate::Predicate;
use crate::SourceId;
use rdra_ish_syntax::ast::*;

pub(super) fn resolve_declared_indexes(
    model: &mut SemanticModel,
    items: &[(SourceId, Item)],
    diags: &mut Vec<Diagnostic>,
) {
    for (source_id, item) in items {
        let Item::Predicate(pred) = item else {
            continue;
        };
        let statement = match Predicate::parse(&pred.name) {
            Some(p @ (Predicate::Index | Predicate::Unique | Predicate::NoOverlap)) => p,
            _ => continue,
        };
        let ctx = DiagCtxt::new(*source_id);
        let Some((entity, columns)) = pred.args.split_first() else {
            continue;
        };
        // The predicate pass already reported what does not resolve, and a missing column.
        let resolved = resolve_arg(model, entity, &["entity"], ctx, &mut Vec::new());
        let Some(NodeRef::Entity(entity)) = resolved else {
            continue;
        };
        if statement == Predicate::NoOverlap {
            if let [start, end] = columns {
                let rule = build_no_overlap(model, pred, entity, [start, end], ctx, diags);
                model.no_overlaps.extend(rule);
            }
            continue;
        }
        if columns.is_empty() {
            continue;
        }
        let unique = statement == Predicate::Unique;
        if let Some(index) = build(model, pred, unique, entity, columns, ctx, diags) {
            model.declared_indexes.push(index);
        }
    }
}

fn build(
    model: &SemanticModel,
    pred: &PredicateCall,
    unique: bool,
    entity: EntityKey,
    args: &[PredicateArg],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<DeclaredIndex> {
    let e = &model.entities[entity];
    let reported = diags.len();
    let fail = |span: &Span, detail: String, diags: &mut Vec<Diagnostic>| {
        push_error(ctx, diags, span.clone(), RdraError::InvalidIndex { detail });
    };
    let name = pred.name.as_str();
    let mut columns: Vec<OrderKey> = Vec::new();
    for arg in args {
        let span = match arg {
            PredicateArg::Ref(q) => &q.span,
            _ => &pred.span,
        };
        let key = match arg_words(arg).as_deref() {
            Some([column]) => Some((column.clone(), false)),
            Some([column, dir]) if !unique && (dir == "desc" || dir == "asc") => {
                Some((column.clone(), dir == "desc"))
            }
            _ => None,
        };
        match key {
            Some((column, _)) if !has_column(e, &column) => {
                unknown_column(ctx, diags, e, &column, span);
            }
            Some((column, _)) if columns.iter().any(|k| k.column == column) => {
                fail(span, format!("`{name}(...)` names `{column}` twice"), diags);
            }
            Some((column, desc)) => columns.push(OrderKey { column, desc }),
            None if unique => fail(
                span,
                format!(
                    "`unique(...)` takes columns of `{}`, with no direction",
                    e.id
                ),
                diags,
            ),
            None => fail(
                span,
                format!(
                    "`index(...)` takes columns of `{}`, each as `column` or `column.desc`",
                    e.id
                ),
                diags,
            ),
        }
    }
    let filter = row_filter(model, pred, e, ctx, diags, |detail| {
        RdraError::InvalidIndex { detail }
    });
    // The annotation says the same, and stays the one way to write it.
    if diags.len() == reported && filter.is_empty() && !columns.iter().any(|k| k.desc) {
        let set: Vec<&str> = columns.iter().map(|k| k.column.as_str()).collect();
        fail(
            &pred.span,
            format!(
                "`{name}(...)` over every row{} is `@{name}({})` on `{}`",
                if unique { "" } else { ", ascending," },
                set.join(", "),
                e.id
            ),
            diags,
        );
    }
    (diags.len() == reported).then_some(DeclaredIndex {
        entity,
        unique,
        columns,
        filter,
        site: Some(ctx.locate(pred.span.clone())),
    })
}

/// The conditions of the one `.where(...)` a statement may have; empty without one, or when it
/// is reported.
fn row_filter(
    model: &SemanticModel,
    pred: &PredicateCall,
    e: &Entity,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
    error: fn(String) -> RdraError,
) -> Vec<EntityCondition> {
    let name = pred.name.as_str();
    let mut filter = Vec::new();
    for (i, call) in pred.chain.iter().filter(|c| c.name == "where").enumerate() {
        let mut fail = |detail: String| {
            push_error(ctx, diags, call.span.clone(), error(detail));
        };
        if i > 0 {
            fail(format!("`{name}(...)` takes one `.where(...)`"));
            continue;
        }
        if call.args.is_empty() {
            fail("`.where(...)` takes a comparison".to_string());
            continue;
        }
        filter = collect_entity_conditions(
            name,
            &model.variations,
            &e.columns,
            &e.id,
            &call.args,
            ctx,
            diags,
        )
        .unwrap_or_default();
        if EntityCondition::comparisons(&filter).any(|p| p.rhs == CmpRhs::Now) {
            let detail = "an index holds a row by its values, and `now` changes with none written: `.where(...)` cannot read it";
            push_error(ctx, diags, call.span.clone(), error(detail.to_string()));
        }
    }
    filter
}

fn build_no_overlap(
    model: &SemanticModel,
    pred: &PredicateCall,
    entity: EntityKey,
    bounds: [&PredicateArg; 2],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Option<NoOverlap> {
    let e = &model.entities[entity];
    let reported = diags.len();
    let fail = |span: &Span, detail: String, diags: &mut Vec<Diagnostic>| {
        let error = RdraError::InvalidNoOverlap { detail };
        push_error(ctx, diags, span.clone(), error);
    };
    let column = |arg: &PredicateArg, span: &Span, diags: &mut Vec<Diagnostic>| {
        let words = arg_words(arg);
        let Some([name]) = words.as_deref() else {
            let detail = format!("`no_overlap(...)` takes columns of `{}`", e.id);
            fail(span, detail, diags);
            return None;
        };
        let found = e.columns.iter().find(|c| c.name == *name);
        if found.is_none() {
            unknown_column(ctx, diags, e, name, span);
        }
        found
    };
    let [start, end] = bounds.map(|arg| column(arg, &pred.span, diags));
    if let (Some(start), Some(end)) = (start, end) {
        if start.name == end.name {
            let detail = format!("`{}` is both ends of the range", start.name);
            fail(&pred.span, detail, diags);
        } else if range_kind(start).is_none() || range_kind(start) != range_kind(end) {
            let detail = format!(
                "`{}` and `{}` are not two numbers, two dates, or two times",
                start.name, end.name
            );
            fail(&pred.span, detail, diags);
        }
    }
    let mut by: Vec<String> = Vec::new();
    for (i, call) in pred.chain.iter().filter(|c| c.name == "by").enumerate() {
        if i > 0 {
            let detail = "`no_overlap(...)` takes one `.by(...)`".to_string();
            fail(&call.span, detail, diags);
            continue;
        }
        if call.args.is_empty() {
            fail(&call.span, "`.by(...)` names a column".to_string(), diags);
        }
        for arg in &call.args {
            let Some(c) = column(arg, &call.span, diags) else {
                continue;
            };
            if by.contains(&c.name) || bounds_name(&[start, end], &c.name) {
                let detail = format!("`no_overlap(...)` names `{}` twice", c.name);
                fail(&call.span, detail, diags);
            }
            by.push(c.name.clone());
        }
    }
    let filter = row_filter(model, pred, e, ctx, diags, |detail| {
        RdraError::InvalidNoOverlap { detail }
    });
    if diags.len() != reported {
        return None;
    }
    Some(NoOverlap {
        entity,
        start: start?.name.clone(),
        end: end?.name.clone(),
        by,
        filter,
        site: Some(ctx.locate(pred.span.clone())),
    })
}

fn bounds_name(bounds: &[Option<&ModelColumn>], name: &str) -> bool {
    bounds.iter().flatten().any(|c| c.name == name)
}

/// Column types whose values bound one range together: `Money` and `Decimal` are both numbers
/// with a fraction. A time with a zone and one without do not compare without the session's
/// zone, which no index may read.
fn range_kind(c: &ModelColumn) -> Option<u8> {
    match c.col_type {
        ColumnType::Int => Some(0),
        ColumnType::Money | ColumnType::Decimal => Some(1),
        ColumnType::Date => Some(2),
        ColumnType::DateTime if c.detail.time_zone == Some(false) => Some(3),
        ColumnType::DateTime => Some(4),
        _ => None,
    }
}
