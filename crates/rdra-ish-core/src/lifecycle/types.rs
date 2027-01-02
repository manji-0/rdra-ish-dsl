//! The transition system's data. Everything here is plain data that `build` fills in and that
//! the explorer and a printer read; no item here reads the `SemanticModel`.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;

use crate::location::LocatedSpan;
use crate::model::{ApiKey, BucKey, ConditionKey, EntityKey, EventKey, FkId, UseCaseKey};

pub use rdra_ish_syntax::ast::ArithOp;

/// Bounds are an input to the semantics, not a printer option. Every report states them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Slots of every entity `per_entity` does not name.
    pub instances: NonZeroU8,
    /// Int domain is `0..=int_max`; `now` ticks inside it.
    pub int_max: u8,
    /// Slots of one entity, by entity id (`--instances Loan=4`). The build resolves them
    /// into `EntityDecl::slots`; an id no entity has is the caller's error to report.
    pub per_entity: BTreeMap<String, NonZeroU8>,
}

impl Bounds {
    /// One abstract instance per entity, as `states` has always reported.
    pub const STATES: Bounds = Bounds::uniform(NonZeroU8::MIN, 5);
    /// Two instances per entity, the TLA export default.
    pub const VERIFY: Bounds = Bounds::uniform(
        match NonZeroU8::new(2) {
            Some(n) => n,
            None => unreachable!(),
        },
        5,
    );

    /// `instances` slots of every entity.
    pub const fn uniform(instances: NonZeroU8, int_max: u8) -> Bounds {
        Bounds {
            instances,
            int_max,
            per_entity: BTreeMap::new(),
        }
    }

    /// The slots of the entity with id `id`.
    pub fn of(&self, id: &str) -> NonZeroU8 {
        self.per_entity.get(id).copied().unwrap_or(self.instances)
    }

    /// The largest slot count of any entity.
    pub fn most(&self) -> NonZeroU8 {
        self.per_entity
            .values()
            .copied()
            .fold(self.instances, std::cmp::max)
    }

    /// The same bounds with the slots that one call needs of each entity: a use case that writes
    /// both accounts of a transfer (`updates(UC, E).role(role)`) runs at two of them or more. A
    /// count of `per_entity` stays as given.
    pub fn with_roles(mut self, model: &crate::model::SemanticModel) -> Bounds {
        let mut needs: BTreeMap<String, NonZeroU8> = BTreeMap::new();
        for tx in crate::tx::infer_usecase_transactions(model) {
            let lines: BTreeSet<_> = (model.role_updates(tx.usecase))
                .map(|(e, role, _)| (e, role.to_lowercase()))
                .collect();
            for &(e, _) in &lines {
                let own = tx.writes().any(|w| w.entity == e);
                let rows = lines.iter().filter(|(x, _)| *x == e).count() + usize::from(own);
                let rows = u8::try_from(rows).ok().and_then(NonZeroU8::new);
                if let Some(rows) = rows.filter(|n| *n > self.instances) {
                    let need = needs.entry(model.entities[e].id.clone()).or_insert(rows);
                    *need = rows.max(*need);
                }
            }
        }
        for (id, rows) in needs {
            self.per_entity.entry(id).or_insert(rows);
        }
        self
    }

    /// The same bounds at `instances` slots for every entity, without the per-entity counts.
    pub fn at(&self, instances: NonZeroU8) -> Bounds {
        Bounds::uniform(instances, self.int_max)
    }

    /// ` (Loan=4, Member=1)` after a bounds line, or nothing without per-entity counts.
    pub fn per_entity_note(&self) -> String {
        match self.per_entity.is_empty() {
            true => String::new(),
            false => format!(
                " ({})",
                self.per_entity
                    .iter()
                    .map(|(id, n)| format!("{id}={n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub(crate) u16);

        impl $name {
            pub fn index(self) -> usize {
                usize::from(self.0)
            }

            pub(crate) fn at(index: usize) -> Self {
                $name(u16::try_from(index).expect("lifecycle id overflow"))
            }

            /// The id at an index a system's own list gave out (`var_ids`, `action_ids`).
            pub fn at_index(index: usize) -> Self {
                Self::at(index)
            }
        }
    };
}

id_type!(EntId);
id_type!(VarId);
id_type!(ActId);

/// How an entity's slots start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Birth {
    /// Some use case creates it: every slot starts absent.
    Created,
    /// No use case creates it (master data): every slot starts present at base.
    PreExisting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityDecl {
    pub key: EntityKey,
    pub id: String,
    pub label: String,
    pub birth: Birth,
    /// The entity's slots under the system's bounds (`Bounds::of`).
    pub slots: NonZeroU8,
    pub exists: VarId,
    /// View axes: state columns in declaration order, then proposition vars.
    pub columns: Vec<VarId>,
    /// One per relate where this entity holds the foreign key.
    pub owners: Vec<VarId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarDecl {
    pub kind: VarKind,
    pub domain: Domain,
    /// Value of an absent or deleted slot, and the creation default.
    pub base: Value,
    pub start: Start,
    pub site: Site,
    /// `@end(..)` values of a column: a slot may stay at one for good.
    pub ends: Vec<Value>,
}

impl VarDecl {
    /// The values a choice of any value offers.
    pub fn offered(&self, ts: &super::TransitionSystem) -> impl Iterator<Item = Value> {
        (0..self.domain.size(ts)).map(Value::at)
    }

    /// The numbers of an Int-typed column.
    pub fn ints(&self) -> Option<&Ints> {
        self.domain.ints()
    }

    /// Each number of an Int-typed column, by value, and the value `k` more, where the column has it.
    pub fn sums(&self, k: i64) -> impl Iterator<Item = (Value, Value)> + '_ {
        let numbers = self.ints().into_iter().flat_map(Ints::iter);
        numbers.filter_map(move |n| {
            let to = self.domain.of_number(n.checked_add(k)?)?;
            Some((self.domain.of_number(n)?, to))
        })
    }

    /// The guard that the column in `slot` has a number `k` more than its own: `col <= int_max -
    /// k` over `0..=int_max`, and the numbers past it one by one. `None` where every number it has
    /// from `-k` up does.
    pub fn room(&self, k: i64, slot: &Term, int_max: u8) -> Option<Pred> {
        let numbers = || self.ints().into_iter().flat_map(Ints::iter);
        let top = i64::from(int_max);
        let past: Vec<i64> = numbers().filter(|n| *n > top).collect();
        if k == 0 || (k < 0 && past.is_empty()) {
            return None;
        }
        // Of `0..=int_max`, those whose sum is in it too: for `k < 0` all that `Floor` lets by.
        let within = Pred::Cmp(slot.clone(), CmpOp::Le, Term::Int(top - k.max(0)));
        let more =
            numbers().filter(|n| (*n > top || n + k > top) && numbers().any(|to| to == n + k));
        let more: Vec<Term> = more.map(Term::Int).collect();
        Some(match more.is_empty() {
            true => within,
            false => Pred::Or(vec![within, Pred::In(slot.clone(), more)]),
        })
    }
}

/// The value a var holds in the initial states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Base,
    /// Any domain value: a variation column of a pre-existing entity (vision rule 5), or the
    /// owner of a pre-existing N:1 child.
    Any,
    /// The slot's own index: the owner of a pre-existing 1:1 child, so no two children share
    /// a parent at the start.
    Identity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VarKind {
    Exists(EntId),
    Column {
        entity: EntId,
        column: String,
        /// `transitions` names this column.
        lifecycle: bool,
        /// Typed by a `variation`: the actor chooses the value.
        variation: bool,
    },
    /// A comparison proposition a `drives(UC, E, cmp, bool)` names.
    Prop {
        entity: EntId,
        key: String,
    },
    /// Index of the parent slot this child slot belongs to, for one foreign key.
    Owner {
        child: EntId,
        parent: EntId,
        fk: FkId,
        /// The key's `.role(..)`, which names the var in place of the parent.
        role: Option<String>,
    },
    /// The run mark of a use case split into k transaction groups, on each slot of an
    /// entity a step before the last writes: the last step of a pending run that wrote the
    /// row (`Domain::Enum` of `none`, `1`, .., `k-1`). Not a view axis, and a delete does
    /// not reset it.
    Run {
        entity: EntId,
        /// The use case id.
        usecase: String,
    },
    /// Whether `event` was raised on this row (docs/state-derivation.md, "Triggers"): the
    /// last step of every use case that raises it sets it, the first step of every use case
    /// the event triggers reads it, nothing clears it, a delete does not reset it (as `Run`),
    /// and it is not a view axis. `Domain::Bool`, base `FALSE`.
    ///
    /// With `handler`, the counter of one counted edge `triggers(Ev, UC).counted(k)`
    /// (docs/design/counted-events.md): `Domain::Enum` of `0`..`k` and `over`, base `0`; the
    /// last step of a raiser adds one, the first step of the handler takes one, and a raise
    /// at `k` moves it to `over`, which stays.
    Raised {
        entity: EntId,
        /// The event id.
        event: String,
        /// The use case id of a counted edge's handler; `None` for the latch.
        handler: Option<String>,
    },
    Now,
}

impl VarKind {
    /// The entity whose slots the var has one byte per; `None` for `now`.
    pub fn entity(&self) -> Option<EntId> {
        match *self {
            VarKind::Exists(e) => Some(e),
            VarKind::Column { entity, .. }
            | VarKind::Prop { entity, .. }
            | VarKind::Run { entity, .. }
            | VarKind::Raised { entity, .. } => Some(entity),
            VarKind::Owner { child, .. } => Some(child),
            VarKind::Now => None,
        }
    }
}

/// Finite by construction: every domain has a size under `Bounds`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Domain {
    /// absent | present | deleted
    Existence,
    /// Declared values in declared casing and order.
    Enum(Vec<String>),
    /// null | the declared values: an `Enum` column marked `@null`. As in `NullableInt`, null
    /// is value 0 and declared value `i` is value `i + 1`.
    NullableEnum(Vec<String>),
    Bool,
    /// null | false | true: a `Bool` column marked `@null`, null first as in `NullableEnum`.
    NullableBool,
    /// null | present
    Nullable,
    /// The numbers a run explores in the column.
    Int(Ints),
    /// null | the numbers a run explores in the column
    NullableInt(Ints),
    /// A slot of the parent entity; `optional` adds `null` (not linked) as value 0.
    Instance {
        parent: EntId,
        optional: bool,
    },
}

/// The numbers a run explores in a column, in order, so that one value of an Int-typed domain is
/// below another exactly when its number is: `0..=top` and then `beyond`, the constants past it
/// that the model compares the column with or writes to it (`build/constants.rs`). Columns that a
/// copy, a comparison or a sum joins have the same ones, so a value is copied as it is
/// (`TransitionSystem::joined_apart`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ints {
    top: u8,
    /// `None` where there are none.
    beyond: Option<std::sync::Arc<[i64]>>,
}

/// The `i`-th number of `0..=top` and then `beyond`. Past the last, one more than it for each.
fn number_at(top: u8, beyond: &[i64], i: usize) -> i64 {
    match i.checked_sub(usize::from(top) + 1) {
        None => i as i64,
        Some(j) => match (beyond.get(j), beyond.last()) {
            (Some(n), _) => *n,
            (None, Some(last)) => last.saturating_add((j - beyond.len()) as i64 + 1),
            (None, None) => i as i64,
        },
    }
}

/// Where `n` is in `0..=top` and then `beyond`.
fn place_of(top: u8, beyond: &[i64], n: i64) -> Option<usize> {
    match (0..=i64::from(top)).contains(&n) {
        true => usize::try_from(n).ok(),
        false => (beyond.binary_search(&n).ok()).map(|j| usize::from(top) + 1 + j),
    }
}

impl Ints {
    /// `0..=top`.
    pub const fn up_to(top: u8) -> Ints {
        Ints { top, beyond: None }
    }

    fn beyond(&self) -> &[i64] {
        self.beyond.as_deref().unwrap_or_default()
    }

    /// `0..=top` and those of `more` past it.
    pub fn with(top: u8, more: impl IntoIterator<Item = i64>) -> Ints {
        let past = more.into_iter().filter(|n| *n > i64::from(top));
        let past: Vec<i64> = past
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        Ints {
            top,
            beyond: (!past.is_empty()).then(|| past.into()),
        }
    }

    /// How many numbers.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        usize::from(self.top) + 1 + self.beyond().len()
    }

    /// The `i`-th number. Past the last, one more than it for each: no value of the domain is.
    pub(crate) fn at(&self, i: usize) -> i64 {
        number_at(self.top, self.beyond(), i)
    }

    /// Where `n` is in them.
    pub(crate) fn index(&self, n: i64) -> Option<usize> {
        place_of(self.top, self.beyond(), n)
    }

    pub fn iter(&self) -> impl Iterator<Item = i64> + '_ {
        (0..=i64::from(self.top)).chain(self.beyond().iter().copied())
    }

