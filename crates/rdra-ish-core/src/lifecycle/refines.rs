//! The refinement check of a model pair (docs/theory/refinement.md, "What an
//! implementation must check", items 1 to 4 in their search form).
//!
//! `L` (the model with the `refines(...)` block) and `H` (the model it names) are built at the
//! same bounds, each entity of `H` at the slots of the entity of `L` it maps from. The state map
//! `π` is a variable projection (Definition P): each var of `H` reads one var of `L` with the
//! same domain, slot for slot, and `L`'s other vars are dropped. The label map `g` sends each
//! action of `L` to a use case of `H` or to a stutter. Then
//!
//! - (R-init) every initial state `s` of `L` has `π(s)` among `H`'s initial states, and
//! - (R-step) on a search of `L` (`I = Reach(L)`, Theorem R6a), every explored step `s →a t`
//!   has a step `π(s) →b π(t)` of `H` by an action of the use case `g(a) = b`, found among the
//!   moves `H`'s own successor function gives from `π(s)`, or `π(t) = π(s)` when `a` is a
//!   stutter.
//!
//! A stutter whose write set holds no var `π` reads meets its condition on every state
//! (Lemma P2): its steps are not compared, and the outcome counts it. The write set is the one
//! the successor is held to as it is written (`explore/successor.rs`), which is P2's frame.
//!
//! A failed step comes with the trace of `L` to its source and the step itself, and, per
//! Theorem R4, the image of that trace in `H` with the step it should have been.
//!
//! With a `.variant(...)`, the same search checks the side conditions of the liveness transfer
//! ("Liveness under a variant", R14′ and R15′): every step of a stutter that changes the state
//! lowers the variant (`VariantCh`, Lemma P3 with `I = Reach(L)`), every step of a mapped use
//! case that changes the state changes the image (`ImageMoves`), and every reached state whose
//! image can move in `H` can move (R15's deadlock condition).
//!
//! With an `.invariant(...)`, the refinement is also checked by Theorem R6 with that invariant,
//! action by action and not on a search: by z3 for any number of rows
//! (`prove::prove_refinement`, through `Pair::prove_local`), or, without z3, on the states of
//! the invariant at these bounds, enumerated without a search (`Pair::check_bounded`).

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU8;

use crate::model::{RefinesHigh, RefinesMap};

use super::build::constants::{Column, Constants};
use super::diag::has_errors;
use super::explore::Caps;
use super::expr::{State, StateSlice};
use super::narrow::id32;
use super::select::Scope;
use super::trace::{Change, Trace};
use super::types::{
    ActId, ActionOrigin, Bounds, Domain, EntId, Ints, InvText, Invariant, Ltl, LtlKind, Pred,
    Premise, Value, VarId, VarKind,
};
use super::{prove, Checks, ComponentRun, Fairness, PropertyVerdict, TransitionSystem};
use crate::location::LocatedSpan;
use crate::model::{
    CrossConstraintScope, EntityKey, RefinesDecl, RefinesLow, SemanticModel, TemporalFormula,
    TemporalProperty, UseCaseKey,
};

/// A pair that cannot be checked as written: a name the high-level model does not have, a
/// var of it nothing maps, two mapped columns of different domains, a use case of the
/// low-level model left unmapped, a construct the check does not cover yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// `RefinesUnknownName`, `RefinesUnmapped`, `RefinesDomainMismatch`, `RefinesUnsupported`
    /// or `RefinesModel`.
    pub name: &'static str,
    pub message: String,
    /// The pair of the block it is about, in the low-level model.
    pub site: Option<LocatedSpan>,
}

/// What a step of `L` maps to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    /// A step of this use case of `H`.
    Step { high: UseCaseKey, name: String },
    /// A stutter: `π(t) = π(s)`. `discharged` when its write set holds no var `π` reads, so
    /// that holds on every state (Lemma P2) and its steps are not compared.
    Stutter { discharged: bool },
}

/// The two systems and the mapping between them.
pub struct Pair {
    pub low: TransitionSystem,
    pub high: TransitionSystem,
    /// Per var of `H`, by index, the var of `L` it reads.
    source: Vec<VarId>,
    /// Per action of `L`, by index.
    labels: Vec<Label>,
    /// Per use case of `H` a step maps to, its actions.
    high_acts: HashMap<UseCaseKey, Vec<ActId>>,
    /// Per entity of `H`, by index, the entity of `L` its rows are read from.
    pub entity_of: Vec<EntId>,
    /// Per key of `H` by its owner var, the owner var of `L` (also in `source`).
    pub owner_of: Vec<(VarId, VarId)>,
    /// `.variant(...)`: per condition, the entity of `L` it counts the rows of and the
    /// condition, read on the row as the next `Bound`. Empty without a variant.
    variant: Vec<(EntId, Pred)>,
    /// `.invariant(...)`: per condition, its index in `low.invariants()`, where the build put
    /// it as a rule of `L` (every present row of its entity meets it). Empty without one.
    invariant: Vec<usize>,
    /// `L` and `H` at one instance per entity, with the invariant's rules, for the proof of
    /// `prove_local` and the checks of its output; `None` without an invariant, or when the
    /// system already has one instance.
    low_twin: Option<TransitionSystem>,
    high_twin: Option<TransitionSystem>,
    /// For an overlay (`overlays(...)`), each commit step: its use case and its actions in
    /// `L`. `check` reports one that no step takes. `None` for a `refines(...)` block.
    commits: Option<Vec<(String, Vec<ActId>)>>,
}

/// Why the check failed at a state or a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// An initial state of `L` whose image is not an initial state of `H`.
    Init,
    /// A step of `L` mapped to use case `high` that no step of `H` by it matches.
    Step { high: String },
    /// A stutter of `L` that changes the image.
    Stutter,
    /// A step of a stutter of `L` that changes the state and does not lower the variant: its
    /// value before and after.
    Variant { before: u64, after: u64 },
    /// A step of `L` mapped to use case `high` that changes the state of `L` and not the image
    /// (not `ImageMoves`); not an error, a reason the liveness transfer stops.
    Still { high: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// The action of `L`; empty for `Init`.
    pub action: String,
    /// The trace of `L` from an initial state, its last step the failing one (none for
    /// `Init`).
    pub trace: Trace,
    /// The labels of `H` the trace before the failing step maps to (R4): the use cases of its
    /// mapped steps, in order. Empty when `through` is set.
    pub image_trace: Vec<String>,
    /// The first step of the trace before the failing step that itself fails the check, as
    /// its number in the trace (from 1) and its action: R4 maps no trace through it, so the
    /// trace has no image in `H`.
    pub through: Option<(usize, String)>,
    /// The image of the failing step's source (of the initial state, for `Init`), as rows.
    pub image: String,
    /// What the failing step changes in the image, in `H`'s terms.
    pub image_change: Vec<Change>,
    /// The steps of `H` by the mapped use case from the source's image: what each changes.
    /// Empty when the use case is not enabled there.
    pub offered: Vec<Vec<Change>>,
}

/// What the check found.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub initial: usize,
    /// The states of `L` the search reached.
    pub states: usize,
    /// The steps of `L` read, self-loops and repeats included.
    pub steps: u64,
    /// The steps of a mapped use case, each matched with a step of `H` (or found unmatched).
    pub mapped: u64,
    /// The steps of a stutter whose image was compared.
    pub compared: u64,
    /// The steps of a discharged stutter, not compared (Lemma P2).
    pub discharged_steps: u64,
    /// The actions of `L` discharged by their write set, by name.
    pub discharged: Vec<String>,
    /// The search reached every reachable state of `L`.
    pub complete: bool,
    /// Why the search stopped early, when it did.
    pub stopped: Option<String>,
    /// At most one per action of `L` (and one for the initial states), the first found.
    pub failures: Vec<Failure>,
    /// With a `.variant(...)`, its check and the side conditions of the liveness transfer.
    pub live: Option<LiveSide>,
    /// With a `.variant(...)`, or for an overlay on a complete search, the first reached state of
    /// `L` that no step leaves while its image can move in `H`.
    pub stuck: Option<Stuck>,
    /// For an overlay, the use cases of its commit steps that no step of the search takes: the
    /// refinement holds of them trivially (D5), so `L` is not what the overlay meant.
    pub never_runs: Vec<String>,
}

