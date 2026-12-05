//! `refines("path").maps(..).stutter(..)`: this model refines another one (#683,
//! docs/theory/refinement.md). The low-level side of each map is resolved when the model is
//! read; the high-level side names a declaration of the other model, which only
//! `refines::check` loads, so it is kept as written.
//!
//! `overlays("path").implements(..)` (#724, docs/design/layered-lifecycles.md) is the same block
//! for a model written as a delta over another one: `layer::elaborate` has already made this
//! model the whole lower model, so the block holds the map of its commit steps and stutters,
//! and the `Layer` that tells `Pair::build` to derive the identity on everything else.

use super::{EntityKey, TemporalExpr, UseCaseKey};
use crate::location::LocatedSpan;

/// The `refines(...)` block of a model: the model it refines and the refinement mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefinesDecl {
    /// The high-level model as written: a `.rdra` file or a directory, relative to the
    /// directory of the file that declares the block.
    pub path: String,
    pub site: Option<LocatedSpan>,
    /// Each `.maps(low, high)` and each `.stutter(UseCase)`, in source order.
    pub maps: Vec<RefinesMap>,
    /// `.variant(cond, ...)`: the measure every stutter must lower, the number of present rows
    /// that meet each condition, summed (docs/theory/refinement.md, Definition V). Empty
    /// without one.
    pub variant: Vec<VariantTerm>,
    /// `.invariant(cond, ...)`: a set of states of this model, those where every present row of
    /// each condition's entity meets it, that `refines` proves inductive and checks the
    /// refinement on action by action instead of on a search (docs/theory/refinement.md,
    /// Theorem R6). Empty without one.
    pub invariant: Vec<VariantTerm>,
    /// `Some` for an `overlays(...)` block, whose `maps` are the commit steps (`.maps(C, U)`)
    /// and the stutters it lists, and whose other names `Pair::build` maps to the same name of
    /// the upper model. `None` for a `refines(...)` block.
    pub layer: Option<Layer>,
}

/// What an `overlays(...)` block says beyond its maps: each upper use case it implements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    pub implements: Vec<Implements>,
}

/// One `.implements(U).by(S, ...).commit(C)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Implements {
    /// The upper model's use case, as written.
    pub upper: String,
    /// The steps that implement it, in source order: `commit` among them.
    pub steps: Vec<UseCaseKey>,
    /// The step that commits it: it inherits the effects of `upper`.
    pub commit: UseCaseKey,
    pub site: Option<LocatedSpan>,
}

/// One condition of `.variant(...)` or `.invariant(...)`: a predicate on the rows of one entity of
/// this model, read as a property's operand is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantTerm {
    pub entity: EntityKey,
    pub cond: TemporalExpr,
    /// The condition as written.
    pub text: String,
    pub site: Option<LocatedSpan>,
}

/// One pair of the mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefinesMap {
    pub low: RefinesLow,
    /// The high-level name: `Entity`, `Entity.column` or `UseCase`, as written. `None` for a
    /// use case of `.stutter(...)`.
    pub high: Option<RefinesHigh>,
    pub site: Option<LocatedSpan>,
}

/// A name of the high-level model, unresolved: its parts as written (`["Order", "status"]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefinesHigh {
    pub parts: Vec<String>,
}

impl RefinesHigh {
    pub fn text(&self) -> String {
        self.parts.join(".")
    }
}

/// The low-level side of a pair, resolved in this model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefinesLow {
    /// The rows of this entity stand for the rows of the high-level one: their existence.
    Entity(EntityKey),
    /// This column stands for a high-level column.
    Column(EntityKey, String),
    /// This use case is a step of a high-level use case, or a stutter.
    UseCase(UseCaseKey),
}
