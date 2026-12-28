//! The value conditions a DTO field takes from the column it maps to (`maps_field`).

use super::*;

/// A value condition of a column that a DTO field maps to, and what the field makes of it.
#[derive(Debug, Clone)]
pub struct InheritedCondition<'a> {
    pub mapping: &'a DtoMapping,
    /// The condition as the model writes it, `@range(1..100)`, `String(1..50)`
    /// or `@format(email)`: the column's,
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

/// The format of the texts that meet both; the error where none does.
fn both_formats(a: Option<TextFormat>, b: Option<TextFormat>) -> Result<Option<TextFormat>, ()> {
    match (a, b) {
        (Some(a), Some(b)) => a.and(b).map(Some).ok_or(()),
        (a, b) => Ok(a.or(b)),
    }
}

impl ModelColumn {
    /// Whether some value beside null meets the conditions of both columns, which are of one type.
    pub fn shares_a_value_with(&self, other: &ModelColumn) -> bool {
        let (a, b) = (self.detail, other.detail);
        if self.range.is_some() || other.range.is_some() {
            let range = |c: &ModelColumn| c.range.clone().unwrap_or_default();
            let both = range(self).and(&range(other));
            return both.admits(a) && both.admits(b);
        }
        let both = TypeDetail {
            min_length: a.min_length.max(b.min_length),
            length: [a.length, b.length].into_iter().flatten().min(),
            ..TypeDetail::default()
        };
        let long_enough = both.length.is_none_or(|max| Some(max) >= both.min_length);
        let mut formats = self.format.into_iter().chain(other.format);
        long_enough
            && both_formats(self.format, other.format).is_ok()
            && formats.all(|format| format.admits(both))
    }

    /// The conditions of the column as the model writes them, `String(4..8) @format(email)`.
    pub fn conditions_display(&self) -> std::string::String {
        let range = self.range.as_ref().map(ValueRange::to_string);
        let parts = (self.detail.length_display().into_iter())
            .chain(range)
            .chain(self.format.map(TextFormat::display));
        parts.collect::<Vec<_>>().join(" ")
    }
}

impl SemanticModel {
    /// The fields of the DTO as its readers hold them: each with the `@range`, the length and
    /// the `@format` of the column it maps to as well as its own.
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
            field.format = both_formats(field.format, column.format).unwrap_or(field.format);
            if let Some(range) = &column.range {
                field.range = Some(field.range.take().unwrap_or_default().and(range));
            }
            let (own, theirs) = (&mut field.detail, column.detail);
            own.min_length = own.min_length.max(theirs.min_length);
            own.length = [own.length, theirs.length].into_iter().flatten().min();
        }
        fields
    }

    /// The column whose value the segment `param` of the API's path carries, as a path has to
    /// spell it: never null, and with no mark.
    pub fn path_column(&self, api: ApiKey, param: &str) -> Option<ModelColumn> {
        let mut mappings = self.path_mappings.iter();
        let mapping = mappings.find(|m| m.api == api && m.param == param)?;
        let mut columns = self.entities[mapping.entity].columns.iter();
        let mut column = columns.find(|c| c.name == mapping.column)?.clone();
        column.is_nullable = false;
        column.sensitivity = None;
        Some(column)
    }

    fn mapped_column(&self, mapping: &DtoMapping) -> Option<&ModelColumn> {
        let columns = &self.entities[mapping.entity].columns;
        columns.iter().find(|c| c.name == mapping.column)
    }

    /// The `@range`, or the length and the `@format`, of each column a field of the DTO maps to.
    pub fn inherited_conditions(&self, dto: DtoKey) -> Vec<InheritedCondition<'_>> {
        let mut out = Vec::new();
        for mapping in self.dto_mappings.iter().filter(|m| m.dto == dto) {
            let mut fields = self.dtos[dto].fields.iter();
            let field = fields.find(|f| f.name == mapping.field);
            let (Some(field), Some(column)) = (field, self.mapped_column(mapping)) else {
                continue;
            };
            let mut add = |inherited, own, fit| {
                out.push(InheritedCondition {
                    mapping,
                    inherited,
                    own,
                    fit,
                });
            };
            if let Some(range) = &column.range {
                let own = (field.range.as_ref().map(ValueRange::to_string))
                    .or_else(|| decimal_display(field));
                add(range.to_string(), own, range_fit(field, column, range));
            }
            let length = column.detail.length_display();
            if let Some((length, fit)) = length.zip(self.length_fit(field, column.detail)) {
                let own = (field.detail.length_display())
                    .or_else(|| field.format.map(TextFormat::display));
                add(length, own, fit);
            }
            if let Some(format) = column.format {
                let fit = if field.col_type != ColumnType::String {
                    ConditionFit::OtherType
                } else if !format.admits(field.detail)
                    || both_formats(field.format, Some(format)).is_err()
                {
                    ConditionFit::Unmeetable
                } else {
                    ConditionFit::Held
                };
                let own = (field
                    .format
                    .filter(|own| *own != format)
                    .map(TextFormat::display))
                .or_else(|| field.detail.length_display());
                add(format.display(), own, fit);
            }
        }
        out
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
            || field.format.is_some_and(|format| !format.admits(theirs))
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
