//! The service layer in Rust: a `<Entity>Store` trait per entity, `Stores` and `Db` over them,
//! `execute_<action>` per action, the conformance port over a `TestDb`, and `check_stores`.
//!
//! The text is written once, with `.await` and `async` marked: `ASYNC` before a function or a
//! closure, `AWAIT` after a call. [`print`] resolves both.

mod batch;

use super::super::ir::{DomainModel, Field, FieldType};
use super::super::rust::{allow_arguments, clone_of, doc, field_type, fn_ident, ident, key_of};
use super::super::rust::{sum_from, sum_try_from, variant_ident, OPTION, RESULT, STRING};
use super::super::rust_port::{declared, entry_name, id_text, implemented, method_names, params};
use super::super::{snake, string_literal, type_ident, writes};
use super::{
    computed, core, name, raised, sample_rows, tag_enum, ActionPlan, CoreArg, EntityStore, From,
    Member, MoreRows, Service, Source,
};

const VEC: &str = "::std::vec::Vec";
const BOXED: &str = "::std::boxed::Box<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync + 'static>";

/// The names the layer declares, as this module claimed them.
pub(super) struct Names {
    pub db: String,
    pub tx: String,
    pub test_db: String,
    pub stores: String,
    pub runs: String,
    pub port: String,
    pub check: String,
}

pub(super) struct Cx<'d> {
    pub domain: &'d DomainModel,
    pub service: Service<'d>,
    pub names: Names,
    pub asynchronous: bool,
}

/// The service layer of `domain` with its names: `None` for a model with no contract to run.
pub(super) fn cx(domain: &DomainModel) -> Option<Cx<'_>> {
    let service = super::service(domain)?;
    let [db, tx, test_db, stores, runs, port, check] = [
        "Db",
        "StoreTx",
        "TestDb",
        "Stores",
        "RunStore",
        "ServicePort",
        "CheckStores",
    ]
    .map(|n| name(domain, n));
    Some(Cx {
        domain,
        asynchronous: service.port.asynchronous,
        service,
        names: Names {
            db,
            tx,
            test_db,
            stores,
            runs,
            port,
            check: snake(&check),
        },
    })
}

pub(in crate::codegen) fn print(domain: &DomainModel, out: &mut String) {
    let Some(cx) = cx(domain) else {
        return;
    };
    let mut part = String::new();
    cx.print_stores(&mut part);
    cx.print_helpers(&mut part);
    cx.print_batch(&mut part);
    for a in &cx.service.actions {
        cx.print_action(a, &mut part);
    }
    if cx.service.port.harness {
        cx.print_service_port(&mut part);
        cx.print_check(&mut part);
    }
    let resolved = if cx.asynchronous {
        part.replace("ASYNC ", "async ").replace("AWAIT", ".await")
    } else {
        part.replace("ASYNC ", "").replace("AWAIT", "")
    };
    let own = [
        "TxCommit",
        "StoreCheck",
        "TxBatch",
        "TxRows",
        "TxHeld",
        "TxWrite",
    ];
    let resolved = own.iter().fold(resolved, |text, n| {
        text.replace(&format!("@@{n}"), &name(domain, n))
    });
    out.push_str(&resolved.replace("@@S", &writes::name(domain, "S")));
}

/// The snake_case name of `entity` in the methods of its store.
pub(super) fn noun(entity: &str) -> String {
    snake(&type_ident(entity))
}

/// `name`, or `name_` when a parameter of the model has it.
fn free(name: &str, taken: &[String]) -> String {
    let mut name = name.to_string();
    while taken.contains(&name) {
        name.push('_');
    }
    name
}

