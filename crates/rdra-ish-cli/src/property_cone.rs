//! A temporal property checked on its cone (`TransitionSystem::property_cone`), and what the
//! cone's TLC runs decide.
//!
//! The cone keeps what the property reads and each action of its `.fair` use cases whole, so
//! weak fairness on those actions restricted to the cone is weak fairness on them in the whole
//! model, and every other action outside the cone stutters for it. The whole model's
//! `WF_vars(Next)` does not restrict to the cone: a step outside the cone satisfies it. So an
//! `eventually` or `leads_to` property takes up to two runs on the cone:
//!
//! - `Plain` has no `WF_vars(Next)`, only the property's own `Fair_P`. Every fair behavior of
//!   the whole model projects to a behavior it admits, so its `ok` is the whole model's.
//! - `WfNext` adds `WF_vars(Next)` on the cone. Its counterexample lifts to the whole model:
//!   a loop keeps stepping, and a stutter has every cone action disabled, which the whole
//!   model's actions outside the cone cannot change. Its `ok` decides only when the cone
//!   holds every var an action writes, so that every step of the whole model changes the
//!   cone; otherwise the property needs the whole model's `WF_vars(Next)`.
//!
//! An `always` property needs the `Plain` run only. A cone that frees an entity's slots
//! (`cone_frees_slots`) or leaves a raised mark out (`cone_leaves_marks`) reaches a superset,
//! so only its `ok` counts: past the bound, or with a use case run without its event, its
//! counterexample may be no behavior of the whole model.
//!
//! The `Plain` run is on the cone reduced by its independent sub-lifecycle
//! (`TransitionSystem::reduced`), which is stuttering equivalent to the cone with respect to
//! what the property and its fair actions read, and `Spec` admits stuttering in that run, so
//! its `ok` is the cone's. A counterexample there is real, but the reduced cone's lasso does
//! not lift step by step, so the `Full` run repeats the `Plain` run on the unreduced cone and
//! the verdict reads from it. The `WfNext` run reads the reduced cone first, with every class
//! that can loop inside itself taken as a place to stop, which keeps its `ok` sound; when that
//! does not decide, it runs on the unreduced cone, where `WF_vars(Next)` keeps its meaning
//! (docs/formal-verification.md, "WF_vars(Next) on a reduced cone").

use rdra_ish_core::lifecycle::{
    Caps, ClassCut, Cone, LiveHolds, LtlKind, QuotientCache, TransitionSystem,
};
use rdra_ish_emit::tla::{PrintMode, TlaBundle};

use crate::export::Modules;
use crate::tlc_output::Outcome;

pub struct PropertyCone {
    /// The cone as a system; `index` is the property's index in it.
    pub system: TransitionSystem,
    pub index: usize,
    /// Its choices were cut to value classes (`Caps::class_cut`), so its states and those of
    /// `reduced` are fewer than the cone's own.
    pub lumped: bool,
    /// The cone reduced for the `Plain` run, and the property's index in it; `system` and
    /// `index` again when nothing reduces.
    pub reduced: TransitionSystem,
    pub reduced_index: usize,
    /// The symbolic engine showed that the property holds on `reduced`, under `under`'s caps:
    /// the `Plain` run's answer.
    pub holds: Option<LiveHolds>,
    pub kind: LtlKind,
    /// Why a counterexample of the cone may be no behavior of the whole model, when it may:
    /// an action of the cone creates an entity the cone does not count (`Why::FreesSlots`),
    /// or reads a raised mark the cone leaves out (`Why::LeavesMarks`).
    pub inexact: Option<Why>,
    /// The cone holds every var an action writes, so every step of the whole model changes
    /// the cone and `WF_vars(Next)` on the cone is the whole model's.
    pub whole: bool,
}

/// One TLC run on the cone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConeRun {
    /// The property alone, on the reduced cone.
    Plain,
    /// The property alone, on the unreduced cone, after a `Plain` counterexample.
    Full,
    WfNext,
}