/// What the search of `L` found of the variant and the side conditions of the liveness
/// transfer (docs/theory/refinement.md, "Liveness under a variant").
#[derive(Clone, Debug, Default)]
pub struct LiveSide {
    /// The steps of a stutter that change the state, each held to the variant.
    pub stutter_steps: u64,
    /// The least and the greatest value of the variant on the reached states.
    pub range: (u64, u64),
    /// At most one per action of `L`: a step of a stutter that changes the state and does not
    /// lower the variant (`FailureKind::Variant`). The variant counts rows, so it never goes
    /// below zero.
    pub variant_failures: Vec<Failure>,
    /// The first step of a mapped use case that changes the state and not the image
    /// (`FailureKind::Still`).
    pub still: Option<Failure>,
}

impl LiveSide {
    /// `VariantCh`: every changing stutter step lowers the variant.
    pub fn variant_ok(&self) -> bool {
        self.variant_failures.is_empty()
    }
}

/// A reached state of `L` with no step to another state, whose image has one in `H`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stuck {
    /// The trace of `L` to it.
    pub trace: Trace,
    pub image: String,
    /// The use cases of `H` with a step from the image to another state.
    pub high: Vec<String>,
}

impl Outcome {
    /// `L` refines `H` under the mapping, at these bounds.
    pub fn refines(&self) -> bool {
        self.complete && self.failures.is_empty()
    }
}

/// What `H`'s own search decided of one of its checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HighVerdict {
    /// It holds on every reachable state (every reachable step, for an `after`) of `H`.
    Holds,
    /// `H` breaks it: the violation, with its trace in `H`.
    Broken(Box<super::StateDiag>),
    /// The search of `H` stopped at a cap before it found a violation.
    Undecided,
}

/// The steps of `L` an `after` assertion of `H` lands on (Corollary R3a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AfterOn {
    /// The use case of `H` it is on.
    pub use_case: String,
    /// The actions of `L` mapped to that use case.
    pub low: Vec<String>,
}

/// A state rule (`after: None`) or an `after` assertion of `H`, and `H`'s verdict on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighCheck {
    pub name: String,
    pub after: Option<AfterOn>,
    pub verdict: HighVerdict,
}

/// Why a property of `H` is not transferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// `can_reach`: never transfers (`RefinementExample.lean::lost_canReach`).
    CanReach,
}

/// An `always`, `stable`, `unchanged` or `precedes` of `H`, and `H`'s verdict on it. One that
/// holds transfers with the refinement alone: `always` read through `π` on every reachable
/// state of `L` (R2), `stable` and `unchanged` on every step of `L`, a stutter included (R3,
/// both hold of a step that leaves the image as it was), `precedes` on every finite trace of
/// `L` (R4a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropCheck {
    pub name: String,
    pub kind: LtlKind,
    pub verdict: HighVerdict,
}

/// What `H`'s verdicts say of `L` (`Pair::transfer`).
#[derive(Clone, Debug)]
pub struct Transfer {
    /// `L ⊑ʳ_{π,g} H` at these bounds: the outcome of `check` passed.
    pub refines: bool,
    /// The states of `H` its search reached.
    pub states: usize,
    /// The search of `H` reached every reachable state.
    pub complete: bool,
    /// `H`'s state rules, then its `after` assertions, by name.
    pub checks: Vec<HighCheck>,
    /// `H`'s `always`, `stable`, `unchanged` and `precedes` properties.
    pub props: Vec<PropCheck>,
    /// `H`'s `eventually` and `leads_to` properties, and what each says of `L`.
    pub live: Vec<LiveCheck>,
    /// `H`'s `can_reach` goals, which are decided on `L` itself.
    pub kept: Vec<(String, Kept)>,
}

/// An `eventually` or `leads_to` of `H`, its verdict, and whether it transfers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveCheck {
    pub name: String,
    /// It has a `.fair(...)`; `verdict` is decided without it.
    pub fair: bool,
    /// `H`'s verdict under `WF_vars(Next)` alone, its `.fair` dropped.
    pub verdict: HighVerdict,
    pub transfer: Result<LiveForm, LiveKept>,
}

/// What a transferred liveness property says of `L`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveForm {
    /// It holds of `L` under `L`'s `WF_vars(Next)` (R15′, `leadsTo_map_wfNext_ch`).
    WfNext,
    /// It holds of every behaviour of `L` that changes state infinitely often (R14′,
    /// `leadsTo_map_ch`): `L` can stop where `H` can move, so not under `WF_vars(Next)`.
    Changing,
}

/// Why an `eventually` or `leads_to` of `H` does not transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveKept {
    /// The block declares no `.variant(...)`.
    NoVariant,
    /// A changing stutter step does not lower the variant.
    VariantFails,
    /// A changing step of a mapped use case leaves the image unchanged.
    Still,
    /// `H` breaks it under `WF_vars(Next)`, and it has no `.fair`.
    Broken,
    /// `H` breaks it without its `.fair(...)`; a verdict under `Fair_P` needs a correspondence
    /// between the instances of the two models (R13), which `refines` does not have.
    NeedsFair,
    /// `H`'s search stopped at a cap, or did not decide it.
    Undecided,
    /// The search of `L` stopped at a cap, so the variant and the side conditions were read on
    /// part of it (the refinement itself holds by the invariant).
    SearchStopped,
}

/// The name of the property the `i`-th condition of `.variant(...)` (`.invariant(...)`) is built
/// as; no property id has a space.
fn condition_name(what: &str, i: usize) -> String {
    format!("refines {what} {i}")
}

/// `low` with each condition of its `.variant(...)` and `.invariant(...)` as the operand of a
/// property `always(cond)` over the condition's entity, so the build reads the condition as it
/// reads a property's operand on a row (D21). `conditioned` takes the properties out again.
fn with_conditions(low: &SemanticModel, decl: &RefinesDecl) -> SemanticModel {
    let mut model = low.clone();
    let terms = (decl.variant.iter().enumerate()).map(|(i, t)| (condition_name("variant", i), t));
    let terms = terms.chain(
        (decl.invariant.iter().enumerate()).map(|(i, t)| (condition_name("invariant", i), t)),
    );
    for (id, term) in terms {
        model.temporal_properties.push(TemporalProperty {
            id,
            label: term.text.clone(),
            formula: TemporalFormula::Always(term.cond.clone()),
            scope: vec![term.entity],
            scope_semantics: CrossConstraintScope::GlobalProduct,
            global: false,
            fair: Vec::new(),
            present_goal: false,
            site: term.site.clone(),
        });
    }
    model
}

/// Takes the conditions of the block out of the properties `with_conditions` built them as: the
/// variant's, as (entity, condition); the invariant's, pushed as rules of `ts`, by index; and the
/// conditions that read no entity of the lifecycle, with what they are of.
#[allow(clippy::type_complexity)]
fn conditioned<'d>(
    ts: &mut TransitionSystem,
    decl: &'d RefinesDecl,
) -> (
    Vec<(EntId, Pred)>,
    Vec<usize>,
    Vec<(&'static str, &'d crate::model::VariantTerm)>,
) {
    let (mut variant, mut invariant, mut unread) = (Vec::new(), Vec::new(), Vec::new());
    let terms = (decl.variant.iter().enumerate()).map(|(i, t)| ("variant", i, t));
    let terms = terms.chain((decl.invariant.iter().enumerate()).map(|(i, t)| ("invariant", i, t)));
    for (what, i, term) in terms {
        let name = condition_name(what, i);
        let built =
            (ts.properties.iter().position(|p| p.name == name)).map(|k| ts.properties.remove(k));
        let Some(p) = built.filter(|p| p.binders.len() == 1) else {
            unread.push((what, term));
            continue;
        };
        let Ltl::Always(pred) = p.formula else {
            unreachable!("built as `always`")
        };
        match what {
            "variant" => variant.push((p.binders[0], pred)),
            _ => {
                invariant.push(ts.invariants.len());
                ts.invariants.push(Invariant {
                    name: term.text.clone(),
                    binders: p.binders,
                    body: pred,
                    premises: vec![Premise::rows()],
                    text: InvText::Check(term.text.clone()),
                    label: None,
                    site: p.site,
                });
            }
        }
    }
    (variant, invariant, unread)
}