    /// The runs of numbers with no gap, each by its ends: `0..=top` first.
    pub fn runs(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        let past = self.beyond().chunk_by(|a, b| a + 1 == *b);
        std::iter::once((0, i64::from(self.top)))
            .chain(past.map(|run| (run[0], run[run.len() - 1])))
    }

    /// Whether they are `0..=top` alone, so that a value's place is its number.
    pub fn is_run(&self) -> bool {
        self.beyond().is_empty()
    }

    /// The greatest.
    pub fn most(&self) -> i64 {
        self.beyond().last().copied().unwrap_or(i64::from(self.top))
    }
}

impl std::fmt::Display for Ints {
    /// `0..5`, and the numbers past it: `0..5, 499..501`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, (from, to)) in self.runs().enumerate() {
            let comma = if i == 0 { "" } else { ", " };
            match i > 0 && from == to {
                true => write!(f, "{comma}{from}")?,
                false => write!(f, "{comma}{from}..{to}")?,
            }
        }
        Ok(())
    }
}

impl Domain {
    /// The integer a proof writes for `value`, which has no list of the numbers a run explores: a
    /// number itself, one higher where the domain has null, which is 0; else the value's place.
    pub fn code(&self, value: Value) -> i64 {
        match self.is_numeric() {
            true => self
                .number(value)
                .map_or(0, |n| n + i64::from(self.has_null())),
            false => i64::from(value.0),
        }
    }

    /// The value `code` is of. A number past the numbers a run explores has one while it fits a
    /// byte; one between them has none.
    pub fn of_code(&self, code: i64) -> Option<Value> {
        let null = i64::from(self.has_null());
        match self.ints() {
            Some(_) if null == 1 && code == 0 => Some(Value::NULL),
            Some(ints) => self.of_number(code - null).or_else(|| {
                let past = ints.is_run() && code > 0;
                past.then(|| u8::try_from(code).ok().map(Value))?
            }),
            None => u8::try_from(code).ok().map(Value),
        }
    }

    /// How many values the domain has in `ts`: an owner's domain is its parent's slots.
    pub fn size(&self, ts: &super::TransitionSystem) -> usize {
        match self {
            Domain::Existence => 3,
            Domain::Enum(values) => values.len(),
            Domain::NullableEnum(values) => values.len() + 1,
            Domain::Bool | Domain::Nullable => 2,
            Domain::NullableBool => 3,
            Domain::Int(ints) => ints.len(),
            Domain::NullableInt(ints) => ints.len() + 1,
            Domain::Instance { parent, optional } => ts.slots(*parent) + usize::from(*optional),
        }
    }

    /// The integer a value stands for, for Int-typed domains.
    pub fn number(&self, value: Value) -> Option<i64> {
        match self {
            Domain::Int(ints) => Some(ints.at(usize::from(value.0))),
            Domain::NullableInt(ints) => (value.0 > 0).then(|| ints.at(usize::from(value.0) - 1)),
            _ => None,
        }
    }

    /// The value standing for an integer, when the domain holds it.
    pub fn of_number(&self, n: i64) -> Option<Value> {
        match self {
            // No value past a byte: none for the top of a nullable Int at 255, which the build
            // then reports (`DomainTooLarge`, `IntLiteralOutOfBounds`), never a wrap to null.
            Domain::Int(ints) => u8::try_from(ints.index(n)?).ok().map(Value),
            Domain::NullableInt(ints) => u8::try_from(ints.index(n)? + 1).ok().map(Value),
            _ => None,
        }
    }

    /// What `value` is in `other`, a domain of this kind with every number of this one.
    pub(crate) fn value_in(&self, value: Value, other: &Domain) -> Value {
        match self.number(value) {
            Some(n) => other.of_number(n).unwrap_or(value),
            None => value,
        }
    }

    /// The numbers of an Int-typed domain.
    pub fn ints(&self) -> Option<&Ints> {
        match self {
            Domain::Int(ints) | Domain::NullableInt(ints) => Some(ints),
            _ => None,
        }
    }

    /// The owner value naming a parent slot.
    pub fn of_slot(&self, slot: u8) -> Value {
        match self {
            Domain::Instance { optional: true, .. } => Value(slot + 1),
            _ => Value(slot),
        }
    }

    /// The parent slot an owner value names; `None` for an unlinked optional owner.
    pub fn slot(&self, value: Value) -> Option<u8> {
        match self {
            Domain::Instance { optional: true, .. } => value.0.checked_sub(1),
            _ => Some(value.0),
        }
    }

    /// How many values a column of this domain has, null included: the count
    /// the build gates with `admits` and reports in `DomainTooLarge`. `None` for the
    /// existence and owner domains, which no column has.
    pub fn column_values(&self) -> Option<usize> {
        match self {
            Domain::Enum(names) => Some(Domain::enum_values(names.len(), false)),
            Domain::NullableEnum(names) => Some(Domain::enum_values(names.len(), true)),
            Domain::Bool | Domain::Nullable => Some(Domain::enum_values(2, false)),
            Domain::NullableBool => Some(Domain::enum_values(2, true)),
            Domain::Int(ints) => Some(ints.len()),
            Domain::NullableInt(ints) => Some(ints.len() + 1),
            Domain::Existence | Domain::Instance { .. } => None,
        }
    }

    /// The values of an Enum or Bool domain with `declared` declared values: one more for null.
    pub fn enum_values(declared: usize, nullable: bool) -> usize {
        declared + usize::from(nullable)
    }

