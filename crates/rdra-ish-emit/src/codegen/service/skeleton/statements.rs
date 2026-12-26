//! The SQL statements of the generated stores, the same in every language: a store prints each
//! with its parameters, in the order the statement has them.

use super::super::super::ir::{DomainModel, Scalar};
use super::super::{EntityStore, Service};
use crate::sql::{Dialect, StoreColumn, StoreTable, StoreTables};

/// What a parameter holds, by the names of the store's member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Param {
    /// The column of `row`, by its place in the entity's columns.
    Column(usize),
    /// The column of the key held by `id`, by its place in the key.
    Key(usize),
    Value,
    From,
}

pub(super) struct Statement {
    /// One that runs first and takes no parameter.
    pub before: Option<String>,
    pub sql: String,
    pub params: Vec<Param>,
}

/// The statements of one entity's store.
pub(super) struct Statements {
    pub load: Statement,
    /// Loads a row its use case leaves as it is: `None` where `load` holds nothing more.
    pub read: Option<Statement>,
    /// Keeps rows from being added below a row: `None` where nothing needs it.
    pub hold: Option<Statement>,
    /// One per finder.
    pub finders: Vec<Statement>,
    pub all: Statement,
    pub insert: Statement,
    /// Finds the id of the row just inserted among the deleted ones. `insert` waits for a call that
    /// is deleting its row, and saw the deleted ids as they were before.
    pub reused: Option<Statement>,
    /// Of the ids the store numbers: the next one, as text.
    pub next_id: String,
    pub update: Statement,
    pub delete: Statement,
    /// Keeps the id of the row that `delete` deleted.
    pub bury: Statement,
}

/// The tables of the stores themselves, and how many `id_<n>` columns each has.
pub(super) struct Own {
    /// The ids of deleted rows.
    pub deleted: Option<usize>,
    pub marks: Option<usize>,
    pub events: Option<usize>,
}

/// The columns an id takes: one per column of its key.
pub(super) fn id_width(domain: &DomainModel, ty: &str) -> usize {
    domain.id_parts(ty).map_or(1, <[_]>::len)
}

impl Own {
    pub fn new(domain: &DomainModel, service: &Service<'_>) -> Self {
        let marks = domain.marks.iter().map(|m| id_width(domain, &m.id_ty));
        let events = domain.events.iter().map(|e| {
            let widths = e.fields.iter().map(|f| id_width(domain, &f.id_ty));
            widths.sum::<usize>()
        });
        Self {
            deleted: (service.entities.iter())
                .filter(|e| e.delete)
                .map(|e| e.port.key.parts.len())
                .max(),
            marks: marks.max(),
            events: events.max(),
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
            own.then(|| format!("CREATE SEQUENCE IF NOT EXISTS {name}"))
        });
        sequences.chain(own.into_iter().flatten()).collect()
    }

    fn names(&self) -> Vec<&'static str> {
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

/// The statements that write and read the run marks and the events. The parameters of each are
/// texts in the order its comment gives.
pub(super) struct RunStatements {
    /// Use case, entity, id.
    pub step: String,
    /// Use case, entity, id.
    pub unmark: String,
    /// Use case, entity, id, step.
    pub mark: String,
    /// Reads use case, entity, step, id.
    pub marks: String,
    /// Event, id.
    pub record: String,
    /// Event, id.
    pub has: String,
    /// Reads event, id.
    pub events: String,
}

