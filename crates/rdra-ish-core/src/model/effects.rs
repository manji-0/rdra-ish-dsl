use super::keys::{ConditionKey, EntityKey, UseCaseKey};

/// `transitions(UseCase, Entity.column, from -> to)`: the use case moves the column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTransition {
    pub entity: EntityKey,
    pub column: std::string::String,
    pub usecase: UseCaseKey,
    pub from: std::string::String,
    pub to: std::string::String,
    /// `.when(Cond)`: the arm is taken only while the condition's `holds` body holds.
    pub guard: Option<ConditionKey>,
    /// `.role(role)`: the row written is the one that `updates(UC, E).role(role)` names.
    pub by: Vec<String>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,
}

/// `sets(...)` 述語で宣言されるカラム効果の抽象値
///
/// `Int` は TLA+/TLC 算術軸向け。BFS `states` では状態軸にならない。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EffectValue {
    /// Enum カラムの特定バリアント
    EnumVariant(std::string::String),
    /// Bool カラムの true/false
    Bool(bool),
    /// Int / Money / Decimal への整数代入（TLA IntRange 向け）
    Int(i64),
    /// Nullable カラムが非null（値あり）
    Present,
    /// Nullable カラムが null
    Null,
}

impl EffectValue {
    /// null/非null の軸か（EffectValue が Present/Null であれば true）
    pub fn is_nullable_axis(&self) -> bool {
        matches!(self, EffectValue::Present | EffectValue::Null)
    }

    /// The value as the DSL writes it: `paid`, `true`, `3`, `present`, `null`.
    pub fn literal(&self) -> std::string::String {
        match self {
            EffectValue::EnumVariant(v) => v.clone(),
            EffectValue::Bool(b) => b.to_string(),
            EffectValue::Int(n) => n.to_string(),
            EffectValue::Null => "null".to_string(),
            EffectValue::Present => "present".to_string(),
        }
    }
}

/// `chooses(UseCase, Entity.column)`: the caller gives the column's value when the use case
/// runs, as on a creation; any value of its type may follow. On a variation column, with
/// `chooses(UseCase, Entity.column, value)` lines, only the values they list may follow.
#[derive(Debug, Clone)]
pub struct ColumnChoice {
    pub origin: UseCaseKey,
    pub entity: EntityKey,
    pub column: std::string::String,
    /// One per `chooses(.., value)` line, in declaration order; empty for the value-less form
    /// (any value). A value listed twice keeps both lines.
    pub values: Vec<ChosenValue>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,
}

/// One `chooses(UseCase, Entity.column, value)` line.
#[derive(Debug, Clone)]
pub struct ChosenValue {
    pub value: std::string::String,
    /// `.when(Cond)`: the value is a choice only while the condition's `holds` body holds.
    pub guard: Option<ConditionKey>,
    pub site: Option<crate::location::LocatedSpan>,
}

/// What `sets(UC, E.column == rhs)` leaves in the column.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SetValue {
    /// `column == value`: a literal of the column's type.
    Value(EffectValue),
    /// `column == F.source`: the value `F.source` holds in the row the step binds for `F`.
    Copy(super::QualifiedModelColumnRef),
    /// `column == E.column + k` (or `- k`, a negative `k`): the column's own value before the
    /// step plus `k`, on the row the step updates. A step whose result leaves the model's
    /// Int range does not run.
    Add(i64),
    /// `column == E.column - F.amount` (or `+`): the column's own value before the step less
    /// (or plus) what `F.amount` holds in the row the step binds for `F`, read as a copy reads
    /// its source. With a `base`, `column == B.base - F.amount`: what `B.base` holds stands in
    /// place of the column's own value.
    AddColumn {
        base: Option<super::QualifiedModelColumnRef>,
        amount: super::QualifiedModelColumnRef,
        minus: bool,
    },
    /// `column == now + days(14)`: the date of `base` in the state before the step, moved by
    /// `shift`. It is null where the date is, and a step whose date leaves the model's clock
    /// does not run.
    Time {
        base: TimeBase,
        shift: Option<super::Duration>,
    },
}

/// The date a step moves, or copies: what `SetValue::Time` starts from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TimeBase {
    /// The clock when the step runs.
    Now,
    /// The column the step writes, before the step.
    Own,
    /// Another column, read as a copy reads its source.
    Column(super::QualifiedModelColumnRef),
}

impl SetValue {
    /// `k` as the right-hand side writes it after the column: ` + 1`, ` - 2`.
    pub fn offset_text(k: i64) -> std::string::String {
        match k < 0 {
            true => format!(" - {}", k.unsigned_abs()),
            false => format!(" + {k}"),
        }
    }