    /// A domain of `values` values fits a `Value`, a byte: at most 256 values. The build gives
    /// a column past it no var (`DomainTooLarge`); the Kani harnesses below prove that every
    /// value of an admitted domain reads back and none wraps.
    pub fn admits(values: usize) -> bool {
        values <= usize::from(u8::MAX) + 1
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Domain::Int(_) | Domain::NullableInt(_))
    }

    /// The domain has a null value, `Value::NULL`: a column marked `@null`.
    pub fn has_null(&self) -> bool {
        matches!(
            self,
            Domain::Nullable
                | Domain::NullableInt(_)
                | Domain::NullableEnum(_)
                | Domain::NullableBool
        )
    }

    /// The declared values of an Enum domain, with or without null.
    pub fn names(&self) -> Option<&[String]> {
        match self {
            Domain::Enum(values) | Domain::NullableEnum(values) => Some(values),
            _ => None,
        }
    }

    /// The value of declared value `i` of an Enum domain (`false` is 0 and `true` 1 of a Bool
    /// one): `i`, or `i + 1` past the null of a nullable one.
    pub fn of_variant(&self, i: usize) -> Value {
        let shift = usize::from(matches!(
            self,
            Domain::NullableEnum(_) | Domain::NullableBool
        ));
        Value::at(i + shift)
    }

    /// `of_variant`, or `None` for a declared value past a byte, which only a domain the build
    /// rejects (`DomainTooLarge`) has.
    fn variant_value(&self, i: usize) -> Option<Value> {
        let shift = usize::from(matches!(
            self,
            Domain::NullableEnum(_) | Domain::NullableBool
        ));
        u8::try_from(i + shift).ok().map(Value)
    }

    /// The declared value an Enum or Bool value stands for, as `of_variant` numbers it; `None`
    /// for null.
    pub fn variant(&self, value: Value) -> Option<usize> {
        match self {
            Domain::NullableEnum(_) | Domain::NullableBool => {
                value.0.checked_sub(1).map(usize::from)
            }
            _ => Some(usize::from(value.0)),
        }
    }

    /// The value of the declared value `name` of an Enum domain, matched exactly or else
    /// ignoring ASCII case.
    pub fn of_name(&self, name: &str) -> Option<Value> {
        let values = self.names()?;
        values
            .iter()
            .position(|v| v == name)
            .or_else(|| values.iter().position(|v| v.eq_ignore_ascii_case(name)))
            .and_then(|i| self.variant_value(i))
    }

    /// The name of an Enum value; `None` for null or a value of another domain.
    pub fn name(&self, value: Value) -> Option<&str> {
        self.names()?.get(self.variant(value)?).map(String::as_str)
    }

    /// The value standing for `b` in a Bool domain.
    pub fn of_bool(&self, b: bool) -> Value {
        self.of_variant(usize::from(b))
    }

    /// The truth a Bool value stands for; `None` for null or a value of another domain.
    pub fn truth(&self, value: Value) -> Option<bool> {
        match self {
            Domain::Bool | Domain::NullableBool => self.variant(value).map(|i| i == 1),
            _ => None,
        }
    }

    /// The domain without its null: what a column holds while it is present.
    pub fn without_null(&self) -> Domain {
        match self {
            Domain::NullableEnum(values) => Domain::Enum(values.clone()),
            Domain::NullableBool => Domain::Bool,
            Domain::NullableInt(ints) => Domain::Int(ints.clone()),
            other => other.clone(),
        }
    }

    /// Two columns of these domains compare with `==` / `!=`: both Int-typed, or of one
    /// domain apart from null.
    pub fn compares_with(&self, other: &Domain) -> bool {
        (self.is_numeric() && other.is_numeric()) || self.without_null() == other.without_null()
    }
}

/// A value is a domain index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Value(pub u8);

impl Value {
    /// The value of index `i` of a domain. A value is a byte, and a domain of more than 256
    /// values is a build error (`DomainTooLarge`) whose column gets no var, so no index past
    /// 255 reaches here: one that does is a bug, and panics rather than wrap onto another value.
    pub fn at(i: usize) -> Value {
        match u8::try_from(i) {
            Ok(v) => Value(v),
            Err(_) => {
                panic!("value index {i} past a byte: a domain of more than 256 values was built")
            }
        }
    }

    pub const ABSENT: Value = Value(0);
    pub const PRESENT: Value = Value(1);
    pub const DELETED: Value = Value(2);
    pub const FALSE: Value = Value(0);
    pub const TRUE: Value = Value(1);
    pub const NULL: Value = Value(0);
}

/// Which model fact an item of the system came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModelRef {
    /// Index into `SemanticModel::state_transitions`.
    Transition(usize),
    ColumnEffect(usize),
    /// Index into `SemanticModel::links`.
    Link(usize),
    /// Index into `SemanticModel::column_choices`.
    ColumnChoice(usize),
    PropositionEffect(usize),
    Forbidden(usize),
    EntityInvariant(usize),
    Required(usize),
    Exclusive(usize),
    CrossForbidden(usize),
    CrossInvariant(usize),
    Quantifier(usize),
    /// Index into `SemanticModel::declared_indexes`.
    DeclaredIndex(usize),
    TemporalAssertion(usize),
    TemporalProperty(usize),
    /// Index into `SemanticModel::relations`.
    Relation(usize),
    Column {
        entity: EntityKey,
        column: String,
    },
    Entity(EntityKey),
    UseCase(UseCaseKey),
    /// A condition's `holds` body.
    Condition(ConditionKey),
    /// Added by the system itself (the clock).
    Synthesized,
}

/// Provenance of a system item: the model fact and, when the source has one, its span.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub fact: ModelRef,
    pub span: Option<LocatedSpan>,
}

impl Site {
    pub fn new(fact: ModelRef, span: &Option<LocatedSpan>) -> Self {
        Site {
            fact,
            span: span.clone(),
        }
    }

