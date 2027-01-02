//! The service layer in Go: `<Entity>Store` per entity, `Stores` and `Db` over them,
//! `Execute<Action>` per action, the conformance port over a `TestDb`, and `CheckStores`.

mod batch;

use super::super::conformance::UNIMPLEMENTED_PORT;
use super::super::go::{
    comment, doc, error_case, field_type, from_row, key_of, local, struct_decl, to_row, Line,
};
use super::super::go_port::{
    abstracted, entry_name, entry_params, first_params, method_names, params, text,
};
use super::super::ir::{DomainModel, FieldType, PortArg, Track};
use super::super::{string_literal, type_ident, writes};
use super::{
    computed, core, name, raised, sample_rows, tag_enum, ActionPlan, CoreArg, EntityStore, From,
    Member, MoreRows, Service, Source,
};

pub(super) struct Cx<'d> {
    pub domain: &'d DomainModel,
    pub service: Service<'d>,
    pub db: String,
    pub test_db: String,
    pub stores: String,
    pub runs: String,
}

/// The service layer of `domain` with its names: `None` for a model with no contract to run.
pub(super) fn cx(domain: &DomainModel) -> Option<Cx<'_>> {
    let service = super::service(domain)?;
    let [db, test_db, stores, runs] =
        ["Db", "TestDb", "Stores", "RunStore"].map(|n| name(domain, n));
    Some(Cx {
        domain,
        service,
        db,
        test_db,
        stores,
        runs,
    })
}

pub(in crate::codegen) fn print(domain: &DomainModel, out: &mut String) {
    let Some(cx) = cx(domain) else {
        return;
    };
    cx.print_stores(out);
    cx.print_helpers(out);
    cx.print_batch(out);
    let mut errors: Vec<&str> = Vec::new();
    for a in &cx.service.actions {
        if !errors.contains(&a.contract.error.as_str()) {
            errors.push(&a.contract.error);
            cx.print_failure(a, out);
        }
        cx.print_action(a, out);
    }
    if cx.service.port.harness {
        cx.print_service_port(out);
        cx.print_check(out);
    }
}

/// The method of `Stores` that returns the store of `entity`.
pub(super) fn member(entity: &str) -> String {
    let name = type_ident(entity);
    // The run marks' and events' store.
    if name == "Runs" {
        "Runs_".to_string()
    } else {
        name
    }
}

/// `By<Column>`, the lookup by a column.
pub(super) fn finder(column: &str) -> String {
    format!("By{}", type_ident(column))
}

/// The service's mapping of a detail to the error of the action's use case.
fn failure(a: &ActionPlan<'_>) -> String {
    format!("svcFail{}", a.contract.error)
}

/// `svcLoad<Type>`, or `svcRead<Type>` for a row its use case leaves as it is.
fn loader(ty: &str, writes: bool) -> String {
    format!("svc{}{ty}", if writes { "Load" } else { "Read" })
}

/// The function that loads a row of `e` its use case leaves as it is, as the store holds it.
fn reader(e: &EntityStore<'_>) -> String {
    format!("svcReadStored{}", type_ident(&e.port.entity))
}

/// The function that keeps rows from being added below a row of `e`.
fn holder(e: &EntityStore<'_>) -> String {
    format!("svcHold{}", type_ident(&e.port.entity))
}

/// The lines that hold the row with the id `at` of the store at `store`.
fn hold_call(e: &EntityStore<'_>, store: &str, at: &str, failed: &str, tab: &str) -> String {
    let hold = holder(e);
    format!("{tab}if err := {hold}(ctx, {store}, {at}); err != nil {{\n{tab}\t{failed}\n{tab}}}")
}

/// The lines that hold the rows `rows` of `e`, of the store at `store`. They declare `ids`.
fn hold_rows(e: &EntityStore<'_>, store: &str, rows: &str, failed: &str, tab: &str) -> String {
    let hold = batch::several("HoldMany", e);
    format!(
        "{tab}var ids []{}\n{tab}for _, row := range {rows} {{\n{tab}\tids = append(ids, row.{})\n{tab}}}\n{tab}if err := {hold}(ctx, {store}, ids); err != nil {{\n{tab}\t{failed}\n{tab}}}",
        e.port.key.ty,
        e.held_by().pascal
    )
}

/// The call that loads the row with the id `at` of the store at `store`.
fn load_call(e: &EntityStore<'_>, store: &str, at: &str, writes: bool) -> String {
    if writes {
        format!("{store}.Load(ctx, {at})")
    } else {
        format!("{}(ctx, {store}, {at})", reader(e))
    }
}

/// `name`, or `name_` when a parameter of the model has it.
fn free(name: &str, taken: &[String]) -> String {
    let mut name = name.to_string();
    while taken.contains(&name) {
        name.push('_');
    }
    name
}

/// The type of `param`, `name type`.
pub(super) fn type_of(param: &str) -> &str {
    param.split_once(' ').map_or(param, |(_, t)| t)
}

pub(super) fn name_of(param: &str) -> &str {
    param.split_once(' ').map_or(param, |(n, _)| n)
}

/// The signature of `m` after its name: `(ctx context.Context, id OrderId) (*OrderRow, error)`.
pub(super) fn signature(m: &Member) -> String {
    let params: String = (m.params.iter())
        .map(|(n, ty)| format!(", {n} {ty}"))
        .collect();
    let returns = if m.ok.is_empty() {
        "error".to_string()
    } else {
        format!("({}, error)", m.ok)
    };
    format!("(ctx context.Context{params}) {returns}")
}

