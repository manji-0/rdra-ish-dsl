//! The reads a model declares with `reads(...).by(...).order(...)`: the indexes they want
//! and the `SELECT` each one is, as comments after the schema.

use std::collections::BTreeSet;

use super::at_most_one::Unique;
use super::stores::StoreColumn;
use super::{
    cut, ident, is_live, live_condition, made_name, string, Cardinality, Dialect, QueryBuilder,
    QueryParam, ResultColumn, Script, Source, TypedQuery, ValueType, Wire,
};
use crate::codegen::snake;
use rdra_ish_core::model::{
    Aggregate, ColumnType, Entity, EntityCondition, EntityKey, OrderKey, Page, Query, SemanticModel,
};

/// Every read `model` declares, in its order. A read that pages by a cursor is two statements,
/// `<name>_first` and `<name>_after`, so that a parameter is null only where the last row holds a
/// null in a column of the sort.
pub fn read_queries(model: &SemanticModel, dialect: Dialect) -> Vec<TypedQuery> {
    let reads = declared_reads(model, dialect, Wire::Native);
    reads.into_iter().flat_map(|r| r.statements).collect()
}

/// A `reads(...)` of the model with the statements it runs.
#[derive(Clone, Debug)]
pub struct DeclaredRead {
    /// `list_orders_order`: no two reads share one.
    pub name: String,
    /// The use case or API that reads.
    pub source: String,
    pub entity: String,
    /// One, or for a cursor the first page's and the one of a page after a row.
    pub statements: Vec<TypedQuery>,
    /// Whether a row has every column of the entity, and not the ones a response maps.
    pub whole: bool,
    /// How many of the result columns the read asks for. The ones after them are of the sort,
    /// which the cursor of the next page needs.
    pub asked: usize,
    /// The columns of the cursor, in the order of the sort.
    pub cursor: Vec<CursorColumn>,
    /// What it asks for, for a check that knows the answer without the statements.
    pub(crate) asks: Asks,
}

/// The rows a read is of, as the model says it.
#[derive(Clone, Debug)]
pub(crate) struct Asks {
    /// The columns a call gives a value of.
    pub equal: Vec<String>,
    /// What holds of every row: the `.where`, and that it is not deleted.
    pub fixed: Vec<EntityCondition>,
    /// The column between two values.
    pub range: Option<String>,
    pub order: Vec<OrderKey>,
    pub page: Option<Page>,
    pub aggregate: Option<Aggregate>,
    pub key: Vec<String>,
    /// What the rows may not share beside the key.
    pub uniques: Vec<Unique>,
}

#[derive(Clone, Debug)]
pub struct CursorColumn {
    pub column: String,
    /// The result column that holds it.
    pub result: String,
}