    /// The columns the value is read from, in the order the DSL has them; the column's own value
    /// before the step is none of them.
    pub fn sources(&self) -> impl Iterator<Item = &super::QualifiedModelColumnRef> {
        let (first, second) = match self {
            SetValue::Copy(source) => (Some(source), None),
            SetValue::AddColumn { base, amount, .. } => (base.as_ref(), Some(amount)),
            SetValue::Time {
                base: TimeBase::Column(source),
                ..
            } => (Some(source), None),
            SetValue::Value(_) | SetValue::Add(_) | SetValue::Time { .. } => (None, None),
        };
        first.into_iter().chain(second)
    }

    /// What the effect on `entity.column` writes after `column == `, as the DSL has it.
    pub fn text(
        &self,
        model: &super::SemanticModel,
        entity: EntityKey,
        column: &str,
    ) -> std::string::String {
        let id = |e: EntityKey| &model.entities[e].id;
        let own = || format!("{}.{column}", id(entity));
        match self {
            SetValue::Value(v) => v.literal(),
            SetValue::Copy(source) => format!("{}.{}", id(source.entity), source.column),
            SetValue::Add(k) => format!("{}{}", own(), SetValue::offset_text(*k)),
            SetValue::AddColumn {
                base,
                amount,
                minus,
            } => format!(
                "{} {} {}.{}",
                base.as_ref()
                    .map_or_else(own, |b| format!("{}.{}", id(b.entity), b.column)),
                if *minus { '-' } else { '+' },
                id(amount.entity),
                amount.column
            ),
            SetValue::Time { base, shift } => {
                let from = match base {
                    TimeBase::Now => "now".to_string(),
                    TimeBase::Own => own(),
                    TimeBase::Column(c) => format!("{}.{}", id(c.entity), c.column),
                };
                let shift = shift.map(|d| d.offset_text()).unwrap_or_default();
                format!("{from}{shift}")
            }
        }
    }

    /// The length of time it adds to a date.
    pub fn shift(&self) -> Option<&super::Duration> {
        match self {
            SetValue::Time { shift, .. } => shift.as_ref(),
            _ => None,
        }
    }

    /// Whether it reads the clock.
    pub fn reads_now(&self) -> bool {
        matches!(
            self,
            SetValue::Time {
                base: TimeBase::Now,
                ..
            }
        )
    }

    /// The literal, or `None` for a copy or an addition.
    pub fn literal(&self) -> Option<&EffectValue> {
        match self {
            SetValue::Value(v) => Some(v),
            _ => None,
        }
    }
}

/// Which of the three link forms a statement is: the predicate name, and what it does to the
/// child's owner on the key (docs/state-derivation.md, "Owners").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `links`: an unlinked child becomes linked to the bound parent.
    Links,
    /// `relinks`: a linked child becomes linked to the bound parent, the same one included.
    Relinks,
    /// `unlinks`: a linked child, the one under the bound parent when the step writes the
    /// parent, becomes unlinked.
    Unlinks,
}

impl LinkKind {
    pub fn name(self) -> &'static str {
        match self {
            LinkKind::Links => "links",
            LinkKind::Relinks => "relinks",
            LinkKind::Unlinks => "unlinks",
        }
    }
}

/// `links(UseCase, Child, Parent)`, `relinks(..)` or `unlinks(..)`: the use case links, moves
/// or unlinks an existing child row on the key `key` from the child to the parent, which
/// `analysis::fk::resolve_links` picks once the keys exist (`None` after it reported why
/// there is none).
#[derive(Debug, Clone)]
pub struct Link {
    pub kind: LinkKind,
    pub origin: UseCaseKey,
    pub child: EntityKey,
    pub parent: EntityKey,
    /// `.role(role)`: the key to follow where several join the child to the parent.
    pub by: Vec<String>,
    pub key: Option<super::FkId>,
    pub site: Option<crate::location::LocatedSpan>,
}

/// `sets(...)` 述語由来のカラム効果（解析後）
#[derive(Debug, Clone)]
pub struct ColumnEffect {
    pub origin: UseCaseKey,
    pub entity: EntityKey,
    pub column: std::string::String,
    /// The value the use case leaves: a literal, or a copy of another row's column.
    pub value: SetValue,
    /// `.role(role)`: the row written, where the use case has `updates(UC, E).role(role)`
    /// ([`SemanticModel::role_written`]); otherwise, on a copy, the key that leads to the
    /// source row, where several could.
    pub by: Vec<String>,
    /// `.when(Cond)` on a literal: the use case leaves the value only while the condition's
    /// `holds` body holds.
    pub guard: Option<ConditionKey>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,
}
