//! The stores over PostgreSQL or SQLite by `reylo` (`stores = "reylo"`): a file per statement,
//! which `stores.ts` imports with the types the development database gives it, and a `db` that is
//! complete as it is first written.

mod reads;

use std::collections::{BTreeMap, BTreeSet};

use super::super::super::ir::{Field, FieldType, Scalar};
use super::super::super::{camel, snake, string_literal, ts, type_ident, writes};
use super::super::{EntityStore, Service};
use super::database::{
    d_type, event_places, id_columns, padded, scalar_of, tables_of, title, ts_access, ts_list,
    ts_rows, without_values, DatabaseParts, TS_MUST, TS_WHOLE,
};
use super::sqlx::{laid_out, sql_file};
use super::statements::{run_statements, statements, Own, RunStatements, SeveralQuery, Statements};
use super::{d, d_val, row_reader, ts_store, Skeleton, TypeScript};
use crate::sql::{name_apart, Dialect, Source, StoreTables, TypedQuery, ValueType, Wire};

/// The file of a store's statement in `sql/`.
fn file_of(q: &TypedQuery) -> String {
    format!("queries/{}.sql", q.name)
}

fn query_file(file: &str, q: &TypedQuery) -> Skeleton {
    sql_file(file, &q.name, &format!("{};", laid_out(&q.sql)))
}

/// The statements that make the stores' own tables, which the development database has to have
/// before anything here loads: a file each, since `reylo` takes one statement in a file.
fn schema_files(own: &[String]) -> Vec<Skeleton> {
    let mut taken = BTreeSet::new();
    let files = own.iter().map(|statement| {
        // `CREATE TABLE IF NOT EXISTS rdra_event (..`, `CREATE SEQUENCE IF NOT EXISTS "Order_rdra_id"`.
        let named = statement.split(" EXISTS ").nth(1).unwrap_or(statement);
        let name = match named.strip_prefix('"') {
            Some(quoted) => quoted.trim_end_matches('"'),
            None => named.split(' ').next().unwrap_or(named),
        };
        let name: String = (snake(name).chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let name = std::iter::once(name.clone())
            .chain((2..).map(|n| format!("{name}_{n}")))
            .find(|name| !taken.contains(name))
            .expect("some number is free");
        taken.insert(name.clone());
        sql_file(
            &format!("schema/{name}.sql"),
            &format!("{name}, of the stores themselves"),
            &format!("{statement};"),
        )
    });
    files.collect()
}

/// The names under which a file imports its statements.
#[derive(Default)]
struct Imports {
    /// By the statement's own name.
    names: BTreeMap<String, String>,
    /// What the file has for something else.
    taken: BTreeSet<String>,
    /// What each name ends with.
    ending: &'static str,
    lines: String,
}

impl Imports {
    /// The name of `q`, whose statement is `file` of `sql/`.
    fn name(&mut self, q: &TypedQuery, file: &str) -> String {
        if let Some(name) = self.names.get(&q.name) {
            return name.clone();
        }
        // `order_by_a_1` and `order_by_a1` are one name in camel case.
        let mut name = ts::fn_name(&type_ident(&q.name)) + self.ending;
        while !self.taken.insert(name.clone()) {
            name.push('_');
        }
        self.names.insert(q.name.clone(), name.clone());
        self.lines
            .push_str(&format!("import {name} from \"./sql/{file}\";\n"));
        name
    }
}

/// How the stores and the reads are written over a database.
#[derive(Clone, Copy)]
struct Over {
    dialect: Dialect,
}

impl Over {
    /// The connection in a store.
    fn connection(self) -> &'static str {
        match self.dialect {
            Dialect::Postgres => "tx.connection",
            Dialect::Sqlite => "tx",
        }
    }

    fn driver(self) -> &'static str {
        match self.dialect {
            Dialect::Postgres => "import type { PoolClient } from \"pg\";\n",
            Dialect::Sqlite => "import type { DatabaseSync } from \"node:sqlite\";\n",
        }
    }

    /// `ran(..)` of an async function whose body is `body`, in a store.
    fn ran(self, body: &str) -> String {
        match self.dialect {
            Dialect::Postgres => format!("ran(async () => {body}, tx.failed)"),
            Dialect::Sqlite => format!("ran(async () => {body})"),
        }
    }
}