/// Why the bounded check by the invariant failed (`Pair::check_bounded`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalKind {
    /// An initial state of `L` outside the invariant.
    InitOutside,
    /// A step from a state of the invariant to a state outside it.
    Leaves,
    /// A step of `L` mapped to use case `high` from a state of the invariant that no step of
    /// `H` by it matches: (a) of Definition P.
    Step { high: String },
    /// A stutter from a state of the invariant that changes the image: (b).
    Stutter,
}

/// A failure of the bounded check: the state of `L` and, for a step, the action and the state
/// it reaches, each as rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFailure {
    pub kind: LocalKind,
    /// The action of `L`; empty for `InitOutside`.
    pub action: String,
    pub state: String,
    pub next: String,
}

/// What the check by the invariant on its states at these bounds found
/// (`Pair::check_bounded`): Theorem R6 with `I` the states that meet the invariant, at these
/// bounds, read on every one of them, reached or not.
#[derive(Clone, Debug, Default)]
pub struct Bounded {
    /// The states the check ranges over (`Pair::universe`), and those that meet the invariant.
    pub universe: usize,
    pub states: usize,
    /// The moves read from the states of the invariant.
    pub moves: u64,
    /// The universe was within the cap, so every state of it was read.
    pub complete: bool,
    /// (R-init) held on every initial state.
    pub init: bool,
    /// At most one per action of `L` and kind (and one for the initial states), the first found.
    pub failures: Vec<LocalFailure>,
}

impl Bounded {
    /// `L ⊑ʳ_{π,g} H` at these bounds by Theorem R6.
    pub fn refines(&self) -> bool {
        self.complete && self.init && self.failures.is_empty()
    }
}

/// The most states of the universe of `check_bounded` the translation validation of
/// `prove_local` reads.
const UNIVERSE_TV: usize = 200_000;

/// A bounded check that skips its closure (`Leaves`), for the consistency check's plant only.
fn planted_open() -> bool {
    crate::lifecycle::planted::dropped("refines_inv_open")
}

impl Transfer {
    /// The checks of `H` that hold of `L` read through `π`: those `H` holds, when `L` refines
    /// `H`; none otherwise.
    pub fn transferred(&self) -> impl Iterator<Item = &HighCheck> {
        (self.checks.iter()).filter(move |c| self.refines && c.verdict == HighVerdict::Holds)
    }

    /// The `always`, `stable`, `unchanged` and `precedes` properties of `H` that hold of `L`
    /// read through `π`: those `H` holds, when `L` refines `H`; none otherwise.
    pub fn props_transferred(&self) -> impl Iterator<Item = &PropCheck> {
        (self.props.iter()).filter(move |c| self.refines && c.verdict == HighVerdict::Holds)
    }

    /// The `eventually` and `leads_to` properties of `H` that hold of `L` read through `π`, and
    /// in which form; none when `L` does not refine `H`.
    pub fn live_transferred(&self) -> impl Iterator<Item = (&LiveCheck, LiveForm)> {
        (self.live.iter()).filter_map(move |c| match (self.refines, c.transfer) {
            (true, Ok(form)) => Some((c, form)),
            _ => None,
        })
    }
}

/// The mapping an overlay (`overlays(...)`) stands for: the pairs its `.implements(...)`
/// clauses wrote, and an identity map of each entity of `H`'s lifecycle and each of its columns
/// to the one of `L` with the same name. `L` is `H` with the delta added, so each is there. The
/// use cases `.implements(...)` does not name are mapped where `Pair::build` labels the actions.
fn layered(low: &SemanticModel, high: &SemanticModel, decl: &RefinesDecl) -> RefinesDecl {
    let mut maps = decl.maps.clone();
    let site = decl.site.clone();
    for (hk, he) in &high.entities {
        if high.publication.is_published(hk) {
            continue;
        }
        let Some((lk, le)) = low.entities.iter().find(|(_, e)| e.id == he.id) else {
            continue;
        };
        maps.push(RefinesMap {
            low: RefinesLow::Entity(lk),
            high: Some(RefinesHigh {
                parts: vec![he.id.clone()],
            }),
            site: site.clone(),
        });
        for c in &he.columns {
            if le.columns.iter().any(|lc| lc.name == c.name) {
                maps.push(RefinesMap {
                    low: RefinesLow::Column(lk, c.name.clone()),
                    high: Some(RefinesHigh {
                        parts: vec![he.id.clone(), c.name.clone()],
                    }),
                    site: site.clone(),
                });
            }
        }
    }
    RefinesDecl {
        maps,
        ..decl.clone()
    }
}

/// What each use case of `L` maps to: its target in `H`, or `None` for a stutter, and where the
/// pair was written. An overlay maps each use case it does not name by name, when `H` has steps of
/// it, and as a stutter otherwise: a use case of the delta, or one `H` never takes a step of.
fn use_case_map(
    low: &SemanticModel,
    decl: &RefinesDecl,
    high: &SemanticModel,
    h: &TransitionSystem,
) -> HashMap<UseCaseKey, (Option<String>, Option<LocatedSpan>)> {
    let mut map_of = HashMap::new();
    for m in &decl.maps {
        if let RefinesLow::UseCase(u) = &m.low {
            map_of.insert(*u, (m.high.as_ref().map(|h| h.text()), m.site.clone()));
        }
    }
    if decl.layer.is_some() {
        for (uk, u) in &low.use_cases {
            if map_of.contains_key(&uk) {
                continue;
            }
            let steps_in_h = high.use_cases.iter().any(|(hk, hu)| {
                hu.id == u.id
                    && h.action_ids().any(|a| {
                        matches!(&h.actions()[a.index()].origin,
                            ActionOrigin::UseCase { uc, .. } if *uc == hk)
                    })
            });
            map_of.insert(uk, (steps_in_h.then(|| u.id.clone()), decl.site.clone()));
        }
    }
    map_of
}

/// The mapping of an overlay written out, as the `.maps(...)` and `.stutter(...)` calls of the
/// `refines(...)` block that gives the same verdict on the elaborated model: every entity and
/// column mapped to the one of the same name, and every use case. Each is `(low, high)`, with
/// `None` for a stutter. Names are in model order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub entities: Vec<String>,
    pub columns: Vec<(String, String)>,
    pub use_cases: Vec<(String, Option<String>)>,
}

/// `decl`'s mapping written out (`Written`), or `None` for a `refines(...)` block, which writes
/// its own.
pub fn written_mapping(
    low: &SemanticModel,
    decl: &RefinesDecl,
    high: &SemanticModel,
    bounds: &Bounds,
) -> Option<Written> {
    decl.layer.as_ref()?;
    let decl = layered(low, high, decl);
    let h = TransitionSystem::build(high, high_bounds(low, &decl, bounds), &Scope::ALL).ts;
    let mut written = Written::default();
    for m in &decl.maps {
        let Some(hn) = &m.high else {
            continue;
        };
        match &m.low {
            RefinesLow::Entity(_) => written.entities.push(hn.text()),
            RefinesLow::Column(..) | RefinesLow::UseCase(_) => {}
        }
    }
    // Each column of `H` that has a state variable there: the others map nothing.
    for hv in h.var_ids() {
        if let VarKind::Column { entity, column, .. } = &h.var(hv).kind {
            let name = format!("{}.{column}", h.entity(*entity).id);
            written.columns.push((name.clone(), name));
        }
    }
    let map_of = use_case_map(low, &decl, high, &h);
    for (uk, u) in &low.use_cases {
        if let Some((target, _)) = map_of.get(&uk) {
            written.use_cases.push((u.id.clone(), target.clone()));
        }
    }
    Some(written)
}

/// The bounds `H` is built at: `low`'s, with each entity of `H` at the slots of the entity of
/// `L` it maps from.
fn high_bounds(low: &SemanticModel, decl: &RefinesDecl, bounds: &Bounds) -> Bounds {
    let mut per_entity = std::collections::BTreeMap::new();
    for m in &decl.maps {
        if let (RefinesLow::Entity(e), Some(h)) = (&m.low, &m.high) {
            let n: NonZeroU8 = bounds.of(&low.entities[*e].id);
            if n != bounds.instances {
                per_entity.insert(h.text(), n);
            }
        }
    }
    Bounds {
        instances: bounds.instances,
        int_max: bounds.int_max,
        per_entity,
    }
}