pub(super) fn run_statements(own: &Own, dialect: Dialect) -> RunStatements {
    let (marks, events) = (own.marks.unwrap_or(0), own.events.unwrap_or(0));
    let same = |first: &[&str], n: usize| -> String {
        let columns = (first.iter().map(|c| (*c).to_string()))
            .chain((1..=n).map(|i| format!("id_{i}")))
            .enumerate()
            .map(|(i, c)| format!("{c} = {}", text(dialect, i)));
        columns.collect::<Vec<_>>().join(" AND ")
    };
    let texts = |n: usize| -> String {
        let all: Vec<String> = (0..n).map(|i| text(dialect, i)).collect();
        all.join(", ")
    };
    let with_ids = |first: &str, n: usize| match n {
        0 => first.to_string(),
        n => format!("{first}, {}", id_columns(n)),
    };
    let mark = same(&["usecase", "entity"], marks);
    RunStatements {
        step: format!(
            "SELECT CAST(step AS TEXT) FROM rdra_run_mark WHERE {mark}{}",
            for_update(dialect)
        ),
        unmark: format!("DELETE FROM rdra_run_mark WHERE {mark}"),
        mark: format!(
            "INSERT INTO rdra_run_mark ({}, step) VALUES ({}, CAST({} AS INTEGER))",
            with_ids("usecase, entity", marks),
            texts(marks + 2),
            text(dialect, marks + 2)
        ),
        marks: format!(
            "SELECT {} FROM rdra_run_mark ORDER BY {}",
            with_ids("usecase, entity, CAST(step AS TEXT)", marks),
            with_ids("usecase, entity", marks)
        ),
        record: format!(
            "INSERT INTO rdra_event ({}) VALUES ({})",
            with_ids("event", events),
            texts(events + 1)
        ),
        has: format!(
            "SELECT '1' FROM rdra_event WHERE {} LIMIT 1",
            same(&["event"], events)
        ),
        events: format!(
            "SELECT {} FROM rdra_event ORDER BY seq",
            with_ids("event", events)
        ),
    }
}

