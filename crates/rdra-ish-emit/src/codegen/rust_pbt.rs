//! `codegen --lang rust --conformance <TRACES> --pbt <FILE>` (experimental,
//! docs/design/pbt-conformance.md): the Rust port of the TypeScript property test
//! (`ts_pbt`). A module of its own beside the domain module, which it reads through `super::`
//! and does not change: the model port (`ModelPort`, the generated core over an in-memory
//! store), the steps written as traces lines, and a run of proptest with
//! proptest-state-machine's shrinking. Each generated case is a traces file, and the domain
//! module's own `conform` holds the service to it. The core needs no test library; only this
//! module names `proptest` and `proptest_state_machine`, as dev-dependencies of the service.

use super::conformance::{absent_number, TRACES_FORMAT};
use super::ir::{
    DomainModel, FieldType, InputType, PortArg, PortDecl, PortEntity, PortMethod, Spelling,
};
use super::rust::{allow_arguments, ident};
use super::ts_pbt::{
    absent_key, band, composite_entities, created_entity, entity_of, every_column, input_values,
    key_input, key_parts, list_entity, mark_decl, scalar_values, unsupported, Band, PartValues,
};
use super::{function_name, string_literal, Lang};

/// The property test of `domain`'s port, which reads the domain module as `super::<module>`;
/// or why no action is covered. `replay` is the command that replays a counterexample read on
/// stdin (`rdra-ish codegen <MODEL> --replay -`), which the test prints when a case fails.
pub fn generate(
    domain: &DomainModel,
    module: &str,
    replay: &str,
) -> Result<super::ts_pbt::Pbt, Vec<String>> {
    let Some(port) = domain.harness() else {
        return Err(vec![
            "--pbt needs the conformance harness (--conformance)".to_string()
        ]);
    };
    let left_out = unsupported(domain, port);
    if port
        .methods
        .iter()
        .all(|m| left_out.iter().any(|(a, _)| *a == m.action))
    {
        let mut reasons: Vec<String> = left_out.iter().map(|(a, r)| format!("{a}: {r}")).collect();
        if reasons.is_empty() {
            reasons.push("no use case has a transition function to call".to_string());
        }
        return Err(reasons);
    }
    let skip = |m: &PortMethod| left_out.iter().any(|(a, _)| *a == m.action);
    let mut out = String::new();
    out.push_str("// rdra-ish codegen --pbt: a model-based property test of the conformance port (experimental).\n");
    out.push_str("// The model is the generated core over an in-memory store (ModelPort). Each generated case is\n");
    out.push_str("// written as a traces file, the model's answer at every step, and the domain module's own\n");
    out.push_str("// `conform` holds the service to it. Declare it beside the domain module as a test module of the\n");
    out.push_str("// service's crate (`#[cfg(test)] mod pbt;`), with proptest and proptest-state-machine as\n");
    out.push_str("// dev-dependencies. See docs/design/pbt-conformance.md. Do not edit.\n");
    for (a, r) in &left_out {
        out.push_str(&format!("// Left out: {a}: {r}.\n"));
    }
    out.push_str("#![allow(dead_code, unused_imports, unused_variables, unreachable_patterns)]\n");
    out.push_str("#![allow(clippy::all)]\n\n");
    out.push_str(&format!("use super::{}::*;\n", ident(module)));
    out.push_str("use ::proptest::strategy::Strategy as _;\n\n");
    out.push_str(&format!(
        "/// The traces format this module writes.\npub const PBT_FORMAT: &str = {};\n\n/// An id no row has: past the last entity's band.\nconst PBT_ABSENT: usize = {};\n\n/// The command that replays a counterexample on stdin through the model, to tell a wrong service from a wrong core.\npub const PBT_REPLAY: &str = {};\n\n",
        string_literal(TRACES_FORMAT),
        absent_number(port),
        string_literal(replay)
    ));
    // The harness's own reading of a call: the domain module keeps it private.
    out.push_str("/// A prepared write of any use case.\nenum ConfWrite {\n");
    for m in &port.methods {
        out.push_str(&format!("    {}({}),\n", m.name, m.write));
    }
    out.push_str("}\n\n");
    out.push_str(CONF_HELPERS);
    super::rust_port::print_calls(domain, port, super::rust_port::Callee::Model, &mut out);
    super::rust_port::print_abstraction(domain, port, &mut out);
    let mut rows = String::new();
    super::rust_port::print_abstraction(domain, &every_column(port), &mut rows);
    out.push_str(&rows.replace("fn conf_abstract(", "fn conf_rows(").replace(
        "The store as the traces spell a state: one line per row with the columns the model\n/// tracks,",
        "The store with every column of its rows, also those the traces do not compare: one line per row,\n///",
    ));
    let printed = out.clone();
    super::rust_port::print_decimal(&printed, &mut out);
    let composite: Vec<String> = composite_entities(port)
        .into_iter()
        .map(string_literal)
        .collect();
    out.push_str(&format!(
        "/// The entities whose primary key is over several columns. Such a key names a fact, which may hold again after its row is deleted.\nconst PBT_COMPOSITE: &[&str] = &[{}];\n\n",
        composite.join(", ")
    ));
    print_model(domain, port, &skip, &mut out);
    print_pbt_port(port, &mut out);
    print_watched(port, &mut out);
    print_actions(domain, port, &skip, &mut out);
    out.push_str(&RUNTIME.replace("@DAY", &domain.calendar.day_width().to_string()));
    Ok(super::ts_pbt::Pbt {
        text: out,
        left_out: left_out
            .into_iter()
            .map(|(a, r)| format!("{a}: {r}"))
            .collect(),
    })
}

/// The test file `check --code=run --pbt` runs for `[code.rust] pbt`: a test of the service's
/// crate (under its `tests/`) that holds the property test as a module beside `domain`, the
/// domain module `module` (a path, `svc::domain`) re-exported, and the test `rdra_pbt`. It runs
/// the property over a fresh `service` per case made by `new`, on the traces at `traces`
/// (relative to the crate's root) or the file `RDRA_ISH_TRACES` names; the traces are not run
/// through the service again, since the probe's run did that. It prints `rdra-ish pbt: ok <runs>
/// cases at <slots> rows per entity, ... (seed <seed>)` when every case passes; `pbt` prints a
/// failing case itself, and the test then fails. The number of cases and the seed are
/// `RDRA_PBT_RUNS` and `RDRA_PBT_SEED`.
pub fn check_test(
    domain: &DomainModel,
    module: &str,
    service: &str,
    new: &str,
    traces: &str,
    replay: &str,
) -> Result<super::ts_pbt::Pbt, Vec<String>> {
    let pbt = generate(domain, "domain", replay)?;
    let mut out = String::new();
    out.push_str("// Generated by rdra-ish codegen (experimental): the property test of `check --code=run --pbt`.\n");
    out.push_str("// Never edited by hand: `rdra-ish codegen --code` writes it again. Its crate needs proptest\n");
    out.push_str(
        "// and proptest-state-machine as dev-dependencies (docs/design/pbt-conformance.md).\n",
    );
    out.push_str("//! The model-based property test of `rdra-ish check --code=run --pbt`.\n\n");
    out.push_str(&format!(
        "/// The domain module, as the property test reads it.\nmod domain {{\n    pub use {module}::*;\n}}\n\n"
    ));
    out.push_str(&format!("type Service = {service};\n\n"));
    out.push_str("mod pbt {\n");
    out.push_str(&pbt.text);
    out.push_str("}\n\n");
    out.push_str(&format!(
        r#"/// The run of `rdra-ish check --code=run --pbt`.
#[test]
fn rdra_pbt() {{
    let traces = match std::env::var({env}) {{
        Ok(path) if !path.is_empty() => std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("rdra-ish pbt: cannot read {{path}}: {{e}}")),
        _ => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), {traces})).to_string(),
    }};
    let opts = pbt::PbtOptions {{ skip_traces: true, ..pbt::PbtOptions::default() }};
    let report = pbt::pbt(|| -> Service {{ {new} }}, &traces, &opts);
    if report.failure.is_some() {{
        panic!("rdra-ish pbt: the generated case above fails");
    }}
    println!(
        "rdra-ish pbt: ok {{}} cases at {{}} rows per entity, up to {{}} steps after the trace calls each starts with; {{}} (seed {{}})",
        report.runs, opts.slots, opts.max_steps, report.coverage, report.seed
    );
}}
"#,
        env = string_literal(super::conformance::TRACES_ENV),
        traces = string_literal(&format!("/{traces}")),
    ));
    Ok(super::ts_pbt::Pbt {
        text: out,
        left_out: pbt.left_out,
    })
}

/// The commit part's name for `base` (`Writes`, `StoredId`, ...), as the domain module claims it.
fn commit_name(domain: &DomainModel, base: &str) -> String {
    super::writes::name(domain, base)
}

/// The case of `StoredRow` / `StoredId` of the port entity `entity`: its sum, or its record.
fn stored_case(domain: &DomainModel, entity: &str, ty: &str) -> String {
    let sum = domain.sums.iter().find(|s| s.entity == entity);
    (sum.map(|s| &s.name))
        .or(domain.record_with_row(entity).map(|r| &r.name))
        .map_or_else(|| ty.to_string(), String::clone)
}

/// The id of type `id_ty` at `place` as the traces spell it, after `prefix`: a `format!`.
fn id_text(domain: &DomainModel, id_ty: &str, prefix: &str, place: &str) -> String {
    let (text, args) = super::rust_port::id_text(domain, id_ty, place);
    format!("format!(\"{prefix}{text}\", {args})")
}

/// The id of the row `r` of the port entity `e` as the traces spell it: a `format!`.
fn row_id_text(domain: &DomainModel, e: &PortEntity) -> String {
    // A row holds the columns of its id, so it is one over several columns.
    let place = e
        .key
        .column()
        .map_or_else(|| "r".to_string(), |f| format!("r.{}", ident(&f.wire)));
    id_text(domain, &e.key.ty, "", &place)
}

/// The id type of the port's entity `entity`.
fn id_type<'a>(port: &'a PortDecl, entity: &str) -> &'a str {
    (port.entities.iter())
        .find(|e| e.entity == entity)
        .map_or("", |e| e.key.ty.as_str())
}

