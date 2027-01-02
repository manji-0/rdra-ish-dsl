//! The lifecycle layer: one transition system that both `states` and the TLA export read
//! (docs/vision.md, "The lifecycle layer has one semantics").
//!
//! `TransitionSystem::build` reads the model under explicit `Bounds` and returns the system
//! with its diagnostics. `explore_targets` runs one BFS per target over that target's cone (the
//! vars the target reads, closed under what writes them), and `TargetExploration::entity_views`
//! projects the reached states onto per-entity views shaped like the `states` output.
// A narrowing `as` goes through `narrow`, or carries an `#[allow]` whose comment proves its
// bound (claims N1 and N2 of docs/theory/claims.md). Tests build their inputs with plain casts.
#![cfg_attr(not(test), deny(clippy::cast_possible_truncation))]

mod build;
mod classes;
mod cone;
mod cone_check;
mod diag;
mod distinct;
mod explore;
mod expr;
mod findings;
mod guards;
mod havoc;
mod held;
mod lasso;
mod live;
mod narrow;
mod offsets;
mod patterns;
pub(crate) mod planted;
pub mod prove;
mod reach;
mod reduce;
mod refcheck;
pub mod refined;
pub mod refines;
mod restrict;
mod screen;
mod select;
mod short;
mod starts;
mod states;
mod symbolic;
mod targets;
mod trace;
#[cfg(test)]
mod ts_dump;
mod types;
mod unchecked;
mod view;
mod vouch;
mod work;

#[cfg(test)]
mod tests;

pub use classes::{FromSet, Lumped, ValueClasses};
pub use cone::{Cone, Seed, Target, VarSet};
pub use diag::{
    created_via_apis, has_errors, label_prefix, Blocked, CapGrowth, Diag, Entry, Exit, Need,
    RangeLeftOut, Severity, StateDiag, UnmetPremise, VarSpread,
};
#[cfg(feature = "perf")]
pub use explore::perf_evals_line;
pub use explore::{
    store_bytes, Adjacency, AnEdge, Caps, Checks, ClassCut, Closure, ClosureClause, ClosureFault,
    ClosureSkip, ComponentRun, Edge, EdgeIter, Edges, Ends, Estimate, ExploredVerdict, Graph, Held,
    LabelledEdges, LassoFault, Layers, Listed, PropertyVerdict, ReducedVerdict, RunEnd,
    SearchClause, SearchFault, Shape, Spurious, States, StoredRun, CLOSURE_MOVES, CLOSURE_STATES,
    MOST_STATES,
};
pub use expr::{State, StateSlice};
pub use findings::{
    ActionRuns, ArmTaken, ModelState, Progress, Runs, StateModelFindings, Taken, ValueProgress,
    ValueWitness, Witness,
};
pub use guards::{GuardDeps, GuardKind, GuardSubject};
pub use havoc::{HavocCut, HavocGroup, HavocSplit};
pub use held::HeldValues;
pub use lasso::{Fairness, LassoReplay, Loop, Unfair};
pub use live::{LiveHolds, LiveRun, OnSet};
pub use patterns::{CallCone, CallCones, CallEdge, CallRules, Walk, WalkFault, WalkStep};
pub use reduce::{
    ClassMove, ClassTable, Divergence, Fold, FoldKey, NoClassTable, QuotientCache, Reduction, Step,
    CLASS_TABLE_CAP,
};
pub use refcheck::{Certified, CERTIFY_STATES};
pub use screen::{
    derive_screen_states, ActionBlocker, ReachableScreenState, ScreenActionState, ScreenAxis,
    ScreenAxisSource, ScreenFieldInfo, ScreenNavInfo, ScreenStateView,
};
pub use select::{NotChecked, Scope, Selection, UnknownId, Without};
pub use short::{Gap, Short};
pub use states::{
    derive_states, derive_states_built, derive_states_checked, BoundsLine, CheckOutcome, CheckRun,
    CheckVerdict, Checked, FindingTally, Rows, StatesReport,
};
pub use targets::{
    guard_capped, Alone, Capped, ConeRun, Recheck, SafetyDecided, Subject, Tally,
    TargetExploration, Undecided, UndecidedWhy,
};
pub use trace::{Change, Inst, Replay, ReplayError, Trace, TraceStep};
pub use types::{
    ActId, Action, ActionOrigin, Addend, AfterAssert, AfterStep, Arith, ArithOp, Arm, At, Birth,
    Bounds, Choice, CmpOp, Domain, Each, EachSum, EachTo, Effect, EntId, EntityDecl, Guard,
    GuardWhy, Ints, InvKind, InvText, Invariant, Ltl, LtlKind, ModelRef, Numbers, Param, ParamRole,
    Pred, Property, Reach, Rhs, Site, Start, Sum, SumRow, Term, Total, Value, VarDecl, VarId,
    VarKind,
};
pub use unchecked::{UncheckedKind, UncheckedReason, UncheckedSet};
pub use view::{
    AbstractValue, AxisKind, EntityStateResult, Provenance, ReachablePattern, StateAxis,
    StatePattern,
};
pub use work::{BfsStop, EngineStop, OverWork, WorkBudget, WorkStop};

