//! What `states`, `check`, and the generator gates read: the system at `Bounds::STATES`, each
//! entity view and each constraint verdict computed on its own target cone.

use std::fmt;

use super::cone::Target;
use super::diag::{Diag, Severity, StateDiag};
use super::explore::{Caps, ClassCut};
use super::select::{NotChecked, Scope, Selection};
use super::targets::Undecided;
use super::types::{Ints, Site};
use super::view::EntityStateResult;
use super::{Bounds, TransitionSystem};
use crate::model::{EntityKey, SemanticModel};

impl Caps {
    /// For BFS at `Bounds::VERIFY`: 2^23 states per cone. `verify` itself sets no state cap
    /// unless `--max-states` is given; the memory limit stops a run. A cone past it leaves its state-model
    /// findings undecided; `engine_equivalence`'s `VERIFY_FALLBACK` names the sample cones
    /// over 300,000 states there.
    pub const VERIFY: Caps = Caps::new(256, 1 << 23);
}

/// The one bounds line every command prints: `check` and `states` on stderr, `verify` on
/// stdout. A result holds within these bounds and says nothing outside them; under a scope
/// it holds only within the scope, which a second line states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundsLine {
    pub bounds: Bounds,
    /// The numbers explored: `0..=int_max` and the constants of the model.
    pub ints: Ints,
    /// BFS caps; `None` when the command runs no BFS.
    pub caps: Option<Caps>,
    /// Also name the TLA+ constants the bounds map to.
    pub tla: bool,
    /// The `scope:` line (`Scope::line`); `None` for a whole run.
    pub scope: Option<String>,
}

impl BoundsLine {
    /// What `states`, `check`, and the generators run at.
    pub fn states(caps: Caps) -> Self {
        BoundsLine {
            bounds: Bounds::STATES,
            ints: Ints::up_to(Bounds::STATES.int_max),
            caps: Some(caps),
            tla: false,
            scope: None,
        }
    }

    /// What `verify` runs at: TLC has no state cap; `caps` bound the BFS of the entity cones.
    pub fn verify(bounds: Bounds, caps: Option<Caps>) -> Self {
        BoundsLine {
            ints: Ints::up_to(bounds.int_max),
            bounds,
            caps,
            tla: true,
            scope: None,
        }
    }

    /// Names the numbers a run of `model` explores.
    pub fn of(self, model: &SemanticModel) -> Self {
        let ints = TransitionSystem::numbers_of(model, self.bounds.int_max);
        BoundsLine { ints, ..self }
    }

    pub fn with_scope(self, scope: Option<String>) -> Self {
        BoundsLine { scope, ..self }
    }

    /// The final line of a run with no error: `OK: no errors within ...`, with `in the
    /// selected scope` when a scope is set.
    pub fn ok(&self) -> String {
        let scoped = if self.scope.is_some() {
            " in the selected scope,"
        } else {
            ""
        };
        format!(
            "OK: no errors{scoped} within {}",
            Within(&self.bounds, &self.ints)
        )
    }

    /// The final line of a run with an error: `FAIL: 3 errors, 5 warnings within ...`, with
    /// `in the selected scope` when a scope is set.
    pub fn fail(&self, errors: usize, warnings: usize) -> String {
        let scoped = if self.scope.is_some() {
            " in the selected scope,"
        } else {
            ""
        };
        format!(
            "FAIL: {}{scoped} within {}",
            FindingTally { errors, warnings },
            Within(&self.bounds, &self.ints)
        )
    }
}

/// `3 errors, 1 warning`: what a failed run ends with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindingTally {
    pub errors: usize,
    pub warnings: usize,
}

impl FindingTally {
    /// Counts an error or a warning; an info finding is neither.
    pub fn count(&mut self, severity: Severity) {
        match severity {
            Severity::Error => self.errors += 1,
            Severity::Warning => self.warnings += 1,
            Severity::Info => {}
        }
    }
}

impl fmt::Display for FindingTally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        write!(
            f,
            "{} error{}, {} warning{}",
            self.errors,
            plural(self.errors),
            self.warnings,
            plural(self.warnings)
        )
    }
}

struct Within<'a>(&'a Bounds, &'a Ints);

impl fmt::Display for Within<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.0.instances.get();
        let s = if n == 1 { "" } else { "s" };
        write!(
            f,
            "{n} instance{s} per entity{}, Int {}",
            self.0.per_entity_note(),
            self.1
        )
    }
}

