//! The SQL statements of the generated stores, the same in every language: a store prints each
//! with its parameters, in the order the statement has them.

use std::collections::BTreeSet;

use rdra_ish_core::model::UUID_LENGTH;

use super::super::super::ir::{DomainModel, Field, Issue, Scalar};
use super::super::batch::Batch;
use super::super::{EntityStore, Service};
use crate::codegen::snake;
use crate::sql::{
    name_apart, Cardinality, Dialect, QueryBuilder, QueryParam, ResultColumn, Source, StoreColumn,
    StoreTable, StoreTables, TypedQuery, ValueType, Wire,
};

/// The statements of one entity's store.
pub(super) struct Statements {
    pub load: TypedQuery,
    /// Loads a row its use case leaves as it is: `None` where `load` holds nothing more.
    pub read: Option<TypedQuery>,
    /// Keeps rows from being added below a row: `None` where nothing needs it.
    pub hold: Option<TypedQuery>,
    /// Locks the table, for the lookups that [`EntityStore::guarded`] and [`EntityStore::whole`]
    /// name: `None` where none needs it.
    pub lock: Option<TypedQuery>,
    /// One per finder.
    pub finders: Vec<TypedQuery>,
    pub all: TypedQuery,
    pub insert: TypedQuery,
    /// Finds the id of the row just inserted among the deleted ones. `insert` waits for a call that
    /// is deleting its row, and saw the deleted ids as they were before.
    pub reused: Option<TypedQuery>,
    /// Of the ids the store numbers: the next one.
    pub next_id: TypedQuery,
    pub update: TypedQuery,
    pub delete: TypedQuery,
    /// Keeps the id of the row that `delete` deleted ([`EntityStore::buries`]).
    pub bury: Option<TypedQuery>,
    /// The ones on several rows, for a call that adds several: PostgreSQL's alone, since SQLite runs
    /// in the process and a statement there takes no trip to a server.
    pub several: Several,
}

/// One statement for several rows each. The rows are one parameter, a JSON array with an array of
/// texts and nulls for each: every driver has a text, and few have an array that holds nulls.
#[derive(Default)]
pub(super) struct Several {
    pub load: Option<SeveralQuery>,
    pub read: Option<SeveralQuery>,
    pub insert: Option<SeveralQuery>,
    /// As [`Statements::reused`].
    pub reused: Option<SeveralQuery>,
    pub update: Option<SeveralQuery>,
    /// The next ids. Its one parameter is their number, as a text.
    pub next_ids: Option<TypedQuery>,
    /// One per lookup of [`EntityStore::lookups`], by all of its values.
    pub lookups: Vec<SeveralQuery>,
    /// Holds rows as [`Statements::hold`] holds one.
    pub hold: Option<SeveralQuery>,
}

pub(super) struct SeveralQuery {
    pub query: TypedQuery,
    /// What the texts of one row are of, in order.
    pub cells: Vec<Source>,
    /// The column that the values of a lookup are of.
    pub looked_up: Option<usize>,
}

impl Several {
    fn queries(&self) -> impl Iterator<Item = &TypedQuery> {
        let rows = [
            &self.load,
            &self.read,
            &self.insert,
            &self.reused,
            &self.update,
            &self.hold,
        ];
        (rows.into_iter().flatten().map(|q| &q.query))
            .chain(&self.next_ids)
            .chain(self.lookups.iter().map(|q| &q.query))
    }

    fn queries_mut(&mut self) -> impl Iterator<Item = &mut TypedQuery> {
        let rows = [
            &mut self.load,
            &mut self.read,
            &mut self.insert,
            &mut self.reused,
            &mut self.update,
            &mut self.hold,
        ];
        (rows.into_iter().flatten().map(|q| &mut q.query))
            .chain(&mut self.next_ids)
            .chain(self.lookups.iter_mut().map(|q| &mut q.query))
    }
}

impl Statements {
    /// Each one that the store of `e` runs, mutable for [`name_apart`].
    pub fn queries_mut(&mut self, e: &EntityStore<'_>) -> Vec<&mut TypedQuery> {
        let mut out = vec![&mut self.load];
        out.extend(self.read.as_mut());
        out.extend(self.hold.as_mut());
        out.extend(self.lock.as_mut());
        out.extend(self.finders.iter_mut());
        out.push(&mut self.all);
        out.push(&mut self.insert);
        out.extend(self.reused.as_mut());
        if e.numbers {
            out.push(&mut self.next_id);
        }
        if e.update {
            out.push(&mut self.update);
        }
        if e.delete {
            out.push(&mut self.delete);
            out.extend(self.bury.as_mut());
        }
        out.extend(self.several.queries_mut());
        out
    }

    /// Each one that the store of `e` runs.
    pub fn queries(&self, e: &EntityStore<'_>) -> Vec<&TypedQuery> {
        let mut out = vec![&self.load];
        out.extend(&self.read);
        out.extend(&self.hold);
        out.extend(&self.lock);
        out.extend(&self.finders);
        out.push(&self.all);
        out.push(&self.insert);
        out.extend(&self.reused);
        if e.numbers {
            out.push(&self.next_id);
        }
        if e.update {
            out.push(&self.update);
        }
        if e.delete {
            out.push(&self.delete);
            out.extend(&self.bury);
        }
        out.extend(self.several.queries());
        out
    }

    /// The same, out of it.
    pub fn into_queries(self, e: &EntityStore<'_>) -> Vec<TypedQuery> {
        self.queries(e).into_iter().cloned().collect()
    }
}

/// The stores' own tables, and every statement of the stores, the values crossing the driver as
/// `wire` says.
pub(super) fn queries(
    domain: &DomainModel,
    tables: &StoreTables,
    service: &Service<'_>,
    wire: Wire,
) -> (Vec<String>, Vec<TypedQuery>) {
    let own = Own::new(domain, service, tables);
    let mut out: Vec<TypedQuery> = (service.entities.iter())
        .flat_map(|e| statements(domain, tables, &own, e, wire).into_queries(e))
        .collect();
    out.extend(run_statements(&own, tables.dialect, wire).into_queries(&own));
    name_apart(&mut out);
    (own.tables(domain, tables, service), out)
}

/// The tables of the stores themselves, and how many `id_<n>` columns each has.
pub(super) struct Own {
    /// The ids of deleted rows.
    pub deleted: Option<usize>,
    pub marks: Option<usize>,
    pub events: Option<usize>,
    /// Per `id_<n>` of the marks, the entities whose id has several texts for one value there.
    mark_texts: Vec<Vec<Canonical>>,
    /// The same per `id_<n>` of the events, by the event.
    event_texts: Vec<Vec<Canonical>>,
}

/// An entity or an event, and [`StoreColumn::canonical`] of a column of its id.
type Canonical = (String, String);