    pub fn bare(fact: ModelRef) -> Self {
        Site { fact, span: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The use case id, `<id>_<n>` for the n-th transaction group of a split use case, or
    /// `Tick`.
    pub name: String,
    /// The action's id in the system it was built in. `restrict_to` keeps it, so it names
    /// one action across a cone, its sub-lifecycle, and the whole system, where `name` may
    /// not (a use case `Go_1` beside a split use case `Go`).
    pub source: ActId,
    pub origin: ActionOrigin,
    /// The use case declaration, or `Synthesized` for `Tick`.
    pub site: Site,
    /// At most one `New` or `Existing` param per entity, and at most one `Parent` param per key,
    /// so two keys to one parent are two rows. An effect may write a `Parent` param too
    /// (`updates(UC, E).role(role)`): [`Action::writes_row`] says which rows the action writes.
    pub params: Vec<Param>,
    /// Conjunction, read on the pre-state.
    pub guards: Vec<Guard>,
    /// Simultaneous: read the pre-state, write the post-state.
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionOrigin {
    /// One atomic action per transaction group of the use case (vision rule 6).
    UseCase {
        uc: UseCaseKey,
        /// The first BUC that contains the use case, as provenance names it.
        buc: Option<BucKey>,
        /// The transaction group of a split use case, from 1; `None` for one of one group.
        step: Option<u8>,
        /// The tracked event this copy of the first step runs on, when several events
        /// trigger the use case (`<UC>_by_<Ev>`); `None` otherwise.
        trigger: Option<EventKey>,
        /// The entity of a `.many()` line, for the step that adds one row of it to a call
        /// (`<UC>_more_<E>`, `build/many.rs`); `None` for every other action.
        more: Option<EntityKey>,
    },
    /// The `now` tick; exists only when a predicate reads `now`.
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Param {
    pub entity: EntId,
    pub role: ParamRole,
    /// The invoked API whose `creates` makes the use case create this instance; `None` for a
    /// direct `creates` or any other role.
    pub via_api: Option<ApiKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamRole {
    /// The lowest-index absent slot.
    New,
    /// Any present slot.
    Existing,
    /// A present slot that a child of `key` belongs to; the action does not write it. Each
    /// key has its own, so two keys to one parent range over the parent's rows independently.
    Parent { key: FkId },
    /// A row that step `step` of the same run of this use case wrote, matched by its run mark
    /// (`VarKind::Run`) rather than by its existence. The action does not write it, reads it
    /// as the row of its entity, links it to the rows it writes, and advances its mark.
    Earlier { step: u8 },
    /// A present row of a mark entity that the use case a tracked event triggers does not
    /// otherwise bind, selected by the event's mark (`GuardWhy::Raised`) and, when one direct
    /// key joins the two entities, linked to the action's row of the other by it. The action
    /// does not write it.
    Triggered,
}

impl ParamRole {
    /// `New` or `Existing`: a row the action writes, not a parent it only reads.
    pub fn is_written(self) -> bool {
        matches!(self, ParamRole::New | ParamRole::Existing)
    }

    /// A written row, an `Earlier` one, or a `Triggered` one: the action's one row of its
    /// entity, which keys, condition atoms, copies, and after-asserts read.
    pub fn is_row(self) -> bool {
        !matches!(self, ParamRole::Parent { .. })
    }

    /// A param whose slot names the instance `.fair` is fair for: every role but `New`, whose
    /// slot `Fair_P` binds inside `WF_vars`, so the lowest absent slot moving on does not
    /// reset the instance's claim. The TLA+ printer and the liveness check both read this.
    pub fn keys_fair_instance(self) -> bool {
        self != ParamRole::New
    }

    /// What a slot's `exists` var must hold for a param of this role to bind it: absent for
    /// `New`, which takes the lowest such slot, present for a row that exists, and anything
    /// for `Earlier`, which its run mark matches whether or not the slot is present.
    pub fn binds_exists(self) -> Option<Value> {
        match self {
            ParamRole::New => Some(Value::ABSENT),
            ParamRole::Existing | ParamRole::Parent { .. } | ParamRole::Triggered => {
                Some(Value::PRESENT)
            }
            ParamRole::Earlier { .. } => None,
        }
    }
}

/// A guard holds on the pre-state, or, when it reads `At::Next`, on the pre-state and the
/// successor together: such a guard filters the successors after the effects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    pub pred: Pred,
    pub why: GuardWhy,
    pub site: Site,
}

impl Guard {
    /// The clock's guard, an addition's `Room` or the cases of a `Sum`: it reads the Int range's
    /// top, which the prover's encoding does not have, so the prover drops it.
    pub fn reads_bound(&self) -> bool {
        match self.why {
            GuardWhy::Clock | GuardWhy::Room => true,
            GuardWhy::Sum { .. } => matches!(self.pred, Pred::Or(_)),
            _ => false,
        }
    }

    pub fn reads_successor(&self) -> bool {
        self.pred.reads_next()
    }

    /// The terms of a `GuardWhy::Sum` guard, which `Sum::pred` built.
    pub fn sum(&self) -> Option<Sum> {
        let GuardWhy::Sum { minus } = self.why else {
            return None;
        };
        let cases = match &self.pred {
            Pred::Or(cases) => cases,
            Pred::Cmp(after, CmpOp::Eq, Term::Arith(sum)) => {
                return Some(Sum {
                    before: sum.lhs.clone(),
                    amount: sum.rhs.clone(),
                    after: after.clone(),
                    minus,
                })
            }
            _ => return None,
        };
        let Some(Pred::And(case)) = cases.first() else {
            return None;
        };
        let term = |i: usize| match case.get(i) {
            Some(Pred::Cmp(t, CmpOp::Eq, Term::Lit(_))) => Some(t.clone()),
            _ => None,
        };
        Some(Sum {
            before: term(0)?,
            amount: term(1)?,
            after: term(2)?,
            minus,
        })
    }

    /// The column a `GuardWhy::Copy` guard gives the calculated value of a `@derived` column, and
    /// that value; `None` for a copy of what a column holds.
    pub fn calculated_copy(&self) -> Option<(&Term, &Term)> {
        match &self.pred {
            Pred::Cmp(to, CmpOp::Eq, from @ Term::Arith(_)) if self.why == GuardWhy::Copy => {
                Some((to, from))
            }
            _ => None,
        }
    }

    /// The var a `GuardWhy::Copy` guard pins in the successor. The guard constrains nothing
    /// else, so a system without that var drops it. The guard is `target' = source`, or, between
    /// an Enum or Bool column with null and one without, a disjunction of `target' = v /\
    /// source = v`; either way its first term is the target. `None` for a copy of a calculated
    /// number: one outside the Int range stops the step, so the guard constrains more.
    pub fn copy_target(&self) -> Option<VarId> {
        if self.why != GuardWhy::Copy || self.calculated_copy().is_some() {
            return None;
        }
        match self.pred.terms().next() {
            Some(Term::Slot {
                var,
                at: At::Next(_),
            }) => Some(*var),
            _ => None,
        }
    }
}

/// `after = before - amount` (`+` unless `minus`). `after` is an Int slot; the other two are Int
/// slots or the arithmetic of a `@derived` column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sum {
    pub before: Term,
    pub amount: Term,
    pub after: Term,
    pub minus: bool,
}

impl Sum {
    /// The numbers of its columns, which it joins.
    pub fn ints<'a>(&self, ts: &'a super::TransitionSystem) -> &'a Ints {
        match &self.after {
            Term::Slot { var, .. } => ts
                .var(*var)
                .ints()
                .expect("a sum goes into a number column"),
            _ => unreachable!("a sum goes into a slot"),
        }
    }

    /// Whether it adds what two columns hold, and no calculated number.
    pub fn of_slots(&self) -> bool {
        !matches!(self.before, Term::Arith(_)) && !matches!(self.amount, Term::Arith(_))
    }

    /// The sum as a predicate over the numbers `ints`: one case for each value of
    /// `before` and `amount` whose sum the range holds. Written in cases, it needs no
    /// arithmetic of its readers. With a calculated number in it, whose values no range lists, it
    /// is `after = before op amount`. `Guard::sum` reads the terms back from either.
    pub fn pred(&self, ints: &Ints) -> Pred {
        if !self.of_slots() {
            let sum = Term::Arith(Box::new(Arith {
                column: String::new(),
                lhs: self.before.clone(),
                op: match self.minus {
                    true => ArithOp::Sub,
                    false => ArithOp::Add,
                },
                rhs: self.amount.clone(),
            }));
            return Pred::Cmp(self.after.clone(), CmpOp::Eq, sum);
        }
        let domain = Domain::Int(ints.clone());
        let is = |t: &Term, n: i64| Some((t.clone(), domain.of_number(n)?));
        let mut cases = Vec::new();
        for before in ints.iter() {
            for amount in ints.iter() {
                let after = before + if self.minus { -amount } else { amount };
                let case = [
                    is(&self.before, before),
                    is(&self.amount, amount),
                    is(&self.after, after),
                ];
                if let Some(case) = case.into_iter().collect::<Option<Vec<_>>>() {
                    let is = |(t, v)| Pred::Cmp(t, CmpOp::Eq, Term::Lit(v));
                    cases.push(Pred::And(case.into_iter().map(is).collect()));
                }
            }
        }
        Pred::Or(cases)
    }

    /// How many cases `pred` lists.
    #[cfg(any(test, feature = "shadow"))]
    pub(crate) fn cases(&self, ints: &Ints) -> usize {
        (0..ints.len())
            .map(|before| self.amounts(before, ints).count())
            .sum()
    }

    /// The amounts, by value, that `pred` lists a case for beside `before`, in its order.
    #[cfg(any(test, feature = "shadow"))]
    fn amounts<'a>(&'a self, before: usize, ints: &'a Ints) -> impl Iterator<Item = usize> + 'a {
        (0..ints.len()).filter(move |amount| {
            let by = ints.at(*amount);
            let after = ints.at(before) + if self.minus { -by } else { by };
            ints.index(after).is_some()
        })
    }

    /// Where `pred` lists the case of `before` and `amount`; `None` where the range does not hold
    /// their sum.
    #[cfg(any(test, feature = "shadow"))]
    pub(crate) fn case(&self, before: u8, amount: u8, ints: &Ints) -> Option<usize> {
        let (before, amount) = (usize::from(before), usize::from(amount));
        let at = self.amounts(before, ints).position(|a| a == amount)?;
        let earlier = (0..before).map(|b| self.amounts(b, ints).count());
        (before < ints.len()).then(|| earlier.sum::<usize>() + at)
    }
}

impl Pred {
    /// Calls `f` with every leaf term of the predicate, in the order of `terms`. It recurses over
    /// the tree rather than keeping a stack on the heap, so a Kani harness can walk a tree of
    /// symbolic leaves (`cone.rs`, `proofs`); `pred_reads` walks it this way.
    pub fn each_term<'p>(&'p self, f: &mut impl FnMut(&'p Term)) {
        match self {
            Pred::True | Pred::False => {}
            Pred::Cmp(a, _, b) => {
                a.each_leaf(f);
                b.each_leaf(f);
            }
            Pred::In(a, values) => {
                a.each_leaf(f);
                values.iter().for_each(|v| v.each_leaf(f));
            }
            Pred::Not(body)
            | Pred::Forall { body, .. }
            | Pred::Exists { body, .. }
            | Pred::Count { body, .. } => body.each_term(f),
            Pred::Total(total) => {
                for a in &total.addends {
                    a.of.each_term(f);
                    a.amount.iter().for_each(|t| t.each_leaf(f));
                }
                total.than.each_leaf(f);
            }
            Pred::And(parts) | Pred::Or(parts) => parts.iter().for_each(|p| p.each_term(f)),
        }
    }

    /// Every node of the predicate, itself first, then its parts left to right.
    pub fn nodes(&self) -> impl Iterator<Item = &Pred> {
        let mut stack = vec![self];
        std::iter::from_fn(move || {
            let pred = stack.pop()?;
            match pred {
                Pred::True | Pred::False | Pred::Cmp(..) | Pred::In(..) => {}
                Pred::Not(body)
                | Pred::Forall { body, .. }
                | Pred::Exists { body, .. }
                | Pred::Count { body, .. } => stack.push(body),
                Pred::Total(total) => stack.extend(total.addends.iter().rev().map(|a| &a.of)),
                Pred::And(parts) | Pred::Or(parts) => stack.extend(parts.iter().rev()),
            }
            Some(pred)
        })
    }

    /// Every leaf term of the predicate, left to right: arithmetic is given as the terms it
    /// reads (`Term::leaves`).
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        self.operands().flat_map(Term::leaves)
    }

    /// Every term the predicate compares, left to right, arithmetic whole.
    pub fn operands(&self) -> impl Iterator<Item = &Term> {
        self.nodes().flat_map(|pred| {
            let (first, second, rest): (_, _, &[Term]) = match pred {
                Pred::Cmp(a, _, b) => (Some(a), Some(b), &[]),
                Pred::In(a, vs) => (Some(a), None, vs),
                _ => (None, None, &[]),
            };
            let total = match pred {
                Pred::Total(total) => Some(total.numbers()),
                _ => None,
            };
            (first.into_iter().chain(second).chain(rest)).chain(total.into_iter().flatten())
        })
    }

