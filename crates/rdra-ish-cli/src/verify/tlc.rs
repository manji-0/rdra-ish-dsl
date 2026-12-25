use super::jobs::{whole_job, ConeSystem, Job, JobKind};
use super::json::VerifyJsonReport;
use super::report::run_line;
use super::schedule::{Machine, Pool, Rank, Slot};
use super::specs::write_whole_specs;
use super::state_models::NOT_RUN;
use super::tlc_tool::Tlc;
use super::{WholeRun, WHOLE_MODEL_STATE_CAP};
use crate::export::Modules;
use crate::memory::TlcHeap;
use crate::property_cone::{AfterPlain, ConeRun, Verdict};
use crate::state_findings::{Finding, TraceSource};
use crate::tlc_env::{current_user_heap, heap_from_states, tlc_env_sized, xmx, Heap, Jit};
use crate::tlc_output::{out_of_memory, progress, summarize, Banner, Outcome, TlcRun};
use crate::tlc_replay::{explain_property, explain_violation};
use anyhow::{Context, Result};
use rdra_ish_core::lifecycle::{StateDiag, TransitionSystem, MOST_STATES};
use rdra_ish_core::{ResolvedProgram, SemanticModel};
use rdra_ish_emit::tla::{self, PrintMode, TlaNames};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The most states of a safety cone TLC checks, by default: those one explicit BFS run
/// numbers (`MOST_STATES`). A cone the symbolic engine decides past them is left to the native
/// checker and its certificate: TLC, at about 10^5 distinct states a second, would not end on
/// it. `RDRA_TLC_CONE_STATES` sets another limit, for tests; it is not documented.
pub(super) const TLC_CONE_STATES: u64 = MOST_STATES as u64;

/// The limit in force: `RDRA_TLC_CONE_STATES`, else `TLC_CONE_STATES`.
fn cone_states_limit() -> u64 {
    std::env::var("RDRA_TLC_CONE_STATES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(TLC_CONE_STATES)
}

/// What the line of a cone past the limit says in place of TLC's run: `by`, the cone it is
/// checked in when that one is past the limit (`covering`).
fn over_states_note(states: u128, by: Option<&str>) -> String {
    let limit = cone_states_limit();
    match by {
        None => format!(
            "not run: the native checker counted {states} states, over TLC's limit of {limit} for a cone"
        ),
        Some(by) => format!(
            "not run: checked in {by}, whose {states} states the native checker counted are over TLC's limit of {limit} for a cone"
        ),
    }
}

/// What a run decides about its checks.
pub(super) enum Decision {
    Decided(Outcome),
    /// The property is not decided, and why. `stop`: why a whole-model run stopped, which
    /// says what to change; `None` when a cone left it undecided.
    Undecided {
        why: String,
        stop: Option<Stop>,
    },
}

impl Decision {
    /// What the run adds to the verdict of the whole: an undecided property fails nothing.
    pub(super) fn outcome(&self) -> Outcome {
        match self {
            Decision::Decided(outcome) => *outcome,
            Decision::Undecided { .. } => Outcome::Ok,
        }
    }

    /// The verdict, when the run gave one.
    pub(super) fn verdict(&self) -> Option<Outcome> {
        match self {
            Decision::Decided(outcome) => Some(*outcome),
            Decision::Undecided { .. } => None,
        }
    }

    pub(super) fn as_str(&self) -> &'static str {
        match self {
            Decision::Decided(outcome) => outcome.as_str(),
            Decision::Undecided { .. } => "not decided",
        }
    }
}

/// Why a whole-model run stopped before it decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Budget,
    StateCap,
    /// A native run reached `MOST_STATES`, which `--max-states` cannot raise.
    StateNumbers,
    Memory,
}

/// One TLC run of a job, under `--with-tlc`.
pub(super) struct Ran {
    pub(super) decision: Decision,
    /// The run whose counterexample is explained: the last one of the job.
    pub(super) run: TlcRun,
    log: String,
    /// What the run line says after the state count.
    pub(super) notes: Vec<String>,
    /// A property cone's runs and what each said, compared with the native runs.
    pub(super) runs: Vec<(ConeRun, Outcome)>,
    /// Why the job did not run, with the hint, printed in place of TLC's output.
    unrun: Option<String>,
    /// What the job's TLC launches cost, printed at the end of its line.
    pub(super) cost: Cost,
}

#[cfg(test)]
impl Ran {
    /// A run that found `run`'s violations, for the comparison's tests.
    pub(super) fn counterexample(run: TlcRun) -> Ran {
        Ran {
            decision: Decision::Decided(Outcome::Counterexample),
            run,
            log: String::new(),
            notes: Vec::new(),
            runs: Vec::new(),
            unrun: None,
            cost: Cost::default(),
        }
    }
}

/// What the TLC launches of one job cost (#384): their wall time added up, the heap of the
/// last, and the workers of the first. A job with no launch costs nothing and prints nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Cost {
    pub(super) secs: f64,
    pub(super) heap: u64,
    pub(super) workers: usize,
    pub(super) launches: usize,
}

impl Cost {
    /// One launch of `secs` seconds at `heap` bytes and `workers`.
    pub(super) fn launch(secs: f64, heap: u64, workers: &str) -> Cost {
        Cost {
            secs,
            heap,
            workers: workers.parse().unwrap_or(1),
            launches: 1,
        }
    }

    /// This cost, then `later`'s launches.
    pub(super) fn then(self, later: Cost) -> Cost {
        match (self.launches, later.launches) {
            (0, _) => later,
            (_, 0) => self,
            _ => Cost {
                secs: self.secs + later.secs,
                heap: later.heap,
                workers: self.workers,
                launches: self.launches + later.launches,
            },
        }
    }

    /// The notes a run line ends with: `<secs> s`, `-Xmx<heap>`, `<n> workers`.
    pub(super) fn notes(&self) -> Vec<String> {
        if self.launches == 0 {
            return Vec::new();
        }
        let workers = match self.workers {
            1 => "1 worker".to_string(),
            n => format!("{n} workers"),
        };
        vec![
            format!("{:.1} s", self.secs),
            format!("-Xmx{}", xmx(self.heap)),
            workers,
        ]
    }
}

