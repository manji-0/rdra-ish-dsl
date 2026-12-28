//! What a generated store needs of the schema (`[code.<lang>] stores`): per entity its table,
//! and per column how it is written from text, read back as text, and declared in a table of
//! the tests. Every value crosses the driver as text or null, so a store needs one function of
//! its driver and no type of it.

use std::collections::BTreeMap;

use rdra_ish_core::model::{
    CmpRhs, ColumnType, DerivedExpr, Entity, IdGeneration, ModelColumn, SemanticModel,
};

use super::{
    columns_read, cut, ident, inlined_reads, live_condition, nulls, string, DeclaredRead, Dialect,
    Script, Wire, LONGEST_NAME, MOST_INLINED,
};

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
    /// Where a delete marks the row and does not remove it.
    pub marker: Option<Marker>,
}

/// The `@soft_delete` column that a delete of its row marks.
#[derive(Clone, Debug)]
pub(crate) struct Marker {
    /// The condition of a row that is not deleted: `"deleted_at" IS NULL`.
    pub live: String,
    /// What deletes a row: `"deleted_at" = CURRENT_TIMESTAMP`.
    pub set: String,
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
    /// written to it.
    pub rounded: Option<String>,
    /// The digits an amount has after the point, where the model says how many.
    pub scale: Option<u32>,
    /// Whether SQLite holds its values as texts of times with six digits of a second, which
    /// [`Self::read`] cuts to those that count.
    pub utc: bool,
    /// Whether every driver holds its values as they are: a number, a truth value or a text. For
    /// SQLite that is also a time, which the `sqlx` stores put in UTC before they bind it.
    pub plain: bool,
    /// Whether `reylo` holds its values as the generated TypeScript does: all but a time without a
    /// zone, and an amount in SQLite, which is a number there.
    pub alike: bool,
    /// `read` of a column that holds no null, where `reylo` cannot tell so from the expression.
    pub present: Option<String>,
    /// Whether it is of a database that has a type for a truth value.
    pub truth: bool,
    /// The text the stores' own tables hold for the value of the parameter `{}` in place of the
    /// text given, where two texts name one value: `1` and `1.00`, or one time in two zones.
    pub canonical: Option<String>,
    /// Its type in the tables of the tests, without a length or a scale: the tests store values
    /// of their own. A column the database computes keeps its scale, which rounds the value.
    pub bare: String,
    /// Whether the database numbers it.
    pub identity: bool,
    /// Whether a rule of its table, a `CHECK`, speaks of its null, and so may rule it out.
    pub ruled: bool,
    /// The expression the database computes it by, for a `@derived` column. No statement writes it.
    pub computed: Option<String>,
    /// The most characters a text column holds.
    pub length: Option<u32>,
}

/// A time in UTC with six digits of a second, so that SQLite, which compares texts, finds two texts
/// of one instant equal and sorts by time: `strftime` alone keeps three digits. The digits after
/// those are rounded, as PostgreSQL does.
const SQLITE_UTC: &str = "(SELECT coalesce(strftime('%Y-%m-%dT%H:%M:%S', substr(at, 1, instr(at || '.', '.') - 1), shift, (micros / 1000000) || ' seconds') || printf('.%06dZ', micros % 1000000), given) FROM (SELECT given, at, shift, CAST(substr(substr(at, instr(at || '.', '.') + 1) || '000000', 1, 6) AS INTEGER) + (substr(at, instr(at || '.', '.') + 7, 1) >= '5') AS micros FROM (SELECT given, CASE WHEN given LIKE '%Z' THEN substr(given, 1, length(given) - 1) ELSE substr(given, 1, length(given) - 6) END AS at, CASE WHEN given LIKE '%Z' THEN '+00:00' WHEN substr(given, -6, 1) = '-' THEN '+' || substr(given, -5) ELSE '-' || substr(given, -5) END AS shift FROM (SELECT {} AS given))))";

