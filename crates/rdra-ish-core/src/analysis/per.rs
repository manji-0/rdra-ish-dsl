//! `entity X "…" @per(Parent) { … }` (#689): each `Parent` row has one `X` row from the start,
//! joined 1:1, which use cases move out of an initial status `none` by `transitions`.
//!
//! The sugar is expanded on the items, before anything reads them, into the explicit encoding
//! the language already has, so the transition system is the explicit model's
//! (docs/theory/semantics.md, "Entities per parent"):
//!
//! - the column `status` gets the value `none "Not issued"` in front of its declared values and
//!   `@default(none)`; an entity that declares no `status` gets
//!   `status: Enum(none "Not issued", issued "Issued") @default(none)`;
//! - `relate(X, Parent, 1:1)` is added right after the declaration, in its file.
//!
//! No `creates` or `deletes` of `X` is allowed, so `X` is pre-existing and D4 starts slot `i`
//! of `X` present, at `status == none`, under parent slot `i` (Identity). `check` rejects what
//! would break that (`Deep.per_one_child` proves the rest): a `creates`, `deletes`, `links`,
//! `relinks` or `unlinks` of `X` on the key, an `updates` of `X`, written or implied by
//! `transitions`, `sets`, `chooses`, `drives`, `links` or an invoked API, in the step of a
//! `creates` of a parent of it or a step before (D8 moves the row to the created parent), a `relate` between `X` and the parent beside
//! the implied one, a declared `status` that is no Enum, lists `none`, or has `@default` or
//! `@null`, and `@per` of itself or in a cycle.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use rdra_ish_syntax::ast::*;

use crate::analysis_diag::push_error;
use crate::diagnostics::*;
use crate::location::{DiagCtxt, LocatedSpan, SourceId};
use crate::model::*;
use crate::tx::{infer_usecase_transactions, TxGroup, WriteKind};

/// The status column `@per` gives its entity, and the value it starts at.
pub const PER_COLUMN: &str = "status";
pub const PER_START: &str = "none";
const PER_START_LABEL: &str = "Not issued";
/// The second value of the status of an entity that declares none.
const PER_ISSUED: (&str, &str) = ("issued", "Issued");

/// One `@per(Parent)` as written: the entity, its file, and the parent reference.
#[derive(Clone, Debug)]
pub(crate) struct PerSite {
    pub source_id: SourceId,
    pub entity: String,
    pub parent: QRef,
}