/// `await orderLoad.run(tx, { id })`.
fn awaited(name: &str, connection: &str, given: &str) -> String {
    let given = if given.is_empty() {
        String::new()
    } else {
        format!(", {given}")
    };
    format!("await {name}.run({connection}{given})")
}

/// `{ id, paid_at: row.paid_at }` of the parameters' names and values.
fn object(values: &[(String, String)]) -> String {
    let each: Vec<String> = (values.iter())
        .map(|(name, value)| {
            if name == value {
                name.clone()
            } else {
                format!("{}: {value}", ts::property(name))
            }
        })
        .collect();
    if each.is_empty() {
        String::new()
    } else {
        format!("{{ {} }}", each.join(", "))
    }
}

/// The column `name` of the row at `row`, which holds `f`: a value, where the database computes one
/// that is never null.
fn column_at(row: &str, name: &str, f: &Field) -> String {
    let at = ts_access(row, name);
    if f.derived.is_some() && !f.nullable {
        format!("present({at})")
    } else {
        at
    }
}

impl TypeScript<'_> {
    /// `stores.ts`, and the files of `sql/`.
    pub(super) fn reylo_stores(
        &self,
        service: &Service<'_>,
        tables: &StoreTables,
    ) -> (String, Vec<Skeleton>) {
        let domain = self.domain;
        let over = Over {
            dialect: tables.dialect,
        };
        let own = Own::new(domain, service, tables);
        let mut entities: Vec<(&EntityStore<'_>, Statements)> = (service.entities.iter())
            .map(|e| (e, statements(domain, tables, &own, e, Wire::Reylo)))
            .collect();
        let mut runs = run_statements(&own, tables.dialect, Wire::Reylo);
        name_apart(
            (entities.iter_mut())
                .flat_map(|(e, sql)| sql.queries_mut(e))
                .chain(runs.queries_mut(&own)),
        );

        let mut files = Vec::new();
        let mut imports = Imports::default();
        let (mut body, mut stores) = (String::new(), String::new());
        for (e, sql) in &entities {
            let mut store = ReyloStore {
                ts: self,
                over,
                e,
                imports: &mut imports,
            };
            body.push_str(&store.print(sql));
            stores.push_str(&format!(
                "  {}: {}(tx),\n",
                ts::property(&super::super::ts::member(&e.port.entity)),
                ts_store(Some(e))
            ));
            files.extend(sql.queries(e).iter().map(|q| query_file(&file_of(q), q)));
        }
        if domain.keeps_runs() {
            body.push_str(&self.reylo_runs(over, &own, &runs, &mut imports));
            stores.push_str("  runs: runStore(tx),\n");
            files.extend(
                runs.queries(&own)
                    .iter()
                    .map(|q| query_file(&file_of(q), q)),
            );
        }

        let lists = tables_of(domain, tables, service, &own);
        files.extend(schema_files(&lists.own));
        let mut out = match tables.dialect {
            Dialect::Postgres if domain.has_marks() => without_values(REYLO_POSTGRES_TX),
            Dialect::Postgres => REYLO_POSTGRES_TX.to_string(),
            Dialect::Sqlite => REYLO_SQLITE_TX.to_string(),
        }
        .replace("@Result", &d("Result"));
        out.push_str(REYLO_ROWS);
        out.push_str(&TS_MUST.replace("const must", "export const must"));
        out.push_str(REYLO_INSTANT);
        out.push_str(&TS_WHOLE.replace("const whole", "export const whole"));
        if tables.dialect == Dialect::Sqlite {
            out.push_str(REYLO_UTC);
        }
        out.push_str(&ts_list(
            "Creates the stores' own tables where they are not there: run it beside the schema.",
            "storeTables",
            &lists.own,
        ));
        if service.port.harness {
            out.push_str(&ts_list(
                "Creates the tables of the tests, which have no rule but the primary key.",
                "testTables",
                &lists.test,
            ));
            out.push_str(&ts_list(
                "Empties the tables of the tests.",
                "emptyTestTables",
                &lists.empty,
            ));
        }
        if body.contains("present(") {
            out.push_str(REYLO_PRESENT);
        }
        out.push_str(&body);
        out.push_str(&format!(
            "\n/** The stores of one transaction. */\nexport const stores = (tx: Tx): {}<DbError> => ({{\n{stores}}});\n",
            self.name("Stores")
        ));
        let text = self.generated_over(
            &format!(
                "Generated by rdra-ish codegen (experimental): the stores, over {} by reylo.",
                title(tables.dialect)
            ),
            &format!("{}{}", over.driver(), imports.lines),
            &out,
        );
        (text, files)
    }

    /// The type of what a statement finds, and the function that makes the row `row` of its first
    /// `taken` columns.
    fn reylo_mapper(
        &self,
        over: Over,
        names: (&str, &str),
        about: &str,
        row: &str,
        columns: &[Field],
        taken: usize,
    ) -> String {
        let (found, read) = names;
        let held: String = (columns.iter())
            .map(|f| format!("  {}: {};\n", ts::property(&f.wire), self.held(over, f)))
            .collect();
        let values: String = (columns[..taken].iter())
            .map(|f| {
                let at = column_at("row", &f.wire, f);
                let value = self.reylo_value(over, &at, &f.ty, f.nullable);
                format!("  {}: {value},\n", ts::property(&f.wire))
            })
            .collect();
        format!(
            "\n/** {about} as the database gives it. */\nexport type {found} = Readonly<{{\n{held}}}>;\n\nexport const {read} = (row: {found}): {row} => ({{\n{values}}});\n"
        )
    }

    /// The type of the generated code for the value of a column, out of its wrapper.
    fn bare(&self, f: &Field) -> String {
        d_type(&ts::field_type(&f.ty))
    }

    /// The type `reylo` gives a column.
    fn held(&self, over: Over, f: &Field) -> String {
        let scalar = scalar_of(self.domain, &f.ty);
        let ty = match scalar {
            // As PostgreSQL gives a `BIGINT`.
            Scalar::Int if over.dialect == Dialect::Postgres => "bigint",
            Scalar::Int => "number",
            Scalar::Bool => "boolean",
            _ => "string",
        };
        // The text of an amount is null for a null, which `reylo` sees no column rule out, and a
        // table made with rdra-ish 6.0 or earlier has no `NOT NULL` on a column it computes.
        let text =
            over.dialect == Dialect::Sqlite && matches!(scalar, Scalar::Money | Scalar::Decimal);
        ts::or_null(ty.to_string(), f.nullable || text || f.derived.is_some())
    }

    /// The value the database gave at `at` as the generated code's.
    fn reylo_value(&self, over: Over, at: &str, ty: &FieldType, nullable: bool) -> String {
        let value = self.reylo_echo(over, at, ty, nullable);
        match scalar_of(self.domain, ty) {
            Scalar::DateTime => {
                value.replace(&format!("parse({at})"), &format!("parse(instant({at}))"))
            }
            _ => value,
        }
    }

    /// [`Self::reylo_value`] with the text of the database, which a statement that takes the value
    /// back compares with the others.
    fn reylo_echo(&self, over: Over, at: &str, ty: &FieldType, nullable: bool) -> String {
        let int = scalar_of(self.domain, ty) == Scalar::Int && over.dialect == Dialect::Postgres;
        let whole = if int {
            format!("whole({at})")
        } else {
            at.to_string()
        };
        if matches!(
            ty,
            FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String)
        ) {
            return if int && nullable {
                format!("{at} === null ? null : {whole}")
            } else {
                whole
            };
        }
        let parsed = format!("must({}.parse({whole}))", d_val(&ts::field_type(ty)));
        if nullable {
            format!("{at} === null ? null : {parsed}")
        } else {
            parsed
        }
    }

    /// The value of the generated code at `at` as the statement takes it: `text` where it takes a
    /// text, whatever the column holds.
    fn reylo_given(
        &self,
        over: Over,
        at: &str,
        ty: &FieldType,
        nullable: bool,
        text: bool,
    ) -> String {
        match scalar_of(self.domain, ty) {
            Scalar::Int | Scalar::Bool if text => format!("String({at})"),
            // The statement takes a number, to say that it may be null.
            Scalar::Bool if over.dialect == Dialect::Sqlite && nullable => {
                format!("{at} === null ? null : Number({at})")
            }
            // SQLite holds a time as text, and compares the texts.
            Scalar::DateTime if over.dialect == Dialect::Sqlite && nullable => {
                format!("{at} === null ? null : utc({at})")
            }
            Scalar::DateTime if over.dialect == Dialect::Sqlite => format!("utc({at})"),
            _ => at.to_string(),
        }
    }

    /// The columns `id_1`, .. of the stores' own tables for the id at `at`.
    fn reylo_id(&self, over: Over, at: &str, ty: &str) -> Vec<String> {
        (id_columns(self.domain, ty).iter())
            .map(|(ty, part)| {
                let at = part.map_or(at.to_string(), |f| ts_access(at, &f.wire));
                self.reylo_given(over, &at, ty, false, true)
            })
            .collect()
    }

    /// The id in the columns from `id_<at>`.
    fn reylo_id_value(&self, at: usize, ty: &str) -> String {
        let columns = id_columns(self.domain, ty);
        let values = columns.iter().enumerate().map(|(i, (ty, part))| {
            let text = format!("row.id_{}", at + i);
            let text = match scalar_of(self.domain, ty) {
                Scalar::Int => format!("Number({text})"),
                Scalar::Bool => format!("{text} === \"true\""),
                Scalar::DateTime => format!("instant({text})"),
                _ => text,
            };
            let value = match ty {
                FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String) => text,
                _ => format!("must({}.parse({text}))", d_val(&ts::field_type(ty))),
            };
            part.map_or(value.clone(), |f| {
                format!("{}: {value}", ts::property(&f.wire))
            })
        });
        let values: Vec<String> = values.collect();
        if columns[0].1.is_some() {
            format!("{{ {} }}", values.join(", "))
        } else {
            values.join("")
        }
    }

    fn reylo_runs(
        &self,
        over: Over,
        own: &Own,
        sql: &RunStatements,
        imports: &mut Imports,
    ) -> String {
        let connection = over.connection();
        let (mut out, mut members) = (String::new(), String::new());
        let ids = |cells: Vec<String>, width: usize| -> String {
            (padded(cells, width, "\"\"").iter().enumerate())
                .map(|(i, c)| format!(", id_{}: {c}", i + 1))
                .collect()
        };
        let held = |n: usize| -> String { (1..=n).map(|i| format!("; id_{i}: string")).collect() };
        let mut call =
            |q: &TypedQuery, given: &str| awaited(&imports.name(q, &file_of(q)), connection, given);
        if let Some(width) = own.marks {
            let ty = d(&writes::name(self.domain, "RunMark"));
            let marks = writes::model(self.domain).marks;
            let place: String = (marks.iter())
                .map(|m| {
                    format!(
                        "  if (mark.usecase === {0} && mark.entity === {1}) {{\n    return {{ usecase: {0}, entity: {1}{2} }};\n  }}\n",
                        string_literal(m.usecase),
                        string_literal(m.entity),
                        ids(self.reylo_id(over, "mark.id", m.id_ty), width)
                    )
                })
                .collect();
            let of: String = (marks.iter())
                .map(|m| {
                    let (usecase, entity) =
                        (string_literal(m.usecase), string_literal(m.entity));
                    format!(
                        "  if (row.usecase === {usecase} && row.entity === {entity}) {{\n    return {{ usecase: {usecase}, entity: {entity}, id: {}, step: row.step }};\n  }}\n",
                        self.reylo_id_value(1, m.id_ty)
                    )
                })
                .collect();
            let held = format!("usecase: string; entity: string{}", held(width));
            out.push_str(&format!(
                "\n/** The use case, the entity and the id of a mark. */\nconst placeOf = (mark: {ty}): Readonly<{{ {held} }}> => {{\n{place}  throw new Error(\"a run mark of no use case and entity of the model\");\n}};\n\nconst runMarkOf = (row: Readonly<{{ {held}; step: number }}>): {ty} => {{\n{of}  throw new Error(`rdra_run_mark has a mark of ${{row.usecase}} on ${{row.entity}}, which the model has not`);\n}};\n"
            ));
            let write = over.ran(&format!(
                "{{\n    const place = placeOf(mark);\n    const [found] = rows({});\n    if ((found?.step ?? null) !== from) {{\n      return false;\n    }}\n    {};\n    if (kind !== \"delete\") {{\n      {};\n    }}\n    return true;\n  }}",
                call(&sql.step, "place"),
                call(&sql.unmark, "place"),
                call(&sql.mark, "{ ...place, step: mark.step }"),
            ));
            let marks = over.ran(&format!("rows({}).map(runMarkOf)", call(&sql.marks, "")));
            members.push_str(&format!(
                "  writeMark: ({{ kind, mark, from }}) => {write},\n  marks: () => {marks},\n"
            ));
        }
        if let Some(width) = own.events {
            let ty = d(&writes::name(self.domain, "RaisedEvent"));
            let (mut to, mut of) = (String::new(), String::new());
            for e in &self.domain.events {
                let kind = string_literal(&e.name);
                let cells = (e.fields.iter())
                    .flat_map(|f| self.reylo_id(over, &ts_access("event", &f.name), &f.id_ty))
                    .collect();
                to.push_str(&format!(
                    "    case {kind}:\n      return {{ event: {kind}{} }};\n",
                    ids(cells, width)
                ));
                let fields: String = (event_places(self.domain, e).into_iter())
                    .map(|(at, name, ty)| {
                        format!(", {}: {}", ts::property(name), self.reylo_id_value(at, ty))
                    })
                    .collect();
                of.push_str(&format!(
                    "    case {kind}:\n      return {{ kind: {kind}{fields} }};\n"
                ));
            }
            let held = format!("event: string{}", held(width));
            out.push_str(&format!(
                "\n/** The name and the ids of an event. */\nconst textsOf = (event: {ty}): Readonly<{{ {held} }}> => {{\n  switch (event.kind) {{\n{to}  }}\n}};\n\nconst eventOf = (row: Readonly<{{ {held} }}>): {ty} => {{\n  switch (row.event) {{\n{of}    default:\n      throw new Error(`rdra_event has the event ${{row.event}}, which the model has not`);\n  }}\n}};\n"
            ));
            let record = over.ran(&format!(
                "{{\n    {};\n  }}",
                call(&sql.record, "textsOf(event)")
            ));
            let has = over.ran(&format!("wrote({})", call(&sql.has, "textsOf(event)")));
            let events = over.ran(&format!("rows({}).map(eventOf)", call(&sql.events, "")));
            members.push_str(&format!(
                "  recordEvent: (event) => {record},\n  hasEvent: (event) => {has},\n  events: () => {events},\n"
            ));
        }
        out.push_str(&format!(
            "\nconst runStore = (tx: Tx): {}<DbError> => ({{\n{members}}});\n",
            self.name("RunStore")
        ));
        out
    }

    pub(super) fn reylo_database(&self, dialect: Dialect, harness: bool, about: &str) -> String {
        let db = self.name("Db");
        let parts = match dialect {
            Dialect::Postgres => DatabaseParts {
                tx: "      const tx: Tx = { connection: client, failed: (error) => void (failed ??= { error }) };\n",
                given: "tx",
                opened: format!("{db}<DbError> & Readonly<{{ reader: Pool }}>"),
                reader: " & Readonly<{ reader: Pool }>",
                about: READER,
                end: "  return { ...over(pool), reader: pool };\n",
            },
            Dialect::Sqlite => DatabaseParts {
                tx: "",
                given: "connection",
                opened: format!("{db}<DbError> & Readonly<{{ reader: DatabaseSync }}>"),
                reader: " & Readonly<{ reader: DatabaseSync }>",
                about: READER,
                end: SQLITE_READER,
            },
        };
        self.database_of(dialect, &parts, harness, about)
    }
}