fn print_members(ty: &str, members: &[Member], out: &mut String) {
    out.push_str(&format!("type {ty} interface {{\n"));
    for m in members {
        out.push_str(&comment(&format!("{} {}", m.name, m.doc), "\t"));
        out.push_str(&format!("\t{}{}\n", m.name, signature(m)));
    }
    out.push_str("}\n\n");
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

    fn print_stores(&self, out: &mut String) {
        out.push_str("// ── Service: what runs between a call and the store ──\n\n");
        for e in &self.service.entities {
            self.print_store(e, out);
        }
        self.print_runs(out);
        out.push_str(&doc(
            &self.stores,
            &[
                "holds the stores of one transaction: what each reads and writes is part of it."
                    .to_string(),
            ],
            "",
        ));
        out.push_str(&format!("type {} interface {{\n", self.stores));
        for e in &self.service.entities {
            out.push_str(&format!(
                "\t{}() {}\n",
                member(&e.port.entity),
                self.store_name(e)
            ));
        }
        if self.domain.keeps_runs() {
            out.push_str(&format!("\tRuns() {}\n", self.runs));
        }
        out.push_str("}\n\n");
        out.push_str(&doc(
            &self.db,
            &[
                vec!["is the database of the service.".to_string()],
                super::isolation_doc(&self.service)
                    .map(|l| l.replace('`', ""))
                    .to_vec(),
            ]
            .concat(),
            "",
        ));
        out.push_str(&format!(
            "type {} interface {{\n\t// Transaction runs body in one transaction and commits when it returns nil. It rolls back\n\t// when body returns an error, which it returns, or panics. Another error it returns is the\n\t// database's own: nothing of the transaction was stored.\n\tTransaction(ctx context.Context, body func(ctx context.Context, stores {}) error) error\n}}\n\n",
            self.db, self.stores
        ));
    }

    fn print_store(&self, e: &EntityStore<'_>, out: &mut String) {
        let ty = self.store_name(e);
        out.push_str(&doc(
            &ty,
            &[
                format!(
                    "reads and writes the {} rows, inside the transaction it was given to.",
                    e.port.entity
                ),
                "Each method's error is the store's own, when the store fails.".to_string(),
            ]
            .into_iter()
            .chain(
                (self.locking_members(e).iter())
                    .chain(&self.several_members(e))
                    .map(|m| {
                        format!(
                            "A store may also have {}{}. {}",
                            m.name,
                            signature(m),
                            m.doc
                        )
                    }),
            )
            .collect::<Vec<_>>(),
            "",
        ));
        print_members(&ty, &self.store_members(e), out);
    }

    /// The methods a store of `e` may have besides [`Self::store_members`].
    pub(super) fn locking_members(&self, e: &EntityStore<'_>) -> Vec<Member> {
        let read = e.read.then(|| self.read_member(e));
        let hold = e.hold.then(|| self.hold_member(e));
        read.into_iter().chain(hold).collect()
    }

    /// It keeps rows from being added below a row.
    fn hold_member(&self, e: &EntityStore<'_>) -> Member {
        let id = [("id", e.port.key.ty.clone())];
        Member::new(&super::HOLD_DOC.replace('`', ""), "Hold", &id, "")
    }

    /// It loads a row its use case leaves as it is.
    fn read_member(&self, e: &EntityStore<'_>) -> Member {
        Member::new(
            &super::read_doc("nil", "Load").replace('`', ""),
            "Read",
            &[("id", e.port.key.ty.clone())],
            &format!("*{}", e.port.ty),
        )
    }

    /// The methods of the store of `e`.
    pub(super) fn store_members(&self, e: &EntityStore<'_>) -> Vec<Member> {
        let (id, row) = (&e.port.key.ty, &e.port.ty);
        let mut out = vec![Member::new(
            "returns the row with this id, or nil. Hold it until the transaction ends (SELECT .. FOR UPDATE).",
            "Load",
            &[("id", id.clone())],
            &format!("*{row}"),
        )];
        for f in &e.finders {
            out.push(Member::new(
                &format!(
                    "returns every row whose {} is the value. Hold them until the transaction ends.{}{}{}",
                    f.wire,
                    e.changed_doc(f),
                    super::joins_doc(e.guarded.contains(&f.wire)),
                    e.left_out_doc(f).replace('`', "")
                ),
                &finder(&f.wire),
                &[("value", field_type(&f.ty))],
                &format!("[]{row}"),
            ));
        }
        out.push(Member::new(
            &format!("returns every row. The tests read it, and so does a use case whose condition ranges over all of them.{}", super::joins_doc(e.whole)),
            "All",
            &[],
            &format!("[]{row}"),
        ));
        out.push(Member::new(
            "stores a new row: false, and nothing stored, when a row has its id or a deleted one had it.",
            "Insert",
            &[("row", row.clone())],
            "bool",
        ));
        if e.numbers {
            out.push(Member::new(
                "returns an id no row has and no deleted one had, for a new row the service gives none.",
                "NextId",
                &[],
                id,
            ));
        }
        let from = e.sum.map(|sum| ("from", tag_enum(sum).to_string()));
        let with_from = |first: (&'static str, String)| -> Vec<(&'static str, String)> {
            std::iter::once(first).chain(from.clone()).collect()
        };
        let still = match e.sum {
            Some(sum) => format!("where its {} is still from", sum.tag.wire),
            None => "where there is one".to_string(),
        };
        if e.update {
            out.push(Member::new(
                &format!("stores every column of row over the row with its id, {still}: false, and nothing stored, otherwise."),
                "Update",
                &with_from(("row", row.clone())),
                "bool",
            ));
        }
        if e.delete {
            out.push(Member::new(
                &format!(
                    "deletes the row with this id, {still}: false, and nothing deleted, otherwise."
                ),
                "Delete",
                &with_from(("id", id.clone())),
                "bool",
            ));
        }
        out
    }

    fn print_runs(&self, out: &mut String) {
        if !self.domain.keeps_runs() {
            return;
        }
        out.push_str(&doc(
            &self.runs,
            &[
                "keeps the run marks of the use cases split into transactions, and the events raised.".to_string(),
                "Each method's error is the store's own, when the store fails.".to_string(),
            ],
            "",
        ));
        print_members(&self.runs, &self.run_members(), out);
    }

    /// The methods of `RunStore`.
    pub(super) fn run_members(&self) -> Vec<Member> {
        let [mark, write, event] =
            ["RunMark", "MarkWrite", "RaisedEvent"].map(|n| writes::name(self.domain, n));
        let mut out = Vec::new();
        if !self.domain.marks.is_empty() {
            out.push(Member::new(
                "writes the run mark of a use case on a row where the row's mark is still at w.From, or still absent where that is 0. False, and nothing written, otherwise.",
                "WriteMark",
                &[("w", write)],
                "bool",
            ));
            out.push(Member::new(
                "returns every run mark. The tests read it.",
                "Marks",
                &[],
                &format!("[]{mark}"),
            ));
        }
        if !self.domain.events.is_empty() {
            out.push(Member::new(
                "records a raised event.",
                "RecordEvent",
                &[("e", event.clone())],
                "",
            ));
            out.push(Member::new(
                "reports whether the event was raised: the use case it triggers runs on no other.",
                "HasEvent",
                &[("e", event.clone())],
                "bool",
            ));
            out.push(Member::new(
                "returns every raised event. The tests read it.",
                "Events",
                &[],
                &format!("[]{event}"),
            ));
        }
        out
    }

    /// What every action shares: the transaction, a loader per entity, and the commit store.
    fn print_helpers(&self, out: &mut String) {
        let (db, stores) = (&self.db, &self.stores);
        out.push_str(&format!(
            "// svcRun runs body in one transaction. An error of the database itself is a *StoreFailed.\nfunc svcRun[T any](ctx context.Context, db {db}, usecase string, fail func(error) error, body func(ctx context.Context, stores {stores}) (T, error)) (T, error) {{\n\tvar out, none T\n\tvar failed error\n\terr := db.Transaction(ctx, func(ctx context.Context, stores {stores}) error {{\n\t\tout, failed = body(ctx, stores)\n\t\treturn failed\n\t}})\n\tif failed != nil {{\n\t\treturn none, failed\n\t}}\n\tif err != nil {{\n\t\treturn none, fail(&StoreFailed{{UseCase: usecase, Cause: err}})\n\t}}\n\treturn out, nil\n}}\n\n"
        ));
        for e in &self.service.entities {
            if e.read {
                let sig = signature(&self.read_member(e));
                out.push_str(&format!(
                    "// {0} loads a row its use case leaves as it is.\nfunc {0}(ctx context.Context, store {1}, id {2}) (*{3}, error) {{\n\tif r, ok := store.(interface {{\n\t\tRead{sig}\n\t}}); ok {{\n\t\treturn r.Read(ctx, id)\n\t}}\n\treturn store.Load(ctx, id)\n}}\n\n",
                    reader(e),
                    self.store_name(e),
                    e.port.key.ty,
                    e.port.ty
                ));
            }
            if e.hold {
                let sig = signature(&self.hold_member(e));
                out.push_str(&format!(
                    "// {0} keeps rows from being added below a row.\nfunc {0}(ctx context.Context, store {1}, id {2}) error {{\n\tif h, ok := store.(interface {{\n\t\tHold{sig}\n\t}}); ok {{\n\t\treturn h.Hold(ctx, id)\n\t}}\n\treturn nil\n}}\n\n",
                    holder(e),
                    self.store_name(e),
                    e.port.key.ty
                ));
            }
            self.print_several(e, out);
            let types = || (e.domain_type().into_iter()).chain([&e.port.ty]);
            let loaders = types().flat_map(|ty| [(ty, true), (ty, false)]);
            for (ty, writes) in loaders {
                if !self.service.loaded(e, ty, writes) {
                    continue;
                }
                let id = &e.port.key.ty;
                let from_row = from_row(self.domain, ty);
                let state = e.sum.is_some_and(|s| s.name == *ty);
                let (none, row) = if state {
                    ("nil".to_string(), format!("\tstate, err := {from_row}(*row)\n\tif err != nil {{\n\t\treturn nil, &StoreFailed{{UseCase: usecase, Cause: err}}\n\t}}\n\treturn state, nil\n"))
                } else if e.record.is_some_and(|r| r.name == *ty) {
                    (
                        format!("{ty}{{}}"),
                        format!("\treturn {from_row}(*row), nil\n"),
                    )
                } else {
                    (format!("{ty}{{}}"), "\treturn *row, nil\n".to_string())
                };
                out.push_str(&format!(
                    "func {}(ctx context.Context, stores {stores}, id {id}, usecase string) ({ty}, error) {{\n\trow, err := {}\n\tif err != nil {{\n\t\treturn {none}, &StoreFailed{{UseCase: usecase, Cause: err}}\n\t}}\n\tif row == nil {{\n\t\treturn {none}, &NotFound{{UseCase: usecase, Entity: {}, Id: {}}}\n\t}}\n{row}}}\n\n",
                    loader(ty, writes),
                    load_call(e, &format!("stores.{}()", member(&e.port.entity)), "id", writes),
                    string_literal(&e.port.entity),
                    // gofmt spaces an operator here, and not in the argument of a call.
                    text(self.domain, "id", &FieldType::Id(id.clone()))
                        .replace("+\",\"+", " + \",\" + ")
                ));
            }
        }
        let [row_write, mark_write, event] =
            ["RowWrite", "MarkWrite", "RaisedEvent"].map(|n| writes::name(self.domain, n));
        out.push_str(&format!(
            "// svcCommit commits what a result writes through the stores of a transaction.\ntype svcCommit struct {{\n\tstores {stores}\n}}\n\nfunc (c svcCommit) WriteRow(ctx context.Context, w {row_write}) (bool, error) {{\n\tswitch w.Entity {{\n"
        ));
        for e in &self.service.entities {
            let (id, row) = (&e.port.key.ty, &e.port.ty);
            let at = format!("c.stores.{}()", member(&e.port.entity));
            let from = e
                .sum
                .map(|sum| format!(", {}(w.Expected.Value)", tag_enum(sum)))
                .unwrap_or_default();
            out.push_str(&format!("\tcase {}:\n", string_literal(&e.port.entity)));
            if e.delete {
                out.push_str(&format!(
                    "\t\tif id, ok := w.Id.({id}); ok && w.Delete {{\n\t\t\treturn {at}.Delete(ctx, id{from})\n\t\t}}\n"
                ));
            }
            out.push_str(&format!(
                "\t\tif row, ok := w.Row.({row}); ok && w.Expected.Absent {{\n\t\t\treturn {at}.Insert(ctx, row)\n\t\t}}"
            ));
            if e.update {
                out.push_str(&format!(
                    " else if ok {{\n\t\t\treturn {at}.Update(ctx, row{from})\n\t\t}}"
                ));
            }
            out.push('\n');
        }
        let mark = if self.domain.marks.is_empty() {
            "false, nil"
        } else {
            "c.stores.Runs().WriteMark(ctx, w)"
        };
        let record = if self.domain.events.is_empty() {
            "nil"
        } else {
            "c.stores.Runs().RecordEvent(ctx, e)"
        };
        out.push_str(&format!(
            "\t}}\n\treturn false, nil\n}}\n\nfunc (c svcCommit) WriteMark(ctx context.Context, w {mark_write}) (bool, error) {{\n\treturn {mark}\n}}\n\nfunc (c svcCommit) RecordEvent(ctx context.Context, e {event}) error {{\n\treturn {record}\n}}\n\n"
        ));
    }

    /// `svcFail<Error>`: a detail as the error of its use case.
    fn print_failure(&self, a: &ActionPlan<'_>, out: &mut String) {
        let error = &a.contract.error;
        let usecase = &a.method.usecase;
        let mut cases = String::new();
        for case in ["NotEnabled", "NotFound", "StoreFailed"] {
            cases.push_str(&format!(
                "\tcase *{case}:\n\t\treturn &{error}{{Kind: {}, Err: e}}\n",
                error_case(self.domain, usecase, case)
            ));
        }
        out.push_str(&format!(
            "// {0} returns the detail err as a *{error}, and any other error as it is.\nfunc {0}(err error) error {{\n\tswitch e := err.(type) {{\n{cases}\t}}\n\treturn err\n}}\n\n",
            failure(a)
        ));
    }

    /// The parameters of `a` that its caller passes, `name type`.
    pub(super) fn call_params(&self, a: &ActionPlan<'_>) -> Vec<String> {
        (a.method.passed())
            .zip(params(a.method))
            .filter(|(arg, _)| arg.of_call())
            .map(|(_, p)| p)
            .collect()
    }

    /// The values the service gives, `name type`.
    pub(super) fn value_params(&self, a: &ActionPlan<'_>) -> Vec<String> {
        (a.method.passed())
            .zip(params(a.method))
            .filter(|(arg, _)| !arg.of_call())
            .map(|(_, p)| p)
            .collect()
    }

    /// Those of them the store numbers when the service leaves them out.
    fn numbered_params(&self, a: &ActionPlan<'_>) -> Vec<String> {
        (self.value_params(a).into_iter())
            .filter(|p| (a.numbered.iter()).any(|n| local(n.input) == name_of(p)))
            .collect()
    }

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
        let stores = &self.stores;
        let [context, values_ty, new_values, execute] = [
            format!("{}Context", m.name),
            format!("{}Values", m.name),
            format!("New{}Values", m.name),
            format!("Execute{}", m.name),
        ]
        .map(|n| name(self.domain, &n));
        let open = a.open();
        let usecase = string_literal(&m.usecase);
        let ids = self.call_params(a);
        let given = self.value_params(a);
        out.push_str(&doc(
            &context,
            &[format!(
                "is what {} of {} may depend on: the rows it loaded, each in a state it runs from.",
                if open {
                    "the values"
                } else {
                    "the caller's check"
                },
                m.action
            )],
            "",
        ));
        let mut fields: Vec<Line> = Vec::new();
        let mut field = |name: String, ty: String| {
            fields.push(Line::Cells(vec![name, ty]));
        };
        if let Some(c) = &a.contract.caller {
            field("By".to_string(), c.name.clone());
        }
        for (r, row) in m.rows.iter().enumerate() {
            field(type_ident(&row.name), self.row_type(a, r).to_string());
        }
        for (arg, p) in m.passed().zip(params(m)).skip(m.passed_rows()) {
            if arg.of_call() {
                field(type_ident(arg.name()), type_of(&p).to_string());
            }
        }
        for l in &a.lists {
            field(type_ident(&l.name), format!("[]{}", l.ty));
        }
        out.push_str(&struct_decl(&context, &fields));
        if open {
            out.push_str(&doc(
                &values_ty,
                &[
                    format!("holds the values the model leaves open in {}.", m.action),
                    format!("{new_values} makes one, so that a new value of the model is a compile error."),
                ],
                "",
            ));
            let numbered = self.numbered_params(a);
            let cells: Vec<Line> = given
                .iter()
                .map(|p| {
                    // Exported, since the constructor does not take it.
                    let (name, star) = if numbered.contains(p) {
                        (type_ident(name_of(p)), "*")
                    } else {
                        (name_of(p).to_string(), "")
                    };
                    Line::Cells(vec![name, format!("{star}{}", type_of(p))])
                })
                .chain(a.more.iter().map(|more| {
                    Line::Cells(vec![
                        type_ident(&more.field(&self.service)),
                        format!("[]{}", more.ty(self.domain, &self.service)),
                    ])
                }))
                .collect();
            out.push_str(&struct_decl(&values_ty, &cells));
            out.push_str(&doc(
                &new_values,
                &[format!("returns the values of {}:", m.action)],
                "",
            ));
            out.push_str("//\n");
            for (p, line) in given.iter().zip(super::value_docs(a)) {
                let set = if numbered.contains(p) {
                    format!(" Set {} to give one.", type_ident(name_of(p)))
                } else {
                    String::new()
                };
                out.push_str(&format!("//   - {}: {line}{set}\n", name_of(p)));
            }
            for more in &a.more {
                let field = type_ident(&more.field(&self.service));
                out.push_str(&format!(
                    "//   - {field}: {} Set it to give some.\n",
                    more.doc(&self.service)
                ));
            }
            let required: Vec<String> = given
                .iter()
                .filter(|p| !numbered.contains(p))
                .cloned()
                .collect();
            let set: Vec<String> = required
                .iter()
                .map(|p| format!("{0}: {0}", name_of(p)))
                .collect();
            out.push_str(&format!(
                "func {new_values}({}) {values_ty} {{\n\treturn {values_ty}{{{}}}\n}}\n\n",
                required.join(", "),
                set.join(", ")
            ));
        }

        for more in &a.more {
            self.print_more_row(*more, out);
        }

        let taken: Vec<String> = ids.iter().map(|p| name_of(p).to_string()).collect();
        let values = free(if open { "values" } else { "allow" }, &taken);
        let hook = if open {
            format!("{values} func(ctx context.Context, cx {context}, stores {stores}) ({values_ty}, error)")
        } else {
            format!("{values} ...func(ctx context.Context, cx {context}, stores {stores}) error")
        };
        let mut shared: Vec<String> = first_params(a.contract).split_off(1);
        shared.extend(ids.iter().cloned());
        shared.push(hook);
        let shared: String = shared.iter().map(|p| format!(", {p}")).collect();
        let stores_arg = free("stores", &taken);
        out.push_str(&format!(
            "func svcPrepare{}(ctx context.Context, {stores_arg} {stores}{shared}) (none {}, err error) {{\n{}}}\n\n",
            m.name,
            m.write,
            self.prepare_body(a, &stores_arg, &values, &context, &taken)
        ));

        if a.added() {
            return;
        }
        let mut lines = vec![format!(
            "runs {} (the action {}) in one transaction: it loads the rows, checks that the use case runs from their states, {}runs the core, and commits what that returns.",
            m.usecase,
            m.action,
            if open {
                format!("asks {values} for what the model leaves open, ")
            } else {
                format!("asks each {values}, ")
            }
        )];
        lines.push(format!(
            "Its error is a *{} when the use case does not run or the store fails{}.",
            a.contract.error,
            if open {
                format!(", or what {values} returns, which runs inside the transaction")
            } else {
                format!(", or what an {values} returns, which runs inside the transaction: the place for a rule of who may run it on which row. The model leaves no value open")
            }
        ));
        if !a.more.is_empty() {
            lines.push("Each further row the values list runs in the same transaction, and a refused one rolls back the call.".to_string());
        }
        lines.extend(super::asked_docs(&values, &self.db, true).map(|l| l.replace('`', "")));
        lines.extend(
            super::seen_docs(a, local)
                .iter()
                .map(|l| l.replace('`', "")),
        );
        lines.extend(super::batch::costs(self.domain, &self.service, a));
        out.push_str(&doc(&execute, &lines, ""));
        let db = free("db", &taken);
        let (keep, asked, added) =
            self.more_rows(a, &taken, &stores_arg, &values, &context, &values_ty);
        let pass: String = (a.contract.caller.iter().map(|_| "by"))
            .chain(ids.iter().map(|p| name_of(p)))
            .chain([asked.as_str()])
            .map(|n| format!(", {n}"))
            .collect::<String>()
            + if open { "" } else { "..." };
        out.push_str(&format!(
            "func {execute}(ctx context.Context, {db} {}{shared}) ({}, error) {{\n\treturn svcRun(ctx, {db}, {usecase}, {fail}, func(ctx context.Context, {stores_arg} {stores}) ({1}, error) {{\n{keep}\t\tout, err := svcPrepare{}(ctx, {stores_arg}{pass})\n\t\tif err != nil {{\n\t\t\treturn out, err\n\t\t}}\n{added}\t}})\n}}\n\n",
            self.db,
            m.write,
            m.name,
            fail = failure(a),
        ));
    }

    /// The type of one further row of a call: the rows it names but the parent, which the call
    /// creates, and the values the model leaves open in it.
    fn print_more_row(&self, more: MoreRows, out: &mut String) {
        let step = more.step(&self.service);
        let ids = self.call_params(step);
        let mut fields: Vec<Line> = (more.given_rows(&self.service).into_iter())
            .map(|r| {
                let p = &ids[r];
                Line::Cells(vec![type_ident(name_of(p)), type_of(p).to_string()])
            })
            .collect();
        if step.open() {
            let ty = name(self.domain, &format!("{}Values", step.method.name));
            fields.push(Line::Cells(vec!["Values".to_string(), ty]));
        }
        let ty = more.ty(self.domain, &self.service);
        out.push_str(&doc(
            &ty,
            &[format!(
                "is one {} row of a call of {} after the first.",
                more.row(&self.service).child,
                step.method.usecase
            )],
            "",
        ));
        out.push_str(&struct_decl(&ty, &fields));
    }

    /// What `Execute..` does: the variables that keep the further rows the values list, the
    /// values function that fills them, and what comes after the core.
    fn more_rows(
        &self,
        a: &ActionPlan<'_>,
        taken: &[String],
        stores: &str,
        values: &str,
        context: &str,
        values_ty: &str,
    ) -> (String, String, String) {
        let commit = writes::name(self.domain, "CommitWrites");
        let fail = failure(a);
        if !a.batched() {
            return (
                String::new(),
                values.to_string(),
                format!("\t\treturn out, {fail}({commit}(ctx, svcCommit{{{stores}}}, out))\n"),
            );
        }
        let usecase = string_literal(&a.method.usecase);
        let store_failed = format!("{fail}(&StoreFailed{{UseCase: {usecase}, Cause: err}})");
        let lists: Vec<(String, String)> = (a.more.iter())
            .map(|more| {
                let list = free(&local(&more.field(&self.service)), taken);
                (list, more.ty(self.domain, &self.service))
            })
            .collect();
        let held: Vec<String> = (taken.iter().cloned())
            .chain(lists.iter().map(|(list, _)| list.clone()))
            .collect();
        let (batch, named) = (free("batch", &held), free("named", &held));
        let mut keep = format!("\t\t{batch} := svcBatched({stores})\n\t\t{stores} = {batch}\n");
        let mut set = String::new();
        let mut added = format!(
            "\t\tif err := {commit}(ctx, svcCommit{{{stores}}}, out); err != nil {{\n\t\t\treturn out, {fail}(err)\n\t\t}}\n"
        );
        for (more, (list, ty)) in a.more.iter().zip(&lists) {
            let step = more.step(&self.service);
            let of = more.row(&self.service);
            let field = type_ident(&more.field(&self.service));
            keep.push_str(&format!("\t\tvar {list} []{ty}\n"));
            set.push_str(&format!("\t\t\t{list} = given.{field}\n"));
            let ids = self.call_params(step);
            let args: String = (ids.iter().enumerate())
                .map(|(r, p)| match more.of_call(&self.service, r) {
                    _ if r == of.at => ", created".to_string(),
                    Some(own) => format!(", {}", name_of(&self.call_params(a)[own])),
                    None => format!(", row.{}", type_ident(name_of(p))),
                })
                .collect();
            let by = if a.contract.caller.is_some() {
                ", by"
            } else {
                ""
            };
            let given = if step.open() {
                let [context, values_ty] = ["Context", "Values"]
                    .map(|s| name(self.domain, &format!("{}{s}", step.method.name)));
                format!(
                    ", func(context.Context, {context}, {}) ({values_ty}, error) {{\n\t\t\t\t\treturn row.Values, nil\n\t\t\t\t}}",
                    self.stores
                )
            } else {
                String::new()
            };
            for (e, rows, writes) in more.prefetched(&self.service) {
                let e = &self.service.entities[e];
                let rows: String = (rows.iter())
                    .map(|r| format!(", row.{}", type_ident(name_of(&ids[*r]))))
                    .collect();
                added.push_str(&format!(
                    "\t\tif len({list}) > 0 {{\n\t\t\tvar {named} []{}\n\t\t\tfor _, row := range {list} {{\n\t\t\t\t{named} = append({named}{rows})\n\t\t\t}}\n\t\t\tif _, err := {}(ctx, {named}); err != nil {{\n\t\t\t\treturn out, {store_failed}\n\t\t\t}}\n\t\t}}\n",
                    e.port.key.ty,
                    self.ahead(e, writes, &batch)
                ));
            }
            let total: String = (more.total(&self.service).iter())
                .flat_map(|total| total.from.iter().map(move |(f, from)| (total, f, from)))
                .map(|(total, f, from)| {
                    let from = type_ident(from);
                    let field = match self.domain.outcome_case(total.call) {
                        Some(case) => format!("{case}.{}", type_ident(total.field)),
                        None => type_ident(total.field),
                    };
                    match self.domain.outcome_case(f) {
                        Some(case) => format!(
                            "\t\t\t\tif next.{case} != nil {{\n\t\t\t\t\tout.{field} = next.{case}.{from}\n\t\t\t\t}}\n"
                        ),
                        None => format!("\t\t\t\tout.{field} = next.{from}\n"),
                    }
                })
                .collect();
            added.push_str(&format!(
                "\t\tfor _, w := range out.{writes}().Rows {{\n\t\t\tcreated, ok := w.Id.({id})\n\t\t\tif !ok || !w.Expected.Absent {{\n\t\t\t\tcontinue\n\t\t\t}}\n\t\t\tfor _, row := range {list} {{\n\t\t\t\tnext, err := svcPrepare{name}(ctx, {stores}{by}{args}{given})\n\t\t\t\tif err != nil {{\n\t\t\t\t\treturn out, err\n\t\t\t\t}}\n\t\t\t\tif err := {commit}(ctx, svcCommit{{{stores}}}, next); err != nil {{\n\t\t\t\t\treturn out, {fail}(err)\n\t\t\t\t}}\n{total}\t\t\t}}\n\t\t}}\n",
                id = type_of(&ids[of.at]),
                name = step.method.name,
                writes = writes::go::writes_method(self.domain),
            ));
        }
        added.push_str(&format!(
            "\t\treturn out, {fail}({batch}.flush(ctx, {usecase}))\n"
        ));
        if a.more.is_empty() {
            return (keep, values.to_string(), added);
        }
        let numbered = self.numbered_ahead(a, &lists, &batch, &store_failed);
        if !numbered.is_empty() {
            set = format!(
                "\t\t\tif err != nil {{\n\t\t\t\treturn given, err\n\t\t\t}}\n{set}{numbered}"
            );
        }
        let asked = format!(
            "func(ctx context.Context, cx {context}, stores {}) ({values_ty}, error) {{\n\t\t\tgiven, err := {values}(ctx, cx, stores)\n{set}\t\t\treturn given, err\n\t\t}}",
            self.stores
        );
        (keep, asked, added)
    }

    fn prepare_body(
        &self,
        a: &ActionPlan<'_>,
        stores: &str,
        values: &str,
        context: &str,
        taken: &[String],
    ) -> String {
        let m = a.method;
        let first = a.fns[0];
        let fail = failure(a);
        let usecase = string_literal(&m.usecase);
        let not_enabled = format!("return none, {fail}(&NotEnabled{{UseCase: {usecase}}})");
        let store_failed =
            format!("return none, {fail}(&StoreFailed{{UseCase: {usecase}, Cause: err}})");
        let mut b = String::new();
        // The loaded rows and lists, by names no parameter of the model has.
        let row = |r: usize| free(&format!("row{}", r + 1), taken);
        let list = |l: usize| free(&format!("list{}", l + 1), taken);
        let core = core(self.domain, a);
        let holds = a.holds(&self.service);
        let mut at: Vec<String> = (0..first.rows.len()).map(row).collect();
        let narrow = |r: usize, row: &mut String, b: &mut String| match a
            .narrowed(self.domain, r)
            .as_deref()
        {
            None => {}
            Some([one]) => {
                let state = free(&format!("state{}", r + 1), taken);
                b.push_str(&format!(
                    "\t{state}, ok := {}.({})\n\tif !ok {{\n\t\t{not_enabled}\n\t}}\n",
                    row, one.name
                ));
                *row = state;
            }
            Some(some) => {
                let cases: Vec<&str> = some.iter().map(|v| v.name.as_str()).collect();
                b.push_str(&format!(
                    "\tswitch {}.(type) {{\n\tcase {}:\n\tdefault:\n\t\t{not_enabled}\n\t}}\n",
                    row,
                    cases.join(", ")
                ));
            }
        };
        let id_of = |r: usize| match first.rows[r].named_by {
            Some(_) => free(&format!("id{}", r + 1), taken),
            None => local(&m.rows[r].name),
        };
        for step in a.load_steps(&self.service) {
            let entity = &first.rows[step[0]].entity;
            let e = self.entity(entity);
            let writes = a.writes(&self.service, e);
            let held = step.iter().any(|r| holds.rows[*r]);
            // Loads the row at `id` into `into`, `ind` tabs in.
            let load = |r: usize, into: &str, id: &str, ind: &str| {
                let hold = match held {
                    true => {
                        let store = format!("{stores}.{}()", member(entity));
                        format!("{}\n", hold_call(e, &store, id, &store_failed, ind))
                    }
                    false => String::new(),
                };
                let loader = loader(e.loaded_as(&first.rows[r].ty), writes);
                format!(
                    "{hold}{ind}{into} {loader}(ctx, {stores}, {id}, {usecase})\n{ind}if err != nil {{\n{ind}\treturn none, {fail}(err)\n{ind}}}\n"
                )
            };
            for r in &step {
                let Some(by) = &first.rows[*r].named_by else {
                    continue;
                };
                let id = id_of(*r);
                let of = &first.rows[by.row];
                let several = (self.domain.sums.iter()).any(|s| s.entity == of.entity)
                    && a.narrowed(self.domain, by.row)
                        .is_none_or(|states| states.len() > 1);
                let key = match several {
                    true => format!(
                        "{}({}).{}",
                        to_row(self.domain, self.entity(&of.entity).loaded_as(&of.ty)),
                        at[by.row],
                        by.field.pascal
                    ),
                    false => {
                        let state = (self.domain.sums.iter()).any(|s| s.entity == of.entity);
                        let field = match state {
                            true => format!("{}()", by.field.domain_pascal()),
                            false => by.field.pascal.clone(),
                        };
                        format!("{}.{field}", at[by.row])
                    }
                };
                b.push_str(&match by.field.nullable {
                    true => {
                        let key_at = free(&format!("key{}", r + 1), taken);
                        format!("\t{key_at} := {key}\n\tif {key_at} == nil {{\n\t\t{not_enabled}\n\t}}\n\t{id} := *{key_at}\n")
                    }
                    false => format!("\t{id} := {key}\n"),
                });
            }
            let ids: Vec<String> = step.iter().map(|r| id_of(*r)).collect();
            if let (&[x, y], [low, high]) = (step.as_slice(), ids.as_slice()) {
                let ordered = free(&format!("ordered{}", x + 1), taken);
                b.push_str(&format!(
                    "\t// In the order of their ids, so that two calls do not wait for each other.\n\t{ordered} := {low} <= {high}\n\tif !{ordered} {{\n\t\t{low}, {high} = {high}, {low}\n\t}}\n"
                ));
                b.push_str(&load(x, &format!("{}, err :=", at[x]), low, "\t"));
                b.push_str(&load(y, &format!("{}, err :=", at[y]), high, "\t"));
                b.push_str(&format!(
                    "\tif !{ordered} {{\n\t\t{0}, {1} = {1}, {0}\n\t}}\n",
                    at[x], at[y]
                ));
            } else {
                if step.len() > 1 {
                    let [sorted, id] =
                        ["sorted", "id"].map(|n| free(&format!("{n}{}of", step[0] + 1), taken));
                    b.push_str(&format!(
                        "\t// In the order of their ids, so that two calls do not wait for each other.\n\t{sorted} := []{}{{{}}}\n\tslices.Sort({sorted})\n\tfor _, {id} := range {sorted} {{\n{}\t}}\n",
                        m.rows[step[0]].ty,
                        ids.join(", "),
                        load(step[0], "_, err :=", &id, "\t\t")
                    ));
                }
                for (r, id) in step.iter().zip(&ids) {
                    b.push_str(&load(*r, &format!("{}, err :=", at[*r]), id, "\t"));
                }
            }
            for r in &step {
                if a.names_a_row(*r) {
                    narrow(*r, &mut at[*r], &mut b);
                }
            }
        }
        for (r, row) in at.iter_mut().enumerate() {
            if !a.names_a_row(r) {
                narrow(r, row, &mut b);
            }
        }
        self.print_lists(
            a,
            &holds.lists,
            stores,
            &at,
            &list,
            taken,
            &store_failed,
            &mut b,
        );

        let given = free("given", taken);
        let mut fields: Vec<String> = Vec::new();
        fields.extend(a.contract.caller.iter().map(|_| "By: by".to_string()));
        for (r, decl) in m.rows.iter().enumerate() {
            fields.push(format!("{}: {}", type_ident(&decl.name), at[r]));
        }
        for arg in m.passed().skip(m.passed_rows()).filter(PortArg::of_call) {
            fields.push(format!("{}: {}", type_ident(arg.name()), local(arg.name())));
        }
        for (i, l) in a.lists.iter().enumerate() {
            fields.push(format!("{}: {}", type_ident(&l.name), list(i)));
        }
        let context = format!("{context}{{{}}}", fields.join(", "));
        b.push_str(&if a.open() {
                format!("\t{given}, err := {values}(ctx, {context}, {stores})\n\tif err != nil {{\n\t\treturn none, err\n\t}}\n")
            } else {
                let check = free("check", taken);
                format!("\tfor _, {check} := range {values} {{\n\t\tif err := {check}(ctx, {context}, {stores}); err != nil {{\n\t\t\treturn none, err\n\t\t}}\n\t}}\n")
            });
        for n in &a.numbered {
            let id = type_ident(&local(n.input));
            b.push_str(&format!(
                "\tif {given}.{id} == nil {{\n\t\tid, err := {stores}.{}().NextId(ctx)\n\t\tif err != nil {{\n\t\t\t{store_failed}\n\t\t}}\n\t\t{given}.{id} = &id\n\t}}\n",
                member(n.entity)
            ));
        }
        let args: Vec<String> = core
            .args
            .iter()
            .map(|arg| match arg {
                CoreArg::Row(r, _) => at[*r].clone(),
                CoreArg::Mark { name, decl } => format!("{}{{Id: {}}}", decl.name, local(name)),
                CoreArg::Called(name) => local(name),
                CoreArg::List(l) => list(*l),
                CoreArg::Given(name) if a.numbered_by(name).is_some() => {
                    format!("*{given}.{}", type_ident(&local(name)))
                }
                CoreArg::Given(name) => format!("{given}.{}", local(name)),
            })
            .collect();
        let call = format!("{}({})", core.name, args.join(", "));
        match raised(self.service.port, a) {
            None => b.push_str(&format!("\treturn {call}\n")),
            // After the core: the order of the model's checks (docs/design/pbt-conformance.md).
            Some(event) => b.push_str(&format!(
                "\tout, err := {call}\n\tif err != nil {{\n\t\treturn none, err\n\t}}\n\traised, err := {stores}.Runs().HasEvent(ctx, {})\n\tif err != nil {{\n\t\t{store_failed}\n\t}}\n\tif !raised {{\n\t\t{not_enabled}\n\t}}\n\treturn out, nil\n",
                local(&event.name)
            )),
        }
        b
    }

    /// The related rows, each list after those it starts from, no row twice.
    #[allow(clippy::too_many_arguments)] // the names prepare_body has chosen
    fn print_lists(
        &self,
        a: &ActionPlan<'_>,
        holds: &[bool],
        stores: &str,
        at: &[String],
        list: &dyn Fn(usize) -> String,
        taken: &[String],
        store_failed: &str,
        b: &mut String,
    ) {
        // A state holds only its own columns: a key is read from the row as stored.
        let flat = |r: usize| {
            let row = &a.fns[0].rows[r];
            let e = self.entity(&row.entity);
            let ty = e.loaded_as(&row.ty);
            if *ty == e.port.ty {
                (at[r].clone(), None)
            } else {
                (
                    free(&format!("flat{}", r + 1), taken),
                    Some(format!("{}({})", to_row(self.domain, ty), at[r])),
                )
            }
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
                b.push_str(&format!("\t{name} := {value}\n"));
            }
        }
        for (i, l) in a.lists.iter().enumerate() {
            let name = list(i);
            let e = self.entity(&l.entity);
            let store = format!("{stores}.{}()", member(&l.entity));
            if l.sources == [Source::All] {
                b.push_str(&format!(
                    "\t{name}, err := {store}.All(ctx)\n\tif err != nil {{\n\t\t{store_failed}\n\t}}\n"
                ));
                if holds[i] {
                    let hold = hold_rows(e, &store, &name, store_failed, "\t\t");
                    // A block of its own, for the name it declares.
                    b.push_str(&format!("\t{{\n{hold}\n\t}}\n"));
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
            b.push_str(&format!("\tvar {name} []{}\n", l.ty));
            let seen = free(&format!("seen{}", i + 1), taken);
            if !once {
                b.push_str(&format!("\t{seen} := map[{}]bool{{}}\n", e.port.key.ty));
            }
            for source in &l.sources {
                let (from, value, call) = match source {
                    Source::Key { from, value } => (from, value, None),
                    Source::Column {
                        column,
                        from,
                        value,
                    } => (from, value, Some(finder(column))),
                    Source::All => unreachable!("a list loaded whole has no other source"),
                };
                let mut lines: Vec<String> = Vec::new();
                let mut depth = 1;
                let ordered = a.in_order(l, source);
                // Of a list with more than one row, by all of its values at once.
                let looked_up = (e.lookups.iter())
                    .any(|f| matches!(source, Source::Column { column, .. } if *column == f.wire))
                    && a.several(from);
                let place = match from {
                    From::Row(r) => flat(*r).0,
                    From::List(from) if looked_up => {
                        let given = format!("from.{}", value.pascal);
                        let add = match value.nullable {
                            true => format!("\t\t\tif {given} != nil {{\n\t\t\t\tvalues = append(values, *{given})\n\t\t\t}}"),
                            false => format!("\t\t\tvalues = append(values, {given})"),
                        };
                        lines.push(format!(
                            "\t{{\n\t\tvar values []{}\n\t\tfor _, from := range {} {{\n{add}\n\t\t}}",
                            field_type(&value.ty),
                            list(*from)
                        ));
                        depth += 1;
                        String::new()
                    }
                    From::List(from) if ordered => {
                        let given = format!("from.{}", value.pascal);
                        let ids = free(&format!("ids{}", i + 1), taken);
                        let add = match value.nullable {
                            true => format!("\t\tif {given} != nil {{\n\t\t\t{ids} = append({ids}, *{given})\n\t\t}}"),
                            false => format!("\t\t{ids} = append({ids}, {given})"),
                        };
                        lines.push(format!(
                            "\t// In the order of their ids, so that two calls do not wait for each other.\n\tvar {ids} []{}\n\tfor _, from := range {} {{\n{add}\n\t}}\n\tslices.Sort({ids})",
                            field_type(&value.ty),
                            list(*from)
                        ));
                        ids
                    }
                    From::List(from) => {
                        lines.push(format!("\tfor _, from := range {} {{", list(*from)));
                        depth += 1;
                        "from".to_string()
                    }
                };
                let mut value_at = match ordered {
                    true => place,
                    false => format!("{place}.{}", value.pascal),
                };
                if looked_up {
                    // The block of the values is open.
                } else if value.nullable && !ordered {
                    lines.push(format!("{}if {value_at} != nil {{", "\t".repeat(depth)));
                    value_at = format!("*{value_at}");
                    depth += 1;
                } else if depth == 1 {
                    // A block of its own, for the names it declares.
                    lines.push("\t{".to_string());
                    depth += 1;
                }
                let tab = "\t".repeat(depth);
                let call = match call {
                    Some(finder) if looked_up => format!(
                        "{}(ctx, {store}, values)",
                        batch::several(&format!("{finder}Many"), e)
                    ),
                    Some(finder) => format!("{store}.{finder}(ctx, {value_at})"),
                    None if ordered => format!(
                        "{}(ctx, {store}, slices.Compact({value_at}))",
                        batch::several("LoadMany", e)
                    ),
                    None => load_call(e, &store, &value_at, a.writes(&self.service, e)),
                };
                let by_key = matches!(source, Source::Key { .. }) && !ordered;
                if holds[i] && by_key {
                    lines.push(hold_call(e, &store, &value_at, store_failed, &tab));
                }
                lines.push(format!(
                    "{tab}found, err := {call}\n{tab}if err != nil {{\n{tab}\t{store_failed}\n{tab}}}"
                ));
                if holds[i] && !by_key {
                    lines.push(hold_rows(e, &store, "found", store_failed, &tab));
                }
                let (row, id_of) = if by_key {
                    ("*found", "found")
                } else {
                    ("row", "row")
                };
                let id = key_of(&e.port.key, |f| format!("{id_of}.{}", f.pascal));
                let add = |tab: &str| {
                    let seen = if once {
                        String::new()
                    } else {
                        format!("{tab}{seen}[{id}] = true\n")
                    };
                    format!("{seen}{tab}{name} = append({name}, {row})")
                };
                // An id over several columns is a composite literal: parenthesized in an `if`.
                let fresh = if e.port.key.column().is_some() {
                    format!("!{seen}[{id}]")
                } else {
                    format!("(!{seen}[{id}])")
                };
                if by_key {
                    let and = if once {
                        String::new()
                    } else {
                        format!(" && {fresh}")
                    };
                    lines.push(format!(
                        "{tab}if found != nil{and} {{\n{}\n{tab}}}",
                        add(&format!("{tab}\t"))
                    ));
                } else if once {
                    lines.push(format!("{tab}{name} = found"));
                } else {
                    lines.push(format!(
                        "{tab}for _, row := range found {{\n{tab}\tif {fresh} {{\n{}\n{tab}\t}}\n{tab}}}",
                        add(&format!("{tab}\t\t"))
                    ));
                }
                for d in (1..depth).rev() {
                    lines.push(format!("{}}}", "\t".repeat(d)));
                }
                b.push_str(&lines.join("\n"));
                b.push('\n');
            }
        }
    }

    /// `TestDb` and `ServicePort`: the conformance port over a database, with the values of
    /// the traces in place of the service's.
    fn print_service_port(&self, out: &mut String) {
        out.push_str(super::TESTS);
        let port = name(self.domain, "ServicePort");
        let (test_db, stores) = (&self.test_db, &self.stores);
        out.push_str(&doc(
            test_db,
            &["is a database the tests may empty. Never implement it for one that holds data to keep.".to_string()],
            "",
        ));
        out.push_str(&format!(
            "type {test_db} interface {{\n\t{}\n\t// Reset deletes everything, the ids of deleted rows too. The tests store rows whose parents\n\t// are absent: turn foreign key checks off.\n\tReset(ctx context.Context) error\n}}\n\n",
            self.db
        ));
        let entries: usize = (self.service.port.contracts.iter())
            .map(|c| c.entries.len())
            .sum();
        out.push_str(&doc(
            &port,
            &[
                "is the conformance port of a service that runs Execute* over Db. The traces give the".to_string(),
                "values, so a run checks the stores and the transactions, not the service's own values.".to_string(),
            ],
            "",
        ));
        out.push_str(&format!(
            "type {port} struct {{\n\t{}\n\tDb {test_db}\n}}\n\n",
            UNIMPLEMENTED_PORT
        ));
        if entries > 0 {
            for c in &self.service.port.contracts {
                for e in &c.entries {
                    let types: Vec<String> = (first_params(c).into_iter())
                        .chain(entry_params(e))
                        .map(|p| type_of(&p).to_string())
                        .collect();
                    out.push_str(&format!(
                        "// {0} returns ErrUnimplemented: the harness drives no entry point.\nfunc ({port}) {0}({1}) error {{\n\treturn ErrUnimplemented\n}}\n\n",
                        entry_name(&e.name),
                        types.join(", ")
                    ));
                }
            }
        }
        for a in &self.service.actions {
            let m = a.method;
            let [prepare, commit] = method_names(m);
            let ids = self.call_params(a);
            let given = self.value_params(a);
            let mut ps = first_params(a.contract);
            ps.extend(params(m));
            let taken: Vec<String> = ps.iter().map(|p| name_of(p).to_string()).collect();
            let [recv, stores_arg] = ["p", "stores"].map(|n| free(n, &taken));
            let pass: String = (a.contract.caller.iter().map(|_| "by"))
                .chain(ids.iter().map(|p| name_of(p)))
                .map(|n| format!(", {n}"))
                .collect();
            let values = if a.open() {
                let [context, values_ty, new_values] = [
                    format!("{}Context", m.name),
                    format!("{}Values", m.name),
                    format!("New{}Values", m.name),
                ]
                .map(|n| name(self.domain, &n));
                let (numbered, required): (Vec<&str>, Vec<&str>) =
                    (given.iter().map(|p| name_of(p)))
                        .partition(|n| (a.numbered.iter()).any(|x| local(x.input) == *n));
                let made = format!("{new_values}({})", required.join(", "));
                let body = if numbered.is_empty() {
                    format!("\t\t\treturn {made}, nil\n")
                } else {
                    let v = free("v", &taken);
                    let set: String = (numbered.iter())
                        .map(|n| format!("\t\t\t{v}.{} = &{n}\n", type_ident(n)))
                        .collect();
                    format!("\t\t\t{v} := {made}\n{set}\t\t\treturn {v}, nil\n")
                };
                format!(
                    ", func(context.Context, {context}, {stores}) ({values_ty}, error) {{\n{body}\t\t}}"
                )
            } else {
                String::new()
            };
            let usecase = string_literal(&m.usecase);
            let fail = failure(a);
            out.push_str(&format!(
                "// {prepare} runs {} in a transaction that writes nothing.\nfunc ({recv} {port}) {prepare}({}) ({}, error) {{\n\treturn svcRun(ctx, {recv}.Db, {usecase}, {fail}, func(ctx context.Context, {stores_arg} {stores}) ({2}, error) {{\n\t\treturn svcPrepare{}(ctx, {stores_arg}{pass}{values})\n\t}})\n}}\n\n",
                m.action,
                ps.join(", "),
                m.write,
                m.name
            ));
            out.push_str(&format!(
                "// {commit} commits what {prepare} returned.\nfunc (p {port}) {commit}(ctx context.Context, write {}) error {{\n\t_, err := svcRun(ctx, p.Db, {usecase}, {fail}, func(ctx context.Context, stores {stores}) (struct{{}}, error) {{\n\t\treturn struct{{}}{{}}, {fail}({}(ctx, svcCommit{{stores}}, write))\n\t}})\n\treturn err\n}}\n\n",
                m.write,
                writes::name(self.domain, "CommitWrites")
            ));
        }
        self.print_seed(&port, out);
    }

    fn print_seed(&self, port: &str, out: &mut String) {
        let stores = &self.stores;
        let [mark, mark_write] = ["RunMark", "MarkWrite"].map(|n| writes::name(self.domain, n));
        out.push_str(&format!(
            "// Seed empties the store and stores the rows.\nfunc (p {port}) Seed(ctx context.Context, rows StoreSnapshot) error {{\n\tif err := p.Db.Reset(ctx); err != nil {{\n\t\treturn err\n\t}}\n\treturn p.Db.Transaction(ctx, func(ctx context.Context, stores {stores}) error {{\n"
        ));
        let stored = |call: String, refused: String| {
            format!("if ok, err := {call}; err != nil {{\n\t\t\t\treturn err\n\t\t\t}} else if !ok {{\n\t\t\t\treturn errors.New({})\n\t\t\t}}\n", string_literal(&refused))
        };
        for e in &self.service.entities {
            out.push_str(&format!(
                "\t\tfor _, row := range rows.{} {{\n\t\t\t{}\t\t}}\n",
                type_ident(&e.port.entity),
                stored(
                    format!("stores.{}().Insert(ctx, row)", member(&e.port.entity)),
                    format!(
                        "Insert into an empty store refused a row of {}",
                        e.port.entity
                    )
                )
            ));
        }
        for r in &self.service.port.runs {
            out.push_str(&format!(
                "\t\tfor _, run := range rows.{} {{\n\t\t\tmark := {mark}{{UseCase: {}, Entity: {}, Id: run.Id, Step: run.Step}}\n\t\t\t{}\t\t}}\n",
                r.plural,
                string_literal(&r.usecase),
                string_literal(&r.entity),
                stored(
                    format!("stores.Runs().WriteMark(ctx, {mark_write}{{Mark: mark}})"),
                    "WriteMark refused a mark in an empty store".to_string()
                )
            ));
        }
        for ev in &self.service.port.events {
            out.push_str(&format!(
                "\t\tfor _, event := range rows.{} {{\n\t\t\tif err := stores.Runs().RecordEvent(ctx, event); err != nil {{\n\t\t\t\treturn err\n\t\t\t}}\n\t\t}}\n",
                ev.ty.clone()
            ));
        }
        out.push_str(&format!(
            "\t\treturn nil\n\t}})\n}}\n\n// Snapshot returns everything the store holds.\nfunc (p {port}) Snapshot(ctx context.Context) (rows StoreSnapshot, err error) {{\n\terr = p.Db.Transaction(ctx, func(ctx context.Context, stores {stores}) (err error) {{\n"
        ));
        for e in &self.service.entities {
            out.push_str(&format!(
                "\t\tif rows.{}, err = stores.{}().All(ctx); err != nil {{\n\t\t\treturn err\n\t\t}}\n",
                type_ident(&e.port.entity),
                member(&e.port.entity)
            ));
        }
        if !self.service.port.runs.is_empty() {
            out.push_str("\t\tmarks, err := stores.Runs().Marks(ctx)\n\t\tif err != nil {\n\t\t\treturn err\n\t\t}\n\t\tfor _, m := range marks {\n");
            for r in &self.service.port.runs {
                let field = &r.plural;
                out.push_str(&format!(
                    "\t\t\tif id, ok := m.Id.({}); ok && m.UseCase == {} && m.Entity == {} {{\n\t\t\t\trows.{field} = append(rows.{field}, {}{{Id: id, Step: m.Step}})\n\t\t\t}}\n",
                    r.id_ty,
                    string_literal(&r.usecase),
                    string_literal(&r.entity),
                    r.name
                ));
            }
            out.push_str("\t\t}\n");
        }
        if !self.service.port.events.is_empty() {
            out.push_str("\t\tevents, err := stores.Runs().Events(ctx)\n\t\tif err != nil {\n\t\t\treturn err\n\t\t}\n\t\tfor _, e := range events {\n");
            for ev in &self.service.port.events {
                let field = ev.ty.clone();
                out.push_str(&format!(
                    "\t\t\tif e, ok := e.({}); ok {{\n\t\t\t\trows.{field} = append(rows.{field}, e)\n\t\t\t}}\n",
                    ev.ty
                ));
            }
            out.push_str("\t\t}\n");
        }
        out.push_str("\t\treturn nil\n\t})\n\treturn rows, err\n}\n\n");
    }

    /// `CheckStores`: each store by itself, which the traces reach only where a call depends
    /// on it.
    fn print_check(&self, out: &mut String) {
        let check = name(self.domain, "CheckStores");
        let (test_db, stores) = (&self.test_db, &self.stores);
        let batched = self.service.entities.iter().any(|e| e.batch.is_some());
        let (ty, member, several) = match batched {
            true => (
                batch::CHECK_TYPE,
                "\tseveral svcSeveralCheck[R]\n",
                batch::CHECK_SEVERAL,
            ),
            false => ("", "", ""),
        };
        let (looked_up_field, looked_up) = match self.looks_up() {
            true => (batch::CHECK_LOOKED_UP_FIELD, batch::CHECK_LOOKED_UP),
            false => ("", ""),
        };
        out.push_str(
            &CHECK
                .replace("@type", ty)
                .replace("@looked_up_field", looked_up_field)
                .replace("@looked_up", looked_up)
                .replace("@member", member)
                .replace("@several", several)
                .replace("@TestDb", test_db)
                .replace("@Stores", stores)
                .replace("@Check", &check),
        );
        out.push_str(&doc(
            &check,
            &[
                "tries every store by itself on an emptied db: each column comes back as it was".to_string(),
                "stored, each lookup finds its rows and no other, a write whose row is no longer what it".to_string(),
                "names changes nothing, and a transaction that fails leaves nothing. It returns what is".to_string(),
                "wrong, one line each. A conformance run shows a store's fault only where a use case".to_string(),
                "depends on it.".to_string(),
            ],
            "",
        ));
        out.push_str(&format!(
            "func {check}(ctx context.Context, db {test_db}) []string {{\n\tc := &svcCheck{{ctx: ctx, db: db}}\n\tvar rows StoreSnapshot\n\tfor _, row := range [][]string{{\n"
        ));
        for e in &self.service.entities {
            for row in sample_rows(self.domain, e) {
                let toks: Vec<String> = std::iter::once(e.port.entity.clone())
                    .chain(row)
                    .map(|t| string_literal(&t))
                    .collect();
                out.push_str(&format!("\t\t{{{}}},\n", toks.join(", ")));
            }
        }
        out.push_str("\t} {\n\t\tif err := confSeedRow(&rows, row); err != nil {\n\t\t\tc.wrong = append(c.wrong, err.Error())\n\t\t}\n\t}\n");
        for e in &self.service.entities {
            self.print_store_check(e, out);
        }
        out.push_str("\tc.reset()\n\treturn c.wrong\n}\n\n");
    }

    fn print_store_check(&self, e: &EntityStore<'_>, out: &mut String) {
        let (row, stores) = (&e.port.ty, &self.stores);
        let at = format!("s.{}()", member(&e.port.entity));
        let id = key_of(&e.port.key, |f| format!("row.{}", f.pascal));
        let columns: Vec<String> = (computed::compared(e).into_iter())
            .map(|c| abstracted(self.domain, c, Track::Exact))
            .collect();
        let rekey: String = (e.port.key.parts.iter())
            .map(|f| format!("\t\t\trow.{0} = key.{0}\n", f.pascal))
            .collect();
        let valid = match e.sum {
            Some(sum) => format!(
                "\t\t\tstate, err := {}(row)\n\t\t\treturn err == nil && len(state.RuleViolations()) == 0\n",
                from_row(self.domain, &sum.name)
            ),
            None => match e.record {
                Some(record) => format!(
                    "\t\t\treturn len({}(row).RuleViolations()) == 0\n",
                    from_row(self.domain, &record.name)
                ),
                None => "\t\t\treturn len(row.RuleViolations()) == 0\n".to_string(),
            },
        };
        let write = |name: &str, params: &str, call: String| {
            format!("\t\t{name}: func(ctx context.Context, s {stores}{params}) (bool, error) {{\n\t\t\treturn {at}.{call}\n\t\t}},\n")
        };
        // The composite literal is laid out as gofmt lays it: no value beside a longer key of a
        // neighbouring line, since each value spans lines.
        out.push_str(&format!(
            "\tsvcCheckStore(c, rows.{}, svcStoreCheck[{row}]{{\n\t\tentity: {},\n\t\tvalid: func(row {row}) bool {{\n{valid}\t\t}},\n\t\ttext: func(row {row}) string {{\n\t\t\treturn strings.Join([]string{{{}}}, \" \")\n\t\t}},\n\t\trekey: func(row, key {row}) {row} {{\n{rekey}\t\t\treturn row\n\t\t}},\n",
            type_ident(&e.port.entity),
            string_literal(&e.port.entity),
            columns.join(", ")
        ));
        if let Some(sum) = e.sum {
            let states: Vec<String> = (sum.variants.iter())
                .map(|v| string_literal(&v.value.wire))
                .collect();
            out.push_str(&format!(
                "\t\tstates: []string{{{}}},\n\t\tstate: func(row {row}) string {{\n\t\t\treturn string({}row.{})\n\t\t}},\n",
                states.join(", "),
                if sum.tag.nullable { "*" } else { "" },
                sum.tag.pascal
            ));
        }
        out.push_str(&format!(
            "\t\tload: func(ctx context.Context, s {stores}, row {row}) (*{row}, error) {{\n\t\t\treturn {at}.Load(ctx, {id})\n\t\t}},\n\t\tall: func(ctx context.Context, s {stores}) ([]{row}, error) {{\n\t\t\treturn {at}.All(ctx)\n\t\t}},\n"
        ));
        out.push_str(&write(
            "insert",
            &format!(", row {row}"),
            "Insert(ctx, row)".to_string(),
        ));
        if let Some(f) = e.port.key.column().filter(|_| e.numbers) {
            out.push_str(&format!(
                "\t\tnumber: func(ctx context.Context, s {stores}, row {row}) ({row}, error) {{\n\t\t\tid, err := {at}.NextId(ctx)\n\t\t\trow.{} = id\n\t\t\treturn row, err\n\t\t}},\n",
                f.pascal
            ));
        }
        let from = e
            .sum
            .map(|sum| format!(", {}(from)", tag_enum(sum)))
            .unwrap_or_default();
        let write_params = format!(", row {row}, from string");
        if e.update {
            out.push_str(&write(
                "update",
                &write_params,
                format!("Update(ctx, row{from})"),
            ));
        }
        if e.delete {
            out.push_str(&write(
                "remove",
                &write_params,
                format!("Delete(ctx, {id}{from})"),
            ));
            if e.again() {
                out.push_str("\t\tagain: true,\n");
            }
        }
        if !e.finders.is_empty() {
            out.push_str(&format!("\t\tfinders: []svcFinder[{row}]{{\n"));
            for f in &e.finders {
                let (guard, find_guard, star) = if f.nullable {
                    (
                        format!("row.{0} != nil && other.{0} != nil && ", f.pascal),
                        format!(
                            "\t\t\t\tif row.{} == nil {{\n\t\t\t\t\treturn nil, nil\n\t\t\t\t}}\n",
                            f.pascal
                        ),
                        "*",
                    )
                } else {
                    (String::new(), String::new(), "")
                };
                let many = self.lookup_check(e, f, &at);
                let (counts, found) = match batch::counts(e, f) {
                    None => (
                        String::new(),
                        format!(
                            "\t\t\t\treturn {at}.{}(ctx, {star}row.{})\n",
                            finder(&f.wire),
                            f.pascal
                        ),
                    ),
                    Some(each) => {
                        (
                            format!(" && {each}"),
                            // A store may leave these rows out, or not.
                            format!(
                                "\t\t\t\tfound, err := {at}.{}(ctx, {star}row.{})\n\t\t\t\tvar counts []{row}\n\t\t\t\tfor _, other := range found {{\n\t\t\t\t\tif {each} {{\n\t\t\t\t\t\tcounts = append(counts, other)\n\t\t\t\t\t}}\n\t\t\t\t}}\n\t\t\t\treturn counts, err\n",
                                finder(&f.wire),
                                f.pascal
                            ),
                        )
                    }
                };
                out.push_str(&format!(
                    "\t\t\t{{{}, func(row, other {row}) bool {{\n\t\t\t\treturn {guard}{star}row.{1} == {star}other.{1}{counts}\n\t\t\t}}, func(ctx context.Context, s {stores}, row {row}) ([]{row}, error) {{\n{find_guard}{found}\t\t\t}}{many}}},\n",
                    string_literal(&finder(&f.wire)),
                    f.pascal
                ));
            }
            out.push_str("\t\t},\n");
        }
        out.push_str(&self.several_checks(e, &id, &at));
        out.push_str("\t})\n");
    }
}

