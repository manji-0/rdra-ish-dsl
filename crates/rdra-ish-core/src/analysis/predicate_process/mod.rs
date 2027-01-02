//! Predicate argument resolution and semantic processing.

mod args;
mod effects;
mod refines;
mod relations;
mod rules;
mod structure;
mod transitions;

use self::args::arity_error;
use self::args::resolve_predicate_args;
use self::args::validate_contains_pair;
use self::args::validate_predicate_arg_types;
use self::args::validate_trigger_pair;
use self::effects::process_drives_predicate;
use self::effects::process_links_predicate;
use self::effects::process_sets_predicate;
use self::relations::process_navigates_predicate;
use self::relations::process_relate_predicate;
use self::relations::process_relation_predicate;
use self::rules::process_exclusive_predicate;
use self::rules::process_forbidden_predicate;
use self::rules::process_invariant_predicate;
use self::rules::process_required_predicate;
use self::structure::process_coordinates_predicate;
pub(crate) use self::structure::process_dto_maps_predicate;
use self::structure::process_exposes_predicate;
use self::structure::process_maps_field_predicate;
use self::structure::process_outbox_predicate;
use self::structure::process_shares_predicate;
use self::transitions::process_chooses_predicate;
use self::transitions::process_transitions_predicate;
use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::*;
use crate::predicate::{unknown_chain_method_hint, Predicate};
use rdra_ish_syntax::ast::*;

use super::constraint::{
    process_after_predicate, process_forbidden as process_cross_forbidden,
    process_invariant as process_cross_invariant,
};

pub(super) fn predicate_arg_display(arg: &PredicateArg) -> String {
    match arg {
        PredicateArg::Ref(q) => {
            let id = q.parts.last().cloned().unwrap_or_default();
            match &q.kind_qualifier {
                Some(k) => format!("{}::{}", k.name(), id),
                None => id,
            }
        }
        PredicateArg::Lit(s) => s.clone(),
        PredicateArg::Expr(_) => "<expr>".to_string(),
        PredicateArg::Transition { from, to } => {
            format!("{} -> {to}", rdra_ish_syntax::format::format_sources(from))
        }
        PredicateArg::Card(c) | PredicateArg::Int(c) => c.clone(),
        PredicateArg::Branches(_) => rdra_ish_syntax::format::format_predicate_arg(arg),
    }
}

