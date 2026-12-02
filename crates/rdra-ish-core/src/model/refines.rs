//! `refines("path").maps(..).stutter(..)`: this model refines another one (#683,
//! docs/theory/refinement.md). The low-level side of each map is resolved when the model is
//! read; the high-level side names a declaration of the other model, which only
//! `refines::check` loads, so it is kept as written.

use super::{EntityKey, UseCaseKey};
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