const CHECK: &str = r##"// svcCheck collects what @Check finds wrong.
type svcCheck struct {
	ctx   context.Context
	db    @TestDb
	wrong []string
}

func (c *svcCheck) reset() {
	if err := c.db.Reset(c.ctx); err != nil {
		c.wrong = append(c.wrong, fmt.Sprintf("Reset: the error %v", err))
	}
}

// svcStoreCheck is what svcCheckStore needs of one entity's store: number, update and remove are
// nil where no use case writes the entity so. number returns row with an id the store numbers, and
// again is whether the id of a deleted row may name another one.
type svcStoreCheck[R any] struct {
	entity  string
	valid   func(row R) bool
	text    func(row R) string
	rekey   func(row, key R) R
	states  []string
	state   func(row R) string
	load    func(ctx context.Context, s @Stores, row R) (*R, error)
	all     func(ctx context.Context, s @Stores) ([]R, error)
	insert  func(ctx context.Context, s @Stores, row R) (bool, error)
	number  func(ctx context.Context, s @Stores, row R) (R, error)
	update  func(ctx context.Context, s @Stores, row R, from string) (bool, error)
	remove  func(ctx context.Context, s @Stores, row R, from string) (bool, error)
	again   bool
	finders []svcFinder[R]
@member}
@type
// svcFinder is one lookup: whether it finds other by the column of row, and the lookup itself.
type svcFinder[R any] struct {
	name  string
	finds func(row, other R) bool
	find  func(ctx context.Context, s @Stores, row R) ([]R, error)
@looked_up_field}