impl Ran {
    pub(super) fn line(&self, module: &str, checks: &[String]) -> String {
        let states = self.run.distinct_states;
        let notes: Vec<String> = (self.notes.iter().cloned())
            .chain(self.cost.notes())
            .collect();
        run_line(
            module,
            checks,
            self.decision.as_str(),
            states.map(u128::from),
            &notes,
        )
    }

    /// A job with a module the print-time checks fault (`Job::faulted`): a tool error with
    /// no run, since TLC would only stop at the module's `ASSUME FALSE`.
    fn faulted() -> Ran {
        Ran {
            decision: Decision::Decided(Outcome::ToolError),
            run: TlcRun::parse(""),
            log: String::new(),
            notes: vec![NOT_RUN.to_string()],
            runs: Vec::new(),
            unrun: Some(NOT_RUN.to_string()),
            cost: Cost::default(),
        }
    }

    /// A safety cone the native checker counted past `TLC_CONE_STATES`, or one checked in such
    /// a cone (`by`): not decided by TLC, and not run, or stopped once the count came. No TLC
    /// run of such a cone ends.
    fn over_states(states: u128, by: Option<&str>) -> Ran {
        let why = over_states_note(states, by);
        Ran {
            decision: Decision::Undecided {
                why: why.clone(),
                stop: None,
            },
            run: TlcRun::parse(""),
            log: String::new(),
            notes: vec![why],
            runs: Vec::new(),
            unrun: None,
            cost: Cost::default(),
        }
    }

    /// This run of `job`, or `over_states` for a safety cone the native checker counted past
    /// the limit (`counted`), or one checked in such a cone (`by`: its module and count): TLC
    /// may have ended on it before the count came, and the line must not depend on that. A
    /// violation TLC printed stands.
    pub(super) fn past_cone_limit(
        self,
        job: &Job,
        counted: Option<u128>,
        by: Option<(&str, Option<u128>)>,
    ) -> Ran {
        let limit = u128::from(cone_states_limit());
        let keep = !matches!(job.kind, JobKind::Cone(_))
            || self.decision.verdict() == Some(Outcome::Counterexample);
        match (counted, by) {
            _ if keep => self,
            (Some(states), _) if states > limit => Ran::over_states(states, None),
            (_, Some((by, Some(states)))) if states > limit => Ran::over_states(states, Some(by)),
            _ => self,
        }
    }

    /// A job whose module needs more heap than the share holds: a tool error with no run.
    fn over_share(job: &Job, need: u64, share: u64) -> Ran {
        let (note, report) = TlcHeap::over_share(&job.module, job.module_bytes(), need, share);
        Ran {
            decision: Decision::Decided(Outcome::ToolError),
            run: TlcRun::parse(""),
            log: String::new(),
            notes: vec![note],
            runs: Vec::new(),
            unrun: Some(report),
            cost: Cost::default(),
        }
    }
}

/// Runs `job` at `heap` (`run` with its `-Xmx` in bytes), and once more at twice the heap when
/// the run ran out of memory and the share holds twice it (`TlcHeap::doubled`); the rerun's
/// heap is held of the budget first. A job whose module needs more than the share has no run.
fn run_sized(
    job: &Job,
    heap: TlcHeap,
    (share, slot): (u64, &mut Slot),
    run: impl Fn(u64) -> Result<Ran>,
) -> Result<Ran> {
    let bytes = match heap {
        TlcHeap::OverShare { need } => return Ok(Ran::over_share(job, need, share)),
        TlcHeap::Sized(bytes) | TlcHeap::User(bytes) => bytes,
    };
    let ran = run(bytes)?;
    let (true, Some(more)) = (out_of_memory(&ran.log), heap.doubled(share)) else {
        return Ok(ran);
    };
    slot.regrow(more.charge());
    let doubled = more.bytes().expect("a doubled heap is sized");
    let mut again = run(doubled)?;
    again.cost = ran.cost.then(again.cost);
    again.notes.push(format!(
        "rerun at -Xmx{} after -Xmx{} ran out of memory",
        xmx(doubled),
        xmx(bytes)
    ));
    Ok(again)
}