/// `ModelPort`: every member of the port over an in-memory store, each call the core's.
fn print_model(
    domain: &DomainModel,
    port: &PortDecl,
    skip: &dyn Fn(&PortMethod) -> bool,
    out: &mut String,
) {
    let stored_id = commit_name(domain, "StoredId");
    let stored_row = commit_name(domain, "StoredRow");
    let row_write = commit_name(domain, "RowWrite");
    let run_mark = commit_name(domain, "RunMark");
    let mark_write = commit_name(domain, "MarkWrite");
    let raised = commit_name(domain, "RaisedEvent");
    let writes = commit_name(domain, "Writes");
    let marks = super::writes::model(domain).marks;

    out.push_str("/// The model: the generated core over an in-memory store, a reference implementation of the port.\n");
    out.push_str("#[derive(Clone, Default)]\npub struct ModelPort {\n");
    for e in &port.entities {
        out.push_str(&format!(
            "    /// The rows of {}, by id as the traces spell it.\n    t_{}: ::std::collections::BTreeMap<::std::string::String, {}>,\n",
            e.entity, e.field, e.ty
        ));
    }
    for e in &port.events {
        out.push_str(&format!("    ev_{}: ::std::vec::Vec<{}>,\n", e.field, e.ty));
    }
    out.push_str("    /// Run marks, by `<use case> <entity> <id>`: the step of the run that last wrote the row.\n    runs: ::std::collections::BTreeMap<::std::string::String, u8>,\n");
    out.push_str("    /// The rows deleted since the seed, as `<entity> <id>`: as in the model, an id is created at most once.\n    gone: ::std::collections::BTreeSet<::std::string::String>,\n");
    out.push_str("    /// The rows with a key over several columns a run mark or a raise names, as `<entity> <id>`, which a case sets as it goes (`PBT_OPEN`).\n    open: ::std::collections::BTreeSet<::std::string::String>,\n");
    out.push_str("    /// The kind of the last refusal where the model's functions do not give it: `-` for a run mark, a raise or a deleted id, as the traces take any kind there (`X -`), or `PBT_OPEN`.\n    kind: ::core::option::Option<&'static str>,\n");
    out.push_str("    /// Whether a commit only answers, and writes nothing: how the generator asks what a call would do.\n    dry: bool,\n");
    out.push_str("    /// Where `seed` leaves the rows it takes: how a model is seeded through `conform`.\n    caught: ::core::option::Option<::std::sync::Arc<::std::sync::Mutex<::core::option::Option<StoreSnapshot>>>>,\n");
    out.push_str("}\n\n");

    // The id of a row as the traces spell it.
    out.push_str(&format!(
        "/// The entity and the id of a row, as the traces spell them.\nfn pbt_key(id: &{stored_id}) -> ::std::string::String {{\n    match id {{\n"
    ));
    for e in &port.entities {
        out.push_str(&format!(
            "        {stored_id}::{}(id) => {},\n",
            stored_case(domain, &e.entity, &e.ty),
            id_text(domain, &e.key.ty, &format!("{} ", e.entity), "id")
        ));
    }
    out.push_str("        _ => ::std::string::String::new(),\n    }\n}\n\n");
    if !port.runs.is_empty() {
        out.push_str(&format!(
            "/// The run mark's key: `<use case> <entity> <id>`.\nfn pbt_mark_key(m: &{run_mark}) -> ::std::string::String {{\n    match m {{\n"
        ));
        for k in &marks {
            out.push_str(&format!(
                "        {run_mark}::{} {{ id, .. }} => {},\n",
                k.case,
                id_text(
                    domain,
                    id_type(port, k.entity),
                    &format!("{} {} ", k.usecase, k.entity),
                    "id"
                )
            ));
        }
        out.push_str("    }\n}\n\n");
    }

    out.push_str("impl ModelPort {\n");
    // present
    out.push_str("    /// The rows the store holds, as `<entity> <id>`.\n    fn present(&self) -> ::std::collections::BTreeSet<::std::string::String> {\n        let mut out = ::std::collections::BTreeSet::new();\n");
    for e in &port.entities {
        out.push_str(&format!(
            "        out.extend(self.t_{}.keys().map(|k| format!(\"{} {{k}}\")));\n",
            e.field, e.entity
        ));
    }
    out.push_str("        out\n    }\n\n");
    // unused
    out.push_str("    /// Whether no row of `entity` has the id `id` (as the traces spell it), or had it since the seed.\n    fn unused(&self, entity: &str, id: &str) -> bool {\n        let held = match entity {\n");
    for e in &port.entities {
        out.push_str(&format!(
            "            {} => self.t_{}.contains_key(id),\n",
            string_literal(&e.entity),
            e.field
        ));
    }
    out.push_str("            _ => false,\n        };\n        !held && !self.gone.contains(&format!(\"{entity} {id}\"))\n    }\n\n");
    // column
    out.push_str(&format!(
        "    /// The row `id` names, with the value of its `column` as the model spells it: `None` when no row has the id.\n    fn pbt_column(&self, id: &{stored_id}, column: &str) -> ::core::option::Option<::core::option::Option<::std::string::String>> {{\n        match id {{\n"
    ));
    for e in &port.entities {
        let columns: String = e
            .columns
            .iter()
            .map(|c| {
                let place = format!("r.{}", ident(&c.wire));
                let value = if c.nullable {
                    format!("{place}.as_ref().map(|x| x.to_string())")
                } else {
                    format!("::core::option::Option::Some({place}.to_string())")
                };
                format!("{} => {value}, ", string_literal(&c.wire))
            })
            .collect();
        out.push_str(&format!(
            "            {stored_id}::{}(id) => self.t_{}.get(&{}).map(|r| match column {{ {columns}_ => ::core::option::Option::None }}),\n",
            stored_case(domain, &e.entity, &e.ty),
            e.field,
            id_text(domain, &e.key.ty, "", "id")
        ));
    }
    out.push_str("            _ => ::core::option::Option::None,\n        }\n    }\n\n");
    // holds
    out.push_str("    /// Whether the row `id` names is still what `expected` names.\n");
    out.push_str(&format!(
        "    fn pbt_holds(&self, id: &{stored_id}, expected: ExpectedSource) -> bool {{\n        match expected {{\n            ExpectedSource::Absent => self.pbt_column(id, \"\").is_none() && !self.gone.contains(&pbt_key(id)) && !self.open.contains(&pbt_key(id)),\n            ExpectedSource::Present => self.pbt_column(id, \"\").is_some(),\n            ExpectedSource::In {{ column, value }} => self.pbt_column(id, column) == ::core::option::Option::Some(::core::option::Option::Some(value.to_string())),\n        }}\n    }}\n\n"
    ));
    // put / delete
    out.push_str(&format!(
        "    fn pbt_put(&mut self, row: {stored_row}) {{\n        match row {{\n"
    ));
    for e in &port.entities {
        out.push_str(&format!(
            "            {stored_row}::{}(r) => {{\n                self.t_{}.insert({}, r);\n            }}\n",
            stored_case(domain, &e.entity, &e.ty),
            e.field,
            row_id_text(domain, e)
        ));
    }
    out.push_str("            _ => {}\n        }\n    }\n\n");
    out.push_str(&format!(
        "    fn pbt_delete(&mut self, id: &{stored_id}) {{\n        match id {{\n"
    ));
    for e in &port.entities {
        out.push_str(&format!(
            "            {stored_id}::{}(id) => {{\n                self.t_{}.remove(&{});\n            }}\n",
            stored_case(domain, &e.entity, &e.ty),
            e.field,
            id_text(domain, &e.key.ty, "", "id")
        ));
    }
    out.push_str("            _ => {}\n        }\n    }\n\n");
    // marks
    if !port.runs.is_empty() {
        out.push_str(&format!(
            "    /// Whether each row's mark is where the write needs it.\n    fn pbt_marks_hold(&self, ms: &[{mark_write}]) -> bool {{\n        ms.iter().all(|m| match m {{\n            {mark_write}::Put {{ mark, from }} | {mark_write}::Delete {{ mark, from }} => self.runs.get(&pbt_mark_key(mark)) == from.as_ref(),\n        }})\n    }}\n\n"
        ));
    }
    // any
    out.push_str("    /// A refusal the model makes that its functions do not give: any kind.\n    fn pbt_any(&mut self, usecase: &'static str) -> NotEnabled {\n        self.kind = ::core::option::Option::Some(\"-\");\n        NotEnabled::new(usecase)\n    }\n\n");
    // commit
    let marks_check = if port.runs.is_empty() {
        ""
    } else {
        " && self.pbt_marks_hold(&w.marks)"
    };
    out.push_str(&format!(
        "    /// Commits `w` in one step: every row still what it expects, or nothing and NotEnabled.\n    fn pbt_commit(&mut self, w: {writes}) -> ::core::result::Result<(), NotEnabled> {{\n        self.kind = ::core::option::Option::None;\n        let created: ::std::vec::Vec<::std::string::String> = w.rows.iter().filter_map(|r| match r {{\n            {row_write}::Put {{ id, expected: ExpectedSource::Absent, .. }} if self.pbt_column(id, \"\").is_none() => ::core::option::Option::Some(pbt_key(id)),\n            _ => ::core::option::Option::None,\n        }}).collect();\n        let twice = (1..created.len()).any(|i| created[..i].contains(&created[i]));\n        let holds = !twice && w.rows.iter().all(|r| match r {{\n            {row_write}::Put {{ id, expected, .. }} | {row_write}::Delete {{ id, expected }} => self.pbt_holds(id, *expected),\n        }}){marks_check};\n        if !holds {{\n            // Creating an id deleted since the seed: the traces accept any kind there (`X -`).\n            if created.iter().any(|k| self.open.contains(k)) {{\n                self.kind = ::core::option::Option::Some(PBT_OPEN);\n            }} else if created.iter().any(|k| self.gone.contains(k)) {{\n                self.kind = ::core::option::Option::Some(\"-\");\n            }}\n            return ::core::result::Result::Err(NotEnabled::new(w.usecase));\n        }}\n        if self.dry {{\n            return ::core::result::Result::Ok(());\n        }}\n        for r in w.rows {{\n            match r {{\n                {row_write}::Put {{ row, .. }} => self.pbt_put(row),\n                {row_write}::Delete {{ id, .. }} => {{\n                    self.pbt_delete(&id);\n                    let key = pbt_key(&id);\n                    if !pbt_composite(&key) {{\n                        self.gone.insert(key);\n                    }}\n                }}\n            }}\n        }}\n"
    ));
    if !port.runs.is_empty() {
        out.push_str(&format!(
            "        for m in w.marks {{\n            match m {{\n                {mark_write}::Put {{ mark, .. }} => {{\n                    self.runs.insert(pbt_mark_key(&mark), mark.step());\n                }}\n                {mark_write}::Delete {{ mark, .. }} => {{\n                    self.runs.remove(&pbt_mark_key(&mark));\n                }}\n            }}\n        }}\n"
        ));
    }
    if !domain.events.is_empty() {
        out.push_str("        for e in w.events {\n            match e {\n");
        for e in &port.events {
            out.push_str(&format!(
                "                {raised}::{}(e) => self.ev_{}.push(e),\n",
                e.ty, e.field
            ));
        }
        out.push_str("                _ => {}\n            }\n        }\n");
    }
    out.push_str("        ::core::result::Result::Ok(())\n    }\n}\n\n");

    // seed and snapshot.
    // The methods of an async port are not the traits' (`print_pbt_port` implements those).
    let of = |name: &str| {
        if port.asynchronous {
            "impl ModelPort {\n".to_string()
        } else {
            format!("impl {name} for ModelPort {{\n")
        }
    };
    out.push_str(&of("ConformancePort"));
    out.push_str("    fn seed(&mut self, rows: StoreSnapshot) {\n        if let ::core::option::Option::Some(caught) = &self.caught {\n            *caught.lock().unwrap_or_else(::std::sync::PoisonError::into_inner) = ::core::option::Option::Some(rows.clone());\n        }\n        let caught = self.caught.take();\n        *self = Self { caught, ..Self::default() };\n");
    for e in &port.entities {
        out.push_str(&format!(
            "        for r in rows.{} {{\n            self.t_{}.insert({}, r);\n        }}\n",
            ident(&e.field),
            e.field,
            row_id_text(domain, e)
        ));
    }
    for e in &port.events {
        out.push_str(&format!(
            "        self.ev_{} = rows.{};\n",
            e.field,
            ident(&e.field)
        ));
    }
    for r in &port.runs {
        out.push_str(&format!(
            "        for m in rows.{} {{\n            self.runs.insert({}, m.step);\n        }}\n",
            ident(&r.field),
            id_text(
                domain,
                &r.id_ty,
                &format!("{} {} ", r.usecase, r.entity),
                "m.id"
            )
        ));
    }
    out.push_str(
        "    }\n\n    fn snapshot(&mut self) -> StoreSnapshot {\n        StoreSnapshot {\n",
    );
    for e in &port.entities {
        out.push_str(&format!(
            "            {}: self.t_{}.values().cloned().collect(),\n",
            ident(&e.field),
            e.field
        ));
    }
    for r in &port.runs {
        let id = if domain.id_parts(&r.id_ty).is_some() {
            format!(
                "pbt_ok((|| -> ::core::result::Result<{}, ::std::string::String> {{ let mut conf_args = ::core::iter::once(id); ::core::result::Result::Ok({}) }})())",
                r.id_ty,
                super::rust_port::parse(domain, &FieldType::Id(r.id_ty.clone()), false)
            )
        } else {
            "pbt_parse(id)".to_string()
        };
        out.push_str(&format!(
            "            {}: self.runs.iter().filter_map(|(k, step)| k.strip_prefix(\"{} {} \").map(|id| {} {{ id: {id}, step: *step }})).collect(),\n",
            ident(&r.field),
            r.usecase,
            r.entity,
            r.name
        ));
    }
    for e in &port.events {
        out.push_str(&format!(
            "            {}: self.ev_{}.clone(),\n",
            ident(&e.field),
            e.field
        ));
    }
    out.push_str("        }\n    }\n}\n\n");

    // The contracts.
    for c in &port.contracts {
        out.push_str(&of(&c.name));
        for &k in &c.methods {
            let m = &port.methods[k];
            if skip(m) {
                print_unimplemented(c, m, out);
            } else {
                print_method(domain, port, c, m, out);
            }
        }
        for e in &c.entries {
            let mut params: Vec<String> =
                e.rows.iter().map(|(_, ty)| format!(", _: {ty}")).collect();
            if let Some(caller) = &c.caller {
                params.insert(0, format!(", _: {}", caller.name));
            }
            out.push_str(&format!(
                "    fn {}(&mut self{}) -> ::core::result::Result<(), {}> {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
                super::rust_port::entry_name(&e.name),
                params.concat(),
                c.error
            ));
        }
        out.push_str("}\n\n");
    }
}

