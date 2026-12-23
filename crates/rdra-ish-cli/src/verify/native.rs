use super::bfs::{about, crowded, stopped_by, BfsCone};
use super::jobs::{Job, JobKind, PropertyJob, RunOn};
use super::report::run_line;
use super::shared::Shared;
use super::tlc::{undecided_hint, Decision, Stop};
use super::WholeRun;
use crate::property_cone::{AfterPlain, ConeRun, PropertyCone, Verdict};
use crate::tlc_output::Outcome;
use rdra_ish_core::in_parallel;
use rdra_ish_core::lifecycle::{
    Caps, ComponentRun, Diag, Fairness, LassoFault, LiveRun, OnSet, OrbitRun, PropertyVerdict,
    ReducedVerdict, RunEnd, StateDiag, TransitionSystem, WorkStop, MOST_STATES,
};
use rdra_ish_emit::tla::TlaNames;
use std::time::{Duration, Instant};

/// What the native checker decides of one `always`, `eventually`, or `leads_to`, on its cone
/// or on the whole model.
pub(super) struct Native {
    pub(super) decision: Decision,
    /// The states of the run the line reports: the plain cone's, or the whole model's.
    pub(super) states: Option<u64>,
    pub(super) notes: Vec<String>,
    /// Each cone run, by the system it decides, and what it said, for `--with-tlc` to
    /// compare: `None` for a run that stopped at a cap or the budget before it decided, which
    /// no TLC verdict contradicts.
    pub(super) runs: Vec<(RunOn, Option<Outcome>)>,
    /// The counterexample of a `counterexample` verdict.
    pub(super) found: Option<Box<StateDiag>>,
    /// A counterexample that failed its own check, or a reduced cone that disagrees with its
    /// cone: a tool bug, never a finding about the model.
    pub(super) fault: Option<String>,
    /// A cone run stopped at the state cap or the memory limit: a finding the cone leaves
    /// undecided, which no whole-model run takes up.
    pub(super) cone_capped: bool,
    /// The symbolic engine's work budget, when it is a reason the cone run stopped.
    pub(super) work: Option<WorkStop>,
    /// A run met the memory limit, maybe only because the runs beside it held the rest.
    pub(super) crowded: bool,
    /// The states of the reduced cone, when its plain run explored all of them: the size of
    /// the TLC job's plain module, for the TLC scheduler (#384).
    pub(super) counted: Option<u64>,
}

impl Native {
    pub(super) fn line(&self, module: &str, checks: &[String]) -> String {
        run_line(
            module,
            checks,
            self.decision.as_str(),
            self.states,
            &self.notes,
        )
    }

    /// The cone leaves the property to the whole model.
    pub(super) fn goes_whole(&self) -> bool {
        matches!(self.decision, Decision::Undecided { .. }) && !self.cone_capped
    }
}

/// One run's answer on a graph.
enum Answer {
    Verdict(Outcome, Option<Box<StateDiag>>),
    /// The run stopped at a cap or the budget before it found a counterexample.
    Stopped,
    Fault(LassoFault),
}

impl Answer {
    /// `properties()[i]` of `run`'s system on its graph: an `always` by its states, an
    /// `eventually` or `leads_to` by its fair components under `fairness`.
    pub(super) fn of(run: &ComponentRun, i: usize, fairness: Fairness) -> Answer {
        let verdict = match run.system.properties()[i].formula.kind().is_liveness() {
            true => run.decide_liveness(i, fairness),
            false => Ok(run.decide_property(i).expect("an always")),
        };
        Answer::from(verdict)
    }

    /// `properties()[i]` on `run`, and the run that decided it: on an explicit one as
    /// `Answer::of`, on the symbolic engine's set by `LiveRun::decide_liveness`.
    fn of_live(run: LiveRun, i: usize, fairness: Fairness) -> (LiveRun, Answer) {
        if let Some(graph) = run.explicit() {
            let answer = Answer::of(graph, i, fairness);
            return (run, answer);
        }
        let (run, verdict) = run.decide_liveness(i, fairness);
        (run, Answer::from(verdict))
    }