/// One TLC run of `job`; a cone run with a violation is rerun without the checks it has
/// reported until a rerun reports no new one. With `-continue` TLC reports one violated check
/// per state or step, the first in cfg order, so a check violated only where an earlier one
/// is would otherwise go unreported. The reruns' violations and logs join the first run's.
/// A property cone run that finds a counterexample is followed by the `_WF` run when the
/// verdict asks for it (`property_cone`).
fn run_job(
    tlc: &Tlc,
    dir: &Path,
    modules: &Modules,
    job: &Job,
    (workers, heap): (&str, u64),
    over: Over,
) -> Result<Ran> {
    let cfg = format!("{}.cfg", job.module);
    let safety = matches!(job.kind, JobKind::Cone(_));
    // With several workers TLC reaches the same states, so an `ok` is the `ok` of one
    // worker, but it no longer finds a violation by the shortest trace, nor the same one on
    // every run. A safety cone that does not pass is therefore run again on one worker, and
    // only that run is reported. A property's lasso differs from run to run on one worker too.
    // A run that ran out of memory is not run again on one worker: `run_sized` reruns the job
    // at twice the heap, or reports it.
    let (workers, first) = match (safety, workers) {
        (true, many) if many != "1" => {
            let ran = run_cfg(tlc, dir, &job.module, heap, &cfg, many, safety, over)?;
            if ran.decision.outcome() == Outcome::Ok || out_of_memory(&ran.log) || over().is_some()
            {
                return Ok(ran);
            }
            ("1", Some(ran))
        }
        _ => (workers, None),
    };
    let mut ran = run_cfg(tlc, dir, &job.module, heap, &cfg, workers, safety, over)?;
    if let Some(mut first) = first {
        // The native count came past the limit before the rerun printed a violation: the
        // violation the first run printed, in a run that ended, stands.
        let cut = (ran.decision.verdict() != Some(Outcome::Counterexample))
            .then(over)
            .flatten();
        if let (Some(states), Some(Outcome::Counterexample)) = (cut, first.decision.verdict()) {
            first.notes.push(format!(
                "the rerun on 1 worker stopped once the native checker counted {states} states, over TLC's limit of {} for a cone",
                cone_states_limit()
            ));
            first.cost = first.cost.then(ran.cost);
            return Ok(first);
        }
        ran.cost = first.cost.then(ran.cost);
    }
    match &job.kind {
        JobKind::Cone(cs) => {
            let mut reruns = 0;
            while ran.decision.outcome() == Outcome::Counterexample && over().is_none() {
                let found = ran.run.violated_names();
                if found.len() >= job.checks.len() {
                    break;
                }
                reruns += 1;
                let cfg_name = modules.rest_cfg(&job.module, reruns);
                let cfg = tla::cfg_without(&cs.system, &cs.names, PrintMode::Safety, &found);
                let path = dir.join(&cfg_name);
                fs::write(&path, cfg)
                    .with_context(|| format!("failed to write {}", path.display()))?;
                let more = run_cfg(tlc, dir, &job.module, heap, &cfg_name, workers, true, over)?;
                ran.cost = ran.cost.then(more.cost);
                ran.log.push_str(&more.log);
                ran.run.violations.extend(more.run.violations);
                if ran.run.violated_names().len() == found.len() {
                    break;
                }
            }
        }
        JobKind::PropertyCone(p) => {
            let (cone, wf) = (&p.cone, &p.wf);
            let mut plain = ran.decision.outcome();
            ran.runs.push((ConeRun::Plain, plain));
            // A counterexample on the reduced cone is real, but its lasso is read on the
            // unreduced cone, whose run gives the verdict from here on.
            if let (Outcome::Counterexample, Some(full)) = (plain, &p.full) {
                let cfg = format!("{}.cfg", full.module);
                let more = run_cfg(tlc, dir, &full.module, heap, &cfg, workers, false, over)?;
                ran.cost = ran.cost.then(more.cost);
                ran.notes.push(format!(
                    "{}: {}",
                    full.module,
                    more.decision.outcome().as_str()
                ));
                ran.log.push_str(&more.log);
                ran.run = more.run;
                ran.runs.push((ConeRun::Full, more.decision.outcome()));
                plain = match more.decision.outcome() {
                    Outcome::Ok => {
                        ran.notes.push(
                            "the reduced cone finds a counterexample the cone does not (a tool bug)"
                                .to_string(),
                        );
                        Outcome::ToolError
                    }
                    other => other,
                };
            }
            let verdict = match cone.after_plain(plain) {
                AfterPlain::Decided(verdict) => verdict,
                AfterPlain::NeedsWfNext => {
                    let wf = wf
                        .as_ref()
                        .expect("an eventually or leads_to has a WF module");
                    let cfg = format!("{}.cfg", wf.module);
                    let more = run_cfg(tlc, dir, &wf.module, heap, &cfg, workers, false, over)?;
                    ran.cost = ran.cost.then(more.cost);
                    let wf_outcome = more.decision.outcome();
                    ran.runs.push((ConeRun::WfNext, wf_outcome));
                    ran.notes
                        .push(format!("{}: {}", wf.module, wf_outcome.as_str()));
                    ran.log.push_str(&more.log);
                    ran.run = more.run;
                    cone.after_wf(plain, wf_outcome)
                }
            };
            ran.decision = match verdict {
                Verdict::Ok => Decision::Decided(Outcome::Ok),
                Verdict::Counterexample => Decision::Decided(Outcome::Counterexample),
                Verdict::ToolError => Decision::Decided(Outcome::ToolError),
                Verdict::Undecided(why) => {
                    ran.notes.push(why.as_str().to_string());
                    Decision::Undecided {
                        why: why.as_str().to_string(),
                        stop: None,
                    }
                }
            };
        }
        // The native checker reads the unreduced cone, as this run does; a counterexample
        // there may create instances past the bound when the cone frees slots, or run a use
        // case without its event when it leaves a mark out, and the whole-model run decides.
        JobKind::Explored(e) => {
            if let (Outcome::Counterexample, Some(why)) = (ran.decision.outcome(), e.inexact) {
                let why = why.as_str().to_string();
                ran.notes.push(why.clone());
                ran.decision = Decision::Undecided { why, stop: None };
            }
        }
        JobKind::Whole(_) => {}
    }
    Ok(ran)
}

/// TLC on `module` in `dir`, with `heap` bytes of heap and `workers`, compiled as `jit` asks
/// when the JVM takes it (`Tlc::jit`).
pub(super) fn tlc_command(
    tlc: &Tlc,
    dir: &Path,
    module: &str,
    (heap, jit): (u64, Jit),
    workers: &str,
) -> Result<Command> {
    let meta = dir.join(format!("{module}.states"));
    // TLC unpacks its standard modules into java.io.tmpdir; parallel runs must not share it.
    let tmp = dir.join(format!("{module}.tmp"));
    fs::create_dir_all(&tmp).with_context(|| format!("failed to create {}", tmp.display()))?;
    let (key, value) = tlc_env_sized(heap, &tmp, tlc.jit(jit));
    let mut command = tlc.command();
    command
        .env(key, value)
        .args(["-workers", workers, "-metadir"])
        .arg(&meta)
        .current_dir(dir);
    Ok(command)
}

pub(super) fn clean_up(dir: &Path, module: &str) {
    let _ = fs::remove_dir_all(dir.join(format!("{module}.states")));
    let _ = fs::remove_dir_all(dir.join(format!("{module}.tmp")));
}

/// Whether a job's module is past `TLC_CONE_STATES`: `Some(states)` once the native checker
/// has counted it past them. A run that is going stops then.
pub(super) type Over<'a> = &'a (dyn Fn() -> Option<u64> + Sync);