/// `pbt_port`: the model as `conform` takes it. An async port is the model behind a mutex, each
/// of whose methods is the model's own.
fn print_pbt_port(port: &PortDecl, out: &mut String) {
    if !port.asynchronous {
        out.push_str("/// The model as `conform` takes it.\nfn pbt_port(m: ModelPort) -> ModelPort {\n    m\n}\n\n");
        return;
    }
    out.push_str("/// The model as `conform` takes it: an async port, each of whose calls is ready at once.\npub struct AsyncModelPort(::std::sync::Mutex<ModelPort>);\n\nfn pbt_port(m: ModelPort) -> AsyncModelPort {\n    AsyncModelPort(::std::sync::Mutex::new(m))\n}\n\n");
    let delegate = |name: &str, params: &[String], returns: &str| {
        format!(
            "    {} {{\n        self.0.lock().unwrap_or_else(::std::sync::PoisonError::into_inner).{name}({})\n    }}\n",
            super::rust_port::implemented(true, name, &named(params), returns),
            passed(params)
        )
    };
    print_delegates(port, "", "AsyncModelPort", "", &delegate, out);
}

/// `params` as the parameters `a0`, `a1`, ... after `self`.
fn named(params: &[String]) -> String {
    (params.iter().enumerate())
        .map(|(i, ty)| format!(", a{i}: {ty}"))
        .collect()
}

/// The arguments [`named`] names.
fn passed(params: &[String]) -> String {
    let args: Vec<String> = (0..params.len()).map(|i| format!("a{i}")).collect();
    args.join(", ")
}

/// `PbtWatched`: a service as `conform` drives it, every call its own, which keeps what the
/// service held when `conform` last read it.
fn print_watched(port: &PortDecl, out: &mut String) {
    out.push_str("/// A service as `conform` drives it, which keeps the store as `conform` last read it.\nstruct PbtWatched<P> {\n    port: P,\n    last: ::std::sync::Arc<::std::sync::Mutex<::core::option::Option<StoreSnapshot>>>,\n}\n\n");
    let asynchronous = port.asynchronous;
    let delegate = |name: &str, params: &[String], returns: &str| {
        let body = match (name, asynchronous) {
            ("snapshot", false) => "let now = self.port.snapshot();\n        *self.last.lock().unwrap_or_else(::std::sync::PoisonError::into_inner) = ::core::option::Option::Some(now.clone());\n        now".to_string(),
            ("snapshot", true) => "let (read, last) = (self.port.snapshot(), self.last.clone());\n        async move {\n            let now = read.await;\n            *last.lock().unwrap_or_else(::std::sync::PoisonError::into_inner) = ::core::option::Option::Some(now.clone());\n            now\n        }".to_string(),
            _ => format!("self.port.{name}({})", passed(params)),
        };
        format!(
            "    {} {{\n        {body}\n    }}\n",
            super::rust_port::declared(asynchronous, name, &named(params), returns)
        )
    };
    // A service on a runtime runs the harness's calls on it.
    let block_on = if asynchronous {
        "    fn block_on<F: ::core::future::Future>(&self, call: F) -> F::Output {\n        self.port.block_on(call)\n    }\n"
    } else {
        ""
    };
    print_delegates(
        port,
        "<P: ConformancePort>",
        "PbtWatched<P>",
        block_on,
        &delegate,
        out,
    );
}

/// The implementations of `ConformancePort` and of every contract for `ty`, each method printed
/// by `delegate` from its name, its parameters' types and what it returns.
fn print_delegates(
    port: &PortDecl,
    generics: &str,
    ty: &str,
    extra: &str,
    delegate: &dyn Fn(&str, &[String], &str) -> String,
    out: &mut String,
) {
    let of = "ConformancePort";
    out.push_str(&format!("impl{generics} {of} for {ty} {{\n"));
    out.push_str(&delegate("seed", &["StoreSnapshot".to_string()], "()"));
    out.push_str(&delegate("snapshot", &[], "StoreSnapshot"));
    out.push_str(extra);
    out.push_str("}\n\n");
    for c in &port.contracts {
        out.push_str(&format!("impl{generics} {} for {ty} {{\n", c.name));
        for &k in &c.methods {
            let m = &port.methods[k];
            let [prepare, commit] = super::rust_port::method_names(m);
            let params: Vec<String> = method_params(c, m, true)
                .iter()
                .map(|p| {
                    p.split_once(": ")
                        .map_or(p.as_str(), |(_, t)| t)
                        .to_string()
                })
                .collect();
            out.push_str(&delegate(
                &prepare,
                &params,
                &format!("::core::result::Result<{}, {}>", m.write, c.error),
            ));
            out.push_str(&delegate(
                &commit,
                ::core::slice::from_ref(&m.write),
                &format!("::core::result::Result<(), {}>", c.error),
            ));
        }
        for e in &c.entries {
            let caller = c.caller.iter().map(|caller| caller.name.clone());
            let params: Vec<String> = caller
                .chain(e.rows.iter().map(|(_, ty)| ty.clone()))
                .collect();
            out.push_str(&delegate(
                &super::rust_port::entry_name(&e.name),
                &params,
                &format!("::core::result::Result<(), {}>", c.error),
            ));
        }
        out.push_str("}\n\n");
    }
}

/// The parameters of a port method, each `_`-named when `blank`: the caller first.
fn method_params(c: &super::ir::ContractDecl, m: &PortMethod, blank: bool) -> Vec<String> {
    let mut params: Vec<String> = Vec::new();
    if let Some(caller) = &c.caller {
        params.push(format!("_by: {}", caller.name));
    }
    for p in super::rust_port::params(m) {
        if blank {
            params.push(format!(
                "_: {}",
                p.split_once(": ").map_or(p.as_str(), |(_, t)| t)
            ));
        } else {
            params.push(p);
        }
    }
    params
}

/// A method of an action the model port cannot run: it panics as an unimplemented one does.
fn print_unimplemented(c: &super::ir::ContractDecl, m: &PortMethod, out: &mut String) {
    let [prepare, commit] = super::rust_port::method_names(m);
    let params = method_params(c, m, true);
    out.push_str(&allow_arguments(params.len() + 1, "    "));
    out.push_str(&format!(
        "    fn {prepare}(&mut self{}) -> ::core::result::Result<{}, {}> {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
        params.iter().map(|p| format!(", {p}")).collect::<String>(),
        m.write,
        c.error
    ));
    out.push_str(&format!(
        "    fn {commit}(&mut self, _: {}) -> ::core::result::Result<(), {}> {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
        m.write, c.error
    ));
}

/// One port method of `ModelPort`: load the rows by id, run the core, then the run marks and
/// the raise, in the model's order; the commit applies the result's writes.
fn print_method(
    domain: &DomainModel,
    port: &PortDecl,
    c: &super::ir::ContractDecl,
    m: &PortMethod,
    out: &mut String,
) {
    let [prepare, commit] = super::rust_port::method_names(m);
    let params = method_params(c, m, false);
    let fns: Vec<_> = domain.fns.iter().filter(|f| f.action == m.action).collect();
    let dispatched = domain
        .dispatchers
        .iter()
        .find(|x| x.name == format!("Run{}", m.name));
    let u = string_literal(&m.usecase);
    let mut body = String::from("        self.kind = ::core::option::Option::None;\n");
    let mut args: Vec<String> = Vec::new();
    for (i, a) in m.rows.iter().enumerate() {
        let name = ident(&a.name);
        let (k, entity) = entity_of(domain, port, &a.ty);
        let field = port.entities.get(k).map_or("", |e| e.field.as_str());
        if a.named_by.is_none() {
            body.push_str(&format!(
                "        let pbt_id{i} = {};\n",
                id_text(domain, &a.ty, "", &name)
            ));
        }
        body.push_str(&format!(
            "        let pbt_r{i} = self.t_{field}.get(&pbt_id{i}).cloned().ok_or(NotFound {{ usecase: {u}, entity: {}, id: pbt_id{i} }})?;\n",
            string_literal(entity)
        ));
        // The ids it holds of the rows that follow, before the core takes it.
        for (j, named) in m.rows.iter().enumerate() {
            let Some(by) = named.named_by.as_ref().filter(|by| by.row == i) else {
                continue;
            };
            let at = format!("pbt_r{i}.{}", ident(&by.field.wire));
            body.push_str(&match by.field.nullable {
                true => format!(
                    "        let ::core::option::Option::Some(pbt_id{j}) = &{at} else {{\n            return ::core::result::Result::Err(NotEnabled::new({u}).into());\n        }};\n        let pbt_id{j} = {};\n",
                    id_text(domain, &named.ty, "", &format!("pbt_id{j}"))
                ),
                false => format!("        let pbt_id{j} = {};\n", id_text(domain, &named.ty, "", &at)),
            });
        }
        let ty = dispatched
            .and_then(|x| x.rows.get(i).map(|r| r.1.clone()))
            .or_else(|| {
                fns.first()
                    .and_then(|f| f.rows.get(i))
                    .map(|r| r.ty.clone())
            })
            .unwrap_or_else(|| entity.to_string());
        let sum = domain.sums.iter().find(|s| s.entity == entity);
        let arg = match sum {
            Some(sum) if ty == sum.name => {
                format!("pbt_ok({}::from_row(pbt_r{i}))", sum.name)
            }
            Some(sum) => match sum.variants.iter().find(|v| v.name == ty) {
                Some(v) => {
                    // A function of one state: from another state the model does not run it.
                    body.push_str(&format!(
                        "        let pbt_s{i} = match pbt_ok({}::from_row(pbt_r{i})) {{\n            {}::{}(s) => s,\n            _ => return ::core::result::Result::Err(NotEnabled::new({u}).into()),\n        }};\n",
                        sum.name,
                        sum.name,
                        super::rust::variant_ident(&v.value.ident)
                    ));
                    format!("pbt_s{i}")
                }
                None => format!("pbt_r{i}"),
            },
            None if domain.record_with_row(entity).is_some_and(|r| r.name == ty) => {
                format!("{ty}::from_row(pbt_r{i})")
            }
            None => format!("pbt_r{i}"),
        };
        args.push(arg);
    }
    // A later step of a split use case: each mark it continues must be held at the step
    // before. Checked after the core, as the raise: the functions take the mark and do not
    // read the store, so a call they refuse has their kind, and one they run without its mark
    // has any kind (`-`), as the traces write it.
    let mark_types: Vec<String> = match dispatched {
        Some(x) => x.marks.iter().map(|(_, ty)| ty.clone()).collect(),
        None => fns
            .first()
            .map(|f| f.marks_in.iter().map(|mk| mk.ty.clone()).collect())
            .unwrap_or_default(),
    };
    let mut after: Vec<String> = Vec::new();
    for (i, (a, ty)) in m.marks.iter().zip(&mark_types).enumerate() {
        let Some(decl) = mark_decl(domain, ty) else {
            continue;
        };
        let name = ident(&a.name);
        // Read before the core takes the id, which may not be `Copy`.
        body.push_str(&format!(
            "        let pbt_marked{i} = self.runs.get(&{}).copied() == ::core::option::Option::Some({});\n",
            id_text(
                domain,
                &a.ty,
                &format!("{} {} ", decl.usecase, decl.entity),
                &name
            ),
            decl.step
        ));
        after.push(format!("!pbt_marked{i}"));
        args.push(format!("{ty} {{ id: {name} }}"));
    }
    // The raise, after the core: the store must hold a raise of the event on the rows it names.
    if let Some(ev) = &m.event {
        let name = ident(&ev.name);
        let fields: Vec<String> = port
            .events
            .iter()
            .find(|p| p.ty == ev.ty)
            .map(|p| {
                p.ids
                    .iter()
                    .filter(|(_, tracked)| *tracked)
                    .map(|(f, _)| format!(" && x.{0} == {name}.{0}", ident(&f.name)))
                    .collect()
            })
            .unwrap_or_default();
        let field = port
            .events
            .iter()
            .find(|p| p.ty == ev.ty)
            .map_or_else(String::new, |p| p.field.clone());
        body.push_str(&format!(
            "        let pbt_raised = self.ev_{field}.iter().any(|x| true{});\n",
            fields.concat()
        ));
        after.push("!pbt_raised".to_string());
        args.push(name);
    }
    let callee_inputs = match dispatched {
        Some(x) => x.inputs.as_slice(),
        None => fns.first().map_or(&[][..], |f| f.inputs.as_slice()),
    };
    for i in callee_inputs {
        args.push(match &i.ty {
            InputType::Rows(ty) => {
                let field = list_entity(port, ty).map_or("", |e| e.field.as_str());
                format!("&self.t_{field}.values().cloned().collect::<::std::vec::Vec<_>>()")
            }
            InputType::Value(_) => ident(&i.name),
        });
    }
    for ch in &m.choices {
        args.push(ident(&ch.name));
    }
    let function = if let Some(x) = dispatched {
        function_name(Lang::Rust, &x.name)
    } else {
        fns.first()
            .map(|f| function_name(Lang::Rust, &f.name))
            .unwrap_or_default()
    };
    // A step that writes marks: one it cannot write on the rows as they are (step 1 on a row
    // that holds a mark of the use case) is refused, with any kind.
    let writes_marks = fns
        .iter()
        .any(|f| !f.marks_out.is_empty() || !f.marks_in.is_empty());
    if writes_marks && !port.runs.is_empty() {
        after.push("!self.pbt_marks_hold(&pbt_out.clone().into_writes().marks)".to_string());
    }
    body.push_str(&format!(
        "        let pbt_out = {function}({})?;\n",
        args.join(", ")
    ));
    for check in &after {
        body.push_str(&format!(
            "        if {check} {{\n            return ::core::result::Result::Err(self.pbt_any({u}).into());\n        }}\n"
        ));
    }
    body.push_str("        ::core::result::Result::Ok(pbt_out)\n");
    out.push_str(&allow_arguments(params.len() + 1, "    "));
    out.push_str(&format!(
        "    fn {prepare}(&mut self{}) -> ::core::result::Result<{}, {}> {{\n{body}    }}\n",
        params.iter().map(|p| format!(", {p}")).collect::<String>(),
        m.write,
        c.error
    ));
    out.push_str(&format!(
        "    fn {commit}(&mut self, write: {}) -> ::core::result::Result<(), {}> {{\n        self.pbt_commit(write.into_writes()).map_err(::core::convert::Into::into)\n    }}\n",
        m.write, c.error
    ));
}

