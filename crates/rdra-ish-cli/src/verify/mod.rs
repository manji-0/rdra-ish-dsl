//! `rdra-ish verify`: check every invariant, after-assert, and temporal property on its own
//! cone, and a temporal property on the whole system only when its cone does not decide it.
//! The native checker decides each one on the graph BFS explores: a safety cone by the
//! explorer (`bfs_cones`), `stable`, `unchanged`, and `precedes` on their cones
//! (`TransitionSystem::decide_property`), and `always`, `eventually`, and `leads_to` by the
//! runs `property_cone` defines (`native_property`), the whole-model run included
//! (`native_wholes`), under `--temporal-budget` and `WHOLE_MODEL_STATE_CAP` (under TLC, or `--max-states`).
//!
//! A cone (`TransitionSystem::target_cone`) is closed: its restricted system reaches exactly
//! the projection of the whole system's states, so a safety verdict on the cone is the
//! verdict on the whole model. A property's cone (`property_cone`) also keeps the actions its
//! `.fair` names whole, so their weak fairness restricts to it; the whole model's
//! `WF_vars(Next)` does not, which is what `property_cone::Verdict` decides.
//!
//! `--with-tlc` also prints a TLA+ module per run and has TLC run the same cones and the
//! same ladder of property runs beside the native checker, each property alone, because TLC
//! does not say which property its lasso violates. A check the two engines decide
//! differently is a tool bug (`disagreements`): the run fails and keeps its specs. A check
//! one engine leaves undecided is no disagreement.

/// `print!`, `println!`, and `eprintln!` of the modules below record what they print
/// (`transcript`).
macro_rules! print {
    ($($args:tt)*) => {
        $crate::verify::transcript::say(
            $crate::verify::transcript::Stream::Out,
            format_args!($($args)*),
        )
    };
}
macro_rules! println {
    ($($args:tt)*) => {
        $crate::verify::transcript::say(
            $crate::verify::transcript::Stream::Out,
            format_args!("{}\n", format_args!($($args)*)),
        )
    };
}
macro_rules! eprintln {
    ($($args:tt)*) => {
        $crate::verify::transcript::say(
            $crate::verify::transcript::Stream::Err,
            format_args!("{}\n", format_args!($($args)*)),
        )
    };
}

macro_rules! textln {
    ($text:expr, $($args:tt)*) => {
        if $text {
            println!($($args)*);
        }
    };
}

mod at_bound;
mod bfs;
mod certify;
mod classes;
mod compare;
mod end;
mod escalate;
mod jobs;
mod json;
mod kept;
mod lemmas;
mod native;
mod plan;
mod refined;
mod refuted;
mod report;
mod schedule;
mod shared;
mod specs;
mod state_models;
mod tlc;
mod tlc_tool;
mod transcript;

use self::bfs::{
    bfs_cones, decide_by_proof, explored_properties, recheck_cones, report_bfs_cones, state_models,
    BfsCone, Explored, Safety, STATE_MODEL_TLC_STATES,
};
use self::compare::{disagreements, unreplayed};
use self::end::{End, RunResult, TlcEnd};
use self::jobs::{cone_jobs, explored_jobs, property_jobs, Job, JobKind};
use self::json::{UncheckedJson, VerifyJsonReport};
use self::native::{native_properties, native_wholes, Native, Natives};
use self::report::{print_plan, print_unchecked, report_properties, PrintFaults, Temporal};
use self::schedule::{Machine, Pool};
use self::shared::Shared;
use self::specs::{out_names, spec_dir, write_specs_and_index, write_whole_specs};
use self::state_models::{run_state_models, state_model_disagreements, state_model_jobs};
use self::tlc::{covering, run_cones, run_tlc_wholes, tlc_failures, Ran};
pub(crate) use self::tlc_tool::find_on_path;
use self::tlc_tool::Tlc;
use crate::cli::VerifyFormat;
use crate::export::{checked_system, Modules};
use crate::memory::VerifySplit;
use crate::prove::{find_z3, run_proof, Claim, Marks, ProofStatus, Z3Tool};
use crate::state_findings::{render_violation, Finding, TraceSource};
use crate::tlc_output::Outcome;
use anyhow::Result;
use rdra_ish_core::lifecycle::prove::{unverified_z3_note, Z3};
use rdra_ish_core::lifecycle::{Built, Caps, ClassCut, QuotientCache, Scope, Target, WorkBudget};
use rdra_ish_core::memory::MemoryPool;
use rdra_ish_core::stack::spawn_scoped;
use rdra_ish_core::{ResolvedProgram, SemanticModel};
use rdra_ish_emit::tla::{self, PrintMode, TlaNames};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Distinct states a whole-model temporal run under TLC may reach before it is stopped,
/// unless `--max-states` replaces it. TLC's heap has a size, so it needs a bound;
/// the native runs have none by default, and `--temporal-budget` stops them.
const WHOLE_MODEL_STATE_CAP: usize = 1 << 21;