/// The columns the block maps, each of `low` with the one of `high` it stands for.
fn same_columns(high: &SemanticModel, decl: &RefinesDecl) -> Vec<(Column, Column)> {
    let pair = |m: &RefinesMap| {
        let (RefinesLow::Column(lk, lc), Some(hn)) = (&m.low, &m.high) else {
            return None;
        };
        let [he, hc] = hn.parts.as_slice() else {
            return None;
        };
        let (hk, _) = high.entities.iter().find(|(_, e)| &e.id == he)?;
        Some(((*lk, lc.clone()), (hk, hc.clone())))
    };
    decl.maps.iter().filter_map(pair).collect()
}

impl Pair {
    /// The numbers both systems hold.
    pub fn ints(&self) -> &Ints {
        self.low.ints()
    }

    /// Builds both systems at `bounds` (the low-level model's) and the mapping between them.
    pub fn build(
        low: &SemanticModel,
        decl: &RefinesDecl,
        high: &SemanticModel,
        bounds: Bounds,
    ) -> Result<Pair, Vec<Problem>> {
        let at = |name: &'static str, message: String, site: &Option<LocatedSpan>| Problem {
            name,
            message,
            site: site.clone(),
        };
        // An overlay's block names the pairs of its steps only: the rest is the identity.
        let derived;
        let decl = match decl.layer {
            Some(_) => {
                derived = layered(low, high, decl);
                &derived
            }
            None => decl,
        };
        let block = &decl.site;
        let hb = high_bounds(low, decl, &bounds);
        let plain = decl.variant.is_empty() && decl.invariant.is_empty();
        let low_model = match plain {
            true => None,
            false => Some(with_conditions(low, decl)),
        };
        let low_read = low_model.as_ref().unwrap_or(low);
        let same = same_columns(high, decl);
        let (of_low, of_high) = Constants::of_both((low_read, high), &same, bounds.int_max);
        let built_low = TransitionSystem::build_with(low_read, bounds.clone(), of_low.clone());
        let built_high = TransitionSystem::build_with(high, hb, of_high.clone());
        let mut problems = Vec::new();
        for (built, which) in [
            (&built_low, "this model"),
            (&built_high, "the refined model"),
        ] {
            if let Some(d) = built
                .diags
                .iter()
                .find(|d| d.diag.severity() == super::Severity::Error)
            {
                problems.push(at(
                    "RefinesModel",
                    format!(
                        "the lifecycle of {which} does not build: {}; run `check` on it",
                        d.diag.name(&[])
                    ),
                    block,
                ));
            }
        }
        if has_errors(&built_low.diags) || has_errors(&built_high.diags) {
            return Err(problems);
        }
        let (mut l, h) = (built_low.ts, built_high.ts);
        let (variant, invariant, unread) = conditioned(&mut l, decl);
        for (what, term) in unread {
            problems.push(at(
                "RefinesUnsupported",
                format!(
                    "the {what}'s condition `{}` reads no entity of this model's lifecycle",
                    term.text
                ),
                &term.site,
            ));
        }
        // The twins at one instance, for the proof by the invariant.
        let one = bounds.at(NonZeroU8::MIN);
        let (low_twin, high_twin) = match (&low_model, decl.invariant.is_empty()) {
            (Some(m), false) => {
                let lt = (l.most_slots() > 1).then(|| {
                    let mut t = TransitionSystem::build_with(m, one.clone(), of_low).ts;
                    conditioned(&mut t, decl);
                    t
                });
                let ht = (h.most_slots() > 1)
                    .then(|| TransitionSystem::build_with(high, one.clone(), of_high).ts);
                (lt, ht)
            }
            _ => (None, None),
        };
        for (ts, which) in [(&l, "this model"), (&h, "the refined model")] {
            if ts.now().is_some() {
                problems.push(at(
                    "RefinesUnsupported",
                    format!("{which} reads `now`, which `refines` does not map yet"),
                    block,
                ));
            }
        }

