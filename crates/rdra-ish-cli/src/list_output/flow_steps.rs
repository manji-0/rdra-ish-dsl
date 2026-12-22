//! `list --kind flow-step`: the steps of each flow and the edges between them.

use anyhow::Result;
use rdra_ish_core::model::{NodeRef, RelKind, StepKey};
use rdra_ish_core::{ResolvedProgram, SemanticModel};
use rdra_ish_syntax::ast::Kind;

use crate::cli::ListFormat;

use super::elements::{sources, targets};
use super::render::{format_rows, repeated_cell, site_cell};

/// One row per step of a flow: flows in declaration order, steps in the order the flow
/// `contains` them, then each step no flow contains, with `flow` empty. `actors` `performs`
/// the step; `usecases`, `apis` and `events` (timers included) are what it `covers`; `next`,
/// `branches`, `exceptions` and `repeats` are the targets of its `precedes`, `branches`,
/// `excepts` and `repeats`. `site` is the step's declaration.
pub(crate) fn format_flow_steps(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let headers = [
        "flow",
        "flow_label",
        "bucs",
        "step",
        "step_label",
        "actors",
        "usecases",
        "apis",
        "events",
        "next",
        "branches",
        "exceptions",
        "repeats",
        "site",
    ];
    let row = |flow: [String; 3], key: StepKey| -> [String; 14] {
        let [flow, flow_label, bucs] = flow;
        let step = &model.steps[key];
        let node = NodeRef::Step(key);
        let to = |rel, kind| targets(model, rel, &node, kind);
        let mut events = to(RelKind::Covers, "event");
        events.extend(to(RelKind::Covers, "timer"));
        [
            flow,
            flow_label,
            bucs,
            step.id.clone(),
            step.label.clone(),
            repeated_cell(&sources(model, RelKind::Performs, &node, "actor")),
            repeated_cell(&to(RelKind::Covers, "usecase")),
            repeated_cell(&to(RelKind::Covers, "api")),
            repeated_cell(&events),
            repeated_cell(&to(RelKind::Precedes, "step")),
            repeated_cell(&to(RelKind::Branches, "step")),
            repeated_cell(&to(RelKind::Excepts, "step")),
            repeated_cell(&to(RelKind::Repeats, "step")),
            site_cell(
                program,
                model.decl_sites.located(Kind::Step, &step.id).as_ref(),
            ),
        ]
    };

    let mut rows: Vec<[String; 14]> = Vec::new();
    let mut listed: Vec<StepKey> = Vec::new();
    for (flow_key, flow) in &model.flows {
        let node = NodeRef::Flow(flow_key);
        let bucs = repeated_cell(&sources(model, RelKind::Contains, &node, "buc"));
        let mut steps: Vec<StepKey> = Vec::new();
        for rel in &model.relations {
            if let (RelKind::Contains, NodeRef::Step(step)) = (&rel.kind, &rel.to) {
                if rel.from == node && !steps.contains(step) {
                    steps.push(*step);
                }
            }
        }
        for step in steps {
            rows.push(row(
                [flow.id.clone(), flow.label.clone(), bucs.clone()],
                step,
            ));
            listed.push(step);
        }
    }
    for (key, _) in &model.steps {
        if !listed.contains(&key) {
            rows.push(row(Default::default(), key));
        }
    }
    format_rows(&headers, &rows, format, "flow steps")
}