pub(crate) fn process_predicate(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(p) = Predicate::parse(&pred.name) else {
        push_error(
            ctx,
            diags,
            pred.span.clone(),
            RdraError::UnknownPredicate {
                name: pred.name.clone(),
            },
        );
        return;
    };

    let allowed = p.chain_methods();
    for cc in &pred.chain {
        if !allowed.contains(&cc.name.as_str()) {
            push_error(
                ctx,
                diags,
                pred.span.clone(),
                RdraError::UnknownChainMethod {
                    pred: pred.name.clone(),
                    name: cc.name.clone(),
                    hint: unknown_chain_method_hint(p, &cc.name),
                },
            );
        }
    }
    crate::analysis::constraint::global_arguments(&pred.name, &pred.chain, ctx, diags);
    presence_arguments(pred, allowed, ctx, diags);
    // A `relate`'s `.role(..)` names its key, and `relation_options` checks it.
    if p != Predicate::Relate && allowed.contains(&"role") {
        crate::analysis::constraint::role_arguments(&pred.name, &pred.chain, ctx, diags);
    }

    if let Some(err) = arity_error(p, pred) {
        push_error(ctx, diags, pred.span.clone(), err);
        return;
    }

    // The high-level names of `refines(...)` belong to another model: no resolution here.
    if matches!(p, Predicate::Refines | Predicate::Overlays) {
        refines::process_refines_predicate(model, pred, ctx, diags);
        return;
    }

    // `maps_field(Dto.field, Entity.column)` waits for the generated key columns:
    // `analysis::query` reads it after the foreign keys exist.
    if is_dto_mapping(pred) {
        return;
    }

    // Unified forbidden/invariant: detect cross-entity vs single-entity form.
    // Cross-entity: `.along(...)`, two or more leading entity refs
    // (e.g. `forbidden(Order, Payment, Order.status == x, ...)`), or an invariant whose
    // `.has/.none(...)`, `sum(..)` or `count(..)` ranges over related rows. Single-entity: `forbidden(Order, status == x)`.
    // A mark (`E.in_run(UC)`, `E.raised(Ev)`) is read only by a `.lemma()` rule, among a
    // `forbidden`'s conditions or in an `invariant`'s `.when(...)` and `.then(...)`, which
    // the cross-entity form reads.
    let marks = marks_outside_lemma(p, pred);
    if !marks.is_empty() {
        for (mark, span) in marks {
            push_error(ctx, diags, span, RdraError::MarkOutsideLemma { mark });
        }
        return;
    }
    let reads_marks = pred
        .args
        .iter()
        .chain(pred.chain.iter().flat_map(|cc| cc.args.iter()))
        .any(|a| matches!(a, PredicateArg::Expr(Expr::Mark(_))));
    if matches!(p, Predicate::Forbidden | Predicate::Invariant) {
        let leading_entities = pred
            .args
            .iter()
            .take_while(|a| matches!(a, PredicateArg::Ref(_)))
            .count();
        let then = pred.chain.iter().filter(|cc| cc.name == "then");
        let totals = then
            .flat_map(|cc| &cc.args)
            .any(|arg| crate::analysis::constraint::tally_comparison(arg).is_some());
        let is_cross = reads_marks
            || totals
            || pred.chain.iter().any(|cc| cc.name == "along")
            || leading_entities >= 2
            || (p == Predicate::Invariant
                && pred
                    .chain
                    .iter()
                    .any(|cc| crate::model::QuantifierKind::METHODS.contains(&cc.name.as_str())));
        if is_cross {
            if p == Predicate::Forbidden {
                process_cross_forbidden(model, pred, ctx, diags);
            } else {
                process_cross_invariant(model, pred, ctx, diags);
            }
            return;
        }
        if let Some(role) = pred.chain.iter().find(|cc| cc.name == "role") {
            push_error(ctx, diags, role.span.clone(), RdraError::RoleWithoutJoin);
        }
    }

    let sig = p.signature();
    let resolved = resolve_predicate_args(model, pred, &sig, ctx, diags);
    if !validate_predicate_arg_types(pred, &sig, &resolved, ctx, diags) {
        return;
    }
    let paired = match p {
        Predicate::Contains => validate_contains_pair(pred, &resolved, ctx, diags),
        Predicate::Triggers => validate_trigger_pair(pred, &sig, &resolved, ctx, diags),
        _ => true,
    };
    if !paired {
        return;
    }

    use Predicate::*;
    match p {
        Coordinates => process_coordinates_predicate(model, &resolved),
        Transitions => process_transitions_predicate(model, pred, &resolved, ctx, diags),
        Outbox => process_outbox_predicate(model, &resolved),
        Exposes => process_exposes_predicate(model, pred, &resolved, ctx, diags),
        Shares => process_shares_predicate(model, pred, &resolved, ctx),
        After => process_after_predicate(model, pred, &resolved, ctx, diags),
        Sets => process_sets_predicate(model, pred, &resolved, ctx, diags),
        Drives => process_drives_predicate(model, pred, &resolved, ctx, diags),
        Links => process_links_predicate(model, LinkKind::Links, pred, &resolved, ctx),
        Relinks => process_links_predicate(model, LinkKind::Relinks, pred, &resolved, ctx),
        Unlinks => process_links_predicate(model, LinkKind::Unlinks, pred, &resolved, ctx),
        Chooses => process_chooses_predicate(model, pred, &resolved, ctx, diags),
        Combines => {
            super::condition::process_combines_predicate(model, pred, &resolved, ctx, diags)
        }
        Holds => super::condition::process_holds_predicate(model, pred, &resolved, ctx, diags),
        Forbidden => process_forbidden_predicate(model, pred, &resolved, ctx, diags),
        Invariant => process_invariant_predicate(model, pred, &resolved, ctx, diags),
        Required => process_required_predicate(model, pred, &resolved, ctx, diags),
        Exclusive => process_exclusive_predicate(model, pred, &resolved, ctx, diags),
        MapsField => process_maps_field_predicate(model, pred, &resolved, ctx, diags),
        Relate => process_relate_predicate(model, pred, &resolved, ctx, diags),
        Navigates => process_navigates_predicate(model, pred, &resolved, ctx, diags),
        _ => {
            if let Some(kind) = p.rel_kind() {
                process_relation_predicate(model, kind, pred, &resolved, ctx, diags);
            }
        }
    }

    // `.apart()` on a use case's write: its row need not be joined to the other rows it writes.
    if matches!(p, Creates | Updates | Deletes) && pred.chain.iter().any(|cc| cc.name == "apart") {
        if let [Some(NodeRef::UseCase(uc)), Some(NodeRef::Entity(ek))] = resolved.as_slice() {
            if !model.apart_writes.contains(&(*uc, *ek)) {
                model.apart_writes.push((*uc, *ek));
            }
        }
    }
    if p == Creates && pred.chain.iter().any(|cc| cc.name == "many") {
        if let [Some(from @ (NodeRef::UseCase(_) | NodeRef::Api(_))), Some(NodeRef::Entity(ek))] =
            resolved.as_slice()
        {
            if !model.many_creates.contains(&(from.clone(), *ek)) {
                model.many_creates.push((from.clone(), *ek));
            }
        }
    }
    if p == Updates {
        process_each(model, pred, &resolved, ctx, diags);
    }
    if p == Triggers {
        process_counted(model, pred, &resolved, ctx, diags);
    }
}

