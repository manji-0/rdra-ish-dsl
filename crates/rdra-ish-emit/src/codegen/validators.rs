//! Rule validators: the entity-local invariants of the transition system (`forbidden`,
//! `invariant`, `required`, `exclusive`, `@check`) as checks on one row, one validator per
//! record or state type. A rule that reads more than one row (a multi-entity rule, a
//! quantifier, `Unique_*`, `MinCard_*`) or a value no field holds becomes an obligation.

use rdra_ish_core::lifecycle::{At, InvKind, InvText, TransitionSystem};
use rdra_ish_core::location::LocatedSpan;

use super::actions::expr;
use super::ir::{
    DomainModel, Expr, Obligation, ObligationSubject, RowParam, RuleCheck, ValidatorDecl,
};
use super::{CodegenError, Names};

pub(super) fn add_validators(
    ts: &TransitionSystem,
    domain: &mut DomainModel,
    names: &mut Names,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<(), CodegenError> {
    // Every record and state type of an entity, with the row the checks read.
    // (entity id, row, state)
    let mut types: Vec<(String, RowParam, Option<super::ir::VariantDecl>)> = Vec::new();
    for record in domain
        .records
        .iter()
        .filter(|r| r.kind == super::ir::RecordKind::Entity)
    {
        types.push((
            record.id.clone(),
            RowParam {
                name: "row".to_string(),
                param: None,
                state: None,
                entity: record.id.clone(),
                ty: record.name.clone(),
                fields: record.fields.clone(),
                always_null: Vec::new(),
                any_state: false,
                named_by: None,
            },
            None,
        ));
    }
    for sum in &domain.sums {
        for v in &sum.variants {
            types.push((
                sum.entity.clone(),
                RowParam {
                    name: "row".to_string(),
                    param: None,
                    state: Some((sum.tag.wire.clone(), v.value.wire.clone())),
                    entity: sum.entity.clone(),
                    ty: v.name.clone(),
                    fields: v.fields.clone(),
                    always_null: v.always_null.iter().map(|f| f.wire.clone()).collect(),
                    any_state: false,
                    named_by: None,
                },
                Some(v.clone()),
            ));
        }
    }

    let mut validators: Vec<ValidatorDecl> = types
        .iter()
        .map(|(entity_ty, row, _)| ValidatorDecl {
            ty: row.ty.clone(),
            entity: entity_ty.clone(),
            row: row.clone(),
            rules: Vec::new(),
        })
        .collect();

    // Each with the entity it is about, where it binds one row.
    let mut obligations: Vec<(String, String, Option<String>, Option<String>)> = Vec::new();
    for inv in ts.invariants() {
        if matches!(
            inv.text.kind(),
            InvKind::Unique | InvKind::MinCard | InvKind::DanglingKey | InvKind::MaxCard
        ) {
            continue; // obligations of the data layer
        }
        if inv.text.kind() == InvKind::Overflow {
            continue; // a counted event's pending raises are no column of a row
        }
        let at = inv.site.span.as_ref().and_then(site);
        let [binder] = inv.binders.as_slice() else {
            obligations.push((inv.name.clone(), text(&inv.text), at, None));
            continue;
        };
        let entity_ty = ts.entity(*binder).id.clone();
        let mut per_type: Vec<(usize, Expr)> = Vec::new();
        let mut failed = false;
        for (i, (ety, row, variant)) in types.iter().enumerate() {
            if *ety != entity_ty {
                continue;
            }
            let bind = |a: At| match a {
                At::Bound(0) => Some((0, variant.as_ref())),
                _ => None,
            };
            match expr(ts, &inv.body, std::slice::from_ref(row), &bind, &mut None) {
                Ok(e) => per_type.push((i, e.simplify())),
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        if failed || per_type.is_empty() {
            obligations.push((inv.name.clone(), text(&inv.text), at, Some(entity_ty)));
            continue;
        }
        for (i, e) in per_type {
            if e == Expr::True {
                continue;
            }
            validators[i].rules.push(RuleCheck {
                name: inv.name.clone(),
                text: text(&inv.text),
                expr: e,
            });
        }
    }

    for v in &validators {
        names.claim(
            format!("{}RuleViolations", v.ty),
            format!("the rule check of {}", v.ty),
        )?;
        if v.row.fields.iter().any(|f| f.pascal == "RuleViolations") {
            return Err(CodegenError::NameCollision {
                name: "RuleViolations".to_string(),
                first: format!("a column of {}", v.ty),
                second: "the rule check method".to_string(),
            });
        }
    }
    domain.validators = validators;
    let has_rules = domain.validators.iter().any(|v| !v.rules.is_empty());
    if has_rules {
        push(
            domain,
            "RuleChecks".to_string(),
            false,
            "every row the code writes keeps its rules: its RuleViolations is empty.".to_string(),
            None,
            ObligationSubject::of("rule-checks"),
        );
    }
    for (name, text, at, entity) in obligations {
        push(
            domain,
            name,
            true,
            format!("holds in every state ({text}); no one-row check prints it."),
            at,
            ObligationSubject {
                entity,
                ..ObligationSubject::of("invariant")
            },
        );
    }
    Ok(())
}

fn push(
    domain: &mut DomainModel,
    name: String,
    checked: bool,
    text: String,
    site: Option<String>,
    subject: ObligationSubject,
) {
    domain.obligations.push(Obligation {
        name,
        checked,
        text,
        subject,
        site,
    });
}

fn text(t: &InvText) -> String {
    match t {
        InvText::Forbidden(c)
        | InvText::Required(c)
        | InvText::Exclusive(c)
        | InvText::Check(c) => c.clone(),
        InvText::Invariant { guards, requireds } => format!("when {guards} then {requireds}"),
        InvText::CrossForbidden {
            entities,
            conditions,
        } => format!("{entities}: {conditions}"),
        InvText::CrossInvariant {
            entities,
            guards,
            requireds,
        } => format!("{entities}: when {guards} then {requireds}"),
        InvText::Quantifier {
            anchor,
            related,
            constraint,
        } => format!("{anchor} with {related}: {constraint}"),
        InvText::Unique {
            child,
            parent,
            role,
        } => format!("{child} unique per {parent} ({role})"),
        InvText::UniqueSet {
            entity,
            columns,
            filter,
        } => format!("{entity} unique on ({columns}){filter}"),
        InvText::MinCard {
            child,
            parent,
            role,
        } => {
            format!("{parent} has a {child} ({role})")
        }
        InvText::DanglingKey {
            child,
            parent,
            role,
            ..
        } => format!("{child} names a present {parent} ({role})"),
        InvText::MaxCard {
            child,
            parent,
            role,
            most,
        } => format!("{parent} has at most {most} {child} ({role})"),
        InvText::Overflow {
            event,
            usecase,
            cap,
        } => format!("{event} has at most {cap} raises pending for {usecase}"),
    }
}
