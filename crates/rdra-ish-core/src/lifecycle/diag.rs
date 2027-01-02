//! Diagnostics of the lifecycle layer: one stream from `build` and `explore`.

use std::fmt;

use super::explore::{Held, MOST_STATES};
use super::lasso::Loop;
use super::short::Short;
use super::targets::UndecidedWhy;
use super::trace::{Inst, Trace};
use super::types::{ActionOrigin, GuardWhy, InvText, LtlKind, ModelRef, ParamRole, Site};
use crate::memory::MemorySize;
use crate::model::{EntityKey, RefAction};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    /// The tag `states` and `check` print: `info`, `warn`, or `error`.
    pub fn as_label(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warn",
            Severity::Error => "error",
        }
    }
}

/// A diagnostic and the entities whose views report it (empty: the whole system).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub entities: Vec<EntityKey>,
    pub diag: StateDiag,
}

/// What a cone that hit its state cap varies in, read off the states it reached.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapGrowth {
    /// Each variable of the cone, most distinct values reached first.
    pub vars: Vec<VarSpread>,
    /// Each use case with the number of reached states it reached first, most first.
    pub usecases: Vec<(String, usize)>,
}

/// One variable of a capped cone: how many of its domain's values the reached states hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarSpread {
    /// `Entity.column`, `Entity._exists`, `Child._owner_Parent`, or `now`.
    pub name: String,
    pub reached: usize,
    pub domain: usize,
    /// `Int 0..N` for an Int column, `clock` for `now`; `None` for any other domain.
    pub range: Option<String>,
}

impl CapGrowth {
    /// How many varying variables and use cases the message names.
    const SHOWN: usize = 8;
}

impl fmt::Display for CapGrowth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let varying: Vec<&VarSpread> = self.vars.iter().filter(|v| v.reached > 1).collect();
        write!(
            f,
            "the cone has {} variables, {} of them vary",
            self.vars.len(),
            varying.len()
        )?;
        if !varying.is_empty() {
            let shown: Vec<String> = varying
                .iter()
                .take(Self::SHOWN)
                .map(|v| {
                    let range = v
                        .range
                        .as_ref()
                        .map_or(String::new(), |r| format!(" ({r})"));
                    format!("{} {}/{}{range}", v.name, v.reached, v.domain)
                })
                .collect();
            let more = varying.len().saturating_sub(Self::SHOWN);
            let more = if more > 0 {
                format!(", and {more} more")
            } else {
                String::new()
            };
            write!(f, " (values reached/domain: {}{more})", shown.join(", "))?;
        }
        if !self.usecases.is_empty() {
            let shown: Vec<String> = self
                .usecases
                .iter()
                .take(Self::SHOWN)
                .map(|(uc, n)| format!("{uc} {n}"))
                .collect();
            write!(f, "; new states first reached by: {}", shown.join(", "))?;
        }
        Ok(())
    }
}

/// Why a check that holds says nothing (`StateDiag::VacuousRule`): a premise of it that no
/// reachable state meets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnmetPremise {
    /// No reachable state has rows of `rows` of which `text` holds. `rows` are the entities
    /// the premise asks rows of, by id: those it reads, or every entity the check ranges
    /// over when it reads none. `text` is the condition as written; empty when the premise
    /// asks only for the rows.
    Rows { rows: Vec<String>, text: String },
    /// An `after(UC).assert`: no run takes the last step of the use case, the one the
    /// assertion follows. A split use case may still run its earlier transactions.
    NeverRuns { usecase: String },
    /// An `after(UC).assert`: the last step of the use case runs, but only ever as a step
    /// that changes nothing (`s' = s`). The assertion is checked on a step that changes the
    /// state (D17, as TLA+'s `[][…]_vars` reads it), so it was never evaluated.
    OnlyStutters { usecase: String },
    /// An `after(UC).assert` over entities no param of the step binds: the step runs, but
    /// never into a state with rows of them.
    NoRowsAfter { usecase: String, rows: Vec<String> },
    /// An `after(UC).assert` on the rows an `.each()` of the use case changes: no run changes
    /// one.
    ChangesNoRow { usecase: String, rows: Vec<String> },
    /// A property that says something only where a condition of it holds: the trigger of a
    /// `leads_to`, what a `stable` keeps, the `.when` of an `unchanged`, the second
    /// condition of a `precedes`. `what` names it; it holds for no rows in any reachable
    /// state.
    Trigger { what: String },
}

/// `a row of X`, `two rows of X`, or `rows of X and Y`.
fn rows_of(rows: &[String]) -> String {
    match rows {
        [one] => format!("a row of {one}"),
        [a, b] if a == b => format!("two rows of {a}"),
        several => format!("rows of {}", several.join(" and ")),
    }
}

impl fmt::Display for UnmetPremise {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnmetPremise::Rows { rows, text } => {
                write!(f, "no reachable state has {}", rows_of(rows))?;
                match text.as_str() {
                    "" => Ok(()),
                    text => write!(f, " with {text}"),
                }
            }
            UnmetPremise::NeverRuns { usecase } => {
                write!(f, "{usecase} never runs to its last step")
            }
            UnmetPremise::OnlyStutters { usecase } => write!(
                f,
                "{usecase} runs its last step only as a step that changes nothing, which the assertion is not checked on"
            ),
            UnmetPremise::NoRowsAfter { usecase, rows } => {
                write!(
                    f,
                    "no run of {usecase} ends in a state with {}",
                    rows_of(rows)
                )
            }
            UnmetPremise::ChangesNoRow { usecase, rows } => {
                write!(f, "no run of {usecase} changes {}", rows_of(rows))
            }
            UnmetPremise::Trigger { what } => {
                write!(f, "its {what} holds in no reachable state")
            }
        }
    }
}