/// The columns an id takes: one per column of its key.
pub(super) fn id_width(domain: &DomainModel, ty: &str) -> usize {
    domain.id_parts(ty).map_or(1, <[_]>::len)
}

impl Own {
    pub fn new(domain: &DomainModel, service: &Service<'_>, tables: &StoreTables) -> Self {
        let canonical = |entity: &str| -> Vec<Option<String>> {
            let e = (service.entities.iter()).find(|e| e.port.entity == entity);
            let parts = e.iter().flat_map(|e| &e.port.key.parts);
            parts
                .map(|k| tables.tables[entity].columns[&k.wire].canonical.clone())
                .collect()
        };
        let texts = |ids: Vec<(&str, Vec<Option<String>>)>| -> Vec<Vec<Canonical>> {
            let width = ids.iter().map(|(_, id)| id.len()).max().unwrap_or(0);
            let at = |i: usize| {
                let of = ids.iter().filter_map(|(of, id)| {
                    let text = id.get(i)?.clone()?;
                    Some((of.to_string(), text))
                });
                of.collect::<BTreeSet<_>>().into_iter().collect()
            };
            (0..width).map(at).collect()
        };
        let marked = domain
            .marks
            .iter()
            .map(|m| (m.entity.as_str(), canonical(&m.entity)));
        let raised = domain.events.iter().map(|e| {
            let ids = e.fields.iter().flat_map(|f| canonical(&f.entity));
            (e.name.as_str(), ids.collect())
        });
        let (mark_texts, event_texts) = (texts(marked.collect()), texts(raised.collect()));
        let marks = domain.marks.iter().map(|m| id_width(domain, &m.id_ty));
        let events = domain.events.iter().map(|e| {
            let widths = e.fields.iter().map(|f| id_width(domain, &f.id_ty));
            widths.sum::<usize>()
        });
        Self {
            // As wide as any deleted row's key, kept or not: a table that is there keeps its columns.
            deleted: (service.entities.iter().any(|e| e.buries))
                .then(|| {
                    let deleted = service.entities.iter().filter(|e| e.delete);
                    deleted.map(|e| e.port.key.parts.len()).max()
                })
                .flatten(),
            marks: marks.max(),
            events: events.max(),
            mark_texts,
            event_texts,
        }
    }

    /// The sequences and tables, each made where it is not there: one statement each.
    pub fn tables(
        &self,
        domain: &DomainModel,
        tables: &StoreTables,
        service: &Service<'_>,
    ) -> Vec<String> {
        let dialect = tables.dialect;
        let ids =
            |n: usize| -> String { (1..=n).map(|i| format!("id_{i} TEXT NOT NULL, ")).collect() };
        let seq = match dialect {
            Dialect::Postgres => "BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY",
            Dialect::Sqlite => "INTEGER PRIMARY KEY",
        };
        let create = "CREATE TABLE IF NOT EXISTS";
        let own = [
            self.deleted.map(|n| {
                format!(
                    "{create} rdra_deleted (entity TEXT NOT NULL, {}PRIMARY KEY (entity, {}))",
                    ids(n),
                    id_columns(n)
                )
            }),
            self.marks.map(|n| {
                format!(
                    "{create} rdra_run_mark (usecase TEXT NOT NULL, entity TEXT NOT NULL, {}step INTEGER NOT NULL, PRIMARY KEY (usecase, entity, {}))",
                    ids(n),
                    id_columns(n)
                )
            }),
            self.events.map(|n| {
                format!("{create} rdra_event (seq {seq}, {}event TEXT NOT NULL)", ids(n))
            }),
        ];
        let sequences = service.entities.iter().filter_map(|e| {
            let (_, own) = sequence(domain, tables, e)?;
            let name = sequence_name(&tables.tables[&e.port.entity].name);
            let start = match first(domain, e) {
                1 => String::new(),
                first => format!(" START WITH {first} MINVALUE {first}"),
            };
            own.then(|| format!("CREATE SEQUENCE IF NOT EXISTS {name}{start}"))
        });
        sequences.chain(own.into_iter().flatten()).collect()
    }

