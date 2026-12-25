//! `index(Entity, column, ...).where(...)` and `unique(Entity, column, ...).where(...)`, read
//! after the foreign keys exist so they can name a key column (`customer_id`).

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
        let unique = match Predicate::parse(&pred.name) {
            Some(Predicate::Index) => false,
            Some(Predicate::Unique) => true,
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
        if columns.is_empty() {
            continue;
        }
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
    let mut filter = Vec::new();
    for (i, call) in pred.chain.iter().filter(|c| c.name == "where").enumerate() {
        if i > 0 {
            let detail = format!("`{name}(...)` takes one `.where(...)`");
            fail(&call.span, detail, diags);
        } else if call.args.is_empty() {
            let detail = "`.where(...)` takes a comparison".to_string();
            fail(&call.span, detail, diags);
        } else {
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
                let detail = "an index holds a row by its values, and `now` changes with none written: `.where(...)` cannot read it".to_string();
                fail(&call.span, detail, diags);
            }
        }
    }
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
