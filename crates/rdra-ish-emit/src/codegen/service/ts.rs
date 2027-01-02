//! The service layer in TypeScript: `<Entity>Store` per entity, `Stores` and `Db` over them,
//! `execute<Action>` per action, the conformance port over a `TestDb`, and `checkStores`.

mod batch;

use super::super::ir::{DomainModel, EventIn};
use super::super::ts::column_var;
use super::super::ts::{
    args_type, args_value, dispatcher_params, doc, doc1, fn_name, fn_params, key_of, local,
    property,
};
use super::super::ts_port::{method_names, params};
use super::super::{camel, string_literal, type_ident, writes};
use super::{
    computed, name, sample_rows, tag_enum, ActionPlan, EntityStore, From, Member, MoreRows,
    Service, Source,
};

/// The member of `Stores` for `entity`.
pub(super) fn member(entity: &str) -> String {
    let name = camel(&type_ident(entity));
    // The run marks' and events' store.
    if name == "runs" {
        "runs_".to_string()
    } else {
        name
    }
}

/// `by<Column>`, the lookup by `column`.
pub(super) fn finder(column: &str) -> String {
    format!("by{}", type_ident(column))
}

pub(in crate::codegen) fn print(domain: &DomainModel, out: &mut String) {
    let Some(service) = super::service(domain) else {
        return;
    };
    out.push_str("// ── Service: what runs between a call and the store ──\n\n");
    for e in &service.entities {
        print_store(domain, e, out);
    }
    let [db, stores, runs] = ["Db", "Stores", "RunStore"].map(|n| name(domain, n));
    print_runs(domain, &runs, out);
    out.push_str(&doc1(
        "The stores of one transaction: what each reads and writes is part of it.",
    ));
    out.push_str(&format!("export type {stores}<E> = Readonly<{{\n"));
    for e in &service.entities {
        out.push_str(&format!(
            "  {}: {}<E>;\n",
            property(&member(&e.port.entity)),
            store_name(domain, e)
        ));
    }
    if domain.keeps_runs() {
        out.push_str(&format!("  runs: {runs}<E>;\n"));
    }
    out.push_str("}>;\n\n");
    let mut lines = vec!["The database of the service. `E` is its own error.".to_string()];
    lines.extend(super::isolation_doc(&service));
    out.push_str(&doc(&lines, ""));
    out.push_str(&format!(
        "export type {db}<E> = Readonly<{{\n  /** Runs `body` in one transaction and returns what it returned: commits when that is ok, and rolls back when it is an error or `body` rejects. Rejects with what `body` rejected with, and with an error of its own when the database fails to begin or to commit. */\n  transaction: <T, F>(body: (stores: {stores}<E>) => Promise<Result<T, F>>) => Promise<Result<T, F>>;\n}}>;\n\n"
    ));
    out.push_str(&format!(
        "/** Stands in for `member` of a skeleton until it is written; `given` is what it will use. */\nexport function {}(member: string, ..._given: readonly unknown[]): never {{\n  throw new Unimplemented(member);\n}}\n\n",
        fn_name(&name(domain, "Unwritten"))
    ));
    print_helpers(domain, &service, &stores, out);
    batch::print_of_lists(&service, out);
    batch::print(domain, &service, out);
    for a in &service.actions {
        print_action(domain, &service, a, &db, &stores, out);
    }
    if service.port.harness {
        print_service_port(domain, &service, out);
        print_check(domain, &service, out);
    }
}

pub(super) fn store_name(domain: &DomainModel, e: &EntityStore<'_>) -> String {
    super::store_name(domain, e)
}

/// The parameter that names the state a written row must still be in, `from: <Enum>`.
fn from_param(e: &EntityStore<'_>) -> Option<(&'static str, String)> {
    let sum = e.sum?;
    Some(("from", tag_enum(sum).to_string()))
}

/// When a write of `e` matches its row, for a member's doc.
fn while_still(e: &EntityStore<'_>) -> String {
    match e.sum {
        Some(sum) => format!("where its `{}` is still `from`", sum.tag.wire),
        None => "where there is one".to_string(),
    }
}

fn print_store(domain: &DomainModel, e: &EntityStore<'_>, out: &mut String) {
    out.push_str(&doc1(&format!(
        "Reads and writes the {} rows, inside the transaction it was given to.",
        e.port.entity
    )));
    let ty = store_name(domain, e);
    let optional: String = (optional_members(e).iter())
        .map(|m| format!("  /** {} */\n  {}\n", m.doc, signature(m, "?")))
        .collect();
    print_members(&ty, &store_members(e), &optional, out);
}

/// A member of a store type; `mark` is `?` for one a store may leave out.
fn signature(m: &Member, mark: &str) -> String {
    let params: Vec<String> = (m.params.iter())
        .map(|(n, ty)| format!("{n}: {ty}"))
        .collect();
    format!(
        "{}{mark}: ({}) => Promise<Result<{}, E>>;",
        m.name,
        params.join(", "),
        m.ok
    )
}

/// `optional`: members printed already, after the others.
fn print_members(ty: &str, members: &[Member], optional: &str, out: &mut String) {
    out.push_str(&format!("export type {ty}<E> = Readonly<{{\n"));
    for m in members {
        out.push_str(&format!("  /** {} */\n  {}\n", m.doc, signature(m, "")));
    }
    out.push_str(optional);
    out.push_str("}>;\n\n");
}

/// The members of the store of `e` that a store may leave out.
fn optional_members(e: &EntityStore<'_>) -> Vec<Member> {
    let id = [("id", e.port.key.ty.clone())];
    let read = e.read.then(|| {
        let row = format!("{} | null", e.port.ty);
        Member::new(&super::read_doc("null", "`load`"), "read", &id, &row)
    });
    let hold = (e.hold).then(|| Member::new(super::HOLD_DOC, "hold", &id, "void"));
    (read.into_iter().chain(hold))
        .chain(batch::members(e))
        .collect()
}

/// The lines that hold the row with the id `at` of the store at `store`, in a block of their own.
fn hold_call(store: &str, at: &str, usecase: &str, indent: &str) -> String {
    format!(
        "{indent}{{\n{indent}  const held = await {store}.hold?.({at});\n{indent}  if (held?.ok === false) {{\n{indent}    return $storeFailed({usecase}, held.error);\n{indent}  }}\n{indent}}}\n"
    )
}

/// The lines that hold the rows `rows` of `e`, of the store at `store`, in a block of their own.
fn hold_rows(e: &EntityStore<'_>, store: &str, rows: &str, usecase: &str, indent: &str) -> String {
    let id = property(&e.held_by().wire);
    let hold = batch::hold_all(store, &format!("{rows}.map((row) => row.{id})"));
    format!(
        "{indent}{{\n{indent}  const held = await {hold};\n{indent}  if (!held.ok) {{\n{indent}    return $storeFailed({usecase}, held.error);\n{indent}  }}\n{indent}}}\n"
    )
}

/// The call that loads the row with the id `at` of the store at `store`.
fn load_call(store: &str, at: &str, writes: bool) -> String {
    if writes {
        format!("{store}.load({at})")
    } else {
        format!("({store}.read?.({at}) ?? {store}.load({at}))")
    }
}

