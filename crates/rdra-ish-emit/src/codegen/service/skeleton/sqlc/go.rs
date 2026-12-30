//! `stores.go` and `db.go` of `stores = "sqlc"`.

use std::collections::BTreeSet;

use super::super::super::super::ir::{Field, FieldType, Scalar};
use super::super::super::super::{go, string_literal, type_ident, writes};
use super::super::super::go as service_go;
use super::super::super::{EntityStore, Service};
use super::super::database::{
    event_places, go_list, go_rows, tables_from, tables_of, title, GO_CELLS, GO_ROWS,
};
use super::super::memory::method;
use super::super::statements::{RunStatements, SeveralQuery, Statements};
use super::super::{d, go_store, header, resolve, row_reader};
use super::{id_columns, query_name, scalar_of, Kind, Row, Sqlc, PACKAGE};
use crate::sql::{Dialect, Source, StoreColumn, TypedQuery};

/// How a value goes to the database.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum To {
    /// Into the column.
    Column,
    /// Compared to the column.
    Bound,
    /// Compared to the column, as another row of it was read.
    Cursor,
}

/// The number of digits, as the helpers take it.
fn digits(c: &StoreColumn) -> String {
    c.scale.map_or("-1".to_string(), |s| s.to_string())
}

/// `<name>OrNil`, for a value that may be null.
fn or_nil(name: &str, nullable: bool) -> String {
    format!("{name}{}", if nullable { "OrNil" } else { "" })
}

/// A Go composite literal, on one line where it is short.
pub(super) fn literal(ty: &str, fields: &[(String, String)], indent: &str) -> String {
    let line: Vec<String> = fields.iter().map(|(n, v)| format!("{n}: {v}")).collect();
    let line = line.join(", ");
    if fields.len() < 2 || line.len() + ty.len() <= 60 {
        return format!("{ty}{{{line}}}");
    }
    let width = fields.iter().map(|(n, _)| n.chars().count() + 1).max();
    let width = width.unwrap_or(0);
    let lines: String = (fields.iter())
        .map(|(n, v)| format!("{indent}\t{:width$} {v},\n", format!("{n}:")))
        .collect();
    format!("{ty}{{\n{lines}{indent}}}")
}

/// `line` with nothing in its string literals.
fn without_strings(line: &str) -> String {
    let (mut out, mut quote, mut escaped) = (String::new(), None, false);
    for c in line.chars() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => continue,
            None if matches!(c, '"' | '`') => quote = Some(c),
            None => {}
        }
        if quote.is_none() || quote == Some(c) {
            out.push(c);
        }
    }
    out
}

/// Whether the expression can fail, which it then says in `err`.
pub(super) fn fails(text: &str) -> bool {
    text.contains("(&err, ")
}