/// `safety` runs TLC with `-continue`, which keeps a cone run going past a violation so it
/// reports more than one check, each with its own trace (see `run_job`). A property run
/// keeps TLC's default and stops at its first violation.
///
/// The run is killed once `over` says the native checker counted the module past
/// `TLC_CONE_STATES`, and does not start when it already has: it is then not decided
/// (`Ran::over_states`), unless TLC printed a violation before the kill, which stands.
#[allow(clippy::too_many_arguments)]
fn run_cfg(
    tlc: &Tlc,
    dir: &Path,
    module: &str,
    heap: u64,
    cfg: &str,
    workers: &str,
    safety: bool,
    over: Over,
) -> Result<Ran> {
    if let Some(states) = over() {
        return Ok(Ran::over_states(states.into(), None));
    }
    let tla = format!("{module}.tla");
    let mut command = tlc_command(tlc, dir, module, (heap, Jit::Tiered), workers)?;
    if safety {
        command.arg("-continue");
    }
    let start = Instant::now();
    let mut child = command
        .args(["-config", cfg, &tla])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to execute {}", tlc.display()))?;
    // Each stream is read whole on its own thread, so the log is stdout then stderr, as
    // `output()` gives them.
    let read = |stream: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut stream) = stream {
                let _ = std::io::Read::read_to_end(&mut stream, &mut bytes);
            }
            bytes
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as Box<_>));
    let err = read(child.stderr.take().map(|s| Box::new(s) as Box<_>));
    let mut killed = None;
    let status = loop {
        if let Some(status) = child.try_wait().context("failed to wait for TLC")? {
            break status;
        }
        if let (None, Some(states)) = (killed, over()) {
            killed = Some(states);
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    let cost = Cost::launch(start.elapsed().as_secs_f64(), heap, workers);
    clean_up(dir, module);
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    tlc.read_banner(&Banner::read(&log));
    let run = TlcRun::parse(&log);
    if let Some(states) = killed {
        if run.violations.is_empty() {
            return Ok(Ran::over_states(states.into(), None));
        }
        // A violation printed before the kill stands: in a cone the engine passes it is an
        // engine disagreement, which the comparison reports.
        let mut ran = Ran::over_states(states.into(), None);
        ran.notes = vec![format!(
            "stopped once the native checker counted {states} states, over TLC's limit of {} for a cone",
            cone_states_limit()
        )];
        ran.decision = Decision::Decided(Outcome::Counterexample);
        ran.run = run;
        ran.log = log;
        ran.cost = cost;
        return Ok(ran);
    }
    Ok(Ran {
        decision: Decision::Decided(run.outcome(status.success())),
        run,
        log,
        notes: Vec::new(),
        runs: Vec::new(),
        unrun: None,
        cost,
    })
}

/// What to change when a property's whole-model run stopped. A property without `.fair` rests
/// on the whole model's `WF_vars(Next)`; naming the use cases it relies on lets its cone decide
/// it. --max-states raises the cap.
pub(super) fn undecided_hint(stop: Stop) -> &'static str {
    match stop {
        Stop::StateCap => "the model has more states than the cap; --temporal-budget does not lift it, so raise --max-states (memory and time grow with it), or name the use cases the property relies on with .fair(UseCase, ...) to decide it on its cone, or shrink the model",
        Stop::StateNumbers => "the model has more states than one run numbers; --max-states, --memory and --temporal-budget do not lift it, so narrow with --instances, or name the use cases the property relies on with .fair(UseCase, ...) to decide it on its cone, or shrink the model",
        Stop::Budget => "raise --temporal-budget, or name the use cases the property relies on with .fair(UseCase, ...) to decide it on its cone",
        Stop::Memory => "raise --memory, or name the use cases the property relies on with .fair(UseCase, ...) to decide it on its cone",
    }
}

/// A whole-model property run under a budget: TLC's progress lines (about one a minute) print
/// as they come, and the run is killed past `budget` or past the whole-model state cap of distinct states,
/// and left undecided unless TLC had already printed its verdict.
fn run_whole(
    tlc: &Tlc,
    dir: &Path,
    job: &Job,
    (workers, heap): (&str, u64),
    whole: WholeRun,
    text: bool,
) -> Result<Ran> {
    let tla = format!("{}.tla", job.module);
    let cfg = format!("{}.cfg", job.module);
    let mut child = tlc_command(tlc, dir, &job.module, (heap, Jit::Tiered), workers)?
        .args(["-config", &cfg, &tla])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to execute {}", tlc.display()))?;
    // stdout comes line by line, for the progress. stderr is read apart and joins the log at
    // the end, as in `run_cfg`: a line of it between two of a trace would cut the trace short.
    let (tx, rx) = mpsc::channel::<String>();
    let out = child.stdout.take().map(|stream| {
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        })
    });
    let err = child.stderr.take().map(|mut stream| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = std::io::Read::read_to_end(&mut stream, &mut bytes);
            bytes
        })
    });
    let start = Instant::now();
    let (budget, cap) = (
        whole.budget,
        whole.states.unwrap_or(WHOLE_MODEL_STATE_CAP) as u64,
    );
    let mut log = String::new();
    let mut stopped: Option<String> = None;
    let mut capped = false;
    let mut status = None;
    while status.is_none() {
        while let Ok(line) = rx.try_recv() {
            // TLC prints a last progress line with an empty queue when it finishes; the run
            // line reports that.
            if let Some(p) = progress(&line).filter(|p| p.queued > 0) {
                textln!(
                    text,
                    "  {}: {} distinct states, {} queued, {} s",
                    job.module,
                    p.distinct,
                    p.queued,
                    start.elapsed().as_secs()
                );
                if p.distinct > cap && stopped.is_none() {
                    stopped = Some(format!("stopped at the state cap of {cap} states"));
                    capped = true;
                    let _ = child.kill();
                }
            }
            log.push_str(&line);
            log.push('\n');
        }
        status = child.try_wait().context("failed to wait for TLC")?;
        if status.is_none() && start.elapsed() > budget && stopped.is_none() {
            stopped = Some(format!(
                "stopped at the time budget of {} s",
                budget.as_secs()
            ));
            let _ = child.kill();
        }
        if status.is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    let cost = Cost::launch(start.elapsed().as_secs_f64(), heap, workers);
    if let Some(reader) = out {
        let _ = reader.join();
    }
    for line in rx.try_iter() {
        log.push_str(&line);
        log.push('\n');
    }
    let err = err.and_then(|reader| reader.join().ok());
    log.push_str(&String::from_utf8_lossy(&err.unwrap_or_default()));
    clean_up(dir, &job.module);
    tlc.read_banner(&Banner::read(&log));
    let run = TlcRun::parse(&log);
    let exit_ok = status.is_some_and(|s| s.success());
    // A kill that lands after TLC printed its verdict stops nothing that decides.
    let (decision, notes) = match (stopped, run.verdict()) {
        (Some(_), Some(outcome)) => (Decision::Decided(outcome), Vec::new()),
        (Some(why), None) => (
            Decision::Undecided {
                why: why.clone(),
                stop: Some(match capped {
                    true => Stop::StateCap,
                    false => Stop::Budget,
                }),
            },
            vec![why],
        ),
        (None, _) => (Decision::Decided(run.outcome(exit_ok)), Vec::new()),
    };
    Ok(Ran {
        decision,
        run,
        log,
        notes,
        runs: Vec::new(),
        unrun: None,
        cost,
    })
}

