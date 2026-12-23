use super::jobs::{ConeSystem, Job, JobKind};
use super::json::{Check, CheckKind, StateModels as StateModelsJson, VerifyJsonReport};
use super::native::Plain;
use super::report::run_line;
use super::shared::Shared;
use super::WholeRun;
use crate::state_findings::{render_violation, Finding, TraceSource};
use crate::tlc_output::Outcome;
use rdra_ish_core::lifecycle::{
    Alone, Capped, Caps, Checks, Closure, ClosureSkip, ComponentRun, Diag, EngineStop, EntId,
    ExploredVerdict, HavocCut, LeftToBfs, NotChecked, OrbitRun, PropertyVerdict, QuotientCache,
    Recheck, RunEnd, Scope, Selection, Severity, StateDiag, StoredRun, Subject, Target,
    TargetExploration, TransitionSystem, Undecided, UndecidedWhy, WorkStop, CLOSURE_MOVES,
    CLOSURE_STATES, MOST_STATES,
};
use rdra_ish_core::{in_parallel, ResolvedProgram, SemanticModel};
use std::collections::{BTreeMap, BTreeSet};

/// What BFS found at the verify bounds.
#[derive(Default)]
pub(super) struct Bfs {
    /// Errors of the entity cones, a `TraceFault` aside.
    pub(super) errors: usize,
    /// Errors of the `can_reach` cones: their violations, a `TraceFault` aside.
    pub(super) reach_errors: usize,
    /// Findings of either whose trace fails to replay (`StateDiag::TraceFault`): a fault of the
    /// tool, counted with the other tool errors (claim N16 of docs/theory/claims.md).
    pub(super) trace_faults: usize,
    /// Findings an entity cone, and `can_reach` properties their cone, left undecided at the
    /// state cap or the memory limit.
    pub(super) capped: usize,
    /// The symbolic engine's work budget is a reason for one of `capped`.
    pub(super) over_work: bool,
    /// Under `--with-tlc`, what TLC checks again of the state models (`StateModels`).
    pub(super) models: StateModels,
}

/// The entity cones whose state models TLC checks under `--with-tlc`, and the deadlocks and
/// missing witnesses BFS found on any cone, errors and warnings alike.
#[derive(Default)]
pub(super) struct StateModels {
    pub(super) cones: Vec<StateModelCone>,
    /// Too large for TLC: each module's name and BFS's state count.
    pub(super) skipped: Vec<(String, u128)>,
    pub(super) found: BTreeSet<String>,
}

/// An entity cone BFS explored to the end, as TLC checks its state models: the system BFS
/// explored (reduced as `verify` explores it), so TLC reaches the states BFS reached.
pub(super) struct StateModelCone {
    pub(super) system: TransitionSystem,
    /// The entities of the cone with a state model, as ids of `system`.
    pub(super) entities: Vec<EntId>,
    /// `StateModel_<E>`, `E` the first of them, as `export --kind tla` names it.
    pub(super) first: String,
    pub(super) states: u128,
}

/// The largest entity cone, in BFS's states, whose state models TLC checks under
/// `--with-tlc`. Each rerun explores the cone again, and a witnesses run above 1,000 states
/// finds one witness per run.
pub(super) const STATE_MODEL_TLC_STATES: u128 = 100_000;

/// BFS on each selected entity cone at the verify bounds: the `NoWitness` errors, the
/// `Deadlock`s (errors, or warnings at the bound), and the `NeverRuns` warnings, rendered;
/// then BFS on each `can_reach` cone, unreduced; then the `not checked:` block and one
/// summary line each. Every run is held to `caps`, the state cap and the memory limit.
/// An entity cone whose system is one of `every_check` evaluates every check, and
/// `on_cone` sees each entity cone's run while the pass holds it (#209).
#[allow(clippy::too_many_arguments)]
pub(super) fn state_models(
    program: &ResolvedProgram,
    model: &SemanticModel,
    ts: &TransitionSystem,
    scope: &Scope,
    selection: &Selection,
    caps: Caps,
    with_tlc: bool,
    quotients: QuotientCache,
    every_check: &[&TransitionSystem],
    mut on_cone: impl FnMut(&ComponentRun),
    mut json: Option<&mut VerifyJsonReport>,
) -> Bfs {
    let text = json.is_none();
    let pick = |want: fn(&Target) -> bool| -> Vec<Target> {
        selection.targets.iter().copied().filter(want).collect()
    };
    let entities = pick(|t| matches!(t, Target::Entity(_)));
    // A scoped run checks no property, `can_reach` included.
    let reach = match scope.is_whole() {
        true => ts.reach_targets(),
        false => Vec::new(),
    };
    let mut run = ts.explore_targets_reduced_in(&entities, caps, &quotients, every_check);
    for cone in &run.cones {
        on_cone(&cone.run);
    }
    // The entity pass is the last that reduces a cone: what the cache holds goes back to the
    // pool before the runs that follow, which see it as they would without the cache.
    drop(quotients);
    // Its own call, unreduced: a cone shared with an entity target would share its run.
    rdra_ish_core::perf::pass("reach_pass");
    let reach_run = (!reach.is_empty()).then(|| ts.explore_targets(&reach, caps));
    if !scope.bucs.is_empty() {
        run.defer_progress();
    }
    // A `can_reach` whose cone stopped is listed beside the entity findings it left open.
    let reach_undecided = reach_run.as_ref().map_or(&[][..], |r| r.undecided());
    let undecided: Vec<Undecided> = run
        .undecided()
        .iter()
        .chain(reach_undecided)
        .cloned()
        .collect();
    // A finding `--buc` leaves open is the scope's choice, not a bound's.
    let capped = undecided.iter().filter(|u| u.cone.is_some()).count();
    let over_work = (undecided.iter()).any(|u| matches!(u.why, UndecidedWhy::WorkBudget(_)));
    let not_checked = NotChecked {
        ts,
        model,
        scope,
        selection,
        undecided: &undecided,
        temporal: ts.properties().len() + ts.reach_properties().len(),
    };
    if text && !not_checked.is_empty() {
        println!("{not_checked}");
    }
    let mut report = |verdicts: &[Diag]| {
        let (mut errors, mut faults) = (0, 0);
        for d in verdicts {
            if let Some(finding) =
                Finding::rendered(program, model, &d.diag, TraceSource::Bfs, json.is_some())
            {
                eprintln!("{finding}");
                match &d.diag {
                    StateDiag::TraceFault { .. } => faults += 1,
                    _ => errors += usize::from(finding.severity == Severity::Error),
                }
                if let Some(json) = json.as_deref_mut() {
                    json.violation(finding);
                }
            }
        }
        (errors, faults)
    };
    let models = match with_tlc && scope.is_whole() {
        true => state_model_cones(ts, &run),
        false => StateModels::default(),
    };
    let (errors, faults) = report(run.verdicts());
    let (reach_errors, reach_faults) = reach_run.as_ref().map_or((0, 0), |r| report(r.verdicts()));
    let t = run.tally();
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    textln!(
        text,
        "state models (BFS on {}): {}, {} witnessed, {}, {}",
        plural(t.entity_cones, "entity cone", "entity cones"),
        plural(t.state_models, "state model", "state models"),
        plural(t.witnessed, "state", "states"),
        plural(t.deadlocks, "deadlock", "deadlocks"),
        plural(
            t.never_run,
            "use case that never runs",
            "use cases that never run"
        ),
    );
    if let Some(r) = &reach_run {
        let cones = r.cones.len();
        let open = match reach_undecided.len() {
            0 => String::new(),
            n => format!(", {n} not decided"),
        };
        textln!(
            text,
            "can_reach (BFS on {cones} cone{}): {} checked, {} violated{open}",
            if cones == 1 { "" } else { "s" },
            reach.len(),
            r.verdicts()
                .iter()
                .filter(|d| matches!(d.diag, StateDiag::GoalUnreachable { .. }))
                .count()
        );
    }
    if let Some(json) = json {
        json.state_models = StateModelsJson::new(&t, errors);
        json.undecided
            .extend(undecided.iter().map(ToString::to_string));
        if let Some(r) = &reach_run {
            for target in reach {
                let Target::Reach(i) = target else {
                    unreachable!("only reach targets run in this pass");
                };
                let name = &ts.reach_properties()[i].name;
                let cone = r.cone_of(target);
                let verdict = if r.verdicts().iter().any(|d| {
                    matches!(&d.diag, StateDiag::TraceFault { name: at, .. } if at == name)
                }) {
                    Some(Outcome::ToolError)
                } else if r.verdicts().iter().any(|d| {
                    matches!(&d.diag, StateDiag::GoalUnreachable { name: at, .. } if at == name)
                }) {
                    Some(Outcome::Counterexample)
                } else if reach_undecided.iter().any(|u| {
                    matches!(&u.subject, Subject::Reach { name: at } if at == name)
                }) {
                    None
                } else {
                    Some(Outcome::Ok)
                };
                json.checks.push(Check::new(
                    name,
                    CheckKind::CanReach,
                    verdict,
                    Some(name),
                    Some(cone.run.state_count() as u64),
                ));
            }
        }
    }
    Bfs {
        errors,
        reach_errors,
        trace_faults: faults + reach_faults,
        capped,
        over_work,
        models,
    }
}