/// The members of the store of `e`.
pub(super) fn store_members(e: &EntityStore<'_>) -> Vec<Member> {
    let (id, row) = (&e.port.key.ty, &e.port.ty);
    let mut out = vec![Member::new(
        "The row with this id, or null. Hold it until the transaction ends (`SELECT .. FOR UPDATE`).",
        "load",
        &[("id", id.clone())],
        &format!("{row} | null"),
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
            &finder(&f.wire),
            &[("value", super::super::ts::field_type(&f.ty))],
            &format!("readonly {row}[]"),
        ));
    }
    out.push(Member::new(
        &format!("Every row. The tests read it, and so does a use case whose condition ranges over all of them.{}", super::joins_doc(e.whole)),
        "all",
        &[],
        &format!("readonly {row}[]"),
    ));
    out.push(Member::new(
        "Stores a new row: false, and nothing stored, when a row has its id or a deleted one had it.",
        "insert",
        &[("row", row.clone())],
        "boolean",
    ));
    if e.numbers {
        out.push(Member::new(
            "An id no row has and no deleted one had, for a new row the service gives none.",
            "nextId",
            &[],
            id,
        ));
    }
    let with_from = |first: (&'static str, String)| -> Vec<(&'static str, String)> {
        std::iter::once(first).chain(from_param(e)).collect()
    };
    if e.update {
        out.push(Member::new(
            &format!(
                "Stores every column of `row` over the row with its id, {}: false, and nothing stored, otherwise.",
                while_still(e)
            ),
            "update",
            &with_from(("row", row.clone())),
            "boolean",
        ));
    }
    if e.delete {
        out.push(Member::new(
            &format!(
                "Deletes the row with this id, {}: false, and nothing deleted, otherwise.",
                while_still(e)
            ),
            "delete",
            &with_from(("id", id.clone())),
            "boolean",
        ));
    }
    out
}

fn print_runs(domain: &DomainModel, runs: &str, out: &mut String) {
    if !domain.keeps_runs() {
        return;
    }
    out.push_str(&doc1(
        "Keeps the run marks of the use cases split into transactions, and the events raised.",
    ));
    print_members(runs, &run_members(domain), "", out);
}

/// The members of `RunStore`.
pub(super) fn run_members(domain: &DomainModel) -> Vec<Member> {
    let mut out = Vec::new();
    if !domain.marks.is_empty() {
        let [mark, write] = ["RunMark", "MarkWrite"].map(|n| writes::name(domain, n));
        out.push(Member::new(
            "Writes the run mark of a use case on a row where the row's mark is still at `write.from`, or still absent where that is null. False, and nothing written, otherwise.",
            "writeMark",
            &[("write", write)],
            "boolean",
        ));
        out.push(Member::new(
            "Every run mark. The tests read it.",
            "marks",
            &[],
            &format!("readonly {mark}[]"),
        ));
    }
    if !domain.events.is_empty() {
        let event = writes::name(domain, "RaisedEvent");
        out.push(Member::new(
            "Records a raised event.",
            "recordEvent",
            &[("event", event.clone())],
            "void",
        ));
        out.push(Member::new(
            "Whether the event was raised: the use case it triggers runs on no other.",
            "hasEvent",
            &[("event", event.clone())],
            "boolean",
        ));
        out.push(Member::new(
            "Every raised event. The tests read it.",
            "events",
            &[],
            &format!("readonly {event}[]"),
        ));
    }
    out
}

/// What every action shares: the errors, a loader per entity, and the commit store.
fn print_helpers(domain: &DomainModel, service: &Service<'_>, stores: &str, out: &mut String) {
    out.push_str(
        "function $storeFailed(usecase: string, cause: unknown): Result<never, StoreFailed> {\n  return { ok: false, error: { kind: \"StoreFailed\", usecase, cause } };\n}\n\n",
    );
    out.push_str(&format!(
        "/** Runs `body` in one transaction. A failure of the database itself is a StoreFailed. */\nasync function $transact<E, T, F>(db: {}<E>, usecase: string, body: (stores: {stores}<E>) => Promise<Result<T, F>>): Promise<Result<T, F | StoreFailed>> {{\n  const seen: {{ failed: Result<T, F> | null; threw: boolean }} = {{ failed: null, threw: false }};\n  try {{\n    return await db.transaction(async (stores): Promise<Result<T, F>> => {{\n      // A database library may run a transaction again after a conflict.\n      seen.failed = null;\n      seen.threw = false;\n      try {{\n        const out = await body(stores);\n        if (!out.ok) {{\n          seen.failed = out;\n        }}\n        return out;\n      }} catch (e) {{\n        seen.threw = true;\n        throw e;\n      }}\n    }});\n  }} catch (e) {{\n    if (seen.threw) {{\n      throw e;\n    }}\n    return seen.failed ?? $storeFailed(usecase, e);\n  }}\n}}\n\n",
        name(domain, "Db")
    ));
    for e in &service.entities {
        // As its state, and as the flat row, where a core reads the row and does not move it.
        for ty in e.domain_type().into_iter().chain([&e.port.ty]) {
            for writes in [true, false] {
                if service.loaded(e, ty, writes) {
                    print_loader(e, ty, writes, stores, out);
                }
            }
        }
    }
    let [commit_store, commit, writes_ty] =
        ["CommitStore", "CommitWrites", "Writes"].map(|n| writes::name(domain, n));
    let needs_state = service
        .entities
        .iter()
        .any(|e| e.sum.is_some() && (e.update || e.delete));
    out.push_str(&format!(
        "/** Commits what a result writes through the stores of the transaction. */\nfunction $commit<E>(stores: {stores}<E>, writes: {writes_ty}): Promise<Result<void, NotEnabled | StoreFailed>> {{\n  const none: Result<boolean, never> = {{ ok: true, value: false }};\n"
    ));
    if needs_state {
        out.push_str("  const withState = <T>(expected: ExpectedSource, parse: (value: unknown) => Result<T, unknown>, run: (from: T) => Promise<Result<boolean, E>>): Promise<Result<boolean, E>> => {\n    if (expected.kind !== \"in\") {\n      return Promise.resolve(none);\n    }\n    const parsed = parse(expected.value);\n    return parsed.ok ? run(parsed.value) : Promise.resolve(none);\n  };\n");
    }
    out.push_str(&format!(
        "  const store: {commit_store}<E> = {{\n    writeRow: async (write) => {{\n      const entity = write.entity;\n      switch (entity) {{\n"
    ));
    for e in &service.entities {
        let at = format!("stores.{}", member(&e.port.entity));
        let wrap = |call: String| match e.sum {
            Some(sum) => format!(
                "withState(write.expected, {}.parse, (from) => {call})",
                tag_enum(sum)
            ),
            None => call,
        };
        let from = if e.sum.is_some() { ", from" } else { "" };
        let delete = if e.delete {
            wrap(format!("{at}.delete(write.id{from})"))
        } else {
            "none".to_string()
        };
        let update = if e.update {
            wrap(format!("{at}.update(write.row{from})"))
        } else {
            "none".to_string()
        };
        out.push_str(&format!(
            "        case {}:\n          return write.kind === \"delete\" ? {delete} : write.expected.kind === \"absent\" ? {at}.insert(write.row) : {update};\n",
            string_literal(&e.port.entity)
        ));
    }
    let marks = if domain.marks.is_empty() {
        "async () => none"
    } else {
        "stores.runs.writeMark"
    };
    let events = if domain.events.is_empty() {
        "async () => ({ ok: true, value: undefined })"
    } else {
        "stores.runs.recordEvent"
    };
    out.push_str(&format!(
        "        default:\n          return assertNever(entity);\n      }}\n    }},\n    writeMark: {marks},\n    recordEvent: {events},\n  }};\n  return {}(store, writes);\n}}\n\n",
        fn_name(&commit)
    ));
}

/// `$load<Type>`, or `$read<Type>` for a row its use case leaves as it is.
fn loader(ty: &str, writes: bool) -> String {
    format!("${}{ty}", if writes { "load" } else { "read" })
}

/// [`loader`]: a row of `e` as a value of `ty`, its state type or its flat row.
fn print_loader(e: &EntityStore<'_>, ty: &str, writes: bool, stores: &str, out: &mut String) {
    let (id, entity) = (&e.port.key.ty, &e.port.entity);
    let text = if e.port.key.column().is_some() {
        "globalThis.String(id)".to_string()
    } else {
        format!("{id}.key(id)")
    };
    let value = if e.sum.is_some_and(|s| s.name == ty) {
        format!("  const state = {ty}.fromRow(row.value);\n  return state.ok ? state : $storeFailed(usecase, state.error);\n")
    } else if e.record.is_some_and(|r| r.name == ty) {
        format!("  return {{ ok: true, value: {ty}.fromRow(row.value) }};\n")
    } else {
        "  return { ok: true, value: row.value };\n".to_string()
    };
    out.push_str(&format!(
        "async function {}<E>(stores: {stores}<E>, id: {id}, usecase: string): Promise<Result<{ty}, NotFound | StoreFailed>> {{\n  const row = await {};\n  if (!row.ok) {{\n    return $storeFailed(usecase, row.error);\n  }}\n  if (row.value === null) {{\n    return {{ ok: false, error: {{ kind: \"NotFound\", usecase, entity: {}, id: {text} }} }};\n  }}\n{value}}}\n\n",
        loader(ty, writes),
        load_call(&format!("stores.{}", member(entity)), "id", writes),
        string_literal(entity),
    ));
}