/// `pbt_actions`: per action, the values each argument takes, which name a row or pick an arm,
/// which are the id of a row it creates, and whether its refusal kind `NotFound` is compared.
fn print_actions(
    domain: &DomainModel,
    port: &PortDecl,
    skip: &dyn Fn(&PortMethod) -> bool,
    out: &mut String,
) {
    out.push_str("/// The actions the generator calls, at `slots` rows per entity.\nfn pbt_actions(slots: usize) -> ::std::vec::Vec<PbtAction> {\n    ::std::vec![\n");
    for m in &port.methods {
        if skip(m) {
            continue;
        }
        let mut domains: Vec<String> = Vec::new();
        let mut keys: Vec<bool> = Vec::new();
        let mut creates: Vec<String> = Vec::new();
        // The argument that is the current time.
        let mut clock = "::core::option::Option::None".to_string();
        let mut i = 0usize;
        for a in m.args() {
            match a {
                // The model and the service read it from the row that holds it.
                PortArg::Id(a) if a.named_by.is_some() => {
                    domains.push("::std::vec![\"_\".to_string()]".to_string());
                    keys.push(false);
                    i += 1;
                }
                PortArg::Id(a) => {
                    domains.push(id_domain(domain, port, &a.ty, true));
                    keys.push(true);
                    i += 1;
                }
                PortArg::Event(a) => {
                    let fields = domain
                        .events
                        .iter()
                        .find(|e| e.name == a.ty)
                        .map(|e| e.fields.clone())
                        .unwrap_or_default();
                    for f in fields {
                        domains.push(id_domain(domain, port, &f.id_ty, false));
                        keys.push(true);
                        i += 1;
                    }
                }
                PortArg::Input(input) => {
                    let key = key_input(domain, port, &m.action, &input.name);
                    // Every time is tried, like an arm: a call may run at a later one only. So is
                    // every value of a key: a call with a key in use is refused.
                    keys.push(matches!(input.ty, FieldType::Id(_)) || input.clock || key.is_some());
                    domains.push(match key {
                        Some(values) => part_domain(&values),
                        None => value_domain(
                            domain,
                            port,
                            &input.ty,
                            input.nullable,
                            input_values(domain, input),
                        ),
                    });
                    if input.clock {
                        clock = format!("::core::option::Option::Some({i})");
                    }
                    if let FieldType::Id(ty) = &input.ty {
                        if let Some(e) = created_entity(domain, port, &m.action, &input.name, ty) {
                            creates.push(format!("({i}, {})", string_literal(e)));
                        }
                    }
                    i += 1;
                }
                PortArg::Choice(a) => {
                    let ty = FieldType::Enum(a.ty.clone());
                    domains.push(value_domain(
                        domain,
                        port,
                        &ty,
                        false,
                        scalar_values(domain, &ty, &None),
                    ));
                    keys.push(true);
                    i += 1;
                }
            }
        }
        out.push_str(&format!(
            "        PbtAction {{\n            name: {},\n            args: ::std::vec![{}],\n            keys: ::std::vec![{}],\n            creates: ::std::vec![{}],\n            clock: {clock},\n            loads: ::std::vec![{}],\n            one_row: {},\n        }},\n",
            string_literal(&m.action),
            domains.join(", "),
            keys.iter().map(bool::to_string).collect::<Vec<_>>().join(", "),
            creates.join(", "),
            (m.rows.iter())
                .take_while(|a| a.named_by.is_none())
                .map(|a| string_literal(entity_of(domain, port, &a.ty).1))
                .collect::<Vec<_>>()
                .join(", "),
            m.rows.len() == 1
        ));
    }
    out.push_str("    ]\n}\n\n");
}

/// The ids of type `id_ty` a call can name, as the traces spell them: every row's at the slots,
/// and with `absent` one no row has.
fn id_domain(domain: &DomainModel, port: &PortDecl, id_ty: &str, absent: bool) -> String {
    let Some(parts) = key_parts(domain, port, id_ty) else {
        let band = band(domain, port, id_ty);
        let list = if absent { "pbt_id" } else { "pbt_slots" };
        return format!("{list}({})", band_args(&band));
    };
    let columns: Vec<String> = parts.iter().map(part_domain).collect();
    let none = absent_key(port, &parts)
        .filter(|_| absent)
        .map(|id| string_literal(&id));
    format!(
        "pbt_ids(&[{}], &[{}])",
        columns.join(", "),
        none.unwrap_or_default()
    )
}

/// What `pbt_slots` and `pbt_id` take.
fn band_args(band: &Band) -> String {
    let suffix = string_literal(band.suffix);
    format!("{}, {}, slots, {suffix}", band.before, band.width)
}

/// The values of one column of a key over several.
fn part_domain(values: &PartValues) -> String {
    match values {
        PartValues::Slots(band) => {
            let slots = format!("pbt_slots({})", band_args(band));
            let date = "\"{}-0{}-1{}";
            let digits = "&n[..n.len() - 2], &n[n.len() - 2..n.len() - 1], &n[n.len() - 1..]";
            let text = match band.spelling {
                Spelling::Digits { .. } => return slots,
                Spelling::Date => format!("::std::format!({date}\", {digits})"),
                Spelling::DateTime => format!("::std::format!({date}T00:00:00Z\", {digits})"),
                Spelling::Decimal(scale) => {
                    format!("{{ let n = ::std::format!(\"{{n:0>{}}}\"); ::std::format!(\"{{}}.{{}}\", &n[..n.len() - {scale}], &n[n.len() - {scale}..]) }}", scale + 1)
                }
            };
            format!("{slots}.iter().map(|n| {text}).collect()")
        }
        PartValues::Values(values) => {
            let quoted: Vec<String> = values.iter().map(|v| string_literal(v)).collect();
            format!("pbt_values(&[{}])", quoted.join(", "))
        }
    }
}

/// The values an input of `ty` takes, as the traces spell them: ids at the slots, or `values`.
fn value_domain(
    domain: &DomainModel,
    port: &PortDecl,
    ty: &FieldType,
    nullable: bool,
    mut values: Vec<String>,
) -> String {
    let list = match ty {
        FieldType::Id(name) => id_domain(domain, port, name, false),
        _ => {
            values.dedup();
            let quoted: Vec<String> = values.iter().map(|v| string_literal(v)).collect();
            format!("pbt_values(&[{}])", quoted.join(", "))
        }
    };
    if nullable {
        format!("pbt_nullable({list})")
    } else {
        list
    }
}

/// The harness's helpers the calls read, as the domain module has them (it keeps them private).
const CONF_HELPERS: &str = r##"/// The refusal `conf_catch` turns the panic of an `Unimplemented<Contract>` method into.
const CONF_UNIMPLEMENTED: &str = "not implemented: rdra-ish unimplemented port";

fn conf_next<'a>(args: &mut impl ::core::iter::Iterator<Item = &'a str>) -> ::core::result::Result<&'a str, ::std::string::String> {
    args.next().ok_or_else(|| "too few values".to_string())
}

/// The value `t` spells, of the type `T`.
fn conf_parse<T: ::core::str::FromStr>(t: &str) -> ::core::result::Result<T, ::std::string::String>
where
    T::Err: ::core::fmt::Display,
{
    t.parse::<T>().map_err(|e| format!("{t}: {e}"))
}

/// The value of a result the model's own data makes: a failure is a bug of this module.
fn pbt_ok<T, E: ::core::fmt::Debug>(r: ::core::result::Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("rdra-ish pbt: {e:?}"))
}

/// The value `t` spells, which the model wrote: a failure is a bug of this module.
fn pbt_parse<T: ::core::str::FromStr>(t: &str) -> T
where
    T::Err: ::core::fmt::Display,
{
    pbt_ok(conf_parse(t))
}

"##;

/// The generator, the runner and the report, the same for every model.
const RUNTIME: &str = r##"// ── The property: the same for every model ──

/// One generated step: a call; or a number that picks, in the state the case is in, a call the
/// model runs (`Enabled`), one it refuses on rows that exist (`Refused`), or two calls it runs of
/// which the second breaks what the first prepared (`Interleave`: prepare the first, run the
/// second, commit the first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PbtStep {
    Call(::std::vec::Vec<::std::string::String>),
    Enabled(usize),
    Refused(usize),
    Interleave(usize),
}