/// What the cone's runs so far decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Counterexample,
    /// The cone cannot decide: the whole model must run.
    Undecided(Why),
    ToolError,
}

/// What the `Plain` run alone decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPlain {
    Decided(Verdict),
    /// The `Plain` run found a counterexample the cone cannot vouch for; run `WfNext`.
    NeedsWfNext,
}

/// Why a cone leaves a property undecided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A cone counterexample needs `WF_vars(Next)` of the whole model to rule out.
    WfNext,
    /// The counterexample may create instances past the bound.
    FreesSlots,
    /// The counterexample may run a use case without its event having been raised.
    LeavesMarks,
}

impl Why {
    pub fn as_str(self) -> &'static str {
        match self {
            Why::WfNext => "needs the whole model's WF_vars(Next)",
            Why::FreesSlots => "its counterexample may create instances past the bound",
            Why::LeavesMarks => {
                "its counterexample is a candidate: it may run a use case without its event having been raised"
            }
        }
    }
}

impl PropertyCone {
    pub fn new(ts: &TransitionSystem, i: usize) -> Self {
        Self::under(ts, i, Caps::VERIFY, &QuotientCache::new())
    }

    /// `new`, with the run that reduces the cone under `caps` and the quotient shared
    /// through `quotients`. An `eventually` or `leads_to` takes only the class cut that keeps
    /// every step, since its runs assume weak fairness.
    pub fn under(ts: &TransitionSystem, i: usize, caps: Caps, quotients: &QuotientCache) -> Self {
        let cone = ts.property_cone(i);
        let kind = ts.properties()[i].formula.kind();
        let caps = match caps.class_cut {
            ClassCut::Every if kind.is_liveness() => caps.with_class_cut(ClassCut::KeepingSteps),
            _ => caps,
        };
        let (system, lumped) = ts.cone_on_classes(&cone, caps.class_cut);
        let name = &ts.properties()[i].name;
        let index = system
            .properties()
            .iter()
            .position(|p| p.name == *name)
            .expect("the cone holds what the property reads");
        let inexact = inexact(ts, &cone);
        let whole = ts.cone_keeps_every_write(&cone.vars);
        // A create writes the created entity's existence and a raise its mark, so a cone that
        // holds every write counts every slot and reads every mark, and the `WfNext` run's
        // `ok` needs no caveat.
        debug_assert!(!whole || inexact.is_none());
        let (reduced, holds) = ts.property_cone_for(&cone, i, caps, quotients);
        let reduced_index = reduced
            .properties()
            .iter()
            .position(|p| p.name == *name)
            .expect("the reduced cone keeps the property it is for");
        PropertyCone {
            inexact,
            whole,
            kind,
            system,
            index,
            lumped,
            reduced,
            reduced_index,
            holds,
        }
    }

    /// The `Plain` run is on a reduced cone, so a counterexample there asks for `Full`.
    pub fn is_reduced(&self) -> bool {
        self.reduced.reduction().is_some()
    }

    /// The module of `run`, named `module`.
    pub fn bundle(&self, run: ConeRun, module: &str) -> TlaBundle {
        self.bundle_in(run, &Modules::default(), module)
    }

    /// `bundle`, or its names alone when nothing reads `modules`.
    pub(crate) fn bundle_in(&self, run: ConeRun, modules: &Modules, module: &str) -> TlaBundle {
        match run {
            ConeRun::Plain => modules.print(
                &self.reduced,
                PrintMode::ConeProperty(self.reduced_index),
                module,
            ),
            ConeRun::Full => {
                modules.print(&self.system, PrintMode::ConeProperty(self.index), module)
            }
            ConeRun::WfNext => modules.print(&self.system, PrintMode::Property(self.index), module),
        }
    }

    /// The verdict after the `Plain` run alone, or that the `WfNext` run must answer.
    pub fn after_plain(&self, plain: Outcome) -> AfterPlain {
        after_plain(self.kind, self.inexact, plain)
    }