/// Runs the cone jobs one `pool` pick at a time (`run_some`), each with the heap its module
/// needs (`TlcHeap::of`) of the share the cone runs have while BFS runs. Once BFS ends more of
/// them may go at once, but each keeps that heap, so no verdict depends on when a run starts.
///
/// A cone another cone covers (`covering`) waits for that one: when it passes, the covered
/// cone is `ok` without a run, and when it does not, the covered cone runs as it would have.
pub(super) fn run_cones(
    tlc: &Tlc,
    dir: &Path,
    modules: &Modules,
    jobs: &[Job],
    pool: &Pool,
) -> Result<Vec<Ran>> {
    let set = current_user_heap();
    let heap =
        |job: usize, share: u64| TlcHeap::of(jobs[job].module_bytes(), Heap::Cone, share, set);
    // A safety cone the native checker counts past `TLC_CONE_STATES` does not start, or
    // stops once the count comes: the symbolic engine decided it, and TLC would not end.
    let limit = cone_states_limit();
    let over = |at: usize| {
        let safety = matches!(jobs[at].kind, JobKind::Cone(_));
        move || (pool.states_of(at)).filter(|states| safety && *states > limit)
    };
    let run = |only: &[usize]| {
        run_some((jobs, only), pool, &heap, |at, job, jvm| {
            run_job(tlc, dir, modules, job, jvm, &over(at))
        })
    };
    let covers = covering(jobs);
    let first: Vec<usize> = (0..jobs.len()).filter(|i| covers[*i].is_none()).collect();
    let mut ran: Vec<Option<Ran>> = jobs.iter().map(|_| None).collect();
    for (i, r) in first.iter().zip(run(&first)?) {
        ran[*i] = Some(r);
    }
    let passed = |ran: &[Option<Ran>], i: usize| {
        matches!(
            ran[i].as_ref().map(|r| &r.decision),
            Some(Decision::Decided(Outcome::Ok))
        )
    };
    // A cone checked in one past the limit does not run either: it has no count of its own,
    // so nothing would stop its run.
    let past = |by: usize| pool.states_of(by).filter(|s| *s > limit);
    let mut again: Vec<usize> = Vec::new();
    for i in 0..jobs.len() {
        match covers[i] {
            Some(by) if !passed(&ran, by) => match past(by) {
                Some(states) => {
                    ran[i] = Some(Ran::over_states(
                        states.into(),
                        Some(jobs[by].module.as_str()),
                    ));
                }
                None => again.push(i),
            },
            _ => {}
        }
    }
    for (i, r) in again.iter().zip(run(&again)?) {
        ran[*i] = Some(r);
    }
    Ok(ran
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            r.unwrap_or_else(|| Ran {
                decision: Decision::Decided(Outcome::Ok),
                run: TlcRun::parse(""),
                log: String::new(),
                notes: vec![format!(
                    "checked in {}",
                    jobs[covers[i].expect("a job without a run is covered")].module
                )],
                runs: Vec::new(),
                unrun: None,
                cost: Cost::default(),
            })
        })
        .collect())
}

/// For each job, the job that covers it: a safety cone that passes only if this one does.
/// Among the cones that cover a job, the one with the most checks is taken, the first of
/// those: no cone covers it in turn, so it runs.
pub(super) fn covering(jobs: &[Job]) -> Vec<Option<usize>> {
    let cones: Vec<Option<Covered>> = jobs
        .iter()
        .map(|job| match &job.kind {
            JobKind::Cone(cone) => Some(Covered::of(job, cone)),
            JobKind::PropertyCone(_) | JobKind::Explored(_) | JobKind::Whole(_) => None,
        })
        .collect();
    (0..jobs.len())
        .map(|a| {
            let small = cones[a].as_ref()?;
            (0..jobs.len())
                .filter(|&b| {
                    cones[b].as_ref().is_some_and(|large| {
                        large.covers(small) && (large.checks.len() > small.checks.len() || b < a)
                    })
                })
                .max_by_key(|&b| {
                    let checks = cones[b].as_ref().map_or(0, |c| c.checks.len());
                    (checks, std::cmp::Reverse(b))
                })
        })
        .collect()
}

/// What `covering` compares of a safety cone.
pub(super) struct Covered<'a> {
    pub(super) checks: BTreeSet<&'a str>,
    pub(super) cone: &'a ConeSystem,
}

impl<'a> Covered<'a> {
    fn of(job: &'a Job, cone: &'a ConeSystem) -> Self {
        Covered {
            checks: job.checks.iter().map(String::as_str).collect(),
            cone,
        }
    }

    /// Whether this cone passing means `small` passes: this cone takes every step `small`
    /// takes, and checks everything `small` checks.
    ///
    /// - Its module holds every check of `small`.
    /// - It holds the vars and the kept actions of `small`. For an invariant that follows
    ///   from the cones being closed. For an after-assert it does not: the assert's cone
    ///   holds everything its use case writes, and a cone without those writes takes the
    ///   use case's step as a stutter, on which the assert passes.
    /// - It leaves each action of `small` the guards and params `small` leaves it, no more.
    ///   A cone drops the guards that read outside it and the params of the entities it
    ///   leaves out (a creation it does not count, a triggering event it does not hold). A
    ///   guard or param this cone keeps and `small` drops would hold back here a step
    ///   `small` takes, and `small` could fail a check this cone passes.
    ///
    /// Then every step of `small` is a step here from the same vars to the same vars, so
    /// this cone reaches every state `small` reaches.
    fn covers(&self, small: &Covered) -> bool {
        let (large, small_cone) = (&self.cone, &small.cone);
        !small.checks.is_empty()
            && small.checks.is_subset(&self.checks)
            && small_cone.cone.vars.is_subset(&large.cone.vars)
            && small_cone.cone.keep.is_subset(&large.cone.keep)
            && small_cone
                .steps
                .iter()
                .all(|(action, shape)| large.steps.get(action) == Some(shape))
    }
}

