//! Stages 1.2 and 1.3 of docs/design/symbolic-engine.md: a cone, plain or reduced, decided
//! from the engine's set.
//!
//! `decide` decides a cone's run when the engine finishes its set within its budget and its
//! cost guard (`learn::over_cost`), every check the run needs
//! is one a reader reads (`read.rs`, `deadlock.rs`), and no reader finds a finding. The caller
//! then skips explicit BFS: the cone's run is `ComponentRun::from_set`, and each entity
//! target's findings are the readers'. In every other case (`Fallback`) the cone runs
//! explicitly and prints what it printed before.
//!
//! The engine decides a cone up to `--max-states` (`Caps::states`) states, past `MOST_STATES`
//! too, the most explicit BFS numbers: such a cone's count prints in full, where explicit BFS
//! would have stopped at that limit.
//!
//! A `shadow` build runs explicit BFS beside every cone the engine finishes up to `MOST_STATES`
//! states, holds the set and the count to it (`super::twin`), and each reader's verdict to the
//! explicit run's, both ways: a finding one sees the other sees. A cone past `MOST_STATES` has
//! no twin, since explicit BFS cannot run it to its end; the twin counts it as skipped.

use std::time::{Duration, Instant};

use crate::lifecycle::cone::Target;
use crate::lifecycle::explore::{store_bytes, Caps, Checks, Shape, MOST_STATES};
use crate::lifecycle::findings::{ActionRuns, ArmTaken, StateModelFindings, ValueWitness};
use crate::lifecycle::types::{ActId, EntId};
use crate::lifecycle::TransitionSystem;

use super::certify::Failed;
use super::deadlock::deadlocks;
use super::learn::{reach_in, refinement, Budget, GaveUp, Order, Reached};
use super::read::{afters, arms, invariants, runs, set_run, witnesses, Reader, Stop, View};

/// Why a cone runs explicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fallback {
    /// The run gathers entity views, which no reader reads (`check`, `states`).
    Views,
    /// A reader would read an S action of a reduced cone (`reads_s_action`).
    SAction,
    /// The run has a deadline: explicit BFS may stop at it.
    Deadline,
    /// A `can_reach` target, which no reader reads.
    Reach,
    /// The run evaluates every check for a later pass (`every_check`), which reads its graph
    /// (`verify`'s `Shared::decide_on`), and the engine counted at most `MOST_STATES` states:
    /// explicit BFS can complete it.
    Shared,
    /// The engine gave up.
    GaveUp(GaveUp),
    /// The count passes the state cap (`--max-states`), where explicit BFS stops.
    StateCap,
    /// A reader's projection was too wide.
    Wide,
    /// A reader found a finding, which explicit BFS reports with its trace.
    Found(Reader),
    /// The set failed its certificate (`certify.rs`): a bug of the engine.
    Uncertified(Failed),
}

impl Fallback {
    /// Whether stage 1.1's run beside the cone's explicit run still runs: the engine left the
    /// cone alone, or (`Shared`) kept no set past its count, which no reader read.
    pub(crate) fn before_engine(self) -> bool {
        matches!(
            self,
            Fallback::Views
                | Fallback::SAction
                | Fallback::Deadline
                | Fallback::Reach
                | Fallback::Shared
        )
    }

    fn name(self) -> String {
        match self {
            Fallback::Views => "views".into(),
            Fallback::SAction => "s_action".into(),
            Fallback::Deadline => "deadline".into(),
            Fallback::Reach => "can_reach".into(),
            Fallback::Shared => "shared".into(),
            Fallback::GaveUp(why) => format!("gave_up_{why:?}").to_lowercase(),
            Fallback::StateCap => "state_cap".into(),
            Fallback::Wide => "wide".into(),
            Fallback::Found(r) => format!("found_{}", r.name()),
            Fallback::Uncertified(Failed::Initial) => "uncertified_initial".into(),
            Fallback::Uncertified(Failed::Image(_)) => "uncertified_image".into(),
            Fallback::Uncertified(Failed::Asked(_)) => "uncertified_asked".into(),
        }
    }
}