    fn from(verdict: Result<PropertyVerdict, LassoFault>) -> Answer {
        match verdict {
            Ok(PropertyVerdict::Holds) => Answer::Verdict(Outcome::Ok, None),
            Ok(PropertyVerdict::Violated(d)) => Answer::Verdict(Outcome::Counterexample, Some(d)),
            Ok(PropertyVerdict::Undecided) => Answer::Stopped,
            Ok(PropertyVerdict::Fault(fault)) | Err(fault) => Answer::Fault(fault),
        }
    }

    /// `properties()[i]`, an `eventually` or `leads_to`, of `run`'s system on its stored
    /// graph under `fairness` (`OrbitRun::decide_liveness`).
    fn of_orbits(run: &OrbitRun, i: usize, fairness: Fairness) -> Answer {
        Answer::from(run.decide_liveness(i, fairness))
    }

    pub(super) fn as_str(&self) -> &'static str {
        match self {
            Answer::Verdict(outcome, _) => outcome.as_str(),
            Answer::Stopped => "not decided",
            Answer::Fault(_) => "tool_error",
        }
    }

    /// What the run decided, `None` when it stopped first.
    pub(super) fn outcome(&self) -> Option<Outcome> {
        match self {
            Answer::Verdict(outcome, _) => Some(*outcome),
            Answer::Stopped => None,
            Answer::Fault(_) => Some(Outcome::ToolError),
        }
    }
}

/// Runs the unreduced cone of `cone` under `caps`, a liveness property's as `run_live` does. A
/// run that stops says when the engine's work budget left the cone unreduced.
fn explore(cone: &PropertyCone, caps: Caps, alone: bool) -> LiveRun {
    let system = cone.system.clone();
    let run = match cone.kind.is_liveness() {
        true => system.run_live(caps, alone),
        false => LiveRun::graph(system.run_property(cone.index, caps), caps),
    };
    run.after_s(cone.reduced.s_over_work())
}

/// `crowded`, of a run the symbolic engine's set may stand in for, which no limit stopped.
fn crowded_live(run: &LiveRun) -> bool {
    run.explicit().is_some_and(crowded)
}

/// What the `Plain` run of a property's reduced cone says: read off a run of
/// `p.cone.reduced`, the property's own or another pass's run of the same system (#209).
pub(super) struct Plain {
    vacuous: Option<Diag>,
    states: u64,
    answer: Answer,
    /// The run with `WF_vars(Next)` on the reduced graph, when the plain one asks for it.
    reduced_wf: Option<ReducedVerdict>,
    crowded: bool,
    /// The run explored every state of the reduced cone.
    complete: bool,
    /// The symbolic engine's work budget, when it is a reason the run stopped.
    work: Option<WorkStop>,
}

impl Plain {
    /// What `run`, a complete or stopped run of `p.cone.reduced` under the verify caps,
    /// says of `p`.
    pub(super) fn of(ts: &TransitionSystem, p: &PropertyJob, run: &ComponentRun) -> Plain {
        let cone = &p.cone;
        rdra_ish_core::shadow_assert!(
            run.system == cone.reduced,
            "a property's plain answer is read off a run of its reduced cone"
        );
        let answer = Answer::of(run, cone.reduced_index, Fairness::Plain);
        let reduced_wf = match (&answer, Plain::unreduced(p)) {
            (Answer::Verdict(Outcome::Counterexample, _), Some((full, i))) => {
                Some(run.decide_liveness_reduced(cone.reduced_index, full, i))
            }
            _ => None,
        };
        Plain::answered(ts, p, run, (answer, reduced_wf))
    }

    /// The unreduced cone and the property's index in it, when a counterexample on the reduced
    /// cone asks for the run with `WF_vars(Next)`.
    ///
    /// That run reads the reduced cone first, with every class that can loop taken as a place
    /// to stop: its `ok` is the unreduced cone's, and a counterexample that lifts and
    /// certifies on the unreduced cone is real. Anything else falls back to the unreduced
    /// cone (`native_property_after`).
    fn unreduced(p: &PropertyJob) -> Option<(&TransitionSystem, usize)> {
        let cone = &p.cone;
        (p.wf.is_some()
            && cone.is_reduced()
            && cone.after_plain(Outcome::Counterexample) == AfterPlain::NeedsWfNext
            && std::env::var_os("RDRA_ISH_NO_WF_REDUCED").is_none())
        .then_some((&cone.system, cone.index))
    }