    /// The verdict after the `Plain` run asked for the `WfNext` run and it ran.
    pub fn after_wf(&self, plain: Outcome, wf_next: Outcome) -> Verdict {
        after_wf(self.inexact, self.whole, plain, wf_next)
    }
}

/// Why a counterexample of `cone`, a cone of `ts`, may be no behavior of the whole model
/// (`PropertyCone::inexact`).
pub fn inexact(ts: &TransitionSystem, cone: &Cone) -> Option<Why> {
    if ts.cone_frees_slots(cone) {
        Some(Why::FreesSlots)
    } else if ts.cone_leaves_marks(cone) {
        Some(Why::LeavesMarks)
    } else {
        None
    }
}

fn counterexample(inexact: Option<Why>) -> Verdict {
    match inexact {
        Some(why) => Verdict::Undecided(why),
        None => Verdict::Counterexample,
    }
}

fn after_plain(kind: LtlKind, inexact: Option<Why>, plain: Outcome) -> AfterPlain {
    match plain {
        Outcome::Ok => AfterPlain::Decided(Verdict::Ok),
        Outcome::ToolError => AfterPlain::Decided(Verdict::ToolError),
        Outcome::Counterexample if !kind.is_liveness() => {
            AfterPlain::Decided(counterexample(inexact))
        }
        Outcome::Counterexample => AfterPlain::NeedsWfNext,
    }
}

/// Only reached for a `plain` counterexample on a property that is not `Always`.
fn after_wf(inexact: Option<Why>, whole: bool, plain: Outcome, wf_next: Outcome) -> Verdict {
    match (plain, wf_next) {
        (Outcome::Ok, _) => Verdict::Ok,
        (Outcome::ToolError, _) | (_, Outcome::ToolError) => Verdict::ToolError,
        (Outcome::Counterexample, Outcome::Counterexample) => counterexample(inexact),
        (Outcome::Counterexample, Outcome::Ok) if whole => Verdict::Ok,
        (Outcome::Counterexample, Outcome::Ok) => Verdict::Undecided(Why::WfNext),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use AfterPlain::{Decided, NeedsWfNext};

    #[test]
    fn a_plain_ok_decides_and_a_counterexample_asks_for_the_wf_run() {
        let plain = |o| after_plain(LtlKind::LeadsTo, None, o);
        let wf = |o| after_wf(None, false, Outcome::Counterexample, o);
        assert_eq!(plain(Outcome::Ok), Decided(Verdict::Ok));
        assert_eq!(plain(Outcome::Counterexample), NeedsWfNext);
        assert_eq!(wf(Outcome::Counterexample), Verdict::Counterexample);
        assert_eq!(wf(Outcome::Ok), Verdict::Undecided(Why::WfNext));
        assert_eq!(plain(Outcome::ToolError), Decided(Verdict::ToolError));
        assert_eq!(wf(Outcome::ToolError), Verdict::ToolError);
    }

    #[test]
    fn the_wf_run_decides_when_the_cone_is_the_whole_model() {
        assert_eq!(
            after_wf(None, true, Outcome::Counterexample, Outcome::Ok),
            Verdict::Ok
        );
    }

    #[test]
    fn always_needs_one_run_and_freed_slots_keep_only_an_ok() {
        assert_eq!(
            after_plain(LtlKind::Always, None, Outcome::Counterexample),
            Decided(Verdict::Counterexample)
        );
        for why in [Why::FreesSlots, Why::LeavesMarks] {
            assert_eq!(
                after_plain(LtlKind::Always, Some(why), Outcome::Ok),
                Decided(Verdict::Ok)
            );
            assert_eq!(
                after_plain(LtlKind::Always, Some(why), Outcome::Counterexample),
                Decided(Verdict::Undecided(why))
            );
            assert_eq!(
                after_wf(
                    Some(why),
                    false,
                    Outcome::Counterexample,
                    Outcome::Counterexample
                ),
                Verdict::Undecided(why)
            );
        }
    }
}
