//! `verify --prove`'s bound escalation (#421): a state rule the proof left unproved and BFS
//! passed at the run's instances is checked again on its own cone at one and two instances
//! more per entity. A counterexample there is an error, printed with its trace and the
//! instances it needed, once it is a run of the system at those bounds: one its cone cannot
//! vouch for (a use case run without its event, or more instances than the cone counts) is
//! decided again on the rule's exact cone (`TransitionSystem::recheck`).
//!
//! Each run may hold `GROWTH` times the store the rule's cone held at the run's bounds, and
//! never more than BFS's pool has left (owner decision, #421: managed by memory, with no state
//! count). A run stopped there, by the memory limit, or by the state cap decides nothing.
//!
//! The runs go one at a time, after every other BFS run and the TLC cone runs, so what stops
//! one does not depend on the schedule. Their verdicts stay out of the safety cones', which
//! TLC is compared with at the run's bounds.

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use super::bfs::BfsCone;
use super::jobs::{Job, JobKind};
use crate::state_findings::{render_violation, Finding, Instances, TraceSource};
use rdra_ish_core::lifecycle::{
    has_errors, label_prefix, Bounds, Caps, Cone, Diag, Recheck, RunEnd, Scope, StateDiag, Target,
    TransitionSystem,
};
use rdra_ish_core::{ResolvedProgram, SemanticModel};

/// How many instances past the run's the escalation tries.
const STEPS: u8 = 2;

/// How many times the store its cone held at the run's bounds a rule's run at more instances
/// may hold. On the engine corpus's escalated cases one instance more multiplied the store by
/// 0.4 to 17.9 and two more by 3.5 to 248 (#719, whose packed edge targets shrank the store
/// at the run's bounds, which keeps its edges, more than the runs at more instances, which
/// mostly keep none). 20 lets the runs finish that 10 let finish before #719: those of
/// `z3_int_listing_guard` and its kin at 4 instances (15.1) and `safety_exactly_along` at 3
/// (17.9), while `z3_needs_run_mark` (27.0) and `z3_guarded_null_beside_present` (248) still
/// stop at 4. Before #719, 10 let all but one run finish (`safety_count_guard_order` at 4
/// instances, 10.1, which z3 now proves, #428).
/// Before #719, insurance-claim-ops with its lemma dropped held 34 MB at 2 instances, and at 3
/// its run stopped at 340 MB after about 40 s, where the memory limit alone let it run past
/// 8 GB.
const GROWTH: u64 = 20;

/// Escalates each rule of `unproved` that its safety cone of `jobs` passed (`cones`), prints
/// one `escalated:` line per rule, and an error per counterexample. Returns how many rules a
/// counterexample broke, and how many an exact cone's unvouched counterexample left a tool
/// error (`Recheck::Fault`).
pub(super) fn escalate(
    (program, model): (&ResolvedProgram, &SemanticModel),
    (ts, bounds, scope): (&TransitionSystem, &Bounds, &Scope),
    (jobs, cones): (&[Job], &[Option<BfsCone>]),
    unproved: &BTreeSet<usize>,
    caps: Caps,
) -> (usize, usize) {
    let passed: Vec<(usize, (Instances, u64))> = unproved
        .iter()
        .filter_map(|&i| Some((i, passed_at(ts, jobs, cones, i)?)))
        .collect();
    if passed.is_empty() {
        return (0, 0);
    }
    // One build per bound, shared by the rules; `None` once a bound does not build as `ts`.
    let systems: Vec<Option<TransitionSystem>> = (1..=STEPS)
        .map(|k| grown(bounds, k).and_then(|b| same_system(model, b, scope, ts)))
        .collect();
    let (mut broken, mut faults) = (0, 0);
    for (i, (at, peak)) in passed {
        let inv = &ts.invariants()[i];
        let mut said = Vec::new();
        for system in systems.iter().map_while(Option::as_ref) {
            let caps = match caps.memory {
                Some(pool) => caps.charged_to(pool.with_room(pool.left().min(GROWTH * peak))),
                None => caps,
            };
            // The cone of one rule stops once the rule fails (`explore_cone`); the caps stay
            // plain, since the sub-lifecycle a reduction runs keeps its whole graph.
            let run = system.explore_targets_reduced(&[Target::Invariant(i)], caps);
            let cone = &run.cone_of(Target::Invariant(i)).cone;
            let mut n = cone_instances(system, cone);
            let found = run.verdicts().iter().find(|d| {
                matches!(&d.diag, StateDiag::ConstraintViolated { name, site, .. }
                    if *name == inv.name && *site == inv.site)
            });
            let complete = run.cone_of(Target::Invariant(i)).run.complete;
            // A counterexample the cone cannot vouch for, one that runs a use case without
            // its event or creates more instances than the cone counts, is decided again on
            // the rule's exact cone, which counts every slot: its counterexample is a run of
            // the system at these bounds, and `n` the instances that system has.
            let decided = match found {
                Some(d) if !d.diag.trace().is_none_or(|t| t.vouched(true)) => {
                    let (verdict, refined) = system.recheck_on(Target::Invariant(i), true, caps);
                    n = cone_instances(system, &refined);
                    verdict
                }
                Some(d) => Recheck::Violated(Box::new(d.clone())),
                None if complete => Recheck::Holds,
                None => Recheck::Undecided(Vec::new()),
            };
            match decided {
                Recheck::Violated(d) => {
                    said.push(format!("counterexample at {n} instances"));
                    let text = render_violation(program, model, &d.diag, TraceSource::BfsAt(&n))
                        .expect("a violation renders");
                    eprintln!("{}", Finding::new(&d.diag, &[], text));
                    broken += 1;
                    break;
                }
                Recheck::Undecided(_) => {
                    said.push(format!("not decided at {n} instances"));
                    break;
                }
                // The exact cone's counterexample is not one it vouches for (claim A2): a
                // tool error, counted with the traces that fail their own check.
                Recheck::Fault(d) => {
                    said.push(format!("tool error at {n} instances"));
                    eprintln!("error[TraceFault]: {}", d.diag);
                    faults += 1;
                    break;
                }
                Recheck::Holds => said.push(format!("ok at {n} instances")),
            }
        }
        if said.is_empty() {
            continue;
        }
        println!(
            "escalated: {}{}: {} (BFS on its cone; ok at {at})",
            label_prefix(&inv.label),
            inv.name,
            said.join(", ")
        );
    }
    (broken, faults)
}