    /// `of`, given the answer `run` gave and the one under `WF_vars(Next)`.
    fn answered(
        ts: &TransitionSystem,
        p: &PropertyJob,
        run: &ComponentRun,
        (answer, reduced_wf): (Answer, Option<ReducedVerdict>),
    ) -> Plain {
        let cone = &p.cone;
        if let Some(verdict) = &reduced_wf {
            wf_reduced_stats(ts, p, &cone.reduced, verdict);
        }
        Plain {
            vacuous: ts.property_vacuity(p.index, run),
            states: run.state_count() as u64,
            answer,
            reduced_wf,
            crowded: crowded(run),
            complete: run.end() == RunEnd::Complete,
            work: run.work_stop(),
        }
    }

    /// What the run of `p.cone.reduced`, a liveness property's, says of `p`
    /// (`TransitionSystem::run_live`, `LiveRun::decide`).
    fn of_live(ts: &TransitionSystem, p: &PropertyJob, caps: Caps, alone: bool) -> Plain {
        let cone = &p.cone;
        let run = cone.reduced.clone().run_live(caps, alone);
        let (run, verdict, reduced_wf) =
            run.decide(cone.reduced_index, Fairness::Plain, Plain::unreduced(p));
        let answer = Answer::from(verdict);
        if let Some(run) = run.explicit() {
            return Plain::answered(ts, p, run, (answer, reduced_wf));
        }
        if let Some(verdict) = &reduced_wf {
            wf_reduced_stats(ts, p, &cone.reduced, verdict);
        }
        Plain {
            vacuous: run.property_vacuity(ts, p.index, cone.reduced_index),
            states: run.state_count(),
            answer,
            reduced_wf,
            crowded: false,
            complete: true,
            work: None,
        }
    }

    /// The states of the reduced cone, when the run explored all of them.
    pub(super) fn counted(&self) -> Option<u64> {
        self.complete.then_some(self.states)
    }
}

/// `p` on its cone by the runs `property_cone` defines, an `eventually` or `leads_to` on the
/// symbolic engine's set where explicit BFS cannot finish the cone, `alone` when no run goes
/// beside it: `Plain`
/// on the reduced cone, then, when `after_plain` asks for `WfNext`, `WfNext` on the same
/// reduced graph with the classes that can loop marked. When that does not decide, `Full` on
/// the unreduced cone after the counterexample, and `WfNext` on the same unreduced graph.
/// Also returns the vacuity the plain run shows.
///
/// With `orbits`, an `always` on a cone the sub-lifecycle reduction leaves whole runs up to
/// instance symmetry instead (`always_up_to_symmetry`).
fn native_property(
    ts: &TransitionSystem,
    p: &PropertyJob,
    caps: Caps,
    orbits: bool,
    alone: bool,
) -> (Native, Option<Diag>) {
    let live = p.cone.kind.is_liveness();
    if orbits {
        return match live {
            true => liveness_up_to_symmetry(ts, p, caps, alone),
            false => always_up_to_symmetry(ts, p, caps),
        };
    }
    let plain = match live {
        true => Plain::of_live(ts, p, caps, alone),
        false => {
            let reduced = p.cone.reduced.clone();
            Plain::of(ts, p, &reduced.run_property(p.cone.reduced_index, caps))
        }
    };
    native_property_after(p, caps, plain, alone)
}