/// A cone the engine decided: its count, each entity target's findings, and a bound on the
/// store explicit BFS would have held, which its caller holds to the memory limit.
pub(crate) struct Decided {
    /// At most `Caps::states`, and past `MOST_STATES` when the set is.
    pub(crate) count: usize,
    /// Per entity target, by `whole`'s id, its findings in `findings.rs`'s order.
    pub(crate) entities: Vec<(EntId, StateModelFindings)>,
    /// `store_bytes` at the count, the most moves a state has, and the widest shape: never
    /// under what explicit BFS's store counts at its end. `None` past `MOST_STATES` states,
    /// where explicit BFS stops at any memory limit, so that no store bounds what it decides.
    pub(crate) bound: Option<u64>,
    /// The time the certificate took.
    pub(crate) certified: Duration,
}

/// Under `RDRA_ISH_SYMBOLIC_STATS`, the line of a cone the engine decided that its caller runs
/// explicitly after all, for `why`.
pub(crate) fn fell_back(why: &str) {
    if super::stats() {
        eprintln!("symbolic: fallback={why} after decided");
    }
    #[cfg(feature = "perf")]
    if crate::perf::level() > 0 {
        eprintln!(
            "perf-symbolic pass={} label={} fallback={why} after decided",
            crate::perf::pass_name(),
            crate::perf::label_name(),
        );
    }
}

/// What the readers read of one entity, as far as they got.
#[derive(Default)]
struct EntityReads {
    witnesses: Option<Vec<ValueWitness>>,
    runs: Option<Vec<ActionRuns>>,
    arms: Option<Vec<ArmTaken>>,
    deadlocks: Option<Vec<crate::lifecycle::findings::ValueProgress>>,
}

/// Each reader's verdict on a cone, in the order read: the reader, what it read (an entity
/// target's index in `entities`, a target's index, or nothing for the invariants and the
/// after-asserts, read together), and whether it found a finding.
struct Verdicts {
    found: Vec<(Reader, Option<usize>, bool)>,
    entities: Vec<(EntId, EntId, EntityReads)>,
    wide: bool,
}

impl Verdicts {
    fn first(&self) -> Option<Reader> {
        self.found.iter().find(|(.., f)| *f).map(|(r, ..)| *r)
    }

    /// Notes the verdict of `reader` on `subject`.
    fn note<T>(
        &mut self,
        reader: Reader,
        subject: Option<usize>,
        got: Result<T, Stop>,
    ) -> Option<T> {
        match got {
            Ok(t) => {
                self.found.push((reader, subject, false));
                Some(t)
            }
            Err(Stop::Found(r)) => {
                self.found.push((r, subject, true));
                None
            }
            Err(Stop::Wide) => {
                if super::stats() {
                    eprintln!(
                        "symbolic-wide: reader={} subject={subject:?}",
                        reader.name()
                    );
                }
                self.wide = true;
                None
            }
        }
    }

    fn done(&self, all: bool) -> bool {
        self.wide || (!all && self.first().is_some())
    }
}

/// The cone's run of `sys`, its plan's system, under `caps`, evaluating `checks`, for
/// `targets`, ids of `whole`: decided from the engine's set, or why it runs explicitly.
pub(crate) fn decide(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
) -> Result<Decided, Fallback> {
    let started = Instant::now();
    super::meter::last_held();
    let order = Order::of(sys);
    let mut got = decide_in(whole, sys, caps, checks, targets, order);
    // A set, or a reader's diagram, past its node cap or its pool in the bindings' order is
    // decided again in the actions' (`learn::Order`).
    let stopped = |got: &Result<Decided, Fallback>| {
        matches!(
            got,
            Err(Fallback::Wide | Fallback::GaveUp(GaveUp::Nodes | GaveUp::Memory))
        )
    };
    if order == Order::Bindings && stopped(&got) {
        got = decide_in(whole, sys, caps, checks, targets, Order::Actions);
    }
    let what = || match &got {
        Ok(d) => format!(
            "decided count={} cert_ms={:.2}",
            d.count,
            d.certified.as_secs_f64() * 1e3
        ),
        Err(why) => format!("fallback={}", why.name()),
    };
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let reduced = sys.reduction().is_some();
    if super::stats() {
        eprintln!(
            "symbolic: {} engine_ms={ms:.2} reduced={reduced}{}",
            what(),
            super::meter::last_held()
        );
    }
    #[cfg(feature = "perf")]
    if crate::perf::level() > 0 {
        eprintln!(
            "perf-symbolic pass={} label={} {} engine_ms={ms:.1} reduced={reduced}",
            crate::perf::pass_name(),
            crate::perf::label_name(),
            what()
        );
    }
    got
}

