use super::bfs::BfsCone;
use super::end::RunResult;
use super::jobs::{Job, JobKind};
use super::native::Natives;
use super::refined::Refined;
use super::Budget;
use crate::prove::{ProofRun, ProofStatus, RuleResult};
use crate::state_findings::{Finding, Instances};
use crate::tlc_output::Outcome;
use rdra_ish_core::lifecycle::{
    refined::Form, Bounds, Scope, Severity, Tally, Target, TransitionSystem, UncheckedSet,
};
use rdra_ish_core::{fingerprint, ResolvedProgram, SemanticModel};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize)]
pub(super) struct VerifyJsonReport {
    format: &'static str,
    generator: String,
    model: Model,
    pub(super) bounds: BoundsJson,
    scope: Option<ScopeJson>,
    pub(super) result: RunResult,
    pub(super) tlc_result: Option<RunResult>,
    pub(super) state_models: StateModels,
    proof: Option<Proof>,
    pub(super) checks: Vec<Check>,
    pub(super) undecided: Vec<String>,
    violations: Vec<Violation>,
    /// The declared unique sets and primary keys the run checks no rule for; `null` in a
    /// scoped run, which does not look.
    pub(super) unchecked_sets: Option<Vec<UncheckedJson>>,
}

#[derive(Serialize)]
pub(super) struct UncheckedJson {
    #[serde(flatten)]
    set: UncheckedSet,
    text: &'static str,
}

impl UncheckedJson {
    pub(super) fn list(sets: &[UncheckedSet]) -> Vec<Self> {
        (sets.iter().cloned())
            .map(|set| Self {
                text: set.reason.text(),
                set,
            })
            .collect()
    }
}

#[derive(Serialize)]
struct Model {
    inputs: String,
    hash: String,
}

#[derive(Serialize)]
pub(super) struct BoundsJson {
    instance_count: u32,
    instances: BTreeMap<String, u32>,
    int_range_max: u32,
    max_states: Option<usize>,
    temporal_budget_secs: u64,
    pub(super) text: String,
}

#[derive(Serialize)]
struct ScopeJson {
    flags: String,
    bucs: Vec<String>,
    entities: Vec<String>,
    without_flags: Vec<String>,
}

#[derive(Default, Serialize)]
pub(super) struct StateModels {
    entity_cones: usize,
    state_models: usize,
    states_witnessed: usize,
    deadlocks: usize,
    never_run: usize,
    errors: usize,
}

impl StateModels {
    pub(super) fn new(tally: &Tally, errors: usize) -> Self {
        Self {
            entity_cones: tally.entity_cones,
            state_models: tally.state_models,
            states_witnessed: tally.witnessed,
            deadlocks: tally.deadlocks,
            never_run: tally.never_run,
            errors,
        }
    }
}