/// `items` with every `@per` expanded, and the sites expanded.
pub(crate) fn expand<'a>(
    items: &'a [(SourceId, Item)],
    diags: &mut Vec<Diagnostic>,
) -> (Cow<'a, [(SourceId, Item)]>, Vec<PerSite>) {
    let pers: BTreeMap<&str, &str> = (items.iter())
        .filter_map(|(_, item)| match item {
            Item::Instance(i) => Some((i.id.as_str(), i.per.as_ref()?.parts.last()?.as_str())),
            _ => None,
        })
        .collect();
    if pers.is_empty() {
        return (Cow::Borrowed(items), Vec::new());
    }
    // Each user `relate`'s two entity names, unordered, with where it is.
    let relates: Vec<(BTreeSet<&str>, SourceId, &PredicateCall)> = (items.iter())
        .filter_map(|(source, item)| match item {
            Item::Predicate(p) if p.name == "relate" => {
                let name = |i: usize| match p.args.get(i) {
                    Some(PredicateArg::Ref(q)) => q.parts.last().map(String::as_str),
                    _ => None,
                };
                Some(([name(0)?, name(1)?].into(), *source, p))
            }
            _ => None,
        })
        .collect();
    let mut out = Vec::with_capacity(items.len() + pers.len());
    let mut sites = Vec::new();
    for (source, item) in items {
        let Item::Instance(decl) = item else {
            out.push((*source, item.clone()));
            continue;
        };
        let Some(parent) = &decl.per else {
            out.push((*source, item.clone()));
            continue;
        };
        let ctx = DiagCtxt::new(*source);
        let parent_id = parent.parts.last().cloned().unwrap_or_default();
        let mut decl = decl.clone();
        if let Err((reason, hint)) = add_status(&mut decl) {
            let err = RdraError::PerStatusColumn {
                entity: decl.id.clone(),
                parent: parent_id.clone(),
                reason,
                hint,
            };
            push_error(ctx, diags, parent.span.clone(), err);
        }
        out.push((*source, Item::Instance(decl.clone())));
        if let Some(cycle) = cycle(&pers, &decl.id) {
            let err = if cycle.len() == 1 {
                RdraError::PerOfItself {
                    entity: decl.id.clone(),
                }
            } else {
                RdraError::PerCycle {
                    entities: cycle.join(" -> "),
                }
            };
            push_error(ctx, diags, parent.span.clone(), err);
            continue;
        }
        let pair: BTreeSet<&str> = [decl.id.as_str(), parent_id.as_str()].into();
        if let Some((_, at, user)) = relates.iter().find(|(names, _, _)| *names == pair) {
            let arg = |i: usize| match &user.args[i] {
                PredicateArg::Ref(q) => q.parts.join("."),
                _ => String::new(),
            };
            let err = RdraError::PerRelateRepeated {
                entity: decl.id.clone(),
                other: parent_id.clone(),
                child: arg(0),
                parent: arg(1),
            };
            push_error(DiagCtxt::new(*at), diags, user.span.clone(), err);
            continue;
        }
        out.push((*source, Item::Predicate(implied_relate(&decl.id, parent))));
        sites.push(PerSite {
            source_id: *source,
            entity: decl.id.clone(),
            parent: parent.clone(),
        });
    }
    (Cow::Owned(out), sites)
}

/// The `@per` chain from `start` back to `start`, if it closes: `[start]` for `@per` of
/// itself, `[start, B, …]` otherwise. A chain that ends, or closes without `start`, is none.
fn cycle<'a>(pers: &BTreeMap<&'a str, &'a str>, start: &'a str) -> Option<Vec<&'a str>> {
    let mut chain = vec![start];
    let mut at = start;
    while let Some(&next) = pers.get(at) {
        if next == start {
            return Some(chain);
        }
        if chain.contains(&next) {
            return None;
        }
        chain.push(next);
        at = next;
    }
    None
}

/// `relate(<entity>, <parent>, 1:1)`, written where `@per(<parent>)` is.
fn implied_relate(entity: &str, parent: &QRef) -> PredicateCall {
    let span = parent.span.clone();
    PredicateCall {
        name: "relate".to_string(),
        args: vec![
            PredicateArg::Ref(QRef {
                kind_qualifier: None,
                parts: vec![entity.to_string()],
                span: span.clone(),
            }),
            PredicateArg::Ref(parent.clone()),
            PredicateArg::Card("1:1".to_string()),
        ],
        chain: Vec::new(),
        span,
    }
}

/// Gives `decl` its `@per` status: `none` first and the default. Errs with the reason and a
/// hint on a declared `status` that cannot take it.
fn add_status(decl: &mut InstanceDecl) -> Result<(), (String, String)> {
    let start = EnumValue {
        value: PER_START.to_string(),
        label: Some(PER_START_LABEL.to_string()),
    };
    let default = Annotation::Default {
        value: PER_START.to_string(),
        quoted: false,
    };
    let span = (decl.per.as_ref()).map_or(decl.span.clone(), |p| p.span.clone());
    let Some(column) = decl.columns.iter_mut().find(|c| c.name == PER_COLUMN) else {
        let issued = EnumValue {
            value: PER_ISSUED.0.to_string(),
            label: Some(PER_ISSUED.1.to_string()),
        };
        decl.columns.push(Column {
            name: PER_COLUMN.to_string(),
            col_type: ColType::Enum(vec![start, issued]),
            type_args: Vec::new(),
            annotations: vec![default],
            span,
        });
        return Ok(());
    };
    let ColType::Enum(values) = &mut column.col_type else {
        return Err((
            format!("its column `{PER_COLUMN}` is no Enum"),
            format!("declare `{PER_COLUMN}: Enum(...)` with the values after `{PER_START}`, or rename the column"),
        ));
    };
    if values.iter().any(|v| v.value == PER_START) {
        return Err((
            format!("its `{PER_COLUMN}` lists `{PER_START}`, the value @per adds"),
            format!("drop `{PER_START}` from the list; @per puts it first"),
        ));
    }
    let fixed = column.annotations.iter().any(|a| {
        matches!(
            a,
            Annotation::Default { .. } | Annotation::DefaultCall(_) | Annotation::Null
        )
    });
    if fixed {
        return Err((
            format!("its `{PER_COLUMN}` has `@default` or `@null`"),
            format!("drop it; a @per row starts at `{PER_START}`"),
        ));
    }
    values.insert(0, start);
    column.annotations.insert(0, default);
    Ok(())
}