/// Every read `model` declares, in its order.
pub fn declared_reads(model: &SemanticModel, dialect: Dialect, wire: Wire) -> Vec<DeclaredRead> {
    Script::new(model, dialect).named_reads(wire, true)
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
                    made_name(&format!("{}_{}_idx", entity.table_name(), name)),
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
        for read in self.named_reads(Wire::Native, false) {
            let pages: &[&str] = match read.statements.len() {
                1 => &[""],
                _ => &[", the first page", ", the page after a row"],
            };
            for (page, q) in pages.iter().zip(&read.statements) {
                out.push_str(&format!(
                    "-- {} reads {}{page}:\n",
                    read.source, read.entity
                ));
                out.push_str(&format!("--   {};\n", q.sql));
            }
        }
        out
    }

    /// Each read under a name no two share: a second read of an entity by the same source has
    /// `_2` after its name. `paged` selects what the cursor of the next page needs, too.
    fn named_reads(&self, wire: Wire, paged: bool) -> Vec<DeclaredRead> {
        let mut taken: BTreeSet<String> = BTreeSet::new();
        let named = self.model.queries.iter().map(|query| {
            let source = self.model.node_id(&query.source).unwrap_or("read");
            let entity = &self.model.entities[query.entity];
            // A model's `_` at the end of a name makes no two in a row, which is no snake_case.
            let base = [source, &entity.id].map(|id| snake(id).trim_matches('_').to_string());
            let base = base.join("_");
            let order = query.sort(self.model);
            let cursor = query.page == Some(Page::Cursor) && !order.is_empty();
            let pages: &[(&str, bool)] = if cursor {
                &[("_first", false), ("_after", true)]
            } else {
                &[("", false)]
            };
            let name = std::iter::once(base.clone())
                .chain((2..).map(|n| format!("{base}_{n}")))
                .find(|base| {
                    let mut names = pages.iter().map(|(page, _)| format!("{base}{page}"));
                    !taken.contains(base) && names.all(|name| !taken.contains(&name))
                })
                .expect("some number is free");
            taken.insert(name.clone());
            let mut what = self.columns(query, wire);
            let asked = what.result.len();
            let cursor = if cursor && paged {
                (order.iter())
                    .map(|k| self.cursor_column(entity, &k.column, wire, &mut what))
                    .collect()
            } else {
                Vec::new()
            };
            let statements = pages.iter().map(|(page, after)| {
                let name = format!("{name}{page}");
                taken.insert(name.clone());
                self.select(query, name, *after, wire, &what)
            });
            DeclaredRead {
                statements: statements.collect(),
                name,
                source: source.to_string(),
                entity: entity.id.clone(),
                whole: query.aggregate.is_none() && query.selected(self.model).is_empty(),
                asked,
                cursor,
                asks: self.asks(query),
            }
        });
        named.collect()
    }

    fn asks(&self, query: &Query) -> Asks {
        let entity = &self.model.entities[query.entity];
        let live = (entity.columns.iter().find(|c| c.is_soft_delete)).and_then(is_live);
        Asks {
            equal: query.lookup(self.model).0,
            fixed: query.fixed.iter().cloned().chain(live).collect(),
            range: query.range.clone(),
            order: query.sort(self.model),
            page: query.page,
            aggregate: query.aggregate.clone(),
            key: entity.primary_key.clone(),
            uniques: self.uniques(query.entity),
        }
    }

    /// The result column that holds `column` of the sort, which is added where there is none.
    fn cursor_column(
        &self,
        entity: &Entity,
        column: &str,
        wire: Wire,
        what: &mut Selection,
    ) -> CursorColumn {
        let ty = ValueType::column(&entity.id, column);
        let held = what.result.iter().find(|r| r.ty == ty);
        let result = held.map(|r| r.name.clone()).unwrap_or_else(|| {
            let name = format!("after_{column}");
            what.add(
                // PostgreSQL would cut a longer one, which the stores then do not find.
                if cut(&name) == name {
                    &name
                } else {
                    "after_key"
                },
                self.read_column(entity, column, wire),
                ty,
                self.nullable(entity, column),
            )
        });
        CursorColumn {
            column: column.to_string(),
            result,
        }
    }

    fn stored(&self, entity: &Entity, column: &str) -> StoreColumn {
        let column = (entity.columns.iter())
            .find(|c| c.name == column)
            .expect("the analysis rejects a read of a column the entity has not");
        self.store_column(entity, column)
    }

    /// The column as a statement selects it.
    fn read_column(&self, entity: &Entity, column: &str, wire: Wire) -> String {
        self.stored(entity, column).selected(wire).to_string()
    }

    /// The statement a read runs: the tenant and `.by` columns compared to parameters, the
    /// `.where` conditions, the `.range` bounds, live rows only on a soft-deleted entity, then
    /// the sort and the page, `after` the last row of the one before.
    fn select(
        &self,
        query: &Query,
        name: String,
        after: bool,
        wire: Wire,
        what: &Selection,
    ) -> TypedQuery {
        let entity = &self.model.entities[query.entity];
        let (equal, _) = query.lookup(self.model);
        let order = query.sort(self.model);
        let mut b = QueryBuilder::new(self.dialect, wire);
        // The parameter `name` as a value of `column`.
        let value = |b: &mut QueryBuilder, name: &str, column: &str| {
            let at = b.argument(name, ValueType::column(&entity.id, column));
            self.stored(entity, column).given(wire, &at)
        };
        let table = ident(entity.table_name());
        // Over several parts, `sqlc` looks a column compared with a parameter up in each of them.
        let splits = after && order.len() > 1 && self.nullable(entity, &order[0].column);
        let of_row = |column: &str| match splits {
            true => format!("{table}.{}", ident(column)),
            false => ident(column),
        };
        let mut conds: Vec<String> = equal
            .iter()
            .map(|c| format!("{} = {}", of_row(c), value(&mut b, c, c)))
            .collect();
        // Literals, so a planner can match them to a partial index.
        conds.extend(self.conjuncts(entity, &query.fixed).unwrap_or_default());
        if let Some(range) = &query.range {
            let from = value(&mut b, &format!("{range}_from"), range);
            let to = value(&mut b, &format!("{range}_to"), range);
            let range = of_row(range);
            conds.push(format!("{range} >= {from} AND {range} < {to}"));
        }
        let live = entity
            .columns
            .iter()
            .find(|c| c.is_soft_delete)
            .and_then(live_condition);
        // A `.where` may ask for the live rows itself.
        conds.extend(live.filter(|l| !conds.contains(l)));
        let mut parts = Vec::new();
        if after {
            let keys: Vec<Key> = (order.iter().enumerate())
                .map(|(i, k)| {
                    let nullable = self.nullable(entity, &k.column);
                    let at = b.bind(QueryParam {
                        name: format!("after_{}", k.column),
                        source: Source::Cursor(i),
                        ty: ValueType::column(&entity.id, &k.column),
                        nullable,
                    });
                    Key {
                        column: of_row(&k.column),
                        desc: k.desc,
                        nullable,
                        last: match nullable {
                            true => self.stored(entity, &k.column).given_or_null(wire, &at),
                            false => self.stored(entity, &k.column).given(wire, &at),
                        },
                    }
                })
                .collect();
            parts = keyset(&keys, self.dialect, wire);
            if parts.len() == 1 {
                conds.append(&mut parts);
            }
        }
        let rows = |b: &mut QueryBuilder, name: &str| {
            let at = b.argument(name, ValueType::Count);
            match (wire, self.dialect) {
                // `sqlc` takes the number for an `int32` without the cast.
                (Wire::Sqlc, Dialect::Postgres) => format!("{at}::bigint"),
                _ => at,
            }
        };
        let limit = match query.page {
            Some(_) => format!(" LIMIT {}", rows(&mut b, "limit")),
            None => String::new(),
        };
        let from = if parts.is_empty() {
            let conds = match conds.as_slice() {
                [] => String::new(),
                all => format!(" WHERE {}", all.join(" AND ")),
            };
            format!("{table}{conds}")
        } else {
            // Each part is a range of an index, which ends at the page's size.
            let columns = what.read(&order);
            let part = |(i, part): (usize, &String)| {
                let conds = [conds.as_slice(), std::slice::from_ref(part)].concat();
                let rows = format!(
                    "SELECT {columns} FROM {table} WHERE {} ORDER BY {}{limit}",
                    conds.join(" AND "),
                    sorted(&order)
                );
                match self.dialect {
                    Dialect::Postgres => format!("({rows})"),
                    // It takes no parentheses there.
                    Dialect::Sqlite => format!("SELECT {columns} FROM ({rows}) AS part_{i}"),
                }
            };
            let parts: Vec<String> = parts.iter().enumerate().map(part).collect();
            format!("({}) AS {table}", parts.join(" UNION ALL "))
        };
        let mut sql = format!("SELECT {} FROM {from}", what.text());
        if !order.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", what.sorted(&table, &order)));
        }
        sql.push_str(&limit);
        if query.page == Some(Page::Offset) {
            sql.push_str(&format!(" OFFSET {}", rows(&mut b, "offset")));
        }
        let cardinality = match query.aggregate {
            Some(_) => Cardinality::One,
            None => Cardinality::Many,
        };
        b.done(name, cardinality, sql, what.result.clone())
    }

    /// What a read selects: its aggregate, the columns its response maps, or else every one,
    /// each by its name, so that a column added to the table moves none.
    fn columns(&self, query: &Query, wire: Wire) -> Selection {
        let entity = &self.model.entities[query.entity];
        let mut what = Selection::default();
        match &query.aggregate {
            None => {}
            Some(Aggregate::Count) => {
                what.add("count", "count(*)".to_string(), ValueType::Count, false);
                return what;
            }
            Some(Aggregate::Sum(c)) => {
                let ty = ValueType::Sum {
                    entity: entity.id.clone(),
                    column: c.clone(),
                };
                let sum = format!("sum({})", ident(c));
                if wire == Wire::Sqlc {
                    let int = self.stored(entity, c).plain;
                    // The types `sqlc` infers for a sum: it is a cast that lets one be null in
                    // PostgreSQL, and a sum of integers is a float in SQLite.
                    let sum = match (self.dialect, int) {
                        (Dialect::Postgres, _) => format!("{sum}::numeric"),
                        (Dialect::Sqlite, false) => sum,
                        (Dialect::Sqlite, true) => {
                            let summed = format!("count({})", ident(c));
                            what.add("summed", summed, ValueType::Count, false);
                            format!("CAST(COALESCE({sum}, 0) AS INTEGER)")
                        }
                    };
                    what.add("sum", sum, ty, true);
                    return what;
                }
                let int =
                    (entity.columns.iter()).any(|d| d.name == *c && d.col_type == ColumnType::Int);
                let sum = if int && self.dialect == Dialect::Postgres && wire != Wire::Text {
                    // PostgreSQL adds a `BIGINT` up as a `numeric`.
                    format!("{sum}::bigint")
                } else {
                    self.read_column(entity, c, wire).replace(&ident(c), &sum)
                };
                // Null for no rows.
                what.add("sum", sum, ty, true);
                return what;
            }
        }
        let mut selected: Vec<(String, String)> = (query.selected(self.model).into_iter())
            .map(|s| (s.column, s.field))
            .collect();
        if selected.is_empty() {
            let all = entity.columns.iter();
            selected.extend(all.map(|c| (c.name.clone(), c.name.clone())));
        }
        for (column, field) in selected {
            what.add(
                &field,
                self.read_column(entity, &column, wire),
                ValueType::column(&entity.id, &column),
                self.nullable(entity, &column),
            );
        }
        what
    }
}