/// `updates(UseCase, Child).each(Parent)`: one entity, once, on a use case's line, and one parent
/// for each pair of a use case and a child.
fn process_each(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    resolved: &[Option<NodeRef>],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let mut calls = pred.chain.iter().filter(|cc| cc.name == "each");
    let Some(each) = calls.next() else {
        return;
    };
    let mut refuse = |span: &Span, detail: &str| {
        let detail = detail.to_string();
        push_error(ctx, diags, span.clone(), RdraError::EachInvalid { detail });
    };
    if let Some(second) = calls.next() {
        return refuse(&second.span, "an `updates` line takes one `.each(...)`");
    }
    let [PredicateArg::Ref(name)] = each.args.as_slice() else {
        return refuse(&each.span, "it takes one entity");
    };
    let (uc, child) = match resolved {
        [Some(NodeRef::UseCase(uc)), Some(NodeRef::Entity(child))] => (*uc, *child),
        [Some(_), Some(_)] => {
            return refuse(&each.span, "only a use case's `updates` takes it");
        }
        _ => return,
    };
    let parent = crate::analysis::constraint::resolve_entity_qref(model, "each", name, ctx, diags);
    let Some(parent) = parent else {
        return;
    };
    let known = (model.each_updates.iter()).find(|(u, c, _)| (*u, *c) == (uc, child));
    match known {
        Some((.., p)) if *p == parent => {}
        Some(_) => {
            let detail = "another line of the use case names another parent for these rows".into();
            push_error(
                ctx,
                diags,
                each.span.clone(),
                RdraError::EachInvalid { detail },
            );
        }
        None => model.each_updates.push((uc, child, parent)),
    }
}

/// An error for each `.lemma(...)`, `.apart(...)`, `.many(...)` or `.optional(...)` of `pred` with an
/// argument, where `allowed` (the predicate's chain methods) takes the call: nothing reads one,
/// so a name in it would otherwise go unresolved.
fn presence_arguments(
    pred: &PredicateCall,
    allowed: &[&str],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    for cc in pred
        .chain
        .iter()
        .filter(|cc| !cc.args.is_empty() && allowed.contains(&cc.name.as_str()))
    {
        let name = pred.name.clone();
        let err = match cc.name.as_str() {
            "lemma" => RdraError::LemmaRequiresNoArguments { pred: name },
            "apart" => RdraError::ApartRequiresNoArguments { pred: name },
            "many" => RdraError::ManyRequiresNoArguments,
            "optional" => RdraError::OptionalRequiresNoArguments,
            _ => continue,
        };
        push_error(ctx, diags, cc.span.clone(), err);
    }
}