#[derive(Serialize)]
struct Proof {
    solver: String,
    whole_model: bool,
    proved: usize,
    unproved: usize,
    refuted: usize,
    out_of_scope: usize,
    rules: Vec<RuleResult>,
    /// The lemmas the proof left unproved that no cone of the run checks (`lemmas.rs`).
    unchecked_lemmas: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct Check {
    name: String,
    kind: CheckKind,
    verdict: Verdict,
    cone: Option<String>,
    states: Option<u128>,
    proof: Option<ProofStatus>,
    transferred_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    escalated_instances: Option<String>,
    /// Why the check's `ok` rests on the numbers of the run (`at_bound.rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    at_bound: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CheckKind {
    Invariant,
    AfterAssert,
    Temporal,
    OrderStability,
    CanReach,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Ok,
    Violated,
    NotDecided,
    Transferred,
    ToolError,
}

impl Check {
    pub(super) fn new(
        name: &str,
        kind: CheckKind,
        outcome: Option<Outcome>,
        cone: Option<&str>,
        states: Option<u128>,
    ) -> Self {
        Self {
            name: name.to_string(),
            kind,
            verdict: match outcome {
                Some(Outcome::Ok) => Verdict::Ok,
                Some(Outcome::Counterexample) => Verdict::Violated,
                Some(Outcome::ToolError) => Verdict::ToolError,
                None => Verdict::NotDecided,
            },
            cone: cone.map(str::to_string),
            states,
            proof: None,
            transferred_from: None,
            escalated_instances: None,
            at_bound: None,
        }
    }
}

#[derive(Serialize)]
struct Violation {
    name: String,
    severity: &'static str,
    message: String,
    site: Option<String>,
    trace: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    steps: Option<Vec<Value>>,
    #[serde(skip)]
    base_safety: Option<CheckKind>,
}

impl VerifyJsonReport {
    pub(super) fn new(
        program: &ResolvedProgram,
        model: &SemanticModel,
        inputs: &[PathBuf],
        scope: &Scope,
        bounds: &Bounds,
        budget: &Budget,
        with_tlc: bool,
    ) -> Self {
        Self {
            format: "rdra-ish verify json 1",
            generator: concat!("rdra-ish ", env!("CARGO_PKG_VERSION")).to_string(),
            model: Model {
                inputs: inputs
                    .iter()
                    .map(|path| crate::paths::shown(path))
                    .collect::<Vec<_>>()
                    .join(" "),
                hash: fingerprint::program_hash(program),
            },
            bounds: BoundsJson {
                instance_count: u32::from(bounds.instances.get()),
                instances: bounds
                    .per_entity
                    .iter()
                    .map(|(name, count)| (name.clone(), u32::from(count.get())))
                    .collect(),
                int_range_max: u32::from(bounds.int_max),
                max_states: budget.max_states,
                temporal_budget_secs: budget.temporal.as_secs(),
                text: String::new(),
            },
            scope: scope.flags(model).map(|flags| ScopeJson {
                flags,
                bucs: scope.bucs.clone(),
                entities: scope
                    .entities
                    .iter()
                    .map(|&e| model.entities[e].id.clone())
                    .collect(),
                without_flags: scope.without_flags.clone(),
            }),
            result: RunResult::ToolError,
            tlc_result: with_tlc.then_some(RunResult::ToolError),
            state_models: StateModels::default(),
            proof: None,
            checks: Vec::new(),
            undecided: Vec::new(),
            violations: Vec::new(),
            unchecked_sets: None,
        }
    }

    pub(super) fn set_proof(
        &mut self,
        run: &ProofRun,
        whole_model: bool,
        ts: &TransitionSystem,
        unchecked_lemmas: &[(usize, Option<ProofStatus>)],
    ) {
        let count = |status| {
            run.rule_results
                .values()
                .filter(|r| r.status == status)
                .count()
        };
        if run.tally.deny_unproved {
            self.undecided.extend(
                run.rule_results
                    .values()
                    .filter(|r| r.status == ProofStatus::Unproved)
                    .map(|r| format!("{}: unproved (--deny-unproved)", r.name)),
            );
        }
        self.proof = Some(Proof {
            solver: run.solver.clone(),
            whole_model,
            proved: run.tally.proved,
            unproved: run.tally.unproved,
            refuted: count(ProofStatus::Refuted),
            out_of_scope: count(ProofStatus::OutOfScope),
            rules: run.rule_results.values().cloned().collect(),
            unchecked_lemmas: (unchecked_lemmas.iter())
                .map(|(i, _)| ts.invariants()[*i].name.clone())
                .collect(),
        });
    }

    /// A lemma the proof left unproved or did not try that no cone checked (`lemmas.rs`): a
    /// `not_decided` check with no cone, and a line of `undecided`.
    pub(super) fn unchecked_lemma(&mut self, name: &str, status: Option<ProofStatus>) {
        let mut check = Check::new(name, CheckKind::Invariant, None, None, None);
        check.proof = status;
        self.checks.push(check);
        self.undecided.push(super::lemmas::line(name, status));
    }

    pub(super) fn safety_checks(
        &mut self,
        ts: &TransitionSystem,
        jobs: &[Job],
        cones: &[Option<BfsCone>],
        proof: Option<&ProofRun>,
    ) {
        for (job, cone) in jobs.iter().zip(cones) {
            let (JobKind::Cone(system), Some(cone)) = (&job.kind, cone) else {
                continue;
            };
            for target in &system.targets {
                let (name, kind, status) = match *target {
                    Target::Invariant(i) => (
                        &ts.invariants()[i].name,
                        CheckKind::Invariant,
                        proof
                            .and_then(|run| run.rule_results.get(&i))
                            .map(|r| r.status),
                    ),
                    Target::AfterAssert(i) => {
                        (&ts.after_asserts()[i].name, CheckKind::AfterAssert, None)
                    }
                    Target::Entity(_) | Target::Reach(_) => continue,
                };
                let mut check = Check::new(
                    name,
                    kind,
                    cone.check_verdict(name),
                    Some(&job.module),
                    cone.states(),
                );
                check.proof = status;
                if check.verdict == Verdict::NotDecided {
                    let why = cone
                        .work()
                        .map_or(String::new(), |work| format!(": {work}"));
                    self.undecided
                        .push(format!("{name}: not decided on {}{why}", job.module));
                }
                self.checks.push(check);
            }
        }
    }