    pub(super) fn names(&self) -> Vec<&'static str> {
        [
            self.deleted.map(|_| "rdra_deleted"),
            self.marks.map(|_| "rdra_run_mark"),
            self.events.map(|_| "rdra_event"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// `id_1, id_2`.
pub(super) fn id_columns(n: usize) -> String {
    let names: Vec<String> = (1..=n).map(|i| format!("id_{i}")).collect();
    names.join(", ")
}

/// The statements that write and read the run marks and the events, each with its parameters in
/// the order its comment gives.
pub(super) struct RunStatements {
    /// Use case, entity, id.
    pub step: TypedQuery,
    /// Use case, entity, id.
    pub unmark: TypedQuery,
    /// Use case, entity, id, step.
    pub mark: TypedQuery,
    /// Reads use case, entity, step, id.
    pub marks: TypedQuery,
    /// Event, id.
    pub record: TypedQuery,
    /// Event, id.
    pub has: TypedQuery,
    /// Reads event, id.
    pub events: TypedQuery,
}

impl RunStatements {
    /// Each one that the store runs, whose tables `own` says.
    pub fn queries(&self, own: &Own) -> Vec<&TypedQuery> {
        let mut out = Vec::new();
        if own.marks.is_some() {
            out.extend([&self.step, &self.unmark, &self.mark, &self.marks]);
        }
        if own.events.is_some() {
            out.extend([&self.record, &self.has, &self.events]);
        }
        out
    }

    /// The same, out of it.
    pub fn into_queries(self, own: &Own) -> Vec<TypedQuery> {
        self.queries(own).into_iter().cloned().collect()
    }

    /// Each one that the store runs, mutable for [`name_apart`].
    pub fn queries_mut(&mut self, own: &Own) -> Vec<&mut TypedQuery> {
        let mut out = Vec::new();
        if own.marks.is_some() {
            out.extend([
                &mut self.step,
                &mut self.unmark,
                &mut self.mark,
                &mut self.marks,
            ]);
        }
        if own.events.is_some() {
            out.extend([&mut self.record, &mut self.has, &mut self.events]);
        }
        out
    }
}

pub(super) fn run_statements(own: &Own, dialect: Dialect, wire: Wire) -> RunStatements {
    let new = || QueryBuilder::new(dialect, wire);
    let named = |first: &[&str], n: usize| -> Vec<String> {
        (first.iter().map(|c| (*c).to_string()))
            .chain((1..=n).map(|i| format!("id_{i}")))
            .collect()
    };
    let mark = named(&["usecase", "entity"], own.marks.unwrap_or(0));
    let event = named(&["event"], own.events.unwrap_or(0));
    let texts = |b: &mut QueryBuilder, columns: &[String]| -> Vec<String> {
        let bound = columns.iter().map(|c| {
            let at = b.argument(c, ValueType::Text);
            own_text(dialect, wire).replace("{}", &at)
        });
        bound.collect()
    };
    // `of` is the column that says whose id it is.
    let same = |b: &mut QueryBuilder, columns: &[String], of: &str, ids: &[Vec<Canonical>]| {
        let bound = texts(b, columns);
        let first = columns.iter().take_while(|c| !c.starts_with("id_")).count();
        let same = (columns.iter().zip(bound).enumerate()).map(|(i, (c, at))| {
            let several = i.checked_sub(first).and_then(|i| ids.get(i));
            let several = several.filter(|_| wire != Wire::Sqlc);
            let Some(several) = several.filter(|s| !s.is_empty()) else {
                return format!("{c} = {at}");
            };
            // `reylo` sees no column that gives the parameter a type.
            let at = match wire {
                Wire::Reylo => format!("{at}::text"),
                _ => at,
            };
            // The parameter stands once in the statement.
            let text = |value: &str| {
                let of_each = several.iter().map(|(name, text)| {
                    format!("WHEN {} THEN {}", literal(name), text.replace("{}", value))
                });
                let of_each = of_each.collect::<Vec<_>>().join(" ");
                format!("CASE {of} {of_each} ELSE {value} END")
            };
            // PostgreSQL would put the parameter's value in every arm and calculate each one, also
            // that of another entity, whose ids are numbers: it does not look into a subquery
            // with an `OFFSET`.
            let apart = match dialect {
                Dialect::Postgres => " OFFSET 0",
                _ => "",
            };
            format!(
                "{} = (SELECT {} FROM (SELECT {at} AS v{apart}) AS given)",
                text(c),
                text("v")
            )
        });
        same.collect::<Vec<_>>().join(" AND ")
    };
    let same_mark = |b: &mut QueryBuilder| same(b, &mark, "entity", &own.mark_texts);
    let (step, bound_step) = match wire {
        Wire::Text => ("CAST(step AS TEXT)", ValueType::Text),
        Wire::Native | Wire::Sqlx | Wire::Sqlc | Wire::Reylo => ("step", ValueType::Int),
    };
    let result = |name: &str, ty: &ValueType| ResultColumn {
        name: name.to_string(),
        ty: ty.clone(),
        nullable: false,
    };
    let read = |columns: &[String]| -> Vec<ResultColumn> {
        (columns.iter())
            .map(|c| match c.as_str() {
                "step" => result(c, &bound_step),
                _ => result(c, &ValueType::Text),
            })
            .collect()
    };

    let mut b = new();
    let at = same_mark(&mut b);
    let step_of = b.done(
        "rdra_run_mark_step".to_string(),
        Cardinality::Optional,
        format!(
            "SELECT {step} FROM rdra_run_mark WHERE {at}{}",
            for_update(dialect)
        ),
        vec![result("step", &bound_step)],
    );
    let mut b = new();
    let at = same_mark(&mut b);
    let unmark = b.done(
        "rdra_run_mark_delete".to_string(),
        Cardinality::Exec,
        format!("DELETE FROM rdra_run_mark WHERE {at}"),
        Vec::new(),
    );
    let mut b = new();
    let place = texts(&mut b, &mark);
    let at = b.argument("step", bound_step.clone());
    let at = match wire {
        Wire::Text => format!(
            "CAST({} AS INTEGER)",
            own_text(dialect, wire).replace("{}", &at)
        ),
        Wire::Native | Wire::Sqlx | Wire::Sqlc | Wire::Reylo => at,
    };
    let put = b.done(
        "rdra_run_mark_insert".to_string(),
        Cardinality::Exec,
        format!(
            "INSERT INTO rdra_run_mark ({}, step) VALUES ({}, {at})",
            mark.join(", "),
            place.join(", ")
        ),
        Vec::new(),
    );
    let mut columns = mark.clone();
    columns.insert(2, "step".to_string());
    let selected: Vec<&str> = (columns.iter())
        .map(|c| if c == "step" { step } else { c.as_str() })
        .collect();
    let marks = new().done(
        "rdra_run_mark_all".to_string(),
        Cardinality::Many,
        format!(
            "SELECT {} FROM rdra_run_mark ORDER BY {}",
            selected.join(", "),
            mark.join(", ")
        ),
        read(&columns),
    );
    let mut b = new();
    let values = texts(&mut b, &event);
    let record = b.done(
        "rdra_event_insert".to_string(),
        Cardinality::Exec,
        format!(
            "INSERT INTO rdra_event ({}) VALUES ({})",
            event.join(", "),
            values.join(", ")
        ),
        Vec::new(),
    );
    let mut b = new();
    let at = same(&mut b, &event, "event", &own.event_texts);
    let has = b.done(
        "rdra_event_has".to_string(),
        Cardinality::Optional,
        format!("SELECT {} FROM rdra_event WHERE {at} LIMIT 1", one(wire)),
        vec![found()],
    );
    let events = new().done(
        "rdra_event_all".to_string(),
        Cardinality::Many,
        format!("SELECT {} FROM rdra_event ORDER BY seq", event.join(", ")),
        read(&event),
    );
    RunStatements {
        step: step_of,
        unmark,
        mark: put,
        marks,
        record,
        has,
        events,
    }
}

/// What a statement selects that says only whether there was a row. A tool names its row type by
/// the column.
fn one(wire: Wire) -> &'static str {
    match wire {
        Wire::Text => "'1'",
        Wire::Native | Wire::Sqlx | Wire::Sqlc | Wire::Reylo => "'1' AS found",
    }
}

/// The result column of [`one`].
fn found() -> ResultColumn {
    ResultColumn {
        name: "found".to_string(),
        ty: ValueType::Text,
        nullable: false,
    }
}

/// The lock of a row the use case only reads: it stops a change of the row, so that what the use
/// case read of it holds when it commits, and no other reader.
fn for_read(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => " FOR SHARE",
        Dialect::Sqlite => "",
    }
}

/// Stops every other transaction that writes `table` or locks it so, but none that locks rows of
/// it to read them. PostgreSQL alone needs it: SQLite's transactions run one at a time.
fn lock_table(dialect: Dialect, table: &str) -> Option<String> {
    (dialect == Dialect::Postgres)
        .then(|| format!("LOCK TABLE {table} IN SHARE ROW EXCLUSIVE MODE"))
}

/// The lock of a row the use case may write: not `FOR UPDATE`, which also stops every insert of a
/// row that refers to it.
fn for_write(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => " FOR NO KEY UPDATE",
        Dialect::Sqlite => "",
    }
}

/// The lock of the rows that `finder` returns.
fn for_found(e: &EntityStore<'_>, finder: &Field, dialect: Dialect) -> &'static str {
    match e.changed.contains(&finder.wire) {
        true => for_write(dialect),
        false => for_read(dialect),
    }
}

fn for_update(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => " FOR UPDATE",
        Dialect::Sqlite => "",
    }
}

