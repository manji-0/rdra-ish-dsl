//! The stores over PostgreSQL or SQLite by `sqlc` (`stores = "sqlc"`): the schema, the statements
//! and the settings that `sqlc generate` makes its package `sqlcgen` from, and the Go code over
//! that package. A project adds statements of its own to `sql/queries`.

mod go;
mod reads;

use std::collections::{BTreeMap, BTreeSet};

use super::super::super::ir::{Field, FieldType, Scalar};
use super::super::super::string_literal;
use super::super::reads_check::Called;
use super::super::Service;
use super::database::{id_columns, scalar_of};
use super::sqlx::{laid_out, SQL_HEADER};
use super::statements::{run_statements, statements as store_statements, Own};
use super::{Go, Skeleton};
use rdra_ish_core::fingerprint::hash;

use crate::sql::{
    name_apart, Cardinality, DeclaredRead, Dialect, QueryParam, ResultColumn, StoreColumn,
    StoreTables, TypedQuery, ValueType, Wire,
};

/// The package `sqlc` writes, in a directory of its name.
const PACKAGE: &str = "sqlcgen";

/// Before the hash of the schema and the settings, in the comment above the statements.
pub const TYPES: &str = "Types: ";

/// What `stores = "sqlc"` writes.
pub(super) struct Files {
    /// What `sqlc` reads, and a file beside its own.
    pub sources: Vec<Skeleton>,
    pub stores: String,
    pub reads: Option<String>,
    pub database: String,
    /// How each function of `reads` is called.
    pub called: Vec<Called>,
}

impl Go<'_> {
    pub(super) fn sqlc(
        &self,
        service: &Service<'_>,
        tables: &StoreTables,
        declared: &[DeclaredRead],
        about: &str,
    ) -> Files {
        let own = Own::new(self.domain, service, tables);
        let mut stores: Vec<_> = (service.entities.iter())
            .map(|e| {
                (
                    e,
                    store_statements(self.domain, tables, &own, e, Wire::Sqlc),
                )
            })
            .collect();
        let mut runs = run_statements(&own, tables.dialect, Wire::Sqlc);
        let mut declared = declared.to_vec();
        // One package has the methods of them all.
        name_apart(
            (stores.iter_mut())
                .flat_map(|(e, sql)| sql.queries_mut(e))
                .chain(runs.queries_mut(&own))
                .chain(declared.iter_mut().flat_map(|r| &mut r.statements)),
        );
        let mut of_stores: Vec<&TypedQuery> = (stores.iter())
            .flat_map(|(e, sql)| sql.queries(e))
            .collect();
        of_stores.extend(runs.queries(&own));
        let of_reads: Vec<&TypedQuery> = declared.iter().flat_map(|r| &r.statements).collect();
        let all: Vec<&TypedQuery> = of_stores.iter().chain(&of_reads).copied().collect();
        let sqlc = Sqlc::new(self, tables, service, &all);
        let mut sources = sqlc.sources(service, &of_stores, &of_reads);
        sources.extend(sqlc.redacted(&all));
        let (reads, called) = sqlc.reads(service, &declared);
        Files {
            sources,
            stores: sqlc.stores(service, &stores, &runs, &reads),
            reads: (!declared.is_empty()).then(|| sqlc.reads_file(&reads)),
            database: sqlc.database(service.port.harness, about),
            called,
        }
    }
}

/// What the files share: the schema, and the name in Go of everything in it.
pub(super) struct Sqlc<'a> {
    go: &'a Go<'a>,
    tables: &'a StoreTables,
    own: Own,
    names: Names,
}

/// The Go name of each table, type, column, parameter and result, by its name in SQL. `sqlc` finds
/// all of them itself, but takes no two apart that it spells alike.
#[derive(Default)]
struct Names {
    all: BTreeMap<String, String>,
}

/// Where no two names are one: the types of the package, and the fields of a struct.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Space {
    Types,
    /// Of the types, those of an enum: each has another one, `Null<name>`.
    Enums,
    Fields,
}

