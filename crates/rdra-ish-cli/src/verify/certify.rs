//! `verify --certify` (C28 (b) of docs/design/certificate-plan.md): the built system and each
//! exact cone of it, of at most `CERTIFY_STATES` states, compared with the semantic reference
//! (`TransitionSystem::certify_all`). It prints one `certify:` line; each difference is an
//! `error[ReferenceFault]` line, and the run ends `tool_error` before any check runs.

use rdra_ish_core::lifecycle::{Certified, Scope, TransitionSystem, CERTIFY_STATES};
use rdra_ish_core::SemanticModel;
use std::collections::BTreeMap;

/// Runs the comparison and prints what it found; the systems that differ.
pub(super) fn certify(
    model: &SemanticModel,
    ts: &TransitionSystem,
    scope: &Scope,
    text: bool,
) -> usize {
    if let Some(why) = ts.unreferenced(model, scope) {
        textln!(
            text,
            "certify: not compared with the semantic reference: {why}"
        );
        return 0;
    }
    let (mut compared, mut states, mut edges, mut faults) = (0, 0, 0, 0);
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let found = ts.certify_all(CERTIFY_STATES);
    let systems = found.len();
    for (what, c) in found {
        match c {
            Certified::Compared {
                states: s,
                edges: e,
                ..
            } => {
                compared += 1;
                states += s;
                edges += e;
            }
            Certified::Skipped(why) => *skipped.entry(why).or_default() += 1,
            Certified::Differs(ws) => {
                faults += 1;
                for w in ws {
                    eprintln!("error[ReferenceFault]: {what}: {w}");
                }
            }
        }
    }
    let skipped = match skipped.is_empty() {
        true => String::new(),
        false => {
            let why: Vec<String> = (skipped.iter())
                .map(|(why, n)| format!("{n} {why}"))
                .collect();
            format!("; not compared: {}", why.join(", "))
        }
    };
    textln!(
        text,
        "certify: {compared} of {systems} systems (the whole system and its cones) equal the semantic reference ({states} states, {edges} edges){skipped}"
    );
    faults
}