    /// Whether some slot reference points into the successor. The guard scan and the paths
    /// without a plan (`pre_guards_hold`) ask this per guard and binding, so it walks the tree
    /// in place: `terms` keeps a stack on the heap.
    pub fn reads_next(&self) -> bool {
        match self {
            Pred::True | Pred::False => false,
            Pred::Cmp(a, _, b) => a.reads_next() || b.reads_next(),
            Pred::In(a, values) => a.reads_next() || values.iter().any(Term::reads_next),
            Pred::Not(body)
            | Pred::Forall { body, .. }
            | Pred::Exists { body, .. }
            | Pred::Count { body, .. } => body.reads_next(),
            Pred::Total(total) => {
                total.numbers().any(Term::reads_next)
                    || total.addends.iter().any(|a| a.of.reads_next())
            }
            Pred::And(parts) | Pred::Or(parts) => parts.iter().any(Pred::reads_next),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardWhy {
    /// `transitions(UC, E.col, from -> to)`: the column is one of the `from` values.
    TransitionFrom,
    /// The child param belongs to the parent param, or is unlinked before a created parent
    /// links it.
    Owner,
    /// `links`, `relinks` or `unlinks(UC, Child, Parent)`, by the kind of the
    /// `ModelRef::Link` at its site: the child param is unlinked on the key before a `links`,
    /// linked before a `relinks`, and linked (to the bound parent, when the step writes one)
    /// before an `unlinks`.
    Link,
    /// `now` has room to tick.
    Clock,
    /// `holds(Cond, ..)` of a condition that `applies_to` the use case. `later` is the entity
    /// it reads that only a later transaction group of the use case writes
    /// (`GuardReadsLaterStep`).
    Condition {
        cond: ConditionKey,
        later: Option<EntityKey>,
    },
    /// `transitions(..).when(Cond)` or `chooses(.., value).when(Cond)`: the successor takes an
    /// arm, or a value, of the column whose guard held on the pre-state. `cond` is the first
    /// guarded arm's or value's condition.
    ArmCondition { cond: ConditionKey },
    /// `sets(UC, E.column == F.source)`: the successor's column holds the source row's value.
    Copy,
    /// `sets(UC, E.col == E.col + k)`, `k > 0`: the sum stays in the Int range,
    /// `col <= int_max - k`. It reads the bound, as the clock's guard does.
    Room,
    /// `sets(UC, E.col == E.col - k)`, `k > 0`: the difference stays in the Int range,
    /// `col >= k`.
    Floor,
    /// `sets(UC, E.col == E.col - F.amount)` (`+` unless `minus`): the successor's column holds
    /// the sum, which stays in the Int range. `Guard::sum` gives its terms. It reads the bound.
    Sum { minus: bool },
    /// The successor's column is in its `@range`, or null. Its numbers are the range's own, so
    /// it reads no bound.
    Range,
    /// The run mark of the bound row is `step`: `0` on a row step 1 takes (in no run), `i`
    /// on a row of the run that step `i + 1` binds, `Earlier` or, where it writes the row
    /// again, `Existing` ([`Action::continues`]).
    Run { step: u8 },
    /// `<E>._raised_<Ev>` of the bound row is `true`: the event was raised on it, so the use
    /// case `triggers(Ev, UC)` starts may run on it.
    Raised { event: EventKey },
    /// `deletes(UC, Parent)` over a key whose `.on_delete` is `restrict`, `no_action`, or
    /// unset (the SQL default): no present child the step does not delete names the row, as
    /// the database rejects the delete otherwise.
    Restrict { fk: FkId },
    /// `creates(UC, Child).many()`: the row the call adds agrees with no row of its parent on
    /// a `@unique` set or a key that names the parent.
    RowsDiffer,
    /// `creates(UC, Child).many()`: the parent is as the call created it.
    AsCreated,
    /// `updates(UC, E).role(role)`: the row is not another row of `E` that the step writes.
    RolesDiffer,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// exists := present; the slot's columns are already at base.
    Create { param: u8 },
    /// exists := deleted; columns reset to base, and keys keep the rows they name.
    Delete { param: u8 },
    Assign {
        var: VarId,
        param: u8,
        rhs: Rhs,
        site: Site,
    },
    /// var := the `to` of an arm whose `from` the pre-state holds. Arms that share a `from`
    /// are a choice: one successor per arm, forked like `Choose` after the other effects.
    /// A `GuardWhy::ArmCondition` guard of the action filters the successors.
    Transition {
        var: VarId,
        param: u8,
        arms: Vec<Arm>,
        /// `sets(UC, E.col == E.col + k)` (or `- k`, a negative `k`): `k`, in a form that does
        /// not depend on the run's bounds; `arms` is its expansion `v -> v + k` over the values
        /// whose sum the run's Int range holds, which the explorer, TLC and the generated code
        /// read. The prover reads this, never the arms, as it reads `Choose::numbers`. `None`
        /// for a `transitions` column or a counter.
        offset: Option<i64>,
    },
    /// One successor per value. A `GuardWhy::ArmCondition` guard of the action filters the
    /// successors.
    Choose {
        var: VarId,
        param: u8,
        values: Vec<Choice>,
        /// The choice of every number of an Int column (`present`, a copy) in a form that
        /// does not depend on the run's bounds; `values` is its expansion at them, which the
        /// explorer, TLC and the generated code read. The prover reads this, never the list.
        numbers: Option<Numbers>,
    },
    /// now := now + 1 while now < int_max.
    Tick,
    /// `updates(UC, Child).each(Parent)`: what the step does to every row that matches.
    Each(Box<Each>),
}

/// One write for each present row of `child` for which `matches` holds on the
/// pre-state, and the amounts of those rows added to the rows they name. The rows follow from
/// the state and the params, so a binding does not name them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Each {
    pub child: EntId,
    /// Reads the child as `Bound(0)`.
    pub matches: Pred,
    pub sets: Vec<EachSet>,
    pub sums: Vec<EachSum>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EachSet {
    pub var: VarId,
    pub to: EachTo,
    /// The line that sets it; the use case's own for arms, which have theirs.
    pub site: Site,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EachTo {
    Lit(Value),
    /// From each value to one other; `matches` holds the column at one of them.
    Arms(Vec<Arm>),
}

/// `var` of a row gains (loses, for `minus`) the sum of `amount` over the matching children of
/// it. The step does not run where a result is no number of `var`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EachSum {
    pub var: VarId,
    pub of: SumRow,
    /// A number column of the child, read as `Bound(0)`.
    pub amount: VarId,
    pub minus: bool,
    pub site: Site,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SumRow {
    /// The row at a param of the action.
    Param(u8),
    /// The row the child names by this key.
    Key(VarId),
}

impl Each {
    /// `matches` on the row at `child`, a param.
    pub fn matches_at(&self, child: u8) -> Pred {
        super::build::rebind(&self.matches, &|at| match at {
            At::Bound(0) => At::Param(child),
            other => other,
        })
    }

    /// The `transitions` arms on `var`.
    pub fn arms_of(&self, var: VarId) -> impl Iterator<Item = &Arm> + '_ {
        (self.sets.iter().filter(move |s| s.var == var)).flat_map(|s| match &s.to {
            EachTo::Arms(arms) => arms.as_slice(),
            EachTo::Lit(_) => &[],
        })
    }

    pub fn writes(&self) -> impl Iterator<Item = VarId> + '_ {
        (self.sets.iter().map(|s| s.var)).chain(self.sums.iter().map(|s| s.var))
    }

    /// The vars it reads beside `matches`.
    pub fn value_reads(&self) -> impl Iterator<Item = VarId> + '_ {
        let arms = (self.sets.iter()).filter(|s| matches!(s.to, EachTo::Arms(_)));
        arms.map(|s| s.var).chain(self.sums.iter().flat_map(|s| {
            let key = match s.of {
                SumRow::Key(k) => Some(k),
                SumRow::Param(_) => None,
            };
            [s.var, s.amount].into_iter().chain(key)
        }))
    }
}

impl Action {
    /// What the action does to every matching row, if it does (`updates(..).each(..)`).
    pub fn each(&self) -> Option<&Each> {
        self.effects.iter().find_map(|e| match e {
            Effect::Each(e) => Some(&**e),
            _ => None,
        })
    }

    /// Whether the action adds a row to a call of its use case (`.many()`).
    pub fn adds_a_row(&self) -> bool {
        matches!(self.origin, ActionOrigin::UseCase { more: Some(_), .. })
    }

    /// Whether param `p` is a row an earlier step of the run wrote that this step updates or
    /// deletes: `Existing`, at the mark that step left. The use case's effect lines took the row
    /// then, so none applies to it here.
    pub fn continues(&self, p: usize) -> bool {
        matches!(self.origin, ActionOrigin::UseCase { step: Some(n), .. } if n > 1)
            && self.params[p].role == ParamRole::Existing && self.guards.iter().any(|g| {
            let at =
                |t: &Term| matches!(t, Term::Slot { at: At::Param(q), .. } if usize::from(*q) == p);
            matches!(g.why, GuardWhy::Run { step } if step > 0) && g.pred.terms().any(at)
        })
    }

    /// Whether the action writes the row of param `p`: one of its own rows, or a `Parent` that an
    /// effect writes (`updates(UC, E).role(role)`).
    pub fn writes_row(&self, p: usize) -> bool {
        self.params[p].role.is_written() || self.writes_by_role(p)
    }

    /// Whether `p` is a row the action writes by its role.
    pub fn writes_by_role(&self, p: usize) -> bool {
        matches!(self.params[p].role, ParamRole::Parent { .. })
            && self.effects.iter().any(|eff| match eff {
                Effect::Create { param }
                | Effect::Delete { param }
                | Effect::Assign { param, .. }
                | Effect::Transition { param, .. }
                | Effect::Choose { param, .. } => usize::from(*param) == p,
                Effect::Tick | Effect::Each(_) => false,
            })
    }

    /// The combinations of the values its effects choose from, before a guard drops any; `None`
    /// past `usize`.
    pub(crate) fn choices(&self) -> Option<usize> {
        (self.effects.iter()).try_fold(1usize, |n, eff| match eff {
            Effect::Choose { values, .. } => n.checked_mul(values.len()),
            _ => Some(n),
        })
    }

    /// Each `(var, param)` slot that two of the action's effects write (`Assign`,
    /// `Transition`, or `Choose`), once. The builder makes none: an action writes each slot
    /// at most once (`ConflictingEffects`, `DoubleModeledEnum`, a `chooses` that a write
    /// already covers is dropped, a counted trigger never counts its own raise). The native
    /// step and the TLA+ printer resolve two writes of one slot differently: the native step
    /// applies them in order and forks a choice after the rest, the printer keeps the first
    /// choice and lets a later `Transition` with a choice replace an earlier one. So
    /// `TransitionSystem::build` fails a model whose actions break the rule.
    pub fn slots_written_twice(&self) -> Vec<(VarId, u8)> {
        let mut seen: Vec<(VarId, u8)> = Vec::new();
        let mut twice: Vec<(VarId, u8)> = Vec::new();
        for eff in &self.effects {
            let slot = match eff {
                Effect::Assign { var, param, .. }
                | Effect::Transition { var, param, .. }
                | Effect::Choose { var, param, .. } => (*var, *param),
                Effect::Create { .. } | Effect::Delete { .. } | Effect::Tick | Effect::Each(_) => {
                    continue
                }
            };
            if seen.contains(&slot) {
                if !twice.contains(&slot) {
                    twice.push(slot);
                }
            } else {
                seen.push(slot);
            }
        }
        twice
    }
}

/// One `transitions` arm of an `Effect::Transition`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arm {
    pub from: Value,
    pub to: Value,
    /// The `transitions` line that declares it.
    pub site: Site,
    /// Its `.when` conditions, key and id: any of them enables it. Empty when unguarded.
    pub conds: Vec<(ConditionKey, String)>,
}

