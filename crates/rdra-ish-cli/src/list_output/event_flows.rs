//! `list --kind event-flow`: what raises each event, and what each event and timer starts.

use anyhow::Result;
use rdra_ish_core::business_flow::bucs_of_use_case;
use rdra_ish_core::model::{NodeRef, RelKind};
use rdra_ish_core::{ResolvedProgram, SemanticModel};

use crate::cli::ListFormat;

use super::render::{format_rows, repeated_cell, site_cell};

/// One row per `raises` (`direction` `raised_by`, `node` raises `event`) and per `triggers`
/// (`starts`, `event` starts `node`; an external system is where it is delivered), in
/// declaration order. `bucs` are the node itself for a BUC, the BUCs that contain a use case,
/// and empty for an external system.
pub(crate) fn format_event_flows(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let headers = [
        "event",
        "event_label",
        "event_kind",
        "direction",
        "node_kind",
        "node",
        "bucs",
        "site",
    ];
    let rows: Vec<[String; 8]> = model
        .relations
        .iter()
        .filter_map(|rel| {
            let (event, direction, node) = match rel.kind {
                RelKind::Raises => (&rel.to, "raised_by", &rel.from),
                RelKind::Triggers => (&rel.from, "starts", &rel.to),
                _ => return None,
            };
            let (event_label, event_kind) = match event {
                NodeRef::Event(key) => (&model.events[*key].label, "event"),
                NodeRef::Timer(key) => (&model.timers[*key].label, "timer"),
                _ => return None,
            };
            let bucs: Vec<String> = match node {
                NodeRef::Buc(key) => vec![model.bucs[*key].id.clone()],
                NodeRef::UseCase(key) => bucs_of_use_case(model, *key)
                    .into_iter()
                    .map(|buc| model.bucs[buc].id.clone())
                    .collect(),
                _ => Vec::new(),
            };
            Some([
                model.node_id(event)?.to_string(),
                event_label.clone(),
                event_kind.to_string(),
                direction.to_string(),
                node.kind_tag().to_string(),
                model.node_id(node)?.to_string(),
                repeated_cell(&bucs),
                site_cell(program, rel.site.as_ref()),
            ])
        })
        .collect();
    format_rows(&headers, &rows, format, "event flows")
}
