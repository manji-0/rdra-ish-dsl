use super::bfs::{Bfs, Explored, Safety};
use super::report::Temporal;
use crate::prove::ProofTally;
use anyhow::{bail, Result};
use rdra_ish_core::lifecycle::BoundsLine;

/// What TLC adds to the end of a `--with-tlc` run.
#[derive(Default)]
pub(super) struct TlcEnd {
    /// TLC runs that failed without a model violation.
    pub(super) tool_errors: usize,
    /// Checks the two engines decide differently.
    pub(super) disagreements: usize,
}

/// What the `result:` line says of the whole run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum RunResult {
    Ok,
    /// Nothing failed, but a cap, the budget, `--deny-unproved`, or a lemma neither proved nor
    /// checked by a cone left something undecided.
    NotDecided,
    Counterexample,
    ToolError,
}

impl RunResult {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            RunResult::Ok => "ok",
            RunResult::NotDecided => "not decided",
            RunResult::Counterexample => "counterexample",
            RunResult::ToolError => "tool_error",
        }
    }
}

/// A count that fails the run, and what it counts.
struct Failure {
    count: usize,
    /// A tool error, not a finding of the model.
    tool: bool,
    what: &'static str,
}

/// How a run ends.
pub(super) struct End {
    pub(super) bfs: Bfs,
    pub(super) explored: Explored,
    /// What BFS decided of the safety cones.
    pub(super) safety: Safety,
    /// What the native checker decided of `always`, `eventually`, and `leads_to`.
    pub(super) temporal: Temporal,
    pub(super) tlc: TlcEnd,
    pub(super) deny_undecided: bool,
    /// What `--prove` proved, when it ran.
    pub(super) proof: Option<ProofTally>,
    /// Rules BFS violated at more instances than the run's, checked there because the proof
    /// left them unproved (`escalate`).
    pub(super) escalated: usize,
    /// Modules the print-time checks fault (`report::PrintFaults`): a tool bug, whether or
    /// not TLC was to run them.
    pub(super) print_faults: usize,
    /// Lemmas the proof left unproved that no cone of the run checks (`lemmas.rs`): not
    /// decided.
    pub(super) unchecked_lemmas: usize,
    /// Checks that hold on a run that lacks a number which may break them (`at_bound.rs`): not
    /// decided under `--deny-undecided` alone.
    pub(super) at_bound: usize,
}

impl End {
    /// The verdict the `result:` line states for the whole run, so that `ok` means exit 0 with
    /// nothing undecided: a tool error first, then a failure (a violation, or a state-model or
    /// `can_reach` error of BFS), then anything a cap, the budget, `--deny-unproved`, or a
    /// lemma neither proved nor checked by a cone left undecided.
    pub(super) fn result(&self, undecided: usize) -> RunResult {
        let count = |tool: bool| -> usize {
            (self.failures().iter())
                .filter(|f| f.tool == tool)
                .map(|f| f.count)
                .sum()
        };
        let (tool, failed) = (count(true), count(false));
        let at_bound = if self.deny_undecided {
            self.at_bound
        } else {
            0
        };
        let open = self.open(undecided) + self.unproved_denied() + at_bound;
        match (tool, failed, open) {
            (0, 0, 0) => RunResult::Ok,
            (0, 0, _) => RunResult::NotDecided,
            (0, _, _) => RunResult::Counterexample,
            _ => RunResult::ToolError,
        }
    }

    /// What a cap, a limit, or the budget left undecided, a lemma no engine decided included.
    fn open(&self, undecided: usize) -> usize {
        self.capped() + undecided + self.unchecked_lemmas
    }

    /// Whether a run of the same inputs would end the same way: every check is decided and no
    /// tool failed, whether or not a check found a violation, whose `result` hides what is
    /// open. A rule the proof leaves unproved is settled: z3 stops at a count of its own
    /// steps, not at a time.
    pub(super) fn settled(&self, undecided: usize) -> bool {
        self.open(undecided) == 0 && self.failures().iter().all(|f| !f.tool || f.count == 0)
    }

    /// Each count that fails the run, in the order the failure message lists them.
    fn failures(&self) -> [Failure; 11] {
        let failure = |count, tool, what| Failure { count, tool, what };
        [
            failure(
                self.bfs.errors,
                false,
                "state-model error(s) from BFS on the entity cones",
            ),
            failure(
                self.bfs.reach_errors,
                false,
                "can_reach error(s) from BFS on their cones",
            ),
            failure(
                self.safety.violated,
                false,
                "invariant or after-assert violation(s)",
            ),
            failure(
                self.escalated,
                false,
                "invariant or after-assert violation(s) at more instances than the run's",
            ),
            failure(
                self.explored.violated + self.temporal.violated,
                false,
                "property violation(s)",
            ),
            failure(
                self.temporal.faults
                    + self.safety.faults
                    + self.explored.faults
                    + self.bfs.trace_faults,
                true,
                "counterexample(s) or trace(s) that fail their own check (a tool bug)",
            ),
            failure(
                self.safety.closure_faults,
                true,
                "safety cone(s) whose stored graph fails its closure check (a tool bug)",
            ),
            failure(
                self.print_faults,
                true,
                "TLA+ module(s) the print-time checks fault (a tool bug)",
            ),
            failure(
                self.tlc.disagreements,
                true,
                "check(s) the native checker and TLC decide differently (a tool bug)",
            ),
            failure(
                self.tlc.tool_errors,
                true,
                "TLC run(s) that failed without a model violation",
            ),
            failure(
                self.proof.as_ref().map_or(0, |p| p.faults),
                true,
                "check(s) of the proof's output that failed (a tool bug)",
            ),
        ]
    }