/// `native_property` from what its `Plain` run said, once that run is dropped.
fn native_property_after(
    p: &PropertyJob,
    caps: Caps,
    plain: Plain,
    alone: bool,
) -> (Native, Option<Diag>) {
    let cone = &p.cone;
    let mut out = Native {
        decision: Decision::Decided(Outcome::Ok),
        states: Some(plain.states),
        notes: Vec::new(),
        runs: Vec::new(),
        found: None,
        fault: None,
        cone_capped: false,
        work: None,
        crowded: false,
        counted: plain.counted(),
    };
    let mut crowded_run = plain.crowded;
    let vacuous = plain.vacuous;
    let mut last = plain.answer;
    let mut work = plain.work;
    out.runs.push((p.run_on(ConeRun::Plain), last.outcome()));
    let reduced_wf = plain.reduced_wf;
    let reduced_wf = match reduced_wf {
        Some(ReducedVerdict::Holds) => Some((Outcome::Ok, None)),
        Some(ReducedVerdict::Violated(d)) => Some((Outcome::Counterexample, Some(d))),
        Some(ReducedVerdict::Undecided | ReducedVerdict::Spurious(_)) | None => None,
        Some(ReducedVerdict::Fault(fault)) => return (out.faulty(&fault), vacuous),
    };
    if let Some((second, found)) = reduced_wf {
        out.crowded = crowded_run;
        out.runs.push((p.reduced_wf(), Some(second)));
        out.notes.push(format!(
            "WF_vars(Next) on the reduced cone (native only): {}",
            second.as_str()
        ));
        out.found = found;
        return (
            out.decided(cone.after_wf(Outcome::Counterexample, second)),
            vacuous,
        );
    }
    let mut unreduced: Option<LiveRun> = None;
    // A counterexample on the reduced cone is real, but its lasso is read on the unreduced
    // cone, whose run gives the verdict from here on.
    if let (Answer::Verdict(Outcome::Counterexample, _), Some(full)) = (&last, &p.full) {
        let run = explore(cone, caps, alone);
        let (run, again) = Answer::of_live(run, cone.index, Fairness::Plain);
        crowded_run |= crowded_live(&run);
        work = run.explicit().and_then(ComponentRun::work_stop);
        unreduced = Some(run);
        out.runs.push((p.run_on(ConeRun::Full), again.outcome()));
        out.notes
            .push(format!("{}: {}", full.module, again.as_str()));
        last = match again {
            Answer::Verdict(Outcome::Ok, _) => {
                out.fault =
                    Some("the reduced cone finds a counterexample the cone does not".to_string());
                Answer::Verdict(Outcome::ToolError, None)
            }
            other => other,
        };
    }
    out.crowded = crowded_run;
    let (plain, found) = match last {
        Answer::Verdict(outcome, found) => (outcome, found),
        Answer::Stopped => return (out.capped(work), vacuous),
        Answer::Fault(fault) => return (out.faulty(&fault), vacuous),
    };
    out.found = found;
    let verdict = match cone.after_plain(plain) {
        AfterPlain::Decided(verdict) => verdict,
        AfterPlain::NeedsWfNext => {
            let wf =
                p.wf.as_ref()
                    .expect("an eventually or leads_to has a WF module");
            let run = match unreduced {
                Some(run) => run,
                None => explore(cone, caps, alone),
            };
            let (run, second) = Answer::of_live(run, cone.index, Fairness::WfNext);
            out.crowded = crowded_run || crowded_live(&run);
            out.runs.push((p.run_on(ConeRun::WfNext), second.outcome()));
            out.notes
                .push(format!("{}: {}", wf.module, second.as_str()));
            match second {
                Answer::Verdict(outcome, found) => {
                    out.found = found.or(out.found.take());
                    cone.after_wf(plain, outcome)
                }
                Answer::Stopped => {
                    let work = run.explicit().and_then(ComponentRun::work_stop);
                    return (out.capped(work), vacuous);
                }
                Answer::Fault(fault) => return (out.faulty(&fault), vacuous),
            }
        }
    };
    (out.decided(verdict), vacuous)
}