/// The type of row `r` as the values function sees it: the states the action runs from.
fn row_type(a: &ActionPlan<'_>, domain: &DomainModel, r: usize) -> String {
    match &a.sources[r] {
        None => a.fns[0].rows[r].ty.clone(),
        Some(states) => {
            let sum = (domain.sums.iter())
                .find(|s| s.entity == a.fns[0].rows[r].entity)
                .expect("a row with a state is of a state type");
            if states.len() == sum.variants.len() {
                sum.name.clone()
            } else {
                states.join(" | ")
            }
        }
    }
}

/// The arguments of `execute` for `a`, `(name, type)`: those of the port method, without the
/// values the service gives.
pub(super) fn call_args(a: &ActionPlan<'_>) -> Vec<(String, String)> {
    (a.method.passed())
        .zip(params(a.method))
        .filter(|(arg, _)| arg.of_call())
        .map(|(_, p)| p)
        .collect()
}

/// The values the service gives, `(name, type)`.
pub(super) fn value_args(a: &ActionPlan<'_>) -> Vec<(String, String)> {
    (a.method.passed())
        .zip(params(a.method))
        .filter(|(arg, _)| !arg.of_call())
        .map(|(_, p)| p)
        .collect()
}

fn print_action(
    domain: &DomainModel,
    service: &Service<'_>,
    a: &ActionPlan<'_>,
    db: &str,
    stores: &str,
    out: &mut String,
) {
    let m = a.method;
    let [context, values_ty, execute] = [
        format!("{}Context", m.name),
        format!("{}Values", m.name),
        format!("Execute{}", m.name),
    ]
    .map(|n| name(domain, &n));
    let by = a.contract.caller.as_ref().map(|c| c.name.as_str());
    let args = call_args(a);
    let open = a.open();
    let error = &a.contract.error;
    let mut fields: Vec<(String, String)> = Vec::new();
    fields.extend(by.map(|by| ("by".to_string(), by.to_string())));
    for (r, row) in m.rows.iter().enumerate() {
        fields.push((local(&row.name), row_type(a, domain, r)));
    }
    fields.extend(args.iter().skip(m.passed_rows()).cloned());
    for l in &a.lists {
        fields.push((local(&l.name), format!("readonly {}[]", l.ty)));
    }
    out.push_str(&doc1(&format!(
        "What {} of {} may depend on: the rows it loaded, each in a state it runs from.",
        if open {
            "the values"
        } else {
            "the caller's check"
        },
        m.action
    )));
    out.push_str(&if fields.is_empty() {
        format!("export type {context} = Readonly<Record<never, never>>;\n\n")
    } else {
        format!("export type {context} = {};\n\n", args_type(&fields))
    });
    if open {
        out.push_str(&doc1(&format!(
            "The values the model leaves open in {}.",
            m.action
        )));
        out.push_str(&format!("export type {values_ty} = Readonly<{{\n"));
        for ((name, ty), arg) in value_args(a).iter().zip(super::value_docs(a)) {
            let ty = if (a.numbered.iter()).any(|n| local(n.input) == *name) {
                format!("?: {ty} | undefined")
            } else {
                format!(": {ty}")
            };
            out.push_str(&format!("  /** {arg} */\n  {name}{ty};\n"));
        }
        for more in &a.more {
            out.push_str(&format!(
                "  /** {} */\n  {}?: readonly {}[] | undefined;\n",
                more.doc(service),
                local(&more.field(service)),
                more.ty(domain, service)
            ));
        }
        out.push_str("}>;\n\n");
    }
    for more in &a.more {
        print_more_row(domain, service, *more, out);
    }

    let refusal = domain.derived(super::TS_REFUSAL).unwrap_or("F");
    // The parameters `prepare` and `execute` share.
    let mut shared: Vec<(String, String)> = Vec::new();
    shared.extend(by.map(|by| ("by".to_string(), by.to_string())));
    if !args.is_empty() {
        shared.push(("args".to_string(), args_type(&args)));
    }
    if open {
        shared.push((
            "values".to_string(),
            format!("(context: {context}, stores: {stores}<E>) => Promise<Result<{values_ty}, {refusal}>>"),
        ));
    } else {
        shared.push((
            "allow?".to_string(),
            format!(
                "(context: {context}, stores: {stores}<E>) => Promise<Result<void, {refusal}>>"
            ),
        ));
    }
    let typed: String = shared
        .iter()
        .map(|(n, ty)| format!(", {n}: {ty}"))
        .collect();
    let body = prepare_body(domain, service, a, by.is_some());
    out.push_str(&format!(
        "async function $prepare{}<E, {refusal} = never>(stores: {stores}<E>{typed}): Promise<Result<{}, {error} | {refusal}>> {{\n{body}}}\n\n",
        m.name, m.write,
    ));

    if a.added() {
        return;
    }
    let mut lines = vec![format!(
        "Runs {} (the action {}) in one transaction: loads its rows, checks that it runs from their states,",
        m.usecase, m.action
    )];
    if open {
        lines.push("asks `values` for what the model leaves open, runs the core, and commits what it returns.".to_string());
        lines.push("`values` runs inside the transaction, and an error it returns rolls back and is returned.".to_string());
    } else {
        lines.push(
            "asks `allow`, when there is one, runs the core, and commits what it returns."
                .to_string(),
        );
        lines.push("`allow` runs inside the transaction, and an error it returns rolls back and is returned: the".to_string());
        lines.push(
            "place for a rule of who may run it on which row. The model leaves no value open."
                .to_string(),
        );
    }
    if !a.more.is_empty() {
        lines.push("Each further row the values list runs in the same transaction, and a refused one rolls back the call.".to_string());
    }
    lines.extend(super::asked_docs(
        if open { "values" } else { "allow" },
        db,
        true,
    ));
    lines.extend(super::seen_docs(a, local));
    lines.extend(super::batch::costs(domain, service, a));
    out.push_str(&doc(&lines, ""));
    let usecase = string_literal(&m.usecase);
    let pass: String = (shared.iter())
        .map(|(n, _)| match *n == "values" && !a.more.is_empty() {
            true => String::new(),
            false => format!(", {}", n.trim_end_matches('?')),
        })
        .collect();
    let (keep, asked, added) = more_rows(domain, service, a, [&context, &values_ty, refusal]);
    // The rows of a call that adds several are stored at its end.
    let [over, last] = match !a.batched() {
        true => ["stores", "written"],
        false => ["batch.stores", "flushed"],
    };
    let changed = (a.more.iter()).any(|more| more.total(service).is_some());
    let (start, returned) = match changed {
        true => (
            "    let result = out.value;\n",
            "{ ok: true, value: result }",
        ),
        false => ("", "out"),
    };
    out.push_str(&format!(
        "export function {}<E, {refusal} = never>(db: {db}<E>{typed}): Promise<Result<{}, {error} | {refusal}>> {{\n  return $transact(db, {usecase}, async (stores): Promise<Result<{1}, {error} | {refusal}>> => {{\n{keep}    const out = await $prepare{}({over}{pass}{asked});\n    if (!out.ok) {{\n      return out;\n    }}\n    const written = await $commit({over}, {1}.writes(out.value));\n{start}{added}    return {last}.ok ? {returned} : {last};\n  }});\n}}\n\n",
        fn_name(&execute),
        m.write,
        m.name,
    ));
}