impl Names {
    /// `reserved`: the types of the package that are no table's.
    fn new(uses: Vec<(Space, String)>, reserved: BTreeSet<String>) -> Self {
        let mut spaces: BTreeMap<&str, BTreeSet<Space>> = BTreeMap::new();
        for (space, name) in &uses {
            spaces.entry(name).or_default().insert(*space);
        }
        let mut taken: BTreeSet<(Space, String)> =
            reserved.into_iter().map(|n| (Space::Types, n)).collect();
        let mut out = Self::default();
        for (_, name) in &uses {
            if out.all.contains_key(name) {
                continue;
            }
            let own = &spaces[name.as_str()];
            let claims = |n: &String| -> Vec<(Space, String)> {
                let one = |s: &Space| match s {
                    Space::Enums => vec![
                        (Space::Types, n.clone()),
                        (Space::Types, format!("Null{n}")),
                    ],
                    s => vec![(*s, n.clone())],
                };
                own.iter().flat_map(one).collect()
            };
            let free = |n: &String| claims(n).iter().all(|c| !taken.contains(c));
            let given = spelled(name);
            // A name another package can use.
            let base = if given.starts_with(char::is_uppercase) {
                given
            } else {
                format!("X{given}")
            };
            let chosen = std::iter::once(base.clone())
                .chain((2..).map(|n| format!("{base}_{n}")))
                .find(free)
                .expect("some number is free");
            taken.extend(claims(&chosen));
            out.all.insert(name.clone(), chosen);
        }
        out
    }

    fn of(&self, name: &str) -> &str {
        &self.all[name]
    }

    /// Those that `sqlc` would spell otherwise.
    fn renamed(&self) -> impl Iterator<Item = (&String, &String)> {
        self.all.iter().filter(|(name, go)| spelled(name) != **go)
    }
}

/// `name` as `sqlc` spells it in Go: `account_id` is `AccountID`, `joinedOn` is `JoinedOn`.
fn spelled(name: &str) -> String {
    let name: String = (name.chars())
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let parts = name.split('_').map(|part| {
        let mut chars = part.chars();
        match chars.next() {
            _ if part == "id" => "ID".to_string(),
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    });
    let out: String = parts.collect();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{out}")
    } else {
        out
    }
}

/// Of a quoted name.
fn unquoted(name: &str) -> String {
    let inner = name.strip_prefix('"').and_then(|n| n.strip_suffix('"'));
    inner.unwrap_or(name).replace("\"\"", "\"")
}

/// The method of `sqlc`'s for the statement.
fn query_name(q: &TypedQuery) -> String {
    super::super::super::type_ident(&q.name)
}

/// What a column holds, and so what a value takes on its way.
enum Kind {
    /// As it is.
    Plain,
    /// A text of a set.
    Set,
    Amount,
    Date,
    DateTime,
}

/// The columns of a statement that `sqlc` gives no struct of a table, as a struct of its own.
enum Row {
    /// The only column's value.
    Bare,
    /// A struct of the package.
    Named(String),
}

impl<'a> Sqlc<'a> {
    /// `queries`: every statement of the files.
    pub(super) fn new(
        go: &'a Go<'a>,
        tables: &'a StoreTables,
        service: &Service<'_>,
        queries: &[&TypedQuery],
    ) -> Self {
        let own = Own::new(go.domain, service, tables);
        let mut uses = Vec::new();
        let mut reserved: BTreeSet<String> = ["Queries", "DBTX"].map(str::to_string).into();
        for q in queries {
            let name = query_name(q);
            reserved.extend([format!("{name}Params"), format!("{name}Row")]);
        }
        for (entity, table) in &tables.tables {
            uses.push((Space::Types, unquoted(&table.name)));
            let (_, columns) = go.domain.flat_row(entity);
            uses.extend(columns.iter().map(|f| (Space::Fields, f.wire.clone())));
        }
        for name in tables.types.iter().filter_map(|t| t.split('"').nth(1)) {
            uses.push((Space::Enums, name.to_string()));
        }
        uses.extend((own.names().iter()).map(|n| (Space::Types, (*n).to_string())));
        for q in queries {
            let given = q.params.iter().map(|p| &p.name);
            let names = given.chain(q.result.iter().map(|r| &r.name));
            uses.extend(names.map(|n| (Space::Fields, n.clone())));
        }
        Self {
            go,
            tables,
            own,
            names: Names::new(uses, reserved),
        }
    }