/// What a whole-model run gets: `--temporal-budget` seconds, and a state cap.
#[derive(Clone, Copy)]
pub(super) struct WholeRun {
    pub(super) budget: Duration,
    /// `--max-states`; `None`: no cap natively, `WHOLE_MODEL_STATE_CAP` under TLC.
    pub(super) states: Option<usize>,
}

impl WholeRun {
    /// `caps` for a run that starts now: this cap on states, and the time budget from now.
    pub(super) fn caps(self, caps: Caps) -> Caps {
        self.states(caps).until(Instant::now() + self.budget)
    }

    /// `caps` with this cap on states alone.
    pub(super) fn states(self, caps: Caps) -> Caps {
        caps.with_states(self.states.unwrap_or(usize::MAX))
    }
}

/// `--with-tlc`: TLC runs beside the native checker.
pub struct WithTlc {
    /// `--tlc-jar`: run TLC from `tla2tools.jar`; else `RDRA_TLC_JAR`, else `tlc` on PATH.
    pub jar: Option<PathBuf>,
    /// `--tlc-jobs`, else `RDRA_TLC_JOBS`: the most TLC runs at once.
    pub jobs: Option<usize>,
    /// `--tlc-workers`, else `RDRA_TLC_WORKERS`: every TLC run's workers.
    pub workers: Option<usize>,
    /// `--plan`: write the TLC launches to this file and start no TLC.
    pub plan: Option<PathBuf>,
}

/// What `verify` spends on a check it may not finish, and whether one it leaves undecided
/// fails the run.
#[derive(Debug)]
pub struct Budget {
    /// Seconds a temporal property's whole-model run gets.
    pub temporal: Duration,
    /// `--max-patterns`; default `Caps::VERIFY`'s. It caps a run that builds an entity
    /// view, and `verify` builds none (#251), so it stops none of its runs.
    pub max_patterns: Option<usize>,
    /// `--max-states`: the state cap of every BFS run, the whole-model one and TLC's included.
    /// Without it BFS has no state cap; TLC's whole-model run keeps `WHOLE_MODEL_STATE_CAP`.
    pub max_states: Option<usize>,
    /// `--deny-undecided`: an undecided finding is an error, not a warning.
    pub deny_undecided: bool,
    /// z3 tries each state rule for any number of rows; `None` under `--no-prove`.
    pub prove: Option<Prove>,
    /// `--memory`, split between this process and the TLC runs under `--with-tlc`.
    pub memory: VerifySplit,
    /// `--work`, else `work` under `[verify]`: the symbolic engine's work budget.
    pub work: Option<WorkBudget>,
    /// `--certify`: compare the system and its exact cones with the semantic reference
    /// (`certify::certify`) before any check runs.
    pub certify: bool,
    /// `--havoc-split`: decide a safety cone first on its havoc split
    /// (`TransitionSystem::havoc_cone`).
    pub havoc_split: bool,
    /// Not `--no-refines-skip`: leave to the model's `refines(...)` block the checks it decides
    /// (`refined::decide`).
    pub refines_skip: bool,
}

/// The proof `verify` runs unless `--no-prove`.
#[derive(Debug)]
pub struct Prove {
    /// `--z3`: the binary; else `RDRA_Z3`, else `z3` on PATH.
    pub z3: Option<PathBuf>,
    /// `--deny-unproved`: a rule left unproved fails the run.
    pub deny_unproved: bool,
    /// `--prove` or `--deny-unproved`: the run asked for the proof, so a missing z3 is an
    /// error, not a note that the proof was skipped.
    pub required: bool,
}

pub(super) fn run(
    (program, model): (&ResolvedProgram, &SemanticModel),
    out: Option<PathBuf>,
    bounds: rdra_ish_core::lifecycle::Bounds,
    scope: &Scope,
    budget: Budget,
    with_tlc: Option<WithTlc>,
    (format, inputs, no_cache): (VerifyFormat, &[PathBuf], bool),
) -> Result<()> {
    rdra_ish_core::perf::pass("build_ts");
    let built = checked_system(model, bounds.clone(), scope)?;
    // A run that writes specs, or that asks for a second engine or the reference, runs.
    let entry = match no_cache || out.is_some() || with_tlc.is_some() || budget.certify {
        true => None,
        false => kept::Entry::of((program, model), inputs, (format, &bounds, scope, &budget)),
    };
    if let Some(entry) = &entry {
        if let Some(run) = entry.read() {
            return run.replay();
        }
        transcript::start();
    }
    let mut report = match format {
        VerifyFormat::Text => None,
        VerifyFormat::Json => Some(VerifyJsonReport::new(
            program,
            model,
            inputs,
            scope,
            &bounds,
            &budget,
            with_tlc.is_some(),
        )),
    };
    let result = run_checks(
        (program, model),
        out,
        (built, bounds),
        scope,
        budget,
        with_tlc,
        report.as_mut(),
    );
    if let Some(report) = report {
        report.write()?;
    }
    let Ended { settled, end } = result?;
    if let (true, Some(entry)) = (settled, entry) {
        entry.write(kept::Kept {
            error: end.as_ref().err().map(|e| e.to_string()),
            printed: transcript::take(),
        });
    }
    end
}