/// The checks on the built model: no `creates` or `deletes` of a `@per` entity, no `links` on
/// its key, and no write of it, explicit or implied, beside a create of a parent of it that
/// moves it. Records each expanded key in `model.per_keys`.
pub(crate) fn check(model: &mut SemanticModel, sites: &[PerSite], diags: &mut Vec<Diagnostic>) {
    if sites.is_empty() {
        return;
    }
    let txs = infer_usecase_transactions(model);
    for site in sites {
        let Some((fk, key)) = model.foreign_keys().find(|(_, fk)| {
            fk.site
                .as_ref()
                .is_some_and(|s| s.source_id == site.source_id && s.span == site.parent.span)
                && model.entities[fk.child].id == site.entity
        }) else {
            // The relate did not resolve; it reported why.
            continue;
        };
        let (entity, parent) = (key.child, key.parent);
        model.per_keys.push(PerKey { entity, parent, fk });
        for rel in &model.relations {
            let verb = match rel.kind {
                RelKind::Creates => "creates",
                RelKind::Deletes => "deletes",
                _ => continue,
            };
            if rel.to != NodeRef::Entity(entity) {
                continue;
            }
            let Some(at) = &rel.site else { continue };
            let err = RdraError::PerEntityWritten {
                verb: verb.to_string(),
                writer: node_id(model, &rel.from),
                entity: model.entities[entity].id.clone(),
                parent: model.entities[parent].id.clone(),
            };
            push_error(DiagCtxt::new(at.source_id), diags, at.span.clone(), err);
        }
        // `links`, `relinks` and `unlinks` move a row's owner on the `@per` key.
        for link in model.links.iter().filter(|l| l.key == Some(fk)) {
            let Some(at) = &link.site else { continue };
            let err = RdraError::PerEntityWritten {
                verb: link.kind.name().to_string(),
                writer: model.use_cases[link.origin].id.clone(),
                entity: model.entities[entity].id.clone(),
                parent: model.entities[parent].id.clone(),
            };
            push_error(DiagCtxt::new(at.source_id), diags, at.span.clone(), err);
        }
        // An update of the row beside a create of a parent of it moves the row to the created
        // parent (D8): `Deep.PerKey.noMove`.
        let parents: Vec<EntityKey> = (model.foreign_keys())
            .filter(|(_, k)| k.child == entity)
            .map(|(_, k)| k.parent)
            .collect();
        let mut reported: Vec<NodeRef> = Vec::new();
        for rel in (model.relations.iter()).filter(|r| r.kind == RelKind::Updates) {
            if rel.to != NodeRef::Entity(entity) {
                continue;
            }
            let created = model.relations.iter().find(|c| {
                c.kind == RelKind::Creates
                    && c.from == rel.from
                    && matches!(c.to, NodeRef::Entity(p) if parents.contains(&p))
            });
            let (Some(created), Some(at)) = (created, &rel.site) else {
                continue;
            };
            let NodeRef::Entity(created) = created.to else {
                continue;
            };
            let err = RdraError::PerEntityMoved {
                writer: node_id(model, &rel.from),
                entity: model.entities[entity].id.clone(),
                created: model.entities[created].id.clone(),
            };
            push_error(DiagCtxt::new(at.source_id), diags, at.span.clone(), err);
            reported.push(rel.from.clone());
        }
        // The same move by an update the use case's steps imply: `transitions`, `sets`,
        // `chooses`, `drives`, a `links` on another key, or an invoked API's `updates`. The
        // build binds the row's owner to a created parent when the step that creates the
        // parent writes the row, or reads it as the row an earlier step of the run wrote
        // (`owner_bindings`), so a write in the step of a create of a parent, or in a step
        // before it, moves the row. A create in an earlier step only guards the owner.
        for utx in &txs {
            let uc = utx.usecase;
            let steps: Vec<&TxGroup> = utx.groups().collect();
            let Some((step, write)) = (steps.iter().enumerate()).find_map(|(i, g)| {
                (g.ordered_writes.iter())
                    .find(|w| w.entity == entity)
                    .map(|w| (i, w))
            }) else {
                continue;
            };
            let writer = write.via_api.map_or(NodeRef::UseCase(uc), NodeRef::Api);
            if reported.contains(&writer) || reported.contains(&NodeRef::UseCase(uc)) {
                continue;
            }
            let created = steps[step..].iter().find_map(|g| {
                g.ordered_writes.iter().find_map(|w| {
                    (w.kind == WriteKind::Creates && parents.contains(&w.entity))
                        .then_some(w.entity)
                })
            });
            let (Some(created), Some(at)) = (created, write_site(model, uc, &writer, entity))
            else {
                continue;
            };
            let err = RdraError::PerEntityMoved {
                writer: model.use_cases[uc].id.clone(),
                entity: model.entities[entity].id.clone(),
                created: model.entities[created].id.clone(),
            };
            push_error(DiagCtxt::new(at.source_id), diags, at.span.clone(), err);
        }
    }
}