    fn dialect(&self) -> Dialect {
        self.tables.dialect
    }

    fn column(&self, entity: &str, column: &str) -> (&'a Field, &'a StoreColumn) {
        let (_, columns) = self.go.domain.flat_row(entity);
        let field = columns.iter().find(|f| f.wire == column);
        (
            field.expect("a column of the entity"),
            &self.tables.tables[entity].columns[column],
        )
    }

    fn kind(&self, ty: &FieldType) -> Kind {
        match (scalar_of(self.go.domain, ty), ty) {
            (_, FieldType::Enum(_)) => Kind::Set,
            (Scalar::Int | Scalar::Bool | Scalar::String, _) => Kind::Plain,
            (Scalar::Money | Scalar::Decimal, _) => Kind::Amount,
            (Scalar::Date, _) => Kind::Date,
            (Scalar::DateTime, _) => Kind::DateTime,
        }
    }

    /// The type `sqlc.yaml` gives the column, with no `}` at its end, where it is not `sqlc`'s own
    /// choice.
    fn setting(&self, ty: &FieldType) -> Option<String> {
        let name = match (self.dialect(), self.kind(ty), ty) {
            (Dialect::Postgres, Kind::Plain, FieldType::Scalar(Scalar::Int)) => {
                return Some("{ type: int64".to_string());
            }
            // `database/sql` gives a text type of the generated code no number, and a `float64`
            // would lose digits of a large one.
            (Dialect::Sqlite, Kind::Amount, _) => return Some("{ type: string".to_string()),
            (_, Kind::Plain, FieldType::Scalar(_)) => return None,
            (Dialect::Postgres, Kind::Amount | Kind::Date | Kind::DateTime, _) => return None,
            (_, _, FieldType::Enum(name) | FieldType::Id(name)) => name,
            (_, _, FieldType::Scalar(s)) => s.name(),
        };
        let binding = self.go.binding;
        Some(format!(
            "{{ import: {}, package: {}, type: {name}",
            string_literal(&binding.module),
            binding.package
        ))
    }

    /// Whether `sqlc` has a column that holds nulls as a pointer, not as a type of the driver's.
    fn pointer(&self, ty: &FieldType) -> bool {
        self.dialect() == Dialect::Sqlite || matches!(self.kind(ty), Kind::Plain | Kind::Set)
    }

    /// The struct a row of `q` is read into. `sqlc` takes the table's own where the columns are all
    /// of the table's.
    fn row(&self, q: &TypedQuery) -> Row {
        if let [_] = &q.result[..] {
            return Row::Bare;
        }
        if let Some(ResultColumn {
            ty: ValueType::Column { entity, .. },
            ..
        }) = q.result.first()
        {
            let (_, columns) = self.go.domain.flat_row(entity);
            let whole = columns.len() == q.result.len()
                && (columns.iter().zip(&q.result))
                    .all(|(f, r)| r.name == f.wire && r.ty == ValueType::column(entity, &f.wire));
            if whole {
                let table = unquoted(&self.tables.tables[entity].name);
                return Row::Named(format!("{PACKAGE}.{}", self.names.of(&table)));
            }
        }
        Row::Named(format!("{PACKAGE}.{}Row", query_name(q)))
    }