use crate::model::{ClockMarks, SemanticModel};

/// A built system and what the build found. `build` never fails: callers gate on
/// `has_errors(&built.diags)`. A scope's `--buc` decides which use cases the system has;
/// birth is decided on the whole model either way, so a scope never changes how an entity
/// starts.
pub struct Built {
    pub ts: TransitionSystem,
    /// Blocking: an error here stops exports and `verify`.
    pub diags: Vec<Diag>,
    /// The targets the scope answers; errors it defers are here, not in `diags`.
    pub selection: Selection,
    /// The declared unique sets and primary keys that give no rule, sorted.
    pub unchecked: Vec<UncheckedSet>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionSystem {
    pub bounds: Bounds,
    entities: Vec<EntityDecl>,
    vars: Vec<VarDecl>,
    actions: Vec<Action>,
    invariants: Vec<Invariant>,
    after: Vec<AfterAssert>,
    properties: Vec<Property>,
    reach: Vec<Reach>,
    now: Option<VarId>,
    /// `0..=int_max` and the constants of every number column.
    ints: types::Ints,
    offsets: Vec<usize>,
    width: usize,
    /// The id of each API a `New` param is created through (`Param::via_api`). A `BTreeMap`
    /// needs no random hash seed, so a Kani harness can build a system (`cone.rs`, `proofs`).
    api_ids: std::collections::BTreeMap<crate::model::ApiKey, String>,
    /// The S side of a reduced cone (`reduced`).
    reduction: Option<std::sync::Arc<Reduction>>,
    /// What the move generator reads of each action's guards (`explore::Plans`).
    plans: explore::Plans,
    /// The input bits of `reduction` by the cells they read (`reduce/bits.rs`).
    bit_tables: reduce::BitTables,
    /// The semantic reference the build read of the model, when the model is in its subset
    /// (`refcheck.rs`); a cone keeps it. No run reads it but the checks against it.
    reference: Option<refcheck::Reference>,
    /// The marks of the lengths of time in the guards, for what reads the system beside the
    /// model. No run reads them.
    clock: Option<ClockMarks>,
    /// The work budget the symbolic engine stopped at on S, when the cone runs unreduced for it.
    s_over_work: work::SOverWork,
    /// What the cone this system is, or was reduced from, cannot count up to (`short.rs`).
    short: Option<Short>,
    /// The number columns that leave out numbers beside their constants, for want of room in a value
    /// (`build/constants.rs`). Read on the whole system alone.
    cut: std::collections::BTreeMap<VarId, build::constants::Cut>,
}

impl TransitionSystem {
    pub fn build(model: &SemanticModel, bounds: Bounds, scope: &Scope) -> Built {
        build::build(model, bounds, scope, true, None)
    }

    /// `build` with the constants `given` in place of the model's own.
    pub(crate) fn build_with(
        model: &SemanticModel,
        bounds: Bounds,
        given: build::constants::Constants,
    ) -> Built {
        build::build(model, bounds, &Scope::ALL, true, Some(given))
    }

    /// The numbers a run of `model` explores at `int_max`: `0..=int_max` and its constants.
    pub fn numbers_of(model: &SemanticModel, int_max: u8) -> types::Ints {
        build::constants::Constants::of(model, int_max).ints
    }

    /// The integers `model` compares a number column with or writes to it.
    pub fn written_integers(model: &SemanticModel) -> std::collections::BTreeSet<i64> {
        build::written_integers(model)
    }

    /// The system the generated code is read off: `build` without the mark that a call of a
    /// use case with a `.many()` line may add a row, which no row holds. The code that adds
    /// the row runs inside the call.
    pub fn build_for_code(model: &SemanticModel, bounds: Bounds) -> Built {
        build::build(model, bounds, &Scope::ALL, false, None)
    }

    /// The greatest number a run has in `var`.
    pub(crate) fn most_number(&self, var: VarId) -> i64 {
        let ints = self.var(var).ints();
        ints.map_or(i64::from(self.bounds.int_max), types::Ints::most)
    }

    /// `0..=int_max` and the constants of every number column.
    pub fn ints(&self) -> &types::Ints {
        &self.ints
    }

    /// The marks of the lengths of time that move a date which something reads
    /// ([`SemanticModel::clock_marks`]).
    pub fn clock_marks(&self) -> Option<&ClockMarks> {
        self.clock.as_ref()
    }