impl Sqlc<'_> {
    /// The value at `at`, which `sqlc` read from the column, as one of the generated code.
    /// `as_held`: for the statement of the next page, so a value that other code wrote with more
    /// digits or another offset stays the same place in SQLite's sort.
    pub(super) fn read(&self, at: &str, f: &Field, c: &StoreColumn, as_held: bool) -> String {
        let as_held = as_held && self.dialect() == Dialect::Sqlite;
        let ty = d(&go::field_type(&f.ty));
        let parse = || {
            let parsed = or_nil("parsed", f.nullable);
            format!(
                "{parsed}(&err, {}, {at})",
                d(&format!("Parse{}", go::field_type(&f.ty)))
            )
        };
        let typed = |name: &str, more: &str, at: &str| {
            format!("{}[{ty}](&err, {at}{more})", or_nil(name, f.nullable))
        };
        match (self.kind(&f.ty), self.dialect()) {
            (Kind::Plain, _) => at.to_string(),
            (Kind::Amount, _) if as_held => typed("amount", ", -1", at),
            (Kind::Amount, _) => typed("amount", &format!(", {}", digits(c)), at),
            (Kind::Date, Dialect::Postgres) => typed("day", "", at),
            (Kind::DateTime, Dialect::Postgres) if c.bare == "TIMESTAMP" => {
                typed("instant", "", &format!("pgtype.Timestamptz({at})"))
            }
            (Kind::DateTime, _) if !as_held => typed("instant", "", at),
            (Kind::Set | Kind::Date | Kind::DateTime, _) => parse(),
        }
    }

    /// The value at `at` of the generated code, `nullable` or not, as `sqlc` takes it for the column
    /// `f`.
    pub(super) fn write(
        &self,
        at: &str,
        f: &Field,
        nullable: bool,
        c: &StoreColumn,
        to: To,
    ) -> String {
        // `sqlc` lets every value that goes to a column that holds nulls be one.
        if f.nullable && !nullable && self.pointer(&f.ty) {
            return self.write(&format!("&{at}"), f, true, c, to);
        }
        let pg = |name: &str| {
            let at = if nullable { "" } else { "&" }.to_string() + at;
            format!("{name}(&err, {at})")
        };
        match (self.kind(&f.ty), self.dialect()) {
            (Kind::Plain | Kind::Set, _) => at.to_string(),
            (Kind::Amount, Dialect::Postgres) => pg("numeric"),
            (Kind::Date, Dialect::Postgres) => pg("date"),
            (Kind::DateTime, Dialect::Postgres) if c.bare == "TIMESTAMP" => {
                format!("pgtype.Timestamp({})", pg("timestamptz"))
            }
            (Kind::DateTime, Dialect::Postgres) => pg("timestamptz"),
            // PostgreSQL rounds what it stores, and SQLite does not.
            (Kind::Amount, Dialect::Sqlite) if to == To::Column && c.scale.is_some() => {
                let amount = or_nil("amount", nullable);
                format!("{amount}[string](&err, {at}, {})", digits(c))
            }
            (Kind::Amount, Dialect::Sqlite) if nullable => format!("(*string)({at})"),
            (Kind::Amount, Dialect::Sqlite) => format!("string({at})"),
            // SQLite compares the texts.
            (Kind::DateTime, Dialect::Sqlite) if to != To::Cursor => {
                format!("{}(&err, {at})", or_nil("utc", nullable))
            }
            (Kind::Date | Kind::DateTime, _) => at.to_string(),
        }
    }

    /// The call of the statement on `on`: what comes before it, and the call. `none` is what the
    /// function returns before an error.
    pub(super) fn call(
        &self,
        on: &str,
        q: &TypedQuery,
        values: &[String],
        none: &str,
        indent: &str,
    ) -> (String, String) {
        let name = query_name(q);
        if values.is_empty() {
            return (String::new(), format!("{on}.{name}(ctx)"));
        }
        let fields: Vec<(String, String)> = (q.params.iter().zip(values))
            .map(|(p, v)| (self.names.of(&p.name).to_string(), v.clone()))
            .collect();
        let params = literal(&format!("{PACKAGE}.{name}Params"), &fields, indent);
        if !values.iter().any(|v| fails(v)) {
            return (String::new(), format!("{on}.{name}(ctx, {params})"));
        }
        (
            format!("{indent}var err error\n{indent}params := {params}\n{indent}if err != nil {{\n{indent}\treturn {none}err\n{indent}}}\n"),
            format!("{on}.{name}(ctx, params)"),
        )
    }

    /// The type `sqlc` has a column in.
    pub(super) fn held(&self, f: &Field, c: &StoreColumn) -> String {
        match (self.dialect(), self.kind(&f.ty)) {
            (Dialect::Postgres, Kind::Amount) => "pgtype.Numeric".to_string(),
            (Dialect::Sqlite, Kind::Amount) if f.nullable => "*string".to_string(),
            (Dialect::Sqlite, Kind::Amount) => "string".to_string(),
            (Dialect::Postgres, Kind::Date) => "pgtype.Date".to_string(),
            (Dialect::Postgres, Kind::DateTime) if c.bare == "TIMESTAMP" => {
                "pgtype.Timestamp".to_string()
            }
            (Dialect::Postgres, Kind::DateTime) => "pgtype.Timestamptz".to_string(),
            _ => {
                let ty = d_type(&go::field_type(&f.ty));
                if f.nullable {
                    format!("*{ty}")
                } else {
                    ty
                }
            }
        }
    }

    /// The function that makes the type `to` of a row of `q`, whose first columns are `fields`,
    /// each with its name in `to`.
    pub(super) fn mapper(
        &self,
        name: &str,
        q: &TypedQuery,
        to: &str,
        fields: &[(String, Field, &StoreColumn)],
    ) -> String {
        let row = self.row(q);
        let from = match (&row, &fields[0].1) {
            (Row::Named(name), _) => name.clone(),
            (Row::Bare, f) => self.held(f, fields[0].2),
        };
        let values: Vec<(String, String)> = (fields.iter().zip(&q.result))
            .map(|((name, f, c), r)| {
                let at = match row {
                    Row::Bare => "row".to_string(),
                    Row::Named(_) => format!("row.{}", self.names.of(&r.name)),
                };
                (name.clone(), self.read(&at, f, c, false))
            })
            .collect();
        let made = literal(to, &values, "\t");
        let body = if values.iter().any(|(_, v)| fails(v)) {
            format!("\tvar err error\n\tout := {made}\n\treturn out, err\n")
        } else {
            format!("\treturn {made}, nil\n")
        };
        format!("\nfunc {name}(row {from}) ({to}, error) {{\n{body}}}\n")
    }

    /// The columns of an entity's row, for [`Self::mapper`].
    pub(super) fn whole(&self, entity: &str) -> Vec<(String, Field, &StoreColumn)> {
        (self.go.domain.flat_row(entity).1.iter())
            .map(|f| {
                let (_, c) = self.column(entity, &f.wire);
                (f.pascal.clone(), f.clone(), c)
            })
            .collect()
    }

    /// `stores.go`. `reads`: `reads.go`, which has the helpers from here.
    pub(in super::super) fn stores(
        &self,
        service: &Service<'_>,
        stores: &[(&EntityStore<'_>, Statements)],
        runs: &RunStatements,
        reads: &str,
    ) -> String {
        let domain = self.go.domain;
        let cx = service_go::cx(domain).expect("a skeleton is of a service");
        let lists = tables_of(domain, self.tables, service, &self.own);
        let mut out = go_list(
            "creates the stores' own tables where they are not there: run it beside the schema.",
            "StoreTables",
            &lists.own,
        );
        if service.port.harness {
            out.push_str(&go_list(
                "creates the tables of the tests, which have no rule but the primary key.",
                "testTables",
                &lists.test,
            ));
            out.push_str(&go_list(
                "empties the tables of the tests.",
                "emptyTestTables",
                &lists.empty,
            ));
        }
        out.push_str(&format!(
            "\n// txStores holds the stores of one transaction.\ntype txStores struct{{ q *{PACKAGE}.Queries }}\n"
        ));
        for e in &service.entities {
            out.push_str(&format!(
                "\nfunc (s txStores) {}() {} {{\n\treturn {}{{s.q}}\n}}\n",
                service_go::member(&e.port.entity),
                d(&cx.store_name(e)),
                go_store(Some(e))
            ));
        }
        if domain.keeps_runs() {
            out.push_str(&format!(
                "\nfunc (s txStores) Runs() {} {{\n\treturn runStore{{s.q}}\n}}\n",
                self.go.name("RunStore")
            ));
        }
        for (e, sql) in stores {
            let (ty, read) = (go_store(Some(e)), reader(&e.port.ty));
            let row = d(&e.port.ty);
            out.push_str(&self.mapper(&read, &sql.all, &row, &self.whole(&e.port.entity)));
            out.push_str(&format!(
                "\n// {ty} reads and writes the {} rows by q.\ntype {ty} struct{{ q *{PACKAGE}.Queries }}\n",
                e.port.entity
            ));
            let bodies = self.store(e, sql, &read);
            let mut members = cx.store_members(e);
            if self.dialect() == Dialect::Postgres {
                // SQLite has no lock of a row and no round trip to save, so its stores leave
                // these out.
                members.extend(cx.locking_members(e));
                members.extend(cx.several_members(e));
            }
            assert_eq!(members.len(), bodies.len(), "a body per member of {ty}");
            let methods = members.iter().zip(&bodies);
            out.extend(methods.map(|(m, body)| method(&ty, m, body)));
        }
        if domain.keeps_runs() {
            let (helpers, bodies) = self.runs(service, runs);
            out.push_str(&helpers);
            out.push_str(&format!(
                "\n// runStore keeps the run marks and the raised events by q.\ntype runStore struct{{ q *{PACKAGE}.Queries }}\n"
            ));
            let members = cx.run_members();
            let methods = members.iter().zip(&bodies);
            out.extend(methods.map(|(m, body)| method("runStore", m, body)));
        }
        let helpers = helpers(self.dialect(), &format!("{out}{reads}"));
        self.go_file(
            &format!(
                "Generated by rdra-ish codegen (experimental): the stores, over {} by sqlc.",
                title(self.dialect())
            ),
            &format!("{helpers}{out}"),
        )
    }

    /// A file of the package, with the imports its text uses.
    pub(super) fn go_file(&self, first: &str, body: &str) -> String {
        let binding = self.go.binding;
        let (body, _) = resolve(body, &format!("{}.", binding.package));
        let imports = |paths: &[&'static str]| -> String {
            (paths.iter())
                .filter(|p| uses(&body, qualifier(p)))
                .map(|p| {
                    let blank = if p.ends_with("/sqlite") { "_ " } else { "" };
                    format!("\t{blank}\"{p}\"\n")
                })
                .collect()
        };
        let std = imports(&STD);
        let driver = imports(match self.dialect() {
            Dialect::Postgres => &PGX,
            Dialect::Sqlite => &["modernc.org/sqlite"],
        });
        let mut own = Vec::new();
        let sqlcgen = format!("{}/{PACKAGE}", binding.own_module);
        if uses(&body, &binding.package) {
            let alias = if binding.module.rsplit('/').next() == Some(&binding.package) {
                String::new()
            } else {
                format!("{} ", binding.package)
            };
            own.push((binding.module.as_str(), alias));
        }
        if uses(&body, PACKAGE) {
            own.push((sqlcgen.as_str(), String::new()));
        }
        let own = go::import_group(own);
        let groups: Vec<&str> = [std.as_str(), &driver, own.trim_end_matches(")\n")]
            .into_iter()
            .filter(|g| !g.is_empty())
            .collect();
        format!(
            "// {first}\n\npackage {}\n\nimport (\n{})\n\n{}",
            binding.own_package,
            groups.join("\n"),
            body.trim()
        )
    }

    fn store(&self, e: &EntityStore<'_>, sql: &Statements, read: &str) -> Vec<String> {
        let domain = self.go.domain;
        let ids = id_columns(domain, &e.port.key.ty);
        // `inserted`: the row of `row` stands for the one `id` and `from` name.
        let write = |at: &str, wire: &str, nullable: bool, to: To| {
            let (f, c) = self.column(&e.port.entity, wire);
            self.write(at, f, nullable, c, to)
        };
        let values = |q: &TypedQuery, found_by: Option<&Field>, inserted: bool| -> Vec<String> {
            (q.params.iter())
                .map(|p| {
                    let text = p.ty == crate::sql::ValueType::Text;
                    match p.source {
                        Source::Column(i) => {
                            let f = &e.port.columns[i];
                            let at = format!("row.{}", f.pascal);
                            if text {
                                let (_, c) = self.column(&e.port.entity, &f.wire);
                                self.text(&at, &f.ty, &digits(c))
                            } else {
                                write(&at, &f.wire, f.nullable, To::Column)
                            }
                        }
                        Source::Key(i) => {
                            let (ty, part) = &ids[i];
                            let at = match part {
                                _ if inserted => format!("row.{}", e.port.key.parts[i].pascal),
                                None => "id".to_string(),
                                Some(f) => format!("id.{}", f.pascal),
                            };
                            if text {
                                let part = &e.port.key.parts[i].wire;
                                let (_, c) = self.column(&e.port.entity, part);
                                return self.text(&at, ty, &digits(c));
                            }
                            write(&at, &e.port.key.parts[i].wire, false, To::Bound)
                        }
                        Source::Value => {
                            let f = found_by.expect("a finder's column");
                            write("value", &f.wire, false, To::Bound)
                        }
                        Source::From => {
                            let tag = &e.sum.expect("an entity with states").tag.wire;
                            let (f, _) = self.column(&e.port.entity, tag);
                            if inserted {
                                write(&format!("row.{}", f.pascal), tag, f.nullable, To::Bound)
                            } else {
                                write("from", tag, false, To::Bound)
                            }
                        }
                        Source::Argument | Source::Cursor(_) => {
                            unreachable!("a store has every value of its statements")
                        }
                    }
                })
                .collect()
        };
        let given = |q: &TypedQuery, found_by: Option<&Field>| values(q, found_by, false);
        // `return <wrap>(<call>)`, with what the call needs before it.
        let done = |q: &TypedQuery, value: Option<&Field>, none: &str, wrap: &str| {
            let (before, call) = self.call("s.q", q, &given(q, value), none, "\t");
            if wrap.is_empty() {
                format!("{before}\treturn {call}\n")
            } else {
                format!("{before}\treturn {wrap}({call})\n")
            }
        };
        let one = |q: &TypedQuery| done(q, None, "nil, ", &format!("one({read})"));
        let mut out = vec![one(&sql.load)];
        let locked = |locks: bool| {
            let lock = sql.lock.as_ref().filter(|_| locks);
            lock.map_or(String::new(), |lock| {
                let (_, call) = self.call("s.q", lock, &[], "", "");
                format!("\tif err := {call}; err != nil {{\n\t\treturn nil, err\n\t}}\n")
            })
        };
        let every = |q: &TypedQuery, value: Option<&Field>, locks: bool| {
            format!(
                "{}{}",
                locked(locks),
                done(q, value, "nil, ", &format!("many({read})"))
            )
        };
        for (f, q) in e.finders.iter().zip(&sql.finders) {
            out.push(every(q, Some(f), e.guarded.contains(&f.wire)));
        }
        out.push(every(&sql.all, None, e.whole));
        let wrote = |q: &TypedQuery| {
            let of = if q.result.is_empty() {
                "wrote"
            } else {
                "found"
            };
            done(q, None, "false, ", of)
        };
        out.push(match &sql.reused {
            None => wrote(&sql.insert),
            Some(reused) => self.inserted(sql, reused, &given, &values(&sql.delete, None, true)),
        });
        if e.numbers {
            let id = d(&e.port.key.ty);
            let (_, call) = self.call("s.q", &sql.next_id, &[], "", "");
            out.push(format!("\tid, err := {call}\n\treturn {id}(id), err\n"));
        }
        if e.update {
            out.push(wrote(&sql.update));
        }
        if e.delete {
            out.push(match &sql.bury {
                None => wrote(&sql.delete),
                Some(bury) => {
                    let (before, delete) = self.call(
                        "s.q",
                        &sql.delete,
                        &given(&sql.delete, None),
                        "false, ",
                        "\t",
                    );
                    let (_, bury) = self.call("s.q", bury, &given(bury, None), "", "\t");
                    format!(
                        "{before}\tdeleted, err := wrote({delete})\n\tif err != nil || !deleted {{\n\t\treturn false, err\n\t}}\n\terr = {bury}\n\treturn err == nil, err\n"
                    )
                }
            });
        }
        out.extend(sql.read.iter().map(one));
        if let Some(hold) = &sql.hold {
            let (before, call) = self.call("s.q", hold, &given(hold, None), "", "\t");
            out.push(format!(
                "{before}\t_, err {}= found({call})\n\treturn err\n",
                if before.is_empty() { ":" } else { "" }
            ));
        }

        let several = &sql.several;
        let call = |q: &SeveralQuery| {
            let rows = go_rows(domain, e, q);
            self.call("s.q", &q.query, &[rows], "", "\t").1
        };
        for q in several.load.iter().chain(&several.read) {
            out.push(format!("\treturn many({read})({})\n", call(q)));
        }
        let count = |q: &SeveralQuery| match q.query.result.is_empty() {
            true => "stored == int64(len(rows))",
            false => "len(stored) == len(rows)",
        };
        if let Some(q) = &several.insert {
            let (stored, all) = (format!("\tstored, err := {}\n", call(q)), count(q));
            out.push(match &several.reused {
                None => format!("{stored}\treturn err == nil && {all}, err\n"),
                Some(reused) => format!(
                    "{stored}\tif err != nil || !({all}) {{\n\t\treturn false, err\n\t}}\n\t// The insert may have waited for a call that deleted a row of these ids.\n\treused, err := {}\n\treturn err == nil && len(reused) == 0, err\n",
                    call(reused)
                ),
            });
        }
        if let Some(q) = &several.next_ids {
            let id = d(&e.port.key.ty);
            let count = ["strconv.Itoa(count)".to_string()];
            let (_, call) = self.call("s.q", q, &count, "", "\t");
            out.push(format!(
                "\tids, err := {call}\n\tvar out []{id}\n\tfor _, id := range ids {{\n\t\tout = append(out, {id}(id))\n\t}}\n\treturn out, err\n"
            ));
        }
        if let Some(q) = &several.update {
            out.push(format!(
                "\tstored, err := {}\n\treturn err == nil && {}, err\n",
                call(q),
                count(q)
            ));
        }
        for (f, q) in e.lookups.iter().zip(&several.lookups) {
            let locks = e.guarded.contains(&f.wire);
            out.push(format!(
                "{}\treturn many({read})({})\n",
                locked(locks),
                call(q)
            ));
        }
        if let Some(q) = &several.hold {
            out.push(format!("\t_, err := {}\n\treturn err\n", call(q)));
        }
        out
    }

    /// The insert of a row that may have the id of a deleted one. `undone`: what `Delete` gives its
    /// statement, out of the row.
    fn inserted(
        &self,
        sql: &Statements,
        reused: &TypedQuery,
        given: &dyn Fn(&TypedQuery, Option<&Field>) -> Vec<String>,
        undone: &[String],
    ) -> String {
        let of = if sql.insert.result.is_empty() {
            "wrote"
        } else {
            "found"
        };
        let (before, insert) = self.call(
            "s.q",
            &sql.insert,
            &given(&sql.insert, None),
            "false, ",
            "\t",
        );
        let (_, look) = self.call("s.q", reused, &given(reused, None), "", "\t");
        let (undo, delete) = self.call("s.q", &sql.delete, undone, "false, ", "\t");
        // `err` is there already.
        let undo =
            (undo.replacen("\tvar err error\n", "", 1)).replacen("params :=", "undone :=", 1);
        let delete = delete.replacen("(ctx, params)", "(ctx, undone)", 1);
        format!(
            "{before}\tinserted, err := {of}({insert})\n\tif err != nil || !inserted {{\n\t\treturn false, err\n\t}}\n\treused, err := found({look})\n\tif err != nil || !reused {{\n\t\treturn err == nil, err\n\t}}\n\t// The id is a deleted row's, which no other row takes.\n{undo}\t_, err = {delete}\n\treturn false, err\n"
        )
    }

    /// The value at `at` of an id's column, as the stores' own tables hold it: one text for every
    /// text of one value. `digits`: those of an amount.
    fn text(&self, at: &str, ty: &FieldType, digits: &str) -> String {
        match (scalar_of(self.go.domain, ty), ty) {
            (Scalar::Money | Scalar::Decimal, _) => format!("oneAmount({at}, {digits})"),
            (Scalar::DateTime, _) => format!("oneInstant({at})"),
            (Scalar::Int, _) => format!("strconv.FormatInt(int64({at}), 10)"),
            (Scalar::Bool, _) => format!("strconv.FormatBool(bool({at}))"),
            (_, FieldType::Scalar(Scalar::String)) => at.to_string(),
            _ => format!("string({at})"),
        }
    }

    /// The columns of the id at `at` of `entity`.
    fn texts(&self, service: &Service<'_>, at: &str, ty: &str, entity: &str) -> Vec<String> {
        let e = (service.entities.iter()).find(|e| e.port.entity == entity);
        let key: Vec<&Field> = e.iter().flat_map(|e| &e.port.key.parts).collect();
        (id_columns(self.go.domain, ty).iter().enumerate())
            .map(|(i, (ty, part))| {
                let at = part.map_or(at.to_string(), |f| format!("{at}.{}", f.pascal));
                let digits = key
                    .get(i)
                    .map_or("-1".to_string(), |k| digits(self.column(entity, &k.wire).1));
                self.text(&at, ty, &digits)
            })
            .collect()
    }

    /// The id in the columns `id_<n>` of `row`, from the one numbered `at`.
    fn id_from(&self, at: usize, ty: &str) -> String {
        let columns = id_columns(self.go.domain, ty);
        let values = columns.iter().enumerate().map(|(i, (ty, part))| {
            let at = format!("row.{}", self.names.of(&format!("id_{}", at + i)));
            let name = d_type(&go::field_type(ty));
            let value = match (scalar_of(self.go.domain, ty), ty) {
                (Scalar::Int, _) => format!("number[{name}](&err, {at})"),
                (Scalar::Bool, _) => format!("{name}({at} == \"true\")"),
                (_, FieldType::Scalar(Scalar::String)) => at,
                _ => format!("{name}({at})"),
            };
            part.map_or(value.clone(), |f| format!("{}: {value}", f.pascal))
        });
        let values: Vec<String> = values.collect();
        if columns[0].1.is_some() {
            format!("{}{{{}}}", d(ty), values.join(", "))
        } else {
            values.join("")
        }
    }

    /// `ID1: <text>`, a column of `row`, for the columns from the one numbered `at`.
    fn id_fields(&self, at: usize, texts: Vec<String>) -> Vec<(String, String)> {
        (texts.into_iter().enumerate())
            .map(|(i, text)| (self.names.of(&format!("id_{}", at + i)).to_string(), text))
            .collect()
    }

    fn runs(&self, service: &Service<'_>, sql: &RunStatements) -> (String, Vec<String>) {
        let domain = self.go.domain;
        let (mut helpers, mut bodies) = (String::new(), Vec::new());
        let params = |q: &TypedQuery| format!("{PACKAGE}.{}Params", query_name(q));
        // A mapper of rows whose `err` only the ids set.
        let mapped = |name: &str, q: &TypedQuery, ty: &str, body: &str| {
            let from = match self.row(q) {
                Row::Bare => "string".to_string(),
                Row::Named(name) => name,
            };
            let err = if fails(body) { "\tvar err error\n" } else { "" };
            format!("\nfunc {name}(row {from}) ({ty}, error) {{\n{err}{body}}}\n")
        };
        let end = |body: &str| if fails(body) { "err" } else { "nil" };
        if self.own.marks.is_some() {
            let ty = d(&writes::name(domain, "RunMark"));
            let marks = writes::model(domain).marks;
            let [usecase, entity, step] = ["usecase", "entity", "step"].map(|n| self.names.of(n));
            let mut ids: Vec<&str> = Vec::new();
            let mut to = String::new();
            for m in &marks {
                if !ids.contains(&m.id_ty) {
                    ids.push(m.id_ty);
                    let fields = self.id_fields(1, self.texts(service, "id", m.id_ty, m.entity));
                    let set: String = (fields.iter())
                        .map(|(name, text)| format!("\t\tplace.{name} = {text}\n"))
                        .collect();
                    to.push_str(&format!("\tcase {}:\n{set}", d(m.id_ty)));
                }
            }
            let mut entities: Vec<&str> = Vec::new();
            let mut of = String::new();
            for m in &marks {
                if !entities.contains(&m.entity) {
                    entities.push(m.entity);
                    of.push_str(&format!(
                        "\tcase {}:\n\t\tmark.Id = {}\n",
                        string_literal(m.entity),
                        self.id_from(1, m.id_ty)
                    ));
                }
            }
            let place = params(&sql.step);
            helpers.push_str(&format!(
                "\n// placeOf returns the use case, the entity and the id of a mark.\nfunc placeOf(mark {ty}) {place} {{\n\tplace := {place}{{{usecase}: mark.UseCase, {entity}: mark.Entity}}\n\tswitch id := mark.Id.(type) {{\n{to}\tdefault:\n\t\tpanic(fmt.Sprintf(\"a run mark on %s, which the model has not\", mark.Entity))\n\t}}\n\treturn place\n}}\n"
            ));
            let body = format!(
                "\tmark := {ty}{{UseCase: row.{usecase}, Entity: row.{entity}, Step: int(row.{step})}}\n\tswitch mark.Entity {{\n{of}\tdefault:\n\t\treturn mark, fmt.Errorf(\"rdra_run_mark has a mark on %s, which the model has not\", mark.Entity)\n\t}}\n\treturn mark, {}\n",
                end(&of)
            );
            helpers.push_str(&mapped("runMarkOf", &sql.marks, &ty, &body));
            let put: Vec<(String, String)> = (sql.mark.params.iter())
                .map(|p| {
                    let name = self.names.of(&p.name);
                    let at = match p.name.as_str() {
                        "step" => "int64(w.Mark.Step)".to_string(),
                        _ => format!("place.{name}"),
                    };
                    (name.to_string(), at)
                })
                .collect();
            bodies.push(format!(
                "\tplace := placeOf(w.Mark)\n\t// 0 where there is no mark.\n\tstep, err := s.q.{}(ctx, place)\n\tif err != nil && !errors.Is(err, errNoRows) {{\n\t\treturn false, err\n\t}}\n\tif step != int64(w.From) {{\n\t\treturn false, nil\n\t}}\n\terr = s.q.{}(ctx, {}(place))\n\tif err != nil || w.Delete {{\n\t\treturn err == nil, err\n\t}}\n\terr = s.q.{}(ctx, {})\n\treturn err == nil, err\n",
                query_name(&sql.step),
                query_name(&sql.unmark),
                params(&sql.unmark),
                query_name(&sql.mark),
                literal(&params(&sql.mark), &put, "\t")
            ));
            bodies.push(format!(
                "\treturn many(runMarkOf)(s.q.{}(ctx))\n",
                query_name(&sql.marks)
            ));
        }
        if self.own.events.is_some() {
            let ty = d(&writes::name(domain, "RaisedEvent"));
            let event = self.names.of("event");
            let to_ty = params(&sql.record);
            let (mut to, mut of) = (String::new(), String::new());
            for e in &domain.events {
                let name = string_literal(&e.name);
                let ids: Vec<String> = (e.fields.iter())
                    .flat_map(|f| {
                        let at = format!("e.{}", type_ident(&f.name));
                        self.texts(service, &at, &f.id_ty, &f.entity)
                    })
                    .collect();
                let mut fields = vec![(event.to_string(), name.clone())];
                fields.extend(self.id_fields(1, ids));
                to.push_str(&format!(
                    "\tcase {}:\n\t\treturn {}\n",
                    d(&e.name),
                    literal(&to_ty, &fields, "\t\t")
                ));
                let fields: Vec<String> = (event_places(domain, e).into_iter())
                    .map(|(at, name, ty)| format!("{}: {}", type_ident(name), self.id_from(at, ty)))
                    .collect();
                let made = format!("{}{{{}}}", d(&e.name), fields.join(", "));
                of.push_str(&if fails(&made) {
                    format!("\tcase {name}:\n\t\te := {made}\n\t\treturn e, err\n")
                } else {
                    format!("\tcase {name}:\n\t\treturn {made}, nil\n")
                });
            }
            let bound = if domain.events.iter().any(|e| !e.fields.is_empty()) {
                "e := e.(type)"
            } else {
                "e.(type)"
            };
            helpers.push_str(&format!(
                "\nfunc eventTexts(e {ty}) {to_ty} {{\n\tswitch {bound} {{\n{to}\t}}\n\tpanic(fmt.Sprintf(\"the event %T, which the model has not\", e))\n}}\n"
            ));
            let at = match self.row(&sql.events) {
                Row::Bare => "row".to_string(),
                Row::Named(_) => format!("row.{event}"),
            };
            let body = format!(
                "\tswitch {at} {{\n{of}\t}}\n\treturn nil, fmt.Errorf(\"rdra_event has the event %s, which the model has not\", {at})\n"
            );
            helpers.push_str(&mapped("eventOf", &sql.events, &ty, &body));
            bodies.push(format!(
                "\treturn s.q.{}(ctx, eventTexts(e))\n",
                query_name(&sql.record)
            ));
            bodies.push(format!(
                "\treturn found(s.q.{}(ctx, {}(eventTexts(e))))\n",
                query_name(&sql.has),
                params(&sql.has)
            ));
            bodies.push(format!(
                "\treturn many(eventOf)(s.q.{}(ctx))\n",
                query_name(&sql.events)
            ));
        }
        (helpers, bodies)
    }

    pub(in super::super) fn database(&self, harness: bool, about: &str) -> String {
        let dialect = self.dialect();
        let (open, test) = match dialect {
            Dialect::Postgres => (GO_POSTGRES, GO_POSTGRES_TEST),
            Dialect::Sqlite => (GO_SQLITE, GO_SQLITE_TEST),
        };
        let tables = (tables_from(dialect).join("\n// "))
            .replace("and the stores' own.", "and StoreTables.");
        let mut out = open
            .replace("@TABLES", &tables)
            .replace("@Stores", &self.go.name("Stores"));
        if harness {
            out.push_str(&test.replace("@Port", &self.go.name("ServicePort")));
        }
        self.go_file(&header(about), &out)
    }
}

/// The function that makes a row of type `ty`, `orderRowOf`: no helper's name.
pub(super) fn reader(ty: &str) -> String {
    row_reader(ty, super::super::super::super::camel, "Of")
}

/// A type, marked when it is one of the generated code's.
pub(super) fn d_type(ty: &str) -> String {
    if ty.starts_with(char::is_uppercase) {
        d(ty)
    } else {
        ty.to_string()
    }
}

const STD: [&str; 13] = [
    "cmp",
    "context",
    "database/sql",
    "errors",
    "fmt",
    "log/slog",
    "math/big",
    "math/rand/v2",
    "os",
    "strconv",
    "strings",
    "sync",
    "time",
];

const PGX: [&str; 4] = [
    "github.com/jackc/pgx/v5",
    "github.com/jackc/pgx/v5/pgconn",
    "github.com/jackc/pgx/v5/pgtype",
    "github.com/jackc/pgx/v5/pgxpool",
];

/// The name of the package at `path` in Go.
fn qualifier(path: &str) -> &str {
    let mut parts = path.rsplit('/');
    let last = parts.next().unwrap_or(path);
    let version = last
        .strip_prefix('v')
        .is_some_and(|n| n.parse::<u32>().is_ok());
    match parts.next().filter(|_| version) {
        Some(name) => name,
        None => last,
    }
}

/// Whether `body` names something of the package, outside its comments. SQLite's driver is named by
/// the text that opens a database.
fn uses(body: &str, package: &str) -> bool {
    if package == "sqlite" {
        return body.contains("sql.Open(\"sqlite\"");
    }
    let name = format!("{package}.");
    let lines = body.lines().filter(|l| !l.trim_start().starts_with("//"));
    lines.map(without_strings).any(|line| {
        line.match_indices(&name).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/'))
        })
    })
}