    /// `sqlc.yaml`, and what it names: the schema and the statements.
    pub(super) fn sources(
        &self,
        service: &Service<'_>,
        stores: &[&TypedQuery],
        reads: &[&TypedQuery],
    ) -> Vec<Skeleton> {
        let (settings, schema) = (self.settings(), self.schema(service));
        // `sqlc` copies the comment into its code, which shows of which types that code is.
        let types = format!(
            "-- {TYPES}{}",
            hash(format!("{settings}{schema}").as_bytes())
        );
        let mut out = vec![
            file("sqlc.yaml", "the settings of sqlc", settings),
            file(
                "sql/schema.sql",
                "the schema as sqlc reads it",
                format!("{SQL_HEADER}the tables as sqlc reads them. `rdra-ish export --kind sql` writes the schema of a database.\n{schema}"),
            ),
            file(
                "sql/queries/stores.sql",
                "the statements of the stores",
                format!(
                    "{SQL_HEADER}the statements of the stores.\n{types}\n{}",
                    statements(stores)
                ),
            ),
        ];
        if !reads.is_empty() {
            out.push(file(
                "sql/queries/reads.sql",
                "the statements of the declared reads",
                format!(
                    "{SQL_HEADER}the statements of the declared reads.\n{types}\n{}",
                    statements(reads)
                ),
            ));
        }
        out
    }

    fn settings(&self) -> String {
        let (engine, driver) = match self.dialect() {
            Dialect::Postgres => ("postgresql", "pgx/v5"),
            Dialect::Sqlite => ("sqlite", "database/sql"),
        };
        let mut out = format!(
            "# Generated by rdra-ish codegen (experimental): what `sqlc generate` makes {PACKAGE} from.\nversion: \"2\"\nsql:\n  - engine: {engine}\n    schema: sql/schema.sql\n    queries: sql/queries\n    gen:\n      go:\n        package: {PACKAGE}\n        out: {PACKAGE}\n        sql_package: {driver}\n        emit_exact_table_names: true\n        emit_pointers_for_null_types: true\n        omit_unused_structs: true\n        query_parameter_limit: 0\n"
        );
        let renamed: String = (self.names.renamed())
            .map(|(name, go)| format!("          {}: {go}\n", string_literal(name)))
            .collect();
        if !renamed.is_empty() {
            out.push_str(&format!("        rename:\n{renamed}"));
        }
        let mut overrides = String::new();
        for (entity, table) in &self.tables.tables {
            for f in self.go.domain.flat_row(entity).1 {
                let Some(ty) = self.setting(&f.ty) else {
                    continue;
                };
                let pointer = if f.nullable { ", pointer: true" } else { "" };
                let column = format!("{}.{}", pattern(&unquoted(&table.name)), pattern(&f.wire));
                overrides.push_str(&format!(
                    "          - column: {}\n            go_type: {ty}{pointer} }}\n",
                    string_literal(&column)
                ));
            }
        }
        if self.own.marks.is_some() && self.dialect() == Dialect::Postgres {
            overrides.push_str(
                "          - column: \"rdra_run_mark.step\"\n            go_type: { type: int64 }\n",
            );
        }
        if !overrides.is_empty() {
            out.push_str(&format!("        overrides:\n{overrides}"));
        }
        out
    }

    /// Each table with what changes a type in Go: whether a column holds nulls, and no length or
    /// scale.
    fn schema(&self, service: &Service<'_>) -> String {
        let mut all = self.tables.types.clone();
        for (entity, table) in &self.tables.tables {
            let (_, columns) = self.go.domain.flat_row(entity);
            let lines: Vec<String> = (columns.iter())
                .map(|f| {
                    let c = &table.columns[&f.wire];
                    let null = if f.nullable { "" } else { " NOT NULL" };
                    format!("  {} {}{null}", c.name, c.bare)
                })
                .collect();
            all.push(format!(
                "CREATE TABLE {} (\n{}\n)",
                table.name,
                lines.join(",\n")
            ));
        }
        all.extend(self.own.tables(self.go.domain, self.tables, service));
        all.iter().map(|s| format!("\n{s};\n")).collect()
    }