/// Runs the whole-model property jobs, up to 2 at once unless `--tlc-jobs` says otherwise,
/// as their heaps fit `share` (`run_some`), each with at least the temporal heap
/// (`TlcHeap::of`). BFS has ended, so no count is coming.
fn run_wholes(
    tlc: &Tlc,
    dir: &Path,
    jobs: &[Job],
    (budget, share): (WholeRun, u64),
    machine: Machine,
    text: bool,
) -> Result<Vec<Ran>> {
    let set = current_user_heap();
    let heap =
        |job: usize, share: u64| TlcHeap::of(jobs[job].module_bytes(), Heap::Temporal, share, set);
    let machine = Machine {
        jobs: Some(machine.jobs.unwrap_or(2)),
        ..machine
    };
    let pool = Pool::new(machine, share, jobs.len(), true);
    let all: Vec<usize> = (0..jobs.len()).collect();
    run_some((jobs, &all), &pool, &heap, |_, job, jvm| {
        run_whole(tlc, dir, job, jvm, budget, text)
    })
}

/// Runs the jobs `only` names, one `pool` pick at a time (`schedule::pick`): the job at the
/// head of the order once its workers' cores are free and its heap fits beside the runs
/// going, or alone. Its heap is `heap` at the pool's sizing share, raised by the states BFS
/// counted under `RDRA_TLC_HEAP=states` (`TlcHeap::with_states`); it reruns once at twice the
/// heap when it runs out of memory (`run_sized`). The results come back in the order of
/// `only`.
fn run_some(
    (jobs, only): (&[Job], &[usize]),
    pool: &Pool,
    heap: &(dyn Fn(usize, u64) -> TlcHeap + Sync),
    run: impl Fn(usize, &Job, (&str, u64)) -> Result<Ran> + Sync,
) -> Result<Vec<Ran>> {
    let by_states = heap_from_states();
    let sized = |job: usize, share: u64, states: Option<u64>| match (by_states, states) {
        (true, Some(states)) => heap(job, share).with_states(states, share),
        _ => heap(job, share),
    };
    let want = |job: usize, share: u64, states: Option<u64>| -> (u64, Rank) {
        let rank = heap(job, share).charge();
        (
            sized(job, share, states).charge(),
            (rank, jobs[job].weight()),
        )
    };
    let done = pool.run(only, want, |started, slot| {
        let (job, share) = (&jobs[started.job], started.share);
        if !job.faulted().is_empty() {
            return Ok(Ran::faulted());
        }
        let heap = sized(started.job, share, started.states);
        let workers = started.workers.to_string();
        run_sized(job, heap, (share, slot), |bytes| {
            run(started.job, job, (&workers, bytes))
        })
    });
    done.into_iter().collect()
}

/// Each violated check of a cone run once, in model terms, from its first TLC trace. A trace
/// that does not replay is a disagreement between the engines and says so.
fn model_traces(
    program: &ResolvedProgram,
    model: &SemanticModel,
    (ts, names): (&TransitionSystem, &TlaNames),
    job: &JobKind,
    run: &TlcRun,
    mut json: Option<&mut VerifyJsonReport>,
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let explained: Vec<Result<StateDiag, String>> = match job {
        JobKind::Cone(cs) => run
            .violations
            .iter()
            .filter(|v| v.name.is_some() && seen.insert(&v.name))
            .map(|v| {
                let mut diag = explain_violation(&cs.system, &cs.names, v)?;
                if let Some(trace) = diag.trace_mut() {
                    ts.annotate(&cs.cone, trace);
                }
                Ok(diag)
            })
            .collect(),
        JobKind::PropertyCone(p) => run
            .violations
            .iter()
            .map(|v| explain_property(&p.cone.system, &p.names, p.cone.index, v))
            .collect(),
        JobKind::Explored(e) => run
            .violations
            .iter()
            .map(|v| explain_property(&e.system, &e.names, e.cone_index, v))
            .collect(),
        JobKind::Whole(i) => run
            .violations
            .iter()
            .map(|v| explain_property(ts, names, *i, v))
            .collect(),
    };
    explained
        .into_iter()
        .map(|explained| match explained {
            Ok(diag) => {
                let finding = Finding::rendered(program, model, &diag, TraceSource::Tlc, false)
                    .expect("explain returns a violation");
                let message = finding.to_string();
                if let Some(json) = json.as_deref_mut() {
                    json.tlc_violation(finding);
                }
                message
            }
            Err(why) => {
                format!("error: {why}; BFS and TLC disagree (a tool bug). Raw TLC trace follows.")
            }
        })
        .collect()
}

/// Under `--with-tlc`, runs the properties TLC's cones leave undecided on the whole model,
/// under the budget, and prints their lines. Returns their jobs and runs.
pub(super) fn run_tlc_wholes(
    (tlc, dir): (&Tlc, &Path),
    (ts, names): (&TransitionSystem, &TlaNames),
    whole_modules: &[String],
    (budget, share, machine): (WholeRun, u64, Machine),
    (jobs, ran): (&[Job], &[Ran]),
    index: (&mut String, &Path),
    text: bool,
) -> Result<(Vec<Job>, Vec<Ran>)> {
    let open: Vec<usize> = jobs
        .iter()
        .zip(ran)
        .filter(|(_, r)| matches!(r.decision, Decision::Undecided { .. }))
        .filter_map(|(job, _)| match &job.kind {
            JobKind::PropertyCone(p) => Some(p.index),
            JobKind::Explored(e) => Some(e.index),
            _ => None,
        })
        .collect();
    if open.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // A whole-model module `-o` already wrote for the native run is run as it is. The
    // modules it writes are the ones `wholes` prints again, whose faults the jobs carry.
    write_whole_specs(dir, index, (ts, names), whole_modules, &open)?;
    let wholes: Vec<Job> = open
        .iter()
        .map(|&i| whole_job(ts, names, &whole_modules[i], i))
        .collect();
    let more = run_wholes(tlc, dir, &wholes, (budget, share), machine, text)?;
    for (job, r) in wholes.iter().zip(&more) {
        textln!(text, "tlc: {}", r.line(&job.module, &job.checks));
    }
    Ok((wholes, more))
}

