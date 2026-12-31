//! The checks that hold on a run that lacks a number which may break them
//! (`TransitionSystem::held_at_bound`). A rule the proof proved holds for every number, so it is none.

use super::bfs::Explored;
use super::jobs::{Job, JobKind};
use super::native::Natives;
use crate::tlc_output::Outcome;
use rdra_ish_core::lifecycle::{Diag, Target, TransitionSystem};
use std::collections::BTreeSet;

pub(super) fn at_bound(
    ts: &TransitionSystem,
    jobs: &[Job],
    natives: &Natives,
    explored: &Explored,
    proved: &BTreeSet<usize>,
) -> Vec<Diag> {
    let mut out = Vec::new();
    for (job, cone) in jobs.iter().zip(&natives.safety) {
        let (JobKind::Cone(system), Some(cone)) = (&job.kind, cone) else {
            continue;
        };
        out.extend(system.targets.iter().filter_map(|target| {
            let name = match *target {
                Target::Invariant(i) if !proved.contains(&i) => &ts.invariants()[i].name,
                Target::AfterAssert(i) => &ts.after_asserts()[i].name,
                _ => return None,
            };
            (cone.check_verdict(name) == Some(Outcome::Ok))
                .then(|| ts.held_at_bound(*target))
                .flatten()
        }));
    }
    let lassos = jobs
        .iter()
        .zip(&natives.properties)
        .filter_map(|(job, cone)| {
            let (JobKind::PropertyCone(property), Some(cone)) = (&job.kind, cone) else {
                return None;
            };
            let native = natives.whole(property.index).unwrap_or(cone);
            (native.decision.verdict() == Some(Outcome::Ok)).then_some(property.index)
        });
    let steps = (0..ts.properties().len()).filter(|i| explored.verdict(*i) == Some(Outcome::Ok));
    let held: BTreeSet<usize> = lassos.chain(steps).collect();
    out.extend(held.into_iter().filter_map(|i| ts.property_at_bound(i)));
    out
}