fn decide_in(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    order: Order,
) -> Result<Decided, Fallback> {
    if caps.views {
        return Err(Fallback::Views);
    }
    if caps.deadline.is_some() {
        return Err(Fallback::Deadline);
    }
    if targets.iter().any(|t| matches!(t, Target::Reach(_))) {
        return Err(Fallback::Reach);
    }
    if reads_s_action(whole, sys, targets) {
        return Err(Fallback::SAction);
    }
    let budget = Budget::run(caps.states);
    let mut reached = reach_in(sys, budget, refinement(), order, caps.memory, &mut 0)
        .map_err(Fallback::GaveUp)?;
    // Compared before it narrows: a count past `usize` is past every cap.
    if reached.count > caps.states as u128 {
        return Err(Fallback::StateCap);
    }
    // A later pass reads a shared cone's complete run: up to `MOST_STATES` states explicit BFS
    // completes it, and the pass reads its graph. Past them it reads the run decided from the
    // set (`verify`'s `Shared::decide_on`): the verdict on every check, which the readers
    // read, and each check's vacuity, read here for every check of the system.
    let shared = *checks == Checks::All && !caps.stop_when_all_violated;
    if shared && reached.count <= MOST_STATES as u128 {
        return Err(Fallback::Shared);
    }
    let every: Vec<Target>;
    let targets = match shared {
        false => targets,
        true => {
            every = (targets.iter().copied())
                .chain(check_targets(whole, sys))
                .collect();
            &every[..]
        }
    };
    let count = usize::try_from(reached.count).expect("a count within the state cap");
    let bfs_ends = count <= MOST_STATES;
    // The readers read a set that holds every reachable state, and nothing more once its count
    // is explicit BFS's.
    // The set stays charged to the pool while the certificate and the readers grow it: a
    // diagram the pool refused a node holds a wrong set, so whatever was read since is void.
    let refused = |reached: &Reached| match reached.meter().over() {
        true => Err(Fallback::GaveUp(GaveUp::Memory)),
        false => Ok(()),
    };
    let cert = Instant::now();
    let cert_failed = super::certified(sys, &reached);
    refused(&reached)?;
    cert_failed.map_err(Fallback::Uncertified)?;
    let certified = cert.elapsed();
    // A `shadow` build reads every reader, to hold each verdict to explicit BFS's.
    let all = cfg!(feature = "shadow");
    let (verdicts, most) = read(whole, sys, &mut reached, checks, targets, all);
    refused(&reached)?;
    #[cfg(feature = "shadow")]
    match bfs_ends {
        true => twin(whole, sys, caps, checks, targets, &reached, &verdicts),
        false => crate::shadow::skipped(
            crate::shadow::Twin::SymbolicReaders,
            crate::shadow::Skip::OverCap,
        ),
    }
    if verdicts.wide {
        return Err(Fallback::Wide);
    }
    if let Some(r) = verdicts.first() {
        return Err(Fallback::Found(r));
    }
    let edges = (count as u64).saturating_mul(most);
    let shape = Shape {
        binding: 4,
        graph: true,
        block_bits: 64 * 33,
    };
    let entities = (verdicts.entities.into_iter())
        .map(|(e, _, r)| {
            let findings = StateModelFindings {
                witnesses: r.witnesses.expect("read"),
                runs: r.runs.expect("read"),
                deadlocks: r.deadlocks.expect("read"),
                arms: r.arms.expect("read"),
            };
            (e, findings)
        })
        .collect();
    Ok(Decided {
        count,
        entities,
        bound: bfs_ends.then(|| store_bytes(count as u64, sys.width, edges, shape)),
        certified,
    })
}

