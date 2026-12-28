//! `index(...)` and `unique(...).where(...)` statements as indexes.

use super::reads::sorted;
use super::{ident, live_condition, made_name, Script};
use rdra_ish_core::model::EntityKey;

impl Script<'_> {
    /// The `CREATE [UNIQUE] INDEX` of each statement on `key`, the unique ones first. A unique
    /// one is named as `check` names the rule, and on an entity with a `@soft_delete` column
    /// it leaves out the deleted rows, as the index of a `@unique` does, unless its own filter
    /// compares the marker.
    pub(super) fn declared_indexes(&self, key: EntityKey) -> Vec<String> {
        let entity = &self.model.entities[key];
        let table = entity.table_name();
        let mut out = Vec::new();
        // The analysis rejects `now`, the one operand `conjuncts` cannot write.
        let conditions = |filter| self.conjuncts(entity, filter).unwrap_or_default();
        for (_, name, unique) in self.model.filtered_uniques(key) {
            let mut conds = conditions(&unique.filter);
            let live = self
                .model
                .live_marker(key, &unique.column_names())
                .filter(|m| unique.filter.iter().all(|c| c.column() != m.name))
                .and_then(live_condition);
            conds.extend(live);
            out.push(format!(
                "CREATE UNIQUE INDEX {} ON {} ({}) WHERE {};",
                made_name(&name),
                ident(table),
                sorted(&unique.columns),
                conds.join(" AND ")
            ));
        }
        let mut taken: Vec<String> = Vec::new();
        for index in &self.model.declared_indexes {
            if index.entity != key || index.unique {
                continue;
            }
            let stem = index.stem();
            // Two conditions on one column would share a name.
            let number = match taken.iter().filter(|t| **t == stem).count() {
                0 => String::new(),
                n => format!("_{}", n + 1),
            };
            let filter = match conditions(&index.filter).as_slice() {
                [] => String::new(),
                conds => format!(" WHERE {}", conds.join(" AND ")),
            };
            out.push(format!(
                "CREATE INDEX {} ON {} ({}){filter};",
                made_name(&format!("{table}_{stem}{number}_idx")),
                ident(table),
                sorted(&index.columns),
            ));
            taken.push(stem);
        }
        out
    }
}