/// The entity cones of `run` with a state model that BFS explored to the end, the ones up to
/// `STATE_MODEL_TLC_STATES` states for TLC and the rest named as skipped, and the deadlocks
/// and missing witnesses BFS found. A cone the state cap or the memory limit stopped decides
/// nothing to compare.
fn state_model_cones(ts: &TransitionSystem, run: &TargetExploration) -> StateModels {
    let mut out = StateModels::default();
    let mut groups: Vec<(usize, Vec<EntId>)> = Vec::new();
    for (target, at) in &run.targets {
        let Target::Entity(e) = target else {
            continue;
        };
        match groups.iter_mut().find(|(g, _)| g == at) {
            Some((_, shared)) => shared.push(*e),
            None => groups.push((*at, vec![*e])),
        }
    }
    for (at, shared) in groups {
        let cone = &run.cones[at].run;
        // A stopped cone decides nothing to compare, and the entity pass released it.
        if !cone.complete {
            continue;
        }
        let modelled: Vec<EntId> = shared
            .into_iter()
            .filter(|e| !ts.state_model_states(*e).is_empty())
            .collect();
        let Some(first) = modelled.first() else {
            continue;
        };
        let first = format!("StateModel_{}", ts.entity(*first).id);
        let states = cone.state_count();
        if states > STATE_MODEL_TLC_STATES {
            out.skipped.push((first, states));
            continue;
        }
        let system = cone.system.clone();
        let entities = modelled
            .iter()
            .map(|e| {
                let key = ts.entity(*e).key;
                system
                    .entity_ids()
                    .find(|x| system.entity(*x).key == key)
                    .expect("an entity is in its own cone")
            })
            .collect();
        out.cones.push(StateModelCone {
            system,
            entities,
            first,
            states,
        });
    }
    out.found = run
        .verdicts()
        .iter()
        .map(|d| d.diag.name(&[]))
        .filter(|n| n.starts_with("Deadlock_") || n.starts_with("Witness_"))
        .collect();
    out
}

/// What BFS decided of the `stable`, `unchanged`, and `precedes` properties.
#[derive(Default)]
pub(super) struct Explored {
    /// Properties decided this way.
    pub(super) checked: usize,
    pub(super) violated: usize,
    /// Properties whose cone BFS stopped at the state cap or the memory limit before a violation.
    pub(super) capped: usize,
    /// The symbolic engine's work budget is a reason one of them is undecided.
    pub(super) over_work: bool,
    /// Properties whose counterexample fails its own check: a path that does not replay or
    /// lift (claim N16), a tool error.
    pub(super) faults: usize,
    /// Each property's index and its verdict, `None` when not decided, for `--with-tlc` to
    /// compare.
    pub(super) verdicts: Vec<(usize, Option<Outcome>)>,
}

impl Explored {
    /// The verdict of property `i`, when it is one of these and BFS decided it.
    pub(super) fn verdict(&self, i: usize) -> Option<Outcome> {
        self.verdicts
            .iter()
            .find(|(at, _)| *at == i)
            .and_then(|(_, v)| *v)
    }
}

/// Each property `LtlKind::is_explored` names, decided by BFS on its cone: a line per property,
/// and each violation rendered with the shortest trace to the step or state that breaks it.
/// A cone that frees slots is decided again on the whole model, under the budget and the
/// whole-model cap.
pub(super) fn explored_properties(
    program: &ResolvedProgram,
    model: &SemanticModel,
    ts: &TransitionSystem,
    caps: Caps,
    budget: WholeRun,
    mut json: Option<&mut VerifyJsonReport>,
) -> Explored {
    let mut out = Explored::default();
    for (i, p) in ts.properties().iter().enumerate() {
        if !p.formula.kind().is_explored() {
            continue;
        }
        out.checked += 1;
        // No other run looks for this property's premises.
        let ExploredVerdict {
            verdict,
            vacuous,
            work,
        } = ts.decide_explored(i, caps, budget.caps(caps));
        if let Some(d) = vacuous {
            if let Some(text) = render_violation(program, model, &d.diag, TraceSource::Bfs) {
                eprintln!("{}", Finding::new(&d.diag, &[], text));
            }
        }
        let over_work = work.map(|w| format!("not decided: {}", stopped_by(Some(w))));
        let said = match &verdict {
            PropertyVerdict::Holds => "ok",
            PropertyVerdict::Violated(_) => "violated",
            PropertyVerdict::Undecided if over_work.is_some() => {
                over_work.as_deref().expect("checked")
            }
            PropertyVerdict::Undecided => {
                "not decided: BFS stopped at the state cap (--max-states), the memory limit, or the time budget (--temporal-budget)"
            }
            PropertyVerdict::Fault(_) => "tool_error",
        };
        textln!(
            json.is_none(),
            "property {} (BFS on its cone): {said}",
            p.name
        );
        let outcome = match &verdict {
            PropertyVerdict::Holds => Some(Outcome::Ok),
            PropertyVerdict::Violated(_) => Some(Outcome::Counterexample),
            PropertyVerdict::Undecided => None,
            PropertyVerdict::Fault(_) => Some(Outcome::ToolError),
        };
        out.verdicts.push((i, outcome));
        if let Some(json) = json.as_deref_mut() {
            json.checks.push(Check::new(
                &p.name,
                CheckKind::OrderStability,
                outcome,
                None,
                None,
            ));
            if outcome.is_none() {
                json.undecided.push(format!("{}: {said}", p.name));
            }
        }
        match verdict {
            PropertyVerdict::Holds => {}
            PropertyVerdict::Undecided => {
                out.capped += 1;
                out.over_work |= work.is_some();
            }
            PropertyVerdict::Fault(fault) => {
                eprintln!(
                    "error[LassoFault]: {} [{}]: the counterexample fails its own check ({fault:?}); a tool bug, not a finding about the model",
                    p.name, p.name
                );
                out.faults += 1;
            }
            PropertyVerdict::Violated(diag) => {
                let finding =
                    Finding::rendered(program, model, &diag, TraceSource::Bfs, json.is_some())
                        .expect("a property violation renders");
                eprintln!("{finding}");
                if let Some(json) = json.as_deref_mut() {
                    json.violation(finding);
                }
                out.violated += 1;
            }
        }
    }
    out
}

/// A safety cone decided by BFS: the explorer on the module's own system, the reduced cone
/// TLC would check, at verify's bounds and caps.
pub(super) enum BfsCone {
    Ran {
        /// The states stored: under symmetry, one per class.
        states: u128,
        /// The violated invariants and after-asserts of the cone's module, each with BFS's
        /// shortest trace: what TLC's run of the module is compared with.
        found: Vec<Diag>,
        /// Violations of a reduced cone that do not lift to the cone (`StateDiag::LiftFault`):
        /// a tool bug, which makes the verdict a tool error (claim N16).
        faults: Vec<Diag>,
        /// Each violation of `found` the cone cannot vouch for (`Trace::vouched`), by name,
        /// decided again on its exact cone (`recheck_cones`); empty until then.
        rechecks: Vec<(String, Recheck)>,
        /// How the run ended: a run stops once every check has failed.
        end: RunEnd,
        /// The run stopped at the memory limit, or where it would have gone on to it but for the
        /// symbolic engine's count (`WorkStop::cannot_finish`).
        memory: bool,
        /// The symbolic engine stopped at its work budget on the cone before the run stopped,
        /// or on its value classes (`classes.rs`).
        work: Option<WorkStop>,
        /// The run was up to instance symmetry (`--symmetry`).
        orbits: Option<Box<Orbits>>,
        /// The largest store a plain run asked `Caps::memory` to cover
        /// (`ComponentRun::peak`); 0 for a run up to symmetry.
        peak: u64,
        /// The closure check of a complete plain run (`ComponentRun::closure`): a fault makes
        /// the verdict a tool error, and a run past its cap says so on the cone's line.
        closure: Closure,
        /// Why the proof, which proved every check of this cone stopped at the memory limit,
        /// does not decide it: no explored state was read for part of the proof's kept set
        /// (`prove::Held`). `None` when the proof was not asked to decide the cone.
        unchecked_proof: Option<String>,
        /// Under `--havoc-split`, why the cone's havoc split did not decide it.
        havoc: Option<String>,
    },
    /// The cone at this index of the jobs covers this one (`covering`) and passed.
    Covered(usize),
    /// Under `--havoc-split`, the cone's havoc split passed every check to the end, so the
    /// cone passes them (Theorem A29 of docs/theory/cones.md).
    Havoc {
        /// The states the havoc systems stored, summed.
        states: u128,
        /// The vars of the cone.
        cone_vars: usize,
        /// Per havoc system: its cut and its vars.
        systems: Vec<(HavocCut, usize)>,
        /// The refinements its havoc systems took (`HavocSplit::refine`).
        refined: usize,
    },
    /// BFS stopped at the memory limit, or as it could not finish the cone (`cannot_finish`),
    /// after `states` states and before a violation, and the proof proved every check of the cone for any number of rows (`decide_by_proof`).
    Proved { states: u128, cannot_finish: bool },
    /// No other route decided the cone, and its value classes did (`classes.rs`): the cone
    /// rewritten by `TransitionSystem::value_classes_cone` reaches the same verdict on every
    /// check, and its counterexamples are runs of the cone.
    Classes {
        /// The rewritten cone's explicit run (`Ran`), or `None` when the engine decided it from
        /// its set, every check holding.
        run: Option<Box<BfsCone>>,
        /// The states of the rewritten cone.
        states: u128,
        /// The states of the cone itself, when the engine counted them.
        before: Option<u128>,
    },
}

