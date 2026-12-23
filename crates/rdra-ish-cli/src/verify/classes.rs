//! Value classes (rule Q1, docs/cli-reference.md "Value classes"): a safety cone that no other
//! route decided, decided again on its value classes. The cone is rewritten before its
//! reduction (`TransitionSystem::value_classes_cone`), so that each choice of a column only
//! literal atoms read keeps one value per class the atoms tell apart. The rewritten cone
//! reaches the same verdict on every check, and each of its counterexamples is a run of the
//! cone, but it reaches fewer states, so the count it prints is not the cone's.
//!
//! A `verify` that writes no TLA+ module cuts every cone to its value classes before any run
//! (`Caps::class_cut`), so the retry has nothing left to cut there. It is for a run under `-o`
//! or `--with-tlc`, whose cones run whole, as TLC checks them. It runs last, after BFS, the
//! havoc split, the run up to symmetry, the recheck of an unvouched counterexample, and the
//! proof (`decide_by_proof`) have each had the cone, and only on a cone they all left undecided
//! before a violation. A retry that does not decide leaves the cone's verdict and line as they
//! were.
//!
//! The rewritten cone goes first to the symbolic engine, which decides it from its set when
//! every check holds. Otherwise it runs explicitly, stopped once every check fails, with the
//! whole room of the pool, but only when it may fit where the cone's run stopped: the engine
//! counted it below the states that run stored, or could not count it. A count the engine's
//! cost guard stopped runs explicitly first under caps that stop it where explicit BFS cannot
//! finish it (`FromSet::Capped`, `guard_capped`): past them, or at the memory limit, the
//! engine decides the cone without the guard, or the cone runs as when the engine could not
//! count it.
//!
//! The TLA+ module of the cone is the cone's own (`-o`, `--with-tlc`): the rewrite is native
//! only, and TLC on the module checks the cone itself, whose verdict the rewritten cone
//! shares.

use std::collections::BTreeMap;
use std::time::Instant;

use super::bfs::{crowded, recheck_cones, BfsCone};
use super::jobs::{Job, JobKind};
use rdra_ish_core::lifecycle::{
    Capped, Caps, Checks, ComponentRun, Diag, EngineStop, FromSet, Recheck, RunEnd, Target,
    TransitionSystem,
};