/// Which numbers of a `@range` a run does not explore, as [`StateDiag::RangeNotExplored`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeLeftOut {
    /// None of them is in `0..=max`.
    All,
    /// Those below 0.
    Negative,
    /// Those between a bound that is no integer and the next one.
    Fractions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateDiag {
    /// A declared Enum value no reachable state holds.
    UnreachableEnumVariant { column: String, variant: String },
    /// One use case assigns two values to one column (the last one wins).
    ConflictingEffects {
        usecase: String,
        column: String,
        sites: Vec<Site>,
    },
    /// A use case that does not create the entity `sets` its lifecycle column, which
    /// `transitions` already drives. The `sets` is not applied.
    DoubleModeledEnum {
        column: String,
        usecase: String,
        site: Site,
    },
    /// No use case creates the entity: its slots start present at base.
    NoCreationPath,
    /// A pre-existing child's mandatory key names a parent that some use case creates, so at
    /// the start every child slot belongs to a parent slot that is still absent.
    PreExistingChildOfCreatedParent { parent: String, site: Site },
    /// A pre-existing child that starts linked to the parent slot of its own index (a 1:1
    /// key, or a `1..` range) has a slot count other than its parent's under the bounds
    /// (`--instances`), so the start links no permutation of the parent's slots.
    IdentityStartSlots {
        parent: String,
        child_slots: u8,
        parent_slots: u8,
        site: Site,
    },
    /// A count that needs `n` rows (`.at_least(n, ..)`, `.exactly(n, ..)`) of an entity the
    /// bounds give fewer slots: every state where the rule applies breaks it, and its
    /// counterexample is the bound's, not the model's. With `guard`, `rule` is a condition,
    /// which holds in no state.
    CountAboveBound {
        rule: String,
        guard: bool,
        entity: String,
        n: u8,
        slots: u8,
        site: Site,
    },
    /// A child-side range needs a child per parent, but the parent starts present and the
    /// child absent, so `MinCard_*` fails in the initial state.
    MinCardOfPreExistingParent { child: String, site: Site },
    /// A use case creates the parent of a child-side range `1..*` and no child in the same
    /// transaction group, so the parent it leaves has no child.
    MinCardNeedsCreate {
        usecase: String,
        child: String,
        site: Site,
    },
    /// The list of an entity's rows ends after `listed` of them, at `--max-patterns` or another
    /// cap. What the model is found to do does not rest on the list, so nothing else is cut.
    RowsCut { listed: usize, bound: usize },
    /// A screen's patterns exceeded the pattern cap; its exploration stopped.
    PatternCapReached { cap: usize, bound: usize },
    /// The component's joint state count exceeded the cap; exploration stopped. `growth`
    /// names what the reached states vary in.
    StateCapReached { cap: usize, growth: CapGrowth },
    /// The run's state store reached the memory limit at `states` states; exploration
    /// stopped. `raise` says how to raise the limit; `held` says what the store took.
    MemoryCapReached {
        limit: MemorySize,
        raise: &'static str,
        states: usize,
        growth: CapGrowth,
        held: Held,
    },
    /// The run passed its deadline (`Caps::deadline`) at `states` states; exploration stopped.
    TimeBudgetReached { states: usize },
    /// A reachable state violates a state constraint. Each constraint reports its first
    /// violation, with a shortest trace to it.
    ConstraintViolated {
        name: String,
        text: InvText,
        /// The rule's `.label("...")`, when it has one.
        label: Option<String>,
        pattern_desc: String,
        site: Site,
        trace: Trace,
    },
    /// A check that holds and says nothing, because no reachable state meets one of its
    /// premises. A state rule (`Invariant::premises`): no state has the rows it ranges over,
    /// the guards of its `.when` never hold, or one condition of a `forbidden` of several is
    /// one no row meets. An `after` assertion: its use case never runs. A temporal property:
    /// no row it ranges over exists, or the trigger of its `leads_to` never holds.
    VacuousRule {
        /// The name of the rule, the assertion, or the property.
        name: String,
        /// The check's `.label("...")`, when it has one.
        label: Option<String>,
        /// The premises no reachable state meets.
        unmet: Vec<UnmetPremise>,
        /// The run had one instance per entity: a state that needs a second row of some
        /// entity is not reached there, so the premise may be met at two.
        one_instance: bool,
        site: Site,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// A check that holds on a run that lacks a number which may break it.
    HeldAtBound {
        /// The name of the rule, the assertion, or the property.
        name: String,
        /// The check's `.label("...")`, when it has one.
        label: Option<String>,
        site: Site,
        short: Short,
    },
    /// A step of the anchor use case ends in a state that fails its `after(..).assert`. Each
    /// assert reports its first violation, with a shortest trace ending in that step.
    AfterAssertViolated {
        /// `AfterAssert_<anchor>_<i>`, the property name TLC reports.
        name: String,
        anchor: String,
        requireds: String,
        /// The rule's `.label("...")`, when it has one.
        label: Option<String>,
        actual: String,
        site: Site,
        trace: Trace,
    },
    /// A run of a reduced cone found a violation of the invariant or assertion `name`, but the
    /// trace lifted to the cone does not certify itself: `fault` says why, as it does for a
    /// liveness lasso (`LassoFault::Satisfies`: the lifted last state does not violate the
    /// check). The reduction or its lift is at fault, never the model, and the check is not
    /// decided on this cone (claim N16 of docs/theory/claims.md).
    LiftFault {
        name: String,
        site: Site,
        fault: crate::lifecycle::LassoFault,
    },
    /// The trace of the finding `name` (a deadlock, a `can_reach` failure, a view's witness)
    /// does not replay through the step relation or its lift to the cone fails: the finding
    /// is not reported, and the run is a tool error (claim N16). It goes on the finding's entity.
    TraceFault {
        name: String,
        fault: crate::lifecycle::LassoFault,
    },
    /// A temporal property fails on the infinite behavior of a lasso, `trace` then `lasso`,
    /// or on the finite `trace` of a form `LtlKind::is_explored` names. A replayed TLC
    /// counterexample builds it, and so does `ComponentRun::decide_property`.
    PropertyViolated {
        /// The property's name, which is the PROPERTY TLC checks.
        name: String,
        kind: LtlKind,
        /// The instance of each binder the formula fails for, outermost first.
        instance: Vec<Inst>,
        /// The state that shows it, 0 for the start and k for the state after step k: where
        /// `always` is false, where the instance is present (and the `leads_to` trigger
        /// holds) and the goal never holds from then on, where the step that breaks
        /// `stable` or `unchanged` ends, or where `precedes`' second condition holds first
        /// without the first.
        witness: usize,
        /// `None` for a form `LtlKind::is_explored` names, which a finite trace violates.
        lasso: Option<Loop>,
        site: Site,
        trace: Trace,
    },
    /// A `can_reach` property fails: from the last state of `trace`, a shortest path to such
    /// a state, no path on which the instance stays present reaches the goal.
    GoalUnreachable {
        /// The property's name.
        name: String,
        /// The instance of each binder, outermost first.
        instance: Vec<Inst>,
        /// What the goal reads of the instance in the states it can still reach from there,
        /// one line per distinct reading.
        confined: Vec<String>,
        /// How many states it can still reach, the last state of the trace included.
        states: usize,
        site: Site,
        trace: Trace,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// A state of a state model (a `transitions` endpoint, or a value a creating use case
    /// sets) that no reachable state holds.
    NoWitness {
        entity: String,
        column: String,
        value: String,
        /// The transition arms and creations that would enter it.
        into: Vec<Entry>,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// An action (a use case, or one transaction group of a split one) that labels no edge of
    /// any cone that keeps it: in no reachable state can it run.
    NeverRuns {
        action: String,
        origin: ActionOrigin,
        /// The use case declaration.
        site: Site,
        why: Blocked,
        /// `(child, parent)` entity ids: instances the action creates under an `.optional()`
        /// key to a parent it does not write, so they are created unlinked. Set only when `why`
        /// is `Blocked::Guards`.
        unlinked: Vec<(String, String)>,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// A `transitions(..).when(Cond)` arm whose use case runs and whose `from` state is
    /// reached, but which no edge of any cone that keeps it takes: its guard never holds where
    /// the use case could take it.
    ArmNeverTaken {
        action: String,
        column: String,
        from: String,
        to: String,
        /// The ids of the arm's `.when` conditions.
        conditions: Vec<String>,
        /// The `transitions` declaration.
        site: Site,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// A `chooses(.., value).when(Cond)` value whose use case runs, but which no edge of any
    /// cone that keeps it picks: its guard never holds where the use case runs.
    ValueNeverChosen {
        action: String,
        /// `Entity.column`.
        column: String,
        value: String,
        /// The ids of the value's `.when` conditions.
        conditions: Vec<String>,
        /// The `chooses` line.
        site: Site,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// A present instance at a state of a state model that has a way out, from which no path
    /// moves it: no edge ever changes the column or deletes it. Reported once per value, at
    /// the first error (or first warning if there is no error), with a shortest trace to it.
    Deadlock {
        entity: String,
        column: String,
        value: String,
        /// The stuck instance in the trace's last state.
        at: Inst,
        /// Each way out of the state, and what keeps it from moving the instance.
        exits: Vec<Exit>,
        trace: Trace,
        /// What the run cannot count up to, which may be why.
        short: Option<Short>,
    },
    /// `after(UC).assert` names a use case that changes nothing.
    AssertOnInertUseCase { anchor: String, site: Site },
    /// `property ... .fair(UC)` names a use case that changes nothing, so its fairness
    /// constrains no step.
    FairOnInertUseCase {
        property: String,
        usecase: String,
        site: Site,
    },
    /// An `eventually` / `leads_to` goal that a deleted row's base values satisfy, on an entity
    /// some use case deletes: deleting the row meets the goal. A hint: that is the documented
    /// reading, and `.present()` asks the goal for a present row instead.
    GoalMetByDelete {
        property: String,
        entity: String,
        site: Site,
    },
    /// An Int literal outside the bounded domain `min..=max`: in a rule, or a numeric `@default`
    /// (its site a `ModelRef::Column`). The domain is the Int range, or the numbers the
    /// arithmetic `@derived` column it is compared with can be.
    IntLiteralOutOfBounds {
        value: i64,
        min: i64,
        max: i64,
        site: Site,
    },
    /// A column with more than the 256 values a state cell holds: a nullable Int at
    /// `--int-range-max 255` (null and `0..=255`), a nullable Enum of 256 values, or an Enum of
    /// 257. Its top values would wrap onto its first ones, null for a nullable column. `int`
    /// says the count comes from the Int range.
    DomainTooLarge {
        column: String,
        values: usize,
        int: bool,
        site: Site,
    },
    /// A state of the system packs into more than the `most` bits a packed state addresses:
    /// each cell's bit offset is a `u32` (`explore/packing.rs`), and past it two cells would
    /// share bits (claim N2). The width-of-a-state member of `DomainTooLarge`'s family.
    StateTooWide { bits: u64, most: u64 },
    /// A cross-entity constraint whose entities no relate path binds.
    UnbindableScope {
        constraint: String,
        reason: String,
        site: Site,
    },
    /// A `.has`/`.none`, a `holds` body, or a copy joins two entities that several keys
    /// join, and no `.role(role)` names one. The analysis reports the same for `.along`.
    AmbiguousOwnerLink {
        /// The statement, such as `.none(...)` or `holds(Cond, ...)`.
        statement: String,
        a: String,
        b: String,
        roles: String,
        /// The statement with the `.role(role)` that picks the first candidate.
        rewrite: String,
        site: Site,
    },
    /// `sets(UC, E.col == E.col + k)` on a row the use case creates, which has no value
    /// before the step to add to.
    OffsetOnCreatedRow {
        usecase: String,
        column: String,
        site: Site,
    },
    /// A use case creates a row and gives a column no value, and the 0 a run starts it at is
    /// outside the column's `@range`.
    StartOutsideRange {
        usecase: String,
        column: String,
        range: String,
        site: Site,
    },
    /// `@range` of a column a run holds, with numbers the run does not explore.
    RangeNotExplored {
        column: String,
        range: String,
        max: u8,
        left_out: RangeLeftOut,
        site: Site,
    },
    /// The clock ends before the longest length of time the model adds to a date has passed.
    ClockTooShort {
        /// The length, `days(90)`, and the marks it takes.
        length: String,
        marks: i64,
        max: u8,
        site: Site,
    },
    /// `sets(UC, E.column == E.column + days(7))` where the marks keep only the order of the
    /// model's lengths of time, so a date moved twice may pass one it does not pass in reality.
    MovedDateOrderOnly {
        /// `None` for a `@derived` column, which moves the date it reads.
        usecase: Option<String>,
        column: String,
        /// The marks of each length (`ClockMarks::text`).
        marks: String,
        site: Site,
    },
    /// `sets(UC, E.column == F.source)` where the step binds no one row of `F` to read.
    UnboundCopySource {
        usecase: String,
        column: String,
        source: String,
        reason: String,
        site: Site,
    },
    /// `applies_to(Cond, UC)` with a `holds` body, where the guard has nothing to read.
    UnbindableCondition {
        condition: String,
        usecase: String,
        reason: String,
        site: Site,
    },
    /// A use case drives a comparison to one truth while its own Int literals give the other.
    ContradictoryDrivenComparison {
        usecase: String,
        proposition: String,
        driven: bool,
        sites: Vec<Site>,
    },
    /// A constraint or a condition guard reads a column that no action writes.
    UnwrittenConstrainedVar {
        column: String,
        /// The entity, when the column is its primary key: the condition is then likely about
        /// the row, which a bare entity in `holds` reads.
        row: Option<String>,
        site: Site,
    },
    /// A comparison the bounded domains cannot evaluate (non-numeric operands).
    UnsupportedComparison {
        comparison: String,
        reason: String,
        site: Site,
    },
    /// A `.lemma()` rule reads a mark the lifecycle has no var for: `in_run` of a use case
    /// that is not split or of an entity no step before the last writes, a step past the
    /// last, or `raised` of an event the row has no latch for.
    NoSuchMark {
        mark: String,
        reason: String,
        site: Site,
    },
    /// A lifecycle construct reads an arithmetic `@derived` column whose value the lifecycle
    /// cannot work out from what it holds.
    DerivedColumnRead {
        column: String,
        reason: String,
        site: Site,
    },
    /// A `holds` body applied to a use case compares an entity that no key joins to a row the
    /// use case binds, so the guard holds when any row of it anywhere satisfies the body.
    UnjoinedGuardRead {
        condition: String,
        usecase: String,
        entity: String,
        /// How to join it: the `.along(..)` a key path gives, or writing the entity.
        fix: String,
        site: Site,
    },
    /// A use case writes rows of `a` and `b` that no row it writes or binds joins, though a
    /// key path through `path` relates them, so one run may write an `a` and a `b` that belong
    /// to different rows of the entities between.
    UnjoinedWrite {
        usecase: String,
        a: String,
        b: String,
        /// The entities of the shortest key path from `a` to `b`, ends included.
        path: Vec<String>,
        site: Site,
    },
    /// A `creates(UC, E).many()` whose rows no step can add (`build/many.rs`).
    UnsupportedMany {
        usecase: String,
        entity: String,
        why: String,
        site: Site,
    },
    /// An `updates(UC, E).each(Parent)` that one step cannot do (`build/each.rs`).
    UnsupportedEach {
        usecase: String,
        entity: String,
        parent: String,
        why: String,
        site: Site,
    },
    /// An `updates(UC, E).role(role)` whose row one step cannot write (`build/roles.rs`).
    UnsupportedRole {
        usecase: String,
        entity: String,
        role: String,
        why: String,
        site: Site,
    },
    /// An `after(UC).assert` atom reads an entity no step of the use case's run binds and no
    /// `.along` path of its guards reaches, so it is read on every present row.
    UnboundAfterRead {
        anchor: String,
        entity: String,
        site: Site,
    },
    /// An `after(UC).assert` atom reads an entity no step of the use case's run binds, and
    /// the `.along` paths of two of its guards reach it along different keys, so no one row
    /// is the one the guard joins.
    AmbiguousAfterRead {
        anchor: String,
        entity: String,
        /// Each path, `Cond: A -> B -> E`, from the row the step binds.
        paths: Vec<String>,
        site: Site,
    },
    /// The use cases that raise an event bind no entity in common, so the event has no row to
    /// be raised on: the use case it triggers runs as if the event were free.
    UnanchoredTrigger {
        event: String,
        usecase: String,
        raisers: Vec<String>,
        site: Site,
    },
    /// The use case a tracked event triggers binds no row of the event's entity and no key
    /// joins its rows to one, so any row the event was raised on lets it run.
    UnjoinedTrigger {
        event: String,
        usecase: String,
        entity: String,
        site: Site,
    },
    /// `triggers(Ev, UC).counted(k)` has no counter: the event is free, the use case writes
    /// nothing or also starts freely, the raisers share no row, the use case raises the event
    /// itself, or a raiser binds the event's entity twice (docs/design/counted-events.md).
    UncountedTrigger {
        event: String,
        usecase: String,
        why: String,
        site: Site,
    },
    /// A use case several tracked events trigger never runs after one of them, while it runs
    /// after another.
    TriggerNeverRuns {
        usecase: String,
        event: String,
        site: Site,
    },
    /// A use case deletes the parent of a key with `.on_delete(cascade)`, which the lifecycle
    /// does not read: the children stay, and every rule still sees them.
    DeleteLeavesChildren {
        usecase: String,
        parent: String,
        child: String,
        site: Site,
    },
    /// A use case deletes the parent of a key with `.on_delete(set_null)` or
    /// `.on_delete(set_default)`, which the lifecycle does not run: the children keep naming
    /// the deleted row, where the database would clear or reset their key.
    DeleteLeavesChildKeys {
        usecase: String,
        parent: String,
        child: String,
        action: RefAction,
        site: Site,
    },
    /// A `holds` body applied to a split use case, which its first transaction group carries,
    /// compares an entity that only a later group creates, so it reads rows that are not the
    /// run's.
    GuardReadsLaterStep {
        condition: String,
        usecase: String,
        entity: String,
        /// The 1-based transaction group that creates the entity.
        step: usize,
        /// The APIs through which that group creates the entity.
        apis: Vec<String>,
        site: Site,
    },
    /// A use case `sets` a column that a comparison another use case `drives` reads, and does
    /// not drive the comparison itself, so the comparison keeps its last driven truth.
    DrivenComparisonColumnWritten {
        usecase: String,
        column: String,
        proposition: String,
        drivers: Vec<String>,
        sites: Vec<Site>,
    },
    /// `@default` on a variation column, whose start value is any value of the variation.
    DefaultOnVariationIgnored {
        column: String,
        value: String,
        /// Some use case creates the entity, so a creation can set the column.
        created: bool,
        site: Site,
    },
}

/// `「label」: ` for a labelled rule, so a violation names the rule in the author's words.
/// Where the source of a diagnostic is (`StateDiag::place`).
enum Place<'a> {
    /// The first of these sites that has a span.
    Sites(&'a [Site]),
    /// The declaration of the entity whose state model holds the state.
    StateOf(&'a str),
    /// None of its own: the entity whose view reports it.
    ItsEntity,
}

pub fn label_prefix(label: &Option<String>) -> String {
    label
        .as_ref()
        .map_or_else(String::new, |label| format!("「{label}」: "))
}

/// `raw` with each character outside `[A-Za-z0-9_]` as `_`.
fn ident(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

impl StateDiag {
    /// The `name` of a `NoWitness` of `entity.column = value`.
    pub fn witness_name(entity: &str, column: &str, value: &str) -> String {
        ident(&format!("Witness_{entity}_{column}_{value}"))
    }

    /// The `name` of a `Deadlock` at `entity.column = value`.
    pub fn deadlock_name(entity: &str, column: &str, value: &str) -> String {
        ident(&format!("Deadlock_{entity}_{column}_{value}"))
    }

    /// The stable name findings print and expectations and engine comparisons match: the
    /// check's own name for a violated invariant or assert, which TLC reports too;
    /// `Witness_<entity>_<column>_<value>`, `Runs_<action>`, `Deadlock_<entity>_<column>_<value>`,
    /// `DerivedColumnRead_<entity>_<column>`; otherwise `<Variant>_<entities>_<key fields>`.
    /// `entities` are the ids the finding is reported under, so one finding on two entity
    /// views keeps two names. Any character outside `[A-Za-z0-9_]` becomes `_`.
    pub fn name(&self, entities: &[&str]) -> String {
        let with = |variant: &str, keys: &[&str]| {
            let mut parts = vec![variant];
            parts.extend_from_slice(entities);
            parts.extend_from_slice(keys);
            parts.join("_")
        };
        let raw = match self {
            StateDiag::ConstraintViolated { name, .. }
            | StateDiag::AfterAssertViolated { name, .. }
            | StateDiag::PropertyViolated { name, .. }
            | StateDiag::GoalUnreachable { name, .. } => name.clone(),
            StateDiag::NoWitness {
                entity,
                column,
                value,
                ..
            } => Self::witness_name(entity, column, value),
            StateDiag::VacuousRule { name, .. } => format!("Vacuous_{name}"),
            StateDiag::HeldAtBound { name, .. } => format!("AtBound_{name}"),
            StateDiag::NeverRuns { action, .. } => format!("Runs_{action}"),
            StateDiag::ArmNeverTaken {
                action, from, to, ..
            } => format!("Arm_{action}_{from}_{to}"),
            StateDiag::ValueNeverChosen {
                action,
                column,
                value,
                ..
            } => format!("Choice_{action}_{column}_{value}"),
            StateDiag::Deadlock {
                entity,
                column,
                value,
                ..
            } => Self::deadlock_name(entity, column, value),
            // The column is already `<entity>.<column>`.
            StateDiag::DerivedColumnRead { column, .. } => format!("DerivedColumnRead_{column}"),
            StateDiag::UnreachableEnumVariant { column, variant } => {
                with("UnreachableEnumVariant", &[column, variant])
            }
            StateDiag::ConflictingEffects {
                usecase, column, ..
            } => with("ConflictingEffects", &[usecase, column]),
            StateDiag::DoubleModeledEnum {
                column, usecase, ..
            } => with("DoubleModeledEnum", &[usecase, column]),
            StateDiag::NoCreationPath => with("NoCreationPath", &[]),
            StateDiag::PreExistingChildOfCreatedParent { parent, .. } => {
                with("PreExistingChildOfCreatedParent", &[parent])
            }
            StateDiag::IdentityStartSlots { parent, .. } => with("IdentityStartSlots", &[parent]),
            StateDiag::CountAboveBound { rule, .. } => with("CountAboveBound", &[rule]),
            StateDiag::MinCardOfPreExistingParent { child, .. } => {
                with("MinCardOfPreExistingParent", &[child])
            }
            StateDiag::MinCardNeedsCreate { usecase, child, .. } => {
                with("MinCardNeedsCreate", &[usecase, child])
            }
            StateDiag::RowsCut { .. } => with("RowsCut", &[]),
            StateDiag::PatternCapReached { .. } => with("PatternCapReached", &[]),
            StateDiag::StateCapReached { .. } => with("StateCapReached", &[]),
            StateDiag::MemoryCapReached { .. } => with("MemoryCapReached", &[]),
            StateDiag::TimeBudgetReached { .. } => with("TimeBudgetReached", &[]),
            StateDiag::LiftFault { name, .. } => with("LiftFault", &[name]),
            StateDiag::TraceFault { name, .. } => with("TraceFault", &[name]),
            StateDiag::AssertOnInertUseCase { anchor, .. } => {
                with("AssertOnInertUseCase", &[anchor])
            }
            StateDiag::FairOnInertUseCase {
                property, usecase, ..
            } => with("FairOnInertUseCase", &[property, usecase]),
            StateDiag::GoalMetByDelete {
                property, entity, ..
            } => with("GoalMetByDelete", &[property, entity]),
            StateDiag::IntLiteralOutOfBounds { value, .. } => {
                with("IntLiteralOutOfBounds", &[&value.to_string()])
            }
            StateDiag::DomainTooLarge { column, .. } => with("DomainTooLarge", &[column]),
            StateDiag::StateTooWide { .. } => with("StateTooWide", &[]),
            StateDiag::UnbindableScope { constraint, .. } => with("UnbindableScope", &[constraint]),
            StateDiag::UnbindableCondition {
                condition, usecase, ..
            } => with("UnbindableCondition", &[condition, usecase]),
            StateDiag::UnboundCopySource {
                usecase, column, ..
            } => with("UnboundCopySource", &[usecase, column]),
            StateDiag::OffsetOnCreatedRow {
                usecase, column, ..
            } => with("OffsetOnCreatedRow", &[usecase, column]),
            StateDiag::StartOutsideRange {
                usecase, column, ..
            } => with("StartOutsideRange", &[usecase, column]),
            StateDiag::RangeNotExplored { column, .. } => with("RangeNotExplored", &[column]),
            StateDiag::ClockTooShort { .. } => with("ClockTooShort", &[]),
            StateDiag::MovedDateOrderOnly {
                usecase, column, ..
            } => match usecase {
                Some(usecase) => with("MovedDateOrderOnly", &[usecase, column]),
                None => with("MovedDateOrderOnly", &[column]),
            },
            StateDiag::AmbiguousOwnerLink { a, b, .. } => with("AmbiguousOwnerLink", &[a, b]),
            StateDiag::ContradictoryDrivenComparison {
                usecase,
                proposition,
                ..
            } => with("ContradictoryDrivenComparison", &[usecase, proposition]),
            StateDiag::UnwrittenConstrainedVar { column, .. } => {
                with("UnwrittenConstrainedVar", &[column])
            }
            StateDiag::UnsupportedComparison { comparison, .. } => {
                with("UnsupportedComparison", &[comparison])
            }
            StateDiag::NoSuchMark { mark, .. } => with("NoSuchMark", &[mark]),
            StateDiag::UnjoinedGuardRead {
                condition, usecase, ..
            } => with("UnjoinedGuardRead", &[condition, usecase]),
            StateDiag::UnjoinedWrite { usecase, a, b, .. } => {
                format!("UnjoinedWrite_{usecase}_{a}_{b}")
            }
            StateDiag::UnsupportedMany {
                usecase, entity, ..
            } => with("UnsupportedMany", &[usecase, entity]),
            StateDiag::UnsupportedEach {
                usecase, entity, ..
            } => with("UnsupportedEach", &[usecase, entity]),
            StateDiag::UnsupportedRole {
                usecase,
                entity,
                role,
                ..
            } => with("UnsupportedRole", &[usecase, entity, role]),
            StateDiag::UnboundAfterRead { anchor, .. } => with("UnboundAfterRead", &[anchor]),
            StateDiag::AmbiguousAfterRead { anchor, .. } => with("AmbiguousAfterRead", &[anchor]),
            StateDiag::UnanchoredTrigger { event, usecase, .. } => {
                with("UnanchoredTrigger", &[event, usecase])
            }
            StateDiag::UnjoinedTrigger { event, usecase, .. } => {
                with("UnjoinedTrigger", &[event, usecase])
            }
            StateDiag::TriggerNeverRuns { usecase, event, .. } => {
                with("TriggerNeverRuns", &[usecase, event])
            }
            StateDiag::UncountedTrigger { event, usecase, .. } => {
                with("UncountedTrigger", &[event, usecase])
            }
            StateDiag::DeleteLeavesChildren { usecase, child, .. } => {
                with("DeleteLeavesChildren", &[usecase, child])
            }
            StateDiag::DeleteLeavesChildKeys { usecase, child, .. } => {
                with("DeleteLeavesChildKeys", &[usecase, child])
            }
            StateDiag::GuardReadsLaterStep {
                condition, usecase, ..
            } => with("GuardReadsLaterStep", &[condition, usecase]),
            StateDiag::DrivenComparisonColumnWritten {
                usecase, column, ..
            } => with("DrivenComparisonColumnWritten", &[usecase, column]),
            StateDiag::DefaultOnVariationIgnored { column, .. } => {
                with("DefaultOnVariationIgnored", &[column])
            }
        };
        ident(&raw)
    }

    /// The counterexample of a violated constraint, assert, or property (for a property, the
    /// finite part of its lasso), or the path into a deadlock.
    pub fn trace(&self) -> Option<&Trace> {
        match self {
            StateDiag::ConstraintViolated { trace, .. }
            | StateDiag::AfterAssertViolated { trace, .. }
            | StateDiag::PropertyViolated { trace, .. }
            | StateDiag::GoalUnreachable { trace, .. }
            | StateDiag::Deadlock { trace, .. } => Some(trace),
            _ => None,
        }
    }

    pub fn trace_mut(&mut self) -> Option<&mut Trace> {
        match self {
            StateDiag::ConstraintViolated { trace, .. }
            | StateDiag::AfterAssertViolated { trace, .. }
            | StateDiag::PropertyViolated { trace, .. }
            | StateDiag::GoalUnreachable { trace, .. }
            | StateDiag::Deadlock { trace, .. } => Some(trace),
            _ => None,
        }
    }

    /// The cap, the limit, or the deadline a run stopped at, when this is the diagnostic of
    /// that stop; `None` for every other kind.
    pub fn stopped_why(&self) -> Option<UndecidedWhy> {
        match *self {
            StateDiag::StateCapReached { cap, .. } => Some(UndecidedWhy::StateCap(cap)),
            StateDiag::PatternCapReached { cap, .. } => Some(UndecidedWhy::PatternCap(cap)),
            StateDiag::MemoryCapReached { limit, raise, .. } => {
                Some(UndecidedWhy::MemoryCap(limit, raise))
            }
            StateDiag::TimeBudgetReached { .. } => Some(UndecidedWhy::TimeBudget),
            _ => None,
        }
    }

    /// Where the source of the diagnostic is. Every kind is named, so a new kind does not
    /// compile until it says where it goes.
    fn place(&self) -> Place<'_> {
        match self {
            StateDiag::TraceFault { .. } => Place::ItsEntity,
            StateDiag::ConstraintViolated { site, .. }
            | StateDiag::AfterAssertViolated { site, .. }
            | StateDiag::LiftFault { site, .. }
            | StateDiag::VacuousRule { site, .. }
            | StateDiag::HeldAtBound { site, .. }
            | StateDiag::PropertyViolated { site, .. }
            | StateDiag::GoalUnreachable { site, .. }
            | StateDiag::NeverRuns { site, .. }
            | StateDiag::ArmNeverTaken { site, .. }
            | StateDiag::ValueNeverChosen { site, .. }
            | StateDiag::TriggerNeverRuns { site, .. }
            | StateDiag::DoubleModeledEnum { site, .. }
            | StateDiag::PreExistingChildOfCreatedParent { site, .. }
            | StateDiag::IdentityStartSlots { site, .. }
            | StateDiag::CountAboveBound { site, .. }
            | StateDiag::MinCardOfPreExistingParent { site, .. }
            | StateDiag::MinCardNeedsCreate { site, .. }
            | StateDiag::AssertOnInertUseCase { site, .. }
            | StateDiag::FairOnInertUseCase { site, .. }
            | StateDiag::GoalMetByDelete { site, .. }
            | StateDiag::IntLiteralOutOfBounds { site, .. }
            | StateDiag::DomainTooLarge { site, .. }
            | StateDiag::UnbindableScope { site, .. }
            | StateDiag::AmbiguousOwnerLink { site, .. }
            | StateDiag::UnboundCopySource { site, .. }
            | StateDiag::OffsetOnCreatedRow { site, .. }
            | StateDiag::StartOutsideRange { site, .. }
            | StateDiag::RangeNotExplored { site, .. }
            | StateDiag::ClockTooShort { site, .. }
            | StateDiag::MovedDateOrderOnly { site, .. }
            | StateDiag::UnbindableCondition { site, .. }
            | StateDiag::UnwrittenConstrainedVar { site, .. }
            | StateDiag::UnsupportedComparison { site, .. }
            | StateDiag::NoSuchMark { site, .. }
            | StateDiag::DerivedColumnRead { site, .. }
            | StateDiag::UnjoinedGuardRead { site, .. }
            | StateDiag::UnjoinedWrite { site, .. }
            | StateDiag::UnsupportedMany { site, .. }
            | StateDiag::UnsupportedEach { site, .. }
            | StateDiag::UnsupportedRole { site, .. }
            | StateDiag::UnboundAfterRead { site, .. }
            | StateDiag::AmbiguousAfterRead { site, .. }
            | StateDiag::UnanchoredTrigger { site, .. }
            | StateDiag::UnjoinedTrigger { site, .. }
            | StateDiag::UncountedTrigger { site, .. }
            | StateDiag::DeleteLeavesChildren { site, .. }
            | StateDiag::DeleteLeavesChildKeys { site, .. }
            | StateDiag::GuardReadsLaterStep { site, .. }
            | StateDiag::DefaultOnVariationIgnored { site, .. } => {
                Place::Sites(std::slice::from_ref(site))
            }
            StateDiag::ConflictingEffects { sites, .. }
            | StateDiag::ContradictoryDrivenComparison { sites, .. }
            | StateDiag::DrivenComparisonColumnWritten { sites, .. } => Place::Sites(sites),
            StateDiag::Deadlock { entity, .. } | StateDiag::NoWitness { entity, .. } => {
                Place::StateOf(entity)
            }
            StateDiag::UnreachableEnumVariant { .. }
            | StateDiag::NoCreationPath
            | StateDiag::RowsCut { .. }
            | StateDiag::PatternCapReached { .. }
            | StateDiag::StateCapReached { .. }
            | StateDiag::MemoryCapReached { .. }
            | StateDiag::TimeBudgetReached { .. }
            | StateDiag::StateTooWide { .. } => Place::ItsEntity,
        }
    }

    /// The sites the diagnostic is about, the rule, the use case, or the line: a tool points
    /// at the first of them that has a span. Empty for a kind with no site of its own
    /// (`state_entity`, `of_its_entity`).
    pub fn sites(&self) -> &[Site] {
        match self.place() {
            Place::Sites(sites) => sites,
            Place::StateOf(_) | Place::ItsEntity => &[],
        }
    }

    /// The entity whose state model holds the state a `Deadlock` or a `NoWitness` is about:
    /// the diagnostic goes on its declaration, where the state model is.
    pub fn state_entity(&self) -> Option<&str> {
        match self.place() {
            Place::StateOf(entity) => Some(entity),
            Place::Sites(_) | Place::ItsEntity => None,
        }
    }

    /// A finding that names no entity of its own (`NoCreationPath`, an unreachable variant, a
    /// stop): it is about the entity whose view reports it.
    pub fn of_its_entity(&self) -> bool {
        matches!(self.place(), Place::ItsEntity)
    }

    /// What the run cannot count up to, of a finding that something is never reached.
    pub fn short(&self) -> Option<&Short> {
        match self {
            StateDiag::HeldAtBound { short, .. } => Some(short),
            StateDiag::VacuousRule { short, .. }
            | StateDiag::NoWitness { short, .. }
            | StateDiag::NeverRuns { short, .. }
            | StateDiag::ArmNeverTaken { short, .. }
            | StateDiag::ValueNeverChosen { short, .. }
            | StateDiag::Deadlock { short, .. }
            | StateDiag::GoalUnreachable { short, .. } => short.as_ref(),
            _ => None,
        }
    }

    /// A deadlock is an error unless a reachable step takes an exit with just wider bounds, and
    /// what is never reached is one only where the run could count that far.
    pub fn severity(&self) -> Severity {
        if self.short().is_some() {
            return Severity::Warning;
        }
        match self {
            StateDiag::Deadlock { exits, .. } if exits.iter().any(|x| x.why.only_the_bound()) => {
                Severity::Warning
            }
            StateDiag::NoCreationPath
            | StateDiag::MinCardNeedsCreate { .. }
            | StateDiag::UnanchoredTrigger { .. }
            | StateDiag::UnjoinedTrigger { .. }
            | StateDiag::TriggerNeverRuns { .. }
            | StateDiag::GoalMetByDelete { .. }
            | StateDiag::DefaultOnVariationIgnored { .. } => Severity::Info,
            StateDiag::UnreachableEnumVariant { .. }
            | StateDiag::UnwrittenConstrainedVar { .. }
            | StateDiag::PreExistingChildOfCreatedParent { .. }
            | StateDiag::MinCardOfPreExistingParent { .. }
            | StateDiag::CountAboveBound { .. }
            | StateDiag::NeverRuns { .. }
            | StateDiag::VacuousRule { .. }
            | StateDiag::HeldAtBound { .. }
            | StateDiag::ArmNeverTaken { .. }
            | StateDiag::ValueNeverChosen { .. }
            | StateDiag::UnjoinedGuardRead { .. }
            | StateDiag::UnjoinedWrite { .. }
            | StateDiag::UnboundAfterRead { .. }
            | StateDiag::GuardReadsLaterStep { .. }
            | StateDiag::DeleteLeavesChildren { .. }
            | StateDiag::DeleteLeavesChildKeys { .. }
            | StateDiag::ClockTooShort { .. }
            | StateDiag::MovedDateOrderOnly { .. }
            | StateDiag::RangeNotExplored { .. }
            | StateDiag::RowsCut { .. }
            | StateDiag::DrivenComparisonColumnWritten { .. } => Severity::Warning,
            StateDiag::UnsupportedMany { .. }
            | StateDiag::UnsupportedEach { .. }
            | StateDiag::UnsupportedRole { .. }
            | StateDiag::ConflictingEffects { .. }
            | StateDiag::DoubleModeledEnum { .. }
            | StateDiag::PatternCapReached { .. }
            | StateDiag::ContradictoryDrivenComparison { .. }
            | StateDiag::StateCapReached { .. }
            | StateDiag::MemoryCapReached { .. }
            | StateDiag::TimeBudgetReached { .. }
            | StateDiag::ConstraintViolated { .. }
            | StateDiag::AfterAssertViolated { .. }
            | StateDiag::TraceFault { .. }
            | StateDiag::LiftFault { .. }
            | StateDiag::PropertyViolated { .. }
            | StateDiag::GoalUnreachable { .. }
            | StateDiag::NoWitness { .. }
            | StateDiag::Deadlock { .. }
            | StateDiag::AssertOnInertUseCase { .. }
            | StateDiag::FairOnInertUseCase { .. }
            | StateDiag::IntLiteralOutOfBounds { .. }
            | StateDiag::IdentityStartSlots { .. }
            | StateDiag::DomainTooLarge { .. }
            | StateDiag::StateTooWide { .. }
            | StateDiag::UnbindableScope { .. }
            | StateDiag::UnbindableCondition { .. }
            | StateDiag::UnboundCopySource { .. }
            | StateDiag::OffsetOnCreatedRow { .. }
            | StateDiag::StartOutsideRange { .. }
            | StateDiag::AmbiguousOwnerLink { .. }
            | StateDiag::AmbiguousAfterRead { .. }
            | StateDiag::UnsupportedComparison { .. }
            | StateDiag::NoSuchMark { .. }
            | StateDiag::UncountedTrigger { .. }
            | StateDiag::DerivedColumnRead { .. } => Severity::Error,
        }
    }
}

/// A way into a state: a `transitions` arm from `from`, or a creation (`from` is `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub action: String,
    pub from: Option<String>,
    /// The arm, the `sets`, or the creating use case.
    pub site: Site,
}

/// A way out of a state of a state model: a `transitions` arm from it, or a deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub action: String,
    pub origin: ActionOrigin,
    /// The state the arm enters; `None` for a deletion.
    pub to: Option<String>,
    /// The arm, or the use case declaration for a deletion.
    pub site: Site,
    /// What keeps it from moving the stuck instance, read off the states it stays stuck in.
    pub why: Blocked,
}

/// An instance an action needs: the entity id, the param's role, and for a creation through
/// an invoked API's `creates`, that API's id, which is why the use case creates it at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub entity: String,
    pub role: ParamRole,
    pub via_api: Option<String>,
}

/// The entities of `needs`, joined with `and`.
fn entities(needs: &[Need]) -> String {
    let ids: Vec<&str> = needs.iter().map(|n| n.entity.as_str()).collect();
    ids.join(" and ")
}

/// `; <who> creates <Entity> via api '<Api>'` for each need created through an API, joined
/// with `and`; empty when none is. It says why a use case with no `creates` of its own needs
/// a free slot.
pub fn created_via_apis(who: &str, needs: &[Need]) -> String {
    let vias: Vec<String> = needs
        .iter()
        .filter(|n| n.role == ParamRole::New)
        .filter_map(|n| Some(format!("{} via api '{}'", n.entity, n.via_api.as_ref()?)))
        .collect();
    match vias.is_empty() {
        true => String::new(),
        false => format!("; {who} creates {}", vias.join(" and ")),
    }
}

/// Why an action never runs, read off the reachable states of a cone that keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// No reachable state has an instance for these params: a free slot for a `New` one, a
    /// present instance otherwise.
    NoInstance(Vec<Need>),
    /// Each param finds an instance in some reachable state, but no state has all of these at
    /// once.
    Apart(Vec<Need>),
    /// These guards hold in no reachable state, under any binding of the params.
    Guards(Vec<(GuardWhy, Site)>),
    /// Each guard holds in some reachable state, but never all of them in one.
    Together,
    /// In some reachable state its guards hold and every other instance is there, but these
    /// instances it creates have no free slot within the instance bound.
    Crowded(Vec<Need>),
    /// A deadlock's way out that a step takes in some state once the Int range holds larger
    /// numbers: a sum passes `int_max`, or no larger number, or later time, is left.
    OutOfRange { int_max: u8 },
    /// A deadlock's way out that a step takes in some state once `action` has created one more
    /// row: the instances it creates have no free slot within the instance bound.
    CrowdedBefore { action: String, needs: Vec<Need> },
}

impl Blocked {
    /// Whether the bounds alone close a deadlock's way out: each has a step at a wider bound
    /// as witness. `NoInstance` alone says nothing about whether the guards of such a step
    /// can hold.
    pub fn only_the_bound(&self) -> bool {
        matches!(
            self,
            Blocked::Crowded(_) | Blocked::OutOfRange { .. } | Blocked::CrowdedBefore { .. }
        )
    }
}

pub fn has_errors<'a>(diags: impl IntoIterator<Item = &'a Diag>) -> bool {
    diags
        .into_iter()
        .any(|d| d.diag.severity() == Severity::Error)
}

impl fmt::Display for StateDiag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text(f)?;
        match self.short() {
            Some(short) => write!(f, "{short}"),
            None => Ok(()),
        }
    }
}