/// Where a case starts: a seed of the traces (its state's lines, and the rows it stores, `R`
/// lines) and the calls a trace of it makes first (`C` lines, and the call an `I` line runs). The
/// case makes those calls before its own steps, so it starts at a state the traces reach.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PbtSeed {
    pub state: ::std::vec::Vec<::std::string::String>,
    pub rows: ::std::vec::Vec<::std::string::String>,
    pub path: ::std::vec::Vec<::std::vec::Vec<::std::string::String>>,
}

/// What the model port answers a call that creates a row under a key over several columns that a
/// deleted row had, while a run mark or a raise still names that row. For the model they are the deleted
/// row's, and a store that knows a row by its key takes them for the new one's: a case makes no such call.
const PBT_OPEN: &str = "?";

/// Whether the entity of `key` (`<entity> <id>`) has a key over several columns.
fn pbt_composite(key: &str) -> bool {
    key.split(' ').next().is_some_and(|entity| PBT_COMPOSITE.contains(&entity))
}

/// An action the generator calls.
#[derive(Debug, Clone)]
struct PbtAction {
    name: &'static str,
    /// Per argument, the values it takes, as the traces spell them.
    args: ::std::vec::Vec<::std::vec::Vec<::std::string::String>>,
    /// Per argument, whether it names a row or picks an arm.
    keys: ::std::vec::Vec<bool>,
    /// The arguments that are the id of a row the action creates: the argument's index and the row's entity.
    creates: ::std::vec::Vec<(usize, &'static str)>,
    /// The argument that is the current time, if it takes one.
    clock: ::core::option::Option<usize>,
    /// The entity of each row the action loads: the first arguments are their ids.
    loads: ::std::vec::Vec<&'static str>,
    /// Whether the action loads exactly one row: its NotFound is compared, as the rows load before the core, the run marks and the raise.
    one_row: bool,
}

/// The ids of the rows of the entity at `band` in `slots` slots: `band + 1 ..`, in `width` digits
/// at least with `suffix` behind.
fn pbt_slots(band: i64, width: usize, slots: usize, suffix: &str) -> ::std::vec::Vec<::std::string::String> {
    (1_i64..).take(slots).map(|i| format!("{:0width$}{suffix}", band + i)).collect()
}

/// The ids a call can name for a row it loads: the slots, and one no row has.
fn pbt_id(band: i64, width: usize, slots: usize, suffix: &str) -> ::std::vec::Vec<::std::string::String> {
    let mut ids = pbt_slots(band, width, slots, suffix);
    ids.push(PBT_ABSENT.to_string());
    ids
}

/// The ids of a key over several columns: every combination of its columns' values, and `absent`, which no row has.
fn pbt_ids(columns: &[::std::vec::Vec<::std::string::String>], absent: &[&str]) -> ::std::vec::Vec<::std::string::String> {
    let mut ids: ::std::vec::Vec<::std::string::String> = ::std::vec::Vec::new();
    for (i, values) in columns.iter().enumerate() {
        ids = if i == 0 {
            values.clone()
        } else {
            ids.iter().flat_map(|id| values.iter().map(move |v| format!("{id},{v}"))).collect()
        };
    }
    ids.extend(pbt_values(absent));
    ids
}

fn pbt_values(values: &[&str]) -> ::std::vec::Vec<::std::string::String> {
    values.iter().map(|v| v.to_string()).collect()
}

fn pbt_nullable(mut values: ::std::vec::Vec<::std::string::String>) -> ::std::vec::Vec<::std::string::String> {
    values.push("~".to_string());
    values
}

/// A call a picking step may pick: its action, whether the values other than rows and arms are held at their first, and whether it creates two rows of an entity.
#[derive(Debug, Clone)]
struct PbtCandidate {
    call: ::std::vec::Vec<::std::string::String>,
    action: usize,
    held: bool,
    twice: bool,
}

/// The generator's tables at `slots` rows per entity: the actions, and the calls the picking steps pick among.
#[derive(Debug, Clone)]
pub struct PbtGen {
    slots: usize,
    actions: ::std::vec::Vec<PbtAction>,
    every: ::std::vec::Vec<PbtCandidate>,
}

impl PbtGen {
    /// The tables at `slots` rows per entity: per action, every combination, or past 256 the rows and arms with the other values at their first.
    pub fn new(slots: usize) -> Self {
        let actions = pbt_actions(slots);
        let mut every = ::std::vec::Vec::new();
        for (k, a) in actions.iter().enumerate() {
            let size = a.args.iter().fold(1usize, |n, xs| n.saturating_mul(xs.len()));
            let held = size > 256;
            let mut calls: ::std::vec::Vec<::std::vec::Vec<::std::string::String>> = ::std::vec![::std::vec![a.name.to_string()]];
            for (i, xs) in a.args.iter().enumerate() {
                let keep: &[::std::string::String] = if !held || a.keys[i] { xs } else { &xs[..xs.len().min(1)] };
                calls = calls
                    .into_iter()
                    .flat_map(|c| keep.iter().map(move |x| {
                        let mut c = c.clone();
                        c.push(x.clone());
                        c
                    }))
                    .collect();
            }
            let entities: ::std::collections::BTreeSet<&str> = a.creates.iter().map(|(_, e)| *e).collect();
            let twice = entities.len() < a.creates.len();
            every.extend(calls.into_iter().map(|call| PbtCandidate { call, action: k, held, twice }));
        }
        Self { slots, actions, every }
    }

    fn action(&self, call: &[::std::string::String]) -> &PbtAction {
        let name = call.first().map_or("", ::std::string::String::as_str);
        self.actions
            .iter()
            .find(|a| a.name == name)
            .unwrap_or_else(|| panic!("rdra-ish pbt: no action {name}"))
    }

    /// A call of any action, each argument one of its values.
    fn call_strategy(&self) -> ::proptest::strategy::SBoxedStrategy<::std::vec::Vec<::std::string::String>> {
        let arms: ::std::vec::Vec<_> = self
            .actions
            .iter()
            .map(|a| {
                let name = a.name.to_string();
                let args: ::std::vec::Vec<_> = a.args.iter().map(|xs| ::proptest::sample::select(xs.clone())).collect();
                args.prop_map(move |values| {
                    let mut call = ::std::vec![name.clone()];
                    call.extend(values);
                    call
                })
                .sboxed()
            })
            .collect();
        ::proptest::strategy::Union::new(arms).sboxed()
    }

