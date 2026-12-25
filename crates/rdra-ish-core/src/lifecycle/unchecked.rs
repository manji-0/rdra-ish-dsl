//! The unique sets and primary keys a model declares that give no `Unique_*` rule, each with
//! why. `verify` lists them, so an `ok` does not read as a check of them.

use serde::Serialize;

/// A declared unique set the lifecycle leaves to the database.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct UncheckedSet {
    pub reason: UncheckedReason,
    pub kind: UncheckedKind,
    pub columns: Vec<String>,
    pub entity: String,
    /// The `.where(...)` of a `unique(...)` or `no_overlap(...)` statement; `None` without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UncheckedKind {
    Unique,
    PrimaryKey,
    /// A `no_overlap(...)` rule: `columns` are the two ends of its range.
    NoOverlap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UncheckedReason {
    /// A `String` column: the lifecycle holds no value of it, or null and present alone.
    StringColumn,
    /// A number or a date in a primary key that some creating use case sets to no literal: a
    /// created row starts at the column's base value.
    KeyNumber,
    /// A number or a date in a `@unique` set that nothing compares or sets, or that has no
    /// default and some creating use case does not set.
    UnreadNumber,
    /// Some but not all columns of a composite foreign key, which the lifecycle holds whole.
    PartOfKey,
    /// Rows no use case creates, whose set no use case writes.
    RowsNotCreated,
    /// A rule that ranges of two rows stay apart.
    RangeOverlap,
    /// A `@generated` column no use case sets: each new row gets a value of its own.
    Issued,
    /// A number, a date or a `String` the caller of each creating use case gives: the service
    /// refuses a value some row has.
    Given,
}

impl UncheckedKind {
    pub fn annotation(self) -> &'static str {
        match self {
            UncheckedKind::Unique => "@unique",
            UncheckedKind::PrimaryKey => "@pk",
            UncheckedKind::NoOverlap => "no_overlap",
        }
    }
}

impl UncheckedReason {
    pub fn text(self) -> &'static str {
        match self {
            UncheckedReason::StringColumn => "the lifecycle holds no value of a String column",
            UncheckedReason::KeyNumber => {
                "the model does not say which number or date a new row's key gets"
            }
            UncheckedReason::UnreadNumber => {
                "the model does not say which number or date a new row gets"
            }
            UncheckedReason::PartOfKey => "the set holds only some columns of a foreign key",
            UncheckedReason::RowsNotCreated => "no use case creates the rows or writes the set",
            UncheckedReason::RangeOverlap => "verify compares no ranges of two rows",
            UncheckedReason::Issued => "each new row is issued its own value",
            UncheckedReason::Given => "the caller gives the value, and one a row has is refused",
        }
    }
}
