//! The reads a model declares with `reads(...).by(...).order(...)`: the indexes they want
//! and the `SELECT` each one is, as comments after the schema.

use std::collections::BTreeSet;

use super::{
    ident, live_condition, string, Cardinality, Dialect, QueryBuilder, QueryParam, ResultColumn,
    Script, Source, TypedQuery, ValueType, Wire,
};
use crate::codegen::snake;
use rdra_ish_core::model::{Aggregate, EntityKey, OrderKey, Page, Query, SemanticModel};

/// Every read `model` declares, in its order. A read that pages by a cursor is two statements,
/// `<name>_first` and `<name>_after`, so that a parameter is null only where the last row holds a
/// null in a column of the sort.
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
            let keys: Vec<Key> = (order.iter())
                .map(|k| {
                    let nullable = self.nullable(entity, &k.column);
                    Key {
                        column: ident(&k.column),
                        desc: k.desc,
                        nullable,
                        last: b.bind(QueryParam {
                            name: format!("after_{}", k.column),
                            source: Source::Argument,
                            ty: column(&k.column),
                            nullable,
                        }),
                    }
                })
                .collect();
            conds.push(keyset(&keys, self.dialect));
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

/// A column of a cursor's sort.
struct Key {
    /// Quoted.
    column: String,
    desc: bool,
    nullable: bool,
    /// The parameter that holds the column's value in the last row of the previous page.
    last: String,
}

impl Key {
    /// Whether a row holds the same value as the last one.
    fn same(&self, dialect: Dialect) -> String {
        let is = match (self.nullable, dialect) {
            (false, _) => "=",
            (true, Dialect::Postgres) => "IS NOT DISTINCT FROM",
            (true, Dialect::Sqlite) => "IS",
        };
        format!("{} {is} {}", self.column, self.last)
    }

    /// Whether a row comes after the last one by this column. A null compares with nothing, and
    /// `ORDER BY` puts it above every value in PostgreSQL and below in SQLite.
    fn past(&self, dialect: Dialect) -> String {
        let Self { column, last, .. } = self;
        let past = format!("{column} {} {last}", if self.desc { "<" } else { ">" });
        let nulls_last = self.desc == (dialect == Dialect::Sqlite);
        match (self.nullable, nulls_last) {
            (false, _) => past,
            (true, true) => format!("({past} OR {column} IS NULL AND {last} IS NOT NULL)"),
            (true, false) => format!("({past} OR {column} IS NOT NULL AND {last} IS NULL)"),
        }
    }
}

/// The rows after the last one of the previous page: a row comparison when the sort runs one way
/// over columns that hold no null, else one disjunct per key.
fn keyset(keys: &[Key], dialect: Dialect) -> String {
    if let [one] = keys {
        return one.past(dialect);
    }
    if keys.iter().all(|k| k.desc == keys[0].desc && !k.nullable) {
        let list = |of: fn(&Key) -> &str| keys.iter().map(of).collect::<Vec<_>>().join(", ");
        return format!(
            "({}) {} ({})",
            list(|k| &k.column),
            if keys[0].desc { "<" } else { ">" },
            list(|k| &k.last)
        );
    }
    let terms: Vec<String> = (0..keys.len())
        .map(|i| {
            let same = keys[..i].iter().map(|k| k.same(dialect));
            let all: Vec<String> = same.chain([keys[i].past(dialect)]).collect();
            all.join(" AND ")
        })
        .collect();
    format!("({})", terms.join(" OR "))
}