/// The helpers that `body` calls, and those they call.
fn helpers(dialect: Dialect, body: &str) -> String {
    let all: Vec<&str> = COMMON
        .split_inclusive("\n}\n")
        .chain(match dialect {
            Dialect::Postgres => POSTGRES.split_inclusive("\n}\n"),
            Dialect::Sqlite => SQLITE.split_inclusive("\n}\n"),
        })
        .chain(GO_CELLS.split_inclusive("\n}\n"))
        .chain(GO_ROWS.split_inclusive("\n}\n"))
        .collect();
    let name = |helper: &str| -> String {
        let (_, rest) = helper.split_once("\nfunc ").expect("a function");
        rest.chars().take_while(|c| c.is_alphanumeric()).collect()
    };
    let calls = |text: &str, name: &str| {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            text[at + name.len()..].starts_with(['(', '['])
                && !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        })
    };
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut texts = vec![body];
    while let Some(text) = texts.pop() {
        for (i, helper) in all.iter().enumerate() {
            if calls(text, &name(helper)) && used.insert(i) {
                let (_, own) = helper.split_once("{\n").expect("a body");
                texts.push(own);
            }
        }
    }
    let mut out: String = used.iter().map(|&i| all[i]).collect();
    if out.contains("errNoRows") || body.contains("errNoRows") {
        let of = match dialect {
            Dialect::Postgres => "pgx",
            Dialect::Sqlite => "sql",
        };
        out.insert_str(0, &format!("\nvar errNoRows = {of}.ErrNoRows\n"));
    }
    out
}

