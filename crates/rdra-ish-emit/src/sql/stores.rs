//! What a generated store needs of the schema (`[code.<lang>] stores`): per entity its table,
//! and per column how it is written from text, read back as text, and declared in a table of
//! the tests. Every value crosses the driver as text or null, so a store needs one function of
//! its driver and no type of it.

use std::collections::BTreeMap;

use rdra_ish_core::model::{ColumnType, Entity, IdGeneration, ModelColumn, SemanticModel};

use super::{ident, string, Dialect, Script, Wire};

/// The tables of the model's entities, by entity id.
#[derive(Clone, Debug)]
pub struct StoreTables {
    pub dialect: Dialect,
    pub(crate) tables: BTreeMap<String, StoreTable>,
    /// The `CREATE TYPE`s, one statement each; none in SQLite.
    pub(crate) types: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct StoreTable {
    /// Quoted.
    pub name: String,
    pub columns: BTreeMap<String, StoreColumn>,
}

#[derive(Clone, Debug)]
pub(crate) struct StoreColumn {
    /// Quoted.
    pub name: String,
    /// The column as text: an expression over it.
    pub read: String,
    /// The value of the parameter `{}`, which is text.
    pub write: String,
    /// The parameter `{}` rounded to the scale, where the column itself does not round what is
    /// written to it. It reads the parameter more than once.
    pub rounded: Option<String>,
    /// The digits an amount has after the point, where the model says how many.
    pub scale: Option<u32>,
    /// Whether every driver holds its values as they are: a number, a truth value or a text.
    pub plain: bool,
    /// Its type in the tables of the tests, without a length or a scale: the tests store values
    /// of their own.
    pub bare: String,
    /// Whether the database numbers it.
    pub identity: bool,
    /// The most characters a text column holds.
    pub length: Option<u32>,
}

impl StoreColumn {
    /// The column as a statement selects it, for a result column that keeps its name or has
    /// another.
    pub fn selected(&self, wire: Wire) -> &str {
        match wire {
            Wire::Text => &self.read,
            Wire::Sqlx if !self.plain => &self.read,
            Wire::Native | Wire::Sqlc | Wire::Sqlx => &self.name,
        }
    }

    /// The parameter at `at` as a value of the column.
    pub fn given(&self, wire: Wire, at: &str) -> String {
        match wire {
            Wire::Native | Wire::Sqlc => at.to_string(),
            Wire::Sqlx if self.plain => at.to_string(),
            Wire::Text | Wire::Sqlx => self.write.replace("{}", at),
        }
    }