/// The type of one further row of a call: what the values of the call's own row name, but the
/// parent, which the call creates.
fn print_more_row(domain: &DomainModel, service: &Service<'_>, more: MoreRows, out: &mut String) {
    let step = more.step(service);
    let args = call_args(step);
    let ids: Vec<(String, String)> = (more.given_rows(service).into_iter())
        .map(|r| args[r].clone())
        .collect();
    let values = (step.open()).then(|| name(domain, &format!("{}Values", step.method.name)));
    let parts: Vec<String> = (!ids.is_empty())
        .then(|| args_type(&ids))
        .into_iter()
        .chain(values)
        .collect();
    out.push_str(&doc1(&format!(
        "One {} row of a call of {} after the first.",
        more.row(service).child,
        step.method.usecase
    )));
    out.push_str(&format!(
        "export type {} = {};\n\n",
        more.ty(domain, service),
        if parts.is_empty() {
            "Readonly<Record<never, never>>".to_string()
        } else {
            parts.join(" & ")
        }
    ));
}

/// What `execute..` of an action with further rows does: the bindings that keep the lists, the
/// values function that fills them, and the steps after the first commit.
fn more_rows(
    domain: &DomainModel,
    service: &Service<'_>,
    a: &ActionPlan<'_>,
    [context, values_ty, refusal]: [&str; 3],
) -> (String, String, String) {
    if !a.batched() {
        return Default::default();
    }
    let mut keep = String::from("    const batch = $batched(stores);\n");
    let mut set = String::new();
    let mut added = String::from("    if (!written.ok) {\n      return written;\n    }\n");
    for more in &a.more {
        let step = more.step(service);
        let row = more.row(service);
        let list = local(&more.field(service));
        keep.push_str(&format!(
            "    let ${list}: readonly {}[] = [];\n",
            more.ty(domain, service)
        ));
        set.push_str(&format!("      ${list} = given.value.{list} ?? [];\n"));
        let by = if a.contract.caller.is_some() {
            ", by"
        } else {
            ""
        };
        let names = call_args(step);
        let args: Vec<String> = (names.iter().enumerate())
            .map(|(r, (n, _))| match more.of_call(service, r) {
                _ if r == row.at => format!("{n}: created.id"),
                Some(own) => format!("{n}: args.{}", call_args(a)[own].0),
                None => format!("{n}: row.{n}"),
            })
            .collect();
        let total = more.total(service).map(|total| {
            let (_, from) = total.from[0];
            format!(
                "        result = {{ ...result, {}: next.value.{from} }};\n",
                total.field
            )
        });
        let total = total.unwrap_or_default();
        let given = if step.open() {
            ", async () => ({ ok: true, value: row })"
        } else {
            ""
        };
        for (e, rows, writes) in more.prefetched(service) {
            let e = &service.entities[e];
            let of: Vec<String> = rows
                .iter()
                .map(|r| format!("row.{}", names[*r].0))
                .collect();
            let ids = match of.as_slice() {
                [one] => format!("${list}.map((row) => {one})"),
                several => format!("${list}.flatMap((row) => [{}])", several.join(", ")),
            };
            let found = format!(
                "${}{}",
                local(&step.method.name),
                type_ident(&e.port.entity)
            );
            added.push_str(&format!(
                "    const {found} = await {}.prefetch({ids}, {writes});\n    if (!{found}.ok) {{\n      return $storeFailed({}, {found}.error);\n    }}\n",
                batch::rows(e),
                string_literal(&a.method.usecase)
            ));
        }
        added.push_str(&format!(
            "    for (const created of {write}.writes(out.value).rows) {{\n      if (created.kind !== \"put\" || created.entity !== {parent} || created.expected.kind !== \"absent\") {{\n        continue;\n      }}\n      for (const row of ${list}) {{\n        const next = await $prepare{step}(batch.stores{by}, {{ {args} }}{given});\n        if (!next.ok) {{\n          return next;\n        }}\n        const stored = await $commit(batch.stores, {next_write}.writes(next.value));\n        if (!stored.ok) {{\n          return stored;\n        }}\n{total}      }}\n    }}\n",
            write = a.method.write,
            parent = string_literal(&row.parent),
            step = step.method.name,
            args = args.join(", "),
            next_write = step.method.write,
        ));
    }
    added.push_str(&format!(
        "    const flushed = await batch.flush({});\n",
        string_literal(&a.method.usecase)
    ));
    if a.more.is_empty() {
        return (keep, String::new(), added);
    }
    let asked = format!(
        ", async (context: {context}): Promise<Result<{values_ty}, {refusal} | StoreFailed>> => {{\n      const given = await values(context, batch.stores);\n      if (!given.ok) {{\n        return given;\n      }}\n{set}{}      return given;\n    }}",
        batch::ahead(service, a)
    );
    (keep, asked, added)
}