/// What the stores and the reads share, each function with its comment, and nothing between.
const COMMON: &str = r#"
// one makes the result of a query for one row the row, nil where there is none.
func one[Row, To any](of func(Row) (To, error)) func(Row, error) (*To, error) {
	return func(row Row, err error) (*To, error) {
		if errors.Is(err, errNoRows) {
			return nil, nil
		}
		if err != nil {
			return nil, err
		}
		out, err := of(row)
		if err != nil {
			return nil, err
		}
		return &out, nil
	}
}

// many makes the rows of a query rows of one type.
func many[Row, To any](of func(Row) (To, error)) func([]Row, error) ([]To, error) {
	return func(rows []Row, err error) ([]To, error) {
		if err != nil {
			return nil, err
		}
		var out []To
		for _, row := range rows {
			to, err := of(row)
			if err != nil {
				return nil, err
			}
			out = append(out, to)
		}
		return out, nil
	}
}

// found reports whether a query for one row returned one.
func found[Row any](_ Row, err error) (bool, error) {
	if errors.Is(err, errNoRows) {
		return false, nil
	}
	return err == nil, err
}

// wrote reports whether a statement wrote a row.
func wrote(rows int64, err error) (bool, error) {
	return rows > 0, err
}

// parsed returns v as parse reads it. An error is kept in err, as the functions below keep theirs.
func parsed[T ~string](err *error, parse func(string) (T, error), v T) T {
	out, failed := parse(string(v))
	*err = cmp.Or(*err, failed)
	return out
}