/// The columns of a `SELECT`.
#[derive(Default)]
struct Selection {
    /// The expression of each, `"total"` or `"total"::text`.
    from: Vec<String>,
    result: Vec<ResultColumn>,
}

impl Selection {
    /// Adds a column, and gives the name it has: two responses may have a field of one name.
    fn add(&mut self, name: &str, from: String, ty: ValueType, nullable: bool) -> String {
        let name = std::iter::once(name.to_string())
            .chain((2..).map(|n| format!("{name}_{n}")))
            .find(|name| self.result.iter().all(|r| r.name != *name))
            .expect("some number is free");
        self.from.push(from);
        self.result.push(ResultColumn {
            name: name.clone(),
            ty,
            nullable,
        });
        name
    }

    fn columns(&self) -> impl Iterator<Item = (&String, String)> {
        let names = self.result.iter().map(|r| ident(&r.name));
        self.from.iter().zip(names)
    }

    fn text(&self) -> String {
        let all: Vec<String> = (self.columns().zip(&self.result))
            .map(|((from, name), result)| match result.ty {
                ValueType::Count | ValueType::Sum { .. } => format!("{from} AS {}", result.name),
                _ if *from == name => name,
                _ => format!("{from} AS {name}"),
            })
            .collect();
        // An entity may declare no column.
        match all.as_slice() {
            [] => "*".to_string(),
            all => all.join(", "),
        }
    }

