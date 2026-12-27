//! One SQL statement with the type of every value that goes in and comes out, as the generated
//! stores and the declared reads write theirs (docs/design/typed-sql-stores.md). A type names the
//! model's column a value belongs to, so each language finds its own type for it.

use std::collections::BTreeSet;

use super::Dialect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedQuery {
    /// `order_load`, `rdra_event_insert`, `list_orders_order_first`: no two of the stores share
    /// one, and no two of the reads.
    pub name: String,
    pub cardinality: Cardinality,
    pub sql: String,
    /// In the order of the placeholders.
    pub params: Vec<QueryParam>,
    /// The columns of a row, none where the statement returns no row.
    pub result: Vec<ResultColumn>,
}

/// How many rows a statement returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Optional,
    Many,
    /// None: it is run for what it does.
    Exec,
    /// None: the driver counts the rows it wrote.
    Written,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryParam {
    pub name: String,
    pub source: Source,
    pub ty: ValueType,
    pub nullable: bool,
}

/// Where the caller has the value of a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The column of the row to write, by its place in the entity's columns.
    Column(usize),
    /// The column of the key held by `id`, by its place in the key.
    Key(usize),
    /// The value a finder looks rows up by.
    Value,
    /// The state the row must still be in.
    From,
    /// The column of a cursor, by its place in the sort: what the last row of the page before
    /// holds there.
    Cursor(usize),
    /// An argument of its own, under the parameter's name.
    Argument,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultColumn {
    pub name: String,
    pub ty: ValueType,
    pub nullable: bool,
}

/// What a value is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// A value of the model's column.
    Column {
        entity: String,
        column: String,
    },
    /// The sum of the model's column over some rows.
    Sum {
        entity: String,
        column: String,
    },
    Text,
    Int,
    /// A number of rows.
    Count,
    Bool,
}

impl ValueType {
    pub(crate) fn column(entity: &str, column: &str) -> Self {
        Self::Column {
            entity: entity.to_string(),
            column: column.to_string(),
        }
    }
}

/// Gives a query whose name an earlier one has a number after it: the entity `RdraEvent` and the
/// table of the raised events both have an `rdra_event_insert`.
pub(crate) fn name_apart<'q>(queries: impl IntoIterator<Item = &'q mut TypedQuery>) {
    let queries: Vec<&mut TypedQuery> = queries.into_iter().collect();
    let mut taken: BTreeSet<String> = queries.iter().map(|q| q.name.clone()).collect();
    let mut seen = BTreeSet::new();
    for q in queries {
        if !seen.insert(q.name.clone()) {
            q.name = (2..)
                .map(|n| format!("{}_{n}", q.name))
                .find(|name| !taken.contains(name))
                .expect("some number is free");
            taken.insert(q.name.clone());
        }
    }
}

/// How values cross the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// Each as text or null, cast in the statement: what `stores.*` runs, on any driver.
    Text,
    /// Each as the database's own type, which a tool that checks SQL can infer.
    Native,
    /// A number, a truth value and a text each as the database's own type, and as text what the
    /// generated Rust holds as text: `sqlx` then needs no type of a further crate, and no trait
    /// on an enum of the generated code.
    Sqlx,
    /// As [`Self::Native`], each parameter by the name `sqlc` gives its Go field, and in the forms
    /// whose types `sqlc` infers.
    Sqlc,
    /// As [`Self::Native`], each parameter by its name, and as text what `reylo` reads or takes in
    /// another form than the generated TypeScript has.
    Reylo,
}

/// A statement being written: its parameters, in order.
pub(crate) struct QueryBuilder {
    dialect: Dialect,
    wire: Wire,
    params: Vec<QueryParam>,
}

impl QueryBuilder {
    pub fn new(dialect: Dialect, wire: Wire) -> Self {
        Self {
            dialect,
            wire,
            params: Vec::new(),
        }
    }

    /// Adds a parameter, disambiguating its name if an earlier parameter already took it, and
    /// returns its placeholder.
    pub fn bind(&mut self, mut param: QueryParam) -> String {
        if self.params.iter().any(|p| p.name == param.name) {
            let base = param.name;
            param.name = (2..)
                .map(|n| format!("{base}_{n}"))
                .find(|name| self.params.iter().all(|p| p.name != *name))
                .expect("some number is free");
        }
        let named = if param.nullable { "narg" } else { "arg" };
        let named = format!("sqlc.{named}('{}')", param.name);
        let name = param.name.clone();
        self.params.push(param);
        let n = self.params.len();
        match (self.dialect, self.wire) {
            (_, Wire::Sqlc) => named,
            (_, Wire::Reylo) => format!(":{name}"),
            (Dialect::Postgres, _) => format!("${n}"),
            // Each parameter of a store stands once in its statement, in order.
            (Dialect::Sqlite, Wire::Text) => "?".to_string(),
            (Dialect::Sqlite, Wire::Native | Wire::Sqlx) => format!("?{n}"),
        }
    }

    /// An argument that is there on every call.
    pub fn argument(&mut self, name: &str, ty: ValueType) -> String {
        self.bind(QueryParam {
            name: name.to_string(),
            source: Source::Argument,
            ty,
            nullable: false,
        })
    }

    pub fn done(
        self,
        name: String,
        cardinality: Cardinality,
        sql: String,
        result: Vec<ResultColumn>,
    ) -> TypedQuery {
        TypedQuery {
            name,
            cardinality,
            sql,
            params: self.params,
            result,
        }
    }
}