// parsedOrNil is parsed for a column that may be null.
func parsedOrNil[T ~string](err *error, parse func(string) (T, error), v *T) *T {
	if v == nil {
		return nil
	}
	out := parsed(err, parse, *v)
	return &out
}

// oneInstant returns one text for every text of a time, whatever its offset.
func oneInstant[T ~string](v T) string {
	var err error
	at := parsedTime(&err, v)
	if err != nil {
		return string(v)
	}
	return at.Round(time.Microsecond).Format(time.RFC3339Nano)
}

// number returns the number in a text of the stores' own tables.
func number[T ~int64](err *error, v string) T {
	out, failed := strconv.ParseInt(v, 10, 64)
	*err = cmp.Or(*err, failed)
	return T(out)
}
"#;

const POSTGRES: &str = r#"
// oneAmount returns one text for every text of a number, 1 and 1.00, rounded to scale digits after
// the point where scale is not -1.
func oneAmount[T ~string](v T, scale int) string {
	number, ok := new(big.Rat).SetString(string(v))
	if !ok {
		return string(v)
	}
	if scale < 0 {
		_, fraction, _ := strings.Cut(string(v), ".")
		scale = len(fraction)
	}
	out := number.FloatString(scale)
	if strings.Contains(out, ".") {
		out = strings.TrimSuffix(strings.TrimRight(out, "0"), ".")
	}
	if out == "-0" {
		return "0"
	}
	return out
}