/// What a run up to instance symmetry adds to its cone's line.
pub(super) struct Orbits {
    /// The states of the plain run the classes stand for: an estimate.
    pub(super) estimate: u128,
    /// Classes stored without their canonical form (`BRANCH_CAP`).
    pub(super) cut: u64,
}

/// `n` to two significant figures, as `62M`.
pub(super) fn about(n: u128) -> String {
    const UNITS: [&str; 7] = ["", "K", "M", "G", "T", "P", "E"];
    if n < 1000 {
        return n.to_string();
    }
    let digits = n.to_string().len();
    // Round to two significant figures.
    let scale = 10u128.pow(digits as u32 - 2);
    let rounded = (n + scale / 2) / scale * scale;
    let digits = rounded.to_string().len();
    let unit = ((digits - 1) / 3).min(UNITS.len() - 1);
    let base = 10u128.pow(3 * unit as u32);
    let whole = rounded / base;
    match whole < 10 {
        true => {
            format!("{}.{}{}", whole, (rounded % base) * 10 / base, UNITS[unit]).replace(".0", "")
        }
        false => format!("{whole}{}", UNITS[unit]),
    }
}

impl BfsCone {
    pub(super) fn states(&self) -> Option<u64> {
        match self {
            Self::Ran {
                states,
                orbits: None,
                ..
            }
            | Self::Classes { states, .. }
            | Self::Havoc { states, .. }
            | Self::Proved { states, .. } => Some(*states as u64),
            Self::Covered(_)
            | Self::Ran {
                orbits: Some(_), ..
            } => None,
        }
    }

    fn underlying(&self) -> &Self {
        match self {
            Self::Classes { run: Some(run), .. } => run.underlying(),
            _ => self,
        }
    }

    pub(super) fn check_verdict(&self, name: &str) -> Option<Outcome> {
        match self.underlying() {
            Self::Ran {
                found,
                rechecks,
                end,
                closure,
                faults,
                ..
            } => {
                if !faults.is_empty() || matches!(closure, Closure::Faults(_)) {
                    return Some(Outcome::ToolError);
                }
                if let Some((_, verdict)) = rechecks.iter().find(|(at, _)| at == name) {
                    return match verdict {
                        Recheck::Holds => Some(Outcome::Ok),
                        Recheck::Violated(_) => Some(Outcome::Counterexample),
                        Recheck::Undecided(..) => None,
                        Recheck::Fault(_) => Some(Outcome::ToolError),
                    };
                }
                match found.iter().find(|d| d.diag.name(&[]) == name) {
                    Some(d) => vouched(d).then_some(Outcome::Counterexample),
                    None => (*end == RunEnd::Complete).then_some(Outcome::Ok),
                }
            }
            _ => self.verdict(),
        }
    }

    /// The verdict of `run`, a run of `cone`'s system up to instance symmetry.
    pub(super) fn of_orbits(ts: &TransitionSystem, cone: &ConeSystem, run: &OrbitRun) -> BfsCone {
        let mut out = Self::of_parts(ts, cone, run.checks(), run.diags(), run.end());
        if let BfsCone::Ran {
            states,
            orbits,
            work,
            ..
        } = &mut out
        {
            *work = run.work_stop();
            *states = run.orbits() as u128;
            *orbits = Some(Box::new(Orbits {
                estimate: run.estimate(),
                cut: run.cut(),
            }));
        }
        out
    }

    /// The states of the cone's module, when a plain run explored all of them: not a run
    /// stopped once every check failed, at a cap or the memory limit, nor one up to symmetry,
    /// which counts orbits. The TLC scheduler sizes the cone's run by it (#384).
    pub(super) fn counted(&self) -> Option<u64> {
        match self {
            BfsCone::Ran {
                states,
                end: RunEnd::Complete,
                memory: false,
                orbits: None,
                ..
            } => Some(*states as u64),
            _ => None,
        }
    }

    /// The verdict of `run`, a run of `cone`'s system.
    pub(super) fn of(ts: &TransitionSystem, cone: &ConeSystem, run: &ComponentRun) -> BfsCone {
        let mut out = Self::of_parts(ts, cone, run.checks(), &run.diags, run.end());
        if let BfsCone::Ran {
            states,
            peak,
            closure,
            faults,
            work,
            memory,
            ..
        } = &mut out
        {
            *work = run.work_stop();
            *memory |= work.is_some_and(|w| w.cannot_finish());
            *states = run.state_count();
            *peak = run.peak;
            // A run whose violation did not lift is a tool error already.
            if faults.is_empty() {
                *closure = closure_of(run);
            }
        }
        out
    }

    fn of_parts(
        ts: &TransitionSystem,
        cone: &ConeSystem,
        checks: &Checks,
        diags: &[Diag],
        end: RunEnd,
    ) -> BfsCone {
        // The module checks every invariant and after-assert its system holds, as TLC does.
        rdra_ish_core::shadow_assert!(
            checks == &Checks::All,
            "a safety cone evaluates every check"
        );
        let found = diags
            .iter()
            .filter(|d| {
                matches!(
                    d.diag,
                    StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
                )
            })
            .cloned()
            .map(|mut d| {
                if let Some(trace) = d.diag.trace_mut() {
                    ts.annotate(&cone.cone, trace);
                }
                d
            })
            .collect();
        let faults = (diags.iter())
            .filter(|d| matches!(d.diag, StateDiag::LiftFault { .. }))
            .cloned()
            .collect();
        BfsCone::Ran {
            states: 0,
            found,
            faults,
            rechecks: Vec::new(),
            end,
            memory: met_memory_limit(diags),
            work: None,
            orbits: None,
            peak: 0,
            closure: Closure::Skipped(ClosureSkip::Incomplete),
            unchecked_proof: None,
            havoc: None,
        }
    }

    /// The cone, decided by the proof when BFS stopped at the memory limit before a violation
    /// and every check of it is an invariant in `proved` (indices into `ts.invariants()`).
    /// The proof's encoding allows every step the explorer takes, at any number of rows and
    /// any Int value, so a rule it proves holds at verify's bounds too. An after-assert,
    /// which the proof does not state, leaves the cone undecided.
    ///
    /// Only a proof whose kept set was held to explored states decides a cone: `unchecked`
    /// says why it was not (`prove::Held::complete`), and the cone then stays undecided, its
    /// line saying why. A proof whose check on explored states failed proves no rule.
    fn decided_by_proof(
        self,
        ts: &TransitionSystem,
        cone: &ConeSystem,
        proved: &BTreeSet<usize>,
        unchecked: Option<&str>,
    ) -> BfsCone {
        let BfsCone::Ran {
            states,
            found,
            faults,
            end: RunEnd::Capped,
            memory: true,
            work,
            ..
        } = &self
        else {
            return self;
        };
        // A violation that did not lift (claim N16) stays a tool error, whatever the proof says.
        if !faults.is_empty() {
            return self;
        }
        // A cone's invariant is the whole system's of the same name; should two share a name,
        // both must be proved.
        let is_proved = |name: &str| {
            let mut same = (0..ts.invariants().len())
                .filter(|i| ts.invariants()[*i].name == name)
                .peekable();
            same.peek().is_some() && same.all(|i| proved.contains(&i))
        };
        let all_proved = cone.system.after_asserts().is_empty()
            && cone
                .system
                .invariants()
                .iter()
                .all(|inv| is_proved(&inv.name));
        match (found.is_empty() && all_proved, unchecked) {
            (true, None) => BfsCone::Proved {
                states: *states,
                cannot_finish: work.is_some_and(|w| w.cannot_finish()),
            },
            (true, Some(why)) => {
                let mut out = self;
                if let BfsCone::Ran {
                    unchecked_proof, ..
                } = &mut out
                {
                    *unchecked_proof = Some(why.to_string());
                }
                out
            }
            (false, _) => self,
        }
    }