/// Every number an `Effect::Choose` of an Int column may pick, whatever the Int range: every
/// value from index `from` up, so `from` 0 is every value, and 1 every non-null one (every
/// number from 1 of a non-null column). `conds` are the `.when` conditions of the line that
/// asks for them, as `Choice::conds`: empty when unguarded.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Numbers {
    pub from: Value,
    pub conds: Vec<(ConditionKey, String)>,
    pub site: Site,
}

/// One value of an `Effect::Choose`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub value: Value,
    /// The `sets(.., col == present)`, copy or `chooses` line that asks for the value. A
    /// creation's own choice of a variation value has none.
    pub site: Option<Site>,
    /// The `.when` conditions of a `chooses(.., value)` or guarded `sets` line, as
    /// `Arm::conds`. Empty when unguarded.
    pub conds: Vec<(ConditionKey, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rhs {
    Lit(Value),
    /// The slot index of that param (owner assignment).
    Param(u8),
}

/// Where a slot reference points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// An action parameter.
    Param(u8),
    /// The n-th binder of the enclosing invariant, assert, or property, outermost first.
    Bound(u8),
    /// An action parameter's slot in the successor. A condition atom on a created param reads
    /// it, so the condition constrains what the action creates.
    Next(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Term {
    Slot {
        var: VarId,
        at: At,
    },
    /// A value of the other operand's domain.
    Lit(Value),
    /// An integer literal; compares numerically.
    Int(i64),
    /// The slot index of a bound entity (compared with an owner var).
    Index(At),
    Now,
    /// The value of an arithmetic `@derived` column, substituted where it is read. The column
    /// has no var of its own.
    Arith(Box<Arith>),
}

/// `lhs op rhs` over whole numbers. Its value is the true one, past the top of the Int range
/// and below 0 too, and null when either operand is. The operands are numeric slots, `Int`
/// literals, and arithmetic; the term is compared with numbers, never with a `Lit`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arith {
    /// The `@derived` column whose value it is, of the row its slots read: a printer whose
    /// rows hold the column reads it there. Empty for the addition of a `Sum`, which no column
    /// holds. No engine reads this name.
    pub column: String,
    pub lhs: Term,
    pub op: ArithOp,
    pub rhs: Term,
}

/// The whole number `lhs op rhs`. The build refuses arithmetic whose value can pass
/// `ARITH_MOST` either way, so nothing a system holds stays at the end of an `i64` here.
pub(crate) fn arith(op: ArithOp, lhs: i64, rhs: i64) -> i64 {
    match op {
        ArithOp::Add => lhs.saturating_add(rhs),
        ArithOp::Sub => lhs.saturating_sub(rhs),
        ArithOp::Mul => lhs.saturating_mul(rhs),
    }
}

/// What a walk of a term does at arithmetic under Kani. No harness builds arithmetic, and the
/// proof checks that: this is a failed assertion where one gets here. CBMC cannot see it from
/// the term, whose kind is symbolic, and would unwind the walk down both operands at each
/// depth up to its bound.
#[cfg(kani)]
pub(crate) fn no_arithmetic() -> ! {
    unreachable!("a harness built arithmetic")
}

/// The largest size of a value of a `Term::Arith`, or of one of its operands: the largest
/// integer of TLC, the narrowest of the engines that work it out.
pub(crate) const ARITH_MOST: i64 = i32::MAX as i64;

impl Term {
    /// The least and the greatest number it can be when each column and `now` is in
    /// `0..=int_max`; `None` for a term that is no number, or when a step on the way can pass
    /// `ARITH_MOST`.
    pub(crate) fn span(&self, ts: &super::TransitionSystem) -> Option<(i64, i64)> {
        match self {
            Term::Slot { var, .. } => Some((0, ts.most_number(*var))),
            Term::Now => Some((0, i64::from(ts.bounds.int_max))),
            Term::Int(n) => Some((*n, *n)),
            Term::Arith(a) => {
                let ((l0, l1), (r0, r1)) = (a.lhs.span(ts)?, a.rhs.span(ts)?);
                let ends = [(l0, r0), (l0, r1), (l1, r0), (l1, r1)].map(|(l, r)| arith(a.op, l, r));
                Some((*ends.iter().min()?, *ends.iter().max()?))
            }
            Term::Lit(_) | Term::Index(_) => None,
        }
        .filter(|(lo, hi)| -ARITH_MOST <= *lo && *hi <= ARITH_MOST)
    }

    /// The terms it reads, left to right: itself, or the operands of its arithmetic.
    pub fn leaves(&self) -> impl Iterator<Item = &Term> {
        let mut stack = Vec::new();
        let mut next = Some(self);
        std::iter::from_fn(move || {
            let mut term = next.take().or_else(|| stack.pop())?;
            while let Term::Arith(a) = term {
                stack.push(&a.rhs);
                term = &a.lhs;
            }
            Some(term)
        })
    }

    /// The one row whose columns the term reads, when it reads any.
    pub fn row(&self) -> Option<At> {
        let mut rows = self.leaves().filter_map(|t| match t {
            Term::Slot { at, .. } => Some(*at),
            _ => None,
        });
        let first = rows.next()?;
        rows.all(|at| at == first).then_some(first)
    }

    /// `leaves`, without a stack on the heap.
    pub fn each_leaf<'t>(&'t self, f: &mut impl FnMut(&'t Term)) {
        match self {
            #[cfg(kani)]
            Term::Arith(_) => no_arithmetic(),
            #[cfg(not(kani))]
            Term::Arith(a) => {
                a.lhs.each_leaf(f);
                a.rhs.each_leaf(f);
            }
            leaf => f(leaf),
        }
    }

    /// The term with each of its `leaves` replaced by what `f` makes of it.
    pub fn map_leaves(&self, f: &mut impl FnMut(&Term) -> Term) -> Term {
        match self {
            Term::Arith(a) => Term::Arith(Box::new(Arith {
                column: a.column.clone(),
                lhs: a.lhs.map_leaves(f),
                op: a.op,
                rhs: a.rhs.map_leaves(f),
            })),
            leaf => f(leaf),
        }
    }

    /// Whether it reads the successor.
    pub fn reads_next(&self) -> bool {
        match self {
            Term::Slot { at, .. } | Term::Index(at) => matches!(at, At::Next(_)),
            Term::Arith(a) => a.lhs.reads_next() || a.rhs.reads_next(),
            Term::Lit(_) | Term::Int(_) | Term::Now => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    /// The operator that holds exactly when the operands are swapped.
    pub(crate) fn mirrored(self) -> CmpOp {
        match self {
            CmpOp::Eq => CmpOp::Eq,
            CmpOp::Ne => CmpOp::Ne,
            CmpOp::Lt => CmpOp::Gt,
            CmpOp::Le => CmpOp::Ge,
            CmpOp::Gt => CmpOp::Lt,
            CmpOp::Ge => CmpOp::Le,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pred {
    True,
    False,
    Cmp(Term, CmpOp, Term),
    /// `term` equals one of the values: `col in (a, b)`, which TLA+ writes as `\in {..}`.
    In(Term, Vec<Term>),
    Not(Box<Pred>),
    And(Vec<Pred>),
    Or(Vec<Pred>),
    /// Over present slots of one entity; the body sees it as the next `Bound`.
    Forall {
        entity: EntId,
        body: Box<Pred>,
    },
    Exists {
        entity: EntId,
        body: Box<Pred>,
    },
    /// The present slots of `entity` for which `body` holds, counted: `count op n`. The body
    /// sees the slot as the next `Bound`, as a `Forall`'s does. The build writes `Le`
    /// (`.at_most`), `Ge` (`.at_least`), and `Eq` (`.exactly`).
    Count {
        entity: EntId,
        body: Box<Pred>,
        op: CmpOp,
        n: u8,
    },
    /// Numbers added up over the present slots of one entity, compared with a number.
    Total(Box<Total>),
}

/// `sum(Line.amount, Line.side == debit) - sum(Line.amount, Line.side == credit) op than`: what
/// each addend adds up over the present slots of `entity`. Its value is the true one, past the
/// Int range and below 0 too. Nothing in it is null: the build takes numbers alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Total {
    pub entity: EntId,
    pub addends: Vec<Addend>,
    pub op: CmpOp,
    /// Read under the binders around the total, not under its own.
    pub than: Term,
}

/// The slots `of` holds for, each worth `amount`. Both see the slot as the next `Bound`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Addend {
    pub of: Pred,
    /// `None` counts the slots: each is worth 1.
    pub amount: Option<Term>,
    /// Taken from the total, not added to it.
    pub minus: bool,
}

impl Total {
    /// The terms it adds up and the one it compares them with.
    pub fn numbers(&self) -> impl Iterator<Item = &Term> {
        (self.addends.iter().filter_map(|a| a.amount.as_ref())).chain([&self.than])
    }

    /// The total over `entity` with each predicate and each term made anew.
    pub fn map(
        &self,
        entity: EntId,
        mut pred: impl FnMut(&Pred) -> Pred,
        mut term: impl FnMut(&Term) -> Term,
    ) -> Pred {
        Pred::Total(Box::new(Total {
            entity,
            addends: (self.addends.iter())
                .map(|a| Addend {
                    of: pred(&a.of),
                    amount: a.amount.as_ref().map(&mut term),
                    minus: a.minus,
                })
                .collect(),
            op: self.op,
            than: term(&self.than),
        }))
    }
}

/// What some reachable state must show for a rule's holding to say anything: present rows
/// of the binders `pred` reads (of every binder, when it reads none) under which `pred`
/// holds. A rule with a premise no reachable state meets holds vacuously
/// (`StateDiag::VacuousRule`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Premise {
    /// Read under the rule's binders, as its body is. `True` asks only that the rows exist.
    pub pred: Pred,
    /// The conditions as the author wrote them; empty for `True`.
    pub text: String,
}

impl Premise {
    /// Only that rows of the binders exist.
    pub fn rows() -> Self {
        Premise {
            pred: Pred::True,
            text: String::new(),
        }
    }
}

/// A state constraint, closed over present slots of its binders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invariant {
    pub name: String,
    /// Universally bound entities, outermost first.
    pub binders: Vec<EntId>,
    pub body: Pred,
    /// The premises of the rule, each of which some reachable state must meet: the rows it
    /// ranges over, the guards of a `.when`, and each condition of a `forbidden` on its own.
    pub premises: Vec<Premise>,
    /// The constraint as the author wrote it, for diagnostics; its variant is the kind.
    pub text: InvText,
    /// The rule's `.label("...")`, which a violation names.
    pub label: Option<String>,
    pub site: Site,
}

/// The kind of an `InvText`, as a plain tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvKind {
    Forbidden,
    Invariant,
    Required,
    Exclusive,
    CrossForbidden,
    CrossInvariant,
    Quantifier,
    /// A 1:1 key or a unique column set: no two present rows agree on it.
    Unique,
    /// A child-side range `1..*` / `1..1`: every present parent slot has a present child.
    MinCard,
    /// A child-side range `lo..hi`, `hi` from 2 to 255: no present parent slot has more
    /// than `hi` present children.
    MaxCard,
    /// A column's `@check(expr)`: no present slot makes the expression false.
    Check,
    /// A key whose parent a step deletes and whose database rejects that delete: every
    /// present child names a present parent.
    DanglingKey,
    /// A counted edge's counter is never past its `k` (`EventOverflow_<E>_<Ev>_<UC>`).
    Overflow,
}

impl InvText {
    pub fn kind(&self) -> InvKind {
        match self {
            InvText::Forbidden(_) => InvKind::Forbidden,
            InvText::Invariant { .. } => InvKind::Invariant,
            InvText::Required(_) => InvKind::Required,
            InvText::Exclusive(_) => InvKind::Exclusive,
            InvText::CrossForbidden { .. } => InvKind::CrossForbidden,
            InvText::CrossInvariant { .. } => InvKind::CrossInvariant,
            InvText::Quantifier { .. } => InvKind::Quantifier,
            InvText::Unique { .. } | InvText::UniqueSet { .. } => InvKind::Unique,
            InvText::MinCard { .. } => InvKind::MinCard,
            InvText::MaxCard { .. } => InvKind::MaxCard,
            InvText::Check(_) => InvKind::Check,
            InvText::DanglingKey { .. } => InvKind::DanglingKey,
            InvText::Overflow { .. } => InvKind::Overflow,
        }
    }
}

/// A constraint and the parts of it that a violation message names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvText {
    Forbidden(String),
    Invariant {
        guards: String,
        requireds: String,
    },
    Required(String),
    Exclusive(String),
    CrossForbidden {
        entities: String,
        conditions: String,
    },
    CrossInvariant {
        entities: String,
        guards: String,
        requireds: String,
    },
    /// A column's `@check(expr)`: no present slot makes the expression false.
    Check(String),
    Quantifier {
        anchor: String,
        related: String,
        constraint: String,
    },
    /// `relate(child, parent, 1:1)`, by the key's role.
    Unique {
        child: String,
        parent: String,
        role: String,
    },
    /// A `@unique` column, a `@unique(a, b)`, or an N:M junction's pair of keys, by the
    /// columns of the set (`room_id, slot`).
    UniqueSet {
        entity: String,
        columns: String,
        /// The rows a `unique(...).where(...)` covers, as ` where status == active`; empty
        /// for every row.
        filter: String,
    },
    /// `relate(child, parent, 1..*:1)`, by the key's role.
    MinCard {
        child: String,
        parent: String,
        role: String,
    },
    /// A key whose parent a use case deletes and whose database rejects that delete
    /// (`restrict`, `no_action`, or no `.on_delete`), by the key's role.
    DanglingKey {
        child: String,
        parent: String,
        role: String,
    },
    /// `relate(child, parent, 0..3:1)`, by the key's role: at most `most` children.
    MaxCard {
        child: String,
        parent: String,
        role: String,
        most: u8,
    },
    /// `triggers(event, usecase).counted(cap)`: no row has more than `cap` raises pending.
    Overflow {
        event: String,
        usecase: String,
        cap: u8,
    },
}