// amount returns v with scale digits after the point, or as it is where scale is -1.
func amount[T ~string](err *error, v pgtype.Numeric, scale int) T {
	out := amountOrNil[T](err, v, scale)
	if out == nil {
		*err = cmp.Or(*err, errors.New("a null in a column that holds none"))
		return ""
	}
	return *out
}

// amountOrNil is amount for a column that may be null.
func amountOrNil[T ~string](err *error, v pgtype.Numeric, scale int) *T {
	if !v.Valid {
		return nil
	}
	text, failed := v.MarshalJSON()
	number, ok := new(big.Rat).SetString(string(text))
	if failed != nil || !ok {
		*err = cmp.Or(*err, failed, fmt.Errorf("%s is no amount", text))
		return nil
	}
	out := T(text)
	if scale >= 0 {
		out = T(number.FloatString(scale))
	}
	return &out
}

// numeric returns v as pgx takes it.
func numeric[T ~string](err *error, v *T) pgtype.Numeric {
	var out pgtype.Numeric
	if v != nil {
		*err = cmp.Or(*err, out.Scan(string(*v)))
	}
	return out
}

// total returns a sum of whole numbers, nil for the sum of no value.
func total(err *error, v pgtype.Numeric) *int64 {
	text := amountOrNil[string](err, v, 0)
	if text == nil {
		return nil
	}
	out := number[int64](err, *text)
	return &out
}