    /// The engine's work budget, when it is a reason the cone's run decided nothing.
    pub(super) fn work(&self) -> Option<WorkStop> {
        match self.underlying() {
            BfsCone::Ran { work, rechecks, .. } => (*work).or_else(|| {
                (rechecks.iter()).find_map(|(_, r)| match r {
                    Recheck::Undecided(_, work) => *work,
                    _ => None,
                })
            }),
            _ => None,
        }
    }

    pub(super) fn passed(&self) -> bool {
        self.verdict() == Some(Outcome::Ok)
    }

    /// The verdict of the cone's module, `None` when the run stopped before a violation: what
    /// TLC's run of the same module is compared with. A cone that leaves a raised mark out
    /// reaches more than the whole system, so its counterexample may be none of the whole
    /// system's; `verdict` is what the run reports.
    pub(super) fn module_verdict(&self) -> Option<Outcome> {
        match self.underlying() {
            BfsCone::Ran {
                faults, closure, ..
            } if !faults.is_empty() || matches!(closure, Closure::Faults(_)) => {
                Some(Outcome::ToolError)
            }
            BfsCone::Ran { found, end, .. } => match (found.is_empty(), end) {
                (false, _) => Some(Outcome::Counterexample),
                (true, RunEnd::Complete) => Some(Outcome::Ok),
                (true, RunEnd::Capped | RunEnd::ChecksFailed) => None,
            },
            BfsCone::Covered(_)
            | BfsCone::Proved { .. }
            | BfsCone::Havoc { .. }
            | BfsCone::Classes { .. } => Some(Outcome::Ok),
        }
    }

    /// The verdict on the whole system, `None` when it is not decided: a counterexample when
    /// some violation is one of the whole system's (`violations`), `ok` when the cone found
    /// none or its exact cone showed each one it found spurious, and `None` when the run
    /// stopped first or a violation is neither vouched for nor rechecked to hold.
    pub(super) fn verdict(&self) -> Option<Outcome> {
        let BfsCone::Ran {
            found,
            rechecks,
            end,
            faults,
            closure,
            ..
        } = self.underlying()
        else {
            return self.module_verdict();
        };
        if !faults.is_empty() || matches!(closure, Closure::Faults(_)) {
            return Some(Outcome::ToolError);
        }
        if self.violations().next().is_some() {
            return Some(Outcome::Counterexample);
        }
        if found.is_empty() {
            return self.module_verdict();
        }
        // Every violation it found was rechecked; the run stopped once every check failed,
        // or ran to the end, so each check of the cone is decided.
        let held = |d: &Diag| {
            let name = d.diag.name(&[]);
            (rechecks.iter()).any(|(n, r)| *n == name && matches!(r, Recheck::Holds))
        };
        match (found.iter().all(held), end) {
            (true, RunEnd::Complete | RunEnd::ChecksFailed) => Some(Outcome::Ok),
            _ => None,
        }
    }

    /// The violations of the whole system the cone found: each one the cone vouches for
    /// (`Trace::vouched`, slots aside: a trace past the bound is a run at a larger bound),
    /// and the counterexample of each exact cone that rechecked one it does not.
    pub(super) fn violations(&self) -> impl Iterator<Item = &Diag> {
        let (found, rechecks): (&[Diag], &[(String, Recheck)]) = match self.underlying() {
            BfsCone::Ran {
                found, rechecks, ..
            } => (found, rechecks),
            BfsCone::Covered(_)
            | BfsCone::Proved { .. }
            | BfsCone::Havoc { .. }
            | BfsCone::Classes { .. } => (&[], &[]),
        };
        let vouched = found.iter().filter(|d| vouched(d));
        let rechecked = rechecks.iter().filter_map(|(_, r)| match r {
            Recheck::Violated(d) => Some(&**d),
            Recheck::Holds | Recheck::Undecided(..) | Recheck::Fault(_) => None,
        });
        vouched.chain(rechecked)
    }

    /// The run line, in the form of `Ran::line`.
    pub(super) fn line(&self, module: &str, checks: &[String], jobs: &[Job]) -> String {
        self.line_noted(module, checks, jobs, None)
    }

    /// `line`, with `classes`, what value classes did, as the first note after the count.
    fn line_noted(
        &self,
        module: &str,
        checks: &[String],
        jobs: &[Job],
        classes: Option<String>,
    ) -> String {
        let verdict = self.verdict().map_or("not decided", Outcome::as_str);
        match self {
            BfsCone::Ran {
                states,
                end,
                orbits,
                rechecks,
                closure,
                unchecked_proof,
                havoc,
                work,
                ..
            } => {
                let mut notes: Vec<String> = classes.into_iter().collect();
                if let Some(why) = havoc {
                    notes.push(format!("the havoc split did not decide it: {why}"));
                }
                let mut count = Some(*states as u64);
                if let Some(o) = orbits {
                    count = None;
                    notes.push(format!("about {} states", about(o.estimate)));
                }
                if *end == RunEnd::Capped {
                    notes.push(stopped_by(*work));
                }
                notes.extend(closure_note(closure, *states));
                if let Some(why) = unchecked_proof {
                    notes.push(format!("not decided by proof: {why}"));
                }
                let mut line = run_line(module, checks, verdict, count, &notes);
                for (name, recheck) in rechecks {
                    let on_exact = match recheck {
                        Recheck::Violated(_) => "counterexample".to_string(),
                        Recheck::Holds => "ok".to_string(),
                        Recheck::Undecided(_, Some(work)) => format!("not decided ({work})"),
                        Recheck::Undecided(_, None) => {
                            "not decided (stopped at the state cap or the memory limit)".to_string()
                        }
                        Recheck::Fault(_) => "tool error".to_string(),
                    };
                    line.push_str(&format!(
                        "\n  note: {name}: the cone's counterexample is a candidate only, since it runs a use case without its event having been raised; on the cone refined with the event's raisers: {on_exact}"
                    ));
                }
                // The note under the line: what the canonicalizer cut. What the group left
                // out goes to `RDRA_ISH_SYMMETRY_STATS` (`symmetry_stats`).
                if let Some(o) = orbits.as_ref().filter(|o| o.cut > 0) {
                    line.push_str(&format!(
                        "\n  note: {} states stored without their canonical form (branch cap); the count is an upper bound",
                        o.cut
                    ));
                }
                line
            }
            BfsCone::Covered(by) => run_line(
                module,
                checks,
                verdict,
                None,
                &[format!("checked in {}", jobs[*by].module)],
            ),
            BfsCone::Havoc {
                states,
                cone_vars,
                systems,
                refined,
            } => {
                let each: Vec<String> = (systems.iter())
                    .map(|(cut, vars)| format!("{vars} vars ({})", cut.as_str()))
                    .collect();
                let mut note = format!(
                    "decided on its havoc split: {} of the cone's {cone_vars} vars: {}",
                    match systems.len() {
                        1 => "1 system".to_string(),
                        n => format!("{n} systems"),
                    },
                    each.join(", ")
                );
                if *refined > 0 {
                    note.push_str(&format!(", {refined} refined"));
                }
                run_line(module, checks, verdict, Some(*states as u64), &[note])
            }
            BfsCone::Proved {
                states,
                cannot_finish,
            } => run_line(
                module,
                checks,
                verdict,
                Some(*states as u64),
                &[
                    match cannot_finish {
                        true => "BFS stopped, as it cannot finish the cone",
                        false => "BFS stopped at the memory limit",
                    }
                    .to_string(),
                    "decided by proof: z3 proved every check for any number of rows".to_string(),
                ],
            ),
            BfsCone::Classes {
                run,
                states,
                before,
            } => {
                let note = match before {
                    Some(n) => format!("{n} before value classes"),
                    None => "after value classes".to_string(),
                };
                match run {
                    Some(run) => run.line_noted(module, checks, jobs, Some(note)),
                    None => {
                        let set = Closure::Skipped(ClosureSkip::Set);
                        let notes: Vec<String> = std::iter::once(note)
                            .chain(closure_note(&set, *states))
                            .collect();
                        run_line(module, checks, verdict, Some(*states as u64), &notes)
                    }
                }
            }
        }
    }
}

/// Each safety cone of `cones` that BFS left undecided at the memory limit, decided by the
/// rules the proof proved (`BfsCone::decided_by_proof`), unless `unchecked` says why the
/// proof's kept set was not held to explored states.
pub(super) fn decide_by_proof(
    ts: &TransitionSystem,
    jobs: &[Job],
    cones: Vec<Option<BfsCone>>,
    proved: &BTreeSet<usize>,
    unchecked: Option<&str>,
) -> Vec<Option<BfsCone>> {
    jobs.iter()
        .zip(cones)
        .map(|(job, cone)| match (&job.kind, cone) {
            (JobKind::Cone(system), Some(cone)) => {
                Some(cone.decided_by_proof(ts, system, proved, unchecked))
            }
            (_, cone) => cone,
        })
        .collect()
}