/// Writes the statements of one entity's store.
struct EntityQueries<'a> {
    e: &'a EntityStore<'a>,
    /// Its name in the statements' names.
    name: String,
    /// The columns of the row, then those of the key.
    all: Vec<&'a StoreColumn>,
    key: Vec<&'a StoreColumn>,
    dialect: Dialect,
    wire: Wire,
}

impl EntityQueries<'_> {
    fn query(&self) -> QueryBuilder {
        QueryBuilder::new(self.dialect, self.wire)
    }

    /// The column as the statement selects it.
    fn read(&self, c: &StoreColumn) -> String {
        match (self.wire, c.selected(self.wire)) {
            // The rows of the stores have the texts that those of any other database have.
            (Wire::Sqlx, _) if c.utc => format!("{} AS {}", c.read, c.name),
            (Wire::Sqlx | Wire::Reylo, read) if read != c.name => format!("{read} AS {}", c.name),
            (_, read) => read.to_string(),
        }
    }

    fn value_type(&self, wire: &str) -> ValueType {
        match self.wire {
            Wire::Text => ValueType::Text,
            Wire::Native | Wire::Sqlx | Wire::Sqlc | Wire::Reylo => {
                ValueType::column(&self.e.port.entity, wire)
            }
        }
    }

    /// The value of the row's column `i`.
    fn column(&self, b: &mut QueryBuilder, i: usize) -> String {
        let f = &self.e.port.columns[i];
        let at = b.bind(QueryParam {
            name: f.wire.clone(),
            source: Source::Column(i),
            ty: self.value_type(&f.wire),
            nullable: f.nullable,
        });
        self.all[i].written(self.wire, &at, f.nullable)
    }

    /// `"id" = $1`, the row `id` names.
    fn by_id(&self, b: &mut QueryBuilder) -> String {
        let same = self.key.iter().enumerate().map(|(i, c)| {
            let wire = &self.e.port.key.parts[i].wire;
            let at = b.bind(QueryParam {
                name: wire.clone(),
                source: Source::Key(i),
                ty: self.value_type(wire),
                nullable: false,
            });
            format!("{} = {}", c.name, c.given(self.wire, &at))
        });
        same.collect::<Vec<_>>().join(" AND ")
    }

    /// A column of the key as the stores' own tables hold it, from the row or from `id`.
    fn own_id(&self, b: &mut QueryBuilder, i: usize, source: Source) -> String {
        let at = b.bind(QueryParam {
            name: format!("id_{}", i + 1),
            source,
            ty: ValueType::Text,
            nullable: false,
        });
        self.own_text(i, &at)
    }

    /// The text at `at` of a column of the key, as the stores' own tables hold it.
    fn own_text(&self, i: usize, at: &str) -> String {
        // The code over `sqlc` writes one text for every text of a value.
        let text = (self.key[i].canonical.as_deref()).filter(|_| self.wire != Wire::Sqlc);
        match text {
            // `reylo` sees no column that gives the parameter a type.
            Some(text) if self.wire == Wire::Reylo => text.replace("{}", &format!("{at}::text")),
            _ => text
                .unwrap_or(own_text(self.dialect, self.wire))
                .replace("{}", at),
        }
    }

    /// `ORDER BY` the key. A column that is read by an expression keeps its name, which would
    /// stand for the expression.
    fn ordered(&self, table: &str) -> String {
        let of = match self.wire {
            Wire::Text | Wire::Native | Wire::Sqlc => String::new(),
            Wire::Sqlx | Wire::Reylo => format!("{table}."),
        };
        let keys: Vec<String> = self.key.iter().map(|c| format!("{of}{}", c.name)).collect();
        format!(" ORDER BY {}", keys.join(", "))
    }

    /// ` AND "status" = 'active'`: the states of the rows that a lookup by `f` finds, where it leaves
    /// others out. Literals, so that a partial index over these rows serves it.
    fn counting(&self, f: &Field) -> String {
        let (Some(sum), Some(states)) = (self.e.sum, self.e.counting.get(&f.wire)) else {
            return String::new();
        };
        let states: Vec<String> = states.iter().map(|s| literal(s)).collect();
        let tag = &self.all[self.place(&sum.tag.wire)].name;
        match states.as_slice() {
            [one] => format!(" AND {tag} = {one}"),
            some => format!(" AND {tag} IN ({})", some.join(", ")),
        }
    }

    fn row(&self) -> Vec<ResultColumn> {
        (self.e.port.columns.iter())
            .map(|f| ResultColumn {
                name: f.wire.clone(),
                ty: self.value_type(&f.wire),
                nullable: f.nullable,
            })
            .collect()
    }

    /// ` AND "status" = $3`: the state the row must still be in, for an entity with states.
    fn still(&self, b: &mut QueryBuilder) -> String {
        let Some(sum) = self.e.sum else {
            return String::new();
        };
        let i = self.place(&sum.tag.wire);
        let at = b.bind(QueryParam {
            name: format!("from_{}", sum.tag.wire),
            source: Source::From,
            ty: self.value_type(&sum.tag.wire),
            nullable: false,
        });
        let c = self.all[i];
        format!(" AND {} = {}", c.name, c.given(self.wire, &at))
    }

    fn place(&self, wire: &str) -> usize {
        let at = self.e.port.columns.iter().position(|c| c.wire == wire);
        at.expect("a key or a state is a column of the row")
    }
}

/// What [`EntityQueries::several`] takes from the statements on one row.
struct SeveralParts<'a> {
    table: &'a str,
    select: &'a str,
    /// The condition after another one that leaves out the rows a delete marked.
    live: &'a str,
    /// The columns of the key.
    keys: &'a str,
    /// The columns of an id in the stores' own tables.
    own: &'a [String],
    /// What an insert returns where the store numbers the rows.
    moved: Option<&'a (String, ResultColumn)>,
    /// A next id, where one says nothing of another.
    next: Option<NextId>,
}

/// The cells of one of several rows, in a statement on them.
struct Cells(Vec<Source>);

impl Cells {
    /// The text of a row that is of `source`.
    fn text(&mut self, source: Source) -> String {
        let at = (self.0.iter().position(|s| *s == source)).unwrap_or_else(|| {
            self.0.push(source);
            self.0.len() - 1
        });
        format!("(rdra_row.cells->>{at})")
    }
}