/// Whether a reader of `targets`, ids of `whole`, would read the moves of an S action of `sys`,
/// a reduced cone: explicit BFS labels a class move with the S action that ends its path, which
/// the engine's class group does not tell apart. The checks a reduced cone keeps step on T
/// actions only (`drop_unreadable_checks`), and an S action writes no T entity, so no sample or
/// corpus case reads one; this keeps it so.
fn reads_s_action(whole: &TransitionSystem, sys: &TransitionSystem, targets: &[Target]) -> bool {
    use crate::lifecycle::types::Effect;
    let Some(r) = sys.reduction() else {
        return false;
    };
    let skipped = |act: &ActId| r.skips(*act);
    let entity = |e: EntId| {
        let e = sys.local_entity(whole.entity(e).key);
        // `runs` reads the actions `kept_actions` keeps; `arms`, those with an arm on e.
        sys.kept_actions(e).any(|a| skipped(&a))
            || (sys.action_ids()).filter(skipped).any(|a| {
                let action = &sys.actions[a.index()];
                (action.effects.iter()).any(|effect| match effect {
                    Effect::Transition { param, .. } | Effect::Choose { param, .. } => {
                        action.params[usize::from(*param)].entity == e
                    }
                    _ => false,
                })
            })
    };
    // `afters` and the vacuity of an assert read the steps of each assert.
    let steps = (sys.after.iter()).any(|a| a.steps.iter().any(|s| skipped(&s.act)));
    steps
        || targets.iter().any(|t| match t {
            Target::Entity(e) => entity(*e),
            _ => false,
        })
}

/// The rule and assert targets of `whole` whose checks `sys` holds.
fn check_targets<'a>(
    whole: &'a TransitionSystem,
    sys: &'a TransitionSystem,
) -> impl Iterator<Item = Target> + 'a {
    let holds = |name: &str| {
        (sys.invariants().iter()).any(|i| i.name == name)
            || (sys.after_asserts().iter()).any(|a| a.name == name)
    };
    let rules = (0..whole.invariants().len()).map(Target::Invariant);
    let asserts = (0..whole.after_asserts().len()).map(Target::AfterAssert);
    rules
        .chain(asserts)
        .filter(move |t| whole.check_name(*t).is_some_and(holds))
}

/// Each reader's verdict, in the gate's order, stopping at the first finding unless `all`;
/// and the most moves a state of the set has.
fn read(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    reached: &mut Reached,
    checks: &Checks,
    targets: &[Target],
    all: bool,
) -> (Verdicts, u64) {
    let mut out = Verdicts {
        found: Vec::new(),
        entities: (targets.iter())
            .filter_map(|t| match t {
                Target::Entity(e) => Some((*e, sys.local_entity(whole.entity(*e).key))),
                _ => None,
            })
            .map(|(e, local)| (e, local, EntityReads::default()))
            .collect(),
        wide: false,
    };
    let most;
    {
        let v = View::new(sys, reached);
        most = v.most_moves();
        let locals: Vec<EntId> = out.entities.iter().map(|(_, l, _)| *l).collect();
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            out.entities[i].2.witnesses = out.note(Reader::Witness, Some(i), witnesses(&v, e));
        }
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            out.entities[i].2.runs = out.note(Reader::Runs, Some(i), runs(&v, e));
        }
        if !out.done(all) {
            out.note(Reader::Invariant, None, invariants(&v, checks));
        }
        if !out.done(all) {
            out.note(Reader::After, None, afters(&v, checks));
        }
        for (i, &e) in locals.iter().enumerate() {
            if out.done(all) {
                break;
            }
            out.entities[i].2.arms = out.note(Reader::Arm, Some(i), arms(&v, e));
        }
        // The vacuity of each rule and assert target, read on its own cells.
        for (k, t) in targets.iter().enumerate() {
            if out.done(all) {
                break;
            }
            let Some(name) = whole.check_name(*t) else {
                continue;
            };
            let vacuous = set_run(&v, checks, name)
                .map(|run| run.is_some_and(|run| whole.vacuity(*t, &run).is_some()));
            let vacuous = match vacuous {
                Ok(true) => Err(Stop::Found(Reader::Vacuity)),
                Ok(false) => Ok(()),
                Err(why) => Err(why),
            };
            out.note(Reader::Vacuity, Some(k), vacuous);
        }
    }
    let locals: Vec<EntId> = out.entities.iter().map(|(_, l, _)| *l).collect();
    for (i, &e) in locals.iter().enumerate() {
        if out.done(all) {
            break;
        }
        out.entities[i].2.deadlocks =
            out.note(Reader::Deadlock, Some(i), deadlocks(sys, reached, e));
    }
    (out, most)
}