    pub(super) fn temporal_checks(
        &mut self,
        ts: &TransitionSystem,
        jobs: &[Job],
        natives: &Natives,
        whole_modules: &[String],
    ) {
        for (job, cone) in jobs.iter().zip(&natives.properties) {
            let (JobKind::PropertyCone(property), Some(cone)) = (&job.kind, cone) else {
                continue;
            };
            let name = &ts.properties()[property.index].name;
            let (native, module) = match natives.whole(property.index) {
                Some(whole) => (whole, &whole_modules[property.index]),
                None => (cone, &job.module),
            };
            if native.cone_capped {
                let why = native
                    .work
                    .map_or(String::new(), |work| format!(": {work}"));
                self.undecided
                    .push(format!("{name}: not decided on {module}{why}"));
            }
            self.checks.push(Check::new(
                name,
                CheckKind::Temporal,
                native.decision.verdict(),
                Some(module),
                native.states,
            ));
        }
    }

    /// Marks each check of `held`, the checks that hold at the bound; `deny` leaves them undecided.
    pub(super) fn at_bound(&mut self, held: &[rdra_ish_core::lifecycle::Diag], deny: bool) {
        for d in held {
            let rdra_ish_core::lifecycle::StateDiag::HeldAtBound { name, .. } = &d.diag else {
                continue;
            };
            let checks = self.checks.iter_mut().filter(|c| c.name == *name);
            checks.for_each(|c| c.at_bound = Some(d.diag.to_string()));
            if deny {
                self.undecided.push(d.diag.to_string());
            }
        }
    }

    pub(super) fn transfer(&mut self, refined: &Refined, proof: Option<&ProofRun>) {
        for s in &refined.decided {
            let kind = match s.form {
                Form::Rule => CheckKind::Invariant,
                Form::Always | Form::Live => CheckKind::Temporal,
                Form::Step | Form::Precedes => CheckKind::OrderStability,
            };
            let mut check = Check::new(&s.low, kind, None, None, None);
            check.verdict = Verdict::Transferred;
            check.proof = proof
                .and_then(|run| run.rule_results.values().find(|r| r.name == s.low))
                .map(|r| r.status);
            check.transferred_from = Some(format!("{} on {}", s.high, refined.high));
            self.checks.push(check);
        }
    }

    pub(super) fn violation(&mut self, finding: Finding) {
        self.add_violation(finding, None);
    }

    pub(super) fn safety_violation(&mut self, finding: Finding, kind: CheckKind) {
        self.add_violation(finding, Some(kind));
    }

    pub(super) fn escalated_violation(&mut self, finding: Finding, instances: &Instances) {
        let mut check = Check::new(
            &finding.name,
            CheckKind::Invariant,
            Some(Outcome::Counterexample),
            None,
            None,
        );
        check.escalated_instances = Some(instances.to_string());
        self.checks.push(check);
        self.violation(finding);
    }

    fn add_violation(&mut self, finding: Finding, base_safety: Option<CheckKind>) {
        if finding.severity != Severity::Error {
            return;
        }
        let (message, trace) = finding.message_and_trace();
        self.violations.push(Violation {
            message: message.trim_end().to_string(),
            trace: trace.lines().map(str::to_string).collect(),
            steps: finding.steps,
            name: finding.name,
            severity: "error",
            site: finding.site,
            base_safety,
        });
    }

    pub(super) fn tlc_violation(&mut self, finding: Finding) {
        if !self
            .violations
            .iter()
            .any(|v| v.name == finding.name && v.site == finding.site)
        {
            self.violation(finding);
        }
    }

    pub(super) fn write(mut self) -> anyhow::Result<()> {
        for check in &mut self.checks {
            if matches!(check.verdict, Verdict::Ok | Verdict::NotDecided)
                && self
                    .violations
                    .iter()
                    .any(|v| v.base_safety == Some(check.kind) && v.name == check.name)
            {
                check.verdict = Verdict::Violated;
            }
        }
        println!("{}", serde_json::to_string_pretty(&self)?);
        Ok(())
    }
}