/// A run that came to its `result:` line.
struct Ended {
    /// `End::settled`.
    settled: bool,
    end: Result<()>,
}

fn run_checks(
    (program, model): (&ResolvedProgram, &SemanticModel),
    out: Option<PathBuf>,
    (built, bounds): (Built, rdra_ish_core::lifecycle::Bounds),
    scope: &Scope,
    Budget {
        temporal: whole_time,
        max_patterns,
        max_states,
        deny_undecided,
        prove,
        memory,
        work,
        certify,
        havoc_split,
        refines_skip,
    }: Budget,
    with_tlc: Option<WithTlc>,
    mut json: Option<&mut VerifyJsonReport>,
) -> Result<Ended> {
    let text = json.is_none();
    let (mut ts, selection, unchecked) = (built.ts, built.selection, built.unchecked);
    #[cfg(feature = "perf")]
    ts.perf_guards_line();
    let (out, whole_name) = out_names(out);
    let keep = out.is_some();
    let names = TlaNames::new(&ts);

    // A scope checks no property: `--buc` drops use cases fairness would read, and an error
    // `--entity` defers may sit in a property's cone.
    let temporal = !ts.properties().is_empty() && scope.is_whole();
    // The whole-model module keeps the name `-o` gives it; the generated names yield.
    let mut modules = match keep || with_tlc.is_some() {
        true => Modules::default(),
        false => Modules::unread(),
    };
    let whole_stem = whole_name.clone();
    let whole_name = match temporal {
        true => modules.claim(&whole_name),
        false => whole_name,
    };
    // A `.lemma()` rule only helps `--prove`, which keeps a lemma only when it proves it, so
    // no cone runs for one: a lemma that joins two large cones would cost more than the rules
    // it helps. `check` still checks it.
    let lemmas = rdra_ish_core::lifecycle::prove::lemma_invariants(model, &ts);
    let mut targets: Vec<Target> = selection
        .targets
        .iter()
        .copied()
        .filter(|t| !matches!(t, Target::Invariant(i) if lemmas.contains(i)))
        .collect();
    // No `--max-states`: no state cap. No run of `verify` reads an entity view, so none gathers the patterns the pattern cap counts (#251).
    let caps = Caps::new(
        max_patterns.unwrap_or(Caps::VERIFY.patterns),
        max_states.unwrap_or(usize::MAX),
    )
    .charged_to(MemoryPool::unlimited())
    .without_views()
    // A run that writes modules, for `-o` or TLC, reduces under the TLA+ cell budget, so TLC
    // checks the cones BFS explores; one that writes none is not bounded by it (2026-12-06).
    .with_cell_budget(keep || with_tlc.is_some())
    // Without modules to match, each cone runs with one value per class (claim A31).
    .with_class_cut(match keep || with_tlc.is_some() {
        true => ClassCut::Off,
        false => ClassCut::Every,
    })
    .with_work(work)
    .with_capped_over_work();
    let budget = WholeRun {
        budget: whole_time,
        states: max_states,
    };
    // The checks the model's `refines(...)` block decides at these bounds leave the run: no
    // cone, property run or TLC run checks them, and the proof alone still reads a rule
    // (`refined.rs`). The proof keeps the whole selection; the plan, the cones and the entity
    // pass see what is left.
    let refined = match refines_skip {
        true => {
            let z3 = prove.as_ref().and_then(|p| find_z3(p.z3.clone()).ok());
            self::refined::decide(program, model, &ts, scope, &targets, &bounds, caps, z3)
        }
        false => None,
    };
    let proof_selection = selection.clone();
    let mut selection = selection;
    if let Some(r) = &refined {
        let left = |t: &Target| !matches!(t, Target::Invariant(i) if r.decides_rule(&ts.invariants()[*i].name));
        targets.retain(left);
        selection.targets.retain(left);
        ts.drop_properties(|p| r.decides_property(&p.name));
    }
    let ts = ts;
    let selection = selection;
    // The quotients the passes that reduce cones share: a sub-lifecycle many cones have is
    // explored and partitioned once (#252). The entity pass, the last of them, drops it.
    let quotients = QuotientCache::new();
    rdra_ish_core::perf::pass("cone_jobs");
    // Under `--havoc-split` each safety cone gets its havoc split, cut along the parties the
    // model declares when that keeps fewer vars (#686).
    let parties = havoc_split.then(|| rdra_ish_core::system::entity_parties(model));
    let mut jobs = cone_jobs(
        &ts,
        &names,
        &targets,
        &mut modules,
        caps,
        &quotients,
        parties.as_ref(),
    );
    let cones = jobs.len();
    let line = rdra_ish_core::lifecycle::BoundsLine::verify(bounds, Some(caps))
        .of(model)
        .with_scope(scope.line(model, &selection));
    if let Some(report) = json.as_deref_mut() {
        report.bounds.text = line.to_string();
        report.unchecked_sets = scope.is_whole().then(|| UncheckedJson::list(&unchecked));
    } else {
        print_plan(
            &line,
            (model, &ts),
            (scope, &selection),
            (cones, temporal, with_tlc.is_some()),
            budget.budget,
        );
        if scope.is_whole() {
            print_unchecked(&unchecked);
        }
        if let Some(r) = &refined {
            r.print_plan();
        }
    }
    // `--certify` runs before BFS, so its line follows the plan's. A system that differs from
    // the reference is what every verdict would be read from: the run stops before any.
    if certify {
        let faults = self::certify::certify(model, &ts, scope, text);
        if faults > 0 {
            if let Some(report) = json {
                report.result = self::end::RunResult::ToolError;
            } else {
                eprintln!("result: tool_error");
            }
            anyhow::bail!(
                "verification failed: {faults} system(s) --certify finds different from the semantic reference (a tool bug, not a finding about the model); no check was decided"
            );
        }
    }
    let mut whole_modules = Vec::new();
    if temporal {
        rdra_ish_core::perf::pass("property_jobs");
        jobs.extend(property_jobs(&ts, &names, &mut modules, caps, &quotients));
        whole_modules = (0..ts.properties().len())
            .map(|i| modules.claim(&format!("{whole_stem}_{}", names.property(i))))
            .collect();
        // TLC's second opinion on `stable`, `unchanged`, and `precedes`; the native checker
        // decides them without a job.
        if with_tlc.is_some() {
            jobs.extend(explored_jobs(&ts, &names, &mut modules));
        }
    }
    // The modules are written for `-o`, a run by hand, and for TLC under `--with-tlc`.
    rdra_ish_core::perf::pass("emit_setup");
    let dir = match keep || with_tlc.is_some() {
        true => Some(spec_dir(out)?),
        false => None,
    };
    if with_tlc.is_some() {
        if let (false, Some(dir)) = (keep, &dir) {
            crate::children::work_in(dir.clone());
        }
        crate::children::end_on_signals();
    }
    // The whole-model module with every property, for a run by hand; a property runs on it
    // only when its cone leaves it undecided.
    let whole =
        (temporal && dir.is_some()).then(|| tla::print(&ts, PrintMode::Temporal, &whole_name));
    // TLC starts on the cones while BFS and the proof run here: none reads what another
    // finds. A failure to write the specs or to find a tool is reported after what BFS and
    // the proof print, and starts no TLC run.
    let written = dir
        .as_ref()
        .map(|dir| write_specs_and_index(dir, &jobs, &whole));
    let machine = (with_tlc.as_ref()).map_or(Machine::here(None, None), |w| {
        Machine::here(w.workers, w.jobs)
    });
    // The cone runs pick their jobs as BFS counts them (#384), on half of TLC's memory until
    // BFS ends and all of it after.
    let pool = Pool::new(machine, memory.cones, jobs.len(), false);
    // `--plan` writes the launches for a caller that runs TLC itself, and starts none.
    let plan = with_tlc.as_ref().and_then(|w| w.plan.clone());
    let tlc = with_tlc
        .filter(|_| plan.is_none())
        .map(|w| Tlc::find(w.jar));
    // Without z3 a run that did not ask for the proof skips it with a note, and runs as
    // `--no-prove` would; one that asked (`--prove`, `--deny-unproved`) fails with the error.
    let (prove, z3) = match prove.map(|p| (find_z3(p.z3.clone()), p)) {
        Some((Err(missing), p)) if !p.required => {
            eprintln!("{}", missing.note());
            (None, None)
        }
        Some((found, p)) => (Some(p), Some(found.map_err(anyhow::Error::from))),
        None => (None, None),
    };
    let start = match (&dir, &written, &tlc, &z3) {
        (Some(dir), Some(Ok(_)), Some(Ok(tlc)), None | Some(Ok(_))) => Some((tlc, dir)),
        _ => None,
    };
    let mut rechecked = BTreeMap::new();
    let (bfs, mut natives, explored, proof, cones_ran) = std::thread::scope(|threads| {
        let cones = start.map(|(tlc, dir)| {
            spawn_scoped(threads, || run_cones(tlc, dir, &modules, &jobs, &pool))
        });
        // A cone the entity, safety and property passes share runs once (#209): the pass that
        // runs it first decides the later passes' jobs on its run.
        let covers = covering(&jobs);
        let mut shared = Shared::new(&jobs);
        let wanted = Shared::wanted(&jobs);
        rdra_ish_core::perf::pass("entity_pass");
        let bfs = state_models(
            program,
            model,
            &ts,
            scope,
            &selection,
            caps,
            start.is_some(),
            quotients,
            &wanted,
            |run| shared.decide_on(&ts, &jobs, &covers, run),
            json.as_deref_mut(),
        );
        let shared_safety: Vec<Option<&BfsCone>> = (shared.safety.iter())
            .map(|s| s.as_ref().map(|(c, _)| c))
            .collect();
        pool.learn(counted(&shared_safety, &shared, &[]));
        rdra_ish_core::perf::pass("safety_pass");
        let (mut safety, mut vacuous) = bfs_cones(&ts, &jobs, caps, &covers, &mut shared);
        // A violation a cone cannot vouch for is decided on its exact cone before the proof
        // reads what BFS refuted.
        recheck_cones(&ts, safety.iter_mut().flatten(), caps, &mut rechecked);
        let safety_ran: Vec<Option<&BfsCone>> = safety.iter().map(Option::as_ref).collect();
        pool.learn(counted(&safety_ran, &shared, &[]));
        // The proof needs only the rules the safety pass refuted, so it starts here, beside
        // the property and whole-model passes, its z3 processes on cores the TLC runs leave
        // idle. Its lines print where they always have.
        let proof = match (&prove, z3) {
            (Some(Prove { deny_unproved, .. }), Some(z3)) => {
                let refuted = refuted::refuted(&ts, &jobs, &safety);
                let (ts, selection, pool, deny) = (&ts, &proof_selection, &pool, *deny_unproved);
                Some(spawn_scoped(threads, move || {
                    let _cores = pool.hold_cores(rdra_ish_core::jobs());
                    let z3 = z3.map(|z3| {
                        let version = Z3::version(&z3).unwrap_or_default();
                        (z3, version)
                    });
                    // A z3 the limits were not measured on: the note prints even when the
                    // proof then fails.
                    let note = z3.as_ref().ok().and_then(|(_, v)| unverified_z3_note(v));
                    let ran = z3.and_then(|(z3, version)| {
                        let marks = Marks::of(model, ts);
                        let twin = rdra_ish_core::lifecycle::prove::mining_twin(model, scope, ts);
                        let tool = Z3Tool {
                            binary: &z3,
                            version: &version,
                        };
                        let claim = Claim::of(model, scope, ts, &selection.deferred);
                        run_proof(
                            ts,
                            twin.as_ref(),
                            selection,
                            &marks,
                            &refuted,
                            tool,
                            deny,
                            claim,
                        )
                    });
                    (note, ran)
                }))
            }
            _ => None,
        };
        rdra_ish_core::perf::pass("property_pass");
        let (properties, property_vacuous) = native_properties(&ts, &jobs, caps, &mut shared);
        pool.learn(counted(&[], &shared, &properties));
        // A `--buc` drops use cases that may reach a premise.
        if scope.bucs.is_empty() {
            vacuous.extend(property_vacuous);
            for d in vacuous {
                if let Some(text) = render_violation(program, model, &d.diag, TraceSource::Bfs) {
                    eprintln!("{}", Finding::new(&d.diag, &[], text));
                }
            }
        }
        rdra_ish_core::perf::pass("explored_props");
        let explored = match temporal {
            true => explored_properties(program, model, &ts, caps, budget, json.as_deref_mut()),
            false => Explored::default(),
        };
        let open: Vec<usize> = jobs
            .iter()
            .zip(&properties)
            .filter_map(|(job, native)| match (&job.kind, native) {
                (JobKind::PropertyCone(p), Some(n)) if n.goes_whole() => Some(p.index),
                _ => None,
            })
            .collect();
        rdra_ish_core::perf::pass("wholes");
        let wholes = native_wholes(&ts, &open, caps, budget);
        // BFS has let go of its half: the cone runs that start from here take all of it.
        pool.bfs_ended(memory.wholes);
        rdra_ish_core::perf::pass("proof");
        let proof = match proof.map(|p| p.join()) {
            Some(Ok((note, ran))) => {
                if let Some(note) = note {
                    eprintln!("{note}");
                }
                ran.map(|run| {
                    if text {
                        print!("{}", run.text);
                    }
                    Some(run)
                })
            }
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            None => Ok(None),
        };
        let cones_ran = cones.map(|cones| match cones.join() {
            Ok(ran) => ran,
            Err(panic) => std::panic::resume_unwind(panic),
        });
        let natives = Natives {
            safety,
            properties,
            wholes: open.into_iter().zip(wholes).collect(),
        };
        (bfs, natives, explored, proof, cones_ran)
    });
    rdra_ish_core::perf::pass("report");
    // A lemma the proof left open, or every selected lemma when no proof ran, that no cone
    // checks is decided by nothing in the run: it is not decided, as a check a cap left open
    // is (`lemmas.rs`).
    let not_proved: BTreeMap<usize, Option<ProofStatus>> = match &proof {
        Ok(Some(run)) => (run.lemmas_not_proved.iter())
            .map(|(i, s)| (*i, Some(*s)))
            .collect(),
        Ok(None) => (proof_selection.targets.iter())
            .filter_map(|t| match t {
                Target::Invariant(i) if lemmas.contains(i) => Some((*i, None)),
                _ => None,
            })
            .collect(),
        Err(_) => BTreeMap::new(),
    };
    let unchecked = lemmas::unchecked(&ts, &jobs, &not_proved);
    // A cone BFS left open, as it could not finish it, is decided by the rules the proof proved.
    if let Ok(Some(run)) = &proof {
        natives.safety = decide_by_proof(
            &ts,
            &jobs,
            natives.safety,
            &run.proved,
            run.unchecked.as_deref(),
        );
    }
    // A cone every route above left undecided before a violation is decided on its value
    // classes when they decide it, its line saying so (`classes.rs`).
    rdra_ish_core::perf::pass("value_classes");
    let (safety, classes_vacuous) =
        classes::value_classes(&ts, &jobs, natives.safety, caps, rechecked);
    natives.safety = safety;
    if scope.bucs.is_empty() {
        for d in classes_vacuous {
            if let Some(text) = render_violation(program, model, &d.diag, TraceSource::Bfs) {
                eprintln!("{}", Finding::new(&d.diag, &[], text));
            }
        }
    }
    if let Some(report) = json.as_deref_mut() {
        let run = proof.as_ref().ok().and_then(Option::as_ref);
        if let Some(run) = run {
            report.set_proof(run, scope.is_whole(), &ts, &unchecked);
        }
        report.safety_checks(&ts, &jobs, &natives.safety, run);
        report.temporal_checks(&ts, &jobs, &natives, &whole_modules);
        if let Some(r) = &refined {
            report.transfer(r, run);
        }
    }
    let proved = match &proof {
        Ok(Some(run)) => run.proved.clone(),
        _ => Default::default(),
    };
    let at_bound = at_bound::at_bound(&ts, &jobs, &natives, &explored, &proved);
    for d in &at_bound {
        if let Some(text) = render_violation(program, model, &d.diag, TraceSource::Bfs) {
            eprintln!("{}", Finding::new(&d.diag, &[], text));
        }
    }
    if let Some(report) = json.as_deref_mut() {
        report.at_bound(&at_bound, deny_undecided);
    }
    // A rule the proof left unproved and BFS passed is checked again at more instances, on
    // its own cone; a counterexample there is an error.
    let (escalated, escalated_faults) = match &proof {
        Ok(Some(run)) => escalate::escalate(
            (program, model),
            (&ts, &ts.bounds, scope),
            (&jobs, &natives.safety),
            &run.unproved,
            caps,
            json.as_deref_mut(),
        ),
        _ => (0, 0),
    };
    let (proof, proof_error) = match proof {
        Ok(proof) => (proof, None),
        Err(e) => (None, Some(e)),
    };
    let mut end = End {
        bfs,
        explored,
        safety: Safety::default(),
        temporal: Temporal::default(),
        tlc: TlcEnd::default(),
        deny_undecided,
        proof: proof.map(|run| run.tally),
        escalated,
        print_faults: 0,
        unchecked_lemmas: unchecked.len(),
        at_bound: at_bound.len(),
    };
    // Every module the run printed, with or without TLC, that the print-time checks fault
    // (C35, C36): reported before `result:`, and TLC runs none of them.
    let mut print_faults = PrintFaults::default();
    for job in &jobs {
        print_faults.add(job.faulted());
    }
    if let Some(w) = &whole {
        print_faults.add([(w.module_name.as_str(), w.faults.as_slice())]);
    }
    end.bfs.trace_faults += escalated_faults;

    let mut index = match written {
        Some(written) => Some(written?),
        None => None,
    };
    if let (true, Some((_, index_path))) = (keep, &index) {
        textln!(
            text,
            "wrote {} specs and {}",
            jobs.len() + usize::from(whole.is_some()),
            index_path.display()
        );
    }
    let transferred = refined.as_ref().map_or(0, |r| r.decided.len());
    if jobs.is_empty()
        && end.explored.checked == 0
        && ts.reach_properties().is_empty()
        && transferred == 0
        && unchecked.is_empty()
    {
        textln!(text, "nothing to check");
    }
    end.safety = report_bfs_cones(program, model, &jobs, &natives.safety, json.as_deref_mut());
    end.temporal = report_properties(
        program,
        model,
        &ts,
        &jobs,
        &natives,
        &whole_modules,
        json.as_deref_mut(),
    );
    if text {
        if let Some(r) = &refined {
            r.print_checks();
        }
    }
    for (i, status) in &unchecked {
        let name = &ts.invariants()[*i].name;
        match json.as_deref_mut() {
            Some(report) => report.unchecked_lemma(name, *status),
            None => {
                println!("{}", lemmas::line(name, *status));
                println!("{}", lemmas::note(*status));
            }
        }
    }
    let undecided = natives.undecided_lines(&names);
    if let Some(report) = json.as_deref_mut() {
        report
            .undecided
            .extend(undecided.iter().map(|line| line.trim_start().to_string()));
    }
    if let Some(e) = proof_error {
        // The JSON report's `result` starts as this one.
        if text {
            eprintln!("result: tool_error");
        }
        return Err(e);
    }
    // Under `-o` the whole-model module of each property its cone leaves undecided is
    // written, for a run by hand, as TLC's whole-model run writes it.
    if let (true, Some(dir), Some((index, index_path))) = (keep, &dir, &mut index) {
        let open: Vec<usize> = natives.wholes.iter().map(|(i, _)| *i).collect();
        let faulted = write_whole_specs(
            dir,
            (index, index_path),
            (&ts, &names),
            &whole_modules,
            &open,
        )?;
        print_faults.add(faulted.iter().map(|(m, f)| (m.as_str(), f.as_slice())));
    }

    if let (Some(path), Some(dir)) = (&plan, &dir) {
        let n = plan::write_plan(
            path,
            dir,
            (&jobs, &whole_modules),
            (&natives, &end.explored),
            (machine, memory.cones),
        )?;
        textln!(
            text,
            "plan: {} ({n} TLC launches; no TLC ran)",
            path.display()
        );
    }
    let mut disagreed = Vec::new();
    let mut tlc_outcome = None;
    if let Some(tlc) = tlc {
        let tlc = tlc?;
        let dir = dir.as_deref().expect("--with-tlc writes the specs");
        let (index, index_path) = index.as_mut().expect("--with-tlc writes the index");
        let ran = cones_ran.expect("TLC started once the specs and the tools were there")?;
        // Whether TLC ended on a cone counted past the limit before the count came depends on
        // timing; such a cone is not decided by TLC either way.
        let covers = covering(&jobs);
        let counted = |k: usize| {
            (natives.safety.get(k))
                .and_then(|c| c.as_ref())
                .and_then(BfsCone::counted)
        };
        let ran: Vec<Ran> = (ran.into_iter().enumerate())
            .map(|(k, r)| {
                let by = covers[k].map(|by| (jobs[by].module.as_str(), counted(by)));
                r.past_cone_limit(&jobs[k], counted(k), by)
            })
            .collect();
        for (job, r) in jobs.iter().zip(&ran) {
            textln!(text, "tlc: {}", r.line(&job.module, &job.checks));
        }
        let (wholes, whole_ran) = run_tlc_wholes(
            (&tlc, dir),
            (&ts, &names),
            &whole_modules,
            (budget, memory.wholes, machine),
            (&jobs, &ran),
            (index, index_path.as_path()),
            text,
        )?;
        // The state models of the entity cones BFS explored to the end, after the cone runs,
        // whose memory share they take.
        let models = &end.bfs.models;
        let model_jobs = state_model_jobs(dir, &mut modules, models, (index, index_path))?;
        print_faults.add((model_jobs.iter()).map(|j| (j.module.as_str(), j.faults.as_slice())));
        let model_ran = run_state_models(&tlc, dir, &modules, &model_jobs, memory.cones)?;
        for (job, r) in model_jobs.iter().zip(&model_ran) {
            textln!(text, "tlc: {}", r.line(job));
        }
        for (module, states) in &models.skipped {
            textln!(
                text,
                "tlc: {module} ({states} states by BFS): not run, over the limit of {STATE_MODEL_TLC_STATES} states"
            );
        }
        disagreed = disagreements(
            &whole_modules,
            &jobs,
            (&natives, &end.explored),
            (&ran, &whole_ran),
        );
        disagreed.extend(state_model_disagreements(models, &model_jobs, &model_ran));
        for job in &wholes {
            print_faults.add(job.faulted());
        }
        let all_jobs: Vec<&Job> = jobs.iter().chain(&wholes).collect();
        let all_ran: Vec<&Ran> = ran.iter().chain(&whole_ran).collect();
        disagreed.extend(unreplayed((&ts, &names), (&all_jobs, &all_ran)));
        let model_outcomes: Vec<Outcome> = model_ran.iter().map(|r| r.outcome()).collect();
        let outcome = worst(
            all_ran
                .iter()
                .map(|r| r.decision.outcome())
                .chain(model_outcomes.iter().copied()),
        );
        end.tlc.tool_errors = all_ran
            .iter()
            .map(|r| r.decision.outcome())
            .chain(model_outcomes.iter().copied())
            .filter(|o| *o == Outcome::ToolError)
            .count();
        if outcome != Outcome::Ok {
            tlc_failures(
                program,
                model,
                (&ts, &names),
                dir,
                (&all_jobs, &all_ran),
                json.as_deref_mut(),
            );
        }
        for (job, r) in model_jobs.iter().zip(&model_ran) {
            if let Some(why) = &r.error {
                eprintln!(
                    "tlc: {} ({}):\n{why}",
                    job.module,
                    dir.join(format!("{}.tla", job.module)).display()
                );
            }
        }
        tlc_outcome = Some(outcome);
        if let Some(report) = json.as_deref_mut() {
            let undecided = all_jobs.iter().zip(&all_ran).any(|(job, ran)| {
                ran.decision.verdict().is_none()
                    && !wholes.iter().zip(&whole_ran).any(|(whole, ran)| {
                        whole.checks == job.checks && ran.decision.verdict().is_some()
                    })
            }) || !models.skipped.is_empty();
            report.tlc_result = Some(match (disagreed.is_empty(), outcome, undecided) {
                (false, _, _) | (_, Outcome::ToolError, _) => RunResult::ToolError,
                (_, Outcome::Counterexample, _) => RunResult::Counterexample,
                (_, Outcome::Ok, true) => RunResult::NotDecided,
                (_, Outcome::Ok, false) => RunResult::Ok,
            });
        }
    }
    for line in print_faults.lines() {
        eprintln!("{line}");
    }
    end.print_faults = print_faults.modules();
    for d in &disagreed {
        eprintln!("{d}");
    }
    end.tlc.disagreements = disagreed.len();

    // `result:` states the verdict of the whole run; a disagreement reports neither engine's
    // verdict, and counts as a tool error.
    let result = end.result(undecided.len());
    let say = |label: &str, verdict: &str| match verdict {
        "ok" => println!("{label}: ok"),
        other => eprintln!("{label}: {other}"),
    };
    if let Some(report) = json {
        report.result = result;
    } else {
        say("result", result.as_str());
    }
    if let (true, Some(outcome)) = (text, tlc_outcome) {
        say(
            "tlc_result",
            match disagreed.is_empty() {
                true => outcome,
                false => Outcome::ToolError,
            }
            .as_str(),
        );
    }
    if let Some(dir) = &dir {
        let failed = tlc_outcome.is_some_and(|o| o != Outcome::Ok);
        let kept = match (!disagreed.is_empty(), failed) {
            (true, _) => Some("the engines disagree"),
            (false, true) => Some("a check failed"),
            (false, false) => None,
        };
        match (keep, kept) {
            (true, Some(_)) => eprintln!("specs: {}", dir.display()),
            (true, None) => {}
            (false, Some(why)) => eprintln!("specs: {} (kept because {why})", dir.display()),
            (false, None) => {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }
    Ok(Ended {
        settled: end.settled(undecided.len()),
        end: end.finish(&line, &undecided, text),
    })
}

/// The states BFS counted of each safety and property cone job (`BfsCone::counted`,
/// `Plain::counted`, `Native::counted`), for the TLC scheduler (#384), which tells no two counts past `u64` apart.
fn counted(
    safety: &[Option<&BfsCone>],
    shared: &self::shared::Shared,
    properties: &[Option<Native>],
) -> Vec<(usize, u64)> {
    let safety = (safety.iter().enumerate()).filter_map(|(k, c)| Some((k, c.as_ref()?.counted()?)));
    let plain =
        (shared.plain.iter().enumerate()).filter_map(|(k, p)| Some((k, p.as_ref()?.counted()?)));
    let native =
        (properties.iter().enumerate()).filter_map(|(k, n)| Some((k, n.as_ref()?.counted?)));
    (safety.chain(plain).chain(native))
        .map(|(k, n)| (k, u64::try_from(n).unwrap_or(u64::MAX)))
        .collect()
}

/// The worst of `outcomes`: a counterexample over a tool error over `ok`.
fn worst(outcomes: impl IntoIterator<Item = Outcome>) -> Outcome {
    outcomes.into_iter().fold(Outcome::Ok, |a, b| match (a, b) {
        (Outcome::Counterexample, _) | (_, Outcome::Counterexample) => Outcome::Counterexample,
        (Outcome::ToolError, _) | (_, Outcome::ToolError) => Outcome::ToolError,
        _ => Outcome::Ok,
    })
}