        // The entities: each of `H`'s from exactly one of `L`'s.
        let l_ent = |k: EntityKey| l.entity_ids().find(|e| l.entity(*e).key == k);
        let mut entity_of: Vec<Option<EntId>> = vec![None; h.entities().len()];
        // The entities of `L` the loop leaves unmapped because they are published to other models.
        let mut outside: HashSet<String> = HashSet::new();
        for m in &decl.maps {
            let (RefinesLow::Entity(lk), Some(hn)) = (&m.low, &m.high) else {
                continue;
            };
            let name = hn.text();
            let Some(he) = h.entity_ids().find(|e| h.entity(*e).id == name) else {
                let what = match high.entities.values().any(|e| e.id == name) {
                    true => "an entity outside its lifecycle (published to other models)",
                    false => "no such entity",
                };
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has {what}: `{name}`"),
                    &m.site,
                ));
                continue;
            };
            let Some(le) = l_ent(*lk) else {
                let id = &low.entities[*lk].id;
                outside.insert(id.clone());
                let message = match decl.layer {
                    Some(_) => format!(
                        "this overlay publishes `{id}` to other models, and `{id}` is an entity of the app model, whose lifecycle `refines` compares: an overlay publishes the entities it adds, not the app model's"
                    ),
                    None => format!(
                        "`{id}` of this model is outside its lifecycle (published to other models)"
                    ),
                };
                problems.push(at("RefinesUnsupported", message, &m.site));
                continue;
            };
            if entity_of[he.index()].replace(le).is_some() {
                problems.push(at(
                    "RefinesUnmapped",
                    format!("entity `{name}` of the refined model is mapped from two entities"),
                    &m.site,
                ));
            }
        }
        for he in h.entity_ids() {
            if entity_of[he.index()].is_some() {
                continue;
            }
            let id = &h.entity(he).id;
            // An overlay maps each entity of the app model to the one of its own name, so it
            // writes no `.maps(...)`; the loop above has said why one of them is not mapped.
            let message = match decl.layer {
                Some(_) if outside.contains(id) => continue,
                Some(_) => format!(
                    "entity `{id}` of the app model has no entity of its name in the lifecycle of this overlay"
                ),
                None => format!(
                    "entity `{id}` of the refined model is not mapped: add `.maps(<entity of this model>, {id})`"
                ),
            };
            problems.push(at("RefinesUnmapped", message, block));
        }

        // The columns: `(H entity id, H column) -> (L entity, L column, site)`.
        let mut column_of: HashMap<(String, String), (EntityKey, String, Option<LocatedSpan>)> =
            HashMap::new();
        for m in &decl.maps {
            let (RefinesLow::Column(lk, lc), Some(hn)) = (&m.low, &m.high) else {
                continue;
            };
            let [he, hc] = hn.parts.as_slice() else {
                continue;
            };
            let Some((_, hent)) = high.entities.iter().find(|(_, e)| &e.id == he) else {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has no entity `{he}`"),
                    &m.site,
                ));
                continue;
            };
            if !hent.columns.iter().any(|c| &c.name == hc) {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("entity `{he}` of the refined model has no column `{hc}`"),
                    &m.site,
                ));
                continue;
            }
            let from = h.entity_ids().find(|e| &h.entity(*e).id == he);
            let ent_ok = from
                .and_then(|e| entity_of[e.index()])
                .is_none_or(|le| l.entity(le).key == *lk);
            if !ent_ok {
                problems.push(at(
                    "RefinesUnmapped",
                    format!(
                        "`{}.{lc}` maps to a column of `{he}`, which is mapped from another entity",
                        low.entities[*lk].id
                    ),
                    &m.site,
                ));
                continue;
            }
            if column_of
                .insert((he.clone(), hc.clone()), (*lk, lc.clone(), m.site.clone()))
                .is_some()
            {
                problems.push(at(
                    "RefinesUnmapped",
                    format!("column `{he}.{hc}` of the refined model is mapped from two columns"),
                    &m.site,
                ));
            }
        }

        // Every var of `H` reads one of `L`.
        let mut source: Vec<Option<VarId>> = vec![None; h.vars().len()];
        let mut owner_of = Vec::new();
        for hv in h.var_ids() {
            let decl_h = h.var(hv);
            let mapped = |e: EntId| entity_of[e.index()];
            match &decl_h.kind {
                VarKind::Exists(e) => {
                    if let Some(le) = mapped(*e) {
                        source[hv.index()] = Some(l.entity(le).exists);
                    }
                }
                VarKind::Column { entity, column, .. } => {
                    let he = &h.entity(*entity).id;
                    let Some((lk, lc, site)) = column_of.get(&(he.clone(), column.clone())) else {
                        problems.push(at(
                            "RefinesUnmapped",
                            format!(
                                "column `{he}.{column}` of the refined model is not mapped: add `.maps(<entity>.<column> of this model, {he}.{column})`"
                            ),
                            block,
                        ));
                        continue;
                    };
                    let found = l.var_ids().find(|v| {
                        matches!(&l.var(*v).kind, VarKind::Column { entity: le, column: c, .. }
                            if l.entity(*le).key == *lk && c == lc)
                    });
                    let lid = &low.entities[*lk].id;
                    let Some(lv) = found else {
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!(
                                "`{lid}.{lc}` has no state variable in this model (no use case or rule reads or writes it), and `{he}.{column}` has one in the refined model"
                            ),
                            site,
                        ));
                        continue;
                    };
                    let decl_l = l.var(lv);
                    if decl_l.domain != decl_h.domain || decl_l.base != decl_h.base {
                        let start = |model: &SemanticModel, entity: EntityKey, column: &str| {
                            let columns = &model.entities[entity].columns;
                            let ranged = columns.iter().any(|c| {
                                c.name == column && c.range.is_some() && c.default_val.is_none()
                            });
                            ranged.then_some(
                                ": a column with a `@range` starts at the lowest number of it, so give both the same lowest number",
                            )
                        };
                        let ranged = (decl_l.domain == decl_h.domain)
                            .then(|| {
                                start(low, *lk, lc).or_else(|| {
                                    start(high, h.entity(*entity).key, column)
                                })
                            })
                            .flatten()
                            .unwrap_or_default();
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!(
                                "`{lid}.{lc}` ({}) and `{he}.{column}` ({}) have different domains or defaults{ranged}",
                                domain_text(&decl_l.domain, decl_l.base),
                                domain_text(&decl_h.domain, decl_h.base)
                            ),
                            site,
                        ));
                        continue;
                    }
                    source[hv.index()] = Some(lv);
                }
                VarKind::Owner {
                    child,
                    parent,
                    role,
                    ..
                } => {
                    let (Some(lc), Some(lp)) = (mapped(*child), mapped(*parent)) else {
                        continue;
                    };
                    let found: Vec<VarId> = (l.var_ids())
                        .filter(|v| {
                            matches!(&l.var(*v).kind, VarKind::Owner { child: c, parent: p, role: r, .. }
                                if *c == lc && *p == lp && r == role)
                        })
                        .collect();
                    let name = format!(
                        "the key of `{}` to `{}`{}",
                        h.entity(*child).id,
                        h.entity(*parent).id,
                        role.as_ref().map_or(String::new(), |r| format!(" (role {r})"))
                    );
                    let [lv] = found.as_slice() else {
                        problems.push(at(
                            "RefinesUnmapped",
                            format!(
                                "{name} in the refined model has {} matching key in this model, between the entities they map from",
                                if found.is_empty() { "no" } else { "more than one" }
                            ),
                            block,
                        ));
                        continue;
                    };
                    let same = match (&decl_h.domain, &l.var(*lv).domain) {
                        (
                            Domain::Instance { optional: a, .. },
                            Domain::Instance { optional: b, .. },
                        ) => a == b,
                        _ => false,
                    };
                    if !same {
                        problems.push(at(
                            "RefinesDomainMismatch",
                            format!("{name} is `.optional()` on one side only"),
                            block,
                        ));
                        continue;
                    }
                    source[hv.index()] = Some(*lv);
                    owner_of.push((hv, *lv));
                }
                VarKind::Prop { entity, key } => problems.push(at(
                    "RefinesUnsupported",
                    format!(
                        "the refined model drives the comparison `{key}` of `{}`, which `refines` does not map yet",
                        h.entity(*entity).id
                    ),
                    block,
                )),
                VarKind::Run { usecase, .. } => problems.push(at(
                    "RefinesUnsupported",
                    format!("the refined model splits use case `{usecase}` into transactions, which `refines` does not map yet"),
                    block,
                )),
                VarKind::Raised { event, .. } => problems.push(at(
                    "RefinesUnsupported",
                    format!("the refined model tracks event `{event}`, which `refines` does not map yet"),
                    block,
                )),
                VarKind::Now => {}
            }
        }

        // The use cases: each action of `L` maps to a use case of `H` or is a stutter.
        let map_of = use_case_map(low, decl, high, &h);
        // The vars `π` reads, for Lemma P2.
        let read: HashSet<VarId> = source.iter().flatten().copied().collect();
        let mut labels = Vec::new();
        let mut high_acts: HashMap<UseCaseKey, Vec<ActId>> = HashMap::new();
        let mut unmapped: Vec<UseCaseKey> = Vec::new();
        for action in l.actions() {
            let ActionOrigin::UseCase { uc, step, .. } = &action.origin else {
                // The clock, refused above.
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            let Some((target, site)) = map_of.get(uc) else {
                if !unmapped.contains(uc) {
                    unmapped.push(*uc);
                    let id = &low.use_cases[*uc].id;
                    problems.push(at(
                        "RefinesUnmapped",
                        format!(
                            "use case `{id}` of this model is not mapped: add `.maps({id}, <use case of the refined model>)` or `.stutter({id})`"
                        ),
                        block,
                    ));
                }
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            let Some(target) = target else {
                let writes = l.action_writes(action);
                let discharged = !read.iter().any(|v| writes.contains(v));
                labels.push(Label::Stutter { discharged });
                continue;
            };
            let Some((hk, _)) = high.use_cases.iter().find(|(_, u)| &u.id == target) else {
                problems.push(at(
                    "RefinesUnknownName",
                    format!("the refined model has no use case `{target}`"),
                    site,
                ));
                labels.push(Label::Stutter { discharged: false });
                continue;
            };
            if step.is_some() {
                problems.push(at(
                    "RefinesUnsupported",
                    format!(
                        "use case `{}` of this model runs as several transactions; `refines` maps such a use case only to `.stutter(...)` yet",
                        low.use_cases[*uc].id
                    ),
                    site,
                ));
            }
            let acts = high_acts.entry(hk).or_insert_with(|| {
                (h.action_ids())
                    .filter(|a| matches!(&h.actions()[a.index()].origin, ActionOrigin::UseCase { uc, .. } if *uc == hk))
                    .collect()
            });
            if acts.is_empty() {
                problems.push(at(
                    "RefinesUnknownName",
                    format!(
                        "use case `{target}` of the refined model writes no state, so no step of it can match"
                    ),
                    site,
                ));
            }
            labels.push(Label::Step {
                high: hk,
                name: target.clone(),
            });
        }
        // A mapping of a use case `L` has no action for maps nothing: only the name is checked.
        for m in &decl.maps {
            if let (RefinesLow::UseCase(_), Some(hn)) = (&m.low, &m.high) {
                let t = hn.text();
                if !high.use_cases.values().any(|u| u.id == t)
                    && !problems.iter().any(|p| p.site == m.site)
                {
                    problems.push(at(
                        "RefinesUnknownName",
                        format!("the refined model has no use case `{t}`"),
                        &m.site,
                    ));
                }
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        let commits = decl.layer.as_ref().map(|layer| {
            (layer.implements.iter())
                .map(|imp| {
                    let acts = (l.action_ids())
                        .filter(|a| {
                            matches!(&l.actions()[a.index()].origin,
                                ActionOrigin::UseCase { uc, .. } if *uc == imp.commit)
                        })
                        .collect();
                    (low.use_cases[imp.commit].id.clone(), acts)
                })
                .collect()
        });
        Ok(Pair {
            commits,
            source: source
                .into_iter()
                .map(|v| v.expect("every var is mapped"))
                .collect(),
            labels,
            high_acts,
            entity_of: entity_of
                .into_iter()
                .map(|e| e.expect("every entity is mapped"))
                .collect(),
            owner_of,
            variant,
            invariant,
            low_twin,
            high_twin,
            low: l,
            high: h,
        })
    }

    /// The variant at `s`: the present rows of each condition's entity that meet it, summed.
    /// `None` without a `.variant(...)`.
    pub fn variant_value(&self, s: &StateSlice) -> Option<u64> {
        (!self.variant.is_empty()).then(|| {
            (self.variant.iter())
                .map(|(e, cond)| self.low.count_rows(*e, cond, s) as u64)
                .sum()
        })
    }

    /// The var of `L` the var `hv` of `H` reads: `ι(hv)` of Definition P.
    pub fn source_of(&self, hv: VarId) -> VarId {
        self.source[hv.index()]
    }

    /// The label of each action of `L`.
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }

    /// The block declares an `.invariant(...)`.
    pub fn has_invariant(&self) -> bool {
        !self.invariant.is_empty()
    }

    /// `s` meets the invariant: every present row of each condition's entity meets it.
    pub fn invariant_holds(&self, s: &StateSlice) -> bool {
        (self.invariant.iter()).all(|&i| {
            let inv = &self.low.invariants()[i];
            let e = inv.binders[0];
            self.low.count_rows(e, &inv.body, s) == self.low.count_rows(e, &Pred::True, s)
        })
    }

    /// `H` at one instance per entity, when the block has an invariant and `H` more slots.
    pub fn high_twin(&self) -> Option<&TransitionSystem> {
        self.high_twin.as_ref()
    }

    /// What each action of `L` maps to, for `prove::prove_refinement`.
    #[cfg(not(kani))]
    pub fn targets(&self) -> Vec<prove::Target> {
        (self.labels.iter())
            .map(|l| match l {
                Label::Step { high, .. } => prove::Target::Step(self.high_acts[high].clone()),
                Label::Stutter { discharged: true } => prove::Target::Discharged,
                Label::Stutter { discharged: false } => prove::Target::Stutter,
            })
            .collect()
    }

    /// Theorem R6 with the invariant, by z3, for any number of rows
    /// (`prove::prove_refinement`): the invariant proved inductive, then (R-init) and
    /// Definition P per action under it.
    #[cfg(not(kani))]
    pub fn prove_local<S: prove::Solver + Send>(
        &self,
        solvers: &mut [S],
        options: prove::ProveOptions,
    ) -> Result<prove::Refinement, prove::SolverError> {
        let targets = self.targets();
        let project = |s: &StateSlice| self.project(s);
        let universe = |f: &mut dyn FnMut(&StateSlice)| match self.universe() <= UNIVERSE_TV {
            true => {
                self.each_state(f);
                true
            }
            false => false,
        };
        let spec = prove::Spec {
            universe: &universe,
            low: &self.low,
            high: &self.high,
            low_twin: self.low_twin.as_ref(),
            high_twin: self.high_twin.as_ref(),
            source: &self.source,
            entity_of: &self.entity_of,
            targets: &targets,
            invariant: &self.invariant,
            project: &project,
        };
        prove::prove_refinement(&spec, solvers, options)
    }

    /// Per entity of `L`, the rows a slot of it may hold in the states the bounded check ranges
    /// over: absent with every var at its base, present with any value of each var, or deleted
    /// with its columns at base and its other vars (keys, marks) at any value. Each row is the
    /// value of each of the entity's vars, in `var_ids` order.
    fn row_options(&self) -> Vec<(Vec<VarId>, Vec<Vec<Value>>)> {
        let l = &self.low;
        (l.entity_ids())
            .map(|e| {
                let decl = l.entity(e);
                let vars: Vec<VarId> = (l.var_ids())
                    .filter(|v| l.var_entity(*v) == Some(e))
                    .collect();
                let mut rows = Vec::new();
                for ex in [Value::ABSENT, Value::PRESENT, Value::DELETED] {
                    let mut partial: Vec<Vec<Value>> = vec![Vec::new()];
                    for &v in &vars {
                        let d = &l.var(v).domain;
                        let any = match ex {
                            _ if v == decl.exists => vec![ex],
                            Value::ABSENT => vec![l.var(v).base],
                            Value::DELETED if decl.columns.contains(&v) => vec![l.var(v).base],
                            _ => (0..d.size(l)).map(Value::at).collect(),
                        };
                        partial = (partial.into_iter())
                            .flat_map(|p| {
                                any.iter().map(move |x| {
                                    let mut p = p.clone();
                                    p.push(*x);
                                    p
                                })
                            })
                            .collect();
                    }
                    rows.extend(partial);
                }
                (vars, rows)
            })
            .collect()
    }

    /// The number of states the bounded check ranges over, saturating.
    pub fn universe(&self) -> usize {
        let opts = self.row_options();
        (self.low.entity_ids().zip(&opts)).fold(1usize, |n, (e, (_, rows))| {
            (0..self.low.slots(e)).fold(n, |n, _| n.saturating_mul(rows.len()))
        })
    }

    /// Theorem R6 with the invariant at these bounds, with no search: every initial state of `L`
    /// meets it, and from every state of the universe (`row_options`) that meets it, every move
    /// reaches a state that meets it and meets Definition P. Undecided when the universe holds
    /// more than `cap` states. Used where z3 is not available.
    pub fn check_bounded(&self, cap: usize) -> Bounded {
        let (l, h) = (&self.low, &self.high);
        let mut out = Bounded {
            universe: self.universe(),
            init: true,
            ..Bounded::default()
        };
        let high_init: HashSet<State> = h.initial_states().into_iter().collect();
        for s in l.initial_states() {
            if !high_init.contains(&self.project(&s)) {
                out.init = false;
            }
            if !self.invariant_holds(&s)
                && !out
                    .failures
                    .iter()
                    .any(|f| f.kind == LocalKind::InitOutside)
            {
                out.failures.push(LocalFailure {
                    kind: LocalKind::InitOutside,
                    action: String::new(),
                    state: show(l, &s),
                    next: String::new(),
                });
            }
        }
        if out.universe > cap {
            return out;
        }
        out.complete = true;
        let mut failed: HashSet<(ActId, u8)> = HashSet::new();
        let mut offered: HashMap<State, Vec<(ActId, State)>> = HashMap::new();
        self.each_state(&mut |s: &StateSlice| {
            if !self.invariant_holds(s) {
                return;
            }
            out.states += 1;
            let ps = self.project(s);
            for m in l.moves(s) {
                out.moves += 1;
                let mut fail = |kind: LocalKind, tag: u8, out: &mut Bounded| {
                    if failed.insert((m.act, tag)) {
                        out.failures.push(LocalFailure {
                            kind,
                            action: l.actions()[m.act.index()].name.clone(),
                            state: show(l, s),
                            next: show(l, &m.next),
                        });
                    }
                };
                if !planted_open() && !self.invariant_holds(&m.next) {
                    fail(LocalKind::Leaves, 0, &mut out);
                }
                let pt = self.project(&m.next);
                match &self.labels[m.act.index()] {
                    Label::Stutter { discharged: true } => {}
                    Label::Stutter { discharged: false } => {
                        if pt != ps {
                            fail(LocalKind::Stutter, 1, &mut out);
                        }
                    }
                    Label::Step { high, name } => {
                        let acts = &self.high_acts[high];
                        let moves = offered
                            .entry(ps.clone())
                            .or_insert_with(|| h.moves(&ps).map(|m| (m.act, m.next)).collect());
                        if !moves.iter().any(|(a, n)| acts.contains(a) && *n == pt) {
                            fail(LocalKind::Step { high: name.clone() }, 1, &mut out);
                        }
                    }
                }
            }
        });
        out
    }

    /// Calls `f` with every state of the universe of `check_bounded` (`row_options`), in turn.
    fn each_state(&self, f: &mut dyn FnMut(&StateSlice)) {
        let l = &self.low;
        let opts = self.row_options();
        // The cells: per entity, per slot, an index into its rows.
        let cells: Vec<(usize, usize)> = (l.entity_ids().enumerate())
            .flat_map(|(k, e)| (0..l.slots(e)).map(move |slot| (k, slot)))
            .collect();
        let mut pick = vec![0usize; cells.len()];
        loop {
            let state = l.state_from(|v, slot| {
                let e = l.var_entity(v)?;
                let k = e.index();
                let c = cells.iter().position(|c| *c == (k, slot))?;
                let (vars, rows) = &opts[k];
                let at = vars.iter().position(|x| *x == v)?;
                Some(rows[pick[c]][at])
            });
            if let Some(s) = state {
                f(&s);
            }
            // The next pick, as an odometer over the cells.
            let mut i = 0;
            loop {
                if i == cells.len() {
                    return;
                }
                pick[i] += 1;
                if pick[i] < opts[cells[i].0].1.len() {
                    break;
                }
                pick[i] = 0;
                i += 1;
            }
        }
    }

    /// `π(s)`: the state of `H` whose every var holds, slot for slot, the var of `L` it reads.
    pub fn project(&self, s: &StateSlice) -> State {
        let (l, h) = (&self.low, &self.high);
        h.state_from(|v, slot| Some(s.get(l, self.source[v.index()], slot)))
            .expect("every var of H reads one of L")
    }

    /// The actions of `L` whose steps are not compared, by Lemma P2.
    pub fn discharged(&self) -> Vec<String> {
        (self.low.actions().iter().zip(&self.labels))
            .filter(|(_, l)| matches!(l, Label::Stutter { discharged: true }))
            .map(|(a, _)| a.name.clone())
            .collect()
    }

    /// Checks (R-init) and, on a search of `L` under `caps`, (R-step); with a `.variant(...)`,
    /// on the same search, the variant and the side conditions of the liveness transfer.
    pub fn check(&self, caps: Caps) -> Outcome {
        let (l, h) = (&self.low, &self.high);
        let mut out = Outcome {
            discharged: self.discharged(),
            ..Outcome::default()
        };
        let high_init: HashSet<State> = h.initial_states().into_iter().collect();
        let low_init = l.initial_states();
        out.initial = low_init.len();
        if let Some(s) = low_init
            .iter()
            .find(|s| !high_init.contains(&self.project(s)))
        {
            out.failures.push(Failure {
                kind: FailureKind::Init,
                action: String::new(),
                trace: l.trace_from(s, &[]),
                image_trace: Vec::new(),
                through: None,
                image: self.show_high(&self.project(s)),
                image_change: Vec::new(),
                offered: Vec::new(),
            });
        }

        let run = l.clone().run_checking(caps.without_views(), Checks::none());
        out.states = run.states.len();
        out.complete = run.complete;
        if !run.complete {
            out.stopped = run
                .diags
                .iter()
                .find(|d| d.diag.severity() == super::Severity::Error)
                .map(|d| d.diag.name(&[]));
        }
        let live = !self.variant.is_empty();
        // An overlay is held to R15's deadlock condition too (D5), and a stuck state is an error
        // of it: on a search that stopped early, a state with no step may be one the search did
        // not expand, so an overlay's is read on a complete search only. A `refines(...)` block
        // with a variant reads it on any search, as a note.
        let layered = self.commits.is_some();
        let track = match layered {
            true => run.complete,
            false => live,
        };
        let mut side = LiveSide::default();
        // Per reached state: some step leaves it for another state; and its variant.
        let mut leaves = vec![false; if track { run.states.len() } else { 0 }];
        let mut taken: HashSet<ActId> = HashSet::new();
        let values: Vec<u64> = match live {
            true => (0..run.states.len())
                .map(|i| self.variant_value(&run.states.at(i)).unwrap_or(0))
                .collect(),
            false => Vec::new(),
        };
        if let (Some(lo), Some(hi)) = (values.iter().min(), values.iter().max()) {
            side.range = (*lo, *hi);
        }
        let mut variant_failed: HashSet<ActId> = HashSet::new();
        let mut offered: HashMap<State, Vec<(ActId, State)>> = HashMap::new();
        let mut failed: HashSet<ActId> = HashSet::new();
        for (from, to, act, params) in run.graph().bound_edges() {
            out.steps += 1;
            let label = &self.labels[act.index()];
            if layered {
                taken.insert(act);
            }
            if track && from != to {
                leaves[from as usize] = true;
            }
            if live && from != to {
                match label {
                    Label::Stutter { .. } => {
                        side.stutter_steps += 1;
                        let (before, after) = (values[from as usize], values[to as usize]);
                        if after >= before && variant_failed.insert(act) {
                            let kind = FailureKind::Variant { before, after };
                            side.variant_failures.push(self.failure(
                                &run,
                                (from, to, act, params),
                                kind,
                                Vec::new(),
                            ));
                        }
                    }
                    Label::Step { name, .. } if side.still.is_none() => {
                        let s = run.states.at(from as usize);
                        let t = run.states.at(to as usize);
                        if self.project(&s) == self.project(&t) {
                            let kind = FailureKind::Still { high: name.clone() };
                            side.still =
                                Some(self.failure(&run, (from, to, act, params), kind, Vec::new()));
                        }
                    }
                    Label::Step { .. } => {}
                }
            }
            if matches!(label, Label::Stutter { discharged: true }) {
                out.discharged_steps += 1;
                continue;
            }
            let s = run.states.at(from as usize);
            let t = run.states.at(to as usize);
            let (ps, pt) = (self.project(&s), self.project(&t));
            let kind = match label {
                Label::Stutter { .. } => {
                    out.compared += 1;
                    if ps == pt {
                        continue;
                    }
                    FailureKind::Stutter
                }
                Label::Step { high, name } => {
                    out.mapped += 1;
                    let acts = &self.high_acts[high];
                    let moves = offered
                        .entry(ps.clone())
                        .or_insert_with(|| h.moves(&ps).map(|m| (m.act, m.next)).collect());
                    if moves.iter().any(|(a, n)| acts.contains(a) && *n == pt) {
                        continue;
                    }
                    FailureKind::Step { high: name.clone() }
                }
            };
            if !failed.insert(act) {
                continue;
            }
            let offered_here = match label {
                Label::Step { high, .. } => {
                    let acts = &self.high_acts[high];
                    (offered[&ps].iter())
                        .filter(|(a, _)| acts.contains(a))
                        .map(|(_, n)| h.changes(&ps, n, |_, _| None))
                        .collect()
                }
                Label::Stutter { .. } => Vec::new(),
            };
            out.failures
                .push(self.failure(&run, (from, to, act, params), kind, offered_here));
        }
        if let Some(commits) = &self.commits {
            if run.complete {
                out.never_runs = (commits.iter())
                    .filter(|(_, acts)| !acts.iter().any(|a| taken.contains(a)))
                    .map(|(name, _)| name.clone())
                    .collect();
            }
        }
        if track {
            // R15's deadlock condition: a reached state no step leaves, whose image has a
            // step of `H` to another state.
            for (i, _) in leaves.iter().enumerate().filter(|(_, leaves)| !**leaves) {
                let ps = self.project(&run.states.at(i));
                let mut high: Vec<String> = (h.moves(&ps))
                    .filter(|m| m.next != ps)
                    .map(|m| h.actions()[m.act.index()].name.clone())
                    .collect();
                if high.is_empty() {
                    continue;
                }
                high.sort();
                high.dedup();
                let path = run.path_to(id32(i));
                let first = path.first().map_or(id32(i), |e| e.from);
                let steps: Vec<super::reduce::Step> = (path.iter())
                    .map(|e| {
                        let (a, p) = run.step(e);
                        (a, p.into(), run.states.at(e.to as usize).into())
                    })
                    .collect();
                let start: State = run.states.at(first as usize).into();
                out.stuck = Some(Stuck {
                    trace: l.trace_from(&start, &steps),
                    image: self.show_high(&ps),
                    high,
                });
                break;
            }
        }
        if live {
            out.live = Some(side);
        }
        out
    }

    /// The failure `kind` of the step `from → to` by `act` bound to `params`: the trace of `L`
    /// to `from` and the step, the image of the trace before it in `H` (R4), and what the step
    /// does to the image.
    fn failure(
        &self,
        run: &ComponentRun,
        (from, to, act, params): (u32, u32, ActId, &[u8]),
        kind: FailureKind,
        offered: Vec<Vec<super::Change>>,
    ) -> Failure {
        let (l, h) = (&self.low, &self.high);
        let ps = self.project(&run.states.at(from as usize));
        let t: State = run.states.at(to as usize).into();
        let pt = self.project(&t);
        let path = run.path_to(from);
        let first = path.first().map_or(from, |e| e.from);
        let mut steps: Vec<super::reduce::Step> = (path.iter())
            .map(|e| {
                let (a, p) = run.step(e);
                (a, p.into(), run.states.at(e.to as usize).into())
            })
            .collect();
        // R4 maps a trace to `H` only when each of its steps meets the step condition.
        let through = path.iter().position(|e| {
            let (a, _) = run.step(e);
            let ps = self.project(&run.states.at(e.from as usize));
            let pt = self.project(&run.states.at(e.to as usize));
            match &self.labels[a.index()] {
                Label::Stutter { discharged: true } => false,
                Label::Stutter { .. } => ps != pt,
                Label::Step { high, .. } => {
                    !(h.moves(&ps)).any(|m| self.high_acts[high].contains(&m.act) && m.next == pt)
                }
            }
        });
        let through = through.map(|i| {
            (
                i + 1,
                l.actions()[run.step(&path[i]).0.index()].name.clone(),
            )
        });
        let image_trace = match through {
            Some(_) => Vec::new(),
            None => (steps.iter())
                .filter_map(|(a, ..)| match &self.labels[a.index()] {
                    Label::Step { name, .. } => Some(name.clone()),
                    Label::Stutter { .. } => None,
                })
                .collect(),
        };
        steps.push((act, params.into(), t));
        let start: State = run.states.at(first as usize).into();
        Failure {
            kind,
            action: l.actions()[act.index()].name.clone(),
            trace: l.trace_from(&start, &steps),
            image_trace,
            through,
            image: self.show_high(&ps),
            image_change: h.changes(&ps, &pt, |_, _| None),
            offered,
        }
    }

    /// Decides `H`'s state rules and `after` assertions by its own search under `caps`, at
    /// the bounds the pair was built at, and says which of them hold of `L` read through `π`
    /// given `out`, the outcome of `check` (docs/theory/refinement.md, "What transfers and
    /// what does not"): with `L ⊑ʳ_{π,g} H`, a state rule `P` of `H` that holds on `Reach(H)`
    /// holds as `P ∘ π` on `Reach(L)` (Theorem R2), and an `after(b).assert(ψ)` that holds on
    /// `H` holds after every step of `L` mapped to `b` that changes the image (Corollary R3a).
    ///
    /// `H`'s `eventually` and `leads_to` properties are decided on the same search under
    /// `WF_vars(Next)` alone, each with its `.fair(...)` dropped, and one that holds there holds
    /// of `L` read through `π` when the variant and the side conditions held on `L`'s search
    /// (`LiveSide`): under `L`'s `WF_vars(Next)` with R15's deadlock condition (R15′), and
    /// otherwise on every behaviour of `L` that never stops (R14′). Its `always`, `stable`,
    /// `unchanged` and `precedes` properties are decided on the same search, as `verify`
    /// decides them on a graph, and one that holds there holds of `L` read through `π` with the
    /// refinement alone (R2, R3, R4a). Its `can_reach` goals are listed as not transferred.
    ///
    /// `refines` is the refinement's verdict: `out.refines()`, the search's, or that of the
    /// invariant (`prove_local`), which holds without a complete search.
    pub fn transfer(&self, out: &Outcome, refines: bool, caps: Caps) -> Transfer {
        let h = &self.high;
        // `WF_vars(Next)` alone: per-instance fairness is not carried (R13).
        let mut plain = h.clone();
        let fair: Vec<bool> = (plain.properties.iter_mut())
            .map(|p| !std::mem::take(&mut p.fair).is_empty())
            .collect();
        let run = plain.run_checking(caps.without_views(), Checks::All);
        let broken: HashMap<&str, &super::StateDiag> = (run.diags.iter())
            .filter_map(|d| match &d.diag {
                super::StateDiag::ConstraintViolated { name, .. }
                | super::StateDiag::AfterAssertViolated { name, .. } => {
                    Some((name.as_str(), &d.diag))
                }
                _ => None,
            })
            .collect();
        let verdict = |name: &str| match broken.get(name) {
            Some(d) => HighVerdict::Broken(Box::new((*d).clone())),
            None if run.complete => HighVerdict::Holds,
            None => HighVerdict::Undecided,
        };
        let mut checks: Vec<HighCheck> = Vec::new();
        for inv in h.invariants() {
            if checks.iter().any(|c| c.name == inv.name) {
                continue;
            }
            checks.push(HighCheck {
                name: inv.name.clone(),
                after: None,
                verdict: verdict(&inv.name),
            });
        }
        for a in h.after_asserts() {
            if checks.iter().any(|c| c.name == a.name) {
                continue;
            }
            // The actions of `L` whose steps the assertion lands on: those mapped to its use
            // case.
            let mut low: Vec<String> = Vec::new();
            for (act, label) in self.low.actions().iter().zip(&self.labels) {
                if matches!(label, Label::Step { name, .. } if *name == a.anchor)
                    && !low.contains(&act.name)
                {
                    low.push(act.name.clone());
                }
            }
            checks.push(HighCheck {
                name: a.name.clone(),
                after: Some(AfterOn {
                    use_case: a.anchor.clone(),
                    low,
                }),
                verdict: verdict(&a.name),
            });
        }
        let side = out.live.as_ref();
        let mut live = Vec::new();
        let mut props = Vec::new();
        for (i, p) in h.properties().iter().enumerate() {
            if !p.formula.kind().is_liveness() {
                // The search of `H` decides it on its graph, as `verify` does on a cone's.
                let verdict = match run.decide_property(i) {
                    Some(PropertyVerdict::Holds) => HighVerdict::Holds,
                    Some(PropertyVerdict::Violated(d)) => HighVerdict::Broken(d),
                    _ => HighVerdict::Undecided,
                };
                props.push(PropCheck {
                    name: p.name.clone(),
                    kind: p.formula.kind(),
                    verdict,
                });
                continue;
            }
            let verdict = match run.decide_liveness(i, Fairness::WfNext) {
                Ok(PropertyVerdict::Holds) => HighVerdict::Holds,
                Ok(PropertyVerdict::Violated(d)) => HighVerdict::Broken(d),
                Ok(PropertyVerdict::Undecided | PropertyVerdict::Fault(_)) | Err(_) => {
                    HighVerdict::Undecided
                }
            };
            let transfer = match (side, &verdict) {
                (None, _) => Err(LiveKept::NoVariant),
                // The side conditions were read on part of `L` only.
                (Some(_), _) if !out.complete => Err(LiveKept::SearchStopped),
                (Some(s), _) if !s.variant_ok() => Err(LiveKept::VariantFails),
                (Some(s), _) if s.still.is_some() => Err(LiveKept::Still),
                (_, HighVerdict::Broken(_)) if fair[i] => Err(LiveKept::NeedsFair),
                (_, HighVerdict::Broken(_)) => Err(LiveKept::Broken),
                (_, HighVerdict::Undecided) => Err(LiveKept::Undecided),
                (Some(_), HighVerdict::Holds) if out.stuck.is_some() => Ok(LiveForm::Changing),
                (Some(_), HighVerdict::Holds) => Ok(LiveForm::WfNext),
            };
            live.push(LiveCheck {
                name: p.name.clone(),
                fair: fair[i],
                verdict,
                transfer,
            });
        }
        let kept = (h.reach_properties().iter())
            .map(|r| (r.name.clone(), Kept::CanReach))
            .collect();
        Transfer {
            refines,
            states: run.states.len(),
            complete: run.complete,
            checks,
            props,
            live,
            kept,
        }
    }

    /// The present rows of a state of `H`, each with its columns and owners.
    pub fn show_high(&self, s: &StateSlice) -> String {
        show(&self.high, s)
    }
}

/// The present rows of `s`: `Order#1 {status=placed}`, comma-separated; `no row` when none.
pub fn show(ts: &TransitionSystem, s: &StateSlice) -> String {
    let mut rows = Vec::new();
    for e in ts.entity_ids() {
        let decl = ts.entity(e);
        for slot in 0..ts.slots(e) {
            if !s.is_present(ts, e, slot) {
                continue;
            }
            let fields: Vec<String> = (decl.columns.iter().chain(&decl.owners))
                .map(|v| {
                    format!(
                        "{}={}",
                        ts.field_name(*v),
                        ts.value_text(*v, s.get(ts, *v, slot))
                    )
                })
                .collect();
            rows.push(format!("{} {{{}}}", ts.inst(e, slot), fields.join(", ")));
        }
    }
    match rows.is_empty() {
        true => "no row".into(),
        false => rows.join(", "),
    }
}

fn domain_text(d: &Domain, base: super::types::Value) -> String {
    let values = match d {
        Domain::Enum(vs) => vs.join(" | "),
        Domain::NullableEnum(vs) => format!("null | {}", vs.join(" | ")),
        Domain::Bool => "false | true".into(),
        Domain::NullableBool => "null | false | true".into(),
        Domain::Nullable => "null | present".into(),
        Domain::Int(ints) => ints.to_string(),
        Domain::NullableInt(ints) => format!("null | {ints}"),
        Domain::Existence => "existence".into(),
        Domain::Instance { .. } => "a key".into(),
    };
    let base = super::view::AbstractValue::of(d, base).display();
    format!("{values}, default {base}")
}
