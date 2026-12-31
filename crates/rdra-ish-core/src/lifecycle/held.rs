//! The values the columns of an entity's rows hold in the reached states: what `check` and the
//! generators read of them, where `states` lists the rows themselves (`view.rs`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::explore::StoredRun;
use super::types::{Domain, EntId, Value, VarId};
use super::view::AbstractValue;
use super::TransitionSystem;

/// Per enum column of an entity and each of its values that some reachable row holds: the values
/// each nullable column of those rows holds. Of a column of numbers it says whether the rows hold
/// null and whether they hold a number: `check` runs on one number per class
/// (`ClassCut::Numbers`), so which ones are listed means nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldValues(
    BTreeMap<String, BTreeMap<String, BTreeMap<String, BTreeSet<AbstractValue>>>>,
);

impl HeldValues {
    /// Whether some reachable row holds `value` in the enum column `column`.
    pub fn holds(&self, column: &str, value: &str) -> bool {
        self.rows_at(column, value).is_some()
    }

    /// The values each nullable column takes in the reachable rows whose enum column `column`
    /// holds `value`, in whatever case it is written; `None` when there is no such row.
    pub fn rows_at(
        &self,
        column: &str,
        value: &str,
    ) -> Option<&BTreeMap<String, BTreeSet<AbstractValue>>> {
        let mut values = self.0.get(column)?.iter();
        values
            .find(|(v, _)| v.eq_ignore_ascii_case(value))
            .map(|(_, held)| held)
    }

    fn row(
        &mut self,
        (column, value): (String, AbstractValue),
        nullable: impl Iterator<Item = (String, AbstractValue)>,
    ) {
        let AbstractValue::Enum(value) = value else {
            return;
        };
        let at = self.0.entry(column).or_default().entry(value).or_default();
        for (column, value) in nullable {
            at.entry(column).or_default().insert(value);
        }
    }
}

/// The columns of an entity that `HeldValues` is about.
pub(super) struct HeldColumns {
    pub(super) enums: Vec<VarId>,
    pub(super) nullable: Vec<VarId>,
}

impl HeldColumns {
    pub(super) fn of(ts: &TransitionSystem, e: EntId) -> HeldColumns {
        let columns = &ts.entity(e).columns;
        let only = |keep: &dyn Fn(&Domain) -> bool| -> Vec<VarId> {
            (columns.iter().copied())
                .filter(|v| keep(&ts.var(*v).domain))
                .collect()
        };
        HeldColumns {
            enums: only(&|d| d.names().is_some()),
            nullable: only(&|d| {
                matches!(
                    d,
                    Domain::Nullable
                        | Domain::NullableEnum(_)
                        | Domain::NullableBool
                        | Domain::NullableInt(_)
                )
            }),
        }
    }
}

/// What was seen of an entity's rows so far.
pub(super) struct Seeing<'a> {
    ts: &'a TransitionSystem,
    columns: &'a HeldColumns,
    /// Per enum column and value of it: whether a row holds it, and per nullable column the
    /// values such a row holds.
    seen: Vec<BTreeMap<Value, Vec<BTreeSet<Value>>>>,
}

impl<'a> Seeing<'a> {
    pub(super) fn new(ts: &'a TransitionSystem, columns: &'a HeldColumns) -> Seeing<'a> {
        Seeing {
            ts,
            columns,
            seen: vec![BTreeMap::new(); columns.enums.len()],
        }
    }

    /// Some row holds `value` in enum column `i`.
    pub(super) fn value(&mut self, i: usize, value: Value) -> &mut Vec<BTreeSet<Value>> {
        let none = vec![BTreeSet::new(); self.columns.nullable.len()];
        self.seen[i].entry(value).or_insert(none)
    }

    pub(super) fn done(self) -> HeldValues {
        let ts = self.ts;
        let of = |var: VarId, value: Value| {
            (
                ts.var_name(var),
                AbstractValue::of(&ts.var(var).domain, value),
            )
        };
        let mut out = HeldValues::default();
        for (&column, values) in self.columns.enums.iter().zip(self.seen) {
            for (value, nullable) in values {
                let held = (self.columns.nullable.iter().zip(nullable))
                    .flat_map(|(&c, values)| values.into_iter().map(move |v| (c, v)))
                    .map(|(c, v)| of(c, v));
                out.row(of(column, value), held);
            }
        }
        out
    }
}

impl TransitionSystem {
    /// The values the rows of `e` hold in the states of `run`, a run of this system.
    pub(super) fn held_values(&self, e: EntId, run: &impl StoredRun) -> HeldValues {
        let columns = HeldColumns::of(self, e);
        let mut seeing = Seeing::new(self, &columns);
        if columns.enums.is_empty() {
            return seeing.done();
        }
        for s in run.stored().iter() {
            for slot in (0..self.slots(e)).filter(|slot| s.is_present(self, e, *slot)) {
                for (i, &column) in columns.enums.iter().enumerate() {
                    let at = seeing.value(i, s.get(self, column, slot));
                    for (held, &nullable) in at.iter_mut().zip(&columns.nullable) {
                        held.insert(s.get(self, nullable, slot));
                    }
                }
            }
        }
        seeing.done()
    }
}
