//! Value classes (rule Q1, docs/cli-reference.md "Value classes"): a safety cone that no other
//! route decided, decided again on its value classes. The cone is rewritten before its
//! reduction (`TransitionSystem::value_classes_cone`), so that each choice of a column only
//! literal atoms read keeps one value per class the atoms tell apart. The rewritten cone
//! reaches the same verdict on every check, and each of its counterexamples is a run of the
//! cone, but it reaches fewer states, so the count it prints is not the cone's.
//!
//! Decision A1 (2026-12-07): the printed count of a cone that decides today does not change.
//! So the retry runs last, after BFS, the havoc split, the run up to symmetry, the recheck of
//! an unvouched counterexample, and the proof (`decide_by_proof`) have each had the cone, and
//! only on a cone they all left undecided before a violation. A retry that does not decide
//! leaves the cone's verdict and line as they were.
//!
//! The rewritten cone goes first to the symbolic engine, which decides it from its set when
//! every check holds. Otherwise it runs explicitly, stopped once every check fails, with the
//! whole room of the pool, but only when it may fit where the cone's run stopped: the engine
//! counted it below the states that run stored, or could not count it. A count the engine's
//! cost guard stopped runs explicitly up to the cost cap first (`FromSet::CostCap`): past it
//! the engine decides the cone without the guard, or the cone runs as when the engine could
//! not count it.
//!
//! The TLA+ module of the cone is the cone's own (`-o`, `--with-tlc`): the rewrite is native
//! only, and TLC on the module checks the cone itself, whose verdict the rewritten cone
//! shares.

use std::time::Instant;

use super::bfs::BfsCone;
use super::jobs::{Job, JobKind};
use rdra_ish_core::lifecycle::{Caps, ComponentRun, Diag, FromSet, RunEnd, TransitionSystem};

/// Each safety cone of `cones` that nothing decided before a violation, decided on its value
/// classes where they decide it; and the vacuous checks those runs show.
pub(super) fn value_classes(
    ts: &TransitionSystem,
    jobs: &[Job],
    mut cones: Vec<Option<BfsCone>>,
    caps: Caps,
) -> (Vec<Option<BfsCone>>, Vec<Diag>) {
    let mut vacuous = Vec::new();
    for (at, job) in jobs.iter().enumerate() {
        let JobKind::Cone(me) = &job.kind else {
            continue;
        };
        let stopped_at = match &cones[at] {
            Some(
                cone @ BfsCone::Ran {
                    found,
                    faults,
                    end: RunEnd::Capped,
                    states,
                    ..
                },
            ) if cone.verdict().is_none() && found.is_empty() && faults.is_empty() => *states,
            _ => continue,
        };
        let started = Instant::now();
        let seeds = me.targets.iter().map(|t| ts.target_seed(*t));
        let Some(classes) = ts.value_classes_cone(&me.cone, seeds, caps) else {
            stats(&job.module, "none", started);
            continue;
        };
        let alone = caps.alone().until_all_violated();
        let explicit = |run: ComponentRun| {
            let verdict = BfsCone::of(ts, me, &run);
            verdict.verdict()?;
            let found = (me.targets.iter())
                .filter_map(|t| ts.vacuity(*t, &run))
                .collect();
            Some((Some(Box::new(verdict)), run.states.len(), found))
        };
        let decided = match ts.from_set(&classes.system, caps, &me.targets) {
            FromSet::Decided(states) => Some((None, states, Vec::new())),
            FromSet::Counted(n) if n > stopped_at as u128 => {
                stats(
                    &job.module,
                    &format!("past_stop count={n} stopped={stopped_at}"),
                    started,
                );
                continue;
            }
            FromSet::Counted(_) | FromSet::Unknown => explicit(classes.system.clone().run(alone)),
            FromSet::CostCap(cap) => {
                let run = (classes.system.clone()).run(alone.with_states(cap));
                match run.past_cost_cap(cap) {
                    false => explicit(run),
                    true => {
                        drop(run);
                        match ts.from_set_past_cost_cap(&classes.system, caps, &me.targets) {
                            Some(states) => Some((None, states, Vec::new())),
                            None => explicit(classes.system.clone().run(alone)),
                        }
                    }
                }
            }
        };
        let Some((run, states, found)) = decided else {
            stats(&job.module, "undecided", started);
            continue;
        };
        stats(
            &job.module,
            &format!(
                "decided by={} states={states} lumped={}",
                if run.is_some() { "bfs" } else { "set" },
                (classes.lumped.iter())
                    .map(|l| format!(
                        "{}:{}->{}",
                        classes.system.var_name(l.var),
                        l.values,
                        l.classes
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            started,
        );
        vacuous.extend(found);
        cones[at] = Some(BfsCone::Classes {
            run,
            states,
            before: me.system.count_from_set(caps.memory),
        });
    }
    (cones, vacuous)
}

/// Under `RDRA_ISH_CLASSES_STATS`, one line on stderr per cone the retry looked at.
fn stats(module: &str, what: &str, started: Instant) {
    if std::env::var_os("RDRA_ISH_CLASSES_STATS").is_some() {
        eprintln!(
            "classes: {module}: {what} ms={:.1}",
            started.elapsed().as_secs_f64() * 1e3
        );
    }
}