/// `p`, an `always`, on its cone explored up to instance symmetry: the first stored class
/// that breaks it, its counterexample lifted to concrete states.
fn always_up_to_symmetry(
    ts: &TransitionSystem,
    p: &PropertyJob,
    caps: Caps,
) -> (Native, Option<Diag>) {
    let cone = &p.cone;
    let mut out = Native {
        decision: Decision::Decided(Outcome::Ok),
        states: None,
        notes: Vec::new(),
        runs: Vec::new(),
        found: None,
        fault: None,
        cone_capped: false,
        work: None,
        crowded: false,
        counted: None,
    };
    let run = cone.reduced.clone().run_orbits(caps);
    out.crowded = run
        .diags()
        .iter()
        .any(|d| matches!(d.diag, StateDiag::MemoryCapReached { .. }));
    let vacuous = ts.property_vacuity(p.index, &run);
    super::bfs::symmetry_stats(&ts.properties()[p.index].name, &run);
    out.notes
        .push(format!("about {} states", about(run.estimate())));
    let answer = match run.decide_always(cone.reduced_index) {
        Some(Ok(PropertyVerdict::Holds)) => Answer::Verdict(Outcome::Ok, None),
        Some(Ok(PropertyVerdict::Violated(d))) => Answer::Verdict(Outcome::Counterexample, Some(d)),
        Some(Ok(PropertyVerdict::Undecided)) => Answer::Stopped,
        Some(Ok(PropertyVerdict::Fault(fault)) | Err(fault)) => Answer::Fault(fault),
        None => unreachable!("an always"),
    };
    out.runs.push((p.run_on(ConeRun::Plain), answer.outcome()));
    match answer {
        Answer::Verdict(outcome, found) => {
            out.found = found;
            match cone.after_plain(outcome) {
                AfterPlain::Decided(verdict) => (out.decided(verdict), vacuous),
                AfterPlain::NeedsWfNext => unreachable!("an always needs no WF_vars(Next)"),
            }
        }
        Answer::Stopped => (out.capped(run.work_stop()), vacuous),
        Answer::Fault(fault) => (out.faulty(&fault), vacuous),
    }
}

/// `p`, an `eventually` or `leads_to`, on its cone explored up to instance symmetry with
/// each edge's permutation kept (#212 phase 4), decided per binding on (stored state, binding)
/// pairs: the `Plain` run, and on a cone the sub-lifecycle reduction leaves whole the `WfNext`
/// run on the same graph when the `Plain` one finds a counterexample, as `native_property`
/// runs them. On a reduced cone, a `Plain` counterexample asks for the `WF_vars(Next)` run on
/// the reduced graph or for the unreduced cone (`native_property_after`), which this phase
/// does not run up to symmetry: the property is decided plainly instead, and that run must
/// find a counterexample too.
fn liveness_up_to_symmetry(
    ts: &TransitionSystem,
    p: &PropertyJob,
    caps: Caps,
    alone: bool,
) -> (Native, Option<Diag>) {
    let cone = &p.cone;
    let mut out = Native {
        decision: Decision::Decided(Outcome::Ok),
        states: None,
        notes: Vec::new(),
        runs: Vec::new(),
        found: None,
        fault: None,
        cone_capped: false,
        work: None,
        crowded: false,
        counted: None,
    };
    let run = cone.reduced.clone().run_annotated_orbits(caps);
    out.crowded = run
        .diags()
        .iter()
        .any(|d| matches!(d.diag, StateDiag::MemoryCapReached { .. }));
    let vacuous = ts.property_vacuity(p.index, &run);
    super::bfs::symmetry_stats(&ts.properties()[p.index].name, &run);
    out.notes
        .push(format!("about {} states", about(run.estimate())));
    let first = Answer::of_orbits(&run, cone.reduced_index, Fairness::Plain);
    out.runs.push((p.run_on(ConeRun::Plain), first.outcome()));
    let found = match first {
        Answer::Verdict(Outcome::Counterexample, found) => found,
        Answer::Verdict(outcome, _) => {
            return match cone.after_plain(outcome) {
                AfterPlain::Decided(verdict) => (out.decided(verdict), vacuous),
                AfterPlain::NeedsWfNext => unreachable!("only a counterexample asks for WfNext"),
            };
        }
        Answer::Stopped => return (out.capped(run.work_stop()), vacuous),
        Answer::Fault(fault) => return (out.faulty(&fault), vacuous),
    };
    if cone.is_reduced() {
        drop(run);
        let (plain, vacuous) = native_property(ts, p, caps, false, alone);
        if plain.runs.first().and_then(|(_, o)| *o) == Some(Outcome::Ok) {
            let mut plain = plain;
            plain.fault = Some(
                "the run up to symmetry finds a counterexample the plain run does not".to_string(),
            );
            plain.decision = Decision::Decided(Outcome::ToolError);
            plain.found = None;
            return (plain, vacuous);
        }
        return (plain, vacuous);
    }
    let wf =
        p.wf.as_ref()
            .expect("an eventually or leads_to has a WF module");
    let second = Answer::of_orbits(&run, cone.reduced_index, Fairness::WfNext);
    out.runs.push((p.run_on(ConeRun::WfNext), second.outcome()));
    out.notes
        .push(format!("{}: {}", wf.module, second.as_str()));
    match second {
        Answer::Verdict(outcome, again) => {
            out.found = again.or(found);
            let verdict = cone.after_wf(Outcome::Counterexample, outcome);
            (out.decided(verdict), vacuous)
        }
        Answer::Stopped => (out.capped(run.work_stop()), vacuous),
        Answer::Fault(fault) => (out.faulty(&fault), vacuous),
    }
}

