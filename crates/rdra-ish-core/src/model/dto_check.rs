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

impl SemanticModel {
    /// What orders the sides of `comparison` over the fields of `dto`, or why a reader of the DTO
    /// cannot tell or need not ask.
    pub fn dto_order(
        &self,
        dto: &Dto,
        comparison: &ComparisonProp,
    ) -> Result<DtoOrder, &'static str> {
        const UNKNOWN: &str = "it names no field of the DTO";
        let field = |name: &str| dto.fields.iter().find(|f| f.name == name).ok_or(UNKNOWN);
        let lhs = field(&comparison.lhs_column)?;
        let left = DtoOrder::of(&lhs.col_type);
        let takes = |value: &EffectValue| match value {
            EffectValue::Null | EffectValue::Present => true,
            EffectValue::Int(_) => matches!(left, DtoOrder::Int | DtoOrder::Decimal),
            EffectValue::Bool(_) => left == DtoOrder::Bool,
            EffectValue::EnumVariant(_) => self.column_values(lhs).is_some(),
        };
        let literals: &[EffectValue] = match &comparison.rhs {
            CmpRhs::Now => return Err("a reader has no clock"),
            CmpRhs::Column(name) => return self.dto_order_of_two(lhs, field(name)?),
            CmpRhs::IntLit(n) => &[EffectValue::Int(*n)],
            CmpRhs::Value(value) => std::slice::from_ref(value),
            CmpRhs::Values(values) => values,
        };
        if literals.iter().all(takes) {
            Ok(left)
        } else {
            Err("it compares the field with a value of another type")
        }
    }

    fn dto_order_of_two(
        &self,
        lhs: &ModelColumn,
        rhs: &ModelColumn,
    ) -> Result<DtoOrder, &'static str> {
        if lhs.name == rhs.name {
            return Err("it compares a field with itself");
        }
        if let (Some(l), Some(r)) = (self.column_values(lhs), self.column_values(rhs)) {
            if !l.iter().any(|value| r.contains(value)) {
                return Err("it compares two value sets that share no value");
            }
        }
        match (DtoOrder::of(&lhs.col_type), DtoOrder::of(&rhs.col_type)) {
            (DtoOrder::Int, DtoOrder::Decimal) | (DtoOrder::Decimal, DtoOrder::Int) => {
                Ok(DtoOrder::Decimal)
            }
            (l, r) if l == r => Ok(l),
            _ => Err("it compares two types that have no common order"),
        }
    }
}
