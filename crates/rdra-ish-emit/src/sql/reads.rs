//! The reads a model declares with `reads(...).by(...).order(...)`: the indexes they want
//! and the `SELECT` each one is, as comments after the schema.

use super::{ident, idents, live_condition, string, Dialect, Script};
use rdra_ish_core::model::{Aggregate, EntityKey, OrderKey, Page, Query};

impl Script<'_> {
    pub(super) fn reads_section(&self) -> String {
        let suggestions = self.model.index_suggestions();
        if self.model.queries.is_empty() && suggestions.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        if !suggestions.is_empty() {
            out.push_str(
                "\n-- Indexes the reads want and no key or @index gives (lint: query-index-missing): the declared reads, a timer's use case finding rows by their state, a .has/.none over a large entity, a guard over an entity no written row joins.\n",
            );
            let mut taken: Vec<(EntityKey, String)> = Vec::new();
            for s in suggestions {
                let entity = &self.model.entities[s.entity];
                let mut names: Vec<String> = s.columns.iter().map(|k| k.column.clone()).collect();
                if !s.filter.is_empty() {
                    names.push("where".to_string());
                    names.extend(s.filter.iter().map(|c| c.column().to_string()));
                }
                let mut name = names.join("_");
                // Two conditions on one column would share a name.
                let same = taken
                    .iter()
                    .filter(|t| **t == (s.entity, name.clone()))
                    .count();
                taken.push((s.entity, name.clone()));
                if same > 0 {
                    name.push_str(&format!("_{}", same + 1));
                }
                let mut readers: Vec<String> = s
                    .readers
                    .iter()
                    .map(|r| self.model.reader_name(r))
                    .collect();
                if let Some(n) = s.rows.filter(|_| s.is_small()) {
                    readers.push(format!("small table, {n} rows: a scan is cheap"));
                }
                // A sweep reads only the rows at the states it moves, which are few beside the
                // rows that stay at an end state: a partial index holds no others.
                let filter = match s.swept_states() {
                    _ if !s.filter.is_empty() => {
                        // The analysis rejects `now`, the one operand `conjuncts` cannot write.
                        let conds = self.conjuncts(entity, &s.filter).unwrap_or_default();
                        format!(" WHERE {}", conds.join(" AND "))
                    }
                    Some((column, states)) => match states.as_slice() {
                        [one] => format!(" WHERE {} = {}", ident(column), string(one)),
                        many => {
                            let list: Vec<String> = many.iter().map(|v| string(v)).collect();
                            format!(" WHERE {} IN ({})", ident(column), list.join(", "))
                        }
                    },
                    None => String::new(),
                };
                out.push_str(&format!(
                    "-- CREATE INDEX {} ON {} ({}){filter}; -- {}\n",
                    ident(&format!("{}_{}_idx", entity.table_name(), name)),
                    ident(entity.table_name()),
                    sorted(&s.columns),
                    readers.join(", ")
                ));
            }
        }
        if self.model.queries.is_empty() {
            return out;
        }
        out.push_str("\n-- Reads the model declares, as SQL.\n");
        for query in &self.model.queries {
            let source = self.model.node_id(&query.source).unwrap_or("?");
            let entity = &self.model.entities[query.entity];
            out.push_str(&format!("-- {source} reads {}:\n", entity.id));
            out.push_str(&format!("--   {}\n", self.select(query)));
        }
        out
    }

    /// The statement a read runs: the tenant and `.by` columns compared to parameters, the
    /// `.where` conditions, the `.range` bounds, live rows only on a soft-deleted entity, then
    /// the sort and the page.
    fn select(&self, query: &Query) -> String {
        let entity = &self.model.entities[query.entity];
        let (equal, order) = query.lookup(self.model);
        let mut n = 0;
        let mut param = || {
            n += 1;
            match self.dialect {
                Dialect::Postgres => format!("${n}"),
                Dialect::Sqlite => format!("?{n}"),
            }
        };
        let mut conds: Vec<String> = equal
            .iter()
            .map(|c| format!("{} = {}", ident(c), param()))
            .collect();
        // Literals, so a planner can match them to a partial index.
        conds.extend(self.conjuncts(entity, &query.fixed).unwrap_or_default());
        if let Some(range) = &query.range {
            let column = ident(range);
            conds.push(format!(
                "{column} >= {} AND {column} < {}",
                param(),
                param()
            ));
        }
        let live = entity
            .columns
            .iter()
            .find(|c| c.is_soft_delete)
            .and_then(live_condition);
        // A `.where` may ask for the live rows itself.
        conds.extend(live.filter(|l| !conds.contains(l)));
        if query.page == Some(Page::Cursor) && !order.is_empty() {
            conds.push(keyset(&order, &mut param));
        }
        let selected = query.selected(self.model);
        let what = match &query.aggregate {
            None if selected.is_empty() => "*".to_string(),
            None => selected
                .iter()
                .map(|s| {
                    if s.column == s.field {
                        ident(&s.column)
                    } else {
                        format!("{} AS {}", ident(&s.column), ident(&s.field))
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
            Some(Aggregate::Count) => "count(*)".to_string(),
            Some(Aggregate::Sum(c)) => format!("sum({})", ident(c)),
        };
        let mut sql = format!("SELECT {what} FROM {}", ident(entity.table_name()));
        if !conds.is_empty() {
            sql.push_str(&format!(" WHERE {}", conds.join(" AND ")));
        }
        if !order.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", sorted(&order)));
        }
        match query.page {
            Some(Page::Cursor) => sql.push_str(&format!(" LIMIT {}", param())),
            Some(Page::Offset) => {
                let limit = param();
                sql.push_str(&format!(" LIMIT {limit} OFFSET {}", param()));
            }
            None => {}
        }
        sql.push(';');
        sql
    }
}

/// `"a", "b" DESC`
pub(super) fn sorted(keys: &[OrderKey]) -> String {
    keys.iter()
        .map(|k| {
            if k.desc {
                format!("{} DESC", ident(&k.column))
            } else {
                ident(&k.column)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The rows after the last one of the previous page: a row comparison when the sort runs
/// one way, else one disjunct per key.
fn keyset(order: &[OrderKey], param: &mut impl FnMut() -> String) -> String {
    let op = |k: &OrderKey| if k.desc { "<" } else { ">" };
    let values: Vec<String> = order.iter().map(|_| param()).collect();
    if order.iter().all(|k| k.desc == order[0].desc) {
        let cols: Vec<String> = order.iter().map(|k| k.column.clone()).collect();
        return if order.len() == 1 {
            format!("{} {} {}", ident(&cols[0]), op(&order[0]), values[0])
        } else {
            format!(
                "({}) {} ({})",
                idents(&cols),
                op(&order[0]),
                values.join(", ")
            )
        };
    }
    let terms: Vec<String> = (0..order.len())
        .map(|i| {
            let mut parts: Vec<String> = (0..i)
                .map(|j| format!("{} = {}", ident(&order[j].column), values[j]))
                .collect();
            parts.push(format!(
                "{} {} {}",
                ident(&order[i].column),
                op(&order[i]),
                values[i]
            ));
            parts.join(" AND ")
        })
        .collect();
    format!("({})", terms.join(" OR "))
}