/// Prints the store of one entity.
struct ReyloStore<'a> {
    ts: &'a TypeScript<'a>,
    over: Over,
    e: &'a EntityStore<'a>,
    imports: &'a mut Imports,
}

/// The type of a row a statement finds, and the function that reads one.
fn mapper_names(ty: &str) -> (String, String) {
    let found = format!("{}Found", ty.strip_suffix("Row").unwrap_or(ty));
    (found, row_reader(ty, camel, "Of"))
}

impl ReyloStore<'_> {
    /// The statement run with the values of its parameters. `undone` takes the key and the state
    /// from the row, where the store has no `id`.
    fn call(&mut self, q: &TypedQuery, found_by: Option<&Field>, undone: bool) -> String {
        let (domain, columns) = (self.ts.domain, &self.e.port.columns);
        let ids = id_columns(domain, &self.e.port.key.ty);
        let values: Vec<(String, String)> = (q.params.iter())
            .map(|p| {
                let text = p.ty == ValueType::Text;
                let given = |at: &str, ty: &FieldType, nullable: bool| {
                    self.ts.reylo_given(self.over, at, ty, nullable, text)
                };
                let value = match p.source {
                    Source::Column(i) => {
                        let f = &columns[i];
                        given(&ts_access("row", &f.wire), &f.ty, f.nullable)
                    }
                    Source::Key(i) if undone => {
                        let f = &self.e.port.key.parts[i];
                        given(&ts_access("row", &f.wire), &f.ty, false)
                    }
                    Source::Key(i) => {
                        let (ty, part) = &ids[i];
                        let at = part.map_or("id".to_string(), |f| ts_access("id", &f.wire));
                        given(&at, ty, false)
                    }
                    Source::Value => {
                        given("value", &found_by.expect("a finder's column").ty, false)
                    }
                    Source::From if undone => {
                        let sum = self.e.sum.expect("an entity with states");
                        ts_access("row", &sum.tag.wire)
                    }
                    Source::From => "from".to_string(),
                    Source::Argument | Source::Cursor(_) => {
                        unreachable!("a store has every value of its statements")
                    }
                };
                (p.name.clone(), value)
            })
            .collect();
        let name = self.imports.name(q, &file_of(q));
        awaited(&name, self.over.connection(), &object(&values))
    }

    fn print(&mut self, sql: &Statements) -> String {
        let (e, over) = (self.e, self.over);
        let domain = self.ts.domain;
        let (found, read) = mapper_names(&e.port.ty);
        let mut out = self.ts.reylo_mapper(
            over,
            (&found, &read),
            &format!("A row of `{}`", e.port.entity),
            &d(&e.port.ty),
            &e.port.columns,
            e.port.columns.len(),
        );
        out.push_str(&format!(
            "\nconst {} = (tx: Tx): {}<DbError> => ({{\n",
            ts_store(Some(e)),
            d(&super::super::ts::store_name(domain, e))
        ));
        let mut member = |name: &str, params: &str, body: &str| {
            out.push_str(&format!("  {name}: ({params}) => {},\n", over.ran(body)));
        };
        let first = |call: String| format!("rows({call}).map({read})[0] ?? null");
        member("load", "id", &first(self.call(&sql.load, None, false)));
        if let Some(q) = &sql.read {
            member("read", "id", &first(self.call(q, None, false)));
        }
        if let Some(q) = &sql.hold {
            let hold = self.call(q, None, false);
            member("hold", "id", &format!("{{\n    {hold};\n  }}"));
        }
        // Two finders may lock the table, by one statement.
        let locks = e.whole || e.finders.iter().any(|f| e.guarded.contains(&f.wire));
        let lock = (sql.lock.as_ref().filter(|_| locks)).map(|q| self.call(q, None, false));
        let every = |call: String, locks: bool| {
            let found = format!("rows({call}).map({read})");
            match lock.as_ref().filter(|_| locks) {
                None => found,
                Some(lock) => format!("{{\n    {lock};\n    return {found};\n  }}"),
            }
        };
        for (f, q) in e.finders.iter().zip(&sql.finders) {
            let name = super::super::ts::finder(&f.wire);
            let call = self.call(q, Some(f), false);
            member(&name, "value", &every(call, e.guarded.contains(&f.wire)));
        }
        let all = self.call(&sql.all, None, false);
        member("all", "", &every(all, e.whole));
        let insert = self.call(&sql.insert, None, false);
        let inserted = match &sql.reused {
            None => format!("wrote({insert})"),
            Some(q) => {
                let reused = self.call(q, None, false);
                let undo = self.call(&sql.delete, None, true);
                format!(
                    "{{\n    if (!wrote({insert})) {{\n      return false;\n    }}\n    if (wrote({reused})) {{\n      // The id is a deleted row's, which no other row takes.\n      {undo};\n      return false;\n    }}\n    return true;\n  }}"
                )
            }
        };
        member("insert", "row", &inserted);
        if e.numbers {
            let next = self.call(&sql.next_id, None, false);
            let id = d_val(&ts::field_type(&FieldType::Id(e.port.key.ty.clone())));
            let at = ts_access("next?", &sql.next_id.result[0].name);
            let int =
                scalar_of(self.ts.domain, &FieldType::Id(e.port.key.ty.clone())) == Scalar::Int;
            let at = if int && over.dialect == Dialect::Postgres {
                format!("whole({at})")
            } else {
                at
            };
            member(
                "nextId",
                "",
                &format!("{{\n    const [next] = rows({next});\n    return must({id}.parse({at}));\n  }}"),
            );
        }
        let from = if e.sum.is_some() { ", from" } else { "" };
        if e.update {
            let update = self.call(&sql.update, None, false);
            member("update", &format!("row{from}"), &format!("wrote({update})"));
        }
        if e.delete {
            let delete = self.call(&sql.delete, None, false);
            let deleted = match &sql.bury {
                None => format!("wrote({delete})"),
                Some(bury) => {
                    let bury = self.call(bury, None, false);
                    format!(
                        "{{\n    const deleted = wrote({delete});\n    if (deleted) {{\n      {bury};\n    }}\n    return deleted;\n  }}"
                    )
                }
            };
            member("delete", &format!("id{from}"), &deleted);
        }
        let many = &sql.several;
        for (name, q) in [("loadMany", &many.load), ("readMany", &many.read)] {
            if let Some(q) = q {
                let found = self.several(q, "ids");
                member(name, "ids", &format!("rows({found}).map({read})"));
            }
        }
        if let Some(q) = &many.insert {
            let all = format!("rows({}).length === all.length", self.several(q, "all"));
            let inserted = match &many.reused {
                None => all,
                // The call rolls back what it stored when it answers false.
                Some(reused) => format!("{all} && !wrote({})", self.several(reused, "all")),
            };
            member("insertMany", "all", &inserted);
        }
        if let Some(q) = &many.next_ids {
            let count = [(q.params[0].name.clone(), "String(count)".to_string())];
            let name = self.imports.name(q, &file_of(q));
            let next = awaited(&name, over.connection(), &object(&count));
            let ty = FieldType::Id(e.port.key.ty.clone());
            let id = d_val(&ts::field_type(&ty));
            let at = ts_access("next", &q.result[0].name);
            let at = match scalar_of(domain, &ty) {
                Scalar::Int => format!("whole({at})"),
                _ => at,
            };
            member(
                "nextIds",
                "count",
                &format!("rows({next}).map((next) => must({id}.parse({at})))"),
            );
        }
        if let Some(q) = &many.update {
            let all = self.several(q, "changes");
            member(
                "updateMany",
                "changes",
                &format!("rows({all}).length === changes.length"),
            );
        }
        for (f, q) in e.lookups.iter().zip(&many.lookups) {
            let name = format!("{}Many", super::super::ts::finder(&f.wire));
            let call = self.several(q, "values");
            member(&name, "values", &every(call, e.guarded.contains(&f.wire)));
        }
        if let Some(q) = &many.hold {
            let hold = self.several(q, "ids");
            member("holdMany", "ids", &format!("{{\n    {hold};\n  }}"));
        }
        out.push_str("});\n");
        out
    }

    /// The statement on several rows run with those of the list `all`.
    fn several(&mut self, q: &SeveralQuery, all: &str) -> String {
        let rows = ts_rows(self.ts.domain, self.e, q, all);
        let name = self.imports.name(&q.query, &file_of(&q.query));
        let given = [(q.query.params[0].name.clone(), rows)];
        awaited(&name, self.over.connection(), &object(&given))
    }
}