impl EntityQueries<'_> {
    fn several(&self, batch: Batch, parts: SeveralParts<'_>) -> Several {
        let SeveralParts { table, live, .. } = parts;
        let keys = &self.e.port.key.parts;
        // The statement `write` makes of the rows it is told to read from, and of their cells.
        let query = |what: &str, result, write: &dyn Fn(&str, &mut Cells) -> String| {
            let mut b = self.query();
            let at = b.argument("rows", ValueType::Text);
            let mut cells = Cells(Vec::new());
            let from = format!("jsonb_array_elements({at}::text::jsonb) AS rdra_row(cells)");
            let sql = write(&from, &mut cells);
            let cardinality = match (self.wire, &result) {
                (Wire::Sqlc, None) => Cardinality::Written,
                _ => Cardinality::Many,
            };
            let result = result.unwrap_or_else(|| match self.wire {
                Wire::Sqlc => Vec::new(),
                _ => vec![found()],
            });
            SeveralQuery {
                query: b.done(format!("{}_{what}", self.name), cardinality, sql, result),
                cells: cells.0,
                looked_up: None,
            }
        };
        let returning = match self.wire {
            Wire::Sqlc => String::new(),
            _ => format!(" RETURNING {}", one(self.wire)),
        };
        // A cell is a text already.
        let given =
            |c: &StoreColumn, at: &str| c.write.replacen("{}::text", "{}", 1).replace("{}", at);
        let find = |what: &str, select: &str, result: Vec<ResultColumn>, lock: &str| {
            query(what, Some(result), &|from, cells| {
                let ids: Vec<String> = (self.key.iter().enumerate())
                    .map(|(i, c)| given(c, &cells.text(Source::Key(i))))
                    .collect();
                let found = match self.key.as_slice() {
                    // An array, so that the planner looks each id up in the index.
                    [c] => format!(
                        "{table}.{} = ANY (ARRAY(SELECT {} FROM {from}))",
                        c.name, ids[0]
                    ),
                    several => {
                        let names: Vec<String> = several
                            .iter()
                            .map(|c| format!("{table}.{}", c.name))
                            .collect();
                        format!(
                            "({}) IN (SELECT {} FROM {from})",
                            names.join(", "),
                            ids.join(", ")
                        )
                    }
                };
                format!("{select} WHERE {found}{live}{}{lock}", self.ordered(table))
            })
        };
        let buried = |cells: &mut Cells, own: &dyn Fn(usize) -> Source| -> String {
            let same: Vec<String> = (parts.own.iter().enumerate())
                .map(|(i, column)| match i < keys.len() {
                    true => {
                        let text = self.key[i].canonical.as_deref().unwrap_or("{}");
                        format!("{column} = {}", text.replace("{}", &cells.text(own(i))))
                    }
                    false => format!("{column} = ''"),
                })
                .collect();
            format!(
                "entity = {} AND {}",
                literal(&self.e.port.entity),
                same.join(" AND ")
            )
        };
        let own = |i: usize| Source::Column(self.place(&keys[i].wire));
        let lookups = (self.e.lookups.iter())
            .map(|f| {
                let i = self.place(&f.wire);
                let c = self.all[i];
                let found = query(
                    &format!("by_{}_many", f.wire),
                    Some(self.row()),
                    &|from, cells| {
                        // An array, as for the ids.
                        format!(
                            "{} WHERE {table}.{} = ANY (ARRAY(SELECT {} FROM {from})){}{live}{}{}",
                            parts.select,
                            c.name,
                            given(c, &cells.text(Source::Value)),
                            self.counting(f),
                            self.ordered(table),
                            for_found(self.e, f, self.dialect)
                        )
                    },
                );
                SeveralQuery {
                    looked_up: Some(i),
                    ..found
                }
            })
            .collect();
        Several {
            lookups,
            hold: self.e.hold_many.then(|| {
                let select = format!("SELECT {} FROM {table}", one(self.wire));
                find("hold_many", &select, vec![found()], for_update(self.dialect))
            }),
            load: (batch.load)
                .then(|| find("load_many", parts.select, self.row(), for_write(self.dialect))),
            read: (batch.read && self.e.read).then(|| find("read_many", parts.select, self.row(), for_read(self.dialect))),
            insert: batch.insert.then(|| {
                let result = parts.moved.map(|(_, moved)| vec![moved.clone()]);
                query("insert_many", result, &|from, cells| {
                    let written = (self.all.iter().enumerate()).filter(|(_, c)| c.computed.is_none());
                    let (names, values): (Vec<&str>, Vec<String>) = written
                        .map(|(i, c)| (c.name.as_str(), given(c, &cells.text(Source::Column(i)))))
                        .unzip();
                    let new = match self.e.buries {
                        true => format!(
                            " WHERE NOT EXISTS (SELECT 1 FROM rdra_deleted WHERE {})",
                            buried(cells, &own)
                        ),
                        false => String::new(),
                    };
                    let returning = match parts.moved {
                        Some((moved, _)) => format!(" RETURNING {moved}"),
                        None => returning.clone(),
                    };
                    format!(
                        "INSERT INTO {table} ({}) SELECT {} FROM {from}{new} ON CONFLICT ({}) DO NOTHING{returning}",
                        names.join(", "),
                        values.join(", "),
                        parts.keys
                    )
                })
            }),
            reused: (batch.insert && self.e.buries).then(|| {
                query("reused_many", Some(vec![found()]), &|from, cells| {
                    format!(
                        "SELECT {} FROM rdra_deleted, {from} WHERE {}",
                        one(self.wire),
                        buried(cells, &own)
                    )
                })
            }),
            update: (batch.update && self.e.update).then(|| {
                query("update_many", None, &|from, cells| {
                    let mut set: Vec<String> = Vec::new();
                    for (i, f) in self.e.port.columns.iter().enumerate() {
                        let c = self.all[i];
                        if c.computed.is_none() && !keys.iter().any(|k| k.wire == f.wire) {
                            let value = given(c, &cells.text(Source::Column(i)));
                            set.push(format!("{} = {value}", c.name));
                        }
                    }
                    if set.is_empty() {
                        set.push(format!("{0} = {table}.{0}", self.key[0].name));
                    }
                    let mut same: Vec<String> = (self.key.iter().enumerate())
                        .map(|(i, c)| {
                            let id = given(c, &cells.text(own(i)));
                            format!("{table}.{} = {id}", c.name)
                        })
                        .collect();
                    if let Some(sum) = self.e.sum {
                        let c = self.all[self.place(&sum.tag.wire)];
                        let from = given(c, &cells.text(Source::From));
                        same.push(format!("{table}.{} = {from}", c.name));
                    }
                    format!(
                        "UPDATE {table} SET {} FROM {from} WHERE {}{live}{returning}",
                        set.join(", "),
                        same.join(" AND ")
                    )
                })
            }),
            next_ids: parts.next.filter(|_| batch.number).map(|next| {
                let mut b = self.query();
                let count = b.argument("count", ValueType::Text);
                let id = &self.e.port.key.parts[0].wire;
                let rows = format!("generate_series(1, {count}::text::integer)");
                let from = match next.from.strip_prefix(" FROM ") {
                    Some(digits) => format!("{rows} n, {digits} GROUP BY n"),
                    None => rows,
                };
                let sql = format!("SELECT {} AS {} FROM {from}", next.value, self.key[0].name);
                let result = vec![ResultColumn {
                    name: id.clone(),
                    ty: self.value_type(id),
                    nullable: false,
                }];
                b.done(format!("{}_next_ids", self.name), Cardinality::Many, sql, result)
            }),
        }
    }
}