    /// One step, by `weights` (call, enabled, refused, interleave; default 3, 10, 3, 2).
    pub fn step_strategy(&self, weights: (u32, u32, u32, u32)) -> ::proptest::strategy::SBoxedStrategy<PbtStep> {
        let pick = 0usize..(1 << 31);
        let mut arms: ::std::vec::Vec<(u32, ::proptest::strategy::SBoxedStrategy<PbtStep>)> = ::std::vec![
            (weights.0, self.call_strategy().prop_map(PbtStep::Call).sboxed()),
            (weights.1, pick.clone().prop_map(PbtStep::Enabled).sboxed()),
            (weights.2, pick.clone().prop_map(PbtStep::Refused).sboxed()),
            (weights.3, pick.prop_map(PbtStep::Interleave).sboxed()),
        ];
        arms.retain(|(weight, _)| *weight > 0);
        ::proptest::strategy::Union::new_weighted(arms).sboxed()
    }
}

/// The words of a traces line.
fn pbt_words(line: &str) -> ::std::vec::Vec<&str> {
    line.split_whitespace().collect()
}

/// The seeds of a traces file: each distinct `T` .. `G` block, with its state's lines, and no calls.
pub fn seeds(lines: &[::std::string::String]) -> ::std::vec::Vec<PbtSeed> {
    let mut states: ::std::collections::BTreeMap<::std::string::String, ::std::vec::Vec<::std::string::String>> = ::std::collections::BTreeMap::new();
    let mut defining: ::core::option::Option<::std::string::String> = ::core::option::Option::None;
    let mut seen: ::std::collections::BTreeSet<::std::string::String> = ::std::collections::BTreeSet::new();
    let mut out = ::std::vec::Vec::new();
    let mut current: ::core::option::Option<PbtSeed> = ::core::option::Option::None;
    for line in lines {
        let words = pbt_words(line);
        match words.split_first() {
            ::core::option::Option::Some((&"S", rest)) => {
                let id = rest.first().copied().unwrap_or("").to_string();
                states.insert(id.clone(), ::std::vec::Vec::new());
                defining = ::core::option::Option::Some(id);
            }
            ::core::option::Option::Some((&"A", rest)) => {
                if let ::core::option::Option::Some(rows) = defining.as_ref().and_then(|d| states.get_mut(d)) {
                    rows.push(rest.join(" "));
                }
            }
            ::core::option::Option::Some((&"T", rest)) => {
                let state = rest.first().and_then(|id| states.get(*id)).cloned().unwrap_or_default();
                current = ::core::option::Option::Some(PbtSeed { state, ..PbtSeed::default() });
            }
            ::core::option::Option::Some((&"R", _)) => {
                if let ::core::option::Option::Some(seed) = current.as_mut() {
                    seed.rows.push(line.trim().to_string());
                }
            }
            ::core::option::Option::Some((&"G", _)) => {
                if let ::core::option::Option::Some(seed) = current.take() {
                    if seen.insert(seed.rows.join("\n")) {
                        out.push(seed);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Where generated cases start: a trace of the file, and how many of its calls the case makes
/// first, from none to all (all when the number drawn, up to the longest trace's, is past the
/// trace's). Both shrink to none of the first trace's. The file is read once for where its
/// traces and states are; a start's lines are read when a case draws it.
pub fn start_strategy(lines: ::std::sync::Arc<::std::vec::Vec<::std::string::String>>) -> ::proptest::strategy::SBoxedStrategy<PbtSeed> {
    let mut defs: ::std::collections::BTreeMap<::std::string::String, usize> = ::std::collections::BTreeMap::new();
    let mut starts: ::std::vec::Vec<usize> = ::std::vec::Vec::new();
    // The most calls a trace makes, and the calls of the trace read so far.
    let mut longest = 0usize;
    let mut calls = 0usize;
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with("S ") {
            defs.insert(pbt_words(line).get(1).copied().unwrap_or("").to_string(), i);
        } else if line.starts_with("T ") {
            starts.push(i);
            calls = 0;
        } else if line.starts_with("C ") || line.starts_with("I ") {
            calls += 1;
            longest = longest.max(calls);
        }
    }
    if starts.is_empty() {
        panic!("rdra-ish pbt: the traces file has no trace to start a case at");
    }
    let count = starts.len();
    (0..count, 0..=longest)
        .prop_map(move |(t, cut)| {
            let at = starts[t];
            let state_id = pbt_words(&lines[at]).get(1).copied().unwrap_or("").to_string();
            let mut state = ::std::vec::Vec::new();
            if let ::core::option::Option::Some(&def) = defs.get(&state_id) {
                for line in &lines[def + 1..] {
                    let words = pbt_words(line);
                    if words.first() != ::core::option::Option::Some(&"A") {
                        break;
                    }
                    state.push(words[1..].join(" "));
                }
            }
            let mut rows = ::std::vec::Vec::new();
            let mut path: ::std::vec::Vec<::std::vec::Vec<::std::string::String>> = ::std::vec::Vec::new();
            for line in &lines[at + 1..] {
                let words = pbt_words(line);
                match words.first().copied() {
                    ::core::option::Option::Some("T") => break,
                    ::core::option::Option::Some("R") => rows.push(line.trim().to_string()),
                    ::core::option::Option::Some("C") => path.push(words[2..].iter().map(|w| w.to_string()).collect()),
                    ::core::option::Option::Some("I") => {
                        let rest = words[2..].join(" ");
                        if let ::core::option::Option::Some((_, second)) = rest.split_once(" | ") {
                            path.push(second.split(' ').map(|w| w.to_string()).collect());
                        }
                    }
                    _ => {}
                }
            }
            path.truncate(cut);
            PbtSeed { state, rows, path }
        })
        .sboxed()
}

/// A model seeded with `seed` through `conform`, which parses the rows and checks the store.
fn pbt_seeded(seed: &PbtSeed) -> ModelPort {
    let mut text = ::std::vec![PBT_FORMAT.to_string(), "S 0".to_string()];
    text.extend(seed.state.iter().map(|l| format!("A {l}")));
    text.push("T 0".to_string());
    text.extend(seed.rows.iter().cloned());
    text.push("G".to_string());
    text.push(::std::string::String::new());
    let caught = ::std::sync::Arc::new(::std::sync::Mutex::new(::core::option::Option::None));
    let held = caught.clone();
    let new = move || pbt_port(ModelPort { caught: ::core::option::Option::Some(held.clone()), ..ModelPort::default() });
    if let ::core::result::Result::Err(why) = conform(new, &text.join("\n")) {
        panic!("rdra-ish pbt: the model does not take the seed: {why}");
    }
    let rows = caught.lock().unwrap_or_else(::std::sync::PoisonError::into_inner).take().unwrap_or_default();
    let mut m = ModelPort::default();
    m.seed(rows);
    m
}

/// The kind of the model's refusal `why` (`<Kind>: ...`), or the model port's own where its functions do not give one.
fn pbt_kind(m: &ModelPort, why: &str) -> ::std::string::String {
    m.kind.unwrap_or_else(|| why.split(": ").next().unwrap_or(why)).to_string()
}

fn pbt_prepare(m: &mut ModelPort, call: &[::std::string::String]) -> ::core::result::Result<ConfWrite, ::std::string::String> {
    let words: ::std::vec::Vec<&str> = call.iter().map(::std::string::String::as_str).collect();
    match conf_prepare(m, &words) {
        ::core::result::Result::Err(why) => panic!("rdra-ish pbt: `{}`: {why}", words.join(" ")),
        ::core::result::Result::Ok(::core::result::Result::Ok(w)) => ::core::result::Result::Ok(w),
        ::core::result::Result::Ok(::core::result::Result::Err(why)) => ::core::result::Result::Err(pbt_kind(m, &why)),
    }
}

fn pbt_commit(m: &mut ModelPort, w: ConfWrite) -> ::core::result::Result<(), ::std::string::String> {
    conf_commit(m, w).map_err(|why| pbt_kind(m, &why))
}

fn pbt_run(m: &mut ModelPort, call: &[::std::string::String]) -> ::core::result::Result<(), ::std::string::String> {
    let w = pbt_prepare(m, call)?;
    pbt_commit(m, w)
}

/// The kind of the model's refusal of `call` in `m`, or `None` when it runs. `m` stays as it is: a prepare only reads, and the commit is dry.
fn pbt_answer(m: &mut ModelPort, call: &[::std::string::String]) -> ::core::option::Option<::std::string::String> {
    let w = match pbt_prepare(m, call) {
        ::core::result::Result::Ok(w) => w,
        ::core::result::Result::Err(kind) => return ::core::option::Option::Some(kind),
    };
    m.dry = true;
    let r = pbt_commit(m, w);
    m.dry = false;
    r.err()
}

/// `call` with the ids of the rows it creates in the model's order: an id no row of the entity
/// has or had becomes the lowest such id, as the model creates a row in its lowest slot never
/// used. A row the seed holds may refer to a row not created yet, and the model creates that
/// row first, with the id it refers to. An id in use stays, and the call is refused.
fn pbt_ordered(g: &PbtGen, m: &ModelPort, call: &[::std::string::String]) -> ::std::vec::Vec<::std::string::String> {
    let a = g.action(call);
    let mut out = call.to_vec();
    let mut taken: ::std::collections::BTreeSet<::std::string::String> = ::std::collections::BTreeSet::new();
    for &(i, entity) in &a.creates {
        let given = call.get(i + 1).map_or("", ::std::string::String::as_str);
        if !m.unused(entity, given) {
            continue;
        }
        let id = a.args[i].iter().find(|x| m.unused(entity, x) && !taken.contains(&format!("{entity} {x}")));
        if let ::core::option::Option::Some(id) = id {
            if id != given {
                out[i + 1] = id.clone();
            }
        }
        taken.insert(format!("{entity} {}", id.map_or("", ::std::string::String::as_str)));
    }
    out
}

/// The day of a case: no call passes an earlier one than a call before it, as the model's
/// clock only goes on. A mark of the clock is a day, also where a call takes it as a DateTime.
#[derive(Default)]
struct PbtClock(::std::string::String);

impl PbtClock {
    /// Whether `call` passes no time, or none before the last.
    fn allows(&self, a: &PbtAction, call: &[::std::string::String]) -> bool {
        a.clock.is_none_or(|i| Self::day(&call[i + 1]) >= self.0.as_str())
    }

    /// The day of a time as the traces spell it.
    fn day(time: &str) -> &str {
        time.get(..@DAY).unwrap_or(time)
    }

    /// Sets `calls` to one day: the latest of the last one and theirs.
    fn wait(&mut self, g: &PbtGen, calls: &mut [&mut ::std::vec::Vec<::std::string::String>]) {
        for call in calls.iter() {
            if let ::core::option::Option::Some(i) = g.action(call).clock {
                let day = Self::day(&call[i + 1]);
                if day > self.0.as_str() {
                    self.0 = day.to_string();
                }
            }
        }
        for call in calls.iter_mut() {
            if let ::core::option::Option::Some(i) = g.action(call).clock {
                let end = Self::day(&call[i + 1]).len();
                call[i + 1].replace_range(..end, &self.0);
            }
        }
    }
}

/// When each call the model runs became enabled: the number of the `enabled` step that found it
/// so, kept while it stays so. The `enabled` step prefers the newest calls.
#[derive(Default)]
struct PbtSince {
    step: usize,
    at: ::std::collections::BTreeMap<usize, usize>,
}

/// The calls the model runs in one state, and those it refuses on rows that exist, with the kind: places in `PbtGen::every`.
struct PbtAnswers {
    runs: ::std::vec::Vec<usize>,
    refuses: ::std::vec::Vec<(::std::string::String, usize)>,
}

/// What the model answers in `m` to each call of `g` that may come next.
fn pbt_answers(g: &PbtGen, m: &mut ModelPort, clock: &PbtClock) -> PbtAnswers {
    // A call that creates a row with another id than the model's is the same as the one with it:
    // keep the calls whose new ids are the lowest unused (the first of the entity's slots).
    let mut lowest: ::std::collections::BTreeMap<&str, ::core::option::Option<::std::string::String>> = ::std::collections::BTreeMap::new();
    let present = m.present();
    let mut out = PbtAnswers { runs: ::std::vec::Vec::new(), refuses: ::std::vec::Vec::new() };
    for (at, c) in g.every.iter().enumerate() {
        let a = &g.actions[c.action];
        // A call on a row that does not exist is refused for that alone: the random calls make those.
        if !clock.allows(a, &c.call) || !a.loads.iter().zip(&c.call[1..]).all(|(entity, id)| present.contains(&format!("{entity} {id}"))) {
            continue;
        }
        let in_order = if c.twice {
            pbt_ordered(g, m, &c.call) == c.call
        } else {
            a.creates.iter().all(|&(i, entity)| {
                let id = c.call.get(i + 1).map_or("", ::std::string::String::as_str);
                if !m.unused(entity, id) {
                    return true;
                }
                let low = lowest
                    .entry(entity)
                    .or_insert_with(|| a.args[i].iter().find(|x| m.unused(entity, x)).cloned());
                low.as_deref() == ::core::option::Option::Some(id)
            })
        };
        if in_order {
            match pbt_answer(m, &c.call) {
                ::core::option::Option::None => out.runs.push(at),
                ::core::option::Option::Some(kind) if kind == PBT_OPEN => {}
                ::core::option::Option::Some(kind) => out.refuses.push((kind, at)),
            }
        }
    }
    out
}

/// Draws from lists by the digits of one number, so that a step stays one number, which shrinks.
struct PbtDigits(usize);

impl PbtDigits {
    /// A place in a list of `n`, which is not empty.
    fn of(&mut self, n: usize) -> usize {
        let at = self.0 % n;
        self.0 /= n;
        at
    }
}

/// One of `from`: an action first, then one of its calls, so that an action with many
/// combinations of values is not picked more often than one with few. Past 256 combinations an
/// action's calls hold their values other than rows and arms at their first: further digits choose
/// them, if the model answers that call alike.
fn pbt_one(g: &PbtGen, m: &mut ModelPort, from: &[usize], digits: &mut PbtDigits) -> ::core::option::Option<::std::vec::Vec<::std::string::String>> {
    let mut actions: ::std::vec::Vec<usize> = ::std::vec::Vec::new();
    for &at in from {
        if !actions.contains(&g.every[at].action) {
            actions.push(g.every[at].action);
        }
    }
    if actions.is_empty() {
        return ::core::option::Option::None;
    }
    let action = actions[digits.of(actions.len())];
    let of: ::std::vec::Vec<usize> = from.iter().copied().filter(|&at| g.every[at].action == action).collect();
    let chosen = &g.every[of[digits.of(of.len())]];
    if !chosen.held {
        return ::core::option::Option::Some(chosen.call.clone());
    }
    let a = &g.actions[action];
    let mut varied = chosen.call.clone();
    for (i, xs) in a.args.iter().enumerate() {
        if !a.keys[i] && !xs.is_empty() {
            varied[i + 1] = xs[digits.of(xs.len())].clone();
        }
    }
    ::core::option::Option::Some(if pbt_answer(m, &varied) == pbt_answer(m, &chosen.call) { varied } else { chosen.call.clone() })
}

/// The call an `enabled` step makes: among the calls the model runs, those of the actions the
/// case has run least (`ran`), so that a case moves on through the lifecycle, and of those the
/// calls that became enabled last (`since`), so that it follows the rows the last calls wrote
/// deeper into their lifecycle instead of spreading over every action enabled from the start.
fn pbt_pick(g: &PbtGen, m: &mut ModelPort, enabled: &[usize], ran: &::std::collections::BTreeMap<::std::string::String, usize>, since: &mut PbtSince, digits: &mut PbtDigits) -> ::core::option::Option<::std::vec::Vec<::std::string::String>> {
    since.step += 1;
    let now: ::std::collections::BTreeSet<usize> = enabled.iter().copied().collect();
    since.at.retain(|k, _| now.contains(k));
    for k in now {
        since.at.entry(k).or_insert(since.step);
    }
    let times = |at: usize| ran.get(&g.every[at].call[0]).copied().unwrap_or(0);
    let least = enabled.iter().map(|&at| times(at)).min()?;
    let fresh: ::std::vec::Vec<usize> = enabled.iter().copied().filter(|&at| times(at) == least).collect();
    let newest = fresh.iter().map(|at| since.at[at]).max()?;
    let last: ::std::vec::Vec<usize> = fresh.into_iter().filter(|at| since.at[at] == newest).collect();
    pbt_one(g, m, &last, digits)
}

/// The call a `refused` step makes: a kind of refusal first, so that a condition that refuses a
/// few calls is tried as often as the states that refuse most, then one of the actions refused
/// so least in the case (`refused`).
fn pbt_pick_refused(g: &PbtGen, m: &mut ModelPort, refuses: &[(::std::string::String, usize)], refused: &mut ::std::collections::BTreeMap<::std::string::String, usize>, digits: &mut PbtDigits) -> ::core::option::Option<::std::vec::Vec<::std::string::String>> {
    let kinds: ::std::collections::BTreeSet<&str> = refuses.iter().map(|(k, _)| k.as_str()).collect();
    if kinds.is_empty() {
        return ::core::option::Option::None;
    }
    let kind = *kinds.iter().nth(digits.of(kinds.len()))?;
    let key = |name: &str| format!("{kind} {name}");
    let times = |at: usize| refused.get(&key(&g.every[at].call[0])).copied().unwrap_or(0);
    let of: ::std::vec::Vec<usize> = refuses.iter().filter(|(k, _)| k == kind).map(|(_, at)| *at).collect();
    let least = of.iter().map(|&at| times(at)).min()?;
    let of: ::std::vec::Vec<usize> = of.into_iter().filter(|&at| times(at) == least).collect();
    let call = pbt_one(g, m, &of, digits)?;
    *refused.entry(key(&call[0])).or_insert(0) += 1;
    ::core::option::Option::Some(call)
}

/// The two calls an `interleave` step makes: a call the model runs, and one it runs that breaks
/// what the first prepared. The same call twice is one such pair (a double submit); the others
/// name a row the first names. When none of the calls tried breaks it, the first call twice.
fn pbt_pick_race(g: &PbtGen, m: &mut ModelPort, enabled: &[usize], digits: &mut PbtDigits) -> ::core::option::Option<[::std::vec::Vec<::std::string::String>; 2]> {
    let first = pbt_one(g, m, enabled, digits)?;
    let near = enabled.iter().map(|&at| &g.every[at]).filter(|c| {
        let a = &g.actions[c.action];
        c.call[1..].iter().zip(&a.keys).any(|(x, key)| *key && first[1..].contains(x))
    });
    let calls: ::std::vec::Vec<&::std::vec::Vec<::std::string::String>> = ::core::iter::once(&first).chain(near.map(|c| &c.call)).collect();
    let from = digits.of(calls.len());
    for i in 0..calls.len().min(16) {
        let second = calls[(from + i) % calls.len()];
        let mut after = m.clone();
        let _ = pbt_run(&mut after, second);
        if let ::core::result::Result::Ok(w) = pbt_prepare(m, &first) {
            if pbt_commit(&mut after, w).is_err() {
                return ::core::option::Option::Some([first.clone(), second.clone()]);
            }
        }
    }
    ::core::option::Option::Some([first.clone(), first])
}

/// The kind a refusal must have: `-` (any) for a missing row of an action that loads several,
/// which a service may load in another order. Every other kind is the model port's, which
/// checks in the model's order: the rows, then the core (the rows' states, the arguments with
/// the event's ids, the conditions), then the run marks and the raise, whose refusal is
/// already `-`.
fn pbt_refusal(g: &PbtGen, call: &[::std::string::String], kind: &str) -> ::std::string::String {
    if kind == "NotFound" && !g.action(call).one_row {
        "-".to_string()
    } else {
        kind.to_string()
    }
}

/// The states a case reaches, each defined once (`S` and `A` lines), by its lines.
#[derive(Default)]
struct PbtStates {
    ids: ::std::collections::BTreeMap<::std::string::String, usize>,
    defs: ::std::vec::Vec<::std::string::String>,
}

impl PbtStates {
    fn id(&mut self, port: &mut ModelPort) -> usize {
        let lines = conf_abstract(&port.snapshot());
        port.open = lines
            .iter()
            .filter_map(|l| match pbt_words(l)[..] {
                ["mark" | "raised", _, entity, id, ..] => ::core::option::Option::Some(format!("{entity} {id}")),
                _ => ::core::option::Option::None,
            })
            .filter(|key| pbt_composite(key))
            .collect();
        let key = lines.join("\n");
        if let ::core::option::Option::Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.ids.len();
        self.ids.insert(key, id);
        self.defs.push(format!("S {id}"));
        self.defs.extend(lines.iter().map(|l| format!("A {l}")));
        id
    }
}

/// Writes the refusal of `call` with `kind`, unless the model leaves the call open.
fn pbt_refused(g: &PbtGen, body: &mut ::std::vec::Vec<::std::string::String>, call: &[::std::string::String], kind: &str) {
    if kind != PBT_OPEN {
        body.push(format!("X {} {}", pbt_refusal(g, call, kind), call.join(" ")));
    }
}

fn pbt_bump(ran: &mut ::std::collections::BTreeMap<::std::string::String, usize>, call: &[::std::string::String]) {
    *ran.entry(call.first().cloned().unwrap_or_default()).or_insert(0) += 1;
}

/// One generated case as a traces file: the model's answer at every step, which `conform` holds
/// the service to, and the rows the model holds at its end. An interleaving whose late commit the model accepts is written as the two
/// calls one after the other when that is what it amounts to, and as the second call alone
/// otherwise (the traces cannot spell an accepted late commit).
fn pbt_case(g: &PbtGen, seed: &PbtSeed, steps: &[PbtStep]) -> (::std::string::String, ::std::vec::Vec<::std::string::String>) {
    let mut m = pbt_seeded(seed);
    let mut states = PbtStates::default();
    let mut body: ::std::vec::Vec<::std::string::String> = ::std::vec![format!("T {}", states.id(&mut m))];
    body.extend(seed.rows.iter().cloned());
    body.push("G".to_string());
    // How often each action has run in the case, for the `enabled` step.
    let mut ran: ::std::collections::BTreeMap<::std::string::String, usize> = ::std::collections::BTreeMap::new();
    let mut since = PbtSince::default();
    let mut clock = PbtClock::default();
    let mut refused: ::std::collections::BTreeMap<::std::string::String, usize> = ::std::collections::BTreeMap::new();
    // What the model answers in the state it is in: asked again only after a call that ran.
    let mut known: ::core::option::Option<PbtAnswers> = ::core::option::Option::None;
    let start: ::std::vec::Vec<PbtStep> = seed.path.iter().cloned().map(PbtStep::Call).collect();
    for s in start.iter().chain(steps) {
        let picked = match s {
            PbtStep::Call(call) => ::core::option::Option::Some((pbt_ordered(g, &m, call), ::core::option::Option::None)),
            PbtStep::Enabled(pick) | PbtStep::Refused(pick) | PbtStep::Interleave(pick) => {
                let answers = known.get_or_insert_with(|| pbt_answers(g, &mut m, &clock));
                let mut digits = PbtDigits(*pick);
                match s {
                    PbtStep::Enabled(_) => pbt_pick(g, &mut m, &answers.runs, &ran, &mut since, &mut digits).map(|call| (call, ::core::option::Option::None)),
                    PbtStep::Refused(_) => pbt_pick_refused(g, &mut m, &answers.refuses, &mut refused, &mut digits).map(|call| (call, ::core::option::Option::None)),
                    _ => pbt_pick_race(g, &mut m, &answers.runs, &mut digits).map(|[first, second]| (first, ::core::option::Option::Some(second))),
                }
            }
        };
        let ::core::option::Option::Some((mut first, mut second)) = picked else {
            continue;
        };
        let day = clock.0.clone();
        match &mut second {
            ::core::option::Option::None => clock.wait(g, &mut [&mut first]),
            ::core::option::Option::Some(second) => clock.wait(g, &mut [&mut first, second]),
        }
        if clock.0 != day {
            known = ::core::option::Option::None;
        }
        let ::core::option::Option::Some(second) = second else {
            match pbt_run(&mut m, &first) {
                ::core::result::Result::Ok(()) => {
                    known = ::core::option::Option::None;
                    pbt_bump(&mut ran, &first);
                    body.push(format!("C {} {}", states.id(&mut m), first.join(" ")));
                }
                ::core::result::Result::Err(kind) => pbt_refused(g, &mut body, &first, &kind),
            }
            continue;
        };
        known = ::core::option::Option::None;
        let p = match pbt_prepare(&mut m, &first) {
            ::core::result::Result::Ok(w) => w,
            ::core::result::Result::Err(kind) => {
                pbt_refused(g, &mut body, &first, &kind);
                continue;
            }
        };
        // A first call the model refuses even alone (a create of an id in use passes the prepare)
        // is a refusal, not an interleaving: an `I` line says the model runs it here.
        if let ::core::result::Result::Err(kind) = pbt_run(&mut m.clone(), &first) {
            pbt_refused(g, &mut body, &first, &kind);
            continue;
        }
        let before = m.clone();
        if let ::core::result::Result::Err(kind) = pbt_run(&mut m, &second) {
            // Nothing changed between the prepare and the commit: the first call runs as it would alone.
            pbt_refused(g, &mut body, &second, &kind);
            match pbt_commit(&mut m, p) {
                ::core::result::Result::Ok(()) => {
                    pbt_bump(&mut ran, &first);
                    body.push(format!("C {} {}", states.id(&mut m), first.join(" ")));
                }
                ::core::result::Result::Err(kind) => body.push(format!("X {kind} {}", first.join(" "))),
            }
            continue;
        }
        let between = states.id(&mut m);
        let mut alone = m.clone();
        let seq = pbt_run(&mut alone, &first);
        let late = pbt_commit(&mut m, p);
        if late.is_err() {
            body.push(format!("I {between} {} | {}", first.join(" "), second.join(" ")));
            pbt_bump(&mut ran, &second);
        } else if seq.is_ok() && conf_abstract(&alone.snapshot()) == conf_abstract(&m.snapshot()) {
            body.push(format!("C {between} {}", second.join(" ")));
            pbt_bump(&mut ran, &first);
            body.push(format!("C {} {}", states.id(&mut m), first.join(" ")));
            pbt_bump(&mut ran, &second);
        } else {
            let mut back = before.clone();
            let _ = pbt_run(&mut back, &second);
            m = back;
            body.push(format!("C {} {}", states.id(&mut m), second.join(" ")));
            pbt_bump(&mut ran, &second);
        }
    }
    let mut out = ::std::vec![PBT_FORMAT.to_string()];
    out.extend(states.defs);
    out.extend(body);
    out.push(::std::string::String::new());
    (out.join("\n"), pbt_rows(&m.snapshot()))
}

/// A generated case as a traces file: the model's answer at every step.
pub fn traces(g: &PbtGen, seed: &PbtSeed, steps: &[PbtStep]) -> ::std::string::String {
    pbt_case(g, seed, steps).0
}

/// Every column of every row `s` holds, one line a row. Two spellings of one number or one time are one.
fn pbt_rows(s: &StoreSnapshot) -> ::std::vec::Vec<::std::string::String> {
    let canonical = |line: &::std::string::String| -> ::std::string::String {
        let words: ::std::vec::Vec<::std::string::String> = line
            .split(' ')
            .map(|word| match word.split_once('=') {
                ::core::option::Option::Some((column, value)) => format!("{column}={}", pbt_canonical(value)),
                ::core::option::Option::None => word.to_string(),
            })
            .collect();
        words.join(" ")
    };
    let mut rows: ::std::vec::Vec<::std::string::String> = conf_rows(s).iter().map(canonical).collect();
    rows.sort();
    rows
}

/// `value` as one spelling of the number or the time it spells; any other text as it is.
fn pbt_canonical(value: &str) -> ::std::string::String {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if let ::core::option::Option::Some((whole, part)) = digits.split_once('.') {
        if !whole.is_empty() && !part.is_empty() && whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
            return value.trim_end_matches('0').trim_end_matches('.').to_string();
        }
    }
    pbt_instant(value).unwrap_or_else(|| value.to_string())
}

/// The instant an ISO 8601 date and time with an offset spells, as minutes since 1970 and seconds.
fn pbt_instant(value: &str) -> ::core::option::Option<::std::string::String> {
    let number = |from: usize, to: usize| value.get(from..to).and_then(|t| t.parse::<i64>().ok());
    if value.get(10..11) != ::core::option::Option::Some("T") {
        return ::core::option::Option::None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute) = (number(11, 13)?, number(14, 16)?);
    let rest = value.get(16..)?;
    let zone = rest.find(['Z', '+', '-'])?;
    let seconds = rest[..zone].trim_start_matches(':');
    let seconds = if seconds.contains('.') { seconds.trim_end_matches('0').trim_end_matches('.') } else { seconds };
    let seconds = if seconds.is_empty() { "00" } else { seconds };
    let offset = match rest[zone..].split_once(':') {
        ::core::option::Option::Some((hours, minutes)) => {
            let sign = if hours.starts_with('-') { -1 } else { 1 };
            sign * (hours.get(1..)?.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
        }
        ::core::option::Option::None => 0,
    };
    // The days since 1970 of a civil date, with the year starting in March.
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + day - 719_469;
    ::core::option::Option::Some(format!("{}m{seconds}", days * 1440 + hour * 60 + minute - offset))
}

/// What the generated cases made the service do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PbtCoverage {
    /// The use cases' actions that ran in some case, and those that never did.
    pub ran: ::std::vec::Vec<::std::string::String>,
    pub never: ::std::vec::Vec<::std::string::String>,
    /// The calls refused, and the late commits refused.
    pub refusals: usize,
    pub interleavings: usize,
}

impl ::core::fmt::Display for PbtCoverage {
    /// `88 of 90 actions run, 512 refusals, 40 interleavings; never run: A, B`.
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        write!(f, "{} of {} actions run, {} refusals, {} interleavings", self.ran.len(), self.ran.len() + self.never.len(), self.refusals, self.interleavings)?;
        if !self.never.is_empty() {
            write!(f, "; never run: {}", self.never.join(", "))?;
        }
        ::core::result::Result::Ok(())
    }
}

/// Runs one case on a port of `new_port`: `conform` holds each answer and each state to the
/// model's, on the columns the model tracks; then the rows the service ends with must hold the
/// model's value in every column, as each value comes from a call or a row of the case. The
/// second part is left out for a service that leaves a call unimplemented.
fn pbt_check<P: ConformancePort>(new_port: &impl Fn() -> P, g: &PbtGen, start: &PbtSeed, steps: &[PbtStep], coverage: &mut PbtCoverage) -> ::core::result::Result<(), ::std::string::String> {
    let (text, rows) = pbt_case(g, start, steps);
    let last = ::std::sync::Arc::new(::std::sync::Mutex::new(::core::option::Option::None));
    let r = conform(|| PbtWatched { port: new_port(), last: last.clone() }, &text)?;
    for line in text.lines().filter(|l| l.starts_with("C ")) {
        let action = line.split(' ').nth(2).unwrap_or("");
        if !coverage.ran.iter().any(|a| a == action) {
            coverage.ran.push(action.to_string());
        }
    }
    coverage.refusals += r.refusals;
    coverage.interleavings += r.interleavings;
    let held = last.lock().unwrap_or_else(::std::sync::PoisonError::into_inner).take();
    let (::core::option::Option::Some(held), true) = (held, r.unimplemented.is_empty()) else {
        return ::core::result::Result::Ok(());
    };
    let got = pbt_rows(&held);
    let mut diff = ::std::string::String::new();
    for line in rows.iter().filter(|l| !got.contains(l)) {
        diff.push_str(&format!("\n  model only: {line}"));
    }
    for line in got.iter().filter(|l| !rows.contains(l)) {
        diff.push_str(&format!("\n  store only: {line}"));
    }
    if diff.is_empty() {
        ::core::result::Result::Ok(())
    } else {
        ::core::result::Result::Err(format!("at the end of the case, the rows differ from the model's in a column the traces do not compare:{diff}"))
    }
}

/// The cases: where each starts, and its steps, shrunk by proptest-state-machine (steps dropped
/// from the end, then each step and the start shrunk).
type PbtCases = ::proptest_state_machine::strategy::Sequential<PbtSeed, PbtStep, ::proptest::strategy::SBoxedStrategy<PbtSeed>, ::proptest::strategy::SBoxedStrategy<PbtStep>>;

fn pbt_strategy(g: &PbtGen, lines: ::std::vec::Vec<::std::string::String>, opts: &PbtOptions) -> PbtCases {
    let start = start_strategy(::std::sync::Arc::new(lines));
    let step = g.step_strategy(opts.weights);
    ::proptest_state_machine::strategy::Sequential::new(
        // At least one step: proptest-state-machine 0.9.0 cannot make a sequence of none.
        (1..=opts.max_steps.max(1)).into(),
        move || start.clone(),
        |_: &PbtSeed, _: &PbtStep| true,
        move |_: &PbtSeed| step.clone(),
        |s: PbtSeed, _: &PbtStep| s,
    )
}

/// proptest's generator at `seed`: the same seed makes the same cases.
fn pbt_rng(seed: u64) -> ::proptest::test_runner::TestRng {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&seed.to_le_bytes());
    ::proptest::test_runner::TestRng::from_seed(::proptest::test_runner::RngAlgorithm::ChaCha, &bytes)
}

/// `n` cases the property generates at `opts.seed` (else 0), each the model's answers as a
/// traces file, unshrunk: a sample of what `pbt` runs.
pub fn sample(traces_text: &str, opts: &PbtOptions, n: usize) -> ::std::vec::Vec<::std::string::String> {
    use ::proptest::strategy::ValueTree as _;
    let lines: ::std::vec::Vec<::std::string::String> = traces_text.lines().map(|l| l.to_string()).collect();
    let g = PbtGen::new(opts.slots);
    let strategy = pbt_strategy(&g, lines, opts);
    let mut runner = ::proptest::test_runner::TestRunner::new_with_rng(::proptest::test_runner::Config::default(), pbt_rng(opts.seed.unwrap_or(0)));
    (0..n)
        .map(|_| {
            let (start, steps, _) = ::proptest::strategy::Strategy::new_tree(&strategy, &mut runner)
                .unwrap_or_else(|why| panic!("rdra-ish pbt: {why}"))
                .current();
            traces(&g, &start, &steps)
        })
        .collect()
}

/// How `pbt` runs.
#[derive(Debug, Clone)]
pub struct PbtOptions {
    /// Generated cases. Default `RDRA_PBT_RUNS`, else 200.
    pub runs: ::core::option::Option<u32>,
    /// The seed: the same seed generates the same cases. Default `RDRA_PBT_SEED`, else the clock's.
    pub seed: ::core::option::Option<u64>,
    /// Steps per case at most, after the calls of the trace it starts on. Default 64.
    pub max_steps: usize,
    /// Rows per entity a call may name. Default 2.
    pub slots: usize,
    /// Weights of the kinds of step: call, enabled, refused, interleave. Default 3, 10, 3, 2.
    pub weights: (u32, u32, u32, u32),
    /// Skip the exhaustive traces through the service (the model still runs them).
    pub skip_traces: bool,
}

impl Default for PbtOptions {
    fn default() -> Self {
        Self { runs: ::core::option::Option::None, seed: ::core::option::Option::None, max_steps: 64, slots: 2, weights: (3, 10, 3, 2), skip_traces: false }
    }
}

/// What `pbt` checked, and the first difference.
#[derive(Debug, Clone)]
pub struct PbtReport {
    /// What the exhaustive traces checked of the service (of the model when skipped).
    pub traces: ConformanceReport,
    /// The generated cases run until the first failure, and the seeds they started at.
    pub runs: usize,
    pub seeds: usize,
    /// What the generated cases made the service do.
    pub coverage: PbtCoverage,
    /// The first difference, or `None`.
    pub failure: ::core::option::Option<::std::string::String>,
    /// The shrunk failing case as a traces file `conform` replays, or `None`.
    pub counterexample: ::core::option::Option<::std::string::String>,
    /// The shell command that replays the counterexample through the model (`codegen --replay`),
    /// which says whether the service or the generated core is wrong; `None` when no case failed.
    /// `pbt` also prints it on stderr.
    pub replay: ::core::option::Option<::std::string::String>,
    /// The cases run while shrinking.
    pub shrinks: usize,
    /// The seed of this run: rerun with it to generate the same cases.
    pub seed: u64,
}

/// The conformance run, then the property: the traces through the model (a self-check of the
/// oracle at the traces' bound) and through the service; then generated cases through the
/// service, each a traces file of the model's answers that `conform` checks, shrunk by
/// proptest-state-machine (steps dropped from the end, then each step and the start shrunk).
pub fn pbt<P: ConformancePort>(new_port: impl Fn() -> P, traces_text: &str, opts: &PbtOptions) -> PbtReport {
    let self_check = conform(|| pbt_port(ModelPort::default()), traces_text).unwrap_or_else(|why| panic!("rdra-ish pbt: the model fails the traces: {why}"));
    let lines: ::std::vec::Vec<::std::string::String> = traces_text.lines().map(|l| l.to_string()).collect();
    let all = seeds(&lines).len();
    let seed = opts.seed.or_else(|| ::std::env::var("RDRA_PBT_SEED").ok().and_then(|s| s.parse().ok())).unwrap_or_else(|| {
        ::std::time::SystemTime::now().duration_since(::std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs().wrapping_mul(1_000_000_000).wrapping_add(::core::convert::From::from(d.subsec_nanos())))
    });
    let exhaustive = if opts.skip_traces {
        self_check
    } else {
        match conform(|| new_port(), traces_text) {
            ::core::result::Result::Ok(r) => r,
            ::core::result::Result::Err(why) => {
                return PbtReport { traces: self_check, runs: 0, seeds: all, coverage: PbtCoverage::default(), failure: ::core::option::Option::Some(format!("traces: {why}")), counterexample: ::core::option::Option::None, replay: ::core::option::Option::None, shrinks: 0, seed };
            }
        }
    };
    let g = ::std::sync::Arc::new(PbtGen::new(opts.slots));
    let strategy = pbt_strategy(&g, lines, opts);
    let runs = opts.runs.or_else(|| ::std::env::var("RDRA_PBT_RUNS").ok().and_then(|s| s.parse().ok())).unwrap_or(200);
    let config = ::proptest::test_runner::Config { cases: runs, failure_persistence: ::core::option::Option::None, ..::proptest::test_runner::Config::default() };
    let mut runner = ::proptest::test_runner::TestRunner::new_with_rng(config, pbt_rng(seed));
    let made = ::std::cell::Cell::new(0usize);
    let first = ::std::cell::Cell::new(::core::option::Option::<usize>::None);
    let gen = g.clone();
    let covered = ::std::cell::RefCell::new(PbtCoverage::default());
    let out = runner.run(&strategy, |(start, steps, seen)| {
        made.set(made.get() + 1);
        // The case runs every step before `conform` compares: all of them are seen.
        if let ::core::option::Option::Some(seen) = &seen {
            seen.store(steps.len(), ::std::sync::atomic::Ordering::SeqCst);
        }
        match pbt_check(&new_port, &gen, &start, &steps, &mut covered.borrow_mut()) {
            ::core::result::Result::Ok(()) => ::core::result::Result::Ok(()),
            ::core::result::Result::Err(why) => {
                if first.get().is_none() {
                    first.set(::core::option::Option::Some(made.get()));
                }
                ::core::result::Result::Err(::proptest::test_runner::TestCaseError::fail(why))
            }
        }
    });
    let mut coverage = covered.into_inner();
    let (ran, never): (::std::vec::Vec<&str>, ::std::vec::Vec<&str>) = g.actions.iter().map(|a| a.name).partition(|a| coverage.ran.iter().any(|r| r == a));
    coverage.ran = pbt_values(&ran);
    coverage.never = pbt_values(&never);
    let runs_made = first.get().unwrap_or(made.get());
    let shrinks = made.get() - runs_made;
    match out {
        ::core::result::Result::Ok(()) => PbtReport { traces: exhaustive, runs: runs_made, seeds: all, coverage, failure: ::core::option::Option::None, counterexample: ::core::option::Option::None, replay: ::core::option::Option::None, shrinks: 0, seed },
        ::core::result::Result::Err(::proptest::test_runner::TestError::Fail(why, (start, steps, _))) => {
            let counterexample = traces(&g, &start, &steps);
            let replay = format!("{PBT_REPLAY} <<'RDRA_CASE'\n{counterexample}RDRA_CASE");
            let failure = why.message().to_string();
            eprintln!("rdra-ish pbt: a generated case fails (seed {seed}): {failure}\nTo see whether the service or the generated core is wrong, replay it through the model:\n{replay}");
            PbtReport { traces: exhaustive, runs: runs_made, seeds: all, coverage, failure: ::core::option::Option::Some(failure), counterexample: ::core::option::Option::Some(counterexample), replay: ::core::option::Option::Some(replay), shrinks, seed }
        }
        ::core::result::Result::Err(::proptest::test_runner::TestError::Abort(why)) => {
            panic!("rdra-ish pbt: proptest stopped the run: {why}");
        }
    }
}
"##;