/// The cone vouches for the violation as one of the whole system (`Trace::vouched`), slots
/// aside: its trace runs no use case without its event.
fn vouched(d: &Diag) -> bool {
    d.diag.trace().is_none_or(|t| t.vouched(false))
}

/// Each violation a safety cone found and cannot vouch for, decided again on its check's exact
/// cone under `caps` (`TransitionSystem::recheck`), once per check across the safety pass and
/// its value-class retries, before either uses the verdict. A cone that leaves
/// a raised mark out runs the handler without the event, so its counterexample may be a run
/// the event order forbids at every bound.
pub(super) fn recheck_cones<'a>(
    ts: &TransitionSystem,
    cones: impl IntoIterator<Item = &'a mut BfsCone>,
    caps: Caps,
    done: &mut BTreeMap<Target, Recheck>,
) {
    for cone in cones {
        let BfsCone::Ran {
            found,
            rechecks,
            faults,
            ..
        } = cone
        else {
            continue;
        };
        for d in found.iter().filter(|d| !vouched(d)) {
            let target = ts
                .violated_check(&d.diag)
                .expect("a cone's check is the whole system's");
            let recheck = done
                .entry(target)
                .or_insert_with(|| ts.recheck(target, false, caps));
            // An exact cone that does not vouch for its counterexample (claim A2) makes the
            // cone a tool error, reported with the faults of its lift.
            if let Recheck::Fault(d) = recheck {
                faults.push((**d).clone());
            }
            rechecks.push((d.diag.name(&[]), recheck.clone()));
        }
    }
}

/// The closure check of `run`, a complete plain run of a safety cone, under its cap
/// (`CLOSURE_STATES`, `CLOSURE_MOVES`). Under `RDRA_ISH_CLOSURE_STATS`, one line on stderr
/// per run says what it read and how long it took.
fn closure_of(run: &ComponentRun) -> Closure {
    let start = std::time::Instant::now();
    let closure = run.closure(CLOSURE_STATES, CLOSURE_MOVES);
    if std::env::var_os("RDRA_ISH_CLOSURE_STATS").is_some() {
        eprintln!(
            "closure: {} states, {} moves read: {closure:?} in {} ms",
            run.states.len(),
            run.moves(),
            start.elapsed().as_millis()
        );
    }
    closure
}

/// The note of a run of `states` states whose closure check `closure` skipped past its cap. A
/// run decided from the symbolic engine's set (`ClosureSkip::Set`) prints the note a complete
/// explicit run of its count prints past `CLOSURE_STATES`, up to the `MOST_STATES` states one
/// explicit run numbers; past them it prints none. Under `CLOSURE_STATES` states it prints
/// none, though an explicit run past `CLOSURE_MOVES` moves would: the set does not count moves.
fn closure_note(closure: &Closure, states: u128) -> Option<String> {
    let past = match closure {
        Closure::Skipped(ClosureSkip::Cap { .. }) => true,
        Closure::Skipped(ClosureSkip::Set) => {
            (CLOSURE_STATES as u128 + 1..=MOST_STATES as u128).contains(&states)
        }
        Closure::Skipped(ClosureSkip::Incomplete)
        | Closure::Checked { .. }
        | Closure::Faults(_) => false,
    };
    past.then(|| {
        format!("closure not checked: over {CLOSURE_STATES} states or {CLOSURE_MOVES} moves")
    })
}

/// Why a run that decided nothing stopped, as its line says it.
pub(super) fn stopped_by(work: Option<WorkStop>) -> String {
    match work {
        Some(work) => work.to_string(),
        None => "stopped at the state cap (--max-states) or the memory limit".to_string(),
    }
}

/// The run met the memory limit, maybe only because the runs beside it held the rest: not one
/// that met the smaller room of a cone explicit BFS cannot finish, which it has alone too.
pub(super) fn crowded(run: &ComponentRun) -> bool {
    met_memory_limit(&run.diags) && !run.work_stop().is_some_and(|w| w.cannot_finish())
}

/// Some diagnostic says the run met the memory limit.
fn met_memory_limit(diags: &[Diag]) -> bool {
    diags
        .iter()
        .any(|d| matches!(d.diag, StateDiag::MemoryCapReached { .. }))
}

/// The safety cone of `jobs[at]`, decided on `run`, a run of its system: its verdict, and the
/// vacuous checks of it and of the cones `covers` says it covers.
pub(super) fn safety_on(
    ts: &TransitionSystem,
    jobs: &[Job],
    covers: &[Option<usize>],
    at: usize,
    run: &ComponentRun,
) -> (BfsCone, Vec<Diag>) {
    let me = safety_cone(jobs, at).expect("a safety cone");
    (
        BfsCone::of(ts, me, run),
        vacuous_on(ts, jobs, covers, at, run),
    )
}

/// The vacuous checks of the safety cone of `jobs[at]` and of the cones `covers` says it
/// covers, read off `run`, a run of its system with or without symmetry.
fn vacuous_on(
    ts: &TransitionSystem,
    jobs: &[Job],
    covers: &[Option<usize>],
    at: usize,
    run: &impl StoredRun,
) -> Vec<Diag> {
    vacuous_targets(jobs, covers, at)
        .filter_map(|t| ts.vacuity(t, run))
        .collect()
}

/// The targets of the safety cone of `jobs[at]` and of the cones `covers` says it covers.
fn vacuous_targets<'j>(
    jobs: &'j [Job],
    covers: &'j [Option<usize>],
    at: usize,
) -> impl Iterator<Item = Target> + 'j {
    std::iter::once(at)
        .chain((0..jobs.len()).filter(move |a| covers[*a] == Some(at)))
        .filter_map(|a| safety_cone(jobs, a))
        .flat_map(|c| c.targets.iter().copied())
}

/// Under `RDRA_ISH_SYMMETRY_STATS`, one line on stderr per run up to instance symmetry: the
/// orbits it stored, the states they stand for, and the classes its group left out, which
/// the cone line does not print (docs/design/instance-symmetry.md, "Always by default", 3 and
/// 4).
pub(super) fn symmetry_stats(module: &str, run: &OrbitRun) {
    if std::env::var_os("RDRA_ISH_SYMMETRY_STATS").is_none() {
        return;
    }
    let left: Vec<String> = (run.left_out().iter())
        .map(|l| format!("{} ({})", l.entity, l.rule.text()))
        .collect();
    eprintln!(
        "symmetry: {module}: {} orbits, about {} states, {} cut; leaves out: {}",
        run.orbits(),
        run.estimate(),
        run.cut(),
        match left.is_empty() {
            true => "nothing".to_string(),
            false => left.join(", "),
        }
    );
}

/// What `bfs_cones` decides of a cone: its verdict, its vacuous checks, whether its run met
/// the memory limit, and the plain answers of the properties on its system.
type Decided = (BfsCone, Vec<Diag>, bool, Vec<(usize, Plain)>);