    /// Findings a cone stopped at the state cap left.
    fn capped(&self) -> usize {
        self.bfs.capped + self.explored.capped + self.safety.capped + self.temporal.capped
    }

    /// Whether the symbolic engine's work budget is a reason for one of `capped`.
    fn over_work(&self) -> bool {
        self.bfs.over_work
            || self.explored.over_work
            || self.safety.over_work
            || self.temporal.over_work
    }

    /// Rules left unproved when `--deny-unproved` makes that fail the run.
    fn unproved_denied(&self) -> usize {
        self.proof
            .as_ref()
            .filter(|p| p.deny_unproved)
            .map_or(0, |p| p.unproved)
    }

    pub(super) fn finish(&self, line: &BoundsLine, undecided: &[String], text: bool) -> Result<()> {
        if text && !undecided.is_empty() {
            println!(
                "not checked: {} not decided",
                match undecided.len() {
                    1 => "1 temporal property".to_string(),
                    n => format!("{n} temporal properties"),
                }
            );
            for u in undecided {
                println!("{u}");
            }
        }
        let failed: Vec<String> = (self.failures().iter())
            .filter(|f| f.count > 0)
            .map(|f| format!("{} {}", f.count, f.what))
            .collect();
        if !failed.is_empty() {
            bail!("verification failed: {}", failed.join(" and "));
        }
        // The work budget is named only when it is why a cone was left open.
        let (one_capped, many_capped) = match self.over_work() {
            true => (
                "finding a cone stopped at the symbolic engine's work budget (--work) or the state cap left",
                "findings a cone stopped at the symbolic engine's work budget (--work) or the state cap left",
            ),
            false => (
                "finding a cone stopped at the state cap left",
                "findings a cone stopped at the state cap left",
            ),
        };
        let open = [
            (self.capped(), one_capped, many_capped),
            (
                undecided.len(),
                "temporal property the budget left",
                "temporal properties the budget left",
            ),
            (
                self.unchecked_lemmas,
                "lemma no cone checked and the proof left",
                "lemmas no cone checked and the proof left",
            ),
        ]
        .iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many }))
        .collect::<Vec<_>>();
        if !open.is_empty() {
            let what = format!("{} undecided", open.join(" and "));
            if self.deny_undecided {
                bail!("verification incomplete: {what} (--deny-undecided)");
            }
            eprintln!("warning: {what}; the OK line holds only for what was decided (--deny-undecided fails the run)");
        }
        if self.at_bound > 0 {
            let what = match self.at_bound {
                1 => "1 check holds".to_string(),
                n => format!("{n} checks hold"),
            };
            if self.deny_undecided {
                bail!("verification incomplete: {what} at the bound alone (--deny-undecided)");
            }
            eprintln!("warning: {what} at the bound alone, where the run lacks a number that may break them (--deny-undecided fails the run)");
        }
        match &self.proof {
            Some(p) if p.unproved > 0 && p.deny_unproved => {
                bail!(
                    "verification incomplete: {} of {} rules unproved {} (--deny-unproved)",
                    p.unproved,
                    p.rules,
                    p.claim.as_str()
                );
            }
            Some(p) => textln!(text, "{}; {}", line.ok(), p.clause()),
            None => textln!(text, "{}", line.ok()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end() -> End {
        End {
            bfs: Bfs::default(),
            explored: Explored::default(),
            safety: Safety::default(),
            temporal: Temporal::default(),
            tlc: TlcEnd::default(),
            deny_undecided: false,
            proof: None,
            escalated: 0,
            print_faults: 0,
            unchecked_lemmas: 0,
            at_bound: 0,
        }
    }

    /// A module the print-time checks fault is a tool error, with or without TLC.
    #[test]
    fn a_print_fault_is_a_tool_error() {
        let mut faulty = end();
        faulty.print_faults = 1;
        faulty.bfs.errors = 1;
        assert_eq!(faulty.result(0), RunResult::ToolError);
        let err = faulty
            .finish(
                &BoundsLine::verify(rdra_ish_core::lifecycle::Bounds::VERIFY, None),
                &[],
                true,
            )
            .expect_err("the run fails");
        assert!(
            err.to_string()
                .contains("1 TLA+ module(s) the print-time checks fault (a tool bug)"),
            "{err}"
        );
    }

    /// A deadlock's, a `can_reach` failure's, or a witness's trace that fails to replay is a
    /// fault of the tool (claim N16 of docs/theory/claims.md): the run's result is
    /// `tool_error`, as for a `LiftFault`, and never a finding about the model.
    #[test]
    fn a_trace_fault_is_a_tool_error() {
        assert_eq!(end().result(0), RunResult::Ok);
        let mut faulty = end();
        faulty.bfs.trace_faults = 1;
        assert_eq!(faulty.result(0), RunResult::ToolError);
        faulty.bfs.errors = 1;
        assert_eq!(
            faulty.result(0),
            RunResult::ToolError,
            "a tool error comes first"
        );
        let mut failed = end();
        failed.bfs.errors = 1;
        assert_eq!(failed.result(0), RunResult::Counterexample);
    }

    #[test]
    fn value_class_faults_fail_the_run() {
        use crate::tlc_output::Outcome;
        use crate::verify::{cone_jobs, report_bfs_cones, BfsCone, JobKind};
        use rdra_ish_core::lifecycle::{
            Bounds, Caps, Diag, LassoFault, QuotientCache, Scope, StateDiag, TransitionSystem,
        };
        use rdra_ish_emit::tla::TlaNames;
        use std::path::Path;

        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples/formal-verification/check_unmet.rdra");
        let project = rdra_ish_core::load_project(&[sample], None).unwrap();
        let ts = TransitionSystem::build(&project.model, Bounds::VERIFY, &Scope::ALL).ts;
        let jobs = cone_jobs(
            &ts,
            &TlaNames::new(&ts),
            &ts.targets(),
            &mut Default::default(),
            Caps::VERIFY,
            &QuotientCache::new(),
            None,
        );
        let JobKind::Cone(me) = &jobs[0].kind else {
            panic!("expected a safety cone");
        };
        let mut run = me.system.clone().run(Caps::VERIFY);
        assert!(run.complete);
        run.diags.clear();
        let closure = BfsCone::of(&ts, me, &run);
        run.diags.push(Diag {
            entities: Vec::new(),
            diag: StateDiag::LiftFault {
                name: ts.invariants()[0].name.clone(),
                site: ts.invariants()[0].site.clone(),
                fault: LassoFault::Satisfies,
            },
        });
        let lift = BfsCone::of(&ts, me, &run);
        for (inner, expected) in [(lift, (1, 0)), (closure, (0, 1))] {
            let cone = BfsCone::Classes {
                run: Some(Box::new(inner)),
                states: run.states.len() as u128,
                before: None,
            };
            assert_eq!(cone.verdict(), Some(Outcome::ToolError));
            let mut result = end();
            result.safety =
                report_bfs_cones(&project.program, &project.model, &jobs, &[Some(cone)], None);
            assert_eq!(
                (result.safety.faults, result.safety.closure_faults),
                expected
            );
            assert_eq!(result.result(0), RunResult::ToolError);
            let line = BoundsLine::verify(Bounds::VERIFY, None);
            assert!(result.finish(&line, &[], false).is_err());
        }
    }

    /// A lemma neither the proof nor a cone decided leaves the run `not decided`, and a
    /// failure elsewhere still comes first.
    #[test]
    fn an_unchecked_lemma_is_not_decided_below_a_failure() {
        let mut open = end();
        open.unchecked_lemmas = 1;
        assert_eq!(open.result(0), RunResult::NotDecided);
        open.safety.violated = 1;
        assert_eq!(open.result(0), RunResult::Counterexample);
    }

    /// A violation is a settled result; one beside something undecided, or a tool error, is
    /// not.
    #[test]
    fn only_a_decided_run_is_settled() {
        let mut run = end();
        assert!(run.settled(0));
        assert!(!run.settled(1));
        run.safety.violated = 1;
        assert!(run.settled(0));
        run.safety.capped = 1;
        assert!(!run.settled(0));
        run.safety.capped = 0;
        run.print_faults = 1;
        assert!(!run.settled(0));
    }

    /// A check of the proof's own output that fails (a wrong comparison, a build outside
    /// Lemma U, a kept lemma a reached state breaks) is a tool error, never a finding.
    #[test]
    fn a_proof_fault_is_a_tool_error() {
        let mut faulty = end();
        faulty.proof = Some(ProofTally {
            proved: 0,
            rules: 1,
            unproved: 1,
            deny_unproved: false,
            claim: crate::prove::Claim::plain("for any number of rows, in the whole model"),
            faults: 1,
        });
        assert_eq!(faulty.result(0), RunResult::ToolError);
        if let Some(p) = &mut faulty.proof {
            p.faults = 0;
        }
        assert_eq!(faulty.result(0), RunResult::Ok);
    }
}