/// Under `RDRA_ISH_WF_REDUCED_STATS`, one line on stderr per run with `WF_vars(Next)` on a
/// reduced cone: what it decided, and the divergence marks of the reduction, for measuring
/// the trial of docs/formal-verification.md, "WF_vars(Next) on a reduced cone".
fn wf_reduced_stats(
    ts: &TransitionSystem,
    p: &PropertyJob,
    reduced: &TransitionSystem,
    verdict: &ReducedVerdict,
) {
    if std::env::var_os("RDRA_ISH_WF_REDUCED_STATS").is_none() {
        return;
    }
    let outcome = match verdict {
        ReducedVerdict::Holds => "ok".to_string(),
        ReducedVerdict::Undecided => "undecided".to_string(),
        ReducedVerdict::Violated(_) => "counterexample".to_string(),
        ReducedVerdict::Spurious(why) => format!("spurious-{why:?}"),
        ReducedVerdict::Fault(_) => "tool-error".to_string(),
    };
    let d = reduced
        .reduction()
        .map(|r| r.divergence)
        .unwrap_or_default();
    let sensitive = d.sensitive.map_or("-".to_string(), |n| n.to_string());
    eprintln!(
        "wf-reduced: {} {outcome} classes={} looping={} mixed={} sensitive={sensitive}",
        ts.properties()[p.index].name,
        d.classes,
        d.looping,
        d.mixed
    );
}

impl Native {
    /// The decision `verdict` states; a counterexample's lasso is kept only for one.
    fn decided(mut self, verdict: Verdict) -> Native {
        self.decision = match verdict {
            Verdict::Ok => Decision::Decided(Outcome::Ok),
            Verdict::Counterexample => Decision::Decided(Outcome::Counterexample),
            Verdict::ToolError => Decision::Decided(Outcome::ToolError),
            Verdict::Undecided(why) => {
                self.notes.push(why.as_str().to_string());
                Decision::Undecided {
                    why: why.as_str().to_string(),
                    stop: None,
                }
            }
        };
        if self.decision.verdict() != Some(Outcome::Counterexample) {
            self.found = None;
        }
        self
    }

    /// A cone run stopped at the state cap or the memory limit before it decided.
    pub(super) fn capped(mut self, work: Option<WorkStop>) -> Native {
        let why = stopped_by(work);
        self.work = work;
        self.notes.push(why.clone());
        self.decision = Decision::Undecided { why, stop: None };
        self.cone_capped = true;
        self.found = None;
        self
    }

    /// A counterexample that failed its own check, a search whose witness of no
    /// counterexample failed its certificate, or a property that read otherwise on a state
    /// and its image under the run's permutation.
    fn faulty(mut self, fault: &LassoFault) -> Native {
        self.fault = Some(match fault {
            LassoFault::Search(why) => {
                format!("the search's witness of no counterexample fails its certificate ({why})")
            }
            LassoFault::Equivariance(why) => {
                format!("the property reads otherwise on a state and its image ({why})")
            }
            _ => format!("the counterexample fails its own check ({fault:?})"),
        });
        self.decision = Decision::Decided(Outcome::ToolError);
        self.found = None;
        self
    }
}