impl Cx<'_> {
    pub(super) fn store_name(&self, e: &EntityStore<'_>) -> String {
        super::store_name(self.domain, e)
    }

    fn entity(&self, of: &str) -> &EntityStore<'_> {
        (self.service.entities.iter())
            .find(|e| e.port.entity == of)
            .expect("the port names every entity of its methods")
    }

    /// The method that loads a row of `e` by its id for `a`.
    fn load(&self, a: &ActionPlan<'_>, e: &EntityStore<'_>) -> String {
        let noun = noun(&e.port.entity);
        if a.writes(&self.service, e) {
            format!("load_{noun}")
        } else {
            read(e)
        }
    }

    /// A method of a store: `&mut self` in both forms, since it is part of a transaction.
    fn method(&self, name: &str, params: &str, ok: &str) -> String {
        let returns = format!("{RESULT}<{ok}, Self::Error>");
        if self.asynchronous {
            format!("fn {name}(&mut self{params}) -> impl ::core::future::Future<Output = {returns}> + ::core::marker::Send;")
        } else {
            format!("fn {name}(&mut self{params}) -> {returns};")
        }
    }

    fn print_stores(&self, out: &mut String) {
        let Names {
            db,
            tx,
            stores,
            runs,
            ..
        } = &self.names;
        let send = if self.asynchronous {
            [": ::core::marker::Send", " + ::core::marker::Send"]
        } else {
            [""; 2]
        };
        let commit = format!("{RESULT}<(), Self::Error>");
        let commit = if self.asynchronous {
            format!("impl ::core::future::Future<Output = {commit}> + ::core::marker::Send")
        } else {
            commit
        };
        out.push_str("// ── Service: what runs between a call and the store ──\n\n");
        out.push_str(&format!(
            "/// One transaction of the store: every store trait is implemented by it, and what each\n/// reads and writes is part of it.\npub trait {tx}{} {{\n    /// The store's own error.\n    type Error: ::core::convert::Into<{BOXED}>{};\n\n    /// Commits the transaction. One that is dropped without it is rolled back.\n    ///\n    /// # Errors\n    ///\n    /// The store's error when nothing of the transaction was stored.\n    fn commit(self) -> {commit}\n    where\n        Self: ::core::marker::Sized;\n}}\n\n",
            send[0], send[1]
        ));
        for e in &self.service.entities {
            self.print_store(e, out);
        }
        if self.domain.keeps_runs() {
            self.print_runs(out);
        }
        let mut all: Vec<String> = (self.service.entities.iter())
            .map(|e| self.store_name(e))
            .collect();
        if self.domain.keeps_runs() {
            all.push(runs.clone());
        }
        let all = all.join(" + ");
        out.push_str(&format!(
            "/// The stores of one transaction: every type that implements each of them.\npub trait {stores}: {all} {{}}\n\nimpl<T: {all}> {stores} for T {{}}\n\n"
        ));
        // An async transaction is owned: rustc does not prove a future `Send` that holds an async
        // closure over a type with a lifetime of its own (rust-lang/rust#110338).
        let (decl, at) = if self.asynchronous {
            (
                format!("/// It owns its connection, as sqlx's `Transaction<'static, _>` does.\n    type Tx: {stores};"),
                "",
            )
        } else {
            (
                format!("type Tx<'t>: {stores}\n    where\n        Self: 't;"),
                "<'_>",
            )
        };
        let begin = declared(
            self.asynchronous,
            "begin",
            "",
            &format!("{RESULT}<Self::Tx{at}, <Self::Tx{at} as {tx}>::Error>"),
        );
        let isolation = doc(&super::isolation_doc(&self.service), "").replace("/// ", "///\n/// ");
        out.push_str(&format!(
            "/// The database of the service.\n{isolation}pub trait {db} {{\n    /// A transaction. Dropping one that is not committed rolls it back.\n    {decl}\n\n    /// Begins a transaction.\n    ///\n    /// # Errors\n    ///\n    /// The store's error when it cannot.\n    {begin};\n}}\n\n"
        ));
    }

    fn print_store(&self, e: &EntityStore<'_>, out: &mut String) {
        out.push_str(&doc(
            &[format!(
                "Reads and writes the {} rows, inside the transaction that implements it. Each method returns the store's error when the store fails.",
                e.port.entity
            )],
            "",
        ));
        let provided = |m: &Member, id: &str, body: &str| {
            let params = format!(", {id}: {}", m.params[0].1);
            let head = self.method(&m.name, &params, &m.ok);
            format!(
                "{}    {} {{\n        {body}\n    }}\n",
                doc(std::slice::from_ref(&m.doc), "    "),
                head.trim_end_matches(';'),
            )
        };
        let read = e.read.then(|| {
            let body = format!("self.load_{}(id)", noun(&e.port.entity));
            provided(&self.read_member(e), "id", &body)
        });
        let hold = e.hold.then(|| {
            let body = if self.asynchronous {
                format!("::core::future::ready({RESULT}::Ok(()))")
            } else {
                format!("{RESULT}::Ok(())")
            };
            provided(&self.hold_member(e), "_id", &body)
        });
        self.print_members(
            &self.store_name(e),
            &self.store_members(e),
            &((read.into_iter().chain(hold))
                .chain([self.provided_several(e)])
                .collect::<String>()),
            out,
        );
    }

    /// `provided`: the methods with a body, printed already, after the others.
    fn print_members(&self, ty: &str, members: &[Member], provided: &str, out: &mut String) {
        out.push_str(&format!(
            "#[allow(clippy::missing_errors_doc)] // said once above\npub trait {ty}: {} {{\n",
            self.names.tx
        ));
        for m in members {
            let params: String = (m.params.iter())
                .map(|(n, ty)| format!(", {n}: {ty}"))
                .collect();
            out.push_str(&doc(std::slice::from_ref(&m.doc), "    "));
            out.push_str(&format!("    {}\n", self.method(&m.name, &params, &m.ok)));
        }
        out.push_str(provided);
        out.push_str("}\n\n");
    }

    /// The method of the store of `e` that loads a row its use case leaves as it is. Its body
    /// runs `load_..`, so a store may leave it out.
    fn read_member(&self, e: &EntityStore<'_>) -> Member {
        let load = format!("`load_{}`", noun(&e.port.entity));
        Member::new(
            &super::read_doc("`None`", &load),
            &read(e),
            &[("id", format!("&{}", e.port.key.ty))],
            &format!("{OPTION}<{}>", e.port.ty),
        )
    }

    /// The method of the store of `e` that keeps rows from being added below a row. Its body does
    /// nothing, so a store may leave it out.
    fn hold_member(&self, e: &EntityStore<'_>) -> Member {
        let id = format!("&{}", e.port.key.ty);
        Member::new(super::HOLD_DOC, &hold(e), &[("id", id)], "()")
    }

    /// The methods a store of `e` over a database has besides [`Self::store_members`].
    pub(super) fn locking_members(&self, e: &EntityStore<'_>) -> Vec<Member> {
        let read = e.read.then(|| self.read_member(e));
        let hold = e.hold.then(|| self.hold_member(e));
        read.into_iter().chain(hold).collect()
    }

    /// The methods of the store of `e`.
    pub(super) fn store_members(&self, e: &EntityStore<'_>) -> Vec<Member> {
        let (id, row, noun) = (&e.port.key.ty, &e.port.ty, noun(&e.port.entity));
        let from = e.sum.map(|sum| ("from", tag_enum(sum).to_string()));
        let with_from = |first: (&'static str, String)| -> Vec<(&'static str, String)> {
            std::iter::once(first).chain(from.clone()).collect()
        };
        let still = match e.sum {
            Some(sum) => format!("where its `{}` is still `from`", sum.tag.wire),
            None => "where there is one".to_string(),
        };
        let mut out = vec![Member::new(
            "The row with this id. Hold it until the transaction ends (`SELECT .. FOR UPDATE`).",
            &format!("load_{noun}"),
            &[("id", format!("&{id}"))],
            &format!("{OPTION}<{row}>"),
        )];
        for f in &e.finders {
            out.push(Member::new(
                &format!(
                    "Every row whose `{}` is the value. Hold them until the transaction ends.{}{}{}",
                    f.wire,
                    e.changed_doc(f),
                    super::joins_doc(e.guarded.contains(&f.wire)),
                    e.left_out_doc(f)
                ),
                &finder(e, f),
                &[("value", format!("&{}", field_type(&f.ty)))],
                &format!("{VEC}<{row}>"),
            ));
        }
        out.push(Member::new(
            &format!("Every row. The tests read it, and so does a use case whose condition ranges over all of them.{}", super::joins_doc(e.whole)),
            &format!("all_{noun}"),
            &[],
            &format!("{VEC}<{row}>"),
        ));
        out.push(Member::new(
            "Stores a new row: `false`, and nothing stored, when a row has its id or a deleted one had it.",
            &format!("insert_{noun}"),
            &[("row", format!("&{row}"))],
            "bool",
        ));
        if e.numbers {
            out.push(Member::new(
                "An id no row has and no deleted one had, for a new row the service gives none.",
                &next_id(&e.port.entity),
                &[],
                id,
            ));
        }
        if e.update {
            out.push(Member::new(
                &format!("Stores every column of `row` over the row with its id, {still}: `false`, and nothing stored, otherwise."),
                &format!("update_{noun}"),
                &with_from(("row", format!("&{row}"))),
                "bool",
            ));
        }
        if e.delete {
            out.push(Member::new(
                &format!("Deletes the row with this id, {still}: `false`, and nothing deleted, otherwise."),
                &format!("delete_{noun}"),
                &with_from(("id", format!("&{id}"))),
                "bool",
            ));
        }
        out
    }

    fn print_runs(&self, out: &mut String) {
        out.push_str("/// Keeps the run marks of the use cases split into transactions, and the events raised. Each\n/// method returns the store's error when the store fails.\n");
        self.print_members(&self.names.runs, &self.run_members(), "", out);
    }

    /// `all_<what>` of `RunStore`, with a `_` where the store of an entity has a method of this name:
    /// one type implements both.
    fn all_of(&self, what: &str) -> String {
        let mut name = format!("all_{what}");
        while (self.service.entities.iter())
            .any(|e| format!("all_{}", noun(&e.port.entity)) == name)
        {
            name.push('_');
        }
        name
    }

    /// The methods of `RunStore`.
    pub(super) fn run_members(&self) -> Vec<Member> {
        let [mark, mark_write, event] =
            ["RunMark", "MarkWrite", "RaisedEvent"].map(|n| writes::name(self.domain, n));
        let mut out = Vec::new();
        if !self.domain.marks.is_empty() {
            out.push(Member::new(
                "Writes the run mark of a use case on a row where the row's mark is still at `from`, or still absent where that is `None`. `false`, and nothing written, otherwise.",
                "write_run_mark",
                &[("write", format!("&{mark_write}"))],
                "bool",
            ));
            out.push(Member::new(
                "Every run mark. The tests read it.",
                &self.all_of("run_marks"),
                &[],
                &format!("{VEC}<{mark}>"),
            ));
        }
        if !self.domain.events.is_empty() {
            out.push(Member::new(
                "Records a raised event.",
                "record_raised_event",
                &[("event", format!("&{event}"))],
                "()",
            ));
            out.push(Member::new(
                "Whether the event was raised: the use case it triggers runs on no other.",
                "has_raised_event",
                &[("event", format!("&{event}"))],
                "bool",
            ));
            out.push(Member::new(
                "Every raised event. The tests read it.",
                &self.all_of("raised_events"),
                &[],
                &format!("{VEC}<{event}>"),
            ));
        }
        out
    }

    /// What every action shares: a loader per entity, and the commit store.
    fn print_helpers(&self, out: &mut String) {
        let Names { stores, .. } = &self.names;
        for e in &self.service.entities {
            let types = || (e.domain_type().into_iter()).chain([&e.port.ty]);
            let loaders = types().flat_map(|ty| [(ty, true), (ty, false)]);
            for (ty, writes) in loaders {
                if !self.service.loaded(e, ty, writes) {
                    continue;
                }
                let id = &e.port.key.ty;
                let (format, args) = id_text(self.domain, id, "id");
                let row = if e.sum.is_some_and(|s| s.name == *ty) {
                    format!(
                        "{RESULT}::Ok({OPTION}::Some(row)) => {}(row).map_err(|e| StoreFailed::new(usecase, e).into())",
                        sum_try_from(self.domain, ty)
                    )
                } else if e.record.is_some_and(|r| r.name == *ty) {
                    format!(
                        "{RESULT}::Ok({OPTION}::Some(row)) => {RESULT}::Ok({ty}::from_row(row))"
                    )
                } else {
                    format!("{RESULT}::Ok({OPTION}::Some(row)) => {RESULT}::Ok(row)")
                };
                out.push_str(&format!(
                    "ASYNC fn {}<@@S: {stores}, E: ::core::convert::From<NotFound> + ::core::convert::From<StoreFailed>>(tx: &mut @@S, id: &{id}, usecase: &'static str) -> {RESULT}<{ty}, E> {{\n    match tx.{}(id)AWAIT {{\n        {RESULT}::Err(e) => {RESULT}::Err(StoreFailed::new(usecase, e).into()),\n        {RESULT}::Ok({OPTION}::None) => {RESULT}::Err(NotFound {{ usecase, entity: {}, id: format!({}, {args}) }}.into()),\n        {row},\n    }}\n}}\n\n",
                    loader(ty, writes),
                    if writes {
                        format!("load_{}", noun(&e.port.entity))
                    } else {
                        read(e)
                    },
                    string_literal(&e.port.entity),
                    string_literal(&format),
                ));
            }
        }
        let [commit_store, failed, commit, into, row_write, stored_row, stored_id, mark_write, event] =
            [
                "CommitStore",
                "CommitFailed",
                "CommitWrites",
                "IntoWrites",
                "RowWrite",
                "StoredRow",
                "StoredId",
                "MarkWrite",
                "RaisedEvent",
            ]
            .map(|n| writes::name(self.domain, n));
        let commit = snake(&commit);
        out.push_str(&format!(
            "/// Commits what a result writes through the stores of a transaction.\nstruct @@TxCommit<'a, @@S>(&'a mut @@S);\n\nimpl<@@S: {stores}> {commit_store} for @@TxCommit<'_, @@S> {{\n    type Error = @@S::Error;\n\n    ASYNC fn write_row(&mut self, write: {row_write}) -> {RESULT}<bool, @@S::Error> {{\n        match write {{\n"
        ));
        for e in &self.service.entities {
            let (case, noun) = (e.domain_type().unwrap_or(&e.port.ty), noun(&e.port.entity));
            let from = |write: String| {
                match e.sum {
                Some(sum) => format!(
                    "match value.parse::<{}>() {{\n                {RESULT}::Ok(from) => {write},\n                {RESULT}::Err(_) => {RESULT}::Ok(false),\n            }}",
                    tag_enum(sum)
                ),
                None => write,
            }
            };
            let expected = match e.sum {
                Some(_) => "expected: ExpectedSource::In { value, .. }",
                None => "",
            };
            let from_arg = if e.sum.is_some() { ", from" } else { "" };
            out.push_str(&format!(
                "            {row_write}::Put {{ row: {stored_row}::{case}(row), expected: ExpectedSource::Absent, .. }} => self.0.insert_{noun}(&row)AWAIT,\n"
            ));
            if e.update {
                let expected = [expected, ".."].join(if expected.is_empty() { "" } else { ", " });
                out.push_str(&format!(
                    "            {row_write}::Put {{ row: {stored_row}::{case}(row), {expected} }} => {},\n",
                    from(format!("self.0.update_{noun}(&row{from_arg})AWAIT"))
                ));
            }
            if e.delete {
                let expected = if e.sum.is_some() { expected } else { ".." };
                out.push_str(&format!(
                    "            {row_write}::Delete {{ id: {stored_id}::{case}(id), {expected} }} => {},\n",
                    from(format!("self.0.delete_{noun}(&id{from_arg})AWAIT"))
                ));
            }
        }
        out.push_str(&format!(
            "            #[allow(unreachable_patterns)] // a model that writes every entity in every way\n            _ => {RESULT}::Ok(false),\n        }}\n    }}\n\n"
        ));
        let (mark_param, mark) = if self.domain.marks.is_empty() {
            ("_", format!("{RESULT}::Ok(false)"))
        } else {
            ("write", "self.0.write_run_mark(&write)AWAIT".to_string())
        };
        let (event_param, record) = if self.domain.events.is_empty() {
            ("_", format!("{RESULT}::Ok(())"))
        } else {
            (
                "event",
                "self.0.record_raised_event(&event)AWAIT".to_string(),
            )
        };
        out.push_str(&format!(
            "    ASYNC fn write_mark(&mut self, {mark_param}: {mark_write}) -> {RESULT}<bool, @@S::Error> {{\n        {mark}\n    }}\n\n    ASYNC fn record_event(&mut self, {event_param}: {event}) -> {RESULT}<(), @@S::Error> {{\n        {record}\n    }}\n}}\n\n"
        ));
        out.push_str(&format!(
            "/// Commits what a result writes, and the transaction.\nASYNC fn rdra_commit_tx<@@S: {stores}>(mut tx: @@S, usecase: &'static str, writes: impl {into}) -> {RESULT}<(), {failed}> {{\n    {commit}(&mut @@TxCommit(&mut tx), writes)AWAIT?;\n    tx.commit()AWAIT.map_err(|e| {failed}::StoreFailed(StoreFailed::new(usecase, e)))\n}}\n\n"
        ));
    }

    /// The parameters of `a` that its caller passes: `name: type`, and the names.
    pub(super) fn call_params(&self, a: &ActionPlan<'_>) -> (Vec<String>, Vec<String>) {
        (a.method.passed())
            .zip(params(a.method))
            .filter(|(arg, _)| arg.of_call())
            .map(|(arg, p)| (p, ident(arg.name())))
            .unzip()
    }

    /// The type of row `r` in the context: its state, where the action runs from one alone.
    fn row_type<'s>(&'s self, a: &'s ActionPlan<'_>, r: usize) -> &'s str {
        match a.narrowed(self.domain, r).as_deref() {
            Some([one]) => &one.name,
            _ => {
                let row = &a.fns[0].rows[r];
                self.entity(&row.entity).loaded_as(&row.ty)
            }
        }
    }

    fn print_action(&self, a: &ActionPlan<'_>, out: &mut String) {
        let m = a.method;
        let Names { db, stores, .. } = &self.names;
        let action = snake(&m.name);
        let [context, values_ty, execute, execute_if] = [
            format!("{}Context", m.name),
            format!("{}Values", m.name),
            format!("Execute{}", m.name),
            format!("Execute{}If", m.name),
        ]
        .map(|n| name(self.domain, &n));
        let [execute, execute_if] = [execute, execute_if].map(|n| snake(&n));
        let open = a.open();
        let error = &a.contract.error;
        let usecase = string_literal(&m.usecase);
        let (ids, id_names) = self.call_params(a);
        let caller = a.contract.caller.as_ref().map(|c| &c.name);

        out.push_str(&doc(
            &[format!(
                "What {} of {} may depend on: the rows it loaded, each in a state it runs from.",
                if open {
                    "the values"
                } else {
                    "the caller's check"
                },
                m.action
            )],
            "",
        ));
        let mut fields: Vec<String> = Vec::new();
        fields.extend(caller.map(|c| format!("by: {c}")));
        for (r, row) in m.rows.iter().enumerate() {
            fields.push(format!("{}: {}", ident(&row.name), self.row_type(a, r)));
        }
        fields.extend(ids.iter().skip(m.passed_rows()).cloned());
        for l in &a.lists {
            fields.push(format!("{}: {VEC}<{}>", ident(&l.name), l.ty));
        }
        out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
        out.push_str(&format!("pub struct {context} {{\n"));
        for f in &fields {
            let of = f.split(": ").next().unwrap_or_default();
            let line = match of {
                "by" => "Who runs it.".to_string(),
                _ => format!("The model's `{}`.", of.trim_start_matches("r#")),
            };
            out.push_str(&format!("    /// {line}\n    pub {f},\n"));
        }
        out.push_str("}\n\n");
        if open {
            out.push_str(&doc(
                &[format!("The values the model leaves open in {}.", m.action)],
                "",
            ));
            out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
            out.push_str(&format!("pub struct {values_ty} {{\n"));
            let given = (m.passed())
                .zip(params(m))
                .filter(|(arg, _)| !arg.of_call());
            for ((_, p), line) in given.zip(super::value_docs(a)) {
                let (n, ty) = p.split_once(": ").unwrap_or((&p, ""));
                let ty = if (a.numbered.iter()).any(|x| ident(x.input) == n) {
                    format!("{OPTION}<{ty}>")
                } else {
                    ty.to_string()
                };
                out.push_str(&format!("    /// {line}\n    pub {n}: {ty},\n"));
            }
            for more in &a.more {
                out.push_str(&format!(
                    "    /// {}\n    pub {}: {VEC}<{}>,\n",
                    more.doc(&self.service),
                    ident(&more.field(&self.service)),
                    more.ty(self.domain, &self.service)
                ));
            }
            out.push_str("}\n\n");
        }
        for more in &a.more {
            self.print_more_row(*more, out);
        }

        let mut taken = id_names.clone();
        taken.extend(a.lists.iter().map(|l| ident(&l.name)));
        taken.push("by".to_string());
        let [db_arg, tx, cx] = ["db", "tx", "cx"].map(|n| free(n, &taken));
        // What runs between the load and the core: the values function, or the caller's check.
        let asked = free(if open { "values" } else { "allow" }, &taken);
        let mut shared: Vec<String> = Vec::new();
        shared.extend(caller.map(|c| format!(", by: {c}")));
        shared.extend(ids.iter().map(|p| format!(", {p}")));
        let mut pass: Vec<String> = Vec::new();
        // The steps of further rows take it again.
        let by = if a.more.is_empty() {
            "by"
        } else {
            "by.clone()"
        };
        pass.extend(caller.map(|_| by.to_string()));
        // So do those that limit a total of the call.
        pass.extend(id_names.iter().enumerate().map(|(own, n)| {
            let again = (a.more.iter()).any(|more| {
                let rows = 0..more.step(&self.service).method.rows.len();
                rows.into_iter()
                    .any(|r| more.of_call(&self.service, r) == Some(own))
            });
            match again {
                true => {
                    let id = FieldType::Id(m.rows[own].ty.clone());
                    format!("{n}{}", clone_of(self.domain, &id))
                }
                false => n.clone(),
            }
        }));
        let shared = shared.concat();
        let (load, run) = self.prepare_bodies(a, &tx, &cx, &context);
        // `tx`, or `_tx` where the body asks the store nothing.
        let param = |body: &str| {
            if body.contains(&format!("{tx}.")) || body.contains(&format!("({tx},")) {
                format!("{tx}: &mut @@S")
            } else {
                format!("_{tx}: &mut @@S")
            }
        };
        let count = id_names.len() + usize::from(caller.is_some()) + 2;
        out.push_str(&allow_arguments(count - 1, ""));
        out.push_str(&format!(
            "ASYNC fn load_{action}_in<@@S: {stores}>({}{shared}) -> {RESULT}<{context}, {error}> {{\n{load}}}\n\n",
            param(&load)
        ));
        let cx_param = if run.contains(&format!("{cx}.")) {
            cx.clone()
        } else {
            format!("_{cx}")
        };
        let given = if open {
            format!(", given: {values_ty}")
        } else {
            String::new()
        };
        out.push_str(&format!(
            "ASYNC fn run_{action}_in<@@S: {stores}>({}, {cx_param}: {context}{given}) -> {RESULT}<{}, {error}> {{\n{run}}}\n\n",
            param(&run),
            m.write
        ));

        if a.added() {
            return;
        }
        let runs = |asks: &str| {
            format!(
                "Runs {} (the action {}) in one transaction: loads its rows, checks that it runs from their states, {asks}runs the core, and commits what it returns.",
                m.usecase, m.action
            )
        };
        let errors = |more: &str| {
            format!("///\n/// # Errors\n///\n/// [`{error}`] when the use case does not run or the store fails{more}.\n")
        };
        let reference = if self.asynchronous { "&" } else { "&mut " };
        let pass: String = pass.iter().map(|p| format!(", {p}")).collect();
        let hook = if self.asynchronous {
            "AsyncFnOnce"
        } else {
            "FnOnce"
        };
        // The transaction's lifetime is named: a function over one `Stores` type is a hook.
        let (life, hooked, at) = if self.asynchronous {
            ("", "&", "")
        } else {
            ("'t, ", "&'t mut ", "<'t>")
        };
        let inside = format!(
            "`{asked}` runs inside the transaction, and an error it returns rolls back and is returned"
        );
        let d = self.db_param();
        let rules = super::asked_docs(&asked, db, false);
        let mut costs = super::seen_docs(a, ident);
        costs.extend(super::batch::costs(self.domain, &self.service, a));
        let (entry, lines, answer, ask, given) = if open {
            (
                &execute,
                [
                    runs(&format!("asks `{asked}` for what the model leaves open, ")),
                    if a.more.is_empty() {
                        format!("{inside}.")
                    } else {
                        format!("{inside}. Each further row the values list runs in the same transaction, and a refused one rolls back the call.")
                    },
                ],
                values_ty.as_str(),
                if a.more.is_empty() {
                    "let given = "
                } else {
                    "let mut given = "
                },
                ", given",
            )
        } else {
            let lines = [runs(""), "The model leaves no value open.".to_string()];
            out.push_str(&doc(&[&lines[..], &costs].concat(), ""));
            out.push_str(&errors(""));
            out.push_str(&allow_arguments(count - 1, ""));
            out.push_str(&format!(
                "pub ASYNC fn {execute}<{d}: {db}>({db_arg}: {reference}{d}{shared}) -> {RESULT}<{}, {error}> {{\n    {execute_if}({db_arg}{pass}, ASYNC |_: &{context}, _: &mut {d}::Tx{}| {RESULT}::Ok(()))AWAIT\n}}\n\n",
                m.write,
                if self.asynchronous { "" } else { "<'_>" },
            ));
            (
                &execute_if,
                [
                    format!("[`{execute}`], once `{asked}` lets it."),
                    format!("{inside}: the place for a rule of who may run it on which row."),
                ],
                "()",
                "",
                "",
            )
        };
        let (keep, commit) = self.more_rows(a, &taken, &tx);
        let changed = (a.more.iter()).any(|more| more.total(&self.service).is_some());
        let out_is = if changed { "let mut out" } else { "let out" };
        // The rows of a call that adds several are stored at its end.
        let [begun, over] = match !a.batched() {
            true => [String::new(), format!("&mut {tx}")],
            false => [
                format!("    let mut {tx} = @@TxBatch::new({tx});\n"),
                format!("&mut {tx}.tx"),
            ],
        };
        let mutable = if !a.batched() { "mut " } else { "" };
        // `execute_.._if` links the function whose comment has them.
        let costs = if open { &costs[..] } else { &[] };
        out.push_str(&doc(&[&lines[..], &rules, costs].concat(), ""));
        out.push_str(&errors(&format!(", and what `{asked}` returns")));
        out.push_str(&allow_arguments(count, ""));
        out.push_str(&format!(
            "pub ASYNC fn {entry}<{life}{d}: {db}, E: ::core::convert::From<{error}>>({db_arg}: {hooked}{d}{shared}, {asked}: impl ::core::ops::{hook}(&{context}, &mut {d}::Tx{at}) -> {RESULT}<{answer}, E>) -> {RESULT}<{}, E> {{\n    let {mutable}{tx} = {db_arg}.begin()AWAIT.map_err(|e| {error}::from(StoreFailed::new({usecase}, e)))?;\n{begun}    let {cx} = self::load_{action}_in(&mut {tx}{pass})AWAIT?;\n    {ask}{asked}(&{cx}, {over})AWAIT?;\n{keep}    {out_is} = run_{action}_in(&mut {tx}, {cx}{given})AWAIT?;\n{commit}    {RESULT}::Ok(out)\n}}\n\n",
            m.write
        ));
    }

    /// The type parameter for the database, in a function that names types of the model too.
    fn db_param(&self) -> &str {
        self.domain.derived(super::RUST_DB).unwrap_or("D")
    }

    /// The type of one further row of a call: the rows it names but the parent, which the call
    /// creates, and the values the model leaves open in it.
    fn print_more_row(&self, more: MoreRows, out: &mut String) {
        let step = more.step(&self.service);
        let (ids, names) = self.call_params(step);
        out.push_str(&doc(
            &[format!(
                "One {} row of a call of {} after the first.",
                more.row(&self.service).child,
                step.method.usecase
            )],
            "",
        ));
        out.push_str(&format!(
            "#[derive(Debug, Clone, PartialEq, Eq)]\npub struct {} {{\n",
            more.ty(self.domain, &self.service)
        ));
        for r in more.given_rows(&self.service) {
            out.push_str(&format!(
                "    /// The model's `{}`.\n    pub {},\n",
                names[r].trim_start_matches("r#"),
                ids[r]
            ));
        }
        if step.open() {
            out.push_str(&format!(
                "    /// What the model leaves open.\n    pub values: {},\n",
                name(self.domain, &format!("{}Values", step.method.name))
            ));
        }
        out.push_str("}\n\n");
    }

    /// What `execute_..` does before the core, with the further rows the values list, and after
    /// it: the commit, with the steps of those rows before it.
    fn more_rows(&self, a: &ActionPlan<'_>, taken: &[String], tx: &str) -> (String, String) {
        let error = &a.contract.error;
        let usecase = string_literal(&a.method.usecase);
        if !a.batched() {
            return (
                String::new(),
                format!(
                    "    self::rdra_commit_tx({tx}, {usecase}, out.clone())AWAIT.map_err({error}::from)?;\n"
                ),
            );
        }
        let [commit, row_write, stored_id] =
            ["CommitWrites", "RowWrite", "StoredId"].map(|n| writes::name(self.domain, n));
        let commit = snake(&commit);
        let into = |at: &str| {
            format!(
                "self::{commit}(&mut @@TxCommit(&mut {tx}), {at})AWAIT.map_err({error}::from)?;\n"
            )
        };
        let failed = format!("|e| {error}::from(StoreFailed::new({usecase}, e))");
        let mut keep = String::new();
        let mut lists = Vec::new();
        let mut added = format!("    {}", into("out.clone()"));
        let (_, own_names) = self.call_params(a);
        for more in &a.more {
            let step = more.step(&self.service);
            let of = more.row(&self.service);
            let parent = self.entity(&of.parent);
            let field = ident(&more.field(&self.service));
            let list = free(&field, taken);
            keep.push_str(&format!(
                "    let {list} = ::core::mem::take(&mut given.{field});\n"
            ));
            let id = FieldType::Id(step.method.rows[of.at].ty.clone());
            let copied = clone_of(self.domain, &id);
            let action = snake(&step.method.name);
            let (_, names) = self.call_params(step);
            let args: String = (names.iter().enumerate())
                .map(|(r, n)| match more.of_call(&self.service, r) {
                    _ if r == of.at => format!(", created{copied}"),
                    Some(own) => {
                        let id = FieldType::Id(step.method.rows[r].ty.clone());
                        format!(", {}{}", own_names[own], clone_of(self.domain, &id))
                    }
                    None => format!(", row.{n}"),
                })
                .collect();
            let total = more.total(&self.service).map(|total| {
                let field = ident(total.field);
                let (ran, open) = match self.domain.outcome_case(total.call) {
                    Some(case) => (
                        "ran",
                        format!("            let {}::{case}(ran) = &mut out;\n", a.method.write),
                    ),
                    None => ("out", String::new()),
                };
                let arms: Vec<String> = (total.from.iter())
                    .map(|(f, from)| {
                        let from = ident(from);
                        match self.domain.outcome_case(f) {
                            Some(case) => format!(
                                "                {}::{case}(next) => {ran}.{field} = next.{from}.clone(),\n",
                                step.method.write
                            ),
                            None => format!("            {ran}.{field} = next.{from}.clone();\n"),
                        }
                    })
                    .collect();
                open + &match self.domain.outcome_case(total.from[0].0) {
                    Some(_) => format!("            match &next {{\n{}            }}\n", arms.concat()),
                    None => arms.concat(),
                }
            });
            let total = total.unwrap_or_default();
            let by = if a.contract.caller.is_some() {
                ", by"
            } else {
                ""
            };
            let given = if step.open() { ", row.values" } else { "" };
            for (e, rows, writes) in more.prefetched(&self.service) {
                let e = &self.service.entities[e];
                let ids: Vec<String> = rows.iter().map(|r| format!("&row.{}", names[*r])).collect();
                let ids = match ids.as_slice() {
                    [one] => format!("map(|row| {one})"),
                    several => format!("flat_map(|row| [{}])", several.join(", ")),
                };
                added.push_str(&format!(
                    "    {tx}.rdra_{}_ahead_{}(&{list}.iter().{ids}.collect::<{VEC}<_>>())AWAIT.map_err({failed})?;\n",
                    if writes { "load" } else { "read" },
                    noun(&e.port.entity)
                ));
            }
            lists.push(list.clone());
            added.push_str(&format!(
                "    let created = out.clone().into_writes().rows.into_iter().find_map(|w| match w {{\n        {row_write}::Put {{ id: {stored_id}::{case}(id), expected: ExpectedSource::Absent, .. }} => {OPTION}::Some(id),\n        _ => {OPTION}::None,\n    }});\n    if let {OPTION}::Some(created) = created {{\n        for row in {list} {{\n            let cx = self::load_{action}_in(&mut {tx}{by}{args})AWAIT?;\n            let next = run_{action}_in(&mut {tx}, cx{given})AWAIT?;\n{total}            {}        }}\n    }}\n",
                into("next"),
                case = parent.domain_type().unwrap_or(&parent.port.ty),
            ));
        }
        keep.push_str(&self.numbered_ahead(a, &lists, tx, &failed));
        added.push_str(&format!(
            "    {tx}.rdra_flush({usecase})AWAIT.map_err({error}::from)?;\n    {tx}.commit()AWAIT.map_err({failed})?;\n"
        ));
        (keep, added)
    }

    /// What comes before the values function or the caller's check, which ends in the context,
    /// and what comes after it.
    fn prepare_bodies(
        &self,
        a: &ActionPlan<'_>,
        tx: &str,
        cx: &str,
        context: &str,
    ) -> (String, String) {
        let m = a.method;
        let first = a.fns[0];
        let error = &a.contract.error;
        let usecase = string_literal(&m.usecase);
        let not_enabled = format!("{error}::NotEnabled(NotEnabled::new({usecase}))");
        let failed = format!("|e| {error}::from(StoreFailed::new({usecase}, e))");
        let mut b = String::new();
        let rows: Vec<String> = m.rows.iter().map(|r| ident(&r.name)).collect();
        let holds = a.holds(&self.service);
        // The row as the core takes it, from the narrowed type the context holds.
        let mut single: Vec<Option<String>> = vec![None; rows.len()];
        let narrow = |r: usize, single: &mut Option<String>, b: &mut String| {
            let name = &rows[r];
            let row = &first.rows[r];
            let sum = self.entity(&row.entity).loaded_as(&row.ty);
            match a.narrowed(self.domain, r).as_deref() {
                None => {}
                Some([one]) => {
                    let case = format!("{sum}::{}", variant_ident(&one.value.ident));
                    b.push_str(&format!(
                        "    let {case}({name}) = {name} else {{\n        return {RESULT}::Err({not_enabled});\n    }};\n"
                    ));
                    *single = Some(case);
                }
                Some(some) => {
                    let cases: Vec<String> = some
                        .iter()
                        .map(|v| format!("{sum}::{}(_)", variant_ident(&v.value.ident)))
                        .collect();
                    b.push_str(&format!(
                        "    if !matches!({name}, {}) {{\n        return {RESULT}::Err({not_enabled});\n    }}\n",
                        cases.join(" | ")
                    ));
                }
            }
        };
        let id_of = |r: usize| match first.rows[r].named_by {
            Some(_) => {
                let taken: Vec<String> = (rows.iter().cloned())
                    .chain(self.call_params(a).1)
                    .chain([tx.to_string(), cx.to_string(), "by".to_string()])
                    .collect();
                free(&format!("{}_id", rows[r].trim_start_matches("r#")), &taken)
            }
            None => rows[r].clone(),
        };
        for step in a.load_steps(&self.service) {
            let row = &first.rows[step[0]];
            let e = self.entity(&row.entity);
            let writes = a.writes(&self.service, e);
            let held = step.iter().any(|r| holds.rows[*r]);
            // Loads the row at the id `id`, which is a reference, into `into`.
            let load = |r: usize, into: &str, id: &str| {
                let hold = match held {
                    true => format!("    {tx}.{}({id})AWAIT.map_err({failed})?;\n", hold(e)),
                    false => String::new(),
                };
                let loader = loader(e.loaded_as(&first.rows[r].ty), writes);
                let into = match into {
                    "" => String::new(),
                    name => format!("let {name} = "),
                };
                format!("{hold}    {into}{loader}::<_, {error}>({tx}, {id}, {usecase})AWAIT?;\n")
            };
            for r in &step {
                let Some(by) = &first.rows[*r].named_by else {
                    continue;
                };
                let id = id_of(*r);
                let several = single[by.row].is_none()
                    && (self.domain.sums.iter()).any(|s| s.entity == first.rows[by.row].entity);
                let at = match several {
                    true => {
                        let port = &self.entity(&first.rows[by.row].entity).port.ty;
                        let row = &rows[by.row];
                        format!("{port}::from({row}.clone()).{}", ident(&by.field.wire))
                    }
                    false => format!(
                        "{}.{}{}",
                        rows[by.row],
                        ident(&by.field.name),
                        clone_of(self.domain, &by.field.ty)
                    ),
                };
                b.push_str(&match by.field.nullable {
                    true => format!(
                        "    let {OPTION}::Some({id}) = {at} else {{\n        return {RESULT}::Err({not_enabled});\n    }};\n"
                    ),
                    false => format!("    let {id} = {at};\n"),
                });
            }
            let ids: Vec<String> = step.iter().map(|r| id_of(*r)).collect();
            let apart = |name: &str| free(name, &[&rows[..], &ids[..]].concat());
            match (step.as_slice(), ids.as_slice()) {
                (&[x, y], [a, b_id]) => {
                    let [low, high, in_order] = ["low", "high", "in_order"].map(apart);
                    b.push_str(&format!(
                        "    // In the order of their ids, so that two calls do not wait for each other.\n    let {in_order} = {a} <= {b_id};\n    let ({low}, {high}) = if {in_order} {{ (&{a}, &{b_id}) }} else {{ (&{b_id}, &{a}) }};\n"
                    ));
                    // One loader serves both: a row by its role and the call's own are of one type.
                    b.push_str(&load(x, &low, &low));
                    b.push_str(&load(y, &high, &high));
                    b.push_str(&format!(
                        "    let ({}, {}) = if {in_order} {{ ({low}, {high}) }} else {{ ({high}, {low}) }};\n",
                        rows[x], rows[y]
                    ));
                }
                ([_], [id]) => b.push_str(&load(step[0], &rows[step[0]], &format!("&{id}"))),
                _ => {
                    let [locked, id] = ["ids", "id"].map(apart);
                    let copies: Vec<String> = (ids.iter())
                        .map(|id| {
                            let ty = FieldType::Id(m.rows[step[0]].ty.clone());
                            format!("{id}{}", clone_of(self.domain, &ty))
                        })
                        .collect();
                    b.push_str(&format!(
                        "    // In the order of their ids, so that two calls do not wait for each other.\n    let mut {locked} = [{}];\n    {locked}.sort_unstable();\n    for {id} in &{locked} {{\n    {}    }}\n",
                        copies.join(", "),
                        load(step[0], "", &id).trim_start_matches('\n').replace("\n    ", "\n        ")
                    ));
                    for (r, id) in step.iter().zip(&ids) {
                        b.push_str(&load(*r, &rows[*r], &format!("&{id}")));
                    }
                }
            }
            for r in &step {
                if a.names_a_row(*r) {
                    narrow(*r, &mut single[*r], &mut b);
                }
            }
        }
        for (r, single) in single.iter_mut().enumerate() {
            if !a.names_a_row(r) {
                narrow(r, single, &mut b);
            }
        }
        self.print_lists(a, &holds.lists, tx, &rows, &single, &failed, &mut b);

        // Where a value the core takes is: in the context.
        let place = |name: &str| format!("{cx}.{name}");
        let mut fields: Vec<String> = Vec::new();
        fields.extend(a.contract.caller.iter().map(|_| "by".to_string()));
        fields.extend(rows.iter().cloned());
        fields.extend(self.call_params(a).1.into_iter().skip(m.passed_rows()));
        fields.extend(a.lists.iter().map(|l| ident(&l.name)));
        let literal = if fields.is_empty() {
            format!("{context} {{}}")
        } else {
            format!("{context} {{ {} }}", fields.join(", "))
        };
        b.push_str(&format!("    {RESULT}::Ok({literal})\n"));
        let load = std::mem::take(&mut b);
        let event = raised(self.service.port, a);
        if let Some(e) = event {
            b.push_str(&format!(
                "    let raised = {}::{}({}.clone());\n",
                writes::name(self.domain, "RaisedEvent"),
                e.ty,
                place(&ident(&e.name))
            ));
        }
        for n in &a.numbered {
            b.push_str(&format!(
                "    let {0} = match given.{0} {{\n        {OPTION}::Some(id) => id,\n        {OPTION}::None => {tx}.{1}()AWAIT.map_err({failed})?,\n    }};\n",
                ident(n.input),
                next_id(n.entity)
            ));
        }
        let core = core(self.domain, a);
        let args: Vec<String> = core
            .args
            .iter()
            .map(|arg| match arg {
                CoreArg::Row(r, ty) => {
                    let at = place(&rows[*r]);
                    match &single[*r] {
                        // The dispatcher takes the state type, a lone function the state.
                        Some(case) if case.starts_with(&format!("{ty}::")) => {
                            format!("{case}({at})")
                        }
                        _ => at,
                    }
                }
                CoreArg::Mark { name, decl } => {
                    format!("{} {{ id: {} }}", decl.name, place(&ident(name)))
                }
                CoreArg::Called(name) => place(&ident(name)),
                CoreArg::List(l) => format!("&{}", place(&ident(&a.lists[*l].name))),
                CoreArg::Given(name) if a.numbered_by(name).is_some() => ident(name),
                CoreArg::Given(name) => format!("given.{}", ident(name)),
            })
            .collect();
        let call = format!("{}({})", fn_ident(core.name), args.join(", "));
        match event {
            None => b.push_str(&format!("    {call}\n")),
            // After the core: the order of the model's checks (docs/design/pbt-conformance.md).
            Some(_) => b.push_str(&format!(
                "    let out = {call}?;\n    if !{tx}.has_raised_event(&raised)AWAIT.map_err({failed})? {{\n        return {RESULT}::Err({not_enabled});\n    }}\n    {RESULT}::Ok(out)\n"
            )),
        }
        (load, b)
    }

    /// The related rows, each list after those it starts from, no row twice.
    #[allow(clippy::too_many_arguments)]
    fn print_lists(
        &self,
        a: &ActionPlan<'_>,
        holds: &[bool],
        tx: &str,
        rows: &[String],
        single: &[Option<String>],
        failed: &str,
        b: &mut String,
    ) {
        let mut taken: Vec<String> = rows.to_vec();
        taken.extend(a.lists.iter().map(|l| ident(&l.name)));
        // Holds the rows `rows` of `e`, which are of a list.
        let hold_rows = |e: &EntityStore<'_>, rows: &str, indent: &str| {
            let (ids, row) = (free("ids", &taken), free("row", &taken));
            let id = format!(
                "{row}.{}{}",
                key_column(e),
                clone_of(self.domain, &e.held_by().ty)
            );
            format!(
                "{indent}if !{rows}.is_empty() {{\n{indent}    let {ids}: {VEC}<_> = {rows}.iter().map(|{row}| {id}).collect();\n{indent}    {tx}.{}(&{ids})AWAIT.map_err({failed})?;\n{indent}}}\n",
                batch::many("hold", e)
            )
        };
        // A state holds only its own columns: a key is read from the row as stored.
        let flat = |r: usize| {
            let row = &a.fns[0].rows[r];
            let e = self.entity(&row.entity);
            if e.loaded_as(&row.ty) == &e.port.ty {
                return (rows[r].clone(), None);
            }
            let sum = e.loaded_as(&row.ty);
            let state = match &single[r] {
                Some(_) => format!("{}({}.clone())", sum_from(self.domain, sum), rows[r]),
                None => format!("{}.clone()", rows[r]),
            };
            let name = free(
                &format!("{}_flat", rows[r].trim_start_matches("r#")),
                &taken,
            );
            (name, Some(format!("{}::from({state})", e.port.ty)))
        };
        let mut done: Vec<usize> = Vec::new();
        for source in a.lists.iter().flat_map(|l| &l.sources) {
            let (Source::Key { from, .. } | Source::Column { from, .. }) = source else {
                continue;
            };
            let From::Row(r) = from else { continue };
            if done.contains(r) {
                continue;
            }
            done.push(*r);
            if let (name, Some(value)) = flat(*r) {
                b.push_str(&format!("    let {name} = {value};\n"));
            }
        }
        for (l, held) in a.lists.iter().zip(holds) {
            let name = ident(&l.name);
            let e = self.entity(&l.entity);
            let noun = noun(&l.entity);
            if l.sources == [Source::All] {
                b.push_str(&format!(
                    "    let {name} = {tx}.all_{noun}()AWAIT.map_err({failed})?;\n"
                ));
                if *held {
                    b.push_str(&hold_rows(e, &name, "    "));
                }
                continue;
            }
            let once = matches!(
                l.sources.as_slice(),
                [Source::Key {
                    from: From::Row(_),
                    ..
                } | Source::Column {
                    from: From::Row(_),
                    ..
                }]
            );
            b.push_str(&format!(
                "    let mut {name}: {VEC}<{}> = {VEC}::new();\n",
                l.ty
            ));
            let (seen, found) = (free("seen", &taken), free("found", &taken));
            if !once {
                b.push_str(&format!(
                    "    let mut {seen} = ::std::collections::HashSet::new();\n"
                ));
            }
            for source in &l.sources {
                let (from, value, call) = match source {
                    Source::Key { from, value } => (from, value, self.load(a, e)),
                    Source::Column {
                        column,
                        from,
                        value,
                    } => {
                        let field = (e.finders.iter())
                            .find(|f| f.wire == *column)
                            .expect("a column source has a finder");
                        (from, value, finder(e, field))
                    }
                    Source::All => unreachable!("a list loaded whole has no other source"),
                };
                // Of a list with more than one row, by all of its values at once.
                let looked_up = (e.lookups.iter())
                    .any(|f| matches!(source, Source::Column { column, .. } if *column == f.wire))
                    && a.several(from);
                let ordered = a.in_order(l, source);
                let mut indent = "    ".to_string();
                let mut close: Vec<String> = Vec::new();
                // `before`: a statement that runs first.
                let mut enter = |before: &str, line: String, b: &mut String| {
                    if !before.is_empty() {
                        b.push_str(&format!("{indent}{before}\n"));
                    }
                    b.push_str(&format!("{indent}{line} {{\n"));
                    close.push(format!("{indent}}}\n"));
                    indent.push_str("    ");
                };
                let place = match from {
                    From::Row(r) => flat(*r).0,
                    From::List(i) if looked_up => {
                        let start = free("start", &taken);
                        let at = format!("{start}.{}", ident(&value.wire));
                        let copy = clone_of(self.domain, &value.ty);
                        let each = if value.nullable { "filter_map" } else { "map" };
                        let values = free("values", &taken);
                        enter(
                            &format!(
                                "let {values}: {VEC}<_> = {}.iter().{each}(|{start}| {at}{copy}).collect();",
                                ident(&a.lists[*i].name)
                            ),
                            format!("if !{values}.is_empty()"),
                            b,
                        );
                        values
                    }
                    From::List(i) if ordered => {
                        let (start, ids) = (free("start", &taken), free("ids", &taken));
                        let at = format!("{start}.{}", ident(&value.wire));
                        let copy = clone_of(self.domain, &value.ty);
                        let each = if value.nullable { "filter_map" } else { "map" };
                        b.push_str(&format!(
                            "    // In the order of their ids, so that two calls do not wait for each other.\n    let mut {ids}: {VEC}<_> = {}.iter().{each}(|{start}| {at}{copy}).collect();\n    {ids}.sort_unstable();\n    {ids}.dedup();\n",
                            ident(&a.lists[*i].name)
                        ));
                        ids
                    }
                    From::List(i) => {
                        let start = free("start", &taken);
                        enter(
                            "",
                            format!("for {start} in &{}", ident(&a.lists[*i].name)),
                            b,
                        );
                        start
                    }
                };
                let mut at = match looked_up {
                    true => format!("&{place}"),
                    false if ordered => format!("&{place}"),
                    false => format!("&{place}.{}", ident(&value.wire)),
                };
                let call = if looked_up {
                    format!("{call}_many")
                } else if ordered {
                    batch::many("load", e)
                } else {
                    call
                };
                if value.nullable && !looked_up && !ordered {
                    let v = free("value", &taken);
                    enter("", format!("if let {OPTION}::Some({v}) = {at}"), b);
                    at = v;
                }
                let by_key = matches!(source, Source::Key { .. }) && !ordered;
                let hold_at = |id: &str| match held {
                    true => format!("{tx}.{}({id})AWAIT.map_err({failed})?;", hold(e)),
                    false => String::new(),
                };
                let asked = format!("{tx}.{call}({at})AWAIT.map_err({failed})?");
                if by_key {
                    let line = format!("if let {OPTION}::Some({found}) = {asked}");
                    enter(&hold_at(&at), line, b);
                } else if *held {
                    let all = free("rows", &taken);
                    let nested = usize::from(matches!(from, From::List(_)))
                        + usize::from(value.nullable && !looked_up);
                    let indent = "    ".repeat(1 + nested);
                    let before = format!("let {all} = {asked};\n{}", hold_rows(e, &all, &indent));
                    enter(before.trim_end(), format!("for {found} in {all}"), b);
                } else {
                    enter("", format!("for {found} in {asked}"), b);
                }
                if !once {
                    let read = |f: &Field| {
                        format!("{found}.{}{}", ident(&f.wire), clone_of(self.domain, &f.ty))
                    };
                    enter(
                        "",
                        format!("if {seen}.insert({})", key_of(&e.port.key, read)),
                        b,
                    );
                }
                b.push_str(&format!("{indent}{name}.push({found});\n"));
                for line in close.iter().rev() {
                    b.push_str(line);
                }
            }
        }
    }

    /// `TestDb` and `ServicePort`: the conformance port over a database, with the values of
    /// the traces in place of the service's.
    fn print_service_port(&self, out: &mut String) {
        out.push_str(super::TESTS);
        let Names {
            db, test_db, port, ..
        } = &self.names;
        let (block_on, sync) = if self.asynchronous {
            (
                "\n    /// Runs one call of the tests to its end: `ConformancePort::block_on`.\n    fn block_on<F: ::core::future::Future>(&self, call: F) -> F::Output {\n        conf_block_on(call)\n    }\n",
                " + ::core::marker::Sync",
            )
        } else {
            ("", "")
        };
        out.push_str(&format!(
            "/// A database the tests may empty. Never implement it for one that holds data to keep.\npub trait {test_db}: {db} {{\n    /// Deletes everything, the ids of deleted rows too. The tests store rows whose parents are\n    /// absent: turn foreign key checks off.\n    {};\n{block_on}}}\n\n",
            declared(self.asynchronous, "reset", "", "()")
        ));
        out.push_str(&format!(
            "/// The conformance port of a service that runs `execute_*` over the database. The traces give\n/// the values, so a run checks the stores and the transactions, not the service's own values.\npub struct {port}<D>(pub D);\n\n/// What `r` holds, or a panic that says `what` failed: the store's own error.\nfn conf_stored<T, E: ::core::convert::Into<{BOXED}>>(r: {RESULT}<T, E>, what: &str) -> T {{\n    match r {{\n        {RESULT}::Ok(v) => v,\n        {RESULT}::Err(e) => panic!(\"{{what}}: {{}}\", e.into()),\n    }}\n}}\n\n"
        ));
        let d = self.db_param();
        for c in &self.service.port.contracts {
            out.push_str(&format!(
                "impl<{d}: {test_db}{sync}> {} for {port}<{d}> {{\n",
                c.name
            ));
            for a in &self.service.actions {
                if a.contract.name != c.name {
                    continue;
                }
                let m = a.method;
                let usecase = string_literal(&m.usecase);
                let error = &c.error;
                let [prepare, commit] = method_names(m);
                let mut ps = params(m);
                if let Some(caller) = &c.caller {
                    ps.insert(0, format!("by: {}", caller.name));
                }
                let mut pass: Vec<String> = Vec::new();
                pass.extend(c.caller.iter().map(|_| "by".to_string()));
                pass.extend(self.call_params(a).1);
                let taken = pass.clone();
                let tx = free("tx", &taken);
                let pass: String = pass.iter().map(|p| format!(", {p}")).collect();
                let action = snake(&m.name);
                let cx = free("cx", &taken);
                let given = if a.open() {
                    let given: Vec<String> = (m.passed())
                        .filter(|arg| !arg.of_call())
                        .map(|arg| match a.numbered_by(arg.name()) {
                            Some(_) => format!("{0}: {OPTION}::Some({0})", ident(arg.name())),
                            None => ident(arg.name()),
                        })
                        .collect();
                    let more = (a.more.iter())
                        .map(|m| format!("{}: {VEC}::new()", ident(&m.field(&self.service))));
                    let given: Vec<String> = given.into_iter().chain(more).collect();
                    format!(
                        ", {} {{ {} }}",
                        name(self.domain, &format!("{}Values", m.name)),
                        given.join(", ")
                    )
                } else {
                    String::new()
                };
                let run = format!("let {cx} = self::load_{action}_in(&mut {tx}{pass})AWAIT?;\n        self::run_{action}_in(&mut {tx}, {cx}{given})AWAIT");
                let begin = format!("self.0.begin()AWAIT.map_err(|e| {error}::from(StoreFailed::new({usecase}, e)))?");
                out.push_str(&allow_arguments(ps.len() + 1, "    "));
                out.push_str(&format!(
                    "    {} {{\n        let mut {tx} = {begin};\n        {run}\n    }}\n",
                    implemented(
                        self.asynchronous,
                        &prepare,
                        &ps.iter().map(|p| format!(", {p}")).collect::<String>(),
                        &format!("{RESULT}<{}, {error}>", m.write)
                    )
                ));
                out.push_str(&format!(
                    "    {} {{\n        let tx = {begin};\n        {RESULT}::Ok(self::rdra_commit_tx(tx, {usecase}, write)AWAIT?)\n    }}\n",
                    implemented(
                        self.asynchronous,
                        &commit,
                        &format!(", write: {}", m.write),
                        &format!("{RESULT}<(), {error}>")
                    )
                ));
            }
            for e in &c.entries {
                let mut ps: Vec<String> = Vec::new();
                ps.extend(c.caller.iter().map(|c| format!(", _: {}", c.name)));
                ps.extend(e.rows.iter().map(|(_, ty)| format!(", _: {ty}")));
                out.push_str(&allow_arguments(ps.len() + 1, "    "));
                out.push_str(&format!(
                    "    {} {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
                    implemented(
                        self.asynchronous,
                        &entry_name(&e.name),
                        &ps.concat(),
                        &format!("{RESULT}<(), {}>", c.error)
                    )
                ));
            }
            out.push_str("}\n\n");
        }
        self.print_seed(out);
    }

    /// `ConformancePort`: `seed` and `snapshot` over the stores.
    fn print_seed(&self, out: &mut String) {
        let Names { test_db, port, .. } = &self.names;
        let [mark, mark_write, event] =
            ["RunMark", "MarkWrite", "RaisedEvent"].map(|n| writes::name(self.domain, n));
        let sync = if self.asynchronous {
            " + ::core::marker::Sync"
        } else {
            ""
        };
        out.push_str(&format!(
            "impl<D: {test_db}{sync}> ConformancePort for {port}<D> {{\n    {} {{\n        self.0.reset()AWAIT;\n        let mut tx = conf_stored(self.0.begin()AWAIT, \"begin\");\n",
            implemented(self.asynchronous, "seed", ", rows: StoreSnapshot", "()")
                .trim_end_matches(" -> ()")
        ));
        for e in &self.service.entities {
            let noun = noun(&e.port.entity);
            out.push_str(&format!(
                "        for row in rows.{} {{\n            assert!(conf_stored(tx.insert_{noun}(&row)AWAIT, \"insert_{noun}\"), \"insert_{noun} refused a row of an empty store\");\n        }}\n",
                ident(&e.port.field)
            ));
        }
        for r in &self.service.port.runs {
            out.push_str(&format!(
                "        for run in rows.{} {{\n            let mark = {mark}::{} {{ id: run.id{}, step: run.step }};\n            let put = {mark_write}::Put {{ mark, from: ::core::option::Option::None }};\n            assert!(conf_stored(tx.write_run_mark(&put)AWAIT, \"write_run_mark\"), \"write_run_mark refused a mark of an empty store\");\n        }}\n",
                ident(&r.field),
                mark_case(self.domain, &r.usecase, &r.entity),
                clone_of(self.domain, &FieldType::Id(r.id_ty.clone()))
            ));
        }
        for ev in &self.service.port.events {
            out.push_str(&format!(
                "        for event in rows.{} {{\n            conf_stored(tx.record_raised_event(&{event}::{}(event))AWAIT, \"record_raised_event\");\n        }}\n",
                ident(&ev.field),
                ev.ty
            ));
        }
        // What is not a row of an entity is sorted into the snapshot after it is built.
        let more = !self.service.port.runs.is_empty() || !self.service.port.events.is_empty();
        let rows = if more { "let mut rows = " } else { "" };
        out.push_str(&format!(
            "        conf_stored(tx.commit()AWAIT, \"commit\");\n    }}\n\n    {} {{\n        let mut tx = conf_stored(self.0.begin()AWAIT, \"begin\");\n        {rows}StoreSnapshot {{\n",
            implemented(self.asynchronous, "snapshot", "", "StoreSnapshot")
        ));
        for e in &self.service.entities {
            let noun = noun(&e.port.entity);
            out.push_str(&format!(
                "            {}: conf_stored(tx.all_{noun}()AWAIT, \"all_{noun}\"),\n",
                ident(&e.port.field)
            ));
        }
        for field in (self.service.port.runs.iter().map(|r| &r.field))
            .chain(self.service.port.events.iter().map(|e| &e.field))
        {
            out.push_str(&format!("            {}: {VEC}::new(),\n", ident(field)));
        }
        out.push_str(if more { "        };\n" } else { "        }\n" });
        if !self.service.port.runs.is_empty() {
            let all = self.all_of("run_marks");
            out.push_str(&format!("        for mark in conf_stored(tx.{all}()AWAIT, \"{all}\") {{\n            match mark {{\n"));
            for r in &self.service.port.runs {
                out.push_str(&format!(
                    "                {mark}::{} {{ id, step }} => rows.{}.push({} {{ id, step }}),\n",
                    mark_case(self.domain, &r.usecase, &r.entity),
                    ident(&r.field),
                    r.name
                ));
            }
            if self.service.port.runs.len() < mark_cases(self.domain) {
                out.push_str("                _ => {}\n");
            }
            out.push_str("            }\n        }\n");
        }
        if !self.service.port.events.is_empty() {
            let all = self.all_of("raised_events");
            out.push_str(&format!("        for event in conf_stored(tx.{all}()AWAIT, \"{all}\") {{\n            match event {{\n"));
            for ev in &self.service.port.events {
                out.push_str(&format!(
                    "                {event}::{}(event) => rows.{}.push(event),\n",
                    ev.ty,
                    ident(&ev.field)
                ));
            }
            if self.service.port.events.len() < self.domain.events.len() {
                out.push_str("                _ => {}\n");
            }
            out.push_str("            }\n        }\n");
        }
        out.push_str(if more {
            "        rows\n    }\n"
        } else {
            "    }\n"
        });
        if self.asynchronous {
            out.push_str("\n    fn block_on<F: ::core::future::Future>(&self, call: F) -> F::Output {\n        self.0.block_on(call)\n    }\n");
        }
        out.push_str("}\n\n");
    }

    /// `check_stores`: each store by itself, which the traces reach only where a call depends
    /// on it.
    fn print_check(&self, out: &mut String) {
        let Names {
            tx,
            test_db,
            stores,
            check,
            ..
        } = &self.names;
        let (members, several) = match self.batches() {
            true => (batch::CHECK_MEMBERS, batch::CHECK_SEVERAL),
            false => ("", ""),
        };
        let (find_many, looked_up) = match self.looks_up() {
            true => (batch::CHECK_FIND_MANY, batch::CHECK_LOOKED_UP),
            false => ("", ""),
        };
        out.push_str(
            &CHECK
                .replace("@find_many", find_many)
                .replace("@looked_up", looked_up)
                .replace("@members", members)
                .replace("@several", several)
                .replace("@TestDb", test_db)
                .replace("@Stores", stores)
                .replace("@StoreTx", tx)
                .replace("@VEC", VEC)
                .replace("@OPTION", OPTION)
                .replace("@RESULT", RESULT)
                .replace("@STRING", STRING)
                .replace("@REF", if self.asynchronous { "&D" } else { "&mut D" }),
        );
        let (reference, run) = if self.asynchronous {
            ("&", "db.block_on(rdra_check_stores_in(db))")
        } else {
            ("&mut ", "rdra_check_stores_in(db)")
        };
        out.push_str(&doc(
            &[
                "Tries every store by itself on an emptied `db`: each column comes back as it was stored,".to_string(),
                "each lookup finds its rows and no other, a write whose row is no longer what it names".to_string(),
                "changes nothing, and a transaction that is dropped leaves nothing. Returns what is wrong, one".to_string(),
                "line each. A conformance run shows a store's fault only where a use case depends on it.".to_string(),
            ],
            "",
        ));
        out.push_str(&format!(
            "pub fn {check}<D: {test_db}>(db: {reference}D) -> {VEC}<{STRING}> {{\n    conf_catch(|| {run}).unwrap_or_else(|why| ::std::vec![why])\n}}\n\nASYNC fn rdra_check_stores_in<D: {test_db}>(db: {reference}D) -> {VEC}<{STRING}> {{\n    let mut wrong = {VEC}::new();\n    let mut rows = StoreSnapshot::default();\n    let samples: &[&[&str]] = &[\n"
        ));
        for e in &self.service.entities {
            for row in sample_rows(self.domain, e) {
                let toks: Vec<String> = std::iter::once(e.port.entity.clone())
                    .chain(row)
                    .map(|t| string_literal(&t))
                    .collect();
                out.push_str(&format!("        &[{}],\n", toks.join(", ")));
            }
        }
        out.push_str(&format!(
            "    ];\n    for row in samples {{\n        match conf_seed_row(&rows, row) {{\n            {RESULT}::Ok(next) => rows = next,\n            {RESULT}::Err(e) => wrong.push(e),\n        }}\n    }}\n"
        ));
        for e in &self.service.entities {
            let valid = match e.sum {
                Some(sum) => format!(
                    "{}(r.clone()).is_ok_and(|s| s.rule_violations().is_empty())",
                    sum_try_from(self.domain, &sum.name)
                ),
                None => match e.record {
                    Some(record) => format!(
                        "{}::from_row(r.clone()).rule_violations().is_empty()",
                        record.name
                    ),
                    None => "r.rule_violations().is_empty()".to_string(),
                },
            };
            out.push_str(&format!(
                "    rows.{0}.retain(|r| {valid});\n    conf_check_store::<D, {1}>(db, &mut wrong, &rows.{0})AWAIT;\n",
                ident(&e.port.field),
                super::check_type(self.domain, e)
            ));
        }
        out.push_str("    db.reset()AWAIT;\n    wrong\n}\n\n");
        for e in &self.service.entities {
            self.print_store_check(e, out);
        }
    }

    fn print_store_check(&self, e: &EntityStore<'_>, out: &mut String) {
        let (row, noun, stores) = (&e.port.ty, noun(&e.port.entity), &self.names.stores);
        let read = |f: &Field| format!("row.{}{}", ident(&f.wire), clone_of(self.domain, &f.ty));
        let id = key_of(&e.port.key, read);
        let rekey: String = (e.port.key.parts.iter())
            .map(|f| {
                format!(
                    "        row.{0} = key.{0}{1};\n",
                    ident(&f.wire),
                    clone_of(self.domain, &f.ty)
                )
            })
            .collect();
        let compared = computed::compared(e);
        let left_out: String = (e.port.columns.iter())
            .filter(|c| !compared.iter().any(|f| f.wire == c.wire))
            .map(|c| {
                let (at, clone) = (ident(&c.wire), clone_of(self.domain, &c.ty));
                format!("        row.{at} = other.{at}{clone};\n")
            })
            .collect();
        let same = if left_out.is_empty() {
            String::new()
        } else {
            format!("    fn same(row: &{row}, other: &{row}) -> bool {{\n        let mut row = row.clone();\n{left_out}        row == *other\n    }}\n\n")
        };
        let (states, state) = match e.sum {
            Some(sum) => {
                let tag = ident(&sum.tag.wire);
                (
                    format!(
                        "{}::ALL.iter().map(|s| s.as_str()).collect()",
                        tag_enum(sum)
                    ),
                    if sum.tag.nullable {
                        format!("row.{tag}.map_or(\"\", |s| s.as_str())")
                    } else {
                        format!("row.{tag}.as_str()")
                    },
                )
            }
            None => (format!("{VEC}::new()"), "\"\"".to_string()),
        };
        let store = super::check_type(self.domain, e);
        let state_param = if e.sum.is_some() { "row" } else { "_" };
        out.push_str(&format!(
            "struct {store};\n\nimpl @@StoreCheck for {store} {{\n    type Row = {row};\n    const ENTITY: &'static str = {};\n    const UPDATE: bool = {};\n    const DELETE: bool = {};\n    const AGAIN: bool = {};\n    const NUMBERS: bool = {};\n    const FINDERS: &'static [&'static str] = &[{}];\n\n    fn rekey(mut row: {row}, key: &{row}) -> {row} {{\n{rekey}        row\n    }}\n\n{same}    fn states() -> {VEC}<&'static str> {{\n        {states}\n    }}\n\n    fn state({state_param}: &{row}) -> &'static str {{\n        {state}\n    }}\n\n",
            string_literal(&e.port.entity),
            e.update,
            e.delete,
            e.again(),
            e.numbers,
            (e.finders.iter())
                .map(|f| string_literal(&finder(e, f)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        let columns: String = (e.finders.iter().enumerate())
            .map(|(i, f)| {
                let at = ident(&f.wire);
                let some = if f.nullable {
                    format!("row.{at}.is_some() && ")
                } else {
                    String::new()
                };
                let counts = match e.left_out(f).as_slice() {
                    [] => String::new(),
                    states => format!(" && !matches!(Self::state(other), {})", either(states)),
                };
                format!("            {i} => {some}row.{at} == other.{at}{counts},\n")
            })
            .collect();
        let unused = if e.finders.is_empty() { "_" } else { "" };
        out.push_str(&format!(
            "    fn finds({unused}finder: usize, {unused}row: &{row}, {unused}other: &{row}) -> bool {{\n        {}\n    }}\n\n",
            if columns.is_empty() {
                "false".to_string()
            } else {
                format!("match finder {{\n{columns}            _ => false,\n        }}")
            }
        ));
        let method = |name: &str, params: &str, ok: &str, body: &str| {
            format!("    ASYNC fn {name}<@@S: {stores}>(tx: &mut @@S{params}) -> {RESULT}<{ok}, @@S::Error> {{\n        {body}\n    }}\n\n")
        };
        let row_param = format!(", row: &{row}");
        out.push_str(&method(
            "load",
            &row_param,
            &format!("{OPTION}<{row}>"),
            &format!("tx.load_{noun}(&{id})AWAIT"),
        ));
        out.push_str(&method(
            "all",
            "",
            &format!("{VEC}<{row}>"),
            &format!("tx.all_{noun}()AWAIT"),
        ));
        out.push_str(&method(
            "insert",
            &row_param,
            "bool",
            &format!("tx.insert_{noun}(row)AWAIT"),
        ));
        out.push_str(&match e.port.key.column().filter(|_| e.numbers) {
            Some(f) => method(
                "number",
                &row_param,
                row,
                &format!(
                    "let mut row = row.clone();\n        row.{} = tx.{}()AWAIT?;\n        {RESULT}::Ok(row)",
                    ident(&f.wire),
                    next_id(&e.port.entity)
                ),
            ),
            None => format!(
                "    ASYNC fn number<@@S: {stores}>(_: &mut @@S, row: &{row}) -> {RESULT}<{row}, @@S::Error> {{\n        {RESULT}::Ok(row.clone())\n    }}\n\n"
            ),
        });
        for (on, name, arg) in [
            (e.update, "update", "row".to_string()),
            (e.delete, "delete", format!("&{id}")),
        ] {
            if !on {
                out.push_str(&format!(
                    "    ASYNC fn {name}<@@S: {stores}>(_: &mut @@S, _: &{row}, _: &str) -> {RESULT}<bool, @@S::Error> {{\n        {RESULT}::Ok(false)\n    }}\n\n"
                ));
                continue;
            }
            let body = match e.sum {
                None => format!("tx.{name}_{noun}({arg})AWAIT"),
                Some(sum) => format!(
                    "match from.parse::<{}>() {{\n            {RESULT}::Ok(from) => tx.{name}_{noun}({arg}, from)AWAIT,\n            {RESULT}::Err(_) => {RESULT}::Ok(false),\n        }}",
                    tag_enum(sum)
                ),
            };
            let from = if e.sum.is_some() { "from" } else { "_" };
            out.push_str(&method(
                name,
                &format!("{row_param}, {from}: &str"),
                "bool",
                &body,
            ));
        }
        let finds: String = (e.finders.iter().enumerate())
            .map(|(i, f)| {
                let at = format!("row.{}", ident(&f.wire));
                let call = finder(e, f);
                let left_out = e.left_out(f);
                if !left_out.is_empty() {
                    // A store may leave these rows out, or not.
                    let found = if f.nullable {
                        format!("match &{at} {{\n                    {OPTION}::Some(v) => tx.{call}(v)AWAIT?,\n                    {OPTION}::None => {VEC}::new(),\n                }}")
                    } else {
                        format!("tx.{call}(&{at})AWAIT?")
                    };
                    return format!(
                        "            {i} => {{\n                let mut found = {found};\n                found.retain(|row| !matches!(Self::state(row), {}));\n                {RESULT}::Ok(found)\n            }}\n",
                        either(&left_out)
                    );
                }
                if f.nullable {
                    format!("            {i} => match &{at} {{\n                {OPTION}::Some(v) => tx.{call}(v)AWAIT,\n                {OPTION}::None => {RESULT}::Ok({VEC}::new()),\n            }},\n")
                } else {
                    format!("            {i} => tx.{call}(&{at})AWAIT,\n")
                }
            })
            .collect();
        let several = self.several_checks(e, &id) + &self.lookup_checks(e);
        out.push_str(&format!(
            "    ASYNC fn find<@@S: {stores}>({unused}tx: &mut @@S, {unused}finder: usize, {unused}row: &{row}) -> {RESULT}<{VEC}<{row}>, @@S::Error> {{\n        {}\n    }}\n{several}}}\n\n",
            if finds.is_empty() {
                format!("{RESULT}::Ok({VEC}::new())")
            } else {
                format!("match finder {{\n{finds}            _ => {RESULT}::Ok({VEC}::new()),\n        }}")
            }
        ));
    }
}

/// `"a" | "b"`.
fn either(states: &[&str]) -> String {
    let each: Vec<String> = states.iter().map(|s| string_literal(s)).collect();
    each.join(" | ")
}

/// `next_<entity>_id`: the method that numbers a new row of `entity`.
fn next_id(entity: &str) -> String {
    format!("next_{}_id", noun(entity))
}

/// `load_<type>_or`: the loader of a row as `ty`.
fn loader(ty: &str, writes: bool) -> String {
    format!("{}_{}_or", if writes { "load" } else { "read" }, snake(ty))
}

/// `read_<entity>`, the lookup of a row its use case leaves as it is.
fn read(e: &EntityStore<'_>) -> String {
    format!("read_{}", noun(&e.port.entity))
}

/// `hold_<entity>`, which keeps rows from being added below a row.
pub(super) fn hold(e: &EntityStore<'_>) -> String {
    format!("hold_{}", noun(&e.port.entity))
}

/// The key column of a held row, as a field.
fn key_column(e: &EntityStore<'_>) -> String {
    ident(&e.held_by().wire)
}

/// `<entity>_by_<column>`, the lookup by a column.
pub(super) fn finder(e: &EntityStore<'_>, f: &Field) -> String {
    format!(
        "{}_by_{}",
        noun(&e.port.entity),
        snake(&type_ident(&f.wire))
    )
}

/// The case of `RunMark` for the marks of `usecase` on `entity`.
fn mark_case(domain: &DomainModel, usecase: &str, entity: &str) -> String {
    let model = writes::model(domain);
    (model.marks.iter())
        .find(|m| m.usecase == usecase && m.entity == entity)
        .map_or_else(String::new, |m| m.case.clone())
}

fn mark_cases(domain: &DomainModel) -> usize {
    writes::model(domain).marks.len()
}

const CHECK: &str = r##"/// What `conf_check_store` needs of one entity's store.
#[allow(async_fn_in_trait)]
trait @@StoreCheck {
    type Row: ::core::clone::Clone + ::core::fmt::Debug + ::core::cmp::PartialEq;
    const ENTITY: &'static str;
    const UPDATE: bool;
    const DELETE: bool;
    /// Whether the id of a deleted row may name another one.
    const AGAIN: bool;
    const NUMBERS: bool;
    const FINDERS: &'static [&'static str];

    /// `row` with the key of `key`.
    fn rekey(row: Self::Row, key: &Self::Row) -> Self::Row;
    /// Whether the two hold the same, but for a column computed from the key: [`Self::rekey`]
    /// computes none.
    fn same(row: &Self::Row, other: &Self::Row) -> bool {
        row == other
    }
    fn states() -> @VEC<&'static str>;
    fn state(row: &Self::Row) -> &'static str;
    /// Whether a lookup by the column of `row` finds `other`.
    fn finds(finder: usize, row: &Self::Row, other: &Self::Row) -> bool;
    ASYNC fn load<@@S: @Stores>(tx: &mut @@S, row: &Self::Row) -> @RESULT<@OPTION<Self::Row>, @@S::Error>;
    ASYNC fn all<@@S: @Stores>(tx: &mut @@S) -> @RESULT<@VEC<Self::Row>, @@S::Error>;
    ASYNC fn insert<@@S: @Stores>(tx: &mut @@S, row: &Self::Row) -> @RESULT<bool, @@S::Error>;
    /// `row` with an id the store numbers.
    ASYNC fn number<@@S: @Stores>(tx: &mut @@S, row: &Self::Row) -> @RESULT<Self::Row, @@S::Error>;
    ASYNC fn update<@@S: @Stores>(tx: &mut @@S, row: &Self::Row, from: &str) -> @RESULT<bool, @@S::Error>;
    ASYNC fn delete<@@S: @Stores>(tx: &mut @@S, row: &Self::Row, from: &str) -> @RESULT<bool, @@S::Error>;
    ASYNC fn find<@@S: @Stores>(tx: &mut @@S, finder: usize, row: &Self::Row) -> @RESULT<@VEC<Self::Row>, @@S::Error>;
@find_many@members}

/// `rows` as one text, in no order. A row equal to one of `known` has its text: a database may
/// give `1` back as `1.00`. One that differs from them only where `Debug` hides the value says so.
fn conf_rows_text<C: @@StoreCheck>(rows: @VEC<C::Row>, known: &[C::Row]) -> @STRING {
    let text = |r: &C::Row| {
        if let @OPTION::Some(same) = known.iter().find(|k| C::same(k, r)) {
            return format!("{same:?}");
        }
        let text = format!("{r:?}");
        let hidden = known.iter().any(|k| format!("{k:?}") == text);
        if hidden { format!("{text} with another value in a hidden column") } else { text }
    };
    let mut rows: @VEC<@STRING> = rows.iter().map(text).collect();
    rows.sort();
    if rows.is_empty() { "no row".to_string() } else { rows.join(" ") }
}

ASYNC fn conf_check_store<D: @TestDb, C: @@StoreCheck>(db: @REF, wrong: &mut @VEC<@STRING>, rows: &[C::Row]) {
    // One step in its own transaction: what it returned, as text, against `want`.
    macro_rules! step {
        ($what:expr, $want:expr, |$tx:ident| $call:expr, $show:expr) => {{
            let mut $tx = conf_stored(db.begin()AWAIT, "begin");
            let got = match $call {
                @RESULT::Ok(v) => {
                    conf_stored($tx.commit()AWAIT, "commit");
                    ($show)(v)
                }
                @RESULT::Err(e) => {
                    let e: ::std::boxed::Box<dyn ::std::error::Error + ::core::marker::Send + ::core::marker::Sync> = e.into();
                    format!("the error {e}")
                }
            };
            let want: @STRING = $want;
            if got != want {
                wrong.push(format!("{}: {}: want {want}, got {got}", C::ENTITY, $what));
            }
        }};
    }
    macro_rules! holds {
        ($when:expr, $row:expr, $of:expr) => {{
            let row: @OPTION<&C::Row> = $row;
            let known = row.map_or(&[][..], ::core::slice::from_ref);
            let want = || conf_rows_text::<C>(known.to_vec(), &[]);
            step!(format!("load {}", $when), want(), |tx| C::load(&mut tx, $of)AWAIT, |r: @OPTION<C::Row>| conf_rows_text::<C>(r.into_iter().collect(), known));
            step!(format!("all {}", $when), want(), |tx| C::all(&mut tx)AWAIT, |r| conf_rows_text::<C>(r, known));
        }};
    }
    macro_rules! writes {
        ($what:expr, $want:expr, |$tx:ident| $call:expr) => {
            step!($what, $want.to_string(), |$tx| $call, |v: bool| v.to_string())
        };
    }
    for (i, row) in rows.iter().enumerate() {
        let at = C::state(row);
        let other = C::states().into_iter().find(|s| *s != at);
        db.reset()AWAIT;
        holds!("in an empty store", @OPTION::None, row);
        writes!("insert", true, |tx| C::insert(&mut tx, row)AWAIT);
        holds!("after insert", @OPTION::Some(row), row);
        writes!("insert of the same id", false, |tx| C::insert(&mut tx, row)AWAIT);
        if C::NUMBERS {
            step!("load of the next id", "no row".to_string(), |tx| match C::number(&mut tx, row)AWAIT {
                @RESULT::Ok(r) => C::load(&mut tx, &r)AWAIT,
                @RESULT::Err(e) => @RESULT::Err(e),
            }, |r: @OPTION<C::Row>| conf_rows_text::<C>(r.into_iter().collect(), &[]));
        }
        let next = &rows[(i + 1) % rows.len()];
        if C::UPDATE {
            let to = C::rekey(next.clone(), row);
            if let @OPTION::Some(other) = other {
                writes!("update from a state the row is not in", false, |tx| C::update(&mut tx, &to, other)AWAIT);
                holds!("after an update from a state the row is not in", @OPTION::Some(row), row);
            }
            writes!("update", true, |tx| C::update(&mut tx, &to, at)AWAIT);
            holds!("after update", @OPTION::Some(&to), row);
            writes!("update back", true, |tx| C::update(&mut tx, row, C::state(&to))AWAIT);
            if rows.len() > 1 {
                writes!("update of an absent row", false, |tx| C::update(&mut tx, next, C::state(next))AWAIT);
                holds!("after the update of an absent row", @OPTION::Some(row), row);
            }
        }
        if C::DELETE {
            if let @OPTION::Some(other) = other {
                writes!("delete from a state the row is not in", false, |tx| C::delete(&mut tx, row, other)AWAIT);
                holds!("after a delete from a state the row is not in", @OPTION::Some(row), row);
            }
            writes!("delete", true, |tx| C::delete(&mut tx, row, at)AWAIT);
            holds!("after delete", @OPTION::None, row);
            writes!("delete of an absent row", false, |tx| C::delete(&mut tx, row, at)AWAIT);
            writes!("insert of a deleted row's id", C::AGAIN, |tx| C::insert(&mut tx, row)AWAIT);
            if C::NUMBERS {
                writes!("insert of the next id after a delete", true, |tx| match C::number(&mut tx, row)AWAIT {
                    @RESULT::Ok(r) => C::insert(&mut tx, &r)AWAIT,
                    @RESULT::Err(e) => @RESULT::Err(e),
                });
            }
        }
    }
    let @OPTION::Some(first) = rows.first() else {
        return;
    };
    db.reset()AWAIT;
    {
        let mut tx = conf_stored(db.begin()AWAIT, "begin");
        conf_stored(C::insert(&mut tx, first)AWAIT, "insert");
    }
    holds!("after a transaction that was dropped", @OPTION::None, first);
@several    if C::FINDERS.is_empty() {
        return;
    }
    db.reset()AWAIT;
    for row in rows {
        writes!("insert", true, |tx| C::insert(&mut tx, row)AWAIT);
    }
    for (i, finder) in C::FINDERS.iter().enumerate() {
        for row in rows {
            let want = rows.iter().filter(|r| C::finds(i, row, r)).cloned().collect();
            step!(finder, conf_rows_text::<C>(want, &[]), |tx| C::find(&mut tx, i, row)AWAIT, |r| conf_rows_text::<C>(r, rows));
        }
@looked_up    }
}

"##;