const READER: &str = "\n * The reads of `reads.ts` run on its `reader`.";

const SQLITE_READER: &str = r#"  // On the connection of the transactions, a read would see what one has not committed.
  // A database in memory has no other.
  const reader = path === ":memory:" ? connection : new DatabaseSync(path, { readOnly: true });
  reader.exec("PRAGMA busy_timeout = 5000");
  return { ...over(connection), reader };
"#;

const REYLO_POSTGRES_TX: &str = r#"/** What the database fails with: what its library throws. */
export type DbError = unknown;

/** A transaction: its connection, and what is told of each failure on it. */
export type Tx = Readonly<{ connection: PoolClient; failed: (error: DbError) => void }>;

/** What `body` returns, or what it throws, which `failed` is told. */
export const ran = async <T>(body: () => Promise<T>, failed?: (error: DbError) => void): Promise<@Result<T, DbError>> => {
  try {
    return { ok: true, value: await body() };
  } catch (error) {
    failed?.(error);
    return { ok: false, error };
  }
};
"#;

const REYLO_SQLITE_TX: &str = r#"/** What the database fails with: what its library throws. */
export type DbError = unknown;

/** A transaction: the connection it runs on. */
export type Tx = DatabaseSync;

/** What `body` returns, or what it throws. */
export const ran = async <T>(body: () => Promise<T>): Promise<@Result<T, DbError>> => {
  try {
    return { ok: true, value: await body() };
  } catch (error) {
    return { ok: false, error };
  }
};
"#;