/// The statement by which `writer` (the use case `uc`, or an API it invokes) writes `entity`:
/// its `updates`, else the first `transitions`, `sets`, `chooses`, `drives` or `links` of `uc`
/// on it.
fn write_site<'a>(
    model: &'a SemanticModel,
    uc: UseCaseKey,
    writer: &NodeRef,
    entity: EntityKey,
) -> Option<&'a LocatedSpan> {
    let updates = (model.relations.iter())
        .filter(|r| r.kind == RelKind::Updates && r.from == *writer)
        .find(|r| r.to == NodeRef::Entity(entity))
        .and_then(|r| r.site.as_ref());
    let transitions = (model.state_transitions.iter())
        .filter(|t| t.usecase == uc && t.entity == entity)
        .filter_map(|t| t.site.as_ref());
    let sets = (model.column_effects.iter())
        .filter(|e| e.origin == uc && e.entity == entity)
        .filter_map(|e| e.site.as_ref());
    let chooses = (model.column_choices.iter())
        .filter(|c| c.origin == uc && c.entity == entity)
        .filter_map(|c| c.site.as_ref());
    let drives = (model.proposition_effects.iter())
        .filter(|e| e.origin == uc && e.entity == entity)
        .filter_map(|e| e.site.as_ref());
    let links = (model.links.iter())
        .filter(|l| l.origin == uc && l.child == entity)
        .filter_map(|l| l.site.as_ref());
    let mut implied: Vec<&LocatedSpan> = (transitions.chain(sets).chain(chooses))
        .chain(drives)
        .chain(links)
        .collect();
    implied.sort_by_key(|s| (s.source_id, s.span.start));
    updates.or(implied.first().copied())
}

fn node_id(model: &SemanticModel, node: &NodeRef) -> String {
    match node {
        NodeRef::UseCase(k) => model.use_cases[*k].id.clone(),
        NodeRef::Api(k) => model.apis[*k].id.clone(),
        other => other.kind_tag().to_string(),
    }
}