/// [`next_id`] where one id says nothing of the next: a sequence's, a UUID or a ULID. The
/// highest number plus one is the same for every row of a statement.
fn next_ids(
    domain: &DomainModel,
    e: &EntityStore<'_>,
    column: &StoreColumn,
    sequence: Option<&str>,
    wire: Wire,
) -> Option<NextId> {
    if !e.numbers {
        return None;
    }
    let next = next_id(domain, Dialect::Postgres, "", column, sequence, e, wire);
    let own = ["nextval(", "gen_random_uuid(", "string_agg("];
    own.iter()
        .any(|f| next.value.starts_with(f))
        .then_some(next)
}

pub(super) fn statements(
    domain: &DomainModel,
    tables: &StoreTables,
    own: &Own,
    e: &EntityStore<'_>,
    wire: Wire,
) -> Statements {
    let dialect = tables.dialect;
    let StoreTable {
        name,
        columns,
        marker,
    } = &tables.tables[&e.port.entity];
    let marker = marker.as_ref();
    // A row that a delete marked is gone for every statement but the insert, which its id stops.
    let live = marker.map_or(String::new(), |m| format!(" AND {}", m.live));
    let of = |wire: &str| -> &StoreColumn { &columns[wire] };
    let key = &e.port.key.parts;
    let one = one(wire);
    let q = EntityQueries {
        e,
        name: snake(&e.port.entity),
        all: e.port.columns.iter().map(|c| of(&c.wire)).collect(),
        key: key.iter().map(|k| of(&k.wire)).collect(),
        dialect,
        wire,
    };
    let named = |what: &str| format!("{}_{what}", q.name);
    let keys: Vec<&str> = q.key.iter().map(|c| c.name.as_str()).collect();
    let keys = keys.join(", ");
    let reads: Vec<String> = q.all.iter().map(|c| q.read(c)).collect();
    let select = format!("SELECT {} FROM {name}", reads.join(", "));
    let ordered = q.ordered(name);
    let row = || q.row();
    let by_id = |what: &str, lock: &str| {
        let mut b = q.query();
        let at = q.by_id(&mut b);
        let sql = format!("{select} WHERE {at}{live}{lock}");
        b.done(named(what), Cardinality::Optional, sql, row())
    };

    let load = by_id("load", for_write(dialect));
    let read = (e.read && dialect == Dialect::Postgres).then(|| by_id("read", for_read(dialect)));
    let hold = (e.hold && dialect == Dialect::Postgres).then(|| {
        let mut b = q.query();
        let at = q.by_id(&mut b);
        let sql = format!(
            "SELECT {one} FROM {name} WHERE {at}{live}{}",
            for_update(dialect)
        );
        b.done(named("hold"), Cardinality::Optional, sql, vec![found()])
    });
    let lock = (e.whole || !e.guarded.is_empty())
        .then(|| lock_table(dialect, name))
        .flatten()
        .map(|sql| {
            q.query()
                .done(named("lock_table"), Cardinality::Exec, sql, Vec::new())
        });
    let finders = (e.finders.iter())
        .map(|f| {
            let mut b = q.query();
            let c = of(&f.wire);
            let at = b.bind(QueryParam {
                name: f.wire.clone(),
                source: Source::Value,
                ty: q.value_type(&f.wire),
                nullable: false,
            });
            let counting = q.counting(f);
            let sql = format!(
                "{select} WHERE {} = {}{counting}{live}{ordered}{}",
                c.name,
                c.given(q.wire, &at),
                for_found(e, f, dialect)
            );
            let by = named(&format!("by_{}", f.wire));
            b.done(by, Cardinality::Many, sql, row())
        })
        .collect();

    let mut b = q.query();
    let written = || (q.all.iter().enumerate()).filter(|(_, c)| c.computed.is_none());
    let names: Vec<&str> = written().map(|(_, c)| c.name.as_str()).collect();
    let values: Vec<String> = written()
        .map(|(i, c)| match q.column(&mut b, i) {
            // A `SELECT` takes no type from the table it is inserted into.
            at if e.buries
                && dialect == Dialect::Postgres
                && (wire == Wire::Native || wire == Wire::Sqlx && c.plain) =>
            {
                format!("{at}::{}", c.bare)
            }
            at => at,
        })
        .collect();
    let values = values.join(", ");
    let entity = literal(&e.port.entity);
    let buried = |b: &mut QueryBuilder| -> String {
        let same: Vec<String> = (own_ids(own, key.len()).into_iter().enumerate())
            .map(|(i, column)| match key.get(i) {
                Some(k) => {
                    let from = Source::Column(q.place(&k.wire));
                    format!("{column} = {}", q.own_id(b, i, from))
                }
                None => format!("{column} = ''"),
            })
            .collect();
        format!(
            "FROM rdra_deleted WHERE entity = {entity} AND {}",
            same.join(" AND ")
        )
    };
    // `sqlc` and `reylo` take the type of a value from its column in a `VALUES` alone, so their
    // stores look at the deleted ids after the insert.
    let values_alone = matches!(wire, Wire::Sqlc | Wire::Reylo);
    let looks = dialect == Dialect::Postgres || values_alone;
    let reused = (e.buries && looks).then(|| {
        let mut b = q.query();
        let sql = format!("SELECT {one} {}", buried(&mut b));
        b.done(named("reused"), Cardinality::Optional, sql, vec![found()])
    });
    let source = if e.buries && !values_alone {
        let buried = buried(&mut b);
        format!("SELECT {values} WHERE NOT EXISTS (SELECT 1 {buried})")
    } else {
        format!("VALUES ({values})")
    };
    let sequence = sequence(domain, tables, e).map(|(name, _)| name);
    let sequence = sequence.as_deref();
    // An id the sequence did not give moves it on, and no other does: a `setval` on every insert
    // would move it back where another call took an id since, and one below its first is an error.
    let none = first(domain, e) - 1;
    let returned = sequence.map(|s| {
        let moved = format!("(CASE WHEN {keys} > COALESCE(pg_sequence_last_value({s}::regclass), {none}) THEN setval({s}, {keys}) END)");
        let moves = |ty, nullable| ResultColumn {
            name: "moved".to_string(),
            ty,
            nullable,
        };
        match wire {
            Wire::Text => (format!("{moved}::text"), moves(ValueType::Text, true)),
            Wire::Native | Wire::Sqlx | Wire::Reylo => (
                format!("{moved} IS NOT NULL AS moved"),
                moves(ValueType::Bool, false),
            ),
            // `sqlc` finds no type for it without the cast.
            Wire::Sqlc => (
                format!("({moved} IS NOT NULL)::boolean AS moved"),
                moves(ValueType::Bool, false),
            ),
        }
    });
    // `sqlc` has a method that counts the rows a statement wrote.
    let writes = |b: QueryBuilder, what: &str, sql: String| match wire {
        Wire::Sqlc => b.done(named(what), Cardinality::Written, sql, Vec::new()),
        _ => {
            let sql = format!("{sql} RETURNING {one}");
            b.done(named(what), Cardinality::Optional, sql, vec![found()])
        }
    };
    let sql = format!(
        "INSERT INTO {name} ({}) {source} ON CONFLICT ({keys}) DO NOTHING",
        names.join(", ")
    );
    let several = match dialect {
        Dialect::Postgres if e.several() => q.several(
            e.batch.unwrap_or_default(),
            SeveralParts {
                table: name,
                select: &select,
                live: &live,
                keys: &keys,
                own: &own_ids(own, key.len()),
                moved: returned.as_ref(),
                next: next_ids(domain, e, q.key[0], sequence, wire),
            },
        ),
        _ => Several::default(),
    };
    let insert = match returned {
        None => writes(b, "insert", sql),
        Some((returning, returned)) => b.done(
            named("insert"),
            Cardinality::Optional,
            format!("{sql} RETURNING {returning}"),
            vec![returned],
        ),
    };

    let mut b = q.query();
    let mut set: Vec<String> = Vec::new();
    for (i, field) in e.port.columns.iter().enumerate() {
        if q.all[i].computed.is_none() && !key.iter().any(|k| k.wire == field.wire) {
            set.push(format!("{} = {}", q.all[i].name, q.column(&mut b, i)));
        }
    }
    if set.is_empty() {
        set.push(format!("{0} = {0}", q.key[0].name));
    }
    let same: Vec<String> = (key.iter().zip(&q.key))
        .map(|(k, c)| format!("{} = {}", c.name, q.column(&mut b, q.place(&k.wire))))
        .collect();
    let sql = format!(
        "UPDATE {name} SET {} WHERE {}{live}{}",
        set.join(", "),
        same.join(" AND "),
        q.still(&mut b)
    );
    let update = writes(b, "update", sql);
    let mut b = q.query();
    let at = q.by_id(&mut b);
    let gone = match marker {
        Some(m) => format!("UPDATE {name} SET {} WHERE {at}{live}", m.set),
        None => format!("DELETE FROM {name} WHERE {at}"),
    };
    let sql = format!("{gone}{}", q.still(&mut b));
    let delete = writes(b, "delete", sql);
    let bury = e.buries.then(|| {
        let mut b = q.query();
        let ids: Vec<String> = (0..own.deleted.unwrap_or(0))
            .map(|i| match key.get(i) {
                Some(_) => q.own_id(&mut b, i, Source::Key(i)),
                None => "''".to_string(),
            })
            .collect();
        b.done(
            named("bury"),
            Cardinality::Exec,
            format!(
                "INSERT INTO rdra_deleted (entity, {}) VALUES ({entity}, {}){}",
                id_columns(own.deleted.unwrap_or(0)),
                ids.join(", "),
                // A row whose mark was cleared by hand can be deleted again.
                marker.map_or("", |_| " ON CONFLICT DO NOTHING")
            ),
            Vec::new(),
        )
    });
    let next = next_id(domain, dialect, name, q.key[0], sequence, e, wire);
    let next_id = q.query().done(
        named("next_id"),
        Cardinality::One,
        match wire {
            Wire::Text => format!("SELECT {}{}", next.value, next.from),
            Wire::Native | Wire::Sqlx | Wire::Sqlc | Wire::Reylo => {
                format!("SELECT {} AS {}{}", next.value, q.key[0].name, next.from)
            }
        },
        vec![ResultColumn {
            name: key[0].wire.clone(),
            ty: q.value_type(&key[0].wire),
            nullable: false,
        }],
    );

    Statements {
        load,
        read,
        hold,
        lock,
        finders,
        all: q.query().done(
            named("all"),
            Cardinality::Many,
            match marker {
                Some(m) => format!("{select} WHERE {}{ordered}", m.live),
                None => format!("{select}{ordered}"),
            },
            row(),
        ),
        insert,
        reused,
        next_id,
        update,
        delete,
        bury,
        several,
    }
}