/// `after(UC).assert(..)`: a post-state predicate checked after the last action of the use
/// case, so once per run of a split one, on the run's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AfterAssert {
    pub name: String,
    /// The use case id.
    pub anchor: String,
    pub steps: Vec<AfterStep>,
    pub requireds: String,
    /// The rule's `.label("...")`, which a violation names.
    pub label: Option<String>,
    pub site: Site,
}

/// The assert as one action's post-state reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AfterStep {
    pub act: ActId,
    /// Scope entities the action does not bind, universally bound in the post-state.
    pub binders: Vec<EntId>,
    /// `At::Param` reads the action's params in the post-state.
    pub post: Pred,
    /// `.each()`: what the pre-state says of the binders' rows, so that `post` is
    /// asked of the rows the call changed. `Pred::True` in every other step.
    pub of: Pred,
}

impl AfterStep {
    /// Whether `other` asks its post of the same rows after the same moves.
    pub(crate) fn asks_of_same(&self, other: &AfterStep) -> bool {
        (self.act, &self.binders, &self.of) == (other.act, &other.binders, &other.of)
    }
}

/// A temporal property. BFS does not check it while it explores; `explain_property`
/// evaluates it on a lasso another engine found, `ComponentRun::decide_property` decides
/// `always` and the forms `LtlKind::is_explored` names on an explored graph, and
/// `ComponentRun::decide_liveness` decides `eventually` and `leads_to` there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    /// Entities the formula is quantified over per instance, outermost first.
    pub binders: Vec<EntId>,
    /// `.along(..)`: the owner links that join the binders. It joins `present` in the
    /// formula's trigger, so the formula speaks only of linked rows. `Pred::True` without
    /// `.along`.
    pub link: Pred,
    pub formula: Ltl,
    /// `.fair(UC, ...)`: each action of these use cases is weakly fair per instance it acts
    /// on. The TLA+ printer finds the actions by `ActionOrigin`, so a restriction that drops
    /// or renumbers actions keeps the list valid.
    pub fair: Vec<UseCaseKey>,
    pub site: Site,
}

impl Property {
    /// Every predicate the property reads: the link, then the formula's operands. The
    /// columns of `unchanged` are `formula.columns()`.
    pub fn preds(&self) -> impl Iterator<Item = &Pred> {
        std::iter::once(&self.link).chain(self.formula.preds())
    }

    /// Whether `.fair` names the use case of `action`. A step that adds a row to a call
    /// (`more`) is no call of its own.
    pub fn is_fair(&self, action: &Action) -> bool {
        matches!(&action.origin,
            ActionOrigin::UseCase { uc, more: None, .. } if self.fair.contains(uc))
    }

    /// The fair instance a move of `action` bound to `params` is a step of: the slots of the
    /// params that key it (`ParamRole::keys_fair_instance`), in param order. `None` when
    /// `.fair` does not name the action's use case.
    pub fn fair_instance(&self, action: &Action, params: &[u8]) -> Option<Box<[u8]>> {
        self.is_fair(action).then(|| {
            action
                .params
                .iter()
                .zip(params)
                .filter(|(param, _)| param.role.keys_fair_instance())
                .map(|(_, slot)| *slot)
                .collect()
        })
    }
}

/// A `can_reach(goal)` property: from every reachable state where its instance is present
/// (and linked, under `.along`), some path on which it stays present reaches `goal`. That is
/// CTL `AG (present => E[present U (present /\ goal)])`, which no LTL formula states, so TLC
/// never checks it: BFS decides it on its cone's graph (`reach.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub name: String,
    /// Entities the goal is quantified over per instance, outermost first.
    pub binders: Vec<EntId>,
    /// `.along(..)`: the owner links that join the binders, read with `present`, so the
    /// property speaks only of linked rows. `Pred::True` without `.along`.
    pub link: Pred,
    pub goal: Pred,
    pub site: Site,
}

impl Reach {
    /// Every predicate the property reads: the link, then the goal.
    pub fn preds(&self) -> impl Iterator<Item = &Pred> {
        [&self.link, &self.goal].into_iter()
    }
}

/// A property's formula per binding; the trigger of each form is `present /\ link`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ltl {
    Always(Pred),
    Eventually(Pred),
    LeadsTo(Pred, Pred),
    /// `stable(p)`: a step from a state where the trigger and `p` hold to one where the
    /// instance is present keeps `p`; the link is read before the step only.
    Stable(Pred),
    /// `unchanged(cols).when(p)`: a step from a state where the trigger and `when` hold to
    /// one where the instance is present leaves each column as it is.
    Unchanged {
        when: Pred,
        columns: Vec<Term>,
    },
    /// `precedes(p, q)`: every state where the trigger and `q` hold has the trigger and `p`
    /// in it or in a state before it.
    Precedes(Pred, Pred),
}

