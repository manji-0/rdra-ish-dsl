//! The reads a model declares with `reads(...).by(...).order(...)`: the indexes they want
//! and the `SELECT` each one is, as comments after the schema.

use std::collections::BTreeSet;

use super::{
    ident, idents, live_condition, string, Cardinality, Dialect, QueryBuilder, ResultColumn,
    Script, TypedQuery, ValueType, Wire,
};
use crate::codegen::snake;
use rdra_ish_core::model::{Aggregate, EntityKey, OrderKey, Page, Query, SemanticModel};

/// Every read `model` declares, in its order. A read that pages by a cursor is two statements,
/// `<name>_first` and `<name>_after`, so that no parameter is ever null.
pub fn read_queries(model: &SemanticModel, dialect: Dialect) -> Vec<TypedQuery> {
    let script = Script::new(model, dialect);
    let named = script.named_reads();
    named.into_iter().flat_map(|(_, all)| all).collect()
}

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
        for (query, statements) in self.named_reads() {
            let source = self.model.node_id(&query.source).unwrap_or("?");
            let entity = &self.model.entities[query.entity];
            let pages: &[&str] = match statements.len() {
                1 => &[""],
                _ => &[", the first page", ", the page after a row"],
            };
            for (page, q) in pages.iter().zip(&statements) {
                out.push_str(&format!("-- {source} reads {}{page}:\n", entity.id));
                out.push_str(&format!("--   {};\n", q.sql));
            }
        }
        out
    }

    /// The statements of each read, under names no two share: a second read of an entity by the
    /// same source has `_2` after its name.
    fn named_reads(&self) -> Vec<(&Query, Vec<TypedQuery>)> {
        let mut taken: BTreeSet<String> = BTreeSet::new();
        let named = self.model.queries.iter().map(|query| {
            let source = self.model.node_id(&query.source).unwrap_or("read");
            let entity = &self.model.entities[query.entity];
            let base = format!("{}_{}", snake(source), snake(&entity.id));
            let (_, order) = query.lookup(self.model);
            let pages: &[(&str, bool)] = if query.page == Some(Page::Cursor) && !order.is_empty() {
                &[("_first", false), ("_after", true)]
            } else {
                &[("", false)]
            };
            let base = std::iter::once(base.clone())
                .chain((2..).map(|n| format!("{base}_{n}")))
                .find(|base| {
                    (pages.iter()).all(|(page, _)| !taken.contains(&format!("{base}{page}")))
                })
                .expect("some number is free");
            let statements = pages.iter().map(|(page, after)| {
                let name = format!("{base}{page}");
                taken.insert(name.clone());
                self.select(query, name, *after)
            });
            let statements = statements.collect();
            (query, statements)
        });
        named.collect()
    }

    /// The statement a read runs: the tenant and `.by` columns compared to parameters, the
    /// `.where` conditions, the `.range` bounds, live rows only on a soft-deleted entity, then
    /// the sort and the page, `after` the last row of the one before.
    fn select(&self, query: &Query, name: String, after: bool) -> TypedQuery {
        let entity = &self.model.entities[query.entity];
        let (equal, order) = query.lookup(self.model);
        let column = |c: &str| ValueType::column(&entity.id, c);
        let mut b = QueryBuilder::new(self.dialect, Wire::Native);
        let mut conds: Vec<String> = equal
            .iter()
            .map(|c| format!("{} = {}", ident(c), b.argument(c, column(c))))
            .collect();
        // Literals, so a planner can match them to a partial index.
        conds.extend(self.conjuncts(entity, &query.fixed).unwrap_or_default());
        if let Some(range) = &query.range {
            let from = b.argument(&format!("{range}_from"), column(range));
            let to = b.argument(&format!("{range}_to"), column(range));
            let range = ident(range);
            conds.push(format!("{range} >= {from} AND {range} < {to}"));
        }
        let live = entity
            .columns
            .iter()
            .find(|c| c.is_soft_delete)
            .and_then(live_condition);
        // A `.where` may ask for the live rows itself.
        conds.extend(live.filter(|l| !conds.contains(l)));
        if after {
            conds.push(keyset(&order, |c| {
                b.argument(&format!("after_{c}"), column(c))
            }));
        }
        let (what, result) = match &query.aggregate {
            None => self.columns(query),
            Some(Aggregate::Count) => (
                "count(*) AS count".to_string(),
                vec![ResultColumn {
                    name: "count".to_string(),
                    ty: ValueType::Count,
                    nullable: false,
                }],
            ),
            Some(Aggregate::Sum(c)) => (
                format!("sum({}) AS sum", ident(c)),
                vec![ResultColumn {
                    name: "sum".to_string(),
                    ty: ValueType::Sum {
                        entity: entity.id.clone(),
                        column: c.clone(),
                    },
                    // Of no rows.
                    nullable: true,
                }],
            ),
        };
        let mut sql = format!("SELECT {what} FROM {}", ident(entity.table_name()));
        if !conds.is_empty() {
            sql.push_str(&format!(" WHERE {}", conds.join(" AND ")));
        }
        if !order.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", sorted(&order)));
        }
        if query.page.is_some() {
            sql.push_str(&format!(" LIMIT {}", b.argument("limit", ValueType::Count)));
        }
        if query.page == Some(Page::Offset) {
            let offset = b.argument("offset", ValueType::Count);
            sql.push_str(&format!(" OFFSET {offset}"));
        }
        let cardinality = match query.aggregate {
            Some(_) => Cardinality::One,
            None => Cardinality::Many,
        };
        b.done(name, cardinality, sql, result)
    }

    /// The columns a read selects: the ones its response maps, else every one, each by its name,
    /// so that a column added to the table moves none.
    fn columns(&self, query: &Query) -> (String, Vec<ResultColumn>) {
        let entity = &self.model.entities[query.entity];
        let mut selected: Vec<(String, String)> = (query.selected(self.model).into_iter())
            .map(|s| (s.column, s.field))
            .collect();
        if selected.is_empty() {
            let all = entity.columns.iter();
            selected.extend(all.map(|c| (c.name.clone(), c.name.clone())));
        }
        let what: Vec<String> = (selected.iter())
            .map(|(column, field)| {
                if column == field {
                    ident(column)
                } else {
                    format!("{} AS {}", ident(column), ident(field))
                }
            })
            .collect();
        let result = (selected.into_iter())
            .map(|(column, name)| ResultColumn {
                name,
                nullable: self.nullable(entity, &column),
                ty: ValueType::column(&entity.id, &column),
            })
            .collect();
        // An entity may declare no column.
        let what = if what.is_empty() {
            "*".to_string()
        } else {
            what.join(", ")
        };
        (what, result)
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
fn keyset(order: &[OrderKey], mut param: impl FnMut(&str) -> String) -> String {
    let op = |k: &OrderKey| if k.desc { "<" } else { ">" };
    let values: Vec<String> = order.iter().map(|k| param(&k.column)).collect();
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