fn own_ids(own: &Own, key: usize) -> Vec<String> {
    (1..=own.deleted.unwrap_or(key))
        .map(|i| format!("id_{i}"))
        .collect()
}

/// The parameter `{}` as a value of the stores' own tables, whose columns are texts.
fn own_text(dialect: Dialect, wire: Wire) -> &'static str {
    match (dialect, wire) {
        (Dialect::Postgres, Wire::Text) => "{}::text",
        _ => "{}",
    }
}

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The sequence that numbers the ids of `e` in PostgreSQL: the column's own, or one of the stores'
/// tables. Counting from the highest id would set every two transactions that create a row
/// against each other.
fn sequence(
    domain: &DomainModel,
    tables: &StoreTables,
    e: &EntityStore<'_>,
) -> Option<(String, bool)> {
    if tables.dialect != Dialect::Postgres
        || !e.numbers
        || domain.id_repr(&e.port.key.ty) != Scalar::Int
    {
        return None;
    }
    let table = &tables.tables[&e.port.entity];
    let key = &e.port.key.parts[0].wire;
    let own = !table.columns[key].identity;
    Some((
        if own {
            literal(&sequence_name(&table.name))
        } else {
            format!(
                "pg_get_serial_sequence({}, {})",
                literal(&table.name),
                literal(key)
            )
        },
        own,
    ))
}

/// The lowest number the store gives a row.
fn first(domain: &DomainModel, e: &EntityStore<'_>) -> i64 {
    domain.numbering(&e.port.key.ty).map_or(1, |n| n.first)
}

/// Of a quoted table name.
fn sequence_name(table: &str) -> String {
    format!("{}_rdra_id\"", table.trim_end_matches('"'))
}

/// The value that a store selects as the id of a new row.
struct NextId {
    value: String,
    /// ` FROM ..`, for a value that reads rows made for it.
    from: &'static str,
}

/// A ULID of the rows 0 to 25 of `i`, a digit each: ten of the time, the highest first, and
/// sixteen of five random bits, which the server's UUIDs have in their first byte.
const POSTGRES_ULID: &str = "string_agg(substr('0123456789ABCDEFGHJKMNPQRSTVWXYZ', 1 + (CASE WHEN i < 10 THEN ((extract(epoch FROM now()) * 1000)::bigint >> (45 - 5 * i)) & 31 ELSE get_byte(uuid_send(gen_random_uuid()), 0) & 31 END)::integer, 1), '' ORDER BY i)::text";