impl Ltl {
    /// The operands, left to right. `unchanged`'s columns are `columns`.
    pub fn preds(&self) -> impl Iterator<Item = &Pred> {
        match self {
            Ltl::Always(x) | Ltl::Eventually(x) | Ltl::Stable(x) => std::iter::once(x).chain(None),
            Ltl::Unchanged { when, .. } => std::iter::once(when).chain(None),
            Ltl::LeadsTo(x, y) | Ltl::Precedes(x, y) => std::iter::once(x).chain(Some(y)),
        }
    }

    /// The columns `unchanged` keeps; empty for every other form.
    pub fn columns(&self) -> &[Term] {
        match self {
            Ltl::Unchanged { columns, .. } => columns,
            _ => &[],
        }
    }

    /// The same operator over `f` of each operand and `g` of each column.
    pub fn map(&self, mut f: impl FnMut(&Pred) -> Pred, g: impl FnMut(&Term) -> Term) -> Ltl {
        match self {
            Ltl::Always(x) => Ltl::Always(f(x)),
            Ltl::Eventually(x) => Ltl::Eventually(f(x)),
            Ltl::LeadsTo(x, y) => Ltl::LeadsTo(f(x), f(y)),
            Ltl::Stable(x) => Ltl::Stable(f(x)),
            Ltl::Unchanged { when, columns } => Ltl::Unchanged {
                when: f(when),
                columns: columns.iter().map(g).collect(),
            },
            Ltl::Precedes(x, y) => Ltl::Precedes(f(x), f(y)),
        }
    }

    pub fn kind(&self) -> LtlKind {
        match self {
            Ltl::Always(_) => LtlKind::Always,
            Ltl::Eventually(_) => LtlKind::Eventually,
            Ltl::LeadsTo(..) => LtlKind::LeadsTo,
            Ltl::Stable(_) => LtlKind::Stable,
            Ltl::Unchanged { .. } => LtlKind::Unchanged,
            Ltl::Precedes(..) => LtlKind::Precedes,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LtlKind {
    Always,
    Eventually,
    LeadsTo,
    Stable,
    Unchanged,
    Precedes,
}

impl LtlKind {
    /// A counterexample may be a run that stops: only `eventually` and `leads_to` read
    /// `WF_vars(Next)`.
    pub fn is_liveness(self) -> bool {
        matches!(self, LtlKind::Eventually | LtlKind::LeadsTo)
    }

    /// `verify` decides it on the graph BFS explores for its cone, per edge (`stable`,
    /// `unchanged`) or per state with its latch (`precedes`), and starts no TLC run for it.
    pub fn is_explored(self) -> bool {
        matches!(
            self,
            LtlKind::Stable | LtlKind::Unchanged | LtlKind::Precedes
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A nullable Enum or Bool domain puts null at value 0, as `NullableInt` does, and numbers
    /// the declared values one past it (#359).
    #[test]
    fn a_nullable_enum_or_bool_numbers_its_values_past_null() {
        let names = vec!["red".to_string(), "blue".to_string()];
        let plain = Domain::Enum(names.clone());
        let nullable = Domain::NullableEnum(names);
        assert_eq!(plain.of_name("blue"), Some(Value(1)));
        assert_eq!(nullable.of_name("blue"), Some(Value(2)));
        assert_eq!(nullable.of_name("BLUE"), Some(Value(2)));
        assert_eq!(nullable.of_name("green"), None);
        assert_eq!(nullable.name(Value::NULL), None);
        assert_eq!(nullable.name(Value(1)), Some("red"));
        assert_eq!(Domain::Bool.of_bool(true), Value::TRUE);
        assert_eq!(Domain::NullableBool.of_bool(false), Value(1));
        assert_eq!(Domain::NullableBool.of_bool(true), Value(2));
        assert_eq!(Domain::NullableBool.truth(Value::NULL), None);
        assert_eq!(Domain::NullableBool.truth(Value(2)), Some(true));
        assert!(nullable.has_null() && Domain::NullableBool.has_null());
        assert!(!plain.has_null() && !Domain::Bool.has_null());
        assert!(nullable.compares_with(&plain));
        assert!(Domain::NullableBool.compares_with(&Domain::Bool));
        assert!(!nullable.compares_with(&Domain::Bool));
        assert!(!Domain::NullableBool.compares_with(&Domain::Nullable));
    }
}

/// Kani harnesses (`cargo kani -p rdra-ish-core`): the value encoding of every column and
/// owner domain, and the gate the build sizes a column's domain with. Each builds a `Bounds`
/// or a `Domain` whose drop CBMC unrolls without limit unless bounded, hence `unwind(3)`.
#[cfg(kani)]
mod proofs {
    use super::*;

    /// At every `int_max`, a number of `0..=int_max` maps to one value of an Int or nullable
    /// Int domain, below the domain's size, that reads back as that number, whenever the gate
    /// admits the domain; no other number has a value, and two numbers never share one.
    #[kani::proof]
    #[kani::unwind(3)]
    fn a_number_reads_back_and_never_wraps() {
        let int_max: u8 = kani::any();
        let n: i64 = kani::any();
        let nullable: bool = kani::any();
        let ints = Ints::up_to(int_max);
        let d = if nullable {
            Domain::NullableInt(ints)
        } else {
            Domain::Int(ints)
        };
        let values = d.column_values().unwrap();
        let in_range = (0..=i64::from(int_max)).contains(&n);
        kani::cover!(nullable && int_max == 254 && n == 254 && Domain::admits(values));
        match d.of_number(n) {
            Some(v) => {
                assert!(usize::from(v.0) < values);
                assert_eq!(d.number(v), Some(n));
            }
            None => assert!(!in_range || !Domain::admits(values)),
        }
        let m: i64 = kani::any();
        if let (Some(a), Some(b)) = (d.of_number(n), d.of_number(m)) {
            assert!(a != b || n == m);
        }
        kani::cover!(true, "harness end");
    }

    /// With two numbers past the range, whatever they are: every number of the range and of the
    /// table has one place, below their count, that reads back as it; places are in the order of
    /// the numbers; and no other number has one.
    #[kani::proof]
    #[kani::unwind(4)]
    fn a_number_past_the_range_reads_back() {
        let top: u8 = kani::any();
        let past: [i64; 2] = kani::any();
        kani::assume(i64::from(top) < past[0] && past[0] < past[1]);
        let count = usize::from(top) + 1 + past.len();
        let (n, m): (i64, i64) = (kani::any(), kani::any());
        let holds = (0..=i64::from(top)).contains(&n) || past.contains(&n);
        kani::cover!(top == u8::MAX && n == i64::MAX && holds);
        let place = place_of(top, &past, n);
        assert_eq!(place.is_some(), holds);
        if let Some(i) = place {
            assert!(i < count);
            assert_eq!(number_at(top, &past, i), n);
            if let Some(j) = place_of(top, &past, m) {
                assert_eq!(i < j, n < m);
            }
        }
        let i = usize::from(kani::any::<u16>());
        if i < count {
            assert_eq!(place_of(top, &past, number_at(top, &past, i)), Some(i));
        }
        assert_eq!(number_at(top, &[], i), i as i64);
        kani::cover!(true, "harness end");
    }

    /// In an Enum or Bool domain, with or without null, that the gate admits, the declared
    /// value `i` has a value below the domain's size that reads back as `i`, is never null in a
    /// nullable domain, and differs from every other declared value's. Past a byte a declared
    /// value has no value, never a wrapped one. `of_variant` and `variant` do not read the
    /// names, so the harness takes the declared count of an Enum as a number.
    #[kani::proof]
    #[kani::unwind(3)]
    fn a_variant_reads_back_and_never_wraps() {
        let kind: u8 = kani::any();
        kani::assume(kind < 4);
        let (d, declared) = match kind {
            0 => (Domain::Enum(Vec::new()), usize::from(kani::any::<u16>())),
            1 => (
                Domain::NullableEnum(Vec::new()),
                usize::from(kani::any::<u16>()),
            ),
            2 => (Domain::Bool, 2),
            _ => (Domain::NullableBool, 2),
        };
        let values = match &d {
            Domain::Enum(_) | Domain::NullableEnum(_) => {
                Domain::enum_values(declared, d.has_null())
            }
            _ => d.column_values().unwrap(),
        };
        kani::assume(Domain::admits(values));
        let (i, j) = (
            usize::from(kani::any::<u16>()),
            usize::from(kani::any::<u16>()),
        );
        kani::assume(i < declared && j < declared);
        kani::cover!(d.has_null() && declared == 255 && i == 254);
        kani::cover!(!d.has_null() && declared == 256 && i == 255);
        let v = d.of_variant(i);
        assert!(usize::from(v.0) < values);
        assert_eq!(d.variant(v), Some(i));
        assert_eq!(d.variant_value(i), Some(v));
        assert!(!d.has_null() || v != Value::NULL);
        assert!(v != d.of_variant(j) || i == j);
        let k = usize::from(kani::any::<u16>());
        kani::assume(k + usize::from(d.has_null()) > usize::from(u8::MAX));
        assert_eq!(d.variant_value(k), None);
        kani::cover!(true, "harness end");
    }

    /// An owner value names the slot it was made from, and an optional owner's null names
    /// none. A slot is an index below a slot count, a `NonZeroU8`, so it is below 255.
    #[kani::proof]
    #[kani::unwind(3)]
    fn an_owner_value_names_its_slot() {
        let optional: bool = kani::any();
        let d = Domain::Instance {
            parent: EntId(0),
            optional,
        };
        let slot: u8 = kani::any();
        kani::assume(slot < u8::MAX);
        assert_eq!(d.slot(d.of_slot(slot)), Some(slot));
        if optional {
            assert_eq!(d.slot(Value::NULL), None);
        }
        kani::cover!(true, "harness end");
    }
}
