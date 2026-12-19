//! `verify --prove`'s bound escalation: a state rule the proof left unproved and BFS
//! passed at the run's instances is checked again on its own cone at one and two instances
//! more per entity. A counterexample there is an error, printed with its trace and the
//! instances it needed, once it is a run of the system at those bounds: one its cone cannot
//! vouch for (a use case run without its event, or more instances than the cone counts) is
//! decided again on the rule's exact cone (`TransitionSystem::recheck`).
//!
//! Each run may hold `GROWTH` times the store the rule's cone held at the run's bounds, and
//! never more than BFS's pool has left (owner decision: managed by memory, with no state
//! count). A run stopped there, by the memory limit, or by the state cap decides nothing.
//!
//! The runs go one at a time, after every other BFS run and the TLC cone runs, so what stops
//! one does not depend on the schedule. Their verdicts stay out of the safety cones', which
//! TLC is compared with at the run's bounds.
//!
//! A rule whose run at a bound would be one an earlier rule's already was, and found no
//! violation, takes that run's end instead of running it again (#722, `Clean`).

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use super::bfs::BfsCone;
use super::jobs::{Job, JobKind};
use super::json::VerifyJsonReport;
use crate::state_findings::{Finding, Instances, TraceSource};
use rdra_ish_core::lifecycle::{
    has_errors, label_prefix, Bounds, Caps, Cone, Diag, Invariant, Recheck, RunEnd, Scope,
    StateDiag, Target, TransitionSystem,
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
    mut json: Option<&mut VerifyJsonReport>,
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
    // By bound, the runs so far that found no violation (#722).
    let mut clean: Vec<Vec<Clean>> = systems.iter().map(|_| Vec::new()).collect();
    let (mut broken, mut faults) = (0, 0);
    for (i, (at, peak)) in passed {
        let inv = &ts.invariants()[i];
        let target = Target::Invariant(i);
        let mut said = Vec::new();
        for (system, clean) in systems.iter().map_while(Option::as_ref).zip(&mut clean) {
            let room = caps.memory.map(|pool| pool.left().min(GROWTH * peak));
            let caps = match (caps.memory, room) {
                (Some(pool), Some(room)) => caps.charged_to(pool.with_room(room)),
                _ => caps,
            };
            let (decided, n) = decide(clean, system, (inv, target), room, caps);
            match decided {
                Recheck::Violated(d) => {
                    said.push(format!("counterexample at {n} instances"));
                    let finding = Finding::rendered(
                        program,
                        model,
                        &d.diag,
                        TraceSource::BfsAt(&n),
                        json.is_some(),
                    )
                    .expect("a violation renders");
                    eprintln!("{finding}");
                    if let Some(json) = json.as_deref_mut() {
                        json.escalated_violation(finding, &n);
                    }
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
        textln!(
            json.is_none(),
            "escalated: {}{}: {} (BFS on its cone; ok at {at})",
            label_prefix(&inv.label),
            inv.name,
            said.join(", ")
        );
    }
    (broken, faults)
}

/// Rule `target`'s verdict on its cone of `system` in `room` under `caps`, with the
/// instances it names: the end of a run among `clean` that is the rule's own, or else the
/// rule's run, kept in `clean` when it found no violation.
fn decide(
    clean: &mut Vec<Clean>,
    system: &TransitionSystem,
    (inv, target): (&Invariant, Target),
    room: Option<u64>,
    caps: Caps,
) -> (Recheck, Instances) {
    if let Some(taken) = Clean::taken(clean, system, target, room, caps) {
        let decided = match taken.complete {
            true => Recheck::Holds,
            false => Recheck::Undecided(Vec::new()),
        };
        return (decided, cone_instances(system, &system.target_cone(target)));
    }
    let (decided, ended) = run_alone(system, inv, target, caps);
    clean.extend(Clean::of(ended, room, caps));
    decided
}

/// Rule `target`'s run on its cone of `system` under `caps`, and what it decides with the
/// instances its counterexample needs; the run's own end, for `Clean::of`.
fn run_alone(
    system: &TransitionSystem,
    inv: &Invariant,
    target: Target,
    caps: Caps,
) -> ((Recheck, Instances), Option<(TransitionSystem, bool)>) {
    // The cone of one rule stops once the rule fails (`explore_cone`); the caps stay
    // plain, since the sub-lifecycle a reduction runs keeps its whole graph.
    let run = system.explore_targets_reduced(&[target], caps);
    let cone_run = run.cone_of(target);
    let mut n = cone_instances(system, &cone_run.cone);
    let violates = |d: &&Diag| {
        matches!(&d.diag, StateDiag::ConstraintViolated { name, site, .. }
            if *name == inv.name && *site == inv.site)
    };
    let found = run.verdicts().iter().find(violates);
    // The run's own violation of the rule, before its cone's verdict read it. The verdict
    // drops one it could not vouch for and could not decide again on the exact cone (a cap,
    // the memory limit, a fault), and the run itself may still have reached the end, since it
    // stops only once every check its system holds failed.
    let raw = cone_run.run.diags.iter().any(|d| violates(&d));
    let complete = cone_run.run.complete;
    debug_assert!(
        planned_system(system, target, caps) == cone_run.run.system,
        "Clean::taken plans the system explore_targets_reduced explores"
    );
    // The run's system and end, when it found no violation of any check it held: its
    // diagnostics are the caps that stopped it, if any.
    let ended = (cone_run.run.diags.iter())
        .all(|d| d.diag.stopped_why().is_some())
        .then(|| (cone_run.run.system.clone(), complete));
    // A counterexample the cone cannot vouch for, one that runs a use case without
    // its event or creates more instances than the cone counts, is decided again on
    // the rule's exact cone, which counts every slot: its counterexample is a run of
    // the system at these bounds, and `n` the instances that system has.
    // A violation the verdict did not keep is decided there too: the end of the run says
    // nothing of a rule it violated.
    let decided = match found {
        Some(d) if d.diag.trace().is_none_or(|t| t.vouched(true)) => {
            Recheck::Violated(Box::new(d.clone()))
        }
        None if !raw && complete => Recheck::Holds,
        None if !raw => Recheck::Undecided(Vec::new()),
        Some(_) | None => {
            let (verdict, refined) = system.recheck_on(target, true, caps);
            n = cone_instances(system, &refined);
            verdict
        }
    };
    ((decided, n), ended)
}

/// A rule's run at one bound that found no violation of any check its system held: its
/// system, explored as `explore_targets_reduced` planned it, the room it had (`None` with no
/// memory limit), and whether it reached the end (#722).
///
/// Another rule whose run at that bound would explore the same system in the same room ends
/// the same way: `explore_targets_reduced` runs a check's cone with every check its system
/// holds, until each has failed (`ConePlan`), so the run is a function of the system, the
/// caps, and the room alone, not of which rule asked. It found no violation of the other
/// rule either, so that rule holds when the run reached the end and is not decided when it
/// stopped: what its own run would say. A run under a deadline is not a function of these,
/// and is never taken.
struct Clean {
    room: Option<u64>,
    system: TransitionSystem,
    complete: bool,
}

impl Clean {
    /// The entry for a run that found no violation, unless `caps` has a deadline.
    fn of(ended: Option<(TransitionSystem, bool)>, room: Option<u64>, caps: Caps) -> Option<Clean> {
        let (system, complete) = ended.filter(|_| caps.deadline.is_none())?;
        Some(Clean {
            room,
            system,
            complete,
        })
    }

    /// The run among `clean` that rule `target`'s run of `system` in `room` would be. The
    /// system is the one `explore_targets_reduced` plans for a check target alone: its cone,
    /// reduced by its seed under caps without views (`plan_cone`). Planning is cheap next to
    /// the run (under a millisecond on #722's model), and is only done when some run may match.
    fn taken<'a>(
        clean: &'a [Clean],
        system: &TransitionSystem,
        target: Target,
        room: Option<u64>,
        caps: Caps,
    ) -> Option<&'a Clean> {
        if caps.deadline.is_some() || !clean.iter().any(|c| c.room == room) {
            return None;
        }
        let planned = planned_system(system, target, caps);
        clean.iter().find(|c| c.room == room && c.system == planned)
    }
}

/// The system `explore_targets_reduced(&[target], caps)` explores for check `target`.
fn planned_system(system: &TransitionSystem, target: Target, caps: Caps) -> TransitionSystem {
    let cone = system.target_cone(target);
    system.reduced_cone(&cone, [system.target_seed(target)], caps.without_views())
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
        // A havoc split, or the cone's value classes, measures no store of the cone's own
        // run to grow from.
        BfsCone::Ran { .. }
        | BfsCone::Proved { .. }
        | BfsCone::Havoc { .. }
        | BfsCone::Classes { .. } => return None,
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
    use super::{decide, grown, Clean};
    use rdra_ish_core::build_model;
    use rdra_ish_core::lifecycle::{Bounds, Caps, Recheck, Scope, Target, TransitionSystem};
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

    /// Orders that climb a to d, two rules on their status that hold, and one on a lamp.
    const SHARED: &str = r#"
entity Order "o" { id: Int @pk  status: Enum(a, b, c, d, e, f) @default(a) }
entity Lamp "l" { id: Int @pk  state: Enum(on, off, broken) @default(off) }
usecase Place "p"
usecase Up "u"
usecase Mid "m"
usecase Top "t"
usecase Install "i"
usecase Switch "s"
creates(Place, Order)
creates(Install, Lamp)
transitions(Up, Order.status, a -> b)
transitions(Mid, Order.status, b -> c)
transitions(Top, Order.status, c -> d)
transitions(Switch, Lamp.state, off -> on)
forbidden(Order, status == e)
forbidden(Order, status == f)
forbidden(Lamp, state == broken)
"#;

    fn system(src: &str) -> TransitionSystem {
        let (ast, errors) = rdra_ish_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let (model, diags) = build_model(&ast);
        assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
        TransitionSystem::build(&model, Bounds::uniform(n(2), 5), &Scope::ALL).ts
    }

    /// What `escalate` prints of rule `i`'s verdict at one bound with no memory limit, and
    /// how many runs `clean` keeps after it.
    fn outcome(ts: &TransitionSystem, i: usize, caps: Caps, clean: &mut Vec<Clean>) -> String {
        let rule = (&ts.invariants()[i], Target::Invariant(i));
        let (decided, n) = decide(clean, ts, rule, None, caps);
        let decided = match decided {
            Recheck::Holds => "ok",
            Recheck::Undecided(_) => "not decided",
            Recheck::Violated(_) => "counterexample",
            Recheck::Fault(_) => "tool error",
        };
        format!("{decided} at {n} instances; kept {}", clean.len())
    }

    /// Two rules on one cone share its run: the second takes the first's end, ran to the end
    /// or stopped at the state cap, and says what its own run says. The lamp's rule, on a
    /// cone of its own, runs.
    #[test]
    fn a_rule_takes_the_clean_run_of_an_earlier_rule_on_its_cone() {
        let ts = system(SHARED);
        for (caps, decided) in [
            (Caps::new(usize::MAX, usize::MAX), "ok"),
            (Caps::new(usize::MAX, 4), "not decided"),
        ] {
            let caps = caps.without_views();
            let mut clean = Vec::new();
            let first = outcome(&ts, 0, caps, &mut clean);
            assert_eq!(first, format!("{decided} at 2 instances; kept 1"));
            // Taken, not run: `clean` does not grow.
            let second = outcome(&ts, 1, caps, &mut clean);
            assert_eq!(second, first);
            let own = outcome(&ts, 1, caps, &mut Vec::new());
            assert_eq!(own, first);
            // The lamp's cone is another system: it runs and is kept beside the orders'.
            let lamp = outcome(&ts, 2, caps, &mut clean);
            assert_eq!(lamp, format!("{decided} at 2 instances; kept 2"));
        }
    }

    /// A run that found a violation of any check its system holds is not kept: the rule after
    /// it on the same cone runs on its own.
    #[test]
    fn a_run_that_found_a_violation_is_not_taken() {
        let ts = system(&format!("{SHARED}forbidden(Order, status == d)\n"));
        let caps = Caps::new(usize::MAX, usize::MAX).without_views();
        let mut clean = Vec::new();
        assert_eq!(
            outcome(&ts, 0, caps, &mut clean),
            "ok at 2 instances; kept 0"
        );
        assert_eq!(
            outcome(&ts, 1, caps, &mut clean),
            "ok at 2 instances; kept 0"
        );
        assert_eq!(
            outcome(&ts, 3, caps, &mut clean),
            "counterexample at 2 instances; kept 0"
        );
    }
}