    /// The parameter at `at` as the statement writes it to the column. An amount rounded here is
    /// the one that reading gives back, so a page that begins after it skips and repeats no row.
    pub fn written(&self, wire: Wire, at: &str) -> String {
        match &self.rounded {
            Some(rounded) if wire == Wire::Sqlx => rounded.replace("{}", at),
            _ => self.given(wire, at),
        }
    }
}

impl StoreTables {
    /// The tables of `model`, or why the stores cannot be generated.
    pub fn new(model: &SemanticModel, dialect: Dialect) -> Result<Self, String> {
        let script = Script::new(model, dialect);
        let mut tables = BTreeMap::new();
        for (_, entity) in script.entities() {
            if let Some(c) = entity.columns.iter().find(|c| c.derived_expr.is_some()) {
                return Err(format!(
                    "{}.{} is @derived: the database computes it, and a generated store writes every column",
                    entity.id, c.name
                ));
            }
            let columns = (entity.columns.iter())
                .map(|c| (c.name.clone(), script.store_column(entity, c)))
                .collect();
            tables.insert(
                entity.id.clone(),
                StoreTable {
                    name: ident(entity.table_name()),
                    columns,
                },
            );
        }
        let types = match dialect {
            Dialect::Sqlite => Vec::new(),
            Dialect::Postgres => (script.enum_types().iter())
                .filter_map(|t| t.find("CREATE TYPE").map(|at| &t[at..]))
                .map(|t| t.trim_end_matches(';').to_string())
                .collect(),
        };
        Ok(Self {
            dialect,
            tables,
            types,
        })
    }
}

impl Script<'_> {
    pub(super) fn store_column(&self, entity: &Entity, column: &ModelColumn) -> StoreColumn {
        let name = ident(&column.name);
        let declared = self.column_type(entity, column);
        let pg = self.dialect == Dialect::Postgres;
        // Without `(length)` or `(precision, scale)`, but not an enum's quoted name.
        let bare = match declared.split_once('(') {
            Some((bare, _)) if !declared.starts_with('"') => bare.replace("VARCHAR", "TEXT"),
            _ => declared.clone(),
        };
        // The database rounds to the scale and checks the length: a cast to a VARCHAR would cut
        // the text without an error.
        let (read, write) = match (&column.col_type, pg) {
            (ColumnType::String, true) => (name.clone(), "{}::text".to_string()),
            (ColumnType::String, false) => (name.clone(), "{}".to_string()),
            (ColumnType::DateTime, true) => {
                let stamp = |at: &str| {
                    format!("rtrim(rtrim(to_char({at}, 'YYYY-MM-DD\"T\"HH24:MI:SS.US'), '0'), '.') || 'Z'")
                };
                let utc = " AT TIME ZONE 'UTC'";
                if declared == "TIMESTAMP" {
                    (stamp(&name), format!("({{}}::text::timestamptz{utc})"))
                } else {
                    (
                        stamp(&format!("{name}{utc}")),
                        "{}::text::timestamptz".to_string(),
                    )
                }
            }
            (ColumnType::Date, true) => (
                format!("to_char({name}, 'YYYY-MM-DD')"),
                "{}::text::date".to_string(),
            ),
            (_, true) => (format!("{name}::text"), format!("{{}}::text::{bare}")),
            (ColumnType::Bool, false) => (
                format!("CASE WHEN {name} THEN 'true' WHEN NOT {name} THEN 'false' END"),
                "({} = 'true')".to_string(),
            ),
            (ColumnType::Int, false) => (
                format!("CAST({name} AS TEXT)"),
                "CAST({} AS INTEGER)".to_string(),
            ),
            (ColumnType::Money | ColumnType::Decimal, false) => (
                match column.detail.scale {
                    Some(s) => format!("printf({}, {name})", string(&format!("%.{s}f"))),
                    // The text of a very small or large number has an exponent, which is no
                    // decimal text of the generated code.
                    None => format!(
                        "CASE WHEN CAST({name} AS TEXT) LIKE '%e%' THEN rtrim(rtrim(printf('%.40f', {name}), '0'), '.') ELSE CAST({name} AS TEXT) END"
                    ),
                },
                "{}".to_string(),
            ),
            (_, false) => (name.clone(), "{}".to_string()),
        };
        // printf turns null into 0.
        let read = if read.starts_with("printf") {
            format!("CASE WHEN {name} IS NOT NULL THEN {read} END")
        } else {
            read
        };
        let amount = matches!(column.col_type, ColumnType::Money | ColumnType::Decimal);
        let rounded = (column.detail.scale.filter(|_| amount && !pg)).map(|s| {
            let rounded = format!("CAST(printf('%.{s}f', {{}}) AS NUMERIC)");
            if column.is_nullable {
                format!("CASE WHEN {{}} IS NOT NULL THEN {rounded} END")
            } else {
                rounded
            }
        });
        StoreColumn {
            name,
            read,
            write,
            rounded,
            scale: column.detail.scale.filter(|_| amount),
            plain: matches!(
                column.col_type,
                ColumnType::Int | ColumnType::Bool | ColumnType::String
            ),
            bare,
            identity: pg && column.generated == Some(IdGeneration::Identity),
            length: column.detail.length,
        }
    }
}