impl fmt::Display for BoundsLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bounds: {}", Within(&self.bounds, &self.ints))?;
        if self.tla {
            write!(
                f,
                " (TLA+ InstanceCount={}, IntRange={})",
                self.bounds.instances, self.ints
            )?;
        }
        if let Some(caps) = self.caps {
            let bfs = if self.tla { "BFS " } else { "" };
            match (caps.states, caps.memory) {
                (usize::MAX, Some(pool)) if !pool.is_unlimited() => {
                    write!(f, "; no state cap per {bfs}cone, memory {}", pool.limit())?
                }
                (usize::MAX, _) => write!(f, "; no state cap per {bfs}cone")?,
                (states, _) => write!(f, "; {states} states per {bfs}cone")?,
            }
        }
        write!(f, "; entities a check does not read are unbounded")?;
        if let Some(scope) = &self.scope {
            write!(f, "\n{scope}")?;
        }
        Ok(())
    }
}

pub struct StatesReport {
    pub bounds: Bounds,
    pub caps: Caps,
    pub scope: Scope,
    /// The targets the scope answered; `views` holds the selected entities only.
    pub selection: Selection,
    /// Sorted by entity id; each carries the diagnostics that name its entity.
    pub views: Vec<EntityStateResult>,
    /// Every diagnostic of the build and the cone runs' verdicts.
    pub diags: Vec<Diag>,
    /// States of state models the run did not decide.
    pub undecided: Vec<Undecided>,
}

impl StatesReport {
    /// The bounds and the scope the views were derived under.
    pub fn bounds_line(&self, model: &SemanticModel) -> BoundsLine {
        BoundsLine {
            bounds: self.bounds.clone(),
            caps: Some(self.caps),
            tla: false,
            ints: TransitionSystem::numbers_of(model, self.bounds.int_max),
            scope: self.scope.line(model, &self.selection),
        }
    }

    /// What the scope left out and what the run did not decide.
    pub fn not_checked<'a>(
        &'a self,
        ts: &'a TransitionSystem,
        model: &'a SemanticModel,
    ) -> NotChecked<'a> {
        NotChecked {
            ts,
            model,
            scope: &self.scope,
            selection: &self.selection,
            undecided: &self.undecided,
            temporal: 0,
        }
    }

    /// Whether no cap, limit, or deadline stopped a run the report reads, so a later run on the
    /// same model reports the same.
    pub fn complete(&self) -> bool {
        let on_views = self.views.iter().flat_map(|v| &v.diagnostics);
        let mut diags = on_views.chain(self.diags.iter().map(|d| &d.diag));
        self.undecided.is_empty() && diags.all(|d| d.stopped_why().is_none())
    }

    /// Any Error diagnostic, on a view or naming no entity.
    pub fn has_errors(&self) -> bool {
        super::has_errors(&self.diags)
            || self
                .views
                .iter()
                .flat_map(|v| &v.diagnostics)
                .any(|d| d.severity() == Severity::Error)
    }

    /// Diagnostics that name no entity, so no view reports them.
    pub fn unattributed(&self) -> impl Iterator<Item = &StateDiag> {
        self.diags
            .iter()
            .filter(|d| d.entities.is_empty())
            .map(|d| &d.diag)
    }

    /// Under `--entity`, the errors and never-run use cases that name only entities whose
    /// views the scope leaves out, with those entities' ids. A selected cone reads them, so
    /// they count; no view prints them.
    pub fn outside_views<'a>(
        &'a self,
        model: &'a SemanticModel,
    ) -> impl Iterator<Item = (Vec<&'a str>, &'a StateDiag)> + 'a {
        let viewed = move |k: &EntityKey| {
            let id = &model.entities[*k].id;
            self.views.iter().any(|v| v.entity_id == *id)
        };
        self.diags
            .iter()
            .filter(move |d| {
                !d.entities.is_empty()
                    && !d.entities.iter().any(viewed)
                    && (d.diag.severity() == Severity::Error
                        || matches!(d.diag, StateDiag::NeverRuns { .. }))
            })
            .map(move |d| {
                let ids = d
                    .entities
                    .iter()
                    .map(|k| model.entities[*k].id.as_str())
                    .collect();
                (ids, &d.diag)
            })
    }
}

/// Builds the system for `scope` at `Bounds::STATES` and explores each selected target's
/// cone. A `--buc` that drops use cases leaves the progress findings undecided; `--entity`
/// does not, because each selected cone is exact.
pub fn derive_states(model: &SemanticModel, scope: &Scope, caps: Caps) -> StatesReport {
    derive_states_built(model, scope, Bounds::STATES, caps, Rows::Listed).0
}

/// Whether a derivation lists the rows each entity can hold. Listing them runs each entity's
/// whole cone explicitly; without them it is decided as `verify` decides it, reduced and on the
/// symbolic engine's set where that decides it, with the same findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// Each view has its rows (`states`). Where the pattern cap ends a list, the findings are
    /// those of `Unread`.
    Listed,
    /// No view has them (`check` and the generators).
    Unread,
}

/// What a `check` run explores: the size of the system, and where the search stops.
#[derive(Clone, Debug)]
pub struct CheckRun {
    pub bounds: Bounds,
    pub caps: Caps,
}