/// The amount `{}` rounded to `scale` digits after the point, half a unit away from zero as
/// PostgreSQL does. It counts the digits of the text: `round` and `printf` see the nearest binary
/// number, which for 1.005 is under half a cent. SQLite holds no more than 18 digits exactly, so an
/// amount with more is left to it.
fn sqlite_rounded(scale: u32) -> String {
    let (whole, unit) = (18_u32.saturating_sub(scale), 10_u64.saturating_pow(scale));
    let rounded = if scale == 0 {
        "units".to_string()
    } else {
        format!("printf('%d.%0{scale}d', units / {unit}, units % {unit})")
    };
    format!("(SELECT CASE WHEN given IS NULL OR length(fraction) <= {scale} OR length(whole) > {whole} THEN CAST(given AS NUMERIC) ELSE CAST(sign || {rounded} AS NUMERIC) END FROM (SELECT given, sign, whole, fraction, CAST(whole || substr(fraction, 1, {scale}) AS INTEGER) + (substr(fraction, {}, 1) >= '5') AS units FROM (SELECT given, sign, substr(digits, 1, instr(digits || '.', '.') - 1) AS whole, substr(digits, instr(digits || '.', '.') + 1) AS fraction FROM (SELECT given, CASE WHEN given LIKE '-%' THEN '-' ELSE '' END AS sign, ltrim(given, '-') AS digits FROM (SELECT {{}} AS given)))))", scale + 1)
}

impl StoreColumn {
    /// The column as a statement selects it, for a result column that keeps its name or has
    /// another.
    pub fn selected(&self, wire: Wire) -> &str {
        match wire {
            Wire::Text => &self.read,
            Wire::Sqlx if !self.plain => &self.read,
            Wire::Reylo if !self.alike => self.present.as_ref().unwrap_or(&self.read),
            Wire::Native | Wire::Sqlc | Wire::Sqlx | Wire::Reylo => &self.name,
        }
    }

    /// The parameter at `at` as a value of the column.
    pub fn given(&self, wire: Wire, at: &str) -> String {
        match wire {
            Wire::Native | Wire::Sqlc => at.to_string(),
            Wire::Sqlx if self.plain => at.to_string(),
            Wire::Text | Wire::Sqlx => self.write.replace("{}", at),
            Wire::Reylo if self.alike => at.to_string(),
            Wire::Reylo => {
                // The casts of `write` alone take a null for no value.
                let write = self.write.replacen("{}::text", "{}", 1);
                write.replace("{}", &format!("{at}::text"))
            }
        }
    }

    /// [`Self::given`] of a value that may be null, which `reylo` takes only where the statement
    /// says so.
    pub fn given_or_null(&self, wire: Wire, at: &str) -> String {
        match wire {
            Wire::Reylo if self.alike => {
                let ty = match self.bare.as_str() {
                    // An enum's name.
                    quoted if quoted.starts_with('"') => quoted.to_string(),
                    // `reylo` has no cast to it in SQLite, which has no such type.
                    "BOOLEAN" if !self.truth => "integer".to_string(),
                    bare => bare.to_lowercase(),
                };
                format!("{at}::nullable({ty})")
            }
            Wire::Reylo => (self.given(wire, at))
                .replace(&format!("{at}::text"), &format!("{at}::nullable(text)")),
            _ => self.given(wire, at),
        }
    }

    /// The parameter at `at` as the statement writes it to the column. An amount rounded here is
    /// the one that reading gives back, so a page that begins after it skips and repeats no row.
    pub fn written(&self, wire: Wire, at: &str, nullable: bool) -> String {
        if wire == Wire::Reylo {
            return match (&self.rounded, nullable) {
                (Some(rounded), true) => rounded.replace("{}", &format!("{at}::nullable(text)")),
                (Some(rounded), false) => rounded.replace("{}", &format!("{at}::text")),
                // `reylo` refuses a value that may be null for a column whose `CHECK` rules one
                // out. That is the database's to refuse, and an expression is no such value.
                (None, true) if self.ruled => {
                    format!("coalesce({}, NULL)", self.given_or_null(wire, at))
                }
                (None, true) => self.given_or_null(wire, at),
                (None, false) => self.given(wire, at),
            };
        }
        match &self.rounded {
            Some(rounded) if matches!(wire, Wire::Sqlx | Wire::Text) => rounded.replace("{}", at),
            _ => self.given(wire, at),
        }
    }
}