    fn empty(bounds: Bounds) -> Self {
        TransitionSystem {
            ints: types::Ints::up_to(bounds.int_max),
            bounds,
            entities: Vec::new(),
            vars: Vec::new(),
            actions: Vec::new(),
            invariants: Vec::new(),
            after: Vec::new(),
            properties: Vec::new(),
            reach: Vec::new(),
            now: None,
            offsets: Vec::new(),
            width: 0,
            api_ids: std::collections::BTreeMap::new(),
            reduction: None,
            plans: explore::Plans::default(),
            bit_tables: Default::default(),
            reference: None,
            clock: None,
            s_over_work: work::SOverWork::default(),
            short: None,
            cut: Default::default(),
        }
    }

    /// Assigns each var its slots in the flat state.
    fn layout(&mut self) {
        self.plans = explore::Plans::default();
        self.bit_tables = Default::default();
        self.offsets.clear();
        let mut at = 0;
        for var in &self.vars {
            self.offsets.push(at);
            at += self.slots_of(&var.kind);
        }
        self.width = at;
    }

    pub(crate) fn offset(&self, var: VarId) -> usize {
        self.offsets[var.index()]
    }

    /// How many state bytes a var of this kind takes: `now` is one slot wide, the rest one
    /// per slot of their entity.
    pub fn slots_of(&self, kind: &VarKind) -> usize {
        match kind.entity() {
            None => 1,
            Some(e) => self.slots(e),
        }
    }

    /// The slots of entity `e` under the system's bounds.
    pub fn slots(&self, e: EntId) -> usize {
        usize::from(self.entity(e).slots.get())
    }

    /// The largest slot count of any entity, or 1 without entities.
    pub fn most_slots(&self) -> usize {
        self.entity_ids().map(|e| self.slots(e)).max().unwrap_or(1)
    }

    pub fn entities(&self) -> &[EntityDecl] {
        &self.entities
    }

    pub fn entity(&self, id: EntId) -> &EntityDecl {
        &self.entities[id.index()]
    }

    /// The id of an API a creation goes through.
    pub fn api_id(&self, api: crate::model::ApiKey) -> String {
        self.api_ids.get(&api).cloned().unwrap_or_default()
    }

    pub fn vars(&self) -> &[VarDecl] {
        &self.vars
    }

    pub fn var(&self, id: VarId) -> &VarDecl {
        &self.vars[id.index()]
    }

    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    pub fn invariants(&self) -> &[Invariant] {
        &self.invariants
    }

    pub fn after_asserts(&self) -> &[AfterAssert] {
        &self.after
    }

    pub fn properties(&self) -> &[Property] {
        &self.properties
    }

    /// Drops the temporal properties `drop` names: `verify` leaves them to a refinement
    /// (`refined.rs`), so neither engine checks them.
    pub fn drop_properties(&mut self, drop: impl Fn(&Property) -> bool) {
        self.properties.retain(|p| !drop(p));
    }

    /// The `can_reach` properties, which BFS decides and TLC does not check.
    pub fn reach_properties(&self) -> &[Reach] {
        &self.reach
    }

    pub fn now(&self) -> Option<VarId> {
        self.now
    }

    pub fn entity_ids(&self) -> impl Iterator<Item = EntId> {
        (0..self.entities.len()).map(EntId::at)
    }

    pub fn var_ids(&self) -> impl Iterator<Item = VarId> {
        (0..self.vars.len()).map(VarId::at)
    }

    pub fn action_ids(&self) -> impl Iterator<Item = ActId> {
        (0..self.actions.len()).map(ActId::at)
    }

    /// Column name of a column or proposition var, as views label it.
    pub fn var_name(&self, var: VarId) -> String {
        match &self.var(var).kind {
            VarKind::Column { column, .. } => column.clone(),
            VarKind::Prop { key, .. } => format!("__cmp:{key}"),
            VarKind::Exists(e) => format!("{}._exists", self.entity(*e).id),
            VarKind::Owner {
                child,
                parent,
                role,
                ..
            } => {
                let name = role.as_deref().unwrap_or(&self.entity(*parent).id);
                format!("{}._owner_{name}", self.entity(*child).id)
            }
            VarKind::Run { entity, usecase } => {
                format!("{}._run_{usecase}", self.entity(*entity).id)
            }
            VarKind::Raised {
                entity,
                event,
                handler: None,
            } => {
                format!("{}._raised_{event}", self.entity(*entity).id)
            }
            VarKind::Raised {
                entity,
                event,
                handler: Some(uc),
            } => {
                format!("{}._pending_{event}_{uc}", self.entity(*entity).id)
            }
            VarKind::Now => "now".to_string(),
        }
    }
}