impl CheckRun {
    /// `check` with no flag and no `[check]` in `rdra.toml`.
    pub const DEFAULT: CheckRun = CheckRun {
        bounds: Bounds::STATES,
        caps: Caps::for_instances(1),
    };

    /// What the states of the whole model show, with no rows listed.
    pub fn derive(&self, model: &SemanticModel) -> StatesReport {
        derive_states_built(
            model,
            &Scope::ALL,
            self.bounds.clone(),
            self.caps,
            Rows::Unread,
        )
        .0
    }
}

/// `derive_states` at `bounds`, and the system it explored, which names what the scope left out.
pub fn derive_states_built(
    model: &SemanticModel,
    scope: &Scope,
    bounds: Bounds,
    caps: Caps,
    rows: Rows,
) -> (StatesReport, TransitionSystem) {
    let checked = derive_states_checked(model, scope, bounds, caps, rows);
    (checked.report, checked.ts)
}

/// What a run decided about one invariant or `after(..).assert`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    /// Its cone ran to the end and no reached state breaks it.
    Holds,
    /// The report holds its counterexample.
    Violated,
    /// Its cone stopped at a cap, the memory limit, or the deadline before it found a
    /// counterexample.
    Undecided,
}

/// The outcome of one invariant or assert, at the site the rule was declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckVerdict {
    /// The name a violation is reported under.
    pub name: String,
    pub site: Site,
    pub outcome: CheckOutcome,
}

/// [`derive_states_built`], with the outcome of each invariant and assert the scope selects,
/// in the order the selection lists them.
pub struct Checked {
    pub report: StatesReport,
    pub ts: TransitionSystem,
    pub checks: Vec<CheckVerdict>,
}

/// [`derive_states_built`] and the outcome of each check it explored: what the language
/// server shows on each rule (#214).
pub fn derive_states_checked(
    model: &SemanticModel,
    scope: &Scope,
    bounds: Bounds,
    caps: Caps,
    rows: Rows,
) -> Checked {
    let built = TransitionSystem::build(model, bounds.clone(), scope);
    let reads = caps.with_held();
    let targets = &built.selection.targets;
    // A list of rows a cap cut says nothing of the model: it is then decided as without one.
    let listing = (rows == Rows::Listed).then(|| built.ts.explore_targets(targets, reads));
    // With no rows to list, a number stands for its class (claim A31).
    let on_classes = reads.without_views().with_class_cut(ClassCut::Numbers);
    let decide = || (built.ts).explore_targets_reduced(targets, on_classes);
    let mut decided = match &listing {
        Some(listing) if !listing.rows_cut() => None,
        _ => Some(decide()),
    };
    let mut listing = listing;
    let run = (decided.as_mut().or(listing.as_mut())).expect("listed or decided");
    if !scope.bucs.is_empty() {
        run.defer_progress();
    }
    let run = (decided.as_ref().or(listing.as_ref())).expect("listed or decided");
    let views = run.entity_views(&built.ts, model, &built.diags, listing.as_ref());
    let mut diags = built.diags;
    for d in run.verdicts() {
        if !diags.contains(d) {
            diags.push(d.clone());
        }
    }
    // BFS evaluates no temporal formula, but it can say that one holds vacuously. A scope
    // drops use cases or cones a property may need, so only the whole model is asked.
    let mut undecided = run.undecided().to_vec();
    if scope.is_whole() {
        let (vacuous, open) = built
            .ts
            .vacuous_properties(caps.with_class_cut(ClassCut::Numbers));
        diags.extend(vacuous);
        undecided.extend(open);
    }
    let checks = run
        .targets
        .iter()
        .filter_map(|&(target, at)| {
            let (name, site) = match target {
                Target::Invariant(i) => {
                    let inv = &built.ts.invariants()[i];
                    (&inv.name, &inv.site)
                }
                Target::AfterAssert(i) => {
                    let a = &built.ts.after_asserts()[i];
                    (&a.name, &a.site)
                }
                Target::Entity(_) | Target::Reach(_) => return None,
            };
            let outcome = if diags.iter().any(|d| built.ts.reports(target, &d.diag)) {
                CheckOutcome::Violated
            } else if run.cones[at].run.complete {
                CheckOutcome::Holds
            } else {
                CheckOutcome::Undecided
            };
            Some(CheckVerdict {
                name: name.clone(),
                site: site.clone(),
                outcome,
            })
        })
        .collect();
    let held = (run.targets.iter()).filter(|(target, at)| {
        run.cones[*at].run.complete && !diags.iter().any(|d| built.ts.reports(*target, &d.diag))
    });
    let at_bound: Vec<Diag> = held
        .filter_map(|(target, _)| built.ts.held_at_bound(*target))
        .collect();
    diags.extend(at_bound);
    let report = StatesReport {
        bounds,
        caps,
        scope: scope.clone(),
        selection: built.selection,
        views,
        diags,
        undecided,
    };
    Checked {
        report,
        ts: built.ts,
        checks,
    }
}