const REYLO_ROWS: &str = r#"
/** The rows of a statement, which returns one or null where a key of the development database allows no more. */
export const rows = <Row extends object>(found: Row[] | Row | null): readonly Row[] =>
  found === null ? [] : Array.isArray(found) ? found : [found];

/** Whether the statement wrote or found a row. */
const wrote = (found: object | null): boolean => found !== null && rows(found).length > 0;
"#;

const REYLO_INSTANT: &str = r#"
/** A time as the database gives it, without the zeros its fraction of a second ends with. */
export const instant = (at: string): string => at.replace(/(?:(\.\d*[1-9])|\.)0+Z$/, "$1Z");
"#;

pub(super) const REYLO_PRESENT: &str = r#"
/** The value of a column that the database computes, and never as a null. */
const present = <T>(value: T | null): T => {
  if (value === null) {
    throw new Error("a computed column is null, which the model rules out");
  }
  return value;
};
"#;

const REYLO_UTC: &str = r#"
/**
 * A time as a text column holds it, so that the texts sort as the times do: in UTC, with six
 * digits of the second's fraction.
 */
export const utc = (at: string): string => {
  const [, time = "", fraction = "", zone = ""] = /^(.*?)(?:\.(\d+))?(Z|[+-]\d\d:\d\d)$/i.exec(at) ?? [];
  // The digits past the sixth round it, as PostgreSQL does.
  const micros = Number(fraction.padEnd(6, "0").slice(0, 6)) + (fraction.charAt(6) >= "5" ? 1 : 0);
  const seconds = new Date(Date.parse(`${time}${zone}`) + (micros === 1000000 ? 1000 : 0)).toISOString();
  return `${seconds.slice(0, -5)}.${String(micros % 1000000).padStart(6, "0")}Z`;
};
"#;