/// The instances of each entity of `cone` of `ts`.
fn cone_instances(ts: &TransitionSystem, cone: &Cone) -> Instances {
    Instances::of(&ts.restrict_to(&cone.vars, &cone.keep))
}

/// The instances of rule `i`'s safety cone of `ts` (`cone_instances`) and the store its run held
/// (`BfsCone::Ran::peak`), when BFS passed it: a run to the end that did not violate it, or a
/// cone covered by one that passed. `None` when no cone decided it, or when the run that did
/// was up to symmetry, which measures no store to grow from.
fn passed_at(
    ts: &TransitionSystem,
    jobs: &[Job],
    cones: &[Option<BfsCone>],
    i: usize,
) -> Option<(Instances, u64)> {
    let inv = &ts.invariants()[i];
    let at = jobs.iter().position(|job| {
        matches!(&job.kind, JobKind::Cone(system) if system.targets.contains(&Target::Invariant(i)))
    })?;
    let JobKind::Cone(system) = &jobs[at].kind else {
        unreachable!("a safety cone's job");
    };
    let slots = cone_instances(ts, &system.cone);
    let peak = match cones[at].as_ref()? {
        BfsCone::Ran {
            found,
            rechecks,
            end: RunEnd::Complete,
            peak,
            ..
        } => {
            // Passed: no violation of it, or only ones its exact cone showed spurious
            // (`recheck_cones`).
            let held = |d: &Diag| {
                let name = d.diag.name(&[]);
                (rechecks.iter()).any(|(n, r)| *n == name && matches!(r, Recheck::Holds))
            };
            let violated = found.iter().any(|d| {
                matches!(&d.diag, StateDiag::ConstraintViolated { name, site, .. }
                    if *name == inv.name && *site == inv.site)
                    && !held(d)
            });
            (!violated).then_some(*peak)?
        }
        BfsCone::Covered(by) => match cones[*by].as_ref()? {
            cone @ BfsCone::Ran {
                end: RunEnd::Complete,
                peak,
                ..
            } if cone.passed() => *peak,
            _ => return None,
        },
        // A havoc split measures no store of the cone's own run to grow from.
        BfsCone::Ran { .. } | BfsCone::Proved { .. } | BfsCone::Havoc { .. } => return None,
    };
    (peak > 0).then_some((slots, peak))
}

/// `bounds` with `k` more instances of every entity, the ones `--instances` names included;
/// `None` past 255.
fn grown(bounds: &Bounds, k: u8) -> Option<Bounds> {
    let add = |n: NonZeroU8| n.checked_add(k);
    let mut out = Bounds::uniform(add(bounds.instances)?, bounds.int_max);
    for (id, n) in &bounds.per_entity {
        out.per_entity.insert(id.clone(), add(*n)?);
    }
    Some(out)
}

/// `model` built at `bounds`, when it builds without errors into the system `ts` is at other
/// bounds: the same entities, vars, and rules, so `ts`'s indices are its own.
fn same_system(
    model: &SemanticModel,
    bounds: Bounds,
    scope: &Scope,
    ts: &TransitionSystem,
) -> Option<TransitionSystem> {
    let built = TransitionSystem::build(model, bounds, scope);
    let other = built.ts;
    let same = !has_errors(&built.diags)
        && other.entity_ids().count() == ts.entity_ids().count()
        && ts
            .entity_ids()
            .all(|e| other.entity(e).id == ts.entity(e).id)
        && other.var_ids().count() == ts.var_ids().count()
        && other.invariants().len() == ts.invariants().len()
        && (ts.invariants().iter().zip(other.invariants()))
            .all(|(a, b)| a.name == b.name && a.site == b.site);
    same.then_some(other)
}

#[cfg(test)]
mod tests {
    use super::grown;
    use rdra_ish_core::lifecycle::Bounds;
    use std::num::NonZeroU8;

    fn n(k: u8) -> NonZeroU8 {
        NonZeroU8::new(k).expect("not zero")
    }

    /// Every count grows, the ones `--instances` names too, and none past 255.
    #[test]
    fn grown_bounds_add_to_every_count_and_stop_at_255() {
        let mut bounds = Bounds::uniform(n(1), 5);
        bounds.per_entity.insert("Loan".to_string(), n(3));
        let up = grown(&bounds, 2).expect("fits");
        assert_eq!((up.instances, up.int_max), (n(3), 5));
        assert_eq!(up.per_entity["Loan"], n(5));
        bounds.per_entity.insert("Room".to_string(), n(254));
        assert!(grown(&bounds, 1).is_some());
        assert!(grown(&bounds, 2).is_none());
    }
}