    /// The columns of the table that it and the sort read, each once.
    fn read(&self, order: &[OrderKey]) -> String {
        let selected = self.result.iter().filter_map(|r| match &r.ty {
            ValueType::Column { column, .. } => Some(column),
            _ => None,
        });
        let mut names: Vec<&String> = Vec::new();
        for name in selected.chain(order.iter().map(|k| &k.column)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let names: Vec<String> = names.into_iter().map(|n| ident(n)).collect();
        names.join(", ")
    }

    /// The sort over the columns of `table`: `ORDER BY "total"` is the result column of that
    /// name, which may be another column or its text.
    fn sorted(&self, table: &str, order: &[OrderKey]) -> String {
        let other = |k: &OrderKey| {
            let column = ident(&k.column);
            self.columns()
                .any(|(from, name)| name == column && *from != column)
        };
        if order.iter().any(other) {
            let each = order.iter().map(|k| format!("{table}.{}", direction(k)));
            each.collect::<Vec<_>>().join(", ")
        } else {
            sorted(order)
        }
    }
}

/// `"a", "b" DESC`
pub(super) fn sorted(keys: &[OrderKey]) -> String {
    keys.iter().map(direction).collect::<Vec<_>>().join(", ")
}

/// `"b" DESC`
fn direction(key: &OrderKey) -> String {
    if key.desc {
        format!("{} DESC", ident(&key.column))
    } else {
        ident(&key.column)
    }
}

/// A column of a cursor's sort.
struct Key {
    /// Quoted, with its table where the page has several parts.
    column: String,
    desc: bool,
    nullable: bool,
    /// The parameter that holds the column's value in the last row of the previous page.
    last: String,
}

impl Key {
    /// The comparison of a value with an earlier one of the sort.
    fn beyond(&self) -> &'static str {
        if self.desc {
            "<"
        } else {
            ">"
        }
    }

