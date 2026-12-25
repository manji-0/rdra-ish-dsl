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
    /// A number or a date in a primary key: a created row starts at the column's base value.
    KeyNumber,
    /// A number or a date in a `@unique` set that nothing compares or sets.
    UnreadNumber,
    /// Some but not all columns of a composite foreign key, which the lifecycle holds whole.
    PartOfKey,
    /// Rows no use case creates, whose set no use case writes.
    RowsNotCreated,
    /// A rule that ranges of two rows stay apart.
    RangeOverlap,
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
            UncheckedReason::UnreadNumber => "no rule or use case gives the number or date a value",
            UncheckedReason::PartOfKey => "the set holds only some columns of a foreign key",
            UncheckedReason::RowsNotCreated => "no use case creates the rows or writes the set",
            UncheckedReason::RangeOverlap => "verify compares no ranges of two rows",
        }
    }
}
