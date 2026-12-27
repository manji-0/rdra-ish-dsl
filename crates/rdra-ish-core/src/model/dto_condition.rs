//! The value conditions a DTO field takes from the column it maps to (`maps_field`).

use super::*;

/// A value condition of a column that a DTO field maps to, and what the field makes of it.
#[derive(Debug, Clone)]
pub struct InheritedCondition<'a> {
    pub mapping: &'a DtoMapping,
    /// The condition as the model writes it, `@range(1..100)` or `String(1..50)`: the column's,
    /// and the field's own of that kind, or its type where that alone limits its numbers.
    pub inherited: std::string::String,
    pub own: Option<std::string::String>,
    pub fit: ConditionFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionFit {
    /// The field takes the condition, beside its own.
    Held,
    /// The same, and a bound of the field's own lies outside the column's.
    Wider,
    /// No value meets both.
    Unmeetable,
    /// The two have different types, so the field does not take it.
    OtherType,
}

/// Whether a stated bound of `own` lets through what `inherited` refuses.
fn wider<T: Ord>(own: (Option<T>, Option<T>), inherited: (Option<T>, Option<T>)) -> bool {
    let past = |own: Option<T>, bound: Option<T>, order| matches!((own, bound), (Some(own), Some(bound)) if own.cmp(&bound) == order);
    past(own.0, inherited.0, std::cmp::Ordering::Less)
        || past(own.1, inherited.1, std::cmp::Ordering::Greater)
}

impl SemanticModel {
    /// The fields of the DTO as its readers hold them: each with the `@range` and the length of
    /// the column it maps to as well as its own.
    pub fn dto_fields(&self, dto: DtoKey) -> Vec<ModelColumn> {
        let mut fields = self.dtos[dto].fields.clone();
        for condition in self.inherited_conditions(dto) {
            let InheritedCondition { mapping, fit, .. } = condition;
            let field = fields.iter_mut().find(|f| f.name == mapping.field);
            let (Some(field), Some(column)) = (field, self.mapped_column(mapping)) else {
                continue;
            };
            if fit == ConditionFit::OtherType {
                continue;
            }
            if let Some(range) = &column.range {
                field.range = Some(field.range.take().unwrap_or_default().and(range));
            }
            let (own, theirs) = (&mut field.detail, column.detail);
            own.min_length = own.min_length.max(theirs.min_length);
            own.length = [own.length, theirs.length].into_iter().flatten().min();
        }
        fields
    }

    fn mapped_column(&self, mapping: &DtoMapping) -> Option<&ModelColumn> {
        let columns = &self.entities[mapping.entity].columns;
        columns.iter().find(|c| c.name == mapping.column)
    }

    /// The `@range` or length of each column a field of the DTO maps to.
    pub fn inherited_conditions(&self, dto: DtoKey) -> Vec<InheritedCondition<'_>> {
        (self.dto_mappings.iter().filter(|m| m.dto == dto))
            .filter_map(|mapping| {
                let mut fields = self.dtos[dto].fields.iter();
                let field = fields.find(|f| f.name == mapping.field)?;
                let column = self.mapped_column(mapping)?;
                let (inherited, own, fit) = match &column.range {
                    Some(range) => (
                        range.to_string(),
                        (field.range.as_ref().map(ValueRange::to_string))
                            .or_else(|| decimal_display(field)),
                        range_fit(field, column, range),
                    ),
                    None => (
                        column.detail.length_display()?,
                        field.detail.length_display(),
                        self.length_fit(field, column.detail)?,
                    ),
                };
                Some(InheritedCondition {
                    mapping,
                    inherited,
                    own,
                    fit,
                })
            })
            .collect()
    }

    /// `None` where the field's type holds the length by itself: each value of a value set does.
    fn length_fit(&self, field: &ModelColumn, theirs: TypeDetail) -> Option<ConditionFit> {
        if let Some(values) = self.column_values(field) {
            let held = values.iter().all(|value| theirs.takes_length(value));
            return (!held).then_some(ConditionFit::OtherType);
        }
        let own = field.detail;
        Some(if field.col_type != ColumnType::String {
            ConditionFit::OtherType
        } else if matches!((own.min_length, theirs.length), (Some(min), Some(max)) if min > max)
            || matches!((own.length, theirs.min_length), (Some(max), Some(min)) if min > max)
        {
            ConditionFit::Unmeetable
        } else if wider(
            (own.min_length, own.length),
            (theirs.min_length, theirs.length),
        ) {
            ConditionFit::Wider
        } else {
            ConditionFit::Held
        })
    }
}

/// `Decimal(8, 2)`, for a field of that type.
fn decimal_display(field: &ModelColumn) -> Option<std::string::String> {
    let (precision, scale) = field.detail.precision.zip(field.detail.scale)?;
    let name = match field.col_type {
        ColumnType::Money => "Money",
        _ => "Decimal",
    };
    Some(format!("{name}({precision}, {scale})"))
}

fn range_fit(field: &ModelColumn, column: &ModelColumn, theirs: &ValueRange) -> ConditionFit {
    let whole = |c: &ModelColumn| c.col_type == ColumnType::Int;
    let number = matches!(
        field.col_type,
        ColumnType::Int | ColumnType::Money | ColumnType::Decimal
    );
    if !number || whole(field) != whole(column) {
        return ConditionFit::OtherType;
    }
    let own = field.range.clone().unwrap_or_default();
    if !own.and(theirs).admits(field.detail) {
        return ConditionFit::Unmeetable;
    }
    match &field.range {
        Some(own)
            if wider(
                (own.min.as_ref(), own.max.as_ref()),
                (theirs.min.as_ref(), theirs.max.as_ref()),
            ) =>
        {
            ConditionFit::Wider
        }
        _ => ConditionFit::Held,
    }
}