impl StateDiag {
    /// What `Display` writes, but for the bound a finding stops at.
    fn text(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateDiag::UnreachableEnumVariant { column, variant } => {
                write!(f, "{column}={variant} is unreachable")
            }
            StateDiag::ConflictingEffects {
                usecase, column, ..
            } => write!(f, "{usecase} assigns conflicting values to {column}"),
            StateDiag::DoubleModeledEnum {
                column, usecase, ..
            } => write!(
                f,
                "{usecase} sets {column}, which transitions already drive; model it as a transition"
            ),
            StateDiag::NoCreationPath => {
                write!(f, "no use case creates this entity; it starts present")
            }
            StateDiag::PreExistingChildOfCreatedParent { parent, .. } => write!(
                f,
                "this entity starts present, but its parent {parent} starts absent; it starts owned by a {parent} that does not exist yet"
            ),
            StateDiag::IdentityStartSlots {
                parent,
                child_slots,
                parent_slots,
                ..
            } => write!(
                f,
                "this entity starts present with each row linked to its own {parent}, so it needs as many slots as {parent}, but the bounds give it {child_slots} and {parent} {parent_slots}; give both the same count with --instances"
            ),
            StateDiag::CountAboveBound {
                rule,
                guard,
                entity,
                n,
                slots,
                ..
            } => write!(
                f,
                "{rule} needs {n} rows of {entity}, but the bounds give {entity} {slots} slot{}, so {}; --instances {entity}={n}, or `instances` under [check] in rdra.toml, lets a state have them",
                if *slots == 1 { "" } else { "s" },
                match guard {
                    true => "it holds in no state",
                    false => "every state where it applies breaks it",
                }
            ),
            StateDiag::MinCardOfPreExistingParent { child, .. } => write!(
                f,
                "this entity starts present and needs a {child}, but every {child} starts absent; its minimum-children invariant fails at the start"
            ),
            StateDiag::MinCardNeedsCreate { usecase, child, .. } => write!(
                f,
                "{usecase} creates this entity without a {child} in the same transaction; its minimum-children invariant fails after {usecase} unless the use case also creates a {child}"
            ),
            StateDiag::RowsCut { listed, bound } => write!(
                f,
                "the list of rows ends after {listed} of at most {bound}; raise --max-patterns to list more"
            ),
            StateDiag::PatternCapReached { cap, bound } => {
                write!(
                    f,
                    "pattern cap {cap} reached (bound {bound}); results are incomplete"
                )
            }
            StateDiag::StateCapReached { cap, growth } if *cap >= MOST_STATES => write!(
                f,
                "state cap {cap} reached, the most states one run numbers; results are incomplete: {growth}"
            ),
            StateDiag::StateCapReached { cap, growth } => {
                write!(f, "state cap {cap} reached; results are incomplete: {growth}")
            }
            StateDiag::MemoryCapReached {
                limit,
                states,
                growth,
                ..
            } => write!(
                f,
                "memory limit {limit} reached at {states} states; results are incomplete: {growth}"
            ),
            StateDiag::TimeBudgetReached { states } => write!(
                f,
                "time budget reached at {states} states; results are incomplete"
            ),
            StateDiag::ConstraintViolated {
                name,
                label,
                pattern_desc,
                ..
            } => write!(
                f,
                "{}{name} is violated by a reachable state: {pattern_desc}",
                label_prefix(label)
            ),
            StateDiag::VacuousRule {
                name,
                label,
                unmet,
                one_instance,
                ..
            } => {
                let unmet: Vec<String> = unmet.iter().map(UnmetPremise::to_string).collect();
                write!(
                    f,
                    "{}{name} holds vacuously: {}",
                    label_prefix(label),
                    unmet.join(", and ")
                )?;
                if *one_instance {
                    write!(
                        f,
                        " (at one instance per entity; a state that needs a second row of some entity is reached only at --instance-count 2)"
                    )?;
                }
                Ok(())
            }
            StateDiag::HeldAtBound { name, label, .. } => write!(
                f,
                "{}{name} holds for the numbers the run has",
                label_prefix(label)
            ),
            StateDiag::AfterAssertViolated {
                anchor,
                requireds,
                label,
                actual,
                ..
            } => write!(
                f,
                "{}after({anchor}).assert({requireds}) fails: {actual}",
                label_prefix(label)
            ),
            StateDiag::TraceFault {
                name,
                fault: crate::lifecycle::LassoFault::Unvouched(why),
            } => write!(
                f,
                "tool error: the counterexample of {name} on its exact cone is not one the cone vouches for ({why}), so {name} is not decided (a tool bug, not a finding about the model)"
            ),
            StateDiag::TraceFault { name, fault } => write!(
                f,
                "tool error: the trace of {name} fails to replay ({fault:?}), so {name} is not reported (a tool bug, not a finding about the model)"
            ),
            StateDiag::LiftFault { name, fault, .. } => write!(
                f,
                "tool error: the counterexample of {name} fails its own check ({fault:?}) once lifted from the reduced cone to the cone, so {name} is not decided there (a tool bug, not a finding about the model)"
            ),
            StateDiag::PropertyViolated {
                name,
                kind,
                instance,
                witness,
                ..
            } => {
                let inst = instance
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                let at = match witness {
                    0 => "at the start".to_string(),
                    k => format!("after step {k}"),
                };
                write!(f, "property {name} is violated: ")?;
                match kind {
                    LtlKind::Always => write!(f, "its always condition is false for {inst} {at}"),
                    LtlKind::Eventually => write!(
                        f,
                        "{inst} exists {at}, and its eventually condition never holds from then on"
                    ),
                    LtlKind::LeadsTo => write!(
                        f,
                        "its leads_to trigger holds for {inst} {at}, and its goal never holds from then on"
                    ),
                    LtlKind::Stable => write!(
                        f,
                        "its stable condition holds for {inst} before step {witness} and is false after it"
                    ),
                    LtlKind::Unchanged => write!(
                        f,
                        "step {witness} changes a column unchanged(..) keeps for {inst} while its when condition holds"
                    ),
                    LtlKind::Precedes => write!(
                        f,
                        "its second condition holds for {inst} {at}, and its first condition has not held for it at or before that state"
                    ),
                }
            }
            StateDiag::GoalUnreachable { name, instance, .. } => {
                let inst = instance
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    f,
                    "property {name} is violated: from the counterexample's last state no path reaches its goal for {inst}"
                )
            }
            StateDiag::NoWitness {
                entity,
                column,
                value,
                ..
            } => write!(
                f,
                "state {entity}.{column} = {value} has no reachability witness: no sequence of use cases from the start reaches it"
            ),
            StateDiag::NeverRuns { action, why, .. } => {
                write!(f, "{action} can never run: ")?;
                match why {
                    Blocked::NoInstance(needs) => write!(
                        f,
                        "no reachable state has an instance it needs{}",
                        created_via_apis("it", needs)
                    ),
                    Blocked::Apart(_) => write!(
                        f,
                        "no reachable state has all the instances it needs at once"
                    ),
                    Blocked::Guards(_) => write!(f, "in no reachable state do its guards hold"),
                    Blocked::Together => write!(
                        f,
                        "each of its guards holds in some reachable state, but never all of them in one"
                    ),
                    Blocked::Crowded(needs) => write!(
                        f,
                        "whenever its guards hold, the instance bound leaves no free slot for an instance it creates{}",
                        created_via_apis("it", needs)
                    ),
                    Blocked::CrowdedBefore { action, needs } => {
                        let (entities, slots) = (entities(needs), created_via_apis(action, needs));
                        write!(
                            f,
                            "it needs another {entities}, and the instance bound leaves {action} no free slot for one{slots}"
                        )
                    }
                    Blocked::OutOfRange { int_max } => {
                        write!(f, "it needs a number above {int_max}, the top of the Int bound")
                    }
                }
            }
            StateDiag::ArmNeverTaken {
                action,
                column,
                from,
                to,
                conditions,
                ..
            } => write!(
                f,
                "{action} never takes {column} {from} -> {to}: wherever it could, its guard {} does not hold",
                conditions.join(" or ")
            ),
            StateDiag::ValueNeverChosen {
                action,
                column,
                value,
                conditions,
                ..
            } => write!(
                f,
                "{action} never chooses {column} = {value}: wherever it could, its guard {} does not hold",
                conditions.join(" or ")
            ),
            StateDiag::Deadlock {
                column,
                value,
                at,
                exits,
                ..
            } => {
                let bound = exits.iter().find_map(|x| match &x.why {
                    Blocked::Crowded(needs) => Some(format!(
                        "{} needs a free {} slot within the instance bound{}",
                        x.action,
                        entities(needs),
                        created_via_apis(&x.action, needs)
                    )),
                    Blocked::CrowdedBefore { action, needs } => Some(format!(
                        "{} needs another {entities}, and {action} needs a free {entities} slot within the instance bound{}",
                        x.action,
                        created_via_apis(action, needs),
                        entities = entities(needs),
                    )),
                    Blocked::OutOfRange { int_max } => Some(format!(
                        "{} needs a number above {int_max}, the top of the Int bound",
                        x.action
                    )),
                    _ => None,
                });
                match bound {
                    Some(needs) => write!(
                        f,
                        "deadlock at the bound: {at} stays at {column} = {value} forever; {needs}"
                    ),
                    None => write!(
                        f,
                        "deadlock: {at} stays at {column} = {value} forever, and {value} is not an end state"
                    ),
                }
            }
            StateDiag::AssertOnInertUseCase { anchor, .. } => {
                write!(f, "after({anchor}).assert names a use case with no effect")
            }
            StateDiag::GoalMetByDelete {
                property, entity, ..
            } => write!(
                f,
                "property {property}: deleting {entity} meets its goal, as the deleted row's base values satisfy it; add .present() if a delete should not count"
            ),
            StateDiag::FairOnInertUseCase {
                property, usecase, ..
            } => write!(
                f,
                "property {property}: .fair({usecase}) names a use case with no effect, so its fairness constrains no step"
            ),
            StateDiag::DomainTooLarge {
                column,
                values,
                int: true,
                ..
            } => write!(
                f,
                "{column} takes {values} values, null and the Int range, more than the 256 a state holds; give --int-range-max 254 or less"
            ),
            StateDiag::DomainTooLarge { column, values, .. } => write!(
                f,
                "{column} takes {values} values, more than the 256 a state holds; declare at most 256 values (255 with @null)"
            ),
            StateDiag::StateTooWide { bits, most } => write!(
                f,
                "a state of the system packs into {bits} bits, more than the {most} a packed state addresses; give fewer instances (--instance-count, --instances) or a smaller --int-range-max"
            ),
            StateDiag::IntLiteralOutOfBounds {
                value,
                min,
                max,
                site,
            } => match &site.fact {
                ModelRef::Column { column, .. } => write!(
                    f,
                    "@default({value}) of {column} is outside the bounded domain {min}..{max}"
                ),
                _ => write!(
                    f,
                    "Int literal {value} is outside the bounded domain {min}..{max}"
                ),
            },
            StateDiag::UnbindableScope {
                constraint, reason, ..
            } => write!(f, "{constraint}: {reason}"),
            StateDiag::UnbindableCondition {
                condition,
                usecase,
                reason,
                ..
            } => write!(f, "condition {condition} on {usecase}: {reason}"),
            StateDiag::AmbiguousOwnerLink {
                statement,
                a,
                b,
                roles,
                rewrite,
                ..
            } => write!(
                f,
                "{statement} cannot tell which key joins {a} and {b}: roles {roles}; name one with `{rewrite}`"
            ),
            StateDiag::OffsetOnCreatedRow {
                usecase, column, ..
            } => write!(
                f,
                "{usecase} creates the row it adds to: {column} has no value before the step; set a literal (`@default` or `sets`) on creation, and add in a use case that updates the row"
            ),
            StateDiag::StartOutsideRange {
                usecase,
                column,
                range,
                ..
            } => write!(
                f,
                "{usecase} creates a row and gives {column} no value, and it starts at 0, outside its {range}; write its value with `chooses`, `sets` or `@default`"
            ),
            StateDiag::RangeNotExplored {
                column,
                range,
                max,
                left_out: RangeLeftOut::All,
                ..
            } => write!(
                f,
                "no number of the {range} of {column} is in 0..{max}, so the column is explored as 0..{max}, without its range"
            ),
            StateDiag::RangeNotExplored {
                column,
                range,
                max,
                left_out: RangeLeftOut::Negative,
                ..
            } => write!(
                f,
                "the {range} of {column} holds numbers below 0, and the column is explored in 0..{max} alone"
            ),
            StateDiag::RangeNotExplored {
                column,
                range,
                left_out: RangeLeftOut::Fractions,
                ..
            } => write!(
                f,
                "the {range} of {column} holds fractions between its bound and the next integer, and the column is explored in integers alone: a rule that only a fraction breaks is not found"
            ),
            StateDiag::ClockTooShort {
                length, marks, max, ..
            } => write!(
                f,
                "{length} takes {marks} mark{} of the clock, which ends at {max}: no run sees it pass. Check with `--int-range-max {}` or more",
                if *marks == 1 { "" } else { "s" },
                marks + 1
            ),
            StateDiag::MovedDateOrderOnly {
                usecase,
                column,
                marks,
                ..
            } => write!(
                f,
                "{} moves the date {column}, and the clock keeps only the order of the lengths of time: {marks}. A date moved more than once, or moved from another date, may come before or after one it does not in reality",
                usecase.as_deref().unwrap_or("@derived")
            ),
            StateDiag::UnboundCopySource {
                usecase,
                column,
                source,
                reason,
                ..
            } => write!(
                f,
                "{usecase} copies {source} into {column}, but binds no one row of it: {reason}"
            ),
            StateDiag::ContradictoryDrivenComparison {
                usecase,
                proposition,
                driven,
                ..
            } => write!(
                f,
                "{usecase} drives {proposition} to {driven}, but its own Int values make it {}",
                !driven
            ),
            StateDiag::UnwrittenConstrainedVar { column, row, .. } => {
                write!(f, "{column} is constrained but no use case writes it")?;
                match row {
                    Some(row) => write!(f, ", so every {row} holds one value there; for a condition on the row alone write `holds(Condition, {row})`, and for a key the caller gives `chooses(UseCase, {row}.{column})`"),
                    None => Ok(()),
                }
            }
            StateDiag::UnsupportedComparison {
                comparison, reason, ..
            } => write!(f, "{comparison}: {reason}"),
            StateDiag::NoSuchMark { mark, reason, .. } => write!(f, "{mark}: {reason}"),
            StateDiag::DerivedColumnRead { column, reason, .. } => {
                write!(f, "{column} is derived by arithmetic, and {reason}")
            }
            StateDiag::UnjoinedGuardRead {
                condition,
                usecase,
                entity,
                fix,
                ..
            } => write!(
                f,
                "holds({condition}, ...) on {usecase} reads {entity}, which no key joins to a row {usecase} binds, so any {entity} row satisfies it; {fix}"
            ),
            StateDiag::UnjoinedWrite {
                usecase, a, b, path, ..
            } => {
                let between = &path[1..path.len() - 1];
                let writes: Vec<String> = between
                    .iter()
                    .map(|e| format!("`updates({usecase}, {e})`"))
                    .collect();
                write!(
                    f,
                    "{usecase} writes {a} and {b}, and no row it writes joins them, so one run may write {a} and {b} rows that belong to different {} rows; write {} in {usecase} ({}) to write joined rows, or mark a write meant as a row of its own with `.apart()`",
                    between.join(" and "),
                    between.join(" and "),
                    writes.join(", ")
                )
            }
            StateDiag::UnsupportedMany {
                usecase,
                entity,
                why,
                ..
            } => write!(
                f,
                "creates({usecase}, {entity}).many() is not supported: {why}"
            ),
            StateDiag::UnsupportedEach {
                usecase,
                entity,
                parent,
                why,
                ..
            } => write!(
                f,
                "updates({usecase}, {entity}).each({parent}) is not supported: {why}"
            ),
            StateDiag::UnsupportedRole {
                usecase,
                entity,
                role,
                why,
                ..
            } => write!(
                f,
                "updates({usecase}, {entity}).role({role}) is not supported: {why}"
            ),
            StateDiag::UnboundAfterRead { anchor, entity, .. } => write!(
                f,
                "after({anchor}) reads {entity}, which no step of {anchor} binds and no `.along` of its guards reaches, so every present {entity} row must satisfy it; write {entity} in {anchor} to read the run's row"
            ),
            StateDiag::AmbiguousAfterRead {
                anchor,
                entity,
                paths,
                ..
            } => write!(
                f,
                "after({anchor}) reads {entity}, which no step of {anchor} binds, and its guards reach {entity} along different paths ({}), so no one row is the guard's; write {entity} in {anchor}, or make the guards' `.along` paths to {entity} agree",
                paths.join("; ")
            ),
            StateDiag::UnanchoredTrigger {
                event,
                usecase,
                raisers,
                ..
            } => write!(
                f,
                "triggers({event}, {usecase}) orders nothing: the use cases that raise {event} ({}) bind no entity in common, so the event has no row to be raised on and {usecase} runs as if the event were free",
                raisers.join(", ")
            ),
            StateDiag::UnjoinedTrigger {
                event,
                usecase,
                entity,
                ..
            } => write!(
                f,
                "triggers({event}, {usecase}): {usecase} binds no row of {entity}, the entity {event} is raised on, and no key joins its rows to one, so any {entity} the event was raised on lets {usecase} run"
            ),
            StateDiag::TriggerNeverRuns { usecase, event, .. } => write!(
                f,
                "{usecase} never runs after {event}, while it runs after another of its events"
            ),
            StateDiag::UncountedTrigger {
                event,
                usecase,
                why,
                ..
            } => write!(
                f,
                "triggers({event}, {usecase}).counted(..) counts nothing: {why}"
            ),
            StateDiag::DeleteLeavesChildren {
                usecase,
                parent,
                child,
                ..
            } => write!(
                f,
                "{usecase} deletes a {parent} whose key from {child} says .on_delete(cascade), which the lifecycle does not read: the {child} rows stay, and every rule still sees them, while the database the SQL export describes removes them; add deletes({usecase}, {child}) to remove them with it"
            ),
            StateDiag::DeleteLeavesChildKeys {
                usecase,
                parent,
                child,
                action,
                ..
            } => {
                let fix = match action {
                    RefAction::SetDefault => format!(
                        "the model has no write of a key's default: add unlinks({usecase}, {child}, {parent}) or relinks({usecase}, {child}, {parent}) to move it, or deletes({usecase}, {child})"
                    ),
                    _ => format!(
                        "add unlinks({usecase}, {child}, {parent}) to clear it with the delete"
                    ),
                };
                write!(
                    f,
                    "{usecase} deletes a {parent} whose key from {child} says .on_delete({}), which the lifecycle does not run: the {child} rows still name the deleted {parent}, and every rule still sees them, while the database the SQL export describes {} their key; {fix}",
                    action.as_str(),
                    if *action == RefAction::SetNull { "nulls" } else { "resets" }
                )
            }
            StateDiag::GuardReadsLaterStep {
                condition,
                usecase,
                entity,
                step,
                apis,
                ..
            } => {
                write!(
                    f,
                    "holds({condition}, ...) on {usecase} reads {entity}, which only transaction {step} of {usecase} creates; the guard is read before transaction 1, when the run has no {entity} row yet, so it reads {entity} rows that are not the run's"
                )?;
                if apis.is_empty() {
                    return write!(
                        f,
                        "; order the use case's invokes so {entity} is created first, or guard it with a condition on what transaction 1 writes"
                    );
                }
                let to: Vec<String> = apis
                    .iter()
                    .map(|api| format!("applies_to({condition}, {api})"))
                    .collect();
                write!(
                    f,
                    "; apply it to the API that creates {entity} instead: {}",
                    to.join(" or ")
                )
            }
            StateDiag::DrivenComparisonColumnWritten {
                usecase,
                column,
                proposition,
                drivers,
                ..
            } => write!(
                f,
                "{usecase} sets {column}, which the comparison {proposition} reads, but only {} drives that comparison, so after {usecase} it keeps its last driven truth whatever {column} holds; add drives({usecase}, {proposition}, true) or false, the truth the new value gives",
                drivers.join(" and ")
            ),
            StateDiag::DefaultOnVariationIgnored {
                column,
                value,
                created,
                ..
            } => {
                write!(
                    f,
                    "{column} is typed by a variation, so states, check and verify start it at any value of the variation, and @default({value}) does not pick its start"
                )?;
                match created {
                    true => write!(
                        f,
                        "; to start a created row at {value}, write sets(UseCase, Entity.{column} == {value}) in the use case that creates it"
                    ),
                    false => write!(
                        f,
                        "; no use case creates this entity, so every rule is checked for each value"
                    ),
                }
            }
        }
    }
}