/// The `i`-th parameter from 0, which is text.
fn text(dialect: Dialect, i: usize) -> String {
    match dialect {
        Dialect::Postgres => format!("${}::text", i + 1),
        // Each parameter stands once in its statement, in order.
        Dialect::Sqlite => "?".to_string(),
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

fn for_update(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => " FOR UPDATE",
        Dialect::Sqlite => "",
    }
}

struct Builder {
    dialect: Dialect,
    params: Vec<Param>,
}

impl Builder {
    fn bind(&mut self, param: Param, write: &str) -> String {
        let at = match self.dialect {
            Dialect::Postgres => format!("${}", self.params.len() + 1),
            Dialect::Sqlite => "?".to_string(),
        };
        self.params.push(param);
        write.replace("{}", &at)
    }

    fn done(self, sql: String) -> Statement {
        Statement {
            before: None,
            sql,
            params: self.params,
        }
    }
}

pub(super) fn statements(
    domain: &DomainModel,
    tables: &StoreTables,
    own: &Own,
    e: &EntityStore<'_>,
) -> Statements {
    let dialect = tables.dialect;
    let new = || Builder {
        dialect,
        params: Vec::new(),
    };
    let StoreTable { name, columns } = &tables.tables[&e.port.entity];
    let of = |wire: &str| -> &StoreColumn { &columns[wire] };
    let all: Vec<&StoreColumn> = e.port.columns.iter().map(|c| of(&c.wire)).collect();
    let key = &e.port.key.parts;
    let keys: Vec<&str> = key.iter().map(|k| of(&k.wire).name.as_str()).collect();
    let keys = keys.join(", ");
    let reads: Vec<&str> = all.iter().map(|c| c.read.as_str()).collect();
    let select = format!("SELECT {} FROM {name}", reads.join(", "));
    let ordered = format!(" ORDER BY {keys}");
    let place = |wire: &str| {
        let at = e.port.columns.iter().position(|c| c.wire == wire);
        at.expect("a key column is a column of the row")
    };
    let by_id = |b: &mut Builder| -> String {
        let same = key.iter().enumerate().map(|(i, k)| {
            let c = of(&k.wire);
            format!("{} = {}", c.name, b.bind(Param::Key(i), &c.write))
        });
        same.collect::<Vec<_>>().join(" AND ")
    };
    let still = |b: &mut Builder| -> String {
        let Some(sum) = e.sum else {
            return String::new();
        };
        let c = of(&sum.tag.wire);
        if e.unread {
            let any = b.bind(Param::From, text_of(dialect));
            let at = b.bind(Param::From, &c.write);
            format!(" AND ({any} IS NULL OR {} = {at})", c.name)
        } else {
            format!(" AND {} = {}", c.name, b.bind(Param::From, &c.write))
        }
    };

    let mut b = new();
    let at = by_id(&mut b);
    let load = b.done(format!("{select} WHERE {at}{}", for_write(dialect)));
    let read = (e.read && dialect == Dialect::Postgres).then(|| {
        let mut b = new();
        let at = by_id(&mut b);
        b.done(format!("{select} WHERE {at}{}", for_read(dialect)))
    });
    let hold = (e.hold && dialect == Dialect::Postgres).then(|| {
        let mut b = new();
        let at = by_id(&mut b);
        b.done(format!(
            "SELECT '1' FROM {name} WHERE {at}{}",
            for_update(dialect)
        ))
    });
    let finders = (e.finders.iter())
        .map(|f| {
            let mut b = new();
            let c = of(&f.wire);
            let at = b.bind(Param::Value, &c.write);
            let found = b.done(format!(
                "{select} WHERE {} = {at}{ordered}{}",
                c.name,
                for_read(dialect)
            ));
            let guarded = e.guarded.contains(&f.wire);
            Statement {
                before: guarded.then(|| lock_table(dialect, name)).flatten(),
                ..found
            }
        })
        .collect();

    let mut b = new();
    let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
    let values: Vec<String> = (all.iter().enumerate())
        .map(|(i, c)| b.bind(Param::Column(i), &c.write))
        .collect();
    let values = values.join(", ");
    let entity = literal(&e.port.entity);
    let buried = |b: &mut Builder| -> String {
        let same: Vec<String> = (own_ids(own, key.len()).into_iter().enumerate())
            .map(|(i, column)| match key.get(i) {
                Some(k) => {
                    let write = text_of(dialect);
                    format!(
                        "{column} = {}",
                        b.bind(Param::Column(place(&k.wire)), write)
                    )
                }
                None => format!("{column} = ''"),
            })
            .collect();
        format!(
            "FROM rdra_deleted WHERE entity = {entity} AND {}",
            same.join(" AND ")
        )
    };
    let reused = (e.delete && dialect == Dialect::Postgres).then(|| {
        let mut b = new();
        let buried = buried(&mut b);
        b.done(format!("SELECT '1' {buried}"))
    });
    let source = if e.delete {
        let buried = buried(&mut b);
        format!("SELECT {values} WHERE NOT EXISTS (SELECT 1 {buried})")
    } else {
        format!("VALUES ({values})")
    };
    let sequence = sequence(domain, tables, e).map(|(name, _)| name);
    let sequence = sequence.as_deref();
    // An id the sequence did not give moves it on.
    let returning = sequence.map_or("'1'".to_string(), |s| {
        format!("(CASE WHEN {keys} > COALESCE(pg_sequence_last_value({s}::regclass), 0) THEN setval({s}, {keys}) END)::text")
    });
    let insert = b.done(format!(
        "INSERT INTO {name} ({}) {source} ON CONFLICT ({keys}) DO NOTHING RETURNING {returning}",
        names.join(", ")
    ));

    let mut b = new();
    let mut set: Vec<String> = Vec::new();
    for (i, (field, c)) in e.port.columns.iter().zip(&all).enumerate() {
        if !key.iter().any(|k| k.wire == field.wire) {
            set.push(format!(
                "{} = {}",
                c.name,
                b.bind(Param::Column(i), &c.write)
            ));
        }
    }
    if set.is_empty() {
        let c = of(&key[0].wire);
        set.push(format!("{0} = {0}", c.name));
    }
    let same: Vec<String> = (key.iter())
        .map(|k| {
            let c = of(&k.wire);
            let at = b.bind(Param::Column(place(&k.wire)), &c.write);
            format!("{} = {at}", c.name)
        })
        .collect();
    let guard = still(&mut b);
    let update = b.done(format!(
        "UPDATE {name} SET {} WHERE {}{guard} RETURNING '1'",
        set.join(", "),
        same.join(" AND ")
    ));

    let mut b = new();
    let at = by_id(&mut b);
    let guard = still(&mut b);
    let delete = b.done(format!(
        "DELETE FROM {name} WHERE {at}{guard} RETURNING '1'"
    ));
    let mut b = new();
    let ids: Vec<String> = (0..own.deleted.unwrap_or(0))
        .map(|i| match key.get(i) {
            Some(_) => b.bind(Param::Key(i), text_of(dialect)),
            None => "''".to_string(),
        })
        .collect();
    let bury = b.done(format!(
        "INSERT INTO rdra_deleted (entity, {}) VALUES ({entity}, {})",
        id_columns(own.deleted.unwrap_or(0)),
        ids.join(", ")
    ));

    Statements {
        load,
        read,
        hold,
        finders,
        all: Statement {
            before: e.whole.then(|| lock_table(dialect, name)).flatten(),
            ..new().done(format!("{select}{ordered}"))
        },
        insert,
        reused,
        next_id: next_id(domain, dialect, name, of(&key[0].wire), sequence, e),
        update,
        delete,
        bury,
    }
}

fn own_ids(own: &Own, key: usize) -> Vec<String> {
    (1..=own.deleted.unwrap_or(key))
        .map(|i| format!("id_{i}"))
        .collect()
}

fn text_of(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => "{}::text",
        Dialect::Sqlite => "{}",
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

/// Of a quoted table name.
fn sequence_name(table: &str) -> String {
    format!("{}_rdra_id\"", table.trim_end_matches('"'))
}

/// The next id of `e`: a sequence's value, or one more than the highest number; a UUID for a text
/// that has room for one.
fn next_id(
    domain: &DomainModel,
    dialect: Dialect,
    table: &str,
    column: &StoreColumn,
    sequence: Option<&str>,
    e: &EntityStore<'_>,
) -> String {
    if let Some(sequence) = sequence {
        return format!("SELECT nextval({sequence})::text");
    }
    let int = domain.id_repr(&e.port.key.ty) == Scalar::Int;
    if !int && column.length.is_none_or(|n| n >= 36) {
        return match dialect {
            Dialect::Postgres => "SELECT gen_random_uuid()::text".to_string(),
            Dialect::Sqlite => "SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' || substr(hex(randomblob(2)), 2) || '-' || substr('89ab', 1 + (abs(random()) % 4), 1) || substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))".to_string(),
        };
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
    if e.delete {
        after.push(format!(
            "COALESCE((SELECT max({}) FROM rdra_deleted WHERE entity = {}), 0) + 1",
            number("id_1"),
            literal(&e.port.entity)
        ));
    }
    let next = match (after.as_slice(), dialect) {
        ([one], _) => one.clone(),
        (many, Dialect::Postgres) => format!("greatest({})", many.join(", ")),
        (many, Dialect::Sqlite) => format!("max({})", many.join(", ")),
    };
    format!("SELECT CAST({next} AS TEXT)")
}

/// The tables of the tests, one statement each: no rule but the primary key, since the tests
/// store rows without their parents and rows that break a rule.
pub(super) fn test_tables(tables: &StoreTables, service: &Service<'_>) -> Vec<String> {
    let mut out = tables.types.clone();
    for e in &service.entities {
        let StoreTable { name, columns } = &tables.tables[&e.port.entity];
        let mut lines: Vec<String> = (e.port.columns.iter())
            .map(|f| {
                let c = &columns[&f.wire];
                let identity = if c.identity {
                    " GENERATED BY DEFAULT AS IDENTITY"
                } else {
                    ""
                };
                format!("{} {}{identity}", c.name, c.bare)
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