// instant returns v in UTC.
func instant[T ~string](err *error, v pgtype.Timestamptz) T {
	out := instantOrNil[T](err, v)
	if out == nil {
		*err = cmp.Or(*err, errors.New("a null in a column that holds none"))
		return ""
	}
	return *out
}

// instantOrNil is instant for a column that may be null.
func instantOrNil[T ~string](err *error, v pgtype.Timestamptz) *T {
	if !v.Valid {
		return nil
	}
	if v.InfinityModifier != pgtype.Finite {
		*err = cmp.Or(*err, fmt.Errorf("%s is no time", v.InfinityModifier))
		return nil
	}
	out := T(v.Time.UTC().Format("2006-01-02T15:04:05.999999Z"))
	return &out
}

// timestamptz returns v as pgx takes it, to the microsecond, which is what PostgreSQL stores.
func timestamptz[T ~string](err *error, v *T) pgtype.Timestamptz {
	if v == nil {
		return pgtype.Timestamptz{}
	}
	return pgtype.Timestamptz{Time: parsedTime(err, *v).Round(time.Microsecond), Valid: true}
}

// day returns v as YYYY-MM-DD.
func day[T ~string](err *error, v pgtype.Date) T {
	out := dayOrNil[T](err, v)
	if out == nil {
		*err = cmp.Or(*err, errors.New("a null in a column that holds none"))
		return ""
	}
	return *out
}

// dayOrNil is day for a column that may be null.
func dayOrNil[T ~string](err *error, v pgtype.Date) *T {
	if !v.Valid {
		return nil
	}
	if v.InfinityModifier != pgtype.Finite {
		*err = cmp.Or(*err, fmt.Errorf("%s is no date", v.InfinityModifier))
		return nil
	}
	out := T(v.Time.Format(time.DateOnly))
	return &out
}

// date returns v as pgx takes it.
func date[T ~string](err *error, v *T) pgtype.Date {
	if v == nil {
		return pgtype.Date{}
	}
	at, failed := time.Parse(time.DateOnly, string(*v))
	*err = cmp.Or(*err, failed)
	return pgtype.Date{Time: at, Valid: true}
}

// parsedTime returns the time v names, whose seconds may be left out, in UTC.
func parsedTime[T ~string](err *error, v T) time.Time {
	at, failed := time.Parse(time.RFC3339Nano, string(v))
	if failed != nil {
		at, failed = time.Parse("2006-01-02T15:04Z07:00", string(v))
	}
	*err = cmp.Or(*err, failed)
	return at.UTC()
}
"#;

const SQLITE: &str = r#"
// oneAmount returns one text for every text of a number, 1 and 1.00, rounded to scale digits after
// the point where scale is not -1. SQLite holds a number that is no int64 as a float64, so two
// texts of one float64 are one key.
func oneAmount[T ~string](v T, scale int) string {
	number, ok := new(big.Rat).SetString(string(v))
	if !ok {
		return string(v)
	}
	text := string(v)
	if scale >= 0 {
		text = number.FloatString(scale)
	}
	if whole, err := strconv.ParseInt(text, 10, 64); err == nil {
		return strconv.FormatInt(whole, 10)
	}
	float, err := strconv.ParseFloat(text, 64)
	if err != nil {
		return text
	}
	if float == 0 {
		return "0"
	}
	return strconv.FormatFloat(float, 'f', -1, 64)
}

// amount returns v with scale digits after the point, or all it has where scale is -1. SQLite
// holds a number, whose text may have an exponent.
func amount[To, T ~string](err *error, v T, scale int) To {
	number, ok := new(big.Rat).SetString(string(v))
	if !ok {
		*err = cmp.Or(*err, fmt.Errorf("%s is no amount", string(v)))
		return ""
	}
	if scale >= 0 {
		return To(number.FloatString(scale))
	}
	if !strings.Contains(string(v), "e") {
		return To(v)
	}
	float, _ := number.Float64()
	return To(strconv.FormatFloat(float, 'f', -1, 64))
}

// amountOrNil is amount for a column that may be null.
func amountOrNil[To, T ~string](err *error, v *T, scale int) *To {
	if v == nil {
		return nil
	}
	out := amount[To](err, *v, scale)
	return &out
}

// sumOrNil returns a sum with scale digits after the point, or all it has where scale is -1: nil
// for the sum of no value.
func sumOrNil[T ~string](v *float64, scale int) *T {
	if v == nil {
		return nil
	}
	out := T(strconv.FormatFloat(*v, 'f', scale, 64))
	return &out
}

// instant returns v in UTC, with no zeros at the end of its fraction.
func instant[To, T ~string](err *error, v T) To {
	return To(parsedTime(err, v).Format("2006-01-02T15:04:05.999999999Z"))
}

