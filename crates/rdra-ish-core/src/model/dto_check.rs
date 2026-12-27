//! How a reader of a DTO compares two of its fields.

use super::*;

/// What orders the two sides of a comparison in a DTO's `@check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtoOrder {
    Int,
    /// Decimal texts by number, an `Int` beside one as well.
    Decimal,
    /// Text by its characters: a `String`, a `Date`, a value of an `Enum` or a variation.
    Text,
    /// Dates and times by instant.
    Time,
    Bool,
}

impl DtoOrder {
    fn of(column: &ColumnType) -> Self {
        match column {
            ColumnType::Int => DtoOrder::Int,
            ColumnType::Money | ColumnType::Decimal => DtoOrder::Decimal,
            ColumnType::DateTime => DtoOrder::Time,
            ColumnType::Bool => DtoOrder::Bool,
            ColumnType::String
            | ColumnType::Date
            | ColumnType::Enum(_)
            | ColumnType::Variation(_) => DtoOrder::Text,
        }
    }
}

impl Dto {
    /// What orders the sides of `comparison`, or why a reader of the DTO cannot tell.
    pub fn order_of(&self, comparison: &ComparisonProp) -> Result<DtoOrder, &'static str> {
        let column = |name: &str| {
            (self.fields.iter().find(|f| f.name == name)).map(|f| DtoOrder::of(&f.col_type))
        };
        const UNKNOWN: &str = "it names no field of the DTO";
        let left = column(&comparison.lhs_column).ok_or(UNKNOWN)?;
        let right = match &comparison.rhs {
            CmpRhs::Now => return Err("a reader has no clock"),
            CmpRhs::Column(name) => column(name).ok_or(UNKNOWN)?,
            CmpRhs::IntLit(_) | CmpRhs::Value(_) | CmpRhs::Values(_) => left,
        };
        match (left, right) {
            (DtoOrder::Int, DtoOrder::Decimal) | (DtoOrder::Decimal, DtoOrder::Int) => {
                Ok(DtoOrder::Decimal)
            }
            (l, r) if l == r => Ok(l),
            _ => Err("it compares two types that have no common order"),
        }
    }
}