/// The safety cone of `jobs[at]` decided on its havoc split (`--havoc-split`), when each of
/// its havoc systems passes its checks to the end: by Theorem A29 the cone passes them. Each
/// target's vacuity is read off the havoc system that holds it, and a check vacuous there is
/// vacuous on the cone, which reaches no more. A candidate counterexample of a havoc system
/// refines it (`HavocSplit::refine`) up to `HAVOC_REFINEMENTS` times over the cone; past them,
/// or when the trace leaves nothing to refine, the cone's own run decides it. `Err` says why
/// the split did not decide, `None` for a cone without a split; the cone is then decided as
/// without the flag.
fn havoc_first(
    ts: &TransitionSystem,
    jobs: &[Job],
    covers: &[Option<usize>],
    at: usize,
    caps: Caps,
) -> Result<Decided, Option<String>> {
    let Some(split) = &safety_cone(jobs, at).expect("a safety cone").havoc else {
        return Err(None);
    };
    let mut states = 0;
    let mut vacuous = Vec::new();
    let mut systems = Vec::new();
    let mut refined = 0;
    for first in &split.groups {
        let mut owned = None;
        let run = loop {
            let group = owned.as_ref().unwrap_or(first);
            // Reduced by its independent sub-lifecycle, as `verify` reduces every safety cone.
            // A run that stops once every check fails evaluates them all; only the group's own
            // are read: another check the system holds may read a step of the dropped side,
            // which the havoc system does not keep whole.
            let run = group.reduced(caps).run(caps.until_all_violated());
            states += run.states.len() as u128;
            let candidate = run.diags.iter().find(|d| {
                matches!(
                    &d.diag,
                    StateDiag::ConstraintViolated { name, .. }
                        | StateDiag::AfterAssertViolated { name, .. }
                        if group.checks.contains(name)
                )
            });
            let Some(found) = candidate else {
                break run;
            };
            if std::env::var_os("RDRA_ISH_HAVOC_STATS").is_some() {
                let steps: Vec<String> = found.diag.trace().map_or(Vec::new(), |t| {
                    t.steps.iter().map(|s| s.action.clone()).collect()
                });
                eprintln!(
                    "havoc-stats: {}: candidate {} on {} vars, along {}",
                    jobs[at].module,
                    found.diag.name(&[]),
                    group.system.var_ids().count(),
                    steps.join(", ")
                );
            }
            let next = (refined < HAVOC_REFINEMENTS)
                .then(|| found.diag.trace().and_then(|t| split.refine(group, t)))
                .flatten();
            match next {
                Some(next) => {
                    refined += 1;
                    owned = Some(next);
                }
                None => {
                    return Err(Some(format!(
                        "a candidate counterexample there after {refined} refinement{}",
                        if refined == 1 { "" } else { "s" }
                    )))
                }
            }
        };
        let group = owned.as_ref().unwrap_or(first);
        if (run.diags.iter()).any(|d| matches!(d.diag, StateDiag::LiftFault { .. })) {
            return Err(Some(
                "a trace of a reduced havoc system did not lift (a tool bug)".to_string(),
            ));
        }
        // A run that met the memory limit is incomplete too: the cone's own run, which the
        // caller runs again alone when it is crowded, decides.
        if !run.complete {
            return Err(Some(match run.work_stop() {
                Some(work) => work.to_string(),
                None => format!("it {}", stopped_by(None)),
            }));
        }
        systems.push((group.cut, group.system.var_ids().count()));
        let name = |t: &Target| match *t {
            Target::Invariant(i) => Some(&ts.invariants()[i].name),
            Target::AfterAssert(i) => Some(&ts.after_asserts()[i].name),
            Target::Entity(_) | Target::Reach(_) => None,
        };
        vacuous.extend(
            vacuous_targets(jobs, covers, at)
                .filter(|t| name(t).is_some_and(|n| group.checks.contains(n)))
                .filter_map(|t| ts.vacuity(t, &run)),
        );
    }
    let decided = BfsCone::Havoc {
        states,
        cone_vars: split.cone_vars(),
        systems,
        refined,
    };
    Ok((decided, vacuous, false, Vec::new()))
}

/// The most refinements one cone's havoc split runs, over all its groups, before the cone's
/// own run decides it: each one runs a havoc system again, at most the cone's vars.
const HAVOC_REFINEMENTS: usize = 4;

fn safety_cone(jobs: &[Job], at: usize) -> Option<&ConeSystem> {
    match &jobs[at].kind {
        JobKind::Cone(cone) => Some(cone.as_ref()),
        JobKind::PropertyCone(_) | JobKind::Explored(_) | JobKind::Whole(_) => None,
    }
}