    /// Holds of every row from the last one on that has a value in the column.
    fn bound(&self) -> String {
        format!("{} {}= {}", self.column, self.beyond(), self.last)
    }

    /// `ORDER BY` puts a null above every value in PostgreSQL and below in SQLite.
    fn nulls_last(&self, dialect: Dialect) -> bool {
        self.desc == (dialect == Dialect::Sqlite)
    }

    /// Whether a row holds the same value as the last one.
    fn same(&self, dialect: Dialect) -> String {
        let is = match (self.nullable, dialect) {
            (false, _) => "=",
            (true, Dialect::Postgres) => "IS NOT DISTINCT FROM",
            (true, Dialect::Sqlite) => "IS",
        };
        format!("{} {is} {}", self.column, self.last)
    }

    /// Whether a row comes after the last one by this column. A null compares with nothing.
    fn past(&self, dialect: Dialect) -> String {
        let Self { column, last, .. } = self;
        let past = format!("{column} {} {last}", self.beyond());
        match (self.nullable, self.nulls_last(dialect)) {
            (false, _) => past,
            (true, true) => format!("({past} OR {column} IS NULL AND {last} IS NOT NULL)"),
            (true, false) => format!("({past} OR {column} IS NOT NULL AND {last} IS NULL)"),
        }
    }
}

/// The rows after the last one of the previous page: conditions that no row meets two of, each
/// with a range of the first column that an index scan starts at. There is one, but where the first
/// column of a longer sort holds nulls: no range is right both for a value and for a null, so the
/// rows that hold a value there are apart from those that hold none.
fn keyset(keys: &[Key], dialect: Dialect, wire: Wire) -> Vec<String> {
    let [first, rest @ ..] = keys else {
        return Vec::new();
    };
    if rest.is_empty() || !first.nullable {
        return vec![keyset_of_one(keys, dialect, wire)];
    }
    let Key { column, last, .. } = first;
    let rest = keyset_of_one(rest, dialect, wire);
    let past = format!("{column} {} {last}", first.beyond());
    let others = if first.nulls_last(dialect) {
        format!("{last} IS NOT NULL AND {column} IS NULL")
    } else {
        format!("{last} IS NULL AND {column} IS NOT NULL")
    };
    vec![
        // Compared with a null, no row meets it.
        format!(
            "{} AND ({past} OR {column} = {last} AND {rest})",
            first.bound()
        ),
        format!("{last} IS NULL AND {column} IS NULL AND {rest}"),
        others,
    ]
}

/// [`keyset`] as one condition: a row comparison when the sort runs one way over columns that hold
/// no null, else one disjunct per key, with a range of the first column where it holds none.
fn keyset_of_one(keys: &[Key], dialect: Dialect, wire: Wire) -> String {
    if let [one] = keys {
        return one.past(dialect);
    }
    let one_way = keys.iter().all(|k| k.desc == keys[0].desc && !k.nullable);
    // `sqlc` gives each value of a row comparison the type of the first.
    if one_way && wire != Wire::Sqlc {
        let list = |of: fn(&Key) -> &str| keys.iter().map(of).collect::<Vec<_>>().join(", ");
        return format!(
            "({}) {} ({})",
            list(|k| &k.column),
            keys[0].beyond(),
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
    let terms = format!("({})", terms.join(" OR "));
    if keys[0].nullable {
        return terms;
    }
    format!("{} AND {terms}", keys[0].bound())
}