/// `native_property` for every property job, side by side, `None` for a safety cone. A
/// property whose plain answer `shared` holds, read off an earlier pass's run of its reduced
/// cone (#209), goes on from there. A property whose runs met the memory limit beside others
/// is decided again alone. Also returns the vacuous properties. Under `--symmetry always` an
/// `always` on a cone the reduction leaves whole runs up to instance symmetry when `shared`
/// holds no plain answer for it (`Shared::up_to_symmetry`).
pub(super) fn native_properties(
    ts: &TransitionSystem,
    jobs: &[Job],
    caps: Caps,
    shared: &mut Shared,
) -> (Vec<Option<Native>>, Vec<Diag>) {
    let orbits: Vec<bool> = (0..jobs.len())
        .map(|k| shared.up_to_symmetry(jobs, k))
        .collect();
    let at: Vec<(usize, Option<Plain>)> = (0..jobs.len())
        .filter(|&k| matches!(jobs[k].kind, JobKind::PropertyCone(_)))
        .map(|k| (k, shared.plain[k].take()))
        .collect();
    let job = |k: usize| match &jobs[k].kind {
        JobKind::PropertyCone(p) => p.as_ref(),
        JobKind::Cone(_) | JobKind::Explored(_) | JobKind::Whole(_) => {
            unreachable!("a property's job")
        }
    };
    let decide = |(k, plain): (usize, Option<Plain>), caps: Caps, alone: bool| match plain {
        Some(plain) => native_property_after(job(k), caps, plain, alone),
        None => native_property(ts, job(k), caps, orbits[k], alone),
    };
    let ks: Vec<usize> = at.iter().map(|(k, _)| *k).collect();
    let ran = in_parallel(at, rdra_ish_core::jobs(), |job| decide(job, caps, false));
    let mut out: Vec<Option<Native>> = jobs.iter().map(|_| None).collect();
    let mut vacuous = Vec::new();
    for (k, (native, vacuity)) in ks.into_iter().zip(ran) {
        let (native, vacuity) = match native.crowded {
            // Alone, with the whole room of the pool (`Caps::alone`): where its runs stop
            // then depends on them alone, as at one job (claims N4, N17 of docs/theory/claims.md).
            true => {
                drop((native, vacuity));
                decide((k, None), caps.alone(), true)
            }
            false => (native, vacuity),
        };
        vacuous.extend(vacuity);
        out[k] = Some(native);
    }
    (out, vacuous)
}

/// The properties `open` names, which their cones leave undecided, on the whole model with
/// `WF_vars(Next)`: on the symbolic engine's set, and those it leaves on one explicit
/// exploration under the budget and the whole-model state cap. A run that stopped decides a
/// property only by a counterexample, which is real on the states it reached, as TLC's verdict
/// printed before a kill is, and the search for one stops at the same budget (`WholeGraph`).
pub(super) fn native_wholes(
    ts: &TransitionSystem,
    open: &[usize],
    caps: Caps,
    budget: WholeRun,
) -> Vec<Native> {
    if open.is_empty() {
        return Vec::new();
    }
    let secs = budget.budget.as_secs();
    let (counted, on_set) = ts
        .decide_on_set(open, budget.states(caps), secs)
        .unwrap_or_else(|| (0, open.iter().map(|_| OnSet::Left).collect()));
    let run = (on_set.iter())
        .any(|v| !matches!(v, OnSet::Decided(_)))
        .then(|| WholeGraph::of(ts.clone().run(budget.caps(caps)), budget));
    (open.iter().zip(on_set))
        .map(|(&i, on_set)| match on_set {
            OnSet::Decided(verdict) => whole_native(Answer::from(verdict), counted, None),
            OnSet::Left => {
                let run = run.as_ref().expect("a property the engine left has a run");
                run.decide(i)
            }
            OnSet::Fits(verdict) => {
                let run = run
                    .as_ref()
                    .expect("a violation explicit BFS prints has a run");
                match run.decide(i) {
                    native if matches!(native.decision, Decision::Undecided { .. }) => {
                        whole_native(Answer::from(verdict), counted, None)
                    }
                    native => native,
                }
            }
        })
        .collect()
}

/// The explicit run of the whole model, and why it stopped, when it did.
struct WholeGraph {
    run: ComponentRun,
    stop: Option<(Stop, String)>,
    budget: Duration,
}