/// Each mark `pred` reads where no rule may read one, as written, with its span: anywhere
/// but a `.lemma()` `forbidden`'s conditions or a `.lemma()` `invariant`'s `.when(...)` and
/// `.then(...)`.
fn marks_outside_lemma(p: Predicate, pred: &PredicateCall) -> Vec<(String, Span)> {
    let lemma = matches!(p, Predicate::Forbidden | Predicate::Invariant)
        && pred.chain.iter().any(|cc| cc.name == "lemma");
    let mut places: Vec<(&PredicateArg, bool)> = pred
        .args
        .iter()
        .map(|a| (a, lemma && p == Predicate::Forbidden))
        .collect();
    for cc in &pred.chain {
        let allowed =
            lemma && p == Predicate::Invariant && matches!(cc.name.as_str(), "when" | "then");
        places.extend(cc.args.iter().map(|a| (a, allowed)));
    }
    let mut out = Vec::new();
    for (arg, allowed) in places {
        if let PredicateArg::Expr(Expr::Mark(call)) = arg {
            if !allowed {
                let shown = rdra_ish_syntax::format::format_mark(call);
                out.push((shown, call.span.clone()));
            }
        }
    }
    out
}

/// The largest `k` of `.counted(k)`: each row holds one of `k + 2` values per counted edge.
pub(crate) const MAX_COUNTED: u8 = 16;

/// `triggers(Event, UseCase).counted(k)`: one integer from 1 to `MAX_COUNTED`, once, on an
/// edge from an event to a use case.
fn process_counted(
    model: &mut SemanticModel,
    pred: &PredicateCall,
    resolved: &[Option<NodeRef>],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let calls: Vec<_> = pred.chain.iter().filter(|c| c.name == "counted").collect();
    let Some(first) = calls.first() else {
        return;
    };
    let fail = |span: &Span, detail: String, diags: &mut Vec<Diagnostic>| {
        push_error(
            ctx,
            diags,
            span.clone(),
            RdraError::CountedTriggerInvalid {
                detail,
                max: MAX_COUNTED,
            },
        );
    };
    if let Some(second) = calls.get(1) {
        fail(
            &second.span,
            "a `triggers` line takes one `.counted(k)`".to_string(),
            diags,
        );
        return;
    }
    let (event, uc) = match resolved {
        [Some(NodeRef::Event(ev)), Some(NodeRef::UseCase(uc))] => (*ev, *uc),
        [Some(NodeRef::Timer(_)), _] => {
            return fail(
                &first.span,
                "`.counted` counts the raises of an event; a timer is never raised".to_string(),
                diags,
            )
        }
        [_, Some(_)] => {
            return fail(
                &first.span,
                "`.counted` needs a use case to run once per raise; a BUC or an external system runs nothing"
                    .to_string(),
                diags,
            )
        }
        _ => return,
    };
    let k = match first.args.as_slice() {
        [PredicateArg::Int(n)] => n
            .parse::<u8>()
            .ok()
            .filter(|k| (1..=MAX_COUNTED).contains(k)),
        _ => None,
    };
    let Some(k) = k else {
        let written = first
            .args
            .iter()
            .map(predicate_arg_display)
            .collect::<Vec<_>>()
            .join(", ");
        return fail(
            &first.span,
            format!("`.counted({written})` is not a count of pending raises"),
            diags,
        );
    };
    if !model
        .counted_triggers
        .iter()
        .any(|(e, u, _)| (*e, *u) == (event, uc))
    {
        model.counted_triggers.push((event, uc, k));
    }
}

/// `maps_field(Dto.field, Entity.column)`: a screen field is one name, a DTO field two.
pub(crate) fn is_dto_mapping(pred: &PredicateCall) -> bool {
    pred.name == "maps_field"
        && matches!(pred.args.first(), Some(PredicateArg::Ref(q))
            if q.kind_qualifier.is_none() && q.parts.len() == 2)
}