/// The same in one row, since SQLite does not promise the order of an aggregate.
fn sqlite_ulid() -> NextId {
    let time = (0..10).map(|i| format!("substr(d, 1 + ((ms >> {}) & 31), 1)", 45 - 5 * i));
    let random = (0..16).map(|_| "substr(d, 1 + (random() & 31), 1)".to_string());
    let digits: Vec<String> = time.chain(random).collect();
    NextId {
        value: format!("upper({})", digits.join(" || ")),
        from: " FROM (SELECT '0123456789ABCDEFGHJKMNPQRSTVWXYZ' AS d, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) AS ms) AS t",
    }
}

/// The next id of `e`: a sequence's value, or one more than the highest number; a UUID for a text
/// that has room for one, or a ULID.
fn next_id(
    domain: &DomainModel,
    dialect: Dialect,
    table: &str,
    column: &StoreColumn,
    sequence: Option<&str>,
    e: &EntityStore<'_>,
    wire: Wire,
) -> NextId {
    let alone = |value: String| NextId { value, from: "" };
    let int = domain.id_repr(&e.port.key.ty) == Scalar::Int;
    let ty = match wire {
        Wire::Native | Wire::Sqlx | Wire::Reylo if int => column.bare.as_str(),
        Wire::Sqlc if int && dialect == Dialect::Postgres => "BIGINT",
        Wire::Sqlc if int => "INTEGER",
        _ => "TEXT",
    };
    if let Some(sequence) = sequence {
        return alone(format!("nextval({sequence})::{}", ty.to_lowercase()));
    }
    let numbering = domain.numbering(&e.port.key.ty);
    let issue = numbering.map_or(Issue::Number, |n| n.issue);
    if issue == Issue::Ulid {
        return match dialect {
            Dialect::Postgres => NextId {
                value: POSTGRES_ULID.to_string(),
                from: " FROM generate_series(0, 25) i",
            },
            Dialect::Sqlite => sqlite_ulid(),
        };
    }
    let width = numbering.map_or(1, |n| n.width);
    if !int && width <= UUID_LENGTH && column.length.is_none_or(|n| n as usize >= UUID_LENGTH) {
        return alone(match dialect {
            Dialect::Postgres => "gen_random_uuid()::text".to_string(),
            Dialect::Sqlite => "lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' || substr(hex(randomblob(2)), 2) || '-' || substr('89ab', 1 + (abs(random()) % 4), 1) || substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))".to_string(),
        });
    }
    let number = |c: &str| match dialect {
        Dialect::Postgres => {
            format!("CASE WHEN {c}::text ~ '^[0-9]{{1,18}}$' THEN {c}::text::bigint END")
        }
        Dialect::Sqlite => {
            format!("CASE WHEN {c} NOT GLOB '*[^0-9]*' THEN CAST({c} AS INTEGER) END")
        }
    };
    let highest = if int {
        column.name.clone()
    } else {
        number(&column.name)
    };
    let mut after = vec![format!(
        "COALESCE((SELECT max({highest}) FROM {table}), 0) + 1"
    )];
    if e.buries {
        after.push(format!(
            "COALESCE((SELECT max({}) FROM rdra_deleted WHERE entity = {}), 0) + 1",
            number("id_1"),
            literal(&e.port.entity)
        ));
    }
    if first(domain, e) > 1 {
        after.push(first(domain, e).to_string());
    }
    let next = match (after.as_slice(), dialect) {
        ([one], _) => one.clone(),
        (many, Dialect::Postgres) => format!("greatest({})", many.join(", ")),
        (many, Dialect::Sqlite) => format!("max({})", many.join(", ")),
    };
    let next = match dialect {
        _ if width == 1 => next,
        Dialect::Postgres => format!(
            "to_char({next}, 'FM{}{}')",
            "9".repeat(18 - width),
            "0".repeat(width)
        ),
        Dialect::Sqlite => format!("printf('%0{width}d', {next})"),
    };
    alone(format!("CAST({next} AS {ty})"))
}

/// The tables of the tests, one statement each: no rule but the primary key, since the tests
/// store rows without their parents and rows that break a rule.
pub(super) fn test_tables(tables: &StoreTables, service: &Service<'_>) -> Vec<String> {
    let mut out = tables.types.clone();
    for e in &service.entities {
        let StoreTable { name, columns, .. } = &tables.tables[&e.port.entity];
        let mut lines: Vec<String> = (e.port.columns.iter())
            .map(|f| {
                let c = &columns[&f.wire];
                let generated = match &c.computed {
                    Some(sql) => format!(" GENERATED ALWAYS AS ({sql}) STORED"),
                    None if c.identity => " GENERATED BY DEFAULT AS IDENTITY".to_string(),
                    None => String::new(),
                };
                format!("{} {}{generated}", c.name, c.bare)
            })
            .collect();
        let keys = e
            .port
            .key
            .parts
            .iter()
            .map(|k| columns[&k.wire].name.clone());
        lines.push(format!(
            "PRIMARY KEY ({})",
            keys.collect::<Vec<_>>().join(", ")
        ));
        out.push(format!("CREATE TABLE {name} ({})", lines.join(", ")));
    }
    out
}

/// The table of an entity that no store is of, for a test that reads it. It has no key.
pub(in super::super) fn test_table(
    domain: &DomainModel,
    tables: &StoreTables,
    entity: &str,
) -> String {
    let StoreTable { name, columns, .. } = &tables.tables[entity];
    let lines = domain.flat_row(entity).1.iter().map(|f| {
        let c = &columns[&f.wire];
        match &c.computed {
            Some(sql) => format!("{} {} GENERATED ALWAYS AS ({sql}) STORED", c.name, c.bare),
            None => format!("{} {}", c.name, c.bare),
        }
    });
    let lines: Vec<String> = lines.collect();
    let kind = match tables.dialect {
        Dialect::Postgres => "TEMPORARY TABLE",
        Dialect::Sqlite => "TABLE",
    };
    format!("CREATE {kind} {name} ({})", lines.join(", "))
}

/// What empties them and the stores' own.
pub(super) fn empty_tables(tables: &StoreTables, service: &Service<'_>, own: &Own) -> Vec<String> {
    // PostgreSQL's are the session's temporary tables, so nothing else can be meant.
    let schema = match tables.dialect {
        Dialect::Postgres => "pg_temp.",
        Dialect::Sqlite => "",
    };
    let own = own.names().into_iter().map(str::to_string);
    (service.entities.iter())
        .map(|e| tables.tables[&e.port.entity].name.clone())
        .chain(own)
        .map(|name| format!("DELETE FROM {schema}{name}"))
        .collect()
}