/// Each safety cone of `cones` that nothing decided before a violation, decided on its value
/// classes where they decide it; and the vacuous checks those runs show.
pub(super) fn value_classes(
    ts: &TransitionSystem,
    jobs: &[Job],
    mut cones: Vec<Option<BfsCone>>,
    caps: Caps,
    mut rechecked: BTreeMap<Target, Recheck>,
) -> (Vec<Option<BfsCone>>, Vec<Diag>) {
    let mut vacuous = Vec::new();
    for (at, job) in jobs.iter().enumerate() {
        let JobKind::Cone(me) = &job.kind else {
            continue;
        };
        if me.lumped {
            continue;
        }
        let (stopped_at, cannot_finish) = match &cones[at] {
            Some(
                cone @ BfsCone::Ran {
                    found,
                    faults,
                    end: RunEnd::Capped,
                    states,
                    ..
                },
            ) if cone.verdict().is_none() && found.is_empty() && faults.is_empty() => {
                (*states, cone.work().is_some_and(|w| w.cannot_finish()))
            }
            _ => continue,
        };
        let started = Instant::now();
        let seeds = me.targets.iter().map(|t| ts.target_seed(*t));
        let Some(classes) = ts.value_classes_cone(&me.cone, seeds, caps) else {
            stats(&job.module, "none", started);
            continue;
        };
        let alone = caps.alone().until_all_violated();
        let after = |engine: EngineStop| {
            (classes.system.clone()).run_after_engine(alone, Checks::All, engine)
        };
        // What a retry the engine's work budget left undecided says of the cone.
        let mut over_work = None;
        let mut explicit = |run: ComponentRun| {
            let mut verdict = BfsCone::of(ts, me, &run);
            let states = run.states.len() as u128;
            let found = (me.targets.iter())
                .filter_map(|t| ts.vacuity(*t, &run))
                .collect();
            drop(run);
            recheck_cones(ts, [&mut verdict], caps, &mut rechecked);
            if verdict.verdict().is_none() {
                over_work = verdict.work();
                return None;
            }
            Some((Some(Box::new(verdict)), states, found))
        };
        // Where the cone's run stopped short of what explicit BFS can finish, the rewritten
        // cone may still fit there.
        let fits = match cannot_finish {
            true => stopped_at.max(classes.system.most_explicit(alone) as u128),
            false => stopped_at,
        };
        let decided = match ts.from_set(&classes.system, caps, &me.targets) {
            FromSet::Decided(states) => Some((None, states, Vec::new())),
            FromSet::Counted(n) if n > fits => {
                stats(
                    &job.module,
                    &format!("past_stop count={n} stopped={stopped_at}"),
                    started,
                );
                continue;
            }
            FromSet::Counted(_) => explicit(after(EngineStop::default())),
            FromSet::Unknown(engine) => explicit(after(engine)),
            FromSet::Capped => {
                let sys = &classes.system;
                let Capped { run, past, .. } = sys.run_capped(alone, |caps| sys.clone().run(caps));
                // A run that stops at the memory limit of the pass's pool goes to the engine too.
                match past || crowded(&run) {
                    false => explicit(run),
                    true => {
                        drop(run);
                        match ts.from_set_past_room(&classes.system, caps, &me.targets) {
                            Ok(states) => Some((None, states, Vec::new())),
                            Err(engine) => explicit(after(engine.after_capped(past))),
                        }
                    }
                }
            }
        };
        let Some((run, states, found)) = decided else {
            stats(&job.module, "undecided", started);
            if let Some(BfsCone::Ran { work, .. }) = &mut cones[at] {
                *work = work.or(over_work);
            }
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
            before: me.system.count_from_set(caps),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tlc_output::Outcome;
    use crate::verify::cone_jobs;
    use rdra_ish_core::lifecycle::{Bounds, QuotientCache, Scope};
    use rdra_ish_emit::tla::TlaNames;
    use std::num::NonZeroU8;

    const DOC: &str = r#"
variation Kind "Kind" { a "a" b "b" c "c" d "d" e "e" f "f" g "g" }
entity Doc "Doc" {
  id: Int @pk
  status: Enum(draft, final, bad, other) @default(draft)
  kind: Kind
  seen: Bool @default(false)
}
usecase Write "Write"
usecase Review "Review"
usecase Finalize "Finalize"
usecase Reject "Reject"
event Ev "Ev"
creates(Write, Doc)
sets(Review, Doc.seen == true)
raises(Review, Ev)
triggers(Ev, Finalize)
transitions(Finalize, Doc.status, draft -> final)
transitions(Reject, Doc.status, draft -> bad)
forbidden(Doc, status == final, kind in (a,b,c,d))
"#;
    const OTHER_CHECKS: &str = r#"
forbidden(Doc, status == bad, kind in (a,b,c,d))
forbidden(Doc, status == other, kind in (a,b,c,d))
"#;

    fn retry_after_seven_states(extra_checks: &str, caps: Caps) -> BfsCone {
        let (ast, errors) = rdra_ish_syntax::parse(&format!("{DOC}{extra_checks}"));
        assert!(errors.is_empty(), "{errors:?}");
        let (model, diags) = rdra_ish_core::build_model(&ast);
        assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
        let bounds = Bounds::uniform(NonZeroU8::MIN, 5);
        let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
        let jobs = cone_jobs(
            &ts,
            &TlaNames::new(&ts),
            &ts.targets(),
            &mut Default::default(),
            caps,
            &QuotientCache::new(),
            None,
        );
        assert_eq!(jobs.len(), 1);
        let JobKind::Cone(me) = &jobs[0].kind else {
            panic!("expected one safety cone");
        };
        let run = me
            .system
            .clone()
            .run(caps.with_states(7).until_all_violated());
        let stopped = BfsCone::of(&ts, me, &run);
        assert_eq!(stopped.verdict(), None);
        let (mut cones, _) = value_classes(&ts, &jobs, vec![Some(stopped)], caps, BTreeMap::new());
        match cones.pop().flatten() {
            Some(cone @ BfsCone::Classes { run: Some(_), .. }) => cone,
            _ => panic!("expected an explicit value-class retry"),
        }
    }

    #[test]
    fn a_vouched_violation_does_not_pass_an_event_candidate() {
        let cone =
            retry_after_seven_states(OTHER_CHECKS, Caps::VERIFY.with_states(7).without_views());
        assert_eq!(cone.check_verdict("Forbidden_Doc_0"), None);
        assert_eq!(
            cone.check_verdict("Forbidden_Doc_1"),
            Some(Outcome::Counterexample)
        );
        assert_eq!(cone.check_verdict("Forbidden_Doc_2"), Some(Outcome::Ok));
        assert_eq!(cone.violations().count(), 1);
        let line = cone.line("Cone_Doc", &[], &[], Vec::new());
        assert!(line.contains("before value classes"), "{line}");
        assert!(line.contains("note: Forbidden_Doc_0:"), "{line}");
        assert!(line.contains("event's raisers: not decided"), "{line}");
    }

    #[test]
    fn a_lone_event_candidate_is_rechecked_before_discarding_the_retry() {
        let cone = retry_after_seven_states("", Caps::VERIFY.without_views());
        assert_eq!(
            cone.check_verdict("Forbidden_Doc_0"),
            Some(Outcome::Counterexample)
        );
        let d = cone.violations().next().expect("the exact counterexample");
        let trace = d.diag.trace().unwrap();
        assert!(trace.vouched(false));
        assert!(trace.steps.iter().any(|s| s.action == "Review"));
    }
}
