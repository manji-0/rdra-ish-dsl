//! The `.lemma()` rules nothing in the run decides. A lemma gets no cone of its own
//! (`verify/mod.rs`, the target filter); a safety cone of another selected rule checks it
//! when the cone's system holds it, which `restrict_to` does when the cone's vars hold every
//! var the lemma reads. A lemma the proof did not prove and no cone holds is not decided:
//! the run's result is `not decided`, never `ok`.

use super::jobs::{Job, JobKind};
use crate::prove::ProofStatus;
use rdra_ish_core::lifecycle::TransitionSystem;
use std::collections::BTreeMap;

/// Each of `not_proved` (by index into `ts.invariants()`, with its proof status) that no
/// safety cone of `jobs` holds, matched by name and site as `refuted::refuted` matches a
/// cone's violation to the whole system's rule.
pub(super) fn unchecked(
    ts: &TransitionSystem,
    jobs: &[Job],
    not_proved: &BTreeMap<usize, ProofStatus>,
) -> Vec<(usize, ProofStatus)> {
    let held = |i: usize| {
        let inv = &ts.invariants()[i];
        jobs.iter().any(|job| match &job.kind {
            JobKind::Cone(cone) => {
                (cone.system.invariants().iter()).any(|c| c.name == inv.name && c.site == inv.site)
            }
            _ => false,
        })
    };
    (not_proved.iter())
        .filter(|(i, _)| !held(**i))
        .map(|(i, s)| (*i, *s))
        .collect()
}

/// The line `verify` prints for `name`, an unchecked lemma, among the checks' lines.
pub(super) fn line(name: &str) -> String {
    format!(
        "lemma {name}: not decided (no cone of a selected rule reads everything it reads, and the proof left it unproved)"
    )
}

/// What to do about an unchecked lemma, under its line.
pub(super) fn note() -> &'static str {
    "note: run `check` to check it, drop .lemma() to give it a cone of its own, or add the lemma the proof needs to prove it"
}