impl WholeGraph {
    fn of(run: ComponentRun, budget: WholeRun) -> WholeGraph {
        let stop = run.diags.iter().find_map(|d| match &d.diag {
            StateDiag::StateCapReached { cap, .. } if *cap >= MOST_STATES => Some((
                Stop::StateNumbers,
                format!("stopped at {cap} states, the most one run numbers"),
            )),
            StateDiag::StateCapReached { cap, .. } => Some((
                Stop::StateCap,
                format!("stopped at the state cap of {cap} states"),
            )),
            StateDiag::MemoryCapReached { limit, .. } => Some((
                Stop::Memory,
                format!("stopped at the memory limit of {limit}"),
            )),
            StateDiag::TimeBudgetReached { .. } => Some((
                Stop::Budget,
                format!(
                    "stopped at the time budget of {} s",
                    budget.budget.as_secs()
                ),
            )),
            _ => None,
        });
        WholeGraph {
            run,
            stop,
            budget: budget.budget,
        }
    }

    /// The verdict on `properties()[i]`. A run that stopped can hold hundreds of millions of
    /// states, and the search for a lasso reads them on one thread once a binding, so there it
    /// gets the seconds the run got. A complete run always gives a verdict, so its search ends.
    fn decide(&self, i: usize) -> Native {
        let kind = self.run.system.properties()[i].formula.kind();
        let states = self.run.states.len() as u64;
        let stop = self.stop.as_ref();
        if self.run.complete || !kind.is_liveness() {
            return whole_native(Answer::of(&self.run, i, Fairness::WfNext), states, stop);
        }
        let until = Instant::now() + self.budget;
        match (self.run).decide_liveness_until(i, Fairness::WfNext, until) {
            Some(verdict) => whole_native(Answer::from(verdict), states, stop),
            None => {
                let (_, why) = stop.expect("a run that stopped says why");
                let why = format!(
                    "ran out of the {} s its search for a counterexample gets, once it had {why}",
                    self.budget.as_secs()
                );
                whole_native(Answer::Stopped, states, Some(&(Stop::Budget, why)))
            }
        }
    }
}

/// The whole model's `answer` on a property, over `states` states; `stop` is why its run stopped.
fn whole_native(answer: Answer, states: u64, stop: Option<&(Stop, String)>) -> Native {
    let mut native = Native {
        decision: Decision::Decided(Outcome::Ok),
        states: (states > 0).then_some(states),
        notes: Vec::new(),
        runs: Vec::new(),
        found: None,
        fault: None,
        cone_capped: false,
        work: None,
        crowded: false,
        counted: None,
    };
    match answer {
        Answer::Verdict(outcome, found) => {
            native.decision = Decision::Decided(outcome);
            native.found = found;
        }
        Answer::Stopped => {
            let (stop, why) = stop.cloned().expect("a run that stopped says why");
            native.notes.push(why.clone());
            native.decision = Decision::Undecided {
                why,
                stop: Some(stop),
            };
        }
        Answer::Fault(fault) => native = native.faulty(&fault),
    }
    native
}

/// What the native checker decided: per job, a safety cone's verdict or a property's on its
/// cone, and per property the cone left open, its whole-model verdict.
pub(super) struct Natives {
    pub(super) safety: Vec<Option<BfsCone>>,
    pub(super) properties: Vec<Option<Native>>,
    pub(super) wholes: Vec<(usize, Native)>,
}

impl Natives {
    /// The whole-model verdict of property `i`, when its cone left it open.
    pub(super) fn whole(&self, i: usize) -> Option<&Native> {
        self.wholes.iter().find(|(at, _)| *at == i).map(|(_, n)| n)
    }

    /// The properties the whole-model run leaves undecided, one line each.
    pub(super) fn undecided_lines(&self, names: &TlaNames) -> Vec<String> {
        self.wholes
            .iter()
            .filter_map(|(i, native)| {
                let Decision::Undecided {
                    why,
                    stop: Some(stop),
                } = &native.decision
                else {
                    return None;
                };
                let states = native
                    .states
                    .map_or(String::new(), |n| format!(" after {n} states"));
                Some(format!(
                    "  {}: the whole-model run {why}{states}; {}",
                    names.property(*i),
                    undecided_hint(*stop)
                ))
            })
            .collect()
    }
}
