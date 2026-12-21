//! `list --kind screen-transition`: the screen moves `navigates` declares.

use anyhow::Result;
use rdra_ish_core::model::{NodeRef, RelKind};
use rdra_ish_core::{ResolvedProgram, SemanticModel};

use crate::cli::ListFormat;

use super::elements::sources;
use super::render::{format_rows, repeated_cell, site_cell};

/// One row per `navigates`, in declaration order: `from` and `to` are screen ids; `usecase`
/// and `usecase_label` are the `.via` use case (empty when none is declared); `bucs` are the
/// ids of the BUCs that contain it, `|`-joined; `site` is the `navigates` line, `file:line`
/// (empty without `program`). The business order of the screen diagram's dashed edges is not
/// a transition the UI offers and is not listed.
pub(crate) fn format_screen_transitions(
    model: &SemanticModel,
    program: Option<&ResolvedProgram>,
    format: &ListFormat,
) -> Result<String> {
    let headers = ["from", "to", "usecase", "usecase_label", "bucs", "site"];
    let rows: Vec<[String; 6]> = model
        .relations
        .iter()
        .filter(|rel| rel.kind == RelKind::Navigates)
        .filter_map(|rel| match (&rel.from, &rel.to) {
            (NodeRef::Screen(from), NodeRef::Screen(to)) => Some((rel, *from, *to)),
            _ => None,
        })
        .map(|(rel, from, to)| {
            let (usecase, label, bucs) = match rel.via {
                Some(NodeRef::UseCase(key)) => (
                    model.use_cases[key].id.clone(),
                    model.use_cases[key].label.clone(),
                    sources(model, RelKind::Contains, &NodeRef::UseCase(key), "buc"),
                ),
                _ => Default::default(),
            };
            [
                model.screens[from].id.clone(),
                model.screens[to].id.clone(),
                usecase,
                label,
                repeated_cell(&bucs),
                site_cell(program, rel.site.as_ref()),
            ]
        })
        .collect();
    format_rows(&headers, &rows, format, "screen transitions")
}
