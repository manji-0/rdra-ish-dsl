//! Why the model has a use case and where it is used: the sentences each contract's doc holds,
//! so the code that implements the contract is read, and written, against the model's intent.

use rdra_ish_core::business_flow::bucs_of_use_case;
use rdra_ish_core::model::{NodeRef, RelKind, UseCaseKey};
use rdra_ish_core::SemanticModel;

/// One sentence per fact the model states about `uc`: what it is for, who performs it or what
/// starts it, its BUCs, steps, screens and APIs, and the requirements its BUCs serve.
pub(super) fn of(model: &SemanticModel, uc: UseCaseKey) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(text) = &model.use_cases[uc].description {
        out.push(format!("Purpose: {}", sentence(text)));
    }
    let node = NodeRef::UseCase(uc);
    // What stands on the other side of `kind` from the use case.
    let from = |kind: RelKind, of: &str| -> Vec<String> {
        (model.relations.iter())
            .filter(|r| r.kind == kind && r.to == node && r.from.kind_tag() == of)
            .map(|r| named(model, &r.from))
            .collect()
    };
    let to = |kind: RelKind, of: &str| -> Vec<String> {
        (model.relations.iter())
            .filter(|r| r.kind == kind && r.from == node && r.to.kind_tag() == of)
            .map(|r| named(model, &r.to))
            .collect()
    };
    let actors = rdra_ish_core::actors_for_usecase(model, uc);
    let bucs = bucs_of_use_case(model, uc);
    let requirements = model
        .relations
        .iter()
        .filter_map(|r| match (&r.from, &r.to) {
            (NodeRef::Requirement(_), NodeRef::Buc(b))
                if r.kind == RelKind::Motivates && bucs.contains(b) =>
            {
                Some(named(model, &r.from))
            }
            _ => None,
        });
    let actors = actors.into_iter().map(|a| named(model, &NodeRef::Actor(a)));
    let in_bucs = bucs.iter().map(|b| named(model, &NodeRef::Buc(*b)));
    for (what, noun, names) in [
        ("Performed by", "actor", actors.collect()),
        ("Started by", "event", from(RelKind::Triggers, "event")),
        ("Started by", "timer", from(RelKind::Triggers, "timer")),
        ("Part of", "BUC", in_bucs.collect()),
        ("Covered by", "step", from(RelKind::Covers, "step")),
        ("Shown on", "screen", to(RelKind::Displays, "screen")),
        ("Calls", "API", to(RelKind::Invokes, "api")),
        ("Its BUCs serve", "requirement", requirements.collect()),
    ] {
        let mut once: Vec<String> = Vec::new();
        for name in names {
            if !once.contains(&name) {
                once.push(name);
            }
        }
        let plural = if once.len() > 1 { "s" } else { "" };
        if !once.is_empty() {
            out.push(format!("{what} the {noun}{plural} {}.", once.join(", ")));
        }
    }
    out
}

/// `Customer "Customer"`; an API with its method and path.
fn named(model: &SemanticModel, node: &NodeRef) -> String {
    let (id, label) = match node {
        NodeRef::Actor(k) => (&model.actors[*k].id, &model.actors[*k].label),
        NodeRef::Event(k) => (&model.events[*k].id, &model.events[*k].label),
        NodeRef::Timer(k) => (&model.timers[*k].id, &model.timers[*k].label),
        NodeRef::Buc(k) => (&model.bucs[*k].id, &model.bucs[*k].label),
        NodeRef::Step(k) => (&model.steps[*k].id, &model.steps[*k].label),
        NodeRef::Screen(k) => (&model.screens[*k].id, &model.screens[*k].label),
        NodeRef::Requirement(k) => {
            let r = &model.requirements[*k];
            (&r.id, &r.label)
        }
        NodeRef::Api(k) => {
            let api = &model.apis[*k];
            let route = match (&api.method, &api.path) {
                (Some(method), Some(path)) => format!(" ({method} {path})"),
                _ => String::new(),
            };
            return format!("{} \"{}\"{route}", api.id, api.label);
        }
        other => return format!("{other:?}"),
    };
    format!("{id} \"{label}\"")
}

/// `text` ended as a sentence.
fn sentence(text: &str) -> String {
    let text = super::one_line(text);
    if text.ends_with(['.', '。', '!', '?']) {
        text
    } else {
        format!("{text}.")
    }
}