/// Prints TLC's failed runs under `--with-tlc`: their counterexamples in model terms and TLC's
/// own summary, with its `violated:` lines.
pub(super) fn tlc_failures(
    program: &ResolvedProgram,
    model: &SemanticModel,
    (ts, names): (&TransitionSystem, &TlaNames),
    dir: &Path,
    (jobs, ran): (&[&Job], &[&Ran]),
    mut json: Option<&mut VerifyJsonReport>,
) {
    for (job, r) in jobs.iter().zip(ran) {
        if r.decision.outcome() == Outcome::Ok {
            continue;
        }
        let mut body = format!(
            "tlc: {} ({}):\n",
            job.module,
            dir.join(format!("{}.tla", job.module)).display()
        );
        if r.decision.outcome() == Outcome::Counterexample {
            for block in model_traces(
                program,
                model,
                (ts, names),
                &job.kind,
                &r.run,
                json.as_deref_mut(),
            ) {
                body.push_str(&block);
                body.push('\n');
            }
        }
        match &r.unrun {
            Some(why) => body.push_str(why),
            None => body.push_str(&summarize(&r.run, &r.log)),
        }
        eprintln!("{body}");
    }
}

#[cfg(test)]
mod hint_tests {
    use super::{undecided_hint, Stop};

    /// Raising the budget cannot lift the state cap, so that hint must not offer it.
    #[test]
    fn a_state_cap_hint_does_not_offer_the_budget() {
        let hint = undecided_hint(Stop::StateCap);
        assert!(hint.contains("does not lift"), "{hint}");
        assert!(hint.contains(".fair(UseCase, ...)"), "{hint}");
        assert!(!hint.starts_with("raise --temporal-budget"), "{hint}");
    }

    /// No flag lifts the numbering of states, so that hint offers none to raise (#699).
    #[test]
    fn a_state_numbers_hint_offers_no_cap_to_raise() {
        let hint = undecided_hint(Stop::StateNumbers);
        assert!(!hint.contains("raise"), "{hint}");
        assert!(hint.contains("--instances"), "{hint}");
        assert!(hint.contains(".fair(UseCase, ...)"), "{hint}");
    }

    #[test]
    fn a_time_budget_hint_offers_the_budget_and_fair() {
        let hint = undecided_hint(Stop::Budget);
        assert!(hint.starts_with("raise --temporal-budget"), "{hint}");
        assert!(hint.contains(".fair(UseCase, ...)"), "{hint}");
    }

    #[test]
    fn a_memory_hint_offers_the_memory_limit_and_fair() {
        let hint = undecided_hint(Stop::Memory);
        assert!(hint.starts_with("raise --memory"), "{hint}");
        assert!(hint.contains(".fair(UseCase, ...)"), "{hint}");
    }
}

#[cfg(test)]
mod fault_tests {
    use super::super::jobs::{Job, JobKind};
    use super::super::schedule::{Machine, Pool};
    use super::super::tlc_tool::Tlc;
    use super::*;