    /// The structs of [`PACKAGE`] that hold the value of a marked column.
    pub(super) fn redacted(&self, queries: &[&TypedQuery]) -> Option<Skeleton> {
        // The field, whether it is a pointer, and whether it is marked.
        let field = |name: &str, ty: &ValueType, nullable: bool| {
            let name = self.names.of(name).to_string();
            match ty {
                ValueType::Column { entity, column } => {
                    let (f, _) = self.column(entity, column);
                    (name, nullable && self.pointer(&f.ty), f.mark.is_some())
                }
                _ => (name, false, false),
            }
        };
        let mut structs: BTreeMap<String, Vec<(String, bool, bool)>> = BTreeMap::new();
        for q in queries {
            let given = |p: &QueryParam| field(&p.name, &p.ty, p.nullable);
            structs.insert(
                format!("{}Params", query_name(q)),
                q.params.iter().map(given).collect(),
            );
            if let Row::Named(name) = self.row(q) {
                let held = |r: &ResultColumn| field(&r.name, &r.ty, r.nullable);
                let name = name[PACKAGE.len() + 1..].to_string();
                structs.insert(name, q.result.iter().map(held).collect());
            }
        }
        structs.retain(|_, fields| fields.iter().any(|(_, _, marked)| *marked));
        if structs.is_empty() {
            return None;
        }
        let methods: String = (structs.iter())
            .map(|(name, fields)| redacted(name, fields))
            .collect();
        let shown = if methods.contains("shown(") {
            SHOWN
        } else {
            ""
        };
        let mut out = file(
            &format!("{PACKAGE}/redacted.go"),
            "how the rows print",
            format!("// Generated by rdra-ish codegen (experimental): what keeps marked columns out of logs.\n\npackage {PACKAGE}\n\nimport (\n\t\"fmt\"\n\t\"log/slog\"\n)\n{shown}{}", methods.trim_end()),
        );
        out.generated = true;
        Some(out)
    }
}

/// `Format` and `LogValue` of a struct whose fields are `(name, a pointer, marked)`.
fn redacted(ty: &str, fields: &[(String, bool, bool)]) -> String {
    let format: Vec<String> = (fields.iter())
        .map(|(name, _, marked)| format!("{name}:{}", if *marked { "[REDACTED]" } else { "%v" }))
        .collect();
    let values: String = (fields.iter())
        .filter(|(_, _, marked)| !marked)
        .map(|(name, pointer, _)| match pointer {
            true => format!(", shown(v.{name})"),
            false => format!(", v.{name}"),
        })
        .collect();
    format!(
        "\n// Format prints v with the values of its marked columns as [REDACTED].\nfunc (v {ty}) Format(f fmt.State, _ rune) {{\n\t_, _ = fmt.Fprintf(f, {}{values})\n}}\n\n// LogValue is what log/slog logs: the text Format prints.\nfunc (v {ty}) LogValue() slog.Value {{\n\treturn slog.StringValue(fmt.Sprint(v))\n}}\n",
        string_literal(&format!("{ty}{{{}}}", format.join(" ")))
    )
}

/// Prints a pointer as what it points at.
const SHOWN: &str = r#"
// shown returns what v points at, for printing.
func shown[T any](v *T) any {
	if v == nil {
		return nil
	}
	return *v
}
"#;

/// A name in a pattern of `sqlc`'s, in which `?` is any character.
fn pattern(name: &str) -> String {
    let one = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            c
        } else {
            '?'
        }
    };
    name.chars().map(one).collect()
}

fn statements(queries: &[&TypedQuery]) -> String {
    let each = queries.iter().map(|q| {
        let returns = match q.cardinality {
            Cardinality::One | Cardinality::Optional => "one",
            Cardinality::Many => "many",
            Cardinality::Exec => "exec",
            Cardinality::Written => "execrows",
        };
        format!(
            "\n-- name: {} :{returns}\n{};\n",
            query_name(q),
            laid_out(&q.sql)
        )
    });
    each.collect()
}

fn file(path: &str, about: &str, text: String) -> Skeleton {
    Skeleton {
        file: path.to_string(),
        subject: about.to_string(),
        about: about.to_string(),
        text: text.trim_end().to_string(),
        generated: true,
        values: false,
    }
}