/// Each safety cone of `jobs` decided by BFS, `None` for a property's job, and the vacuous
/// checks their runs show. As `run_cones` does for TLC, a cone another cone covers waits for
/// it: it is `ok` when that one passes and runs itself when it does not. Its vacuous checks
/// are read off the cone that covers it. A run that met the memory limit beside others runs
/// again alone, so that a crowded pool does not leave it undecided.
///
/// A cone `shared` holds was decided on the entity pass's run of the same system (#209). A
/// cone whose system is a property's cone runs to the end, so that its run also gives the
/// property's plain answer, which goes into `shared`; when that run stops at a cap the cone
/// runs again as it would alone.
///
/// Under `--symmetry always` a cone that no plain run decides runs up to instance symmetry,
/// a reduced one up to `G_T` (#212 phase 3), alone (`Shared::up_to_symmetry`), and its run
/// gives no property its plain answer.
///
/// Before any explicit run, the symbolic engine decides a cone from its set where explicit BFS
/// cannot finish it (`TransitionSystem::decide_past_bfs`), as it decides a shared cone
/// (`Shared::decide_on`); that run gives no property its plain answer. A cone its cost guard
/// stops runs explicitly under caps that stop it where explicit BFS cannot finish it
/// (`guard_capped`) first, and past them the engine decides it without the guard
/// (`TransitionSystem::decide_past_room`).
pub(super) fn bfs_cones(
    ts: &TransitionSystem,
    jobs: &[Job],
    caps: Caps,
    covers: &[Option<usize>],
    shared: &mut Shared,
) -> (Vec<Option<BfsCone>>, Vec<Diag>) {
    let cone = |at: usize| safety_cone(jobs, at);
    let up_to_symmetry: Vec<bool> = (0..jobs.len())
        .map(|at| shared.up_to_symmetry(jobs, at))
        .collect();
    let up_to_symmetry = |at: usize| up_to_symmetry[at];
    let symmetric: Vec<bool> = (0..jobs.len()).map(|at| shared.symmetric(at)).collect();
    // Per safety cone, the properties not yet decided whose reduced cone is its system. A
    // cone that runs up to symmetry has none, and a property that does is no partner.
    let partners: Vec<Vec<usize>> = (0..jobs.len())
        .map(|at| match cone(at) {
            Some(me) if !up_to_symmetry(at) => (0..jobs.len())
                .filter(|k| shared.plain[*k].is_none() && !up_to_symmetry(*k))
                .filter(|k| matches!(&jobs[*k].kind, JobKind::PropertyCone(p) if p.cone.reduced == me.system))
                .collect(),
            Some(_) | None => Vec::new(),
        })
        .collect();
    let property = |k: usize| match &jobs[k].kind {
        JobKind::PropertyCone(p) => p.as_ref(),
        _ => unreachable!("a property's job"),
    };
    // The cone at `at` up to instance symmetry, stopped once every check has failed.
    let orbits = |at: usize, caps: Caps| {
        let me = cone(at).expect("a safety cone");
        let run = me.system.clone().run_orbits(caps.until_all_violated());
        symmetry_stats(&jobs[at].module, &run);
        let vacuous = vacuous_on(ts, jobs, covers, at, &run);
        let memory = met_memory_limit(run.diags());
        (
            BfsCone::of_orbits(ts, me, &run),
            vacuous,
            memory,
            Vec::new(),
        )
    };
    // The cone at `at` decided on `run`, its plain run under `caps` stopped once every check
    // has failed.
    let plain = |at: usize, caps: Caps, run: ComponentRun| -> Decided {
        #[cfg(feature = "shadow")]
        {
            let me = cone(at).expect("a safety cone");
            ts.value_classes_twin(
                &me.cone,
                me.targets.iter().map(|t| ts.target_seed(*t)),
                Some(caps.until_all_violated()),
                &run,
            );
        }
        #[cfg(not(feature = "shadow"))]
        let _ = caps;
        let (verdict, vacuous) = safety_on(ts, jobs, covers, at, &run);
        (verdict, vacuous, crowded(&run), Vec::new())
    };
    // The cone at `at` decided on `run`, its complete run, with the plain answers of the
    // properties on its system.
    let partnered = |at: usize, run: ComponentRun| -> Decided {
        let plains = (partners[at].iter())
            .map(|&k| (k, Plain::of(ts, property(k), &run)))
            .collect();
        let (verdict, vacuous) = safety_on(ts, jobs, covers, at, &run);
        (verdict, vacuous, false, plains)
    };
    // The cone decided from the symbolic engine's set where explicit BFS cannot finish it
    // (`TransitionSystem::decide_past_bfs`), with the vacuity of every check it holds, so of
    // the cones it covers too. A cone that may run up to symmetry or has a havoc split runs as
    // without the engine, as `Shared::decide_on` leaves it.
    // A cone the engine's cost guard stopped (`Alone::Capped`) runs explicitly under the
    // capped caps, carved from `caps`: to the end when `to_end` (a run properties wait on, as
    // `decide` runs it), else stopped once every check has failed. A run that ends is the
    // cone's run, unless it stopped at the memory limit of `caps`' pool: run `alone`, the cone
    // then goes to the engine as one explicit BFS cannot finish; beside others, a run to the
    // end leaves the cone to run as without the engine, and a stopped run runs again alone.
    // A run the capped caps stop (`ComponentRun::past_room`) goes to the engine without the
    // guard (`TransitionSystem::decide_past_room`), with the vacuity of the checks of the cone
    // and of the cones it covers, and the violations of the checks it finds broken, each with
    // the engine's trace, as a complete explicit run reports them. The engine runs under the
    // pass's caps, also when the cone runs again alone.
    // `Err` says why the engine left the cone to explicit BFS: when as one it can finish
    // (`LeftToBfs::fits`), an explicit run of it alone that stops at the memory limit goes
    // back to the engine (`settle`).
    let engine_caps = caps;
    let on_set = |at: usize, run: ComponentRun| -> Decided {
        let (verdict, vacuous) = safety_on(ts, jobs, covers, at, &run);
        (verdict, vacuous, false, Vec::new())
    };
    let from_set =
        |at: usize, caps: Caps, to_end: bool, alone: bool| -> Result<Decided, LeftToBfs> {
            let me = cone(at).expect("a safety cone");
            if symmetric[at] || me.havoc.is_some() {
                return Err(LeftToBfs::default());
            }
            let targets: Vec<Target> = vacuous_targets(jobs, covers, at).collect();
            match me.system.decide_past_bfs(ts, engine_caps, &targets) {
                Alone::Decided(run) => return Ok(on_set(at, *run)),
                Alone::Capped(_) => {}
                Alone::Explicit(left) => return Err(left),
            }
            let own = match to_end {
                true => caps,
                false => caps.until_all_violated(),
            };
            let Capped {
                run,
                caps: capped,
                past,
            } = (me.system).run_capped(own, |caps| me.system.clone().run(caps));
            let memory = !past && alone && crowded(&run);
            match (past || memory, to_end) {
                (false, false) => return Ok(plain(at, capped, run)),
                (false, true) if run.complete => return Ok(partnered(at, run)),
                (false, true) => return Err(LeftToBfs::default()),
                (true, _) => drop(run),
            }
            let run = me
                .system
                .decide_past_room(ts, engine_caps, &targets, memory);
            match run {
                Ok(run) => Ok(on_set(at, run)),
                Err(left) => Err(LeftToBfs {
                    stop: left.stop.after_capped(past),
                    ..left
                }),
            }
        };
    // `got`, the cone's decision on its explicit runs, unless they ran `alone` and stopped at
    // the memory limit where the engine left the cone to explicit BFS as one it can finish
    // (`within`): the engine then decides it as one explicit BFS cannot finish
    // (`TransitionSystem::decide_at_memory_limit`), when it can; it finished the set within its
    // work budget before, so the budget does not stop it. Only a run alone: where a run beside others stops depends on them, and such a run
    // runs again alone.
    let settle = |at: usize, within: bool, alone: bool, got: Decided| -> Decided {
        if !(within && alone && got.2) {
            return got;
        }
        let me = cone(at).expect("a safety cone");
        let targets: Vec<Target> = vacuous_targets(jobs, covers, at).collect();
        match me.system.decide_at_memory_limit(ts, engine_caps, &targets) {
            Some(run) => {
                drop(got);
                on_set(at, run)
            }
            None => got,
        }
    };
    // A safety cone decides its checks alone, so it stops once every one has failed: a check
    // it holds is then violated, so neither vacuous nor covering another. Under
    // `--havoc-split` its havoc split runs first, and decides the cone when it passes.
    // `engine` is where the engine stopped on it (`run_after_engine`).
    let explicit = |at: usize, caps: Caps, engine: EngineStop| {
        let havoc = match havoc_first(ts, jobs, covers, at, caps) {
            Ok(decided) => return decided,
            Err(why) => why,
        };
        let (mut verdict, vacuous, crowded, plains) = match up_to_symmetry(at) {
            true => orbits(at, caps),
            false => {
                let me = cone(at).expect("a safety cone");
                let own = caps.until_all_violated();
                let run = (me.system.clone()).run_after_engine(own, Checks::All, engine);
                plain(at, caps, run)
            }
        };
        if let BfsCone::Ran { havoc: note, .. } = &mut verdict {
            *note = havoc;
        }
        (verdict, vacuous, crowded, plains)
    };
    let alone = |at: usize, caps: Caps| match from_set(at, caps, false, true) {
        Ok(decided) => decided,
        Err(left) => settle(at, left.fits, true, explicit(at, caps, left.stop)),
    };
    // The verdict of the cone at `at`, the vacuous checks of it and of the cones it covers,
    // and the plain answers of the properties on its system, read off its run; the run is
    // dropped here.
    // A run that met the memory limit says `crowded`, the first run of a cone with partners
    // too: beside other runs it may stop where it completes alone, and the run after it
    // would then decide the cone where one job decides it on the complete run (claims N4, N17).
    let decide = |at: usize, caps: Caps, alone: bool| -> Decided {
        let left = match from_set(at, caps, !partners[at].is_empty(), alone) {
            Ok(decided) => return decided,
            Err(left) => left,
        };
        let again = || settle(at, left.fits, alone, explicit(at, caps, left.stop));
        // A run to the end for the properties would not end where the engine counted more than
        // explicit BFS can finish.
        let me = cone(at).expect("a safety cone");
        if partners[at].is_empty() || (left.stop.work).is_some_and(|w| w.past_bfs(&me.system, caps))
        {
            return again();
        }
        let run = (me.system.clone()).run_after_engine(caps, Checks::All, left.stop);
        if !run.complete {
            let memory = crowded(&run);
            drop(run);
            let (verdict, vacuous, crowded, plains) = again();
            return (verdict, vacuous, crowded || memory, plains);
        }
        partnered(at, run)
    };
    let mut out: Vec<Option<BfsCone>> = jobs.iter().map(|_| None).collect();
    let mut found = Vec::new();
    let first: Vec<usize> = (0..jobs.len())
        .filter(|a| cone(*a).is_some() && covers[*a].is_none())
        .collect();
    let mut ran = Vec::new();
    for &at in &first {
        if let Some((verdict, vacuous)) = shared.safety[at].take() {
            ran.push((at, verdict, vacuous));
        }
    }
    let open: Vec<usize> = (first.iter().copied())
        .filter(|at| !ran.iter().any(|(a, _, _)| a == at))
        .collect();
    let decided = in_parallel(open.clone(), rdra_ish_core::jobs(), |at| {
        decide(at, caps, false)
    });
    // A run that met the memory limit runs again alone, with the whole room of the pool
    // (`Caps::alone`): where it stops then depends on the run alone, as at one job
    // (claims N4, N17).
    for (&at, (verdict, vacuous, crowded, plains)) in open.iter().zip(decided) {
        let (verdict, vacuous, _, plains) = match crowded {
            true => {
                drop((verdict, vacuous, plains));
                decide(at, caps.alone(), true)
            }
            false => (verdict, vacuous, crowded, plains),
        };
        for (k, plain) in plains {
            shared.plain[k] = Some(plain);
        }
        ran.push((at, verdict, vacuous));
    }
    // In job order, as the cones were before some came decided.
    ran.sort_by_key(|(at, _, _)| *at);
    for (at, verdict, vacuous) in ran {
        found.extend(vacuous);
        out[at] = Some(verdict);
    }
    for at in 0..jobs.len() {
        if let (Some(by), Some(_)) = (covers[at], cone(at)) {
            out[at] = Some(match out[by].as_ref().is_some_and(BfsCone::passed) {
                true => BfsCone::Covered(by),
                false => match shared.safety[at].take() {
                    Some((verdict, _)) => verdict,
                    None => alone(at, caps.alone()).0,
                },
            });
        }
    }
    (out, found)
}

/// What BFS decided of the safety cones.
#[derive(Default)]
pub(super) struct Safety {
    /// Distinct invariants and after-asserts violated.
    pub(super) violated: usize,
    /// Cones the state cap or the memory limit stopped before a violation.
    pub(super) capped: usize,
    /// The engine's work budget is a reason for one of `capped`.
    pub(super) over_work: bool,
    /// Violations of reduced cones that do not lift to their cone (claim N16): tool errors.
    pub(super) faults: usize,
    /// Cones whose stored graph fails its closure check (`ComponentRun::closure`): tool
    /// errors.
    pub(super) closure_faults: usize,
}