impl StoreTables {
    /// The tables of `model`, or why the stores cannot be generated.
    pub fn new(model: &SemanticModel, dialect: Dialect) -> Result<Self, String> {
        let script = Script::new(model, dialect);
        let mut tables = BTreeMap::new();
        for (key, entity) in script.entities() {
            if let Some((a, b)) = same_when_cut(entity).filter(|_| dialect == Dialect::Postgres) {
                return Err(format!(
                    "PostgreSQL cuts a name at {LONGEST_NAME} bytes, where {0}.{a} and {0}.{b} are one: shorten one",
                    entity.id
                ));
            }
            for c in &entity.columns {
                let Some(expr) =
                    (c.derived_expr.as_ref()).filter(|expr| script.derived(entity, expr).is_some())
                else {
                    continue;
                };
                if let Some(reason) = script.not_computed(entity, expr) {
                    return Err(format!(
                        "{}.{} is @derived, and {reason}",
                        entity.id, c.name
                    ));
                }
                if let Some(read) = nulls::source(entity, expr).filter(|_| !c.is_nullable) {
                    return Err(format!(
                        "{0}.{1} is @derived from {2}, and the database computes a null where {2} is null: mark {1} @null",
                        entity.id, c.name, read
                    ));
                }
            }
            let rules = script.entity_rules(key, entity);
            let columns = (entity.columns.iter())
                .map(|c| {
                    let mut column = script.store_column(entity, c);
                    let null = format!("{} IS ", column.name);
                    column.ruled = (rules.iter().filter_map(|r| r.check.as_ref()))
                        .any(|check| check.contains(&null));
                    (c.name.clone(), column)
                })
                .collect();
            tables.insert(
                entity.id.clone(),
                StoreTable {
                    name: ident(entity.table_name()),
                    columns,
                    marker: (model.delete_marker(key)).and_then(|c| script.marker(entity, c)),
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

/// Two columns of `entity` that PostgreSQL takes for one.
fn same_when_cut(entity: &Entity) -> Option<(&str, &str)> {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    (entity.columns.iter()).find_map(|c| {
        let held = seen.insert(cut(&c.name), &c.name)?;
        Some((held, c.name.as_str()))
    })
}

/// Why stores that find a result column by its name cannot run these statements: PostgreSQL gives
/// the column the first [`LONGEST_NAME`] bytes of a longer name.
pub fn cut_result(
    model: &SemanticModel,
    tables: &StoreTables,
    reads: &[DeclaredRead],
) -> Option<String> {
    if tables.dialect != Dialect::Postgres {
        return None;
    }
    let long = |name: &str| cut(name) != name;
    let column = (model.entities.values())
        .filter(|e| tables.tables.contains_key(&e.id))
        .flat_map(|e| e.columns.iter().map(move |c| (e, c)))
        .find(|(_, c)| long(&c.name))
        .map(|(e, c)| format!("{}.{}", e.id, c.name));
    let field = || {
        let mut results = reads.iter().flat_map(|r| {
            r.statements
                .iter()
                .flat_map(move |q| q.result.iter().map(move |c| (r, c)))
        });
        let (read, c) = results.find(|(_, c)| long(&c.name))?;
        Some(format!("the field {} that {} reads", c.name, read.source))
    };
    let name = column.or_else(field)?;
    Some(format!(
        "PostgreSQL cuts a name at {LONGEST_NAME} bytes, and the stores find a column by its name: shorten {name}"
    ))
}

impl Script<'_> {
    /// Why the database cannot compute `expr`, or would not as another one does.
    fn not_computed(&self, entity: &Entity, expr: &DerivedExpr) -> Option<String> {
        let pg = self.dialect == Dialect::Postgres;
        let column = |name: &str| entity.columns.iter().find(|c| c.name == name);
        if let Some(name) =
            (columns_read(expr).into_iter()).find(|c| pg && inlined_reads(entity, c) > MOST_INLINED)
        {
            return Some(format!(
                "PostgreSQL needs the expression of {name} in its place, which reads over {MOST_INLINED} columns: derive it from fewer"
            ));
        }
        let DerivedExpr::Logical(expr) = expr else {
            return None;
        };
        let pairs = (expr.comparisons().into_iter()).filter_map(|p| match &p.rhs {
            CmpRhs::Column(rhs) => column(&p.lhs_column).zip(column(rhs)),
            _ => None,
        });
        pairs.into_iter().find_map(|(a, b)| {
            let pair = [&a.col_type, &b.col_type];
            if pair.contains(&&ColumnType::Date) && pair.contains(&&ColumnType::DateTime) {
                return Some(format!(
                    "databases differ on when the day of a Date begins: give {} and {} one type",
                    a.name, b.name
                ));
            }
            let types = [a, b].map(|c| self.column_type(entity, c));
            let times = pair.into_iter().all(|t| *t == ColumnType::DateTime);
            if pg && times && types[0] != types[1] {
                return Some(format!(
                    "PostgreSQL compares {} with {} by the session's time zone: declare both (local), or neither",
                    a.name, b.name
                ));
            }
            let is_enum = |c: &ColumnType| matches!(c, ColumnType::Enum(_) | ColumnType::Variation(_));
            (pg && pair.into_iter().all(is_enum) && types[0] != types[1]).then(|| {
                format!(
                    "PostgreSQL does not compare {} with {}, which are of two enum types: give both one variation",
                    a.name, b.name
                )
            })
        })
    }

    /// The time of the mark is the database's, in the form the stores write a time.
    fn marker(&self, entity: &Entity, column: &ModelColumn) -> Option<Marker> {
        let utc = "CURRENT_TIMESTAMP AT TIME ZONE 'UTC'";
        let mark = match (&column.col_type, self.dialect) {
            (ColumnType::Bool, _) => "TRUE".to_string(),
            (ColumnType::Date, Dialect::Postgres) => format!("({utc})::date"),
            (ColumnType::Date, Dialect::Sqlite) => "date('now')".to_string(),
            (_, Dialect::Postgres) if self.column_type(entity, column) == "TIMESTAMP" => {
                format!("({utc})")
            }
            (_, Dialect::Postgres) => "CURRENT_TIMESTAMP".to_string(),
            (_, Dialect::Sqlite) => "strftime('%Y-%m-%dT%H:%M:%f000Z', 'now')".to_string(),
        };
        Some(Marker {
            live: live_condition(column)?,
            set: format!("{} = {mark}", ident(&column.name)),
        })
    }

    pub(super) fn store_column(&self, entity: &Entity, column: &ModelColumn) -> StoreColumn {
        let name = ident(&column.name);
        let declared = self.column_type(entity, column);
        let pg = self.dialect == Dialect::Postgres;
        // Without `(length)` or `(precision, scale)`, but not an enum's quoted name.
        let bare = match declared.split_once('(') {
            Some((bare, _)) if !declared.starts_with('"') => bare.replace("VARCHAR", "TEXT"),
            _ => declared.clone(),
        };
        let computed =
            (column.derived_expr.as_ref()).and_then(|e| self.computed_by(entity, column, e));
        let bare = match column.detail.scale.filter(|_| pg && computed.is_some()) {
            Some(scale) => format!("NUMERIC(1000, {scale})"),
            None => bare,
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
            (ColumnType::DateTime, false) => (
                format!(
                    "CASE WHEN {name} GLOB '*.[0-9][0-9][0-9][0-9][0-9][0-9]Z' THEN rtrim(rtrim(substr({name}, 1, 26), '0'), '.') || 'Z' ELSE {name} END"
                ),
                SQLITE_UTC.to_string(),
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
        let rounded = (column.detail.scale.filter(|_| amount && !pg)).map(sqlite_rounded);
        let canonical = match (&column.col_type, pg) {
            (ColumnType::Money | ColumnType::Decimal, true) => Some(format!(
                "trim_scale({{}}::text::{})::text",
                declared.replace("DECIMAL", "NUMERIC")
            )),
            (ColumnType::Money | ColumnType::Decimal, false) => {
                let held = rounded.as_deref().unwrap_or("CAST({} AS NUMERIC)");
                Some(format!("CAST({held} AS TEXT)"))
            }
            (ColumnType::DateTime, true) => Some(read.replace(&name, &write)),
            (ColumnType::DateTime, false) => Some(write.clone()),
            _ => None,
        };
        let amount = matches!(column.col_type, ColumnType::Money | ColumnType::Decimal);
        StoreColumn {
            present: (pg && declared == "TIMESTAMP" && !column.is_nullable)
                .then(|| format!("coalesce({read}, '')")),
            canonical,
            name,
            read,
            write,
            rounded,
            utc: !pg && column.col_type == ColumnType::DateTime,
            scale: column.detail.scale.filter(|_| amount),
            plain: matches!(
                column.col_type,
                ColumnType::Int | ColumnType::Bool | ColumnType::String
            ) || !pg && column.col_type == ColumnType::DateTime,
            truth: pg,
            alike: pg && declared != "TIMESTAMP" || !pg && !amount,
            bare,
            computed,
            identity: pg && column.generated == Some(IdGeneration::Identity),
            ruled: false,
            length: column.detail.length,
        }
    }
}