    /// A job whose module the print-time checks fault starts no TLC: its run is a tool error
    /// with no launch.
    #[test]
    fn a_faulted_job_starts_no_tlc() {
        let job = Job {
            module: "Cone_P".to_string(),
            tla: String::new(),
            cfg: String::new(),
            checks: vec!["P".to_string()],
            kind: JobKind::Whole(0),
            faults: vec!["Rise: cell 2 of Rise is not class 1's rises".to_string()],
        };
        // A TLC that cannot start: a launch would be an error of its own, not this one.
        let dir = std::env::temp_dir().join(format!("rdra-ish-faulted-job-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a temp dir");
        let jar = dir.join("not-tla2tools.jar");
        fs::write(&jar, "").expect("a stand-in jar");
        let tlc = Tlc::find(Some(jar)).expect("the stand-in is a file");
        let pool = Pool::new(Machine::here(Some(1), Some(1)), 1 << 30, 1, true);
        let jobs = [job];
        let ran = run_cones(&tlc, &dir, &Modules::default(), &jobs, &pool).expect("no run starts");
        let _ = fs::remove_dir_all(&dir);
        let r = &ran[0];
        assert_eq!(r.cost.launches, 0);
        assert_eq!(r.decision.outcome(), Outcome::ToolError);
        assert_eq!(
            r.line(&jobs[0].module, &jobs[0].checks),
            "Cone_P [P]: tool_error (not run: the print-time checks fault the module (a tool bug))"
        );
    }

    /// A cone run killed once the native count comes past the limit keeps the violation TLC
    /// printed before the kill: a stand-in TLC prints one and then waits, and the count comes
    /// a second later.
    #[cfg(unix)]
    #[test]
    fn a_run_stopped_past_the_limit_keeps_the_violation_it_printed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rdra-ish-stopped-run-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a temp dir");
        let fake = dir.join("tlc");
        fs::write(
            &fake,
            "#!/bin/sh\n\
             echo 'Error: Invariant Inv is violated.'\n\
             echo 'Error: The behavior up to this point is:'\n\
             echo 'State 1: <Initial predicate>'\n\
             echo '/\\ x = 1'\n\
             echo ''\n\
             exec sleep 60\n",
        )
        .expect("a stand-in tlc");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("executable");
        let tlc = Tlc::launcher(fake);
        let start = Instant::now();
        let over = || (start.elapsed() > Duration::from_secs(1)).then_some(500);
        let ran = run_cfg(
            &tlc,
            &dir,
            "Cone_P",
            1 << 30,
            "Cone_P.cfg",
            "1",
            true,
            &over,
        )
        .expect("the stand-in starts");
        let _ = fs::remove_dir_all(&dir);
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the run was not killed"
        );
        assert_eq!(ran.decision.verdict(), Some(Outcome::Counterexample));
        assert_eq!(
            ran.run.violated_names(),
            BTreeSet::from(["Inv".to_string()])
        );
        assert_eq!(
            ran.line("Cone_P", &["Inv".to_string()]),
            format!(
                "Cone_P [Inv]: counterexample (stopped once the native checker counted 500 states, over TLC's limit of {} for a cone, {:.1} s, -Xmx1g, 1 worker)",
                cone_states_limit(),
                ran.cost.secs
            )
        );
    }

    /// A line on stderr while TLC prints a trace on stdout does not cut the trace short: the
    /// log is stdout, then stderr. The stand-in TLC writes one between the violation and its
    /// trace, and waits so that it is read before the next line of stdout.
    #[cfg(unix)]
    #[test]
    fn a_line_on_stderr_inside_a_trace_does_not_cut_it() {
        use crate::tlc_output::Lasso;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rdra-ish-stderr-line-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a temp dir");
        let fake = dir.join("tlc");
        fs::write(
            &fake,
            "#!/bin/sh\n\
             echo 'Error: Temporal property P was violated.'\n\
             echo 'Error: The following behavior constitutes a counter-example:'\n\
             sleep 0.3\n\
             echo 'Picked up JAVA_TOOL_OPTIONS: -Xmx1g' >&2\n\
             sleep 0.3\n\
             echo 'State 1: <Initial predicate>'\n\
             echo '/\\ x = 1'\n\
             echo ''\n\
             echo 'State 2: Stuttering'\n\
             exit 13\n",
        )
        .expect("a stand-in tlc");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("executable");
        let job = Job {
            module: "RdraSpec_P".to_string(),
            tla: String::new(),
            cfg: String::new(),
            checks: vec!["P".to_string()],
            kind: JobKind::Whole(0),
            faults: Vec::new(),
        };
        let whole = WholeRun {
            budget: Duration::from_secs(60),
            states: None,
        };
        let ran = run_whole(
            &Tlc::launcher(fake),
            &dir,
            &job,
            ("1", 1 << 30),
            whole,
            false,
        )
        .expect("the stand-in starts");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(ran.decision.verdict(), Some(Outcome::Counterexample));
        assert_eq!(ran.run.violations[0].trace.len(), 1);
        assert_eq!(ran.run.violations[0].lasso, Some(Lasso::Stutter));
        assert!(
            ran.log.ends_with("Picked up JAVA_TOOL_OPTIONS: -Xmx1g\n"),
            "{}",
            ran.log
        );
    }

    /// A safety cone's run on several workers that ended with a violation keeps it when the
    /// native count comes past the limit during the rerun on one worker, before that rerun
    /// printed one: a violation of a run that ended stands, whenever the count comes. The
    /// stand-in TLC prints a violation and exits on several workers; on one it marks that it
    /// started and waits, and the count comes once the mark is there.
    #[cfg(unix)]
    #[test]
    fn a_violation_of_an_ended_run_stands_when_the_limit_cuts_the_rerun() {
        use super::super::jobs::ConeSystem;
        use rdra_ish_core::lifecycle::{Bounds, Scope, Target};
        use rdra_ish_core::load_project;
        use std::collections::BTreeMap;
        use std::os::unix::fs::PermissionsExt;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = load_project(
            &[root.join("samples/formal-verification/check_met.rdra")],
            None,
        )
        .expect("load check_met")
        .model;
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        let cone = ConeSystem {
            cone: ts.target_cone(Target::Invariant(0)),
            targets: vec![Target::Invariant(0)],
            names: tla::print(&ts, PrintMode::Safety, "Cone_P").names,
            system: ts.clone(),
            decided: None,
            lumped: false,
            steps: BTreeMap::new(),
            havoc: None,
        };
        let job = Job {
            module: "Cone_P".to_string(),
            tla: String::new(),
            cfg: String::new(),
            checks: vec!["Inv".to_string()],
            kind: JobKind::Cone(Box::new(cone)),
            faults: Vec::new(),
        };
        let dir = std::env::temp_dir().join(format!("rdra-ish-cut-rerun-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a temp dir");
        let fake = dir.join("tlc");
        fs::write(
            &fake,
            "#!/bin/sh\n\
             if [ \"$2\" = 1 ]; then touch rerun; exec sleep 60; fi\n\
             echo 'Error: Invariant Inv is violated.'\n\
             echo 'Error: The behavior up to this point is:'\n\
             echo 'State 1: <Initial predicate>'\n\
             echo '/\\ x = 1'\n\
             echo ''\n\
             exit 12\n",
        )
        .expect("a stand-in tlc");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("executable");
        let tlc = Tlc::launcher(fake);
        let mark = dir.join("rerun");
        let over = || mark.exists().then_some(500);
        let start = Instant::now();
        let ran = run_job(&tlc, &dir, &Modules::default(), &job, ("4", 1 << 30), &over)
            .expect("the stand-in starts");
        let rerun = mark.exists();
        let _ = fs::remove_dir_all(&dir);
        assert!(rerun, "the cone was not rerun on one worker");
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the rerun was not killed"
        );
        let ran = ran.past_cone_limit(&job, Some(500), None);
        assert_eq!(ran.decision.verdict(), Some(Outcome::Counterexample));
        assert_eq!(
            ran.run.violated_names(),
            BTreeSet::from(["Inv".to_string()])
        );
        let line = ran.line("Cone_P", &job.checks);
        assert!(
            line.starts_with("Cone_P [Inv]: counterexample (the rerun on 1 worker stopped once the native checker counted 500 states"),
            "{line}"
        );
    }
}

#[cfg(test)]
mod cost_tests {
    use super::super::report::run_line;
    use super::Cost;

    const GIB: u64 = 1 << 30;

    /// A job's launches add up their seconds, keep the first launch's workers and the last
    /// one's heap, and print last on the line; a job with no launch prints nothing more.
    #[test]
    fn a_jobs_launches_add_up_on_its_line() {
        let many = Cost::launch(2.25, GIB, "8");
        let one = Cost::launch(1.0, GIB, "1");
        let doubled = Cost::launch(3.0, 2 * GIB, "1");
        let cost = many.then(one).then(doubled);
        assert_eq!(cost.launches, 3);
        assert_eq!(cost.notes(), ["6.2 s", "-Xmx2g", "8 workers"]);
        assert_eq!(Cost::default().then(one), one);
        assert_eq!(one.then(Cost::default()), one);
        assert_eq!(one.notes(), ["1.0 s", "-Xmx1g", "1 worker"]);
        assert!(Cost::default().notes().is_empty());
        let notes: Vec<String> = ["Cone_P_WF: ok".to_string()]
            .into_iter()
            .chain(many.notes())
            .collect();
        assert_eq!(
            run_line("Cone_P", &["P".to_string()], "ok", Some(12), &notes),
            "Cone_P [P]: ok (12 states, Cone_P_WF: ok, 2.2 s, -Xmx1g, 8 workers)"
        );
    }
}
