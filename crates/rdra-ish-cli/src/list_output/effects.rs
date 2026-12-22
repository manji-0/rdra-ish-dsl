//! `list --kind effect`: everything a use case writes, one row per declared effect.

use anyhow::Result;
use rdra_ish_core::analysis::condition_body_display;
use rdra_ish_core::model::{
    ConditionKey, EntityKey, LinkKind, NodeRef, RelKind, SetValue, UseCaseKey,
};
use rdra_ish_core::rules::by_display;
use rdra_ish_core::{LocatedSpan, ResolvedProgram, SemanticModel};

use crate::cli::ListFormat;

use super::render::{format_rows, site_cell};

struct Effect<'m> {
    usecase: Option<UseCaseKey>,
    op: &'static str,
    entity: EntityKey,
    column: String,
    from: String,
    to: String,
    via: String,
    guard: Option<ConditionKey>,
    site: Option<&'m LocatedSpan>,
}

impl<'m> Effect<'m> {
    fn new(
        usecase: Option<UseCaseKey>,
        op: &'static str,
        entity: EntityKey,
        site: Option<&'m LocatedSpan>,
    ) -> Self {
        Effect {
            usecase,
            op,
            entity,
            column: String::new(),
            from: String::new(),
            to: String::new(),
            via: String::new(),
            guard: None,
            site,
        }
    }
}

/// One row per write the model declares, in declaration order. `op` is `create`, `update` or
/// `delete` (the CRUD relations), `set`, `transition`, `choose`, `drive`, `link`, `relink` or
/// `unlink`. `from` and `to` are value ids, not labels. A CRUD relation declared on an API has
/// one row per use case that invokes it, with the API in `via` (`usecase` is empty when none
/// does). `condition` is the body of the `.when(Cond)` of the declaration, as `list --kind
/// condition` prints it; guards `applies_to` puts on the use case are not repeated here.
pub(crate) fn format_effects(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let mut effects: Vec<Effect> = Vec::new();

    for rel in &model.relations {
        let op = match rel.kind {
            RelKind::Creates => "create",
            RelKind::Updates => "update",
            RelKind::Deletes => "delete",
            _ => continue,
        };
        let NodeRef::Entity(entity) = rel.to else {
            continue;
        };
        let site = rel.site.as_ref();
        match rel.from {
            NodeRef::UseCase(uc) => effects.push(Effect::new(Some(uc), op, entity, site)),
            NodeRef::Api(api) => {
                let mut invokers: Vec<Option<UseCaseKey>> = Vec::new();
                for invoke in &model.relations {
                    if let (RelKind::Invokes, NodeRef::UseCase(uc)) = (&invoke.kind, &invoke.from) {
                        if invoke.to == rel.from && !invokers.contains(&Some(*uc)) {
                            invokers.push(Some(*uc));
                        }
                    }
                }
                if invokers.is_empty() {
                    invokers.push(None);
                }
                effects.extend(invokers.into_iter().map(|uc| Effect {
                    via: model.apis[api].id.clone(),
                    ..Effect::new(uc, op, entity, site)
                }));
            }
            _ => {}
        }
    }

    for e in &model.column_effects {
        let to = match &e.value {
            SetValue::Value(value) => value.literal(),
            SetValue::Copy(source) => format!(
                "{}.{}{}",
                model.entities[source.entity].id,
                source.column,
                by_display(&e.by)
            ),
            SetValue::Add(k) => format!(
                "{}.{}{}",
                model.entities[e.entity].id,
                e.column,
                SetValue::offset_text(*k)
            ),
        };
        effects.push(Effect {
            column: e.column.clone(),
            to,
            guard: e.guard,
            ..Effect::new(Some(e.origin), "set", e.entity, e.site.as_ref())
        });
    }

    for t in &model.state_transitions {
        effects.push(Effect {
            column: t.column.clone(),
            from: t.from.clone(),
            to: t.to.clone(),
            guard: t.guard,
            ..Effect::new(Some(t.usecase), "transition", t.entity, t.site.as_ref())
        });
    }

    for c in &model.column_choices {
        let choose = |to: &str, guard, site| Effect {
            column: c.column.clone(),
            to: to.to_string(),
            guard,
            ..Effect::new(Some(c.origin), "choose", c.entity, site)
        };
        if c.values.is_empty() {
            effects.push(choose("", None, c.site.as_ref()));
        }
        effects.extend(
            c.values
                .iter()
                .map(|v| choose(&v.value, v.guard, v.site.as_ref())),
        );
    }

    for p in &model.proposition_effects {
        effects.push(Effect {
            column: p.prop.lhs_column.clone(),
            to: format!("{} is {}", p.prop.display(), p.truth),
            ..Effect::new(Some(p.origin), "drive", p.entity, p.site.as_ref())
        });
    }

    for link in &model.links {
        let op = match link.kind {
            LinkKind::Links => "link",
            LinkKind::Relinks => "relink",
            LinkKind::Unlinks => "unlink",
        };
        let columns: Vec<&str> = link.key.map_or_else(Vec::new, |key| {
            let columns = &model.foreign_key(key).columns;
            columns.iter().map(|(child, _)| child.as_str()).collect()
        });
        effects.push(Effect {
            column: columns.join("|"),
            to: model.entities[link.parent].id.clone(),
            ..Effect::new(Some(link.origin), op, link.child, link.site.as_ref())
        });
    }

    effects.sort_by_key(|e| e.site.map(|site| (site.source_id, site.span.start)));

    let headers = [
        "usecase",
        "op",
        "entity",
        "column",
        "from",
        "to",
        "via",
        "condition",
        "site",
    ];
    let rows: Vec<[String; 9]> = effects
        .into_iter()
        .map(|e| {
            let condition = e.guard.map_or_else(String::new, |ck| {
                condition_body_display(model, ck).unwrap_or_else(|| model.conditions[ck].id.clone())
            });
            [
                e.usecase
                    .map_or_else(String::new, |uc| model.use_cases[uc].id.clone()),
                e.op.to_string(),
                model.entities[e.entity].id.clone(),
                e.column,
                e.from,
                e.to,
                e.via,
                condition,
                site_cell(program, e.site),
            ]
        })
        .collect();
    format_rows(&headers, &rows, format, "effects")
}