/// The `shadow` twin of the readers: explicit BFS on the same plan, its set and count held to
/// the engine's, and each reader's verdict to the explicit run's, both ways.
#[cfg(feature = "shadow")]
fn twin(
    whole: &TransitionSystem,
    sys: &TransitionSystem,
    caps: Caps,
    checks: &Checks,
    targets: &[Target],
    reached: &Reached,
    verdicts: &Verdicts,
) {
    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::findings::{Progress, Runs, Taken, Witness};

    let run = sys.clone().run_checking(
        Caps {
            memory: None,
            deadline: None,
            ..caps
        },
        checks.clone(),
    );
    let names = || {
        (sys.entities.iter())
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>()
    };
    if run.complete {
        super::set_twin(&run, reached);
    }
    let violated = |pred: &dyn Fn(&StateDiag) -> bool| run.diags.iter().any(|d| pred(&d.diag));
    let checks_hold = !violated(&|d| {
        matches!(
            d,
            StateDiag::ConstraintViolated { .. }
                | StateDiag::AfterAssertViolated { .. }
                | StateDiag::LiftFault { .. }
        )
    });
    // A cone of entity targets keeps its edge list, which the findings read.
    let explicit: Vec<_> = (verdicts.entities.iter())
        .map(|(_, local, _)| sys.state_model_findings(*local, &run.graph()))
        .collect();
    let findings = |i: usize| &explicit[i];
    for &(reader, subject, found) in &verdicts.found {
        let explicit = match (reader, subject) {
            (Reader::Invariant, _) => {
                violated(&|d| matches!(d, StateDiag::ConstraintViolated { .. }))
            }
            (Reader::After, _) => violated(&|d| matches!(d, StateDiag::AfterAssertViolated { .. })),
            // A rule that is violated has no vacuity, explicitly; the reader reads it apart.
            (Reader::Vacuity, _) if !checks_hold => continue,
            (Reader::Vacuity, Some(k)) => whole.vacuity(targets[k], &run).is_some(),
            (Reader::Witness, Some(i)) => {
                (findings(i).witnesses.iter()).any(|w| matches!(w.witness, Witness::Missing(_)))
            }
            (Reader::Runs, Some(i)) => findings(i)
                .runs
                .iter()
                .any(|a| matches!(a.runs, Runs::Never(_))),
            (Reader::Arm, Some(i)) => findings(i)
                .arms
                .iter()
                .any(|a| matches!(a.taken, Taken::Never(_))),
            (Reader::Deadlock, Some(i)) => {
                (findings(i).deadlocks.iter()).any(|d| matches!(d.progress, Progress::Stuck { .. }))
            }
            (_, None) => unreachable!("an entity's or a target's reader names it"),
        };
        assert!(
            found == explicit,
            "shadow: symbolic::decide: the {} reader on the cone over {:?} ({subject:?}) found {}, explicit BFS {}",
            reader.name(),
            names(),
            if found { "a finding" } else { "none" },
            if explicit { "one" } else { "none" },
        );
    }
    // A cone the readers decide: each entity's findings are explicit BFS's, but for the index
    // of each witness, which nothing reads.
    if verdicts.first().is_none() && !verdicts.wide {
        type Seen = (
            crate::lifecycle::types::VarId,
            crate::lifecycle::types::Value,
            bool,
        );
        let at = |w: &[ValueWitness]| -> Vec<Seen> {
            (w.iter())
                .map(|x| (x.var, x.value, matches!(x.witness, Witness::At(_))))
                .collect()
        };
        for (i, (_, local, r)) in verdicts.entities.iter().enumerate() {
            let f = findings(i);
            assert!(
                r.witnesses.as_deref().map(at) == Some(at(&f.witnesses))
                    && r.runs.as_ref() == Some(&f.runs)
                    && r.arms.as_ref() == Some(&f.arms)
                    && r.deadlocks.as_ref() == Some(&f.deadlocks),
                "shadow: symbolic::decide: the findings of the cone over {:?} on its entity {local:?} are not explicit BFS's",
                names(),
            );
        }
    }
    crate::shadow::compared(crate::shadow::Twin::SymbolicReaders);
    if sys.reduction().is_some() {
        crate::shadow::compared(crate::shadow::Twin::SymbolicReducedReaders);
    }
}
