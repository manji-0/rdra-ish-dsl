//! `no_overlap(...)` as a PostgreSQL exclusion constraint. SQLite has none, so the rule is an
//! obligation there.

use super::{ident, live_condition, made_name, Dialect, Rule, Script};
use rdra_ish_core::model::{ColumnType, Entity, EntityKey, NoOverlap};

impl Script<'_> {
    /// `CREATE EXTENSION btree_gist` when a rule has a `.by`: without it a GiST index takes no
    /// `=` on a plain column.
    pub(super) fn no_overlap_extension(&self) -> String {
        if self.dialect == Dialect::Postgres
            && self.model.no_overlaps.iter().any(|r| !r.by.is_empty())
        {
            "-- For no_overlap(...).by(...): a GiST index that compares plain columns.\nCREATE EXTENSION IF NOT EXISTS btree_gist;\n\n".to_string()
        } else {
            String::new()
        }
    }

    pub(super) fn no_overlap_constraints(&self, key: EntityKey) -> Vec<String> {
        if self.dialect != Dialect::Postgres {
            return Vec::new();
        }
        let entity = &self.model.entities[key];
        (self.model.no_overlaps_of(key))
            .map(|(name, rule)| {
                let mut elements: Vec<String> = (rule.by.iter())
                    .map(|c| format!("{} WITH =", ident(c)))
                    .collect();
                elements.push(format!(
                    "{}({}, {}) WITH &&",
                    self.range_type(entity, rule),
                    ident(&rule.start),
                    ident(&rule.end)
                ));
                // The analysis rejects `now`, the one operand `conjuncts` cannot write.
                let mut conds = self.conjuncts(entity, &rule.filter).unwrap_or_default();
                let marker = (entity.columns.iter())
                    .find(|c| c.is_soft_delete)
                    .filter(|m| rule.filter.iter().all(|c| c.column() != m.name));
                conds.extend(marker.and_then(live_condition));
                let filter = match conds.as_slice() {
                    [] => String::new(),
                    conds => format!(" WHERE ({})", conds.join(" AND ")),
                };
                format!(
                    "ALTER TABLE {} ADD CONSTRAINT {} EXCLUDE USING gist ({}){filter};",
                    ident(entity.table_name()),
                    made_name(&name),
                    elements.join(", ")
                )
            })
            .collect()
    }

    pub(super) fn no_overlap_obligations(&self) -> Vec<Rule> {
        if self.dialect == Dialect::Postgres {
            return Vec::new();
        }
        self.entities()
            .into_iter()
            .flat_map(|(key, entity)| {
                (self.model.no_overlaps_of(key)).map(|(name, rule)| Rule {
                    name,
                    label: None,
                    check: None,
                    why: "SQLite has no exclusion constraint",
                    text: format!("{}: {}", entity.id, rule.text()),
                    entity: Some(entity.id.clone()),
                })
            })
            .collect()
    }

    /// The range type over the two columns, which the analysis holds to one SQL type.
    fn range_type(&self, entity: &Entity, rule: &NoOverlap) -> &'static str {
        let start = entity.columns.iter().find(|c| c.name == rule.start);
        match start.map(|c| (&c.col_type, c.detail.time_zone)) {
            Some((ColumnType::Int, _)) => "int8range",
            Some((ColumnType::Date, _)) => "daterange",
            Some((ColumnType::DateTime, Some(false))) => "tsrange",
            Some((ColumnType::DateTime, _)) => "tstzrange",
            _ => "numrange",
        }
    }
}