func svcCheckStore[R any](c *svcCheck, samples []R, k svcStoreCheck[R]) {
	var rows []R
	for _, row := range samples {
		if k.valid(row) {
			rows = append(rows, row)
		}
	}
	// step runs one step in its own transaction and compares what it returned, as text.
	step := func(what, want string, run func(ctx context.Context, s @Stores) (string, error)) {
		var got string
		err := c.db.Transaction(c.ctx, func(ctx context.Context, s @Stores) (err error) {
			got, err = run(ctx, s)
			return err
		})
		if errors.Is(err, ErrUnimplemented) {
			got = "not implemented"
		} else if err != nil {
			got = fmt.Sprintf("the error %v", err)
		}
		if got != want {
			c.wrong = append(c.wrong, fmt.Sprintf("%s: %s: want %s, got %s", k.entity, what, want, got))
		}
	}
	many := func(rows []R) string {
		if len(rows) == 0 {
			return "no row"
		}
		var texts []string
		for _, row := range rows {
			texts = append(texts, "["+k.text(row)+"]")
		}
		sort.Strings(texts)
		return strings.Join(texts, " ")
	}
	holds := func(when string, of R, rows ...R) {
		step("Load "+when, many(rows), func(ctx context.Context, s @Stores) (string, error) {
			row, err := k.load(ctx, s, of)
			if row == nil {
				return many(nil), err
			}
			return many([]R{*row}), err
		})
		step("All "+when, many(rows), func(ctx context.Context, s @Stores) (string, error) {
			rows, err := k.all(ctx, s)
			return many(rows), err
		})
	}
	insert := func(what string, row R, want bool) {
		step(what, strconv.FormatBool(want), func(ctx context.Context, s @Stores) (string, error) {
			ok, err := k.insert(ctx, s, row)
			return strconv.FormatBool(ok), err
		})
	}
	write := func(what string, do func(ctx context.Context, s @Stores, row R, from string) (bool, error), row R, from string, want bool) {
		step(what, strconv.FormatBool(want), func(ctx context.Context, s @Stores) (string, error) {
			ok, err := do(ctx, s, row, from)
			return strconv.FormatBool(ok), err
		})
	}
	state := func(row R) string {
		if k.state == nil {
			return ""
		}
		return k.state(row)
	}
	for i, row := range rows {
		at, other := state(row), ""
		for _, s := range k.states {
			if s != at {
				other = s
				break
			}
		}
		c.reset()
		holds("in an empty store", row)
		insert("Insert", row, true)
		holds("after Insert", row, row)
		insert("Insert of the same id", row, false)
		if k.number != nil {
			step("Load of the next id", many(nil), func(ctx context.Context, s @Stores) (string, error) {
				of, err := k.number(ctx, s, row)
				if err != nil {
					return "", err
				}
				found, err := k.load(ctx, s, of)
				if found == nil {
					return many(nil), err
				}
				return many([]R{*found}), err
			})
		}
		next := rows[(i+1)%len(rows)]
		if k.update != nil {
			to := k.rekey(next, row)
			if other != "" {
				write("Update from a state the row is not in", k.update, to, other, false)
				holds("after an Update from a state the row is not in", row, row)
			}
			write("Update", k.update, to, at, true)
			holds("after Update", row, to)
			write("Update back", k.update, row, state(to), true)
			if len(rows) > 1 {
				write("Update of an absent row", k.update, next, state(next), false)
				holds("after the Update of an absent row", row, row)
			}
		}
		if k.remove != nil {
			if other != "" {
				write("Delete from a state the row is not in", k.remove, row, other, false)
				holds("after a Delete from a state the row is not in", row, row)
			}
			write("Delete", k.remove, row, at, true)
			holds("after Delete", row)
			write("Delete of an absent row", k.remove, row, at, false)
			insert("Insert of a deleted row's id", row, k.again)
			if k.number != nil {
				step("Insert of the next id after a Delete", "true", func(ctx context.Context, s @Stores) (string, error) {
					of, err := k.number(ctx, s, row)
					if err != nil {
						return "", err
					}
					ok, err := k.insert(ctx, s, of)
					return strconv.FormatBool(ok), err
				})
			}
		}
	}
	if len(rows) == 0 {
		return
	}
	c.reset()
	rolledBack := errors.New("rolled back")
	err := c.db.Transaction(c.ctx, func(ctx context.Context, s @Stores) error {
		if _, err := k.insert(ctx, s, rows[0]); err != nil {
			return err
		}
		return rolledBack
	})
	if !errors.Is(err, rolledBack) {
		c.wrong = append(c.wrong, fmt.Sprintf("%s: Transaction: want the error its body returned, got %v", k.entity, err))
	}
	holds("after a transaction that failed", rows[0])
@several	if len(k.finders) == 0 {
		return
	}
	c.reset()
	for _, row := range rows {
		insert("Insert", row, true)
	}
	for _, f := range k.finders {
		for _, row := range rows {
			var want []R
			for _, other := range rows {
				if f.finds(row, other) {
					want = append(want, other)
				}
			}
			step(f.name, many(want), func(ctx context.Context, s @Stores) (string, error) {
				rows, err := f.find(ctx, s, row)
				return many(rows), err
			})
		}
@looked_up	}
}

"##;