// instantOrNil is instant for a column that may be null.
func instantOrNil[To, T ~string](err *error, v *T) *To {
	if v == nil {
		return nil
	}
	out := instant[To](err, *v)
	return &out
}

// utc returns v in UTC to the microsecond, so that the order of two texts is the order of the times.
func utc[T ~string](err *error, v T) T {
	return T(parsedTime(err, v).Round(time.Microsecond).Format("2006-01-02T15:04:05.000000Z"))
}

// utcOrNil is utc for a value that may be null.
func utcOrNil[T ~string](err *error, v *T) *T {
	if v == nil {
		return nil
	}
	out := utc(err, *v)
	return &out
}

// parsedTime returns the time v names, whose seconds may be left out, in UTC.
func parsedTime[T ~string](err *error, v T) time.Time {
	at, failed := time.Parse(time.RFC3339Nano, string(v))
	if failed != nil {
		at, failed = time.Parse("2006-01-02T15:04Z07:00", string(v))
	}
	*err = cmp.Or(*err, failed)
	return at.UTC()
}
"#;

const GO_POSTGRES: &str = r#"// Database is the database of the service. Pool runs a declared read outside a transaction.
type Database struct{ Pool *pgxpool.Pool }

// Open returns the database at url, postgres://...
// @TABLES
func Open(url string) (Database, error) {
	pool, err := pgxpool.New(context.Background(), url)
	return Database{pool}, err
}

// Transaction runs body in one transaction: commits when it returns nil, and rolls back when it
// returns an error, which it returns, or panics. The stores lock what a condition reads, so READ
// COMMITTED is enough for the model. Where a values function or an allow decides on a list that it
// reads itself, a new row can still join it: make this SERIALIZABLE, which works only for all
// transactions of the service at once. It runs body again, up to seven times, when the transaction
// and another wait for each other's rows, or at SERIALIZABLE when they conflict.
func (d Database) Transaction(ctx context.Context, body func(ctx context.Context, stores @Stores) error) error {
	for run := 1; ; run++ {
		err := d.once(ctx, body)
		var failed *pgconn.PgError
		if run == 8 || !errors.As(err, &failed) || failed.Code != "40001" && failed.Code != "40P01" {
			return err
		}
		time.Sleep(rand.N(time.Millisecond << run))
	}
}

func (d Database) once(ctx context.Context, body func(ctx context.Context, stores @Stores) error) error {
	return pgx.BeginTxFunc(ctx, d.Pool, pgx.TxOptions{IsoLevel: pgx.ReadCommitted}, func(tx pgx.Tx) error {
		return body(ctx, txStores{sqlcgen.New(tx)})
	})
}
"#;

const GO_POSTGRES_TEST: &str = r#"
// TestDatabase is a database the tests may empty: temporary tables of one connection to the server
// at TEST_DATABASE_URL, which no other connection sees and which end with it. There is one at a
// time: NewTestPort empties the last one.
type TestDatabase struct{ Database }

// connectTest connects at the first call.
var connectTest = sync.OnceValue(func() TestDatabase {
	url := os.Getenv("TEST_DATABASE_URL")
	if url == "" {
		panic("set TEST_DATABASE_URL to a PostgreSQL server: the tests make temporary tables there")
	}
	config, err := pgxpool.ParseConfig(url)
	if err != nil {
		panic(err)
	}
	config.ConnConfig.RuntimeParams["search_path"] = "pg_temp"
	// The tables are gone with the connection.
	config.MaxConns, config.MaxConnLifetime, config.MaxConnIdleTime = 1, 24*time.Hour, 24*time.Hour
	pool, err := pgxpool.NewWithConfig(context.Background(), config)
	if err != nil {
		panic(err)
	}
	test := TestDatabase{Database{pool}}
	if err := test.exec(context.Background(), testTables); err != nil {
		panic(err)
	}
	return test
})

func openTest() TestDatabase {
	test := connectTest()
	if err := test.Reset(context.Background()); err != nil {
		panic(err)
	}
	return test
}

func (d TestDatabase) exec(ctx context.Context, statements []string) error {
	for _, statement := range statements {
		if _, err := d.Pool.Exec(ctx, statement); err != nil {
			return err
		}
	}
	return nil
}

// Reset deletes everything.
func (d TestDatabase) Reset(ctx context.Context) error {
	return d.exec(ctx, emptyTestTables)
}

// Port is what check --code drives along the model's traces.
type Port struct{ @Port }

// NewTestPort returns a port over an empty database.
func NewTestPort() Port {
	return Port{@Port{Db: openTest()}}
}
"#;

const GO_SQLITE: &str = r#"// Database is the database of the service: one connection, so one transaction at a time. DB runs a
// declared read outside a transaction.
type Database struct{ DB *sql.DB }

// Open returns the database in the file path.
// @TABLES
func Open(path string) (Database, error) {
	db, err := sql.Open("sqlite", path+"?_txlock=immediate&_pragma=busy_timeout(5000)&_pragma=foreign_keys(1)&_pragma=journal_mode(WAL)")
	if err != nil {
		return Database{}, err
	}
	db.SetMaxOpenConns(1)
	return Database{db}, nil
}

// Transaction runs body in one transaction: commits when it returns nil, and rolls back when it
// returns an error, which it returns, or panics.
func (d Database) Transaction(ctx context.Context, body func(ctx context.Context, stores @Stores) error) error {
	tx, err := d.DB.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback() // does nothing after Commit
	if err := body(ctx, txStores{sqlcgen.New(tx)}); err != nil {
		return err
	}
	return tx.Commit()
}
"#;

const GO_SQLITE_TEST: &str = r#"
// TestDatabase is a database the tests may empty: in memory.
type TestDatabase struct{ Database }

func openTest() TestDatabase {
	db, err := sql.Open("sqlite", ":memory:")
	if err != nil {
		panic(err)
	}
	db.SetMaxOpenConns(1)
	test := TestDatabase{Database{db}}
	if err := test.exec(context.Background(), testTables); err != nil {
		panic(err)
	}
	return test
}

func (d TestDatabase) exec(ctx context.Context, statements []string) error {
	for _, statement := range statements {
		if _, err := d.DB.ExecContext(ctx, statement); err != nil {
			return err
		}
	}
	return nil
}

// Reset deletes everything.
func (d TestDatabase) Reset(ctx context.Context) error {
	return d.exec(ctx, emptyTestTables)
}

// Port is what check --code drives along the model's traces.
type Port struct{ @Port }

// NewTestPort returns a port over an empty database.
func NewTestPort() Port {
	return Port{@Port{Db: openTest()}}
}
"#;