/// The name `$prepare..` holds the row or list `name` by: `name_` where the function has a
/// binding of its own by that name, or by the `$` name the row is loaded into.
fn held(name: &str) -> String {
    const OWN: [&str; 7] = [
        "stores", "values", "allow", "args", "given", "out", "raised",
    ];
    if OWN.contains(&name) {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

/// `name`, or `name: value`, in an object literal.
fn entry(name: &str, value: &str) -> String {
    if name == value {
        name.to_string()
    } else {
        format!("{name}: {value}")
    }
}

fn prepare_body(
    domain: &DomainModel,
    service: &Service<'_>,
    a: &ActionPlan<'_>,
    by: bool,
) -> String {
    let m = a.method;
    let first = a.fns[0];
    let usecase = string_literal(&m.usecase);
    let mut b = String::new();
    // Bindings of the body itself: `$`-names cannot clash with a row's.
    let names: Vec<String> = m.rows.iter().map(|r| local(&r.name)).collect();
    let rows: Vec<String> = names.iter().map(|n| held(n)).collect();
    let entity = |of: &str| {
        (service.entities.iter())
            .find(|e| e.port.entity == of)
            .expect("the port names every entity of its methods")
    };
    let holds = a.holds(service);
    let narrow = |r: usize, b: &mut String| {
        let Some(states) = &a.sources[r] else { return };
        let sum = (domain.sums.iter())
            .find(|s| s.entity == first.rows[r].entity)
            .expect("a row with a state is of a state type");
        if states.len() == sum.variants.len() {
            return;
        }
        let tests: Vec<String> = (sum.variants.iter())
            .filter(|v| states.contains(&v.name.as_str()))
            .map(|v| format!("{}.kind !== {}", rows[r], string_literal(&v.value.ident)))
            .collect();
        b.push_str(&format!(
            "  if ({}) {{\n    return {{ ok: false, error: {{ kind: \"NotEnabled\", usecase: {usecase} }} }};\n  }}\n",
            tests.join(" && ")
        ));
    };
    // `$`-names: no row has one, and a row's result is `$` and its name alone.
    let id_of = |r: usize| match first.rows[r].named_by {
        Some(_) => format!("$id{}", r + 1),
        None => format!("args.{}", names[r]),
    };
    for step in a.load_steps(service) {
        let e = entity(&first.rows[step[0]].entity);
        let writes = a.writes(service, e);
        let held = step.iter().any(|r| holds.rows[*r]);
        // Loads the row at `id` as `name`, its result as `$<name>`.
        let load = |r: usize, name: &str, id: &str, indent: &str| {
            let hold = match held {
                true => {
                    let store = format!("stores.{}", member(&first.rows[r].entity));
                    hold_call(&store, id, &usecase, indent)
                }
                false => String::new(),
            };
            format!(
                "{hold}{indent}const ${name} = await {}(stores, {id}, {usecase});\n{indent}if (!${name}.ok) {{\n{indent}  return ${name};\n{indent}}}\n",
                loader(e.loaded_as(&first.rows[r].ty), writes)
            )
        };
        for r in &step {
            let Some(by) = &first.rows[*r].named_by else {
                continue;
            };
            let of = &first.rows[by.row];
            let several = (domain.sums.iter()).any(|s| s.entity == of.entity)
                && a.narrowed(domain, by.row)
                    .is_none_or(|states| states.len() > 1);
            let key = match entity(&of.entity).domain_type().filter(|_| several) {
                Some(ty) => format!("{ty}.toRow({}).{}", rows[by.row], property(&by.field.wire)),
                None => format!("{}.{}", rows[by.row], property(&by.field.name)),
            };
            let id = id_of(*r);
            b.push_str(&format!("  const {id} = {key};\n"));
            if by.field.nullable {
                b.push_str(&format!(
                    "  if ({id} === null) {{\n    return {{ ok: false, error: {{ kind: \"NotEnabled\", usecase: {usecase} }} }};\n  }}\n"
                ));
            }
        }
        let ids: Vec<String> = step.iter().map(|r| id_of(*r)).collect();
        if let (&[x, y], [low, high]) = (step.as_slice(), ids.as_slice()) {
            b.push_str(&format!(
                "  // In the order of their ids, so that two calls do not wait for each other.\n  const $ordered{x} = {low} <= {high};\n"
            ));
            b.push_str(&load(
                x,
                &format!("low{x}$"),
                &format!("$ordered{x} ? {low} : {high}"),
                "  ",
            ));
            b.push_str(&load(
                y,
                &format!("high{x}$"),
                &format!("$ordered{x} ? {high} : {low}"),
                "  ",
            ));
            b.push_str(&format!(
                "  const {} = ($ordered{x} ? $low{x}$ : $high{x}$).value;\n  const {} = ($ordered{x} ? $high{x}$ : $low{x}$).value;\n",
                rows[x], rows[y]
            ));
        } else {
            if step.len() > 1 {
                b.push_str(&format!(
                    "  // In the order of their ids, so that two calls do not wait for each other.\n  for (const $id of [{}].sort((x, y) => (x < y ? -1 : x > y ? 1 : 0))) {{\n{}  }}\n",
                    ids.join(", "),
                    load(step[0], "locked$", "$id", "    ")
                ));
            }
            for (r, id) in step.iter().zip(&ids) {
                let name = &rows[*r];
                b.push_str(&load(*r, name, id, "  "));
                b.push_str(&format!("  const {name} = ${name}.value;\n"));
            }
        }
        for r in &step {
            if a.names_a_row(*r) {
                narrow(*r, &mut b);
            }
        }
    }
    for r in 0..rows.len() {
        if !a.names_a_row(r) {
            narrow(r, &mut b);
        }
    }
    print_lists(service, a, &holds.lists, &rows, &usecase, &mut b);

    let mut fields: Vec<String> = Vec::new();
    if by {
        fields.push("by".to_string());
    }
    fields.extend(names.iter().zip(&rows).map(|(n, row)| entry(n, row)));
    for (name, _) in call_args(a).iter().skip(m.passed_rows()) {
        fields.push(format!("{name}: args.{name}"));
    }
    fields.extend(a.lists.iter().map(|l| {
        let name = local(&l.name);
        entry(&name, &held(&name))
    }));
    let context = if fields.is_empty() {
        "{}".to_string()
    } else {
        format!("{{ {} }}", fields.join(", "))
    };
    b.push_str(&if a.open() {
            format!("  const $given = await values({context}, stores);\n  if (!$given.ok) {{\n    return $given;\n  }}\n")
        } else {
            format!("  if (allow !== undefined) {{\n    const $allowed = await allow({context}, stores);\n    if (!$allowed.ok) {{\n      return $allowed;\n    }}\n  }}\n")
        });

    for n in &a.numbered {
        let value = local(n.input);
        let at = column_var(&value);
        b.push_str(&format!(
            "  let {at} = $given.value.{value};\n  if ({at} === undefined) {{\n    const next = await stores.{}.nextId();\n    if (!next.ok) {{\n      return $storeFailed({usecase}, next.error);\n    }}\n    {at} = next.value;\n  }}\n",
            member(n.entity)
        ));
    }

    // The core, by the names its parameters have.
    let dispatcher = (domain.dispatchers.iter()).find(|d| d.name == format!("Run{}", m.name));
    let (core, core_params) = match dispatcher {
        Some(d) => (camel(&d.name), dispatcher_params(d)),
        None => (fn_name(&first.name), fn_params(first)),
    };
    let given = value_args(a);
    let args: Vec<(String, String)> = core_params
        .into_iter()
        .map(|(n, _)| {
            let value = if let Some(mark) = first.marks_in.iter().find(|x| local(&x.name) == n) {
                let decl = (domain.marks.iter())
                    .find(|d| d.name == mark.ty)
                    .expect("a mark argument has a mark type");
                format!(
                    "{{ usecase: {}, step: {}, id: args.{n} }}",
                    string_literal(&decl.usecase),
                    decl.step
                )
            } else if (a.numbered.iter()).any(|x| local(x.input) == n) {
                column_var(&n)
            } else if given.iter().any(|(g, _)| *g == n) {
                format!("$given.value.{n}")
            } else if m.args().any(|x| x.of_call() && local(x.name()) == n) && !names.contains(&n) {
                format!("args.{n}")
            } else {
                held(&n)
            };
            (n, value)
        })
        .collect();
    let call = format!("{core}({})", args_value(&args));
    match tracked_event(service, first.event_in.as_ref()) {
        None => b.push_str(&format!("  return {call};\n")),
        Some(event) => {
            // After the core: the order of the model's checks (docs/design/pbt-conformance.md).
            b.push_str(&format!(
                "  const $out = {call};\n  if (!$out.ok) {{\n    return $out;\n  }}\n  const $raised = await stores.runs.hasEvent(args.{});\n  if (!$raised.ok) {{\n    return $storeFailed({usecase}, $raised.error);\n  }}\n  return $raised.value ? $out : {{ ok: false, error: {{ kind: \"NotEnabled\", usecase: {usecase} }} }};\n",
                local(&event.name)
            ));
        }
    }
    b
}

/// The event an action runs on, when the model remembers the raise.
fn tracked_event<'e>(service: &Service<'_>, event: Option<&'e EventIn>) -> Option<&'e EventIn> {
    event.filter(|e| service.port.events.iter().any(|p| p.ty == e.ty))
}

/// The related rows, each list after those it starts from, no row twice.
fn print_lists(
    service: &Service<'_>,
    a: &ActionPlan<'_>,
    holds: &[bool],
    rows: &[String],
    usecase: &str,
    b: &mut String,
) {
    // A state holds only its own columns: a key is read from the row as stored.
    let mut flat: Vec<usize> = (a.lists.iter().flat_map(|l| &l.sources))
        .filter_map(|s| match s {
            Source::Key {
                from: From::Row(r), ..
            }
            | Source::Column {
                from: From::Row(r), ..
            } => Some(*r),
            _ => None,
        })
        .collect();
    flat.sort_unstable();
    flat.dedup();
    let row_at = |r: usize| format!("${}Row", rows[r].trim_end_matches('_'));
    for r in flat {
        let row = &a.fns[0].rows[r];
        let value = match (service.entities.iter())
            .find(|e| e.port.entity == row.entity && e.port.ty != row.ty)
            .and_then(EntityStore::domain_type)
        {
            Some(ty) => format!("{ty}.toRow({})", rows[r]),
            None => rows[r].clone(),
        };
        b.push_str(&format!("  const {} = {value};\n", row_at(r)));
    }
    for (n, l) in a.lists.iter().enumerate() {
        let name = held(&local(&l.name));
        let entity = (service.entities.iter())
            .find(|e| e.port.entity == l.entity)
            .expect("a list is of an entity of the port");
        let at = format!("stores.{}", member(&l.entity));
        if l.sources == [Source::All] {
            b.push_str(&format!(
                "  const ${name} = await {at}.all();\n  if (!${name}.ok) {{\n    return $storeFailed({usecase}, ${name}.error);\n  }}\n  const {name} = ${name}.value;\n"
            ));
            if holds[n] {
                b.push_str(&hold_rows(entity, &at, &name, usecase, "  "));
            }
            continue;
        }
        let key = |row: &str| match entity.port.key.column() {
            Some(f) => format!("{row}.{}", property(&f.wire)),
            None => format!("{}.key({row})", entity.port.key.ty),
        };
        let key_ty = match entity.port.key.column() {
            Some(_) => entity.port.key.ty.as_str(),
            None => "string",
        };
        b.push_str(&format!(
            "  const ${name} = new Map<{key_ty}, {}>();\n",
            l.ty
        ));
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
            // Of a list with more than one row, by all of its values at once.
            let looked_up = (entity.lookups.iter()).find(|f| {
                matches!(source, Source::Column { column, .. } if *column == f.wire)
                    && a.several(from)
            });
            let ordered = a.in_order(l, source);
            let (place, mut indent) = match from {
                From::Row(r) => (row_at(*r), "  ".to_string()),
                From::List(_) if looked_up.is_some() => (String::new(), "  ".to_string()),
                From::List(_) if ordered => (String::new(), "  ".to_string()),
                From::List(i) => {
                    let of = held(&local(&a.lists[*i].name));
                    b.push_str(&format!("  for (const $from{n} of {of}) {{\n"));
                    (format!("$from{n}"), "    ".to_string())
                }
            };
            let value_at = format!("{place}.{}", property(&value.wire));
            let closing = indent.clone();
            if value.nullable && looked_up.is_none() && !ordered {
                b.push_str(&format!("{indent}if ({value_at} !== null) {{\n"));
            } else {
                b.push_str(&format!("{indent}{{\n"));
            }
            indent.push_str("  ");
            let values = |i: usize| {
                let of = held(&local(&a.lists[i].name));
                let given = format!("from.{}", property(&value.wire));
                if value.nullable {
                    format!("{of}.flatMap((from) => ({given} === null ? [] : [{given}]))")
                } else {
                    format!("{of}.map((from) => {given})")
                }
            };
            let call = match (call, looked_up, from) {
                (_, Some(f), From::List(i)) => batch::looked_up(f, &at, &values(*i)),
                (None, _, From::List(i)) if ordered => {
                    b.push_str(&format!(
                        "{indent}// In the order of their ids, so that two calls do not wait for each other.\n{indent}const ids = [...new Set({})].sort((x, y) => (x < y ? -1 : x > y ? 1 : 0));\n",
                        values(*i)
                    ));
                    format!("$loaded(ids, (id) => {at}.load(id), (ids) => {at}.loadMany?.(ids))")
                }
                (Some(finder), ..) => format!("{at}.{finder}({value_at})"),
                (None, ..) => load_call(&at, &value_at, a.writes(service, entity)),
            };
            let by_key = matches!(source, Source::Key { .. }) && !ordered;
            if holds[n] && by_key {
                b.push_str(&hold_call(&at, &value_at, usecase, &indent));
            }
            b.push_str(&format!(
                "{indent}const found = await {call};\n{indent}if (!found.ok) {{\n{indent}  return $storeFailed({usecase}, found.error);\n{indent}}}\n"
            ));
            if by_key {
                b.push_str(&format!(
                    "{indent}if (found.value !== null) {{\n{indent}  ${name}.set({}, found.value);\n{indent}}}\n",
                    key("found.value")
                ));
            } else {
                if holds[n] {
                    b.push_str(&hold_rows(entity, &at, "found.value", usecase, &indent));
                }
                b.push_str(&format!(
                    "{indent}for (const row of found.value) {{\n{indent}  ${name}.set({}, row);\n{indent}}}\n",
                    key("row")
                ));
            }
            b.push_str(&format!("{closing}}}\n"));
            if matches!(from, From::List(_)) && looked_up.is_none() && !ordered {
                b.push_str("  }\n");
            }
        }
        b.push_str(&format!("  const {name} = [...${name}.values()];\n"));
    }
}

/// `TestDb` and `servicePort`: the conformance port over a database, with the values of the
/// traces in place of the service's.
fn print_service_port(domain: &DomainModel, service: &Service<'_>, out: &mut String) {
    let [db, test_db, port] = ["Db", "TestDb", "ServicePort"].map(|n| name(domain, n));
    let writes_ty = writes::name(domain, "Writes");
    out.push_str(super::TESTS);
    out.push_str(&doc1(
        "A database the tests may empty. Never give it one that holds data to keep.",
    ));
    out.push_str(&format!(
        "export type {test_db}<E> = {db}<E> &\n  Readonly<{{\n    /** Deletes everything, the ids of deleted rows too. The tests store rows whose parents are absent: turn foreign key checks off. */\n    reset: () => Promise<void>;\n  }}>;\n\n"
    ));
    out.push_str(&doc(
        &[
            "The conformance port of a service that runs `execute*` over `db`. The traces give the values,".to_string(),
            "so a run checks the stores and the transactions, not the service's own values.".to_string(),
        ],
        "",
    ));
    out.push_str(&format!(
        "export function {}<E>(db: {test_db}<E>): ConformancePort {{\n  const commit = (writes: {writes_ty}): Promise<Result<void, NotEnabled | StoreFailed>> => db.transaction((stores) => $commit(stores, writes));\n",
        fn_name(&port)
    ));
    if service.actions.iter().any(ActionPlan::open) {
        out.push_str("  const given = <V>(value: V) => async (): Promise<Result<V, never>> => ({ ok: true, value });\n");
    }
    out.push_str("  return {\n    seed: async (rows) => {\n      await db.reset();\n      const stored = await db.transaction(async (stores): Promise<Result<void, unknown>> => {\n");
    for e in &service.entities {
        out.push_str(&format!(
            "        for (const row of rows.{}) {{\n          const r = await stores.{}.insert(row);\n          if (!r.ok || !r.value) {{\n            return {{ ok: false, error: r.ok ? {} : r.error }};\n          }}\n        }}\n",
            property(&e.port.field),
            member(&e.port.entity),
            string_literal(&format!("insert into an empty store refused a row of {}", e.port.entity))
        ));
    }
    for r in &service.port.runs {
        out.push_str(&format!(
            "        for (const mark of rows.{}) {{\n          const r = await stores.runs.writeMark({{ kind: \"put\", mark: {{ usecase: {}, entity: {}, id: mark.id, step: mark.step }}, from: null }});\n          if (!r.ok || !r.value) {{\n            return {{ ok: false, error: r.ok ? \"writeMark refused a mark in an empty store\" : r.error }};\n          }}\n        }}\n",
            property(&r.field),
            string_literal(&r.usecase),
            string_literal(&r.entity)
        ));
    }
    for ev in &service.port.events {
        out.push_str(&format!(
            "        for (const event of rows.{}) {{\n          const r = await stores.runs.recordEvent(event);\n          if (!r.ok) {{\n            return r;\n          }}\n        }}\n",
            property(&ev.field)
        ));
    }
    out.push_str("        return { ok: true, value: undefined };\n      });\n      if (!stored.ok) {\n        throw stored.error;\n      }\n    },\n    snapshot: async () => {\n      const read = await db.transaction(async (stores): Promise<Result<StoreSnapshot, unknown>> => {\n");
    let mut fields = Vec::new();
    for e in &service.entities {
        let var = column_var(&member(&e.port.entity));
        out.push_str(&format!(
            "        const {var} = await stores.{}.all();\n        if (!{var}.ok) {{\n          return {var};\n        }}\n",
            member(&e.port.entity)
        ));
        fields.push(format!("{}: {var}.value", property(&e.port.field)));
    }
    if !service.port.runs.is_empty() {
        out.push_str("        const $$marks = await stores.runs.marks();\n        if (!$$marks.ok) {\n          return $$marks;\n        }\n");
        for r in &service.port.runs {
            fields.push(format!(
                "{}: $$marks.value.flatMap((m) => (m.usecase === {} && m.entity === {} ? [{{ id: m.id, step: m.step }}] : []))",
                property(&r.field),
                string_literal(&r.usecase),
                string_literal(&r.entity)
            ));
        }
    }
    if !service.port.events.is_empty() {
        out.push_str("        const $$events = await stores.runs.events();\n        if (!$$events.ok) {\n          return $$events;\n        }\n");
        for ev in &service.port.events {
            fields.push(format!(
                "{}: $$events.value.flatMap((e) => (e.kind === {} ? [e] : []))",
                property(&ev.field),
                string_literal(&ev.ty)
            ));
        }
    }
    out.push_str("        return {\n          ok: true,\n          value: {\n");
    for f in fields {
        out.push_str(&format!("            {f},\n"));
    }
    out.push_str("          },\n        };\n      });\n      if (!read.ok) {\n        throw read.error;\n      }\n      return read.value;\n    },\n");
    for a in &service.actions {
        let m = a.method;
        let [prepare, commit] = method_names(m);
        let by = a.contract.caller.is_some();
        let mut ps: Vec<String> = Vec::new();
        let mut pass: Vec<String> = vec!["stores".to_string()];
        if by {
            ps.push("by".to_string());
            pass.push("by".to_string());
        }
        if !params(m).is_empty() {
            ps.push("args".to_string());
        }
        if !call_args(a).is_empty() {
            pass.push("args".to_string());
        }
        if a.open() {
            pass.push("given(args)".to_string());
        }
        out.push_str(&format!(
            "    {prepare}: ({}) => db.transaction((stores) => $prepare{}({})),\n    {commit}: (write) => commit({}.writes(write)),\n",
            ps.join(", "),
            m.name,
            pass.join(", "),
            m.write
        ));
    }
    for c in &service.port.contracts {
        for e in &c.entries {
            out.push_str(&format!(
                "    {}: () => Promise.reject(new Unimplemented({})),\n",
                super::super::ts_port::entry_name(&e.name),
                string_literal(&e.action)
            ));
        }
    }
    out.push_str("  };\n}\n\n");
}

/// `checkStores`: each store by itself, which the traces reach only where a call depends on it.
fn print_check(domain: &DomainModel, service: &Service<'_>, out: &mut String) {
    let [test_db, stores, check] = ["TestDb", "Stores", "CheckStores"].map(|n| name(domain, n));
    let check = fn_name(&check);
    let (members, several) = match service.entities.iter().any(|e| e.batch.is_some()) {
        true => (batch::CHECK_MEMBERS, batch::CHECK_SEVERAL),
        false => ("", ""),
    };
    let (looked_up_member, looked_up) = batch::looked_up_checks(service);
    out.push_str(
        &CHECK
            .replace("@looked_up_member", looked_up_member)
            .replace("@looked_up", looked_up)
            .replace("@members", members)
            .replace("@several", several)
            .replace("@TestDb", &test_db)
            .replace("@Stores", &stores)
            .replace("@check", &check),
    );
    out.push_str(&doc(
        &[
            "Tries every store by itself on an emptied `db`: each column comes back as it was stored,".to_string(),
            "each lookup finds its rows and no other, a write whose row is no longer what it names".to_string(),
            "changes nothing, and a transaction that fails leaves nothing. Returns what is wrong, one".to_string(),
            "line each. A conformance run shows a store's fault only where a use case depends on it.".to_string(),
        ],
        "",
    ));
    out.push_str(&format!(
        "export async function {check}<E>(db: {test_db}<E>): Promise<readonly string[]> {{\n  const wrong: string[] = [];\n  let rows = $confEmpty();\n"
    ));
    let mut seeded = Vec::new();
    for e in &service.entities {
        for row in sample_rows(domain, e) {
            let toks: Vec<String> = std::iter::once(e.port.entity.clone())
                .chain(row)
                .map(|t| string_literal(&t))
                .collect();
            seeded.push(toks.join(", "));
        }
    }
    if !seeded.is_empty() {
        out.push_str("  const addRow = (toks: readonly string[]): void => {\n    const next = $confSeedRow(rows, toks);\n    if (next.ok) {\n      rows = next.value;\n    }\n  };\n");
        for toks in seeded {
            out.push_str(&format!("  addRow([{toks}]);\n"));
        }
    }
    for e in &service.entities {
        let at = format!("s.{}", member(&e.port.entity));
        let key = &e.port.key;
        let columns: Vec<String> = (computed::compared(e).into_iter())
            .map(|c| {
                let at = format!("r.{}", property(&c.wire));
                if domain.is_decimal(&c.ty) {
                    format!("$confDecimal({at})")
                } else {
                    at
                }
            })
            .collect();
        let rekey: Vec<String> = (key.parts.iter())
            .map(|f| format!("{0}: k.{0}", property(&f.wire)))
            .collect();
        let id = key_of(key, |f| format!("r.{}", property(&f.wire)));
        let violations = format!(
            "{}RuleViolations",
            camel(e.domain_type().unwrap_or(&e.port.ty))
        );
        let valid = match e.sum {
            Some(sum) => format!(
                "((s) => s.ok && {violations}(s.value).length === 0)({}.fromRow(r))",
                sum.name
            ),
            None => match e.record {
                Some(record) => format!("{violations}({}.fromRow(r)).length === 0", record.name),
                None => format!("{violations}(r).length === 0"),
            },
        };
        let (state_ty, states, state, from) = match e.sum {
            Some(sum) => (
                tag_enum(sum).to_string(),
                format!("{}.values", tag_enum(sum)),
                if sum.tag.nullable {
                    let fallback = sum
                        .variants
                        .first()
                        .map_or("\"\"", |v| v.value.wire.as_str());
                    format!(
                        "(r) => r.{} ?? {}",
                        property(&sum.tag.wire),
                        string_literal(fallback)
                    )
                } else {
                    format!("(r) => r.{}", property(&sum.tag.wire))
                },
                ", from",
            ),
            None => (
                "undefined".to_string(),
                "[]".to_string(),
                "() => undefined".to_string(),
                "",
            ),
        };
        let number = match key.column().filter(|_| e.numbers) {
            Some(f) => format!(
                "async (s, r) => {{\n      const next = await {at}.nextId();\n      return next.ok ? {{ ok: true, value: {{ ...r, {}: next.value }} }} : next;\n    }}",
                property(&f.wire)
            ),
            None => "null".to_string(),
        };
        let from_name = if e.sum.is_some() { ", from" } else { "" };
        let update = if e.update {
            format!("(s, r{from_name}) => {at}.update(r{from})")
        } else {
            "null".to_string()
        };
        let delete = if e.delete {
            format!("(s, r{from_name}) => {at}.delete({id}{from})")
        } else {
            "null".to_string()
        };
        let finders: Vec<String> = (e.finders.iter())
            .map(|f| {
                let v = format!("r.{}", property(&f.wire));
                let find = if f.nullable {
                    format!(
                        "async (s, r) => ({v} === null ? {{ ok: true, value: [] }} : {at}.{}({v}))",
                        finder(&f.wire)
                    )
                } else {
                    format!("(s, r) => {at}.{}({v})", finder(&f.wire))
                };
                let left_out = e.left_out(f);
                let compare = |state: &str, row: &str, op: &str| {
                    let tag = e.sum.map_or(String::new(), |sum| property(&sum.tag.wire));
                    format!("{row}.{tag} {op} {}", string_literal(state))
                };
                let is = |state: &str, row: &str| compare(state, row, "===");
                // A store may leave these rows out, or not.
                let counts = |row: &str| {
                    let each = (left_out.iter()).map(|s| compare(s, row, "!=="));
                    each.collect::<Vec<_>>().join(" && ")
                };
                let many = match e.lookups.iter().any(|l| l.wire == f.wire) {
                    true => {
                        let null = f.nullable.then(|| format!("{v} === null"));
                        let out = (left_out.iter()).map(|s| is(s, "r"));
                        let none: Vec<String> = null.into_iter().chain(out).collect();
                        let values = match none.as_slice() {
                            [] => format!("rs.map((r) => {v})"),
                            none => format!("rs.flatMap((r) => ({} ? [] : [{v}]))", none.join(" || ")),
                        };
                        let call = format!("{at}.{}Many?.({values})", finder(&f.wire));
                        match left_out.is_empty() {
                            true => format!(", findMany: async (s, rs) => {call}"),
                            false => format!(
                                ", findMany: async (s, rs) => {{ const found = await {call}; return found?.ok ? {{ ok: true, value: found.value.filter((f) => {}) }} : found; }}",
                                counts("f")
                            ),
                        }
                    }
                    false => String::new(),
                };
                if left_out.is_empty() {
                    return format!(
                        "{{ name: {}, value: (r) => {v}, find: {find}{many} }}",
                        string_literal(&finder(&f.wire))
                    );
                }
                format!(
                    "{{ name: {}, value: (r) => ({} ? {v} : null), find: async (s, r) => {{ {}const found = await {at}.{}({v}); return found.ok ? {{ ok: true, value: found.value.filter((f) => {}) }} : found; }}{many} }}",
                    string_literal(&finder(&f.wire)),
                    counts("r"),
                    if f.nullable {
                        format!("if ({v} === null) return {{ ok: true, value: [] }}; ")
                    } else {
                        String::new()
                    },
                    finder(&f.wire),
                    counts("f")
                )
            })
            .collect();
        let many = batch::checks(e, &at, &id);
        out.push_str(&format!(
            "  await $checkStore<{}, {}, E>(db, wrong, {{\n    entity: {},\n    rows: rows.{}.filter((r) => {valid}),\n    text: (r) => globalThis.JSON.stringify([{}]),\n    rekey: (r, k) => ({{ ...r, {} }}),\n    states: {states},\n    state: {state},\n    load: (s, r) => {at}.load({id}),\n    all: (s) => {at}.all(),\n    insert: (s, r) => {at}.insert(r),\n    number: {number},\n    update: {update},\n    delete: {delete},\n    again: {},\n    finders: [{}],\n{many}  }});\n",
            e.port.ty,
            state_ty,
            string_literal(&e.port.entity),
            property(&e.port.field),
            columns.join(", "),
            rekey.join(", "),
            e.again(),
            finders.join(", ")
        ));
    }
    out.push_str("  await db.reset();\n  return wrong;\n}\n\n");
}

const CHECK: &str = r##"/** What `@check` needs of one entity's store. */
type $StoreCheck<Row, State, E> = Readonly<{
  entity: string;
  rows: readonly Row[];
  /** Every column of a row, as one text. */
  text: (row: Row) => string;
  /** `row` with the key of `key`. */
  rekey: (row: Row, key: Row) => Row;
  states: readonly State[];
  state: (row: Row) => State;
  load: (stores: @Stores<E>, row: Row) => Promise<Result<Row | null, E>>;
  all: (stores: @Stores<E>) => Promise<Result<readonly Row[], E>>;
  insert: (stores: @Stores<E>, row: Row) => Promise<Result<boolean, E>>;
  /** `row` with an id the store numbers. */
  number: ((stores: @Stores<E>, row: Row) => Promise<Result<Row, E>>) | null;
  update: ((stores: @Stores<E>, row: Row, from: State) => Promise<Result<boolean, E>>) | null;
  delete: ((stores: @Stores<E>, row: Row, from: State) => Promise<Result<boolean, E>>) | null;
  /** Whether the id of a deleted row may name another one. */
  again: boolean;
@members  finders: readonly Readonly<{ name: string; value: (row: Row) => unknown; find: (stores: @Stores<E>, row: Row) => Promise<Result<readonly Row[], E>>@looked_up_member }>[];
}>;

async function $checkStore<Row, State, E>(db: @TestDb<E>, wrong: string[], c: $StoreCheck<Row, State, E>): Promise<void> {
  /** Runs one step in its own transaction and compares what it returned, as text. */
  const step = async <T>(what: string, run: (stores: @Stores<E>) => Promise<Result<T, E>>, show: (value: T) => string, want: string): Promise<void> => {
    let got: string;
    try {
      const r = await db.transaction(run);
      got = r.ok ? show(r.value) : `the error ${$confShow(r.error)}`;
    } catch (e: unknown) {
      if (!(e instanceof Unimplemented)) {
        throw e;
      }
      got = "not implemented";
    }
    if (got !== want) {
      wrong.push(`${c.entity}: ${what}: want ${want}, got ${got}`);
    }
  };
  const one = (r: Row | null): string => (r === null ? "no row" : c.text(r));
  const many = (rs: readonly Row[]): string => rs.map(c.text).sort().join(" ") || "no row";
  const holds = async (when: string, row: Row | null, of: Row): Promise<void> => {
    await step(`load ${when}`, (s) => c.load(s, of), one, one(row));
    await step(`all ${when}`, (s) => c.all(s), many, row === null ? "no row" : c.text(row));
  };
  for (const [i, row] of c.rows.entries()) {
    const at = c.state(row);
    const other = c.states.find((s) => s !== at);
    await db.reset();
    await holds("in an empty store", null, row);
    await step("insert", (s) => c.insert(s, row), globalThis.String, "true");
    await holds("after insert", row, row);
    await step("insert of the same id", (s) => c.insert(s, row), globalThis.String, "false");
    const { number } = c;
    /** Runs `then` on `row` with an id the store numbers. */
    const numbered = async <T>(s: @Stores<E>, then: (row: Row) => Promise<Result<T, E>>): Promise<Result<T, E>> => {
      const r = number === null ? ({ ok: true, value: row } as const) : await number(s, row);
      return r.ok ? then(r.value) : r;
    };
    if (number !== null) {
      await step("load of the next id", (s) => numbered(s, (r) => c.load(s, r)), one, "no row");
    }
    const next = c.rows[(i + 1) % c.rows.length];
    if (c.update !== null && next !== undefined) {
      const update = c.update;
      const to = c.rekey(next, row);
      if (other !== undefined) {
        await step("update from a state the row is not in", (s) => update(s, to, other), globalThis.String, "false");
        await holds("after an update from a state the row is not in", row, row);
      }
      await step("update", (s) => update(s, to, at), globalThis.String, "true");
      await holds("after update", to, row);
      await step("update back", (s) => update(s, row, c.state(to)), globalThis.String, "true");
      if (next !== row) {
        await step("update of an absent row", (s) => update(s, next, c.state(next)), globalThis.String, "false");
        await holds("after the update of an absent row", row, row);
      }
    }
    if (c.delete !== null) {
      const remove = c.delete;
      if (other !== undefined) {
        await step("delete from a state the row is not in", (s) => remove(s, row, other), globalThis.String, "false");
        await holds("after a delete from a state the row is not in", row, row);
      }
      await step("delete", (s) => remove(s, row, at), globalThis.String, "true");
      await holds("after delete", null, row);
      await step("delete of an absent row", (s) => remove(s, row, at), globalThis.String, "false");
      await step("insert of a deleted row's id", (s) => c.insert(s, row), globalThis.String, globalThis.String(c.again));
      if (number !== null) {
        await step("insert of the next id after a delete", (s) => numbered(s, (r) => c.insert(s, r)), globalThis.String, "true");
      }
    }
  }
  const [first] = c.rows;
  if (first === undefined) {
    return;
  }
  await db.reset();
  const failed = await db
    .transaction(async (s): Promise<Result<void, "rolled back" | E>> => {
      const r = await c.insert(s, first);
      return r.ok ? { ok: false, error: "rolled back" } : r;
    })
    .catch((e: unknown) => {
      if (e instanceof Unimplemented) {
        return null;
      }
      throw e;
    });
  if (failed !== null && failed.ok) {
    wrong.push(`${c.entity}: transaction: want the error its body returned, got ok`);
  }
  await holds("after a transaction that failed", null, first);
@several  if (c.finders.length === 0) {
    return;
  }
  await db.reset();
  for (const row of c.rows) {
    await step("insert", (s) => c.insert(s, row), globalThis.String, "true");
  }
  for (const f of c.finders) {
    for (const row of c.rows) {
      const value = f.value(row);
      if (value !== null) {
        await step(f.name, (s) => f.find(s, row), many, many(c.rows.filter((r) => f.value(r) === value)));
      }
    }
@looked_up  }
}

"##;
