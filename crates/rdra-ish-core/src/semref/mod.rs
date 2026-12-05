//! The semantic reference: an interpreter of a subset of the language that reads the
//! `SemanticModel` without the builder (claim I1 of docs/theory/claims.md). It is linked into
//! the binary so that a run can hold the system the builder returns to it
//! (`lifecycle/refcheck.rs`); the tests under `lifecycle/tests/reference/` compare the two on
//! the corpus and on random models.
//!
//! Nothing here imports `crate::lifecycle`: the interpreter shares the parser and
//! `build_model` with the builder, and nothing after them.

mod interp;

#[cfg(test)]
pub(crate) use interp::deep_cond;
pub use interp::{Col, Ent, Ex, Explored, RState, RefModel, Row, Ty, Val};
