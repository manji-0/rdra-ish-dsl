//! Query shapes declared on `reads(UseCase | Api, Entity)` and the indexes they want.

use super::{
    CmpOpModel, ConditionKey, EntityCondition, EntityKey, NodeRef, RelKind, SemanticModel,
    UseCaseKey,
};

/// `reads(Source, Entity).by(...).order(...).page(...)` with an optional `.count()` or
/// `.sum(column)`: what a read filters on, how it sorts, and how it pages.
#[derive(Debug, Clone)]
pub struct Query {
    /// The use case or API that reads.
    pub source: NodeRef,
    pub entity: EntityKey,
    /// `.by(a, b)`: columns the read compares for equality, as written.
    pub filter: Vec<String>,
    /// `.where(status == open)`: conditions that are the same at every call.
    pub fixed: Vec<EntityCondition>,
    /// `.range(col)`: the column the read bounds, from a value up to but not including another.
    pub range: Option<String>,
    /// `.order(a, b.desc)`: the sort, first key first.
    pub order: Vec<OrderKey>,
    pub page: Option<Page>,
    pub aggregate: Option<Aggregate>,
    pub site: Option<crate::location::LocatedSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderKey {
    pub column: String,
    pub desc: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Keyset paging: each page starts after the sort key of the last row.
    Cursor,
    Offset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aggregate {
    Count,
    Sum(String),
}

/// Fewer rows than this and a scan is as cheap as an index: `query-index-missing` keeps
/// quiet about an entity whose `rows` says so.
pub const SMALL_TABLE_ROWS: u64 = 10_000;

/// At least this many rows and the rows of one parent are many too: a `.has` / `.none` that
/// filters them wants the filter in the index, not the key alone.
pub const LARGE_TABLE_ROWS: u64 = 1_000_000;

/// What looks rows up, and so wants an index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reader {
    /// `SemanticModel::queries[i]`: a declared `reads(...).by(...)`.
    Query(usize),
    /// A use case a timer starts, which moves every row at one of `from` of the entity: the
    /// rows are found by their state, not picked by a person.
    Batch {
        usecase: UseCaseKey,
        column: String,
        from: Vec<String>,
    },
    /// A `.has(...)` / `.none(...)` that reads the rows of one parent that match its
    /// comparisons: on a guard (`holds`) or on a rule, by the name it is written under.
    Quantifier { on: String },
    /// A `holds` body that compares an entity the guarded use cases neither write nor join
    /// by a key to a row they write: the guard looks for any row that matches, across the
    /// table.
    Guard {
        condition: ConditionKey,
        usecases: Vec<UseCaseKey>,
    },
}

/// An index that serves one or more readers, and that no key or `@index` already gives.
#[derive(Debug, Clone)]
pub struct IndexSuggestion {
    pub entity: EntityKey,
    /// Equality columns first, then the sort columns with their direction.
    pub columns: Vec<OrderKey>,
    /// How many leading columns are compared for equality; the rest are the sort.
    pub equal: usize,
    /// What it serves, declared reads first.
    pub readers: Vec<Reader>,
    /// The condition of a partial index: the `.where` of the reads it serves. Empty for an
    /// index of every row.
    pub filter: Vec<EntityCondition>,
    /// The entity's `rows`, when it says.
    pub rows: Option<u64>,
}

impl IndexSuggestion {
    /// An entity declared smaller than `SMALL_TABLE_ROWS`: a scan is cheap.
    pub fn is_small(&self) -> bool {
        self.rows.is_some_and(|n| n < SMALL_TABLE_ROWS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub column: String,
    pub field: String,
}

impl Query {
    /// The columns a read by an API selects: each field of its `response` DTOs that a
    /// `maps_field(Dto.field, Entity.column)` maps to a column of the entity read, in field
    /// order. Empty when the reader is a use case or no field maps, which selects every column.
    pub fn selected(&self, model: &SemanticModel) -> Vec<Selected> {
        let mut out: Vec<Selected> = Vec::new();
        for rel in &model.relations {
            if rel.kind != RelKind::Response || rel.from != self.source {
                continue;
            }
            let NodeRef::Dto(dto) = rel.to else {
                continue;
            };
            for field in &model.dtos[dto].fields {
                let mapped = model
                    .dto_mappings
                    .iter()
                    .find(|m| m.dto == dto && m.field == field.name && m.entity == self.entity);
                if let Some(m) = mapped {
                    let s = Selected {
                        column: m.column.clone(),
                        field: field.name.clone(),
                    };
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
        out
    }

    /// The columns a call fixes and the sort: the tenant column, the `.by` columns, then the sort, and
    /// for cursor paging the primary key columns the sort does not name, so the key is
    /// unique. A sort column that `.by` compares is constant and drops out. The sort is empty
    /// for a cursor only when the equality columns hold the primary key: one row at most.
    /// Both are empty when the query neither filters nor sorts.
    pub fn lookup(&self, model: &SemanticModel) -> (Vec<String>, Vec<OrderKey>) {
        let entity = &model.entities[self.entity];
        let mut equal: Vec<String> = Vec::new();
        let whole_table = self.filter.is_empty()
            && self.order.is_empty()
            && self.fixed.is_empty()
            && self.range.is_none();
        if !whole_table {
            if let Some(tenant) = entity.columns.iter().find(|c| c.is_tenant_scope) {
                equal.push(tenant.name.clone());
            }
        }
        for column in &self.filter {
            if !equal.contains(column) {
                equal.push(column.clone());
            }
        }
        let mut order: Vec<OrderKey> = self
            .order
            .iter()
            .filter(|k| !equal.contains(&k.column))
            .cloned()
            .collect();
        if self.page == Some(Page::Cursor) {
            self.end_with_key(model, &equal, &mut order);
        }
        (equal, order)
    }

    /// The columns the statement sorts by: the sort of [`Self::lookup`], and for offset paging
    /// the primary key after it, which the index does not need: rows that sort alike would come
    /// in another order on each page, one of them on two pages and another on none.
    pub fn sort(&self, model: &SemanticModel) -> Vec<OrderKey> {
        let (equal, mut order) = self.lookup(model);
        if self.page == Some(Page::Offset) {
            self.end_with_key(model, &equal, &mut order);
        }
        order
    }

    /// Adds the primary key columns that neither `equal` nor `order` has.
    fn end_with_key(&self, model: &SemanticModel, equal: &[String], order: &mut Vec<OrderKey>) {
        let desc = self.order.last().is_some_and(|k| k.desc);
        for column in &model.entities[self.entity].primary_key {
            if !equal.contains(column) && !order.iter().any(|k| &k.column == column) {
                order.push(OrderKey {
                    column: column.clone(),
                    desc,
                });
            }
        }
    }

    /// The columns of the index this query wants: the equality columns, then the sort. A
    /// `.range` column the sort does not start with takes the sort's place, since an index
    /// orders the rows by the ranged column first. A read with `.where` alone wants the first
    /// column it compares.
    pub fn wanted_index(&self, model: &SemanticModel) -> (Vec<String>, Vec<OrderKey>) {
        let (mut equal, mut order) = self.lookup(model);
        if let Some(range) = &self.range {
            if order.first().is_none_or(|k| k.column != *range) {
                order = vec![OrderKey {
                    column: range.clone(),
                    desc: false,
                }];
            }
        }
        if equal.is_empty() && order.is_empty() {
            equal.extend(self.fixed.first().map(|c| c.column().to_string()));
        }
        (equal, order)
    }

    /// The `.where` columns an index can hold beside the equality columns in place of a
    /// condition: each one compared with `==`, and with `in` when no sort has to follow it.
    pub fn fixed_columns(&self, sorted: bool) -> impl Iterator<Item = &str> {
        self.fixed
            .iter()
            .filter(move |c| match c {
                EntityCondition::Equals { .. } => true,
                EntityCondition::Comparison(p) => p.op == CmpOpModel::In && !sorted,
            })
            .map(EntityCondition::column)
    }
}

impl IndexSuggestion {
    /// Whether the sort mixes directions, which only an index with the same mix serves.
    pub fn mixes_directions(&self) -> bool {
        let sort = &self.columns[self.equal..];
        sort.iter().any(|k| k.desc) && sort.iter().any(|k| !k.desc)
    }

    /// The states a partial index can keep to: every reader is a sweep on the one indexed
    /// column, so no other row is looked up by it. In reader order, each once.
    pub fn swept_states(&self) -> Option<(&str, Vec<&str>)> {
        let [key] = self.columns.as_slice() else {
            return None;
        };
        let mut states: Vec<&str> = Vec::new();
        for reader in &self.readers {
            let Reader::Batch { column, from, .. } = reader else {
                return None;
            };
            if *column != key.column {
                return None;
            }
            for state in from {
                if !states.contains(&state.as_str()) {
                    states.push(state);
                }
            }
        }
        Some((&key.column, states))
    }
}