/// Prints each safety cone's run line and renders each violation with its BFS trace.
pub(super) fn report_bfs_cones(
    program: &ResolvedProgram,
    model: &SemanticModel,
    jobs: &[Job],
    cones: &[Option<BfsCone>],
    mut json: Option<&mut VerifyJsonReport>,
) -> Safety {
    let mut out = Safety::default();
    let mut reported = BTreeSet::new();
    for (job, cone) in jobs.iter().zip(cones) {
        let Some(cone) = cone else {
            continue;
        };
        textln!(
            json.is_none(),
            "{}",
            cone.line(&job.module, &job.checks, jobs)
        );
        let cone = cone.underlying();
        if let BfsCone::Ran { faults, .. } = cone {
            // As a liveness lasso that fails its own check (`report.rs`): one `LassoFault`
            // line, counted with those.
            for d in faults {
                eprintln!(
                    "error[LassoFault]: {} [{}]: {}",
                    job.module,
                    job.checks.join(", "),
                    d.diag
                );
            }
            out.faults += faults.len();
        }
        if let BfsCone::Ran {
            closure: Closure::Faults(faults),
            ..
        } = cone
        {
            for f in faults {
                eprintln!(
                    "error[ClosureFault]: {} [{}]: {f}",
                    job.module,
                    job.checks.join(", ")
                );
            }
            out.closure_faults += 1;
        }
        // A check several cones hold is reported once, from the first cone that breaks it, so
        // the count does not depend on how the cones overlap.
        for d in cone
            .violations()
            .filter(|d| reported.insert(d.diag.name(&[])))
        {
            let finding =
                Finding::rendered(program, model, &d.diag, TraceSource::Bfs, json.is_some())
                    .expect("a violation renders");
            eprintln!("{finding}");
            if let Some(json) = json.as_deref_mut() {
                let kind = match d.diag {
                    StateDiag::ConstraintViolated { .. } => CheckKind::Invariant,
                    StateDiag::AfterAssertViolated { .. } => CheckKind::AfterAssert,
                    _ => unreachable!("a safety cone reports only invariant or assert violations"),
                };
                json.safety_violation(finding, kind);
            }
        }
        if cone.verdict().is_none() {
            out.capped += 1;
            out.over_work |= cone.work().is_some();
        }
    }
    out.violated = reported.len();
    out
}

#[cfg(test)]
mod tests {
    use super::state_model_cones;
    use rdra_ish_core::lifecycle::{Bounds, Caps, QuotientCache, Scope, Target, TransitionSystem};
    use rdra_ish_core::load_project;
    use rdra_ish_core::memory::{MemoryPool, MemorySize};
    use std::path::Path;

    /// A cone whose reduced run found a violation that does not lift (`LiftFault`) is a tool
    /// error, never `ok`, though `found` holds no violation and the run is complete (claim N16); it
    /// covers no other cone.
    #[test]
    fn a_violation_that_does_not_lift_makes_the_cone_a_tool_error() {
        use super::BfsCone;
        use crate::tlc_output::Outcome;
        use rdra_ish_core::lifecycle::{
            Closure, ClosureSkip, Diag, LassoFault, ModelRef, RunEnd, Site, StateDiag,
        };

        let fault = Diag {
            entities: Vec::new(),
            diag: StateDiag::LiftFault {
                name: "Forbidden_Order_0".into(),
                site: Site::bare(ModelRef::EntityInvariant(0)),
                fault: LassoFault::Satisfies,
            },
        };
        let cone = |faults: Vec<Diag>| BfsCone::Ran {
            closure: Closure::Skipped(ClosureSkip::Incomplete),
            unchecked_proof: None,
            states: 7,
            found: Vec::new(),
            faults,
            rechecks: Vec::new(),
            end: RunEnd::Complete,
            memory: false,
            work: None,
            orbits: None,
            peak: 0,
            havoc: None,
        };
        assert_eq!(cone(Vec::new()).verdict(), Some(Outcome::Ok));
        let faulty = cone(vec![fault]);
        assert_eq!(faulty.verdict(), Some(Outcome::ToolError));
        assert!(!faulty.passed());
    }

    /// A complete run whose stored graph fails its closure check (`ComponentRun::closure`)
    /// makes the cone a tool error, never `ok`, though it found no violation; a run past the
    /// check's cap says so on its line and keeps its verdict.
    #[test]
    fn a_run_that_fails_its_closure_makes_the_cone_a_tool_error() {
        use super::BfsCone;
        use crate::tlc_output::Outcome;
        use rdra_ish_core::lifecycle::{
            Closure, ClosureClause, ClosureSkip, RunEnd, CLOSURE_MOVES, CLOSURE_STATES,
        };

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = load_project(
            &[root.join("samples/formal-verification/check_unmet.rdra")],
            None,
        )
        .expect("load check_unmet")
        .model;
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        let mut run = ts.run(Caps::VERIFY);
        assert!(run.complete);
        // The run's report of the rule it breaks, lost: a stored state breaks a rule it passed.
        run.diags.clear();
        let closure = run.closure(CLOSURE_STATES, CLOSURE_MOVES);
        let Closure::Faults(faults) = &closure else {
            panic!("the closure check passed: {closure:?}");
        };
        assert_eq!(faults[0].clause, ClosureClause::Rule);
        let cone = |closure: Closure| BfsCone::Ran {
            closure,
            states: run.states.len() as u128,
            found: Vec::new(),
            faults: Vec::new(),
            rechecks: Vec::new(),
            end: RunEnd::Complete,
            memory: false,
            work: None,
            orbits: None,
            peak: 0,
            unchecked_proof: None,
            havoc: None,
        };
        let faulty = cone(closure.clone());
        assert_eq!(faulty.verdict(), Some(Outcome::ToolError));
        assert_eq!(faulty.module_verdict(), Some(Outcome::ToolError));
        assert!(!faulty.passed());
        let capped = cone(Closure::Skipped(ClosureSkip::Cap {
            states: run.states.len(),
            moves: run.moves(),
        }));
        assert_eq!(capped.verdict(), Some(Outcome::Ok));
        assert!(capped
            .line("Cone_X", &["X".into()], &[])
            .contains("closure not checked: over"));
    }

    /// Under a memory limit the entity pass releases each entity cone that stops, and the TLC
    /// side reads none of them: a reader of a released cone's graph panics (#284).
    #[test]
    fn tlc_reads_no_stopped_entity_cone() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = load_project(&[root.join("samples/patent-ops")], None)
            .expect("load patent-ops")
            .model;
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        let entities: Vec<Target> = (ts.targets().into_iter())
            .filter(|t| matches!(t, Target::Entity(_)))
            .collect();
        let limit = MemorySize::from_bytes(1 << 20).expect("a size");
        let caps = Caps::VERIFY.charged_to(MemoryPool::for_command(limit, "--memory"));
        let run = ts.explore_targets_reduced_in(&entities, caps, &QuotientCache::new(), &[]);
        let stopped = run.cones.iter().filter(|c| !c.run.complete).count();
        assert!(stopped > 0, "some entity cone stops at 1MiB");
        let complete = run.cones.iter().filter(|c| c.run.complete).count();
        let models = state_model_cones(&ts, &run);
        assert!(
            models.cones.len() + models.skipped.len() <= complete,
            "TLC takes complete cones alone"
        );
    }

    /// A cone stopped at the memory limit, every check of it proved: the proof decides it
    /// `ok` only when its kept set was held to explored states (`prove::Held::complete`).
    /// Otherwise the cone stays undecided, and its line says why.
    #[test]
    fn a_proof_decides_a_capped_cone_only_once_its_kept_set_was_checked() {
        use super::super::jobs::ConeSystem;
        use super::BfsCone;
        use crate::tlc_output::Outcome;
        use rdra_ish_core::lifecycle::{Closure, ClosureSkip, RunEnd};
        use rdra_ish_emit::tla::{self, PrintMode};
        use std::collections::{BTreeMap, BTreeSet};

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = load_project(
            &[root.join("samples/formal-verification/check_met.rdra")],
            None,
        )
        .expect("load check_met")
        .model;
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        // The whole system as the cone: its checks are the whole system's.
        let cone = ConeSystem {
            cone: ts.target_cone(Target::Invariant(0)),
            targets: vec![Target::Invariant(0)],
            names: tla::print(&ts, PrintMode::Safety, "Cone_Test").names,
            system: ts.clone(),
            steps: BTreeMap::new(),
            havoc: None,
        };
        let capped = || BfsCone::Ran {
            closure: Closure::Skipped(ClosureSkip::Incomplete),
            unchecked_proof: None,
            havoc: None,
            states: 5,
            found: Vec::new(),
            faults: Vec::new(),
            rechecks: Vec::new(),
            end: RunEnd::Capped,
            memory: true,
            work: None,
            orbits: None,
            peak: 0,
        };
        assert!(cone.system.after_asserts().is_empty());
        let proved: BTreeSet<usize> = (0..ts.invariants().len()).collect();
        let checked = capped().decided_by_proof(&ts, &cone, &proved, None);
        assert!(matches!(checked, BfsCone::Proved { states: 5, .. }));
        assert_eq!(checked.verdict(), Some(Outcome::Ok));
        let why = "no explored state was read for 1 of the 3 formulas of the proof's kept set (x)";
        let unchecked = capped().decided_by_proof(&ts, &cone, &proved, Some(why));
        assert_eq!(unchecked.verdict(), None);
        let line = unchecked.line("Cone_Test", &[], &[]);
        assert!(line.contains(": not decided ("), "{line}");
        assert!(
            line.contains(&format!("not decided by proof: {why}")),
            "{line}"
        );
        // A rule left unproved leaves the cone as it was, with no note.
        let unproved = capped().decided_by_proof(&ts, &cone, &BTreeSet::new(), Some(why));
        assert!(!unproved.line("Cone_Test", &[], &[]).contains("by proof"));
    }
}
