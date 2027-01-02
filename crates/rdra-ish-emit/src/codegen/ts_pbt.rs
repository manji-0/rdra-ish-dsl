//! `codegen --lang ts --conformance <TRACES> --pbt <FILE>` (experimental,
//! docs/design/pbt-conformance.md): a model-based property test of the conformance port for
//! fast-check, in a file of its own beside the domain module, which it imports and does not
//! change. The model is the generated core over an in-memory store (`ModelPort`); each generated
//! case is written as a traces file, the model's answer at every step, and the domain module's
//! own `conform` holds the service to it. The core needs no test library; only this file
//! imports `fast-check`.

use rdra_ish_core::lifecycle::Bounds;

use super::conformance::{absent_number, is_numbered, TRACES_FORMAT};
use super::ir::{
    Assigned, DomainModel, Field, FieldType, InputType, Limit, MarkDecl, OutKind, PortArg,
    PortDecl, PortEntity, PortInput, PortMethod, RowIds, Scalar, Spelling, Track, SENSITIVE,
};
use super::{conformance, function_name, string_literal, writes, Lang};

/// The property test of `domain`'s port, importing the domain module as `module` (a specifier
/// relative to the test file, such as `./domain.ts`).
pub struct Pbt {
    pub text: String,
    /// The actions the test leaves out, one line each with why: the model port rejects them
    /// with `Unimplemented`, so the traces stop there, and no generated case calls them.
    pub left_out: Vec<String>,
}

/// The property test of `domain`'s port, importing the domain module as `module`; or why no
/// action is covered. `replay` is the command that replays a counterexample read on stdin
/// (`rdra-ish codegen <MODEL> --replay -`), which the test prints when a case fails.
pub fn generate(domain: &DomainModel, module: &str, replay: &str) -> Result<Pbt, Vec<String>> {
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
    out.push_str(
        "// `conform` holds the service to it. See docs/design/pbt-conformance.md. Do not edit.\n",
    );
    for (a, r) in &left_out {
        out.push_str(&format!("// Left out: {a}: {r}.\n"));
    }
    out.push_str("import * as fc from \"fast-check\";\n");
    out.push_str(&format!(
        "import * as d from {};\n\n",
        string_literal(module)
    ));
    out.push_str(&format!(
        "const FORMAT = {};\n\n/** The command that replays a counterexample on stdin through the model, to tell a wrong service from a wrong core. */\nconst REPLAY = {};\n\n",
        string_literal(TRACES_FORMAT),
        string_literal(replay)
    ));
    out.push_str(PRELUDE);
    print_ids(domain, port, &mut out);
    let mut model = String::new();
    print_model(domain, port, &skip, &mut model);
    print_actions(domain, port, &skip, &mut model);
    // Each helper only where something reads it, for `noUnusedLocals`.
    if model.contains("$notFound(") {
        out.push_str(NOT_FOUND);
    }
    let ids = model.contains("$id(");
    if ids || model.contains("$slots(") {
        out.push_str(SLOTS);
    }
    if ids {
        out.push_str(&format!(
            "/** An id no row has: past every entity's band. */\nconst ABSENT = {};\n\n",
            absent_number(port)
        ));
        out.push_str(ID_LIST);
    }
    out.push_str(&model);
    print_abstract(domain, port, &mut out);
    out.push_str(&RUNTIME.replace("@DAY", &domain.calendar.day_width().to_string()));
    Ok(Pbt {
        text: out,
        left_out: left_out
            .into_iter()
            .map(|(a, r)| format!("{a}: {r}"))
            .collect(),
    })
}

/// What `check --code=run --pbt` runs, appended to the test `[code.ts] pbt` names: the
/// property over a fresh service per case, made by `new` (an expression over `service`, the
/// module `service` names, and `domain`, the domain module, as in the probe), and the traces
/// at `traces` (relative to the directory the run runs in), or the file `RDRA_ISH_TRACES`
/// names. The traces are not run through the service again: the probe's run did that. It
/// prints `rdra-ish pbt: ok <runs> cases at <slots> rows per entity, ... (seed <seed>)` when
/// every case passes; `pbt` prints a failing case itself, and the exit code is then 1. The
/// number of cases and the seed are `RDRA_PBT_RUNS` and `RDRA_PBT_SEED`.
pub fn runner(service: &str, new: &str, traces: &str) -> String {
    format!(
        r#"
// ── The run of `rdra-ish check --code=run --pbt` ──

import * as service from {service};
{domain}
const $lines: string[] = [];
for await (const line of process.getBuiltinModule("node:readline").createInterface({{ input: process.getBuiltinModule("node:fs").createReadStream(process.env[{env}] || {traces}), crlfDelay: Infinity }})) {{
  $lines.push(line);
}}
const $runSlots = 2;
const $runSteps = 64;
const $report = await pbt((): d.ConformancePort => {new}, $lines, {{ skipTraces: true, slots: $runSlots, maxSteps: $runSteps }});
if ($report.failure === null) {{
  console?.log(`rdra-ish pbt: ok ${{$report.runs}} cases at ${{$runSlots}} rows per entity, up to ${{$runSteps}} steps after the trace calls each starts with; ${{$covered($report.coverage)}} (seed ${{$report.seed}})`);
}} else {{
  process.exitCode = 1;
}}
"#,
        service = string_literal(service),
        // `new` may name the domain module as the probe does; only then, for `noUnusedLocals`.
        domain = if new.contains("domain") {
            "\nconst domain = d;"
        } else {
            ""
        },
        env = string_literal(conformance::TRACES_ENV),
        traces = string_literal(traces),
    )
}

/// The values a column of a key over several takes in generated calls.
pub(super) enum PartValues {
    /// The numbers of the slots, each spelled by the type of the column: the ids of an entity's
    /// rows, or, for a column the model does not track, the value the traces give a row's slot.
    Slots(Band),
    /// Every value of the column, as the traces spell them.
    Values(Vec<String>),
}

/// The values of each column of the key `id_ty`; `None` for the id of a one-column key whose ids
/// are the numbers of its rows.
pub(super) fn key_parts(
    domain: &DomainModel,
    port: &PortDecl,
    id_ty: &str,
) -> Option<Vec<PartValues>> {
    let (k, _) = entity_of(domain, port, id_ty);
    let ids = port.entities[k].ids;
    let Some(parts) = domain.id_parts(id_ty) else {
        if matches!(ids, RowIds::Tracked(..)) {
            // Every time a state holds: the rows and the calls name the same ones.
            let ty = FieldType::Id(id_ty.to_string());
            let times = (0..=Bounds::STATES.int_max)
                .map(|n| conformance::mark_text(domain, &ty, i64::from(n)));
            return Some(vec![PartValues::Values(times.collect())]);
        }
        return (!matches!(ids.spelling(), Spelling::Digits { .. }))
            .then(|| vec![PartValues::Slots(Band::of(ids))]);
    };
    Some(
        parts
            .iter()
            .map(|f| part_values(domain, port, k, f))
            .collect(),
    )
}

/// The values of `field`, a column of the key over several of the port's entity `k`: what the
/// traces write there (`Cx::key_part`), so that a call names the rows the seeds hold.
fn part_values(domain: &DomainModel, port: &PortDecl, k: usize, field: &Field) -> PartValues {
    let tracked = port.entities[k]
        .tracked
        .iter()
        .any(|(c, _)| c.wire == field.wire);
    match &field.ty {
        FieldType::Id(name) => PartValues::Slots(band(domain, port, name)),
        _ if !tracked && is_numbered(field) => {
            PartValues::Slots(Band::of(port.entities[k].ids_in(&field.wire)))
        }
        ty => PartValues::Values(scalar_values(domain, ty, &field.limit)),
    }
}

/// An id no row has under a key whose columns take `parts`: a number no row has in each column
/// that takes one, or `None` where none does.
pub(super) fn absent_key(port: &PortDecl, parts: &[PartValues]) -> Option<String> {
    if !parts.iter().any(|p| matches!(p, PartValues::Slots(..))) {
        return None;
    }
    let texts: Vec<String> = parts
        .iter()
        .map(|p| match p {
            PartValues::Slots(band) => band.spelling.absent(absent_number(port)),
            PartValues::Values(values) => values.first().cloned().unwrap_or_default(),
        })
        .collect();
    Some(texts.join(","))
}

/// The ids of an entity's rows, or the values of a column of a key: the number before the first
/// one's, the digits of each, and what follows them; `spelling` says what is made of the digits.
pub(super) struct Band {
    pub before: i64,
    pub width: usize,
    pub suffix: &'static str,
    pub spelling: Spelling,
}

impl Band {
    fn of(ids: RowIds) -> Self {
        let spelling = ids.spelling();
        let (width, suffix) = match spelling {
            Spelling::Digits { width, suffix } => (width, suffix),
            _ => (1, ""),
        };
        Band {
            before: ids.first() - 1 + spelling.offset(),
            width,
            suffix,
            spelling,
        }
    }
}

/// The ids of the rows of the entity whose id type is `id_ty`.
pub(super) fn band(domain: &DomainModel, port: &PortDecl, id_ty: &str) -> Band {
    Band::of(port.entities[entity_of(domain, port, id_ty).0].ids)
}

/// The values of the input `input` of `action` that gives a column of a created row's key over
/// several columns: the values the calls name the row by. `None` for any other input.
pub(super) fn key_input(
    domain: &DomainModel,
    port: &PortDecl,
    action: &str,
    input: &str,
) -> Option<PartValues> {
    for f in domain.fns.iter().filter(|f| f.action == action) {
        let Some(i) = f.inputs.iter().position(|x| x.name == input) else {
            continue;
        };
        for o in &f.outputs {
            let OutKind::Row { ty, fields, .. } = &o.kind else {
                continue;
            };
            let written = fields
                .iter()
                .find(|(_, a)| matches!(a, Assigned::Input { input: k, .. } if *k == i));
            let entity = (port.entities.iter()).position(|e| is_type_of(domain, e, ty));
            if let (Some((field, _)), Some(k)) = (written, entity) {
                let key = &port.entities[k].key;
                if key.column().is_none() && key.has(&field.wire) {
                    return Some(part_values(domain, port, k, field));
                }
            }
        }
    }
    None
}

/// Whether `ty`, the type of a row a function outputs, is one of the entity `e`: a state of
/// it, its record, or its row.
pub(super) fn is_type_of(domain: &DomainModel, e: &PortEntity, ty: &str) -> bool {
    e.ty == ty
        || (domain.record_with_row(&e.entity)).is_some_and(|r| r.name == ty)
        || (domain.sums.iter())
            .filter(|s| s.entity == e.entity)
            .any(|s| s.variants.iter().any(|v| v.name == ty))
}

/// The entities of `port` whose key is over several columns, or a time the model compares.
pub(super) fn composite_entities(port: &PortDecl) -> Vec<&str> {
    (port.entities.iter())
        .filter(|e| e.key.column().is_none() || matches!(e.ids, RowIds::Tracked(..)))
        .map(|e| e.entity.as_str())
        .collect()
}

/// The actions the model port cannot run, with why: a list of related rows of a type no
/// entity of the port stores, or a run mark of a type the model does not declare. Neither
/// happens on a model `codegen` prints; the check keeps a wrong load out of the oracle.
pub(super) fn unsupported(domain: &DomainModel, port: &PortDecl) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for m in &port.methods {
        let fns: Vec<_> = domain.fns.iter().filter(|f| f.action == m.action).collect();
        let lists = fns
            .iter()
            .flat_map(|f| &f.inputs)
            .filter_map(|i| match &i.ty {
                InputType::Rows(ty) => Some(ty),
                InputType::Value(_) => None,
            });
        if let Some(ty) = lists.into_iter().find(|ty| list_entity(port, ty).is_none()) {
            out.push((
                m.action.clone(),
                format!("its function takes a list of {ty}, which no entity of the port stores"),
            ));
        } else if let Some(mk) = fns
            .iter()
            .flat_map(|f| &f.marks_in)
            .find(|mk| mark_decl(domain, &mk.ty).is_none())
        {
            out.push((
                m.action.clone(),
                format!(
                    "it takes a run mark of type {}, which the model does not declare",
                    mk.ty
                ),
            ));
        }
    }
    out
}

/// The port entity whose rows a list input of type `ty` holds: the quantifier it feeds ranges
/// over every present row of that entity (`Rows::over`), which the function filters by key.
pub(super) fn list_entity<'a>(port: &'a PortDecl, ty: &str) -> Option<&'a PortEntity> {
    port.entities
        .iter()
        .find(|e| e.ty == ty || e.entity == ty.trim_end_matches("Row"))
}

/// The run mark type named `ty`.
pub(super) fn mark_decl<'a>(domain: &'a DomainModel, ty: &str) -> Option<&'a MarkDecl> {
    domain.marks.iter().find(|m| m.name == ty)
}

/// The entity whose id type is `id_ty`, and its index among the port's entities.
pub(super) fn entity_of<'a>(
    domain: &'a DomainModel,
    port: &PortDecl,
    id_ty: &str,
) -> (usize, &'a str) {
    let entity = domain
        .ids
        .iter()
        .find(|i| i.name == id_ty)
        .map_or("", |i| i.entity.as_str());
    let k = port
        .entities
        .iter()
        .position(|e| e.entity == entity)
        .unwrap_or(0);
    (k, entity)
}

/// The entity whose row `action` creates with the input `input` (of id type `id_ty`) as its
/// id, or `None` for an id input that names a row another way. The same test as the replay's:
/// a function of the action writes the input to the id column of a row it outputs. `None` too
/// for an entity whose key is over several columns: its rows are not numbered.
pub(super) fn created_entity<'a>(
    domain: &DomainModel,
    port: &'a PortDecl,
    action: &str,
    input: &str,
    id_ty: &str,
) -> Option<&'a str> {
    let (k, entity) = entity_of(domain, port, id_ty);
    let e = port.entities.get(k).filter(|e| e.entity == entity)?;
    let id = e.key.column()?;
    domain
        .fns
        .iter()
        .filter(|f| f.action == action)
        .any(|f| {
            f.inputs
                .iter()
                .position(|x| x.name == input)
                .is_some_and(|i| {
                    f.outputs.iter().any(|o| {
                        matches!(&o.kind, OutKind::Row { fields, .. }
                        if fields.iter().any(|(t, a)| t.wire == id.wire
                            && matches!(a, Assigned::Input { input: k, .. } if *k == i)))
                    })
                })
        })
        .then_some(e.entity.as_str())
}

/// A value type of the domain module, as this file names it.
fn ts_type(input: &PortInput) -> String {
    let base = match &input.ty {
        FieldType::Scalar(Scalar::Int) => "number".to_string(),
        FieldType::Scalar(Scalar::Bool) => "boolean".to_string(),
        FieldType::Scalar(Scalar::String) => "string".to_string(),
        FieldType::Scalar(s) => format!("d.{}", s.name()),
        FieldType::Enum(name) | FieldType::Id(name) => format!("d.{name}"),
    };
    let base = if input.wrapped {
        format!("d.{}", super::ts::wrapped_type(base, true))
    } else {
        base
    };
    super::ts::or_null(base, input.nullable)
}

/// `$COMPOSITE` and `$idText`: the entities whose key is over several columns, and the text of a
/// row's id.
fn print_ids(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    let names: Vec<String> = composite_entities(port)
        .into_iter()
        .map(string_literal)
        .collect();
    out.push_str(&format!(
        "/** The entities whose primary key is over several columns. Such a key names a fact, which may hold again after its row is deleted. */\nconst $COMPOSITE: readonly string[] = [{}];\n\n",
        names.join(", ")
    ));
    out.push_str("/** The id of a row of `entity`, as the traces spell it: a key over several columns is its columns, joined by `,`. */\n");
    if port.entities.iter().all(|e| e.key.column().is_some()) {
        out.push_str(
            "function $idText(_entity: string, id: unknown): string {\n  return globalThis.String(id);\n}\n\n",
        );
        return;
    }
    out.push_str("function $idText(entity: string, id: unknown): string {\n  switch (entity) {\n");
    for e in port.entities.iter().filter(|e| e.key.column().is_none()) {
        if let Some(parts) = domain.id_parts(&e.key.ty) {
            let checks: Vec<String> = parts
                .iter()
                .map(|f| format!("{} in id", string_literal(&f.wire)))
                .collect();
            let fields: Vec<String> = parts
                .iter()
                .map(|f| format!("${{globalThis.String(id[{}])}}", string_literal(&f.wire)))
                .collect();
            out.push_str(&format!(
                "    case {}:\n      if (typeof id === \"object\" && id !== null && {}) {{\n        return `{}`;\n      }}\n      return globalThis.String(id);\n",
                string_literal(&e.entity),
                checks.join(" && "),
                fields.join(","),
            ));
        }
    }
    out.push_str("    default:\n      return globalThis.String(id);\n  }\n}\n\n");
}

/// `ModelPort`: every member of the port over an in-memory store, each call the core's.
fn print_model(
    domain: &DomainModel,
    port: &PortDecl,
    skip: &dyn Fn(&PortMethod) -> bool,
    out: &mut String,
) {
    let access = super::adapter::ts::access;
    out.push_str("/** The model: the generated core over an in-memory store, a reference implementation of the port. */\n");
    out.push_str("export class ModelPort implements d.ConformancePort {\n");
    let table_types: Vec<String> = port
        .entities
        .iter()
        .map(|e| {
            format!(
                "readonly {}: Map<string, d.{}>",
                super::ts::property(&e.entity),
                e.ty
            )
        })
        .collect();
    let table_inits: Vec<String> = port
        .entities
        .iter()
        .map(|e| format!("{}: new Map()", super::ts::property(&e.entity)))
        .collect();
    out.push_str(&format!(
        "  /** The rows by entity and id, the id as the traces spell it. */\n  private t: {{ {} }} = {{ {} }};\n",
        table_types.join("; "),
        table_inits.join(", ")
    ));
    if !port.events.is_empty() {
        let ev_types: Vec<String> = port
            .events
            .iter()
            .map(|e| format!("readonly {}: d.{}[]", super::ts::property(&e.ty), e.ty))
            .collect();
        let ev_inits: Vec<String> = port
            .events
            .iter()
            .map(|e| format!("{}: []", super::ts::property(&e.ty)))
            .collect();
        out.push_str(&format!(
            "  private ev: {{ {} }} = {{ {} }};\n",
            ev_types.join("; "),
            ev_inits.join(", ")
        ));
    }
    // Run marks, by use case, entity and row id: the step of the run that last wrote the row.
    if !port.runs.is_empty() {
        let run_types: Vec<String> = port
            .runs
            .iter()
            .map(|r| {
                format!(
                    "readonly {}: Map<string, d.{}>",
                    super::ts::property(&r.field),
                    r.name
                )
            })
            .collect();
        let run_inits: Vec<String> = port
            .runs
            .iter()
            .map(|r| format!("{}: new Map()", super::ts::property(&r.field)))
            .collect();
        out.push_str(&format!(
            "  private runs: {{ {} }} = {{ {} }};\n",
            run_types.join("; "),
            run_inits.join(", ")
        ));
    }
    out.push('\n');

    // seed and snapshot.
    out.push_str("  readonly seed = async (s: d.StoreSnapshot): Promise<void> => {\n    this.gone = new Set();\n    this.t = {\n");
    for e in &port.entities {
        // A row holds the columns of its id, so it is one over several columns.
        let id = e.key.column().map_or_else(
            || "r".to_string(),
            |f| format!("r.{}", super::ts::property(&f.wire)),
        );
        out.push_str(&format!(
            "      {}: new Map(s.{}.map((r) => [$idText({}, {id}), r])),\n",
            super::ts::property(&e.entity),
            super::ts::property(&e.field),
            string_literal(&e.entity),
        ));
    }
    out.push_str("    };\n");
    if !port.events.is_empty() {
        out.push_str("    this.ev = {\n");
        for e in &port.events {
            out.push_str(&format!(
                "      {}: [...s.{}],\n",
                super::ts::property(&e.ty),
                super::ts::property(&e.field)
            ));
        }
        out.push_str("    };\n");
    }
    if !port.runs.is_empty() {
        out.push_str("    this.runs = {\n");
        for r in &port.runs {
            out.push_str(&format!(
                "      {f}: new Map(s.{f}.map((m) => [$idText({e}, m.id), m])),\n",
                f = super::ts::property(&r.field),
                e = string_literal(&r.entity),
            ));
        }
        out.push_str("    };\n");
    }
    out.push_str("  };\n\n");
    out.push_str("  readonly snapshot = async (): Promise<d.StoreSnapshot> => ({\n");
    for e in &port.entities {
        out.push_str(&format!(
            "    {}: [...{}.values()],\n",
            super::ts::property(&e.field),
            access("this.t", &e.entity),
        ));
    }
    for e in &port.events {
        out.push_str(&format!(
            "    {}: [...{}],\n",
            super::ts::property(&e.field),
            access("this.ev", &e.ty),
        ));
    }
    for r in &port.runs {
        out.push_str(&format!(
            "    {f}: [...{}.values()],\n",
            access("this.runs", &r.field),
            f = super::ts::property(&r.field),
        ));
    }
    out.push_str("  });\n\n");

    // tableOf: look up a table by entity name for `has`, `unused`, and `commit`'s expected-row check.
    out.push_str("  private tableOf(entity: string): ReadonlyMap<string, object> | undefined {\n    switch (entity) {\n");
    for e in &port.entities {
        out.push_str(&format!(
            "      case {}:\n        return {};\n",
            string_literal(&e.entity),
            access("this.t", &e.entity),
        ));
    }
    out.push_str("      default:\n        return undefined;\n    }\n  }\n\n");

    // applyRow: apply a typed RowWrite without erasing its row type.
    let row_write = writes::name(domain, "RowWrite");
    out.push_str(&format!(
        "  private applyRow(r: d.{row_write}): void {{\n    switch (r.entity) {{\n"
    ));
    for e in &port.entities {
        let table = access("this.t", &e.entity);
        out.push_str(&format!(
            "      case {}:\n        if (r.kind === \"put\") {{\n          {table}.set($idText(r.entity, r.id), r.row);\n        }} else {{\n          const k = $idText(r.entity, r.id);\n          {table}.delete(k);\n          if (!$COMPOSITE.includes(r.entity)) {{\n            this.gone.add(`${{r.entity}} ${{k}}`);\n          }}\n        }}\n        break;\n",
            string_literal(&e.entity),
        ));
    }
    out.push_str("      default:\n        break;\n    }\n  }\n\n");

    if !port.events.is_empty() {
        let raised = writes::name(domain, "RaisedEvent");
        out.push_str(&format!(
            "  private recordEvent(e: d.{raised}): void {{\n    switch (e.kind) {{\n"
        ));
        for e in &port.events {
            out.push_str(&format!(
                "      case {}:\n        {}.push(e);\n        break;\n",
                string_literal(&e.ty),
                access("this.ev", &e.ty),
            ));
        }
        out.push_str("      default:\n        break;\n    }\n  }\n\n");
    }

    let mut store = commit_types(domain, MODEL_STORE);
    if !port.runs.is_empty() {
        store = store
            .replace(
                "    });\n    if (!holds) {",
                "    }) && this.marksHold(w.marks);\n    if (!holds) {",
            )
            .replace(
                "    // @MARKS",
                "    for (const m of w.marks) {\n      this.applyMark(m);\n    }",
            );
    } else {
        store = store.replace("    // @MARKS\n", "");
    }
    if !port.events.is_empty() {
        store = store.replace(
            "    // @EVENTS",
            "    for (const e of w.events) {\n      this.recordEvent(e);\n    }",
        );
    } else {
        store = store.replace("    // @EVENTS\n", "");
    }
    out.push_str(&store);

    if !port.runs.is_empty() {
        let run_mark = writes::name(domain, "RunMark");
        let mark_write = writes::name(domain, "MarkWrite");
        out.push_str(&format!(
            "  private markStep(m: d.{run_mark}): number | null {{\n"
        ));
        for r in &port.runs {
            out.push_str(&format!(
                "    if (m.usecase === {} && m.entity === {}) {{\n      return {}.get($idText({}, m.id))?.step ?? null;\n    }}\n",
                string_literal(&r.usecase),
                string_literal(&r.entity),
                access("this.runs", &r.field),
                string_literal(&r.entity),
            ));
        }
        out.push_str("    return null;\n  }\n\n");
        out.push_str(&format!(
            "  private applyMark(m: d.{mark_write}): void {{\n    const mark = m.mark;\n"
        ));
        for r in &port.runs {
            let map = access("this.runs", &r.field);
            out.push_str(&format!(
                "    if (mark.usecase === {} && mark.entity === {}) {{\n      const key = $idText({}, mark.id);\n      if (m.kind === \"put\") {{\n        {map}.set(key, {{ id: mark.id, step: mark.step }});\n      }} else {{\n        {map}.delete(key);\n      }}\n      return;\n    }}\n",
                string_literal(&r.usecase),
                string_literal(&r.entity),
                string_literal(&r.entity),
            ));
        }
        out.push_str("  }\n\n");
        out.push_str(&format!(
            "  /** Whether each row's mark is where the write needs it. */\n  private marksHold(ms: readonly d.{mark_write}[]): boolean {{\n    return ms.every((m) => this.markStep(m.mark) === m.from);\n  }}\n\n"
        ));
    }

    let needs_any_refusal = port.methods.iter().any(|m| {
        !skip(m)
            && (m.event.is_some()
                || !m.marks.is_empty()
                || domain.fns.iter().any(|f| {
                    f.action == m.action && (!f.marks_out.is_empty() || !f.marks_in.is_empty())
                }))
    });
    if needs_any_refusal {
        out.push_str("  /** A refusal the model makes for a run mark or a missing raise, which its functions do not give: the traces take any kind (`X -`). */\n  private anyRefusal(usecase: string): d.Result<never, d.NotEnabled> {\n    this.lastKind = \"-\";\n    return { ok: false, error: { kind: \"NotEnabled\", usecase } };\n  }\n\n");
    }

    for (k, m) in port.methods.iter().enumerate() {
        if skip(m) {
            for name in super::ts_port::method_names(m) {
                out.push_str(&format!(
                    "  readonly {name} = (..._args: unknown[]): Promise<never> => Promise.reject(new d.Unimplemented({}));\n",
                    string_literal(&name)
                ));
            }
            out.push('\n');
            continue;
        }
        print_method(domain, port, k, m, out);
    }
    for c in &port.contracts {
        for e in &c.entries {
            let name = super::ts_port::entry_name(&e.name);
            out.push_str(&format!(
                "  {name} = (..._args: unknown[]): Promise<never> => Promise.reject(new d.Unimplemented({}));\n\n",
                string_literal(&name)
            ));
        }
    }
    out.push_str("}\n\n");
}

/// One port method of `ModelPort`: load the rows by id, run the core, commit its writes.
fn print_method(domain: &DomainModel, port: &PortDecl, k: usize, m: &PortMethod, out: &mut String) {
    let access = super::adapter::ts::access;
    let [prepare, commit] = super::ts_port::method_names(m);
    let contract = port.contracts.iter().find(|c| c.methods.contains(&k));
    let caller = contract.and_then(|c| c.caller.as_ref());
    // The arguments the method takes, `(name, type)`, and the values it gives the core.
    let mut params: Vec<(String, String)> = Vec::new();
    let mut args: Vec<String> = Vec::new();
    let mut body = String::new();
    let fns: Vec<_> = domain.fns.iter().filter(|f| f.action == m.action).collect();
    let error = contract.map_or_else(
        || {
            let fallback = format!("d.{}Error", m.name);
            fns.first()
                .and_then(|f| domain.errors.iter().find(|e| e.usecase == f.usecase))
                .map_or(fallback, |e| format!("d.{}", e.name))
        },
        |c| format!("d.{}", c.error),
    );
    // The raise last, after the core, in the order of the model's functions, which do not read
    // it: a call the core refuses has the core's kind, and one it runs without its raise is a
    // refusal of the model the functions do not give, with any kind (`-`), as the traces write
    // it.
    let mut event_param = None;
    let mut raise_check = None;
    if let Some(ev) = &m.event {
        let name = super::ts::local(&ev.name);
        event_param = Some((name.clone(), format!("d.{}", ev.ty)));
        let checks: Vec<String> = port
            .events
            .iter()
            .find(|p| p.ty == ev.ty)
            .map(|p| {
                p.ids
                    .iter()
                    .filter(|(_, tracked)| *tracked)
                    .map(|(f, _)| {
                        format!(
                            "$idText({e}, {}) === $idText({e}, {})",
                            access("x", &f.name),
                            access(&name, &f.name),
                            e = string_literal(&f.entity),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let list = access("this.ev", &ev.ty);
        raise_check = Some(if checks.is_empty() {
            format!("{list}.length === 0")
        } else {
            format!("!{list}.some((x) => {})", checks.join(" && "))
        });
    }
    // A later step of a split use case: each mark it continues must be held at the step before.
    // Checked last, as the raise: the functions take the mark and do not read the store, so a
    // call they refuse has their kind, and one they run without its mark has any kind (`-`), as
    // the traces write it.
    let mut mark_checks: Vec<String> = Vec::new();
    let dispatched = domain
        .dispatchers
        .iter()
        .find(|x| x.name == format!("Run{}", m.name));
    let mark_types: Vec<String> = match dispatched {
        Some(x) => x.marks.iter().map(|(_, ty)| ty.clone()).collect(),
        None => fns
            .first()
            .map(|f| f.marks_in.iter().map(|mk| mk.ty.clone()).collect())
            .unwrap_or_default(),
    };
    let mut mark_params: Vec<(String, String)> = Vec::new();
    let mut mark_args: Vec<String> = Vec::new();
    for (a, ty) in m.marks.iter().zip(&mark_types) {
        let Some(decl) = mark_decl(domain, ty) else {
            continue;
        };
        let name = super::ts::local(&a.name);
        mark_params.push((name.clone(), format!("d.{}", a.ty)));
        if let Some(run) = port
            .runs
            .iter()
            .find(|r| r.usecase == decl.usecase && r.entity == decl.entity)
        {
            mark_checks.push(format!(
                "{}.get($idText({}, {name}))?.step !== {}",
                access("this.runs", &run.field),
                string_literal(&decl.entity),
                decl.step
            ));
        }
        mark_args.push(format!(
            "{{ usecase: {}, step: {}, id: {name} }}",
            string_literal(&decl.usecase),
            decl.step
        ));
    }
    for (i, a) in m.rows.iter().enumerate() {
        let (_, entity) = entity_of(domain, port, &a.ty);
        let name = match &a.named_by {
            Some(by) => {
                let at = format!("$r{}.{}", by.row, super::ts::property(&by.field.wire));
                if by.field.nullable {
                    body.push_str(&format!(
                        "    if ({at} === null) return {{ ok: false, error: {{ kind: \"NotEnabled\", usecase: {} }} }};\n",
                        string_literal(&m.usecase)
                    ));
                }
                at
            }
            None => {
                let name = super::ts::local(&a.name);
                params.push((name.clone(), format!("d.{}", a.ty)));
                name
            }
        };
        body.push_str(&format!(
            "    const $r{i} = {}.get($idText({e}, {name}));\n    if ($r{i} === undefined) return $notFound({u}, {e}, {name});\n",
            access("this.t", entity),
            e = string_literal(entity),
            u = string_literal(&m.usecase)
        ));
        // The type the dispatcher (or the one function) takes the row as: the state sum, a
        // state of it, the flat row, or a record.
        let ty = domain
            .dispatchers
            .iter()
            .find(|x| x.name == format!("Run{}", m.name))
            .and_then(|x| x.rows.get(i).map(|r| r.1.clone()))
            .or_else(|| {
                fns.first()
                    .and_then(|f| f.rows.get(i))
                    .map(|r| r.ty.clone())
            })
            .unwrap_or_else(|| entity.to_string());
        let sum = domain.sums.iter().find(|s| s.entity == entity);
        let arg = match sum {
            Some(sum) if ty == sum.name => format!("$ok(d.{}.fromRow($r{i}))", sum.name),
            Some(sum) => match sum.variants.iter().find(|v| v.name == ty) {
                Some(v) => {
                    // A function of one state: from another state the model does not run it.
                    body.push_str(&format!(
                        "    const $s{i} = $ok(d.{}.fromRow($r{i}));\n    if ($s{i}.kind !== {}) return {{ ok: false, error: {{ kind: \"NotEnabled\", usecase: {} }} }};\n",
                        sum.name,
                        string_literal(&v.value.ident),
                        string_literal(&m.usecase)
                    ));
                    format!("$s{i}")
                }
                None => format!("$r{i}"),
            },
            None => match domain.record_with_row(entity).and_then(|r| r.row.as_ref()) {
                Some(row) if ty != row.name => format!("d.{ty}.fromRow($r{i})"),
                _ => format!("$r{i}"),
            },
        };
        args.push(arg);
    }
    // Port order: rows, marks, the event, inputs, choices. The callee takes the lists of
    // related rows among its inputs: every row of the entity the store holds.
    params.extend(mark_params);
    args.extend(mark_args);
    if let (Some(p), Some(ev)) = (event_param, &m.event) {
        params.push(p);
        args.push(super::ts::local(&ev.name));
    }
    for i in &m.inputs {
        let name = super::ts::local(&i.name);
        params.push((name, ts_type(i)));
    }
    let callee_inputs = match dispatched {
        Some(x) => x.inputs.as_slice(),
        None => fns.first().map_or(&[][..], |f| f.inputs.as_slice()),
    };
    for i in callee_inputs {
        args.push(match &i.ty {
            InputType::Rows(ty) => match list_entity(port, ty) {
                Some(e) if e.ty == *ty => format!("[...{}.values()]", access("this.t", &e.entity)),
                Some(e) => format!(
                    "[...{}.values()].map(d.{ty}.fromRow)",
                    access("this.t", &e.entity)
                ),
                None => "[]".to_string(),
            },
            InputType::Value(_) => super::ts::local(&i.name),
        });
    }
    for c in &m.choices {
        let name = super::ts::local(&c.name);
        params.push((name.clone(), format!("d.{}", c.ty)));
        args.push(name);
    }
    let function = if let Some(x) = dispatched {
        function_name(Lang::TypeScript, &x.name)
    } else {
        fns.first()
            .map(|f| function_name(Lang::TypeScript, &f.name))
            .unwrap_or_default()
    };
    // A step that writes marks: one it cannot write on the rows as they are (step 1 on a row
    // that holds a mark of the use case) is refused, with any kind.
    let writes_marks = fns
        .iter()
        .any(|f| !f.marks_out.is_empty() || !f.marks_in.is_empty());
    let names = match dispatched {
        Some(x) => super::ts::dispatcher_params(x),
        None => fns
            .first()
            .map(|f| super::ts::fn_params(f))
            .unwrap_or_default(),
    };
    let args: Vec<(String, String)> = names.into_iter().map(|(n, _)| n).zip(args).collect();
    let call = format!("d.{function}({})", super::ts::args_value(&args));
    let mut after: Vec<String> = mark_checks;
    after.extend(raise_check);
    if writes_marks {
        after.push(format!(
            "!this.marksHold(d.{}.writes($out.value).marks)",
            m.write
        ));
    }
    let ret = if after.is_empty() {
        format!("    return {call};\n")
    } else {
        let u = string_literal(&m.usecase);
        let checks: String = after
            .iter()
            .map(|c| format!("    if ($out.ok && {c}) return this.anyRefusal({u});\n"))
            .collect();
        format!("    const $out = {call};\n{checks}    return $out;\n")
    };
    out.push_str(&format!(
        "  readonly {prepare} = async ({}): Promise<d.Result<d.{w}, {error}>> => {{\n{body}{ret}  }};\n",
        caller
            .map(|c| format!("_by: d.{}", c.name))
            .into_iter()
            .chain((!params.is_empty()).then(|| super::ts::args_param(&params, |_| true)))
            .collect::<Vec<_>>()
            .join(", "),
        w = m.write
    ));
    out.push_str(&format!(
        "  readonly {commit} = async (w: d.{w}): Promise<d.Result<void, {error}>> => this.commit(d.{w}.writes(w));\n\n",
        w = m.write
    ));
}

/// `ACTIONS`: per action, the values each argument takes, how the model runs it, and whether
/// its refusal kind is compared.
fn print_actions(
    domain: &DomainModel,
    port: &PortDecl,
    skip: &dyn Fn(&PortMethod) -> bool,
    out: &mut String,
) {
    out.push_str("const ACTIONS: Readonly<Record<string, $Action>> = {\n");
    for (k, m) in port.methods.iter().enumerate() {
        if skip(m) {
            continue;
        }
        let [prepare, commit] = super::ts_port::method_names(m);
        let mut domains: Vec<String> = Vec::new();
        let mut given: Vec<String> = Vec::new();
        let mut values: Vec<String> = Vec::new();
        // Whether each argument names a row or picks an arm: the `enabled` step tries all of them.
        let mut keys: Vec<bool> = Vec::new();
        // The arguments that are the id of a row the action creates, with its entity.
        let mut creates: Vec<String> = Vec::new();
        // The argument that is the current time.
        let mut clock = "null".to_string();
        if let Some(caller) = port
            .contracts
            .iter()
            .find(|c| c.methods.contains(&k))
            .and_then(|c| c.caller.as_ref())
        {
            given.push(format!(
                "d.{}.issue()",
                domain.capabilities[caller.actors[0]].name
            ));
        }
        let mut i = 0usize;
        for a in m.args() {
            match a {
                // The model and the service read it from the row that holds it.
                PortArg::Id(a) if a.named_by.is_some() => {
                    domains.push("[\"_\"]".to_string());
                    keys.push(false);
                    i += 1;
                }
                PortArg::Id(a) => {
                    domains.push(id_domain(domain, port, &a.ty, true));
                    keys.push(true);
                    values.push(id_value(domain, &a.ty, &argument(i)));
                    i += 1;
                }
                PortArg::Event(a) => {
                    let fields = domain
                        .events
                        .iter()
                        .find(|e| e.name == a.ty)
                        .map(|e| e.fields.clone())
                        .unwrap_or_default();
                    let mut parts = vec![format!("kind: {}", string_literal(&a.ty))];
                    for f in fields {
                        domains.push(id_domain(domain, port, &f.id_ty, false));
                        keys.push(true);
                        parts.push(format!(
                            "{}: {}",
                            super::ts::property(&f.name),
                            id_value(domain, &f.id_ty, &argument(i))
                        ));
                        i += 1;
                    }
                    values.push(format!("{{ {} }}", parts.join(", ")));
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
                        clock = i.to_string();
                    }
                    values.push(input_value(
                        domain,
                        &input.ty,
                        input.nullable,
                        input.wrapped,
                        &argument(i),
                    ));
                    if let FieldType::Id(ty) = &input.ty {
                        if let Some(e) = created_entity(domain, port, &m.action, &input.name, ty) {
                            creates.push(format!("[{i}, {}]", string_literal(e)));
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
                    values.push(input_value(domain, &ty, false, false, &argument(i)));
                    i += 1;
                }
            }
        }
        let args: Vec<(String, String)> = super::ts_port::params(m)
            .into_iter()
            .map(|(name, _)| name)
            .zip(values)
            .collect();
        given.extend((!args.is_empty()).then(|| super::ts::args_value(&args)));
        let one_row = m.rows.len() == 1;
        out.push_str(&format!(
            "  {}: {{\n    args: ({}) => [{}],\n    keys: [{}],\n    creates: [{}],\n    clock: {clock},\n    loads: [{}],\n    prepare: async ({}) => {{\n      const r = await m.{prepare}({});\n      return r.ok ? {{ ok: true, value: (m2) => m2.{commit}(r.value) }} : r;\n    }},\n    oneRow: {one_row},\n  }},\n",
            string_literal(&m.action),
            // The slots, where a value depends on them.
            if domains.iter().any(|d| d.contains("$slots(") || d.contains("$id(")) { "k" } else { "" },
            domains.join(", "),
            keys.iter().map(bool::to_string).collect::<Vec<_>>().join(", "),
            creates.join(", "),
            (m.rows.iter())
                .take_while(|a| a.named_by.is_none())
                .map(|a| string_literal(entity_of(domain, port, &a.ty).1))
                .collect::<Vec<_>>()
                .join(", "),
            if given.iter().any(|g| g.contains("$v(v,")) { "m, v" } else { "m" },
            given.join(", "),
        ));
    }
    out.push_str("};\n\n");
}

/// The text of argument `i` of a call.
fn argument(i: usize) -> String {
    format!("$v(v, {i})")
}

/// The expression reading the id of type `id_ty` the traces spell as `text`.
fn id_value(domain: &DomainModel, id_ty: &str, text: &str) -> String {
    if let Some(parts) = domain.id_parts(id_ty) {
        let parts: Vec<String> = parts
            .iter()
            .enumerate()
            .map(|(i, f)| {
                format!(
                    "{}: {}",
                    super::ts::property(&f.wire),
                    input_value(domain, &f.ty, false, false, &format!("$part({text}, {i})"))
                )
            })
            .collect();
        return format!("{{ {} }}", parts.join(", "));
    }
    if domain.id_repr(id_ty) == Scalar::Int {
        format!("$ok(d.{id_ty}.parse(globalThis.Number({text})))")
    } else {
        format!("$ok(d.{id_ty}.parse({text}))")
    }
}

/// The expression reading an input of `ty` the traces spell as `text`.
fn input_value(
    domain: &DomainModel,
    ty: &FieldType,
    nullable: bool,
    wrapped: bool,
    text: &str,
) -> String {
    let read = match ty {
        FieldType::Scalar(Scalar::Int) => format!("globalThis.Number({text})"),
        FieldType::Scalar(Scalar::Bool) => format!("{text} === \"true\""),
        FieldType::Scalar(Scalar::String) => text.to_string(),
        FieldType::Scalar(s) => format!("$ok(d.{}.parse({text}))", s.name()),
        FieldType::Enum(name) => format!("$ok(d.{name}.parse({text}))"),
        FieldType::Id(name) => id_value(domain, name, text),
    };
    let read = if wrapped {
        format!("d.{SENSITIVE}.of({read})")
    } else {
        read
    };
    if nullable {
        format!("({text} === \"~\" ? null : {read})")
    } else {
        read
    }
}

/// The ids of type `id_ty` a call can name, as the traces spell them: every row's at the slots,
/// and with `absent` one no row has.
fn id_domain(domain: &DomainModel, port: &PortDecl, id_ty: &str, absent: bool) -> String {
    let Some(parts) = key_parts(domain, port, id_ty) else {
        let band = band(domain, port, id_ty);
        let list = if absent { "$id" } else { "$slots" };
        return format!("{list}({})", band_args(&band));
    };
    let mut args: Vec<String> = vec![format!(
        "[{}]",
        parts.iter().map(part_domain).collect::<Vec<_>>().join(", ")
    )];
    args.extend(
        absent_key(port, &parts)
            .filter(|_| absent)
            .map(|id| string_literal(&id)),
    );
    format!("$keys({})", args.join(", "))
}

/// What `$slots` and `$id` take.
fn band_args(band: &Band) -> String {
    let suffix = match band.suffix {
        "" => String::new(),
        suffix => format!(", {}", string_literal(suffix)),
    };
    format!("{}, {}, k{suffix}", band.before, band.width)
}

/// The values of one column of a key over several.
fn part_domain(values: &PartValues) -> String {
    match values {
        PartValues::Slots(band) => {
            let slots = format!("$slots({})", band_args(band));
            let date = "${n.slice(0, -2)}-0${n.slice(-2, -1)}-1${n.slice(-1)}";
            match band.spelling {
                Spelling::Digits { .. } => slots,
                Spelling::Date => format!("{slots}.map((n) => `{date}`)"),
                Spelling::DateTime => format!("{slots}.map((n) => `{date}T00:00:00Z`)"),
                Spelling::Decimal(scale) => format!(
                    "{slots}.map((n) => n.padStart({}, \"0\")).map((n) => `${{n.slice(0, -{scale})}}.${{n.slice(-{scale})}}`)",
                    scale + 1
                ),
            }
        }
        PartValues::Values(values) => {
            let quoted: Vec<String> = values.iter().map(|v| string_literal(v)).collect();
            format!("[{}]", quoted.join(", "))
        }
    }
}

/// The values an input of `ty` takes, as the traces spell them: ids at the slots, or `scalars`.
fn value_domain(
    domain: &DomainModel,
    port: &PortDecl,
    ty: &FieldType,
    nullable: bool,
    scalars: Vec<String>,
) -> String {
    let mut values: Vec<String> = match ty {
        FieldType::Id(name) => {
            let list = id_domain(domain, port, name, false);
            return if nullable {
                format!("[...{list}, \"~\"]")
            } else {
                list
            };
        }
        _ => scalars,
    };
    values.dedup();
    if nullable {
        values.push("~".to_string());
    }
    let quoted: Vec<String> = values.iter().map(|v| string_literal(v)).collect();
    format!("[{}]", quoted.join(", "))
}

/// The values an input of `ty`, not an id, takes within `limit`: every enum value, `Int` over
/// `0..=5`, two values of an open scalar.
pub(super) fn scalar_values(
    domain: &DomainModel,
    ty: &FieldType,
    limit: &Option<Limit>,
) -> Vec<String> {
    let count = match ty {
        FieldType::Scalar(Scalar::Int) => usize::from(Bounds::STATES.int_max) + 1,
        FieldType::Enum(name) => {
            return (domain.enums.iter())
                .find(|e| e.name == *name)
                .map(|e| e.values.iter().map(|v| v.wire.clone()).collect())
                .unwrap_or_default()
        }
        _ => 2,
    };
    let mut values: Vec<String> = Vec::new();
    for k in 0..count {
        let value = conformance::fuzzed(domain, ty, limit, k);
        if !values.contains(&value) {
            values.push(value);
        }
    }
    values
}

/// Text a store can lose or a query break on: a letter past ASCII, both quotes, and a character
/// of four bytes in UTF-8. No space, which ends a value of the traces.
const HARD_TEXT: &str = "é'\"😀";

/// [`scalar_values`] of an input: the dates of its marks where the model's clock gives it some,
/// and [`HARD_TEXT`] beside a text's two. One more past each end of the input's limit is for the
/// functions to refuse.
pub(super) fn input_values(domain: &DomainModel, input: &PortInput) -> Vec<String> {
    if input.marks.is_empty() {
        let mut values = scalar_values(domain, &input.ty, &input.limit);
        if input.ty == FieldType::Scalar(Scalar::String) {
            let hard = HARD_TEXT.to_string();
            values.push(match &input.limit {
                Some(limit) => limit.fit(&input.ty, hard, 0),
                None => hard,
            });
        }
        values.extend(input.limit.iter().flat_map(|l| l.misses(&input.ty)));
        return values;
    }
    (input.marks.iter())
        .map(|n| conformance::mark_text(domain, &input.ty, *n))
        .collect()
}

/// `port` as a harness that compares the value of every column would declare it: its abstraction
/// spells whole rows, which the property test compares at the end of a case.
pub(super) fn every_column(port: &PortDecl) -> PortDecl {
    let mut port = port.clone();
    for e in &mut port.entities {
        let key: Vec<&str> = e.key.parts.iter().map(|f| f.wire.as_str()).collect();
        e.tracked = (e.columns.iter())
            .filter(|c| !key.contains(&c.wire.as_str()))
            .map(|c| (c.clone(), Track::Exact))
            .collect();
    }
    port
}

/// `$abstract`: the store as the traces spell a state, as `conform` abstracts it.
fn print_abstract(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    let mut text = String::new();
    super::ts_port::print_abstraction(domain, port, &mut text);
    out.push_str(&text.replace("(s: StoreSnapshot)", "(s: d.StoreSnapshot)"));
    let mut text = String::new();
    super::ts_port::print_abstraction(domain, &every_column(port), &mut text);
    out.push_str(
        &text
            .replace("(s: StoreSnapshot)", "(s: d.StoreSnapshot)")
            .replace("$confAbstract", "$confRows")
            .replace(
                "The store as the traces spell a state: one line per row with the columns the model",
                "The store with every column of its rows, also those the traces do not compare: as the model",
            ),
    );
    if out.contains("$confDecimal(") {
        out.push_str(super::ts_port::CONF_DECIMAL);
    }
    out.push_str("function $abstract(s: d.StoreSnapshot): string[] {\n  return [...new Set($confAbstract(s))].sort();\n}\n\n");
}

/// What every generated file starts with, before the model.
const PRELUDE: &str = r#"declare const process: {
  exitCode: number | undefined;
  env: { readonly [name: string]: string | undefined };
  getBuiltinModule: ((id: "node:fs") => { createReadStream: (path: string) => unknown }) &
    ((id: "node:readline") => { createInterface: (options: { input: unknown; crlfDelay: number }) => globalThis.AsyncIterable<string> });
};
declare const console: { log: (line: string) => void; error?: (line: string) => void } | undefined;

/** The value of a result the model's own data makes: a failure is a bug of this file. */
function $ok<T>(r: d.Result<T, unknown>): T {
  if (!r.ok) {
    throw new globalThis.Error(`rdra-ish pbt: ${globalThis.JSON.stringify(r.error)}`);
  }
  return r.value;
}

function $field(row: object, key: string): unknown {
  for (const [k, v] of globalThis.Object.entries(row)) {
    if (k === key) {
      return v;
    }
  }
  return undefined;
}

/** Writes `text` to stderr where the runtime has a console. */
function $stderr(text: string): void {
  console?.error?.(text);
}

/** The argument at `i` of a call, as the traces spell it. */
const $v = (v: readonly string[], i: number): string => v[i] ?? "";

/** The column at `i` of an id over several columns, as the traces spell it. */
export const $part = (id: string, i: number): string => id.split(",")[i] ?? "";

/** The ids of a key over several columns: every combination of its columns' values, and `absent`, which no row has. */
export const $keys = (parts: readonly (readonly string[])[], ...absent: readonly string[]): readonly string[] =>
  $memo(`k ${parts.map((xs) => xs.join(" ")).join(",")} ${absent.join(" ")}`, () => [
    ...parts.reduce<readonly string[]>((ids, xs) => (ids.length === 0 ? xs : ids.flatMap((id) => xs.map((x) => `${id},${x}`))), []),
    ...absent,
  ]);

const $memos = new Map<string, readonly string[]>();

/** The ids `make` lists, made once per `key`: the generator asks for them at every call. */
function $memo(key: string, make: () => readonly string[]): readonly string[] {
  let ids = $memos.get(key);
  if (ids === undefined) {
    ids = make();
    $memos.set(key, ids);
  }
  return ids;
}

/**
 * What the model port answers a call that creates a row under a key over several columns that a
 * deleted row had, while a run mark or a raise still names that row. For the model they are the deleted
 * row's, and a store that knows a row by its key takes them for the new one's: a case makes no such call.
 */
const $OPEN = "?";

type $Prepared = (m: ModelPort) => Promise<d.Result<void, unknown>>;

type $Action = Readonly<{
  /** Per argument, the values it takes at `slots` slots per entity, as the traces spell them. */
  args: (slots: number) => readonly (readonly string[])[];
  /** Per argument, whether it names a row or picks an arm. */
  keys: readonly boolean[];
  /** The arguments that are the id of a row the action creates: the argument's index and the row's entity. */
  creates: readonly (readonly [number, string])[];
  /** The argument that is the current time, if it takes one. */
  clock: number | null;
  /** The entity of each row the action loads: the first arguments are their ids. */
  loads: readonly string[];
  prepare: (m: ModelPort, v: readonly string[]) => Promise<d.Result<$Prepared, unknown>>;
  /** Whether the action loads exactly one row: its NotFound is compared, as the rows load before the core, the run marks and the raise. */
  oneRow: boolean;
}>;

"#;

/// The store of `ModelPort`, the same for every model.
/// `text` with the commit types under the names the domain module gives them, which a model's own
/// `Writes` or `MarkWrite` moves.
fn commit_types(domain: &DomainModel, text: &str) -> String {
    text.replace(
        "(w: d.Writes)",
        &format!("(w: d.{})", writes::name(domain, "Writes")),
    )
}

const MODEL_STORE: &str = r#"  /** The rows deleted since the seed: as in the model, an id is created at most once. */
  gone = new Set<string>();

  /** The rows with a key over several columns a run mark or a raise names, which a case sets as it goes (`$OPEN`). */
  open: ReadonlySet<string> = new Set();

  /** Sentinel refusal kind (`-` or `$OPEN`) recorded on the last refused call for trace generation. */
  lastKind: string | null = null;

  private row(entity: string, id: unknown): object | undefined {
    return this.tableOf(entity)?.get($idText(entity, id));
  }

  /** Whether a commit only answers, and writes nothing: how the generator asks what a call would do. */
  dry = false;

  /** Whether the store holds the row of `entity` with the id `id`, as the traces spell it. */
  has(entity: string, id: string): boolean {
    return this.tableOf(entity)?.has(id) === true;
  }

  /** Whether no row of `entity` has the id `id` (as the traces spell it), or had it since the seed. */
  unused(entity: string, id: string): boolean {
    return !this.has(entity, id) && !this.gone.has(`${entity} ${id}`);
  }

  /** Commits `w` in one step: every row still what it expects, or nothing and NotEnabled. */
  private commit(w: d.Writes): d.Result<void, d.NotEnabled> {
    const key = (r: Readonly<{ entity: string; id: unknown }>): string => `${r.entity} ${$idText(r.entity, r.id)}`;
    const created = w.rows.filter((r) => r.expected.kind === "absent" && this.row(r.entity, r.id) === undefined).map(key);
    const holds = new Set(created).size === created.length && w.rows.every((r) => {
      const now = this.row(r.entity, r.id);
      switch (r.expected.kind) {
        case "absent":
          return now === undefined && !this.gone.has(key(r)) && !this.open.has(key(r));
        case "present":
          return now !== undefined;
        case "in":
          return now !== undefined && $field(now, r.expected.column) === r.expected.value;
        default:
          return d.assertNever(r.expected);
      }
    });
    if (!holds) {
      // Creating an id deleted since the seed: the traces accept any kind there (`X -`).
      this.lastKind = created.some((k) => this.open.has(k)) ? $OPEN : created.some((k) => this.gone.has(k)) ? "-" : null;
      return { ok: false, error: { kind: "NotEnabled", usecase: w.usecase } };
    }
    if (this.dry) {
      return { ok: true, value: undefined };
    }
    for (const r of w.rows) {
      this.applyRow(r);
    }
    // @MARKS
    // @EVENTS
    return { ok: true, value: undefined };
  }

"#;

/// `$notFound`, for a model with a use case that loads a row.
const NOT_FOUND: &str = r#"function $notFound(usecase: string, entity: string, id: unknown): d.Result<never, d.NotFound> {
  return { ok: false, error: { kind: "NotFound", usecase, entity, id: $idText(entity, id) } };
}

"#;

/// `$slots`, for a model with a row that its number names.
const SLOTS: &str = r#"/** The ids of the rows of the entity at `band` in `slots` slots: `band + 1 ..`. */
const $slots = (band: number, width: number, slots: number, suffix = ""): readonly string[] =>
  $memo(`s ${band} ${width} ${slots} ${suffix}`, () => globalThis.Array.from({ length: slots }, (_, i) => globalThis.String(band + i + 1).padStart(width, "0") + suffix));

"#;

/// `$id`, for a model with an id that is the number of its row.
const ID_LIST: &str = r#"/** The ids a call can name for a row it loads: the slots, and one no row has. */
const $id = (band: number, width: number, slots: number, suffix = ""): readonly string[] =>
  $memo(`i ${band} ${width} ${slots} ${suffix}`, () => [...$slots(band, width, slots, suffix), globalThis.String(ABSENT)]);

"#;

/// The generator, the runner and the report, the same for every model.
const RUNTIME: &str = r#"// ── The property: the same for every model ──

/**
 * One generated step: a call; or a number that picks, in the state the case is in, a call the
 * model runs (`enabled`), one it refuses on rows that exist (`refused`), or two calls it runs of
 * which the second breaks what the first prepared (`interleave`: prepare the first, run the
 * second, commit the first).
 */
export type Step = Readonly<{ kind: "call"; call: readonly string[] }> | Readonly<{ kind: "enabled" | "refused" | "interleave"; pick: number }>;

/**
 * Where a case starts: a seed of the traces (its state's lines, and the rows it stores, `R`
 * lines) and the calls a trace of it makes first (`C` lines, and the call an `I` line runs). The
 * case makes those calls before its own steps, so it starts at a state the traces reach.
 */
export type Seed = Readonly<{ state: readonly string[]; rows: readonly string[]; path: readonly (readonly string[])[] }>;

const $call = (slots: number): fc.Arbitrary<readonly string[]> =>
  fc.oneof(
    ...globalThis.Object.entries(ACTIONS).map(([name, a]) =>
      fc.tuple(...a.args(slots).map((xs) => fc.constantFrom(...xs))).map((args): readonly string[] => [name, ...args]),
    ),
  );

/** The calls the picking steps pick among: per action, every combination, or past 256 the rows and arms with the other values at their first. */
function $everyCall(slots: number): readonly $Candidate[] {
  const made = $every.get(slots);
  if (made !== undefined) {
    return made;
  }
  const out: $Candidate[] = [];
  for (const [name, a] of globalThis.Object.entries(ACTIONS)) {
    const args = a.args(slots);
    const size = args.reduce((n, xs) => n * xs.length, 1);
    let calls: string[][] = [[name]];
    args.forEach((xs, i) => {
      const keep = size <= 256 || a.keys[i] === true ? xs : xs.slice(0, 1);
      calls = calls.flatMap((c) => keep.map((x) => [...c, x]));
    });
    const twice = new globalThis.Set(a.creates.map(([, e]) => e)).size < a.creates.length;
    out.push(...calls.map((call) => ({ call, a, args, held: size > 256, twice })));
  }
  $every.set(slots, out);
  return out;
}

const $every = new Map<number, readonly $Candidate[]>();

/** A call a picking step may pick: its action, the values each argument takes, whether the values other than rows and arms are held at their first, and whether it creates two rows of an entity. */
type $Candidate = Readonly<{ call: readonly string[]; a: $Action; args: readonly (readonly string[])[]; held: boolean; twice: boolean }>;

/** One step at `slots` rows per entity, by `weights` (default call 3, enabled 10, refused 3, interleave 2). */
export function stepArbitrary(slots: number, weights: PbtOptions["weights"] = {}): fc.Arbitrary<Step> {
  const pick = (kind: "enabled" | "refused" | "interleave"): fc.Arbitrary<Step> => fc.nat().map((pick): Step => ({ kind, pick }));
  return fc.oneof(
    { weight: weights?.call ?? 3, arbitrary: $call(slots).map((call): Step => ({ kind: "call", call })) },
    { weight: weights?.enabled ?? 10, arbitrary: pick("enabled") },
    { weight: weights?.refused ?? 3, arbitrary: pick("refused") },
    { weight: weights?.interleave ?? 2, arbitrary: pick("interleave") },
  );
}

/** The seeds of a traces file: each distinct `T` .. `G` block, with its state's lines, and no calls. */
export function seeds(lines: readonly string[]): Seed[] {
  const states = new Map<string, string[]>();
  let defining: string[] | null = null;
  const out = new Map<string, Seed>();
  let current: { state: readonly string[]; rows: string[]; path: readonly (readonly string[])[] } | null = null;
  for (const line of lines) {
    const [kind, ...rest] = line.split(/\s+/).filter((t) => t !== "");
    if (kind === "S") {
      defining = [];
      states.set(rest[0] ?? "", defining);
    } else if (kind === "A" && defining !== null) {
      defining.push(rest.join(" "));
    } else if (kind === "T") {
      current = { state: states.get(rest[0] ?? "") ?? [], rows: [], path: [] };
    } else if (kind === "R" && current !== null) {
      current.rows.push(line.trim());
    } else if (kind === "G" && current !== null) {
      out.set(current.rows.join("\n"), current);
      current = null;
    }
  }
  return [...out.values()];
}

/**
 * Where generated cases start: a trace of the file, and how many of its calls the case makes
 * first, from none to all (all when the number drawn, up to the longest trace's, is past the
 * trace's). Both shrink to none of the first trace's. The file is read once for
 * where its traces and states are; a start's lines are read when a case draws it.
 */
export function startArbitrary(lines: readonly string[]): fc.Arbitrary<Seed> {
  const words = (i: number): string[] => (lines[i] ?? "").split(/\s+/).filter((t) => t !== "");
  const defs = new Map<string, number>();
  const starts: number[] = [];
  // The most calls a trace makes, and the calls of the trace read so far.
  let longest = 0;
  let calls = 0;
  lines.forEach((line, i) => {
    if (line.startsWith("S ")) {
      defs.set(words(i)[1] ?? "", i);
    } else if (line.startsWith("T ")) {
      starts.push(i);
      calls = 0;
    } else if (line.startsWith("C ") || line.startsWith("I ")) {
      calls += 1;
      longest = globalThis.Math.max(longest, calls);
    }
  });
  if (starts.length === 0) {
    throw new globalThis.Error("rdra-ish pbt: the traces file has no trace to start a case at");
  }
  const stateOf = (id: string): string[] => {
    const out: string[] = [];
    for (let i = (defs.get(id) ?? lines.length) + 1; i < lines.length && words(i)[0] === "A"; i++) {
      out.push(words(i).slice(1).join(" "));
    }
    return out;
  };
  return fc.tuple(fc.nat({ max: starts.length - 1 }), fc.nat({ max: longest })).map(([t, cut]): Seed => {
    const at = starts[t] ?? 0;
    const rows: string[] = [];
    const path: (readonly string[])[] = [];
    for (let i = at + 1; i < lines.length; i++) {
      const [kind, ...rest] = words(i);
      if (kind === "T") {
        break;
      } else if (kind === "R") {
        rows.push((lines[i] ?? "").trim());
      } else if (kind === "C") {
        path.push(rest.slice(1));
      } else if (kind === "I") {
        const second = rest.slice(1).join(" ").split(" | ")[1];
        if (second !== undefined) {
          path.push(second.split(" "));
        }
      }
    }
    return { state: stateOf(words(at)[1] ?? ""), rows, path: path.slice(0, cut) };
  });
}

/** A generated case: where it starts, and up to `maxSteps` steps (fast-check size `medium`). */
export function caseArbitrary(lines: readonly string[], opts: PbtOptions = {}): fc.Arbitrary<[Seed, Step[]]> {
  return fc.tuple(startArbitrary(lines), fc.array(stepArbitrary(opts.slots ?? 2, opts.weights), { maxLength: opts.maxSteps ?? 64, size: "medium" }));
}

/** A model seeded with `seed` through `conform`, which parses the rows and checks the store. */
async function $seeded(seed: Seed): Promise<ModelPort> {
  const m = new ModelPort();
  const text = [FORMAT, "S 0", ...seed.state.map((l) => `A ${l}`), "T 0", ...seed.rows, "G", ""].join("\n");
  const r = await d.conform(() => m, text);
  if (!r.ok) {
    throw new globalThis.Error(`rdra-ish pbt: the model does not take the seed: ${r.error}`);
  }
  return m;
}

/** Makes `to` hold what `from` holds, the ids deleted since the seed with it. */
async function $restore(to: ModelPort, from: ModelPort): Promise<ModelPort> {
  await to.seed(await from.snapshot());
  to.gone = new Set(from.gone);
  to.open = from.open;
  return to;
}

function $clone(m: ModelPort): Promise<ModelPort> {
  return $restore(new ModelPort(), m);
}

type $PreparedRan = Readonly<{ ok: true; commit: $Prepared }> | Readonly<{ ok: false; kind: string }>;
type $Ran = Readonly<{ ok: true }> | Readonly<{ ok: false; kind: string }>;

function $action(call: readonly string[]): $Action {
  const a = ACTIONS[call[0] ?? ""];
  if (a === undefined) {
    throw new globalThis.Error(`rdra-ish pbt: no action ${call[0] ?? ""}`);
  }
  return a;
}

function $kind(error: unknown): string {
  return typeof error === "object" && error !== null && "kind" in error && typeof error.kind === "string" ? error.kind : "an error of no kind";
}

async function $prepare(m: ModelPort, call: readonly string[]): Promise<$PreparedRan> {
  m.lastKind = null;
  const r = await $action(call).prepare(m, call.slice(1));
  return r.ok ? { ok: true, commit: r.value } : { ok: false, kind: m.lastKind ?? $kind(r.error) };
}

async function $commit(m: ModelPort, commit: $Prepared): Promise<$Ran> {
  m.lastKind = null;
  const r = await commit(m);
  return r.ok ? { ok: true } : { ok: false, kind: m.lastKind ?? $kind(r.error) };
}

async function $run(m: ModelPort, call: readonly string[]): Promise<$Ran> {
  const p = await $prepare(m, call);
  return p.ok ? $commit(m, p.commit) : p;
}

/** The kind of the model's refusal of `call` in `m`, or null when it runs. `m` stays as it is: a prepare only reads, and the commit is dry. */
async function $answer(m: ModelPort, call: readonly string[]): Promise<string | null> {
  const p = await $prepare(m, call);
  if (!p.ok) {
    return p.kind;
  }
  m.dry = true;
  const r = await $commit(m, p.commit);
  m.dry = false;
  return r.ok ? null : r.kind;
}

/**
 * `call` with the ids of the rows it creates in the model's order: an id no row of the entity
 * has or had becomes the lowest such id, as the model creates a row in its lowest slot never
 * used. A row the seed holds may refer to a row not created yet, and the model creates that
 * row first, with the id it refers to. An id in use stays, and the call is refused.
 */
function $ordered(m: ModelPort, call: readonly string[], slots: number): readonly string[] {
  const a = $action(call);
  if (a.creates.length === 0) {
    return call;
  }
  const args = a.args(slots);
  let out: string[] | null = null;
  const taken = new Set<string>();
  for (const [i, entity] of a.creates) {
    if (!m.unused(entity, call[i + 1] ?? "")) {
      continue;
    }
    const id = (args[i] ?? []).find((x) => m.unused(entity, x) && !taken.has(`${entity} ${x}`));
    if (id !== undefined && id !== call[i + 1]) {
      out ??= [...call];
      out[i + 1] = id;
    }
    taken.add(`${entity} ${id ?? ""}`);
  }
  return out ?? call;
}

/**
 * The day of a case: no call passes an earlier one than a call before it, as the model's clock
 * only goes on. A mark of the clock is a day, also where a call takes it as a DateTime.
 */
class $Clock {
  at = "";

  /** Whether `call` passes no time, or none before the last. */
  allows(call: readonly string[]): boolean {
    const i = $action(call).clock;
    return i === null || (call[i + 1] ?? "").slice(0, @DAY) >= this.at;
  }

  /** `calls` on one day: the latest of the last one and theirs. */
  wait(calls: readonly (readonly string[])[]): (readonly string[])[] {
    for (const call of calls) {
      const i = $action(call).clock;
      const day = i === null ? "" : (call[i + 1] ?? "").slice(0, @DAY);
      if (day > this.at) {
        this.at = day;
      }
    }
    return calls.map((call) => {
      const i = $action(call).clock;
      return i === null ? call : call.map((x, k) => (k === i + 1 ? this.at + x.slice(@DAY) : x));
    });
  }
}

/**
 * When each call the model runs became enabled: the number of the `enabled` step that found it
 * so, kept while it stays so. The `enabled` step prefers the newest calls.
 */
type $Since = { step: number; readonly at: Map<string, number> };

/** The calls the model runs in one state, and those it refuses on rows that exist, with the kind. */
type $Answers = Readonly<{ runs: readonly $Candidate[]; refuses: readonly (readonly [string, $Candidate])[] }>;

/** What the model answers in `m` to each call of `every` that may come next. */
async function $answers(m: ModelPort, every: readonly $Candidate[], clock: $Clock, slots: number): Promise<$Answers> {
  // A call that creates a row with another id than the model's is the same as the one with it:
  // keep the calls whose new ids are the lowest unused (the first of the entity's slots).
  const lowest = new Map<string, string | undefined>();
  const inOrder = (c: $Candidate): boolean =>
    !c.twice
      ? c.a.creates.every(([i, entity]) => {
          const id = c.call[i + 1] ?? "";
          if (!m.unused(entity, id)) {
            return true;
          }
          if (!lowest.has(entity)) {
            lowest.set(entity, (c.args[i] ?? []).find((x) => m.unused(entity, x)));
          }
          return lowest.get(entity) === id;
        })
      : $ordered(m, c.call, slots) === c.call;
  const runs: $Candidate[] = [];
  const refuses: (readonly [string, $Candidate])[] = [];
  for (const c of every) {
    // A call on a row that does not exist is refused for that alone: the random calls make those.
    if (c.a.loads.every((entity, i) => m.has(entity, c.call[i + 1] ?? "")) && clock.allows(c.call) && inOrder(c)) {
      const kind = await $answer(m, c.call);
      if (kind === null) {
        runs.push(c);
      } else if (kind !== $OPEN) {
        refuses.push([kind, c]);
      }
    }
  }
  return { runs, refuses };
}

/** Draws from lists by the digits of one number, so that a step stays one number, which shrinks. */
class $Digits {
  rest: number;

  constructor(pick: number) {
    this.rest = pick;
  }

  of<T>(xs: readonly T[]): T | undefined {
    const x = xs[this.rest % globalThis.Math.max(1, xs.length)];
    this.rest = globalThis.Math.floor(this.rest / globalThis.Math.max(1, xs.length));
    return x;
  }
}

/**
 * One of `from`: an action first, then one of its calls, so that an action with many
 * combinations of values is not picked more often than one with few. Past 256 combinations an
 * action's calls hold their values other than rows and arms at their first: further digits choose
 * them, if the model answers that call alike.
 */
async function $one(m: ModelPort, from: readonly $Candidate[], digits: $Digits): Promise<readonly string[] | undefined> {
  const action = digits.of([...new Set(from.map((c) => c.call[0] ?? ""))]);
  const chosen = digits.of(from.filter((c) => c.call[0] === action));
  if (chosen === undefined || !chosen.held) {
    return chosen?.call;
  }
  const { call, a, args } = chosen;
  const varied = call.map((x, i) => (i === 0 || a.keys[i - 1] === true ? x : (digits.of(args[i - 1] ?? []) ?? x)));
  return (await $answer(m, varied)) === (await $answer(m, call)) ? varied : call;
}

/**
 * The call an `enabled` step makes: among the calls the model runs, those of the actions the
 * case has run least (`ran`), so that a case moves on through the lifecycle, and of those the
 * calls that became enabled last (`since`), so that it follows the rows the last calls wrote
 * deeper into their lifecycle instead of spreading over every action enabled from the start.
 */
async function $pick(m: ModelPort, enabled: readonly $Candidate[], ran: ReadonlyMap<string, number>, since: $Since, digits: $Digits): Promise<readonly string[] | undefined> {
  since.step += 1;
  const key = (c: $Candidate): string => c.call.join(" ");
  const now = new Set(enabled.map(key));
  for (const k of [...since.at.keys()]) {
    if (!now.has(k)) {
      since.at.delete(k);
    }
  }
  for (const k of now) {
    if (!since.at.has(k)) {
      since.at.set(k, since.step);
    }
  }
  const times = (c: $Candidate): number => ran.get(c.call[0] ?? "") ?? 0;
  const least = globalThis.Math.min(...enabled.map(times));
  const fresh = enabled.filter((c) => times(c) === least);
  const age = (c: $Candidate): number => since.at.get(key(c)) ?? 0;
  const newest = globalThis.Math.max(...fresh.map(age));
  return $one(m, fresh.filter((c) => age(c) === newest), digits);
}

/**
 * The call a `refused` step makes: a kind of refusal first, so that a condition that refuses a
 * few calls is tried as often as the states that refuse most, then one of the actions refused
 * so least in the case (`refused`).
 */
async function $pickRefused(m: ModelPort, refuses: $Answers["refuses"], refused: Map<string, number>, digits: $Digits): Promise<readonly string[] | undefined> {
  const kind = digits.of([...new Set(refuses.map(([k]) => k))].sort());
  const of = refuses.filter(([k]) => k === kind).map(([, c]) => c);
  const times = (c: $Candidate): number => refused.get(`${kind ?? ""} ${c.call[0] ?? ""}`) ?? 0;
  const least = globalThis.Math.min(...of.map(times));
  const call = await $one(m, of.filter((c) => times(c) === least), digits);
  if (call !== undefined) {
    const k = `${kind ?? ""} ${call[0] ?? ""}`;
    refused.set(k, (refused.get(k) ?? 0) + 1);
  }
  return call;
}

/**
 * The two calls an `interleave` step makes: a call the model runs, and one it runs that breaks
 * what the first prepared. The same call twice is one such pair (a double submit); the others
 * name a row the first names. When none of the calls tried breaks it, the first call twice.
 */
async function $pickRace(m: ModelPort, enabled: readonly $Candidate[], digits: $Digits): Promise<readonly [readonly string[], readonly string[]] | undefined> {
  const first = await $one(m, enabled, digits);
  if (first === undefined) {
    return undefined;
  }
  const p = await $prepare(m, first);
  const near = enabled.filter((c) => c.call.some((x, i) => i > 0 && c.a.keys[i - 1] === true && first.includes(x, 1))).map((c) => c.call);
  const calls = [first, ...near];
  const from = digits.rest % calls.length;
  for (let i = 0; p.ok && i < globalThis.Math.min(calls.length, 16); i++) {
    const second = calls[(from + i) % calls.length] ?? first;
    const after = await $clone(m);
    await $run(after, second);
    if (!(await $commit(after, p.commit)).ok) {
      return [first, second];
    }
  }
  return [first, first];
}

/**
 * The kind a refusal must have: `-` (any) for a missing row of an action that loads several,
 * which a service may load in another order. Every other kind is the model port's, which
 * checks in the model's order: the rows, then the core (the rows' states, the arguments with
 * the event's ids, the conditions), then the run marks and the raise, whose refusal is
 * already `-`.
 */
function $refusal(call: readonly string[], kind: string): string {
  const a = $action(call);
  return kind === "NotFound" && !a.oneRow ? "-" : kind;
}

/**
 * One generated case as a traces file: the model's answer at every step, which `conform` holds
 * the service to, and the rows the model holds at its end. An interleaving whose late commit the model accepts is written as the two
 * calls one after the other when that is what it amounts to, and as the second call alone
 * otherwise (the traces cannot spell an accepted late commit).
 */
async function $case(seed: Seed, steps: readonly Step[], slots: number): Promise<Readonly<{ text: string; rows: readonly string[] }>> {
  const m = await $seeded(seed);
  const every = $everyCall(slots);
  const ids = new Map<string, number>();
  const defs: string[] = [];
  const state = async (port: ModelPort): Promise<number> => {
    const lines = $abstract(await port.snapshot());
    port.open = new Set(
      lines
        .map((l) => l.split(" "))
        .filter(([kind, , entity = ""]) => (kind === "mark" || kind === "raised") && $COMPOSITE.includes(entity))
        .map(([, , entity, id]) => `${entity} ${id}`),
    );
    const key = lines.join("\n");
    let id = ids.get(key);
    if (id === undefined) {
      id = ids.size;
      ids.set(key, id);
      defs.push(`S ${id}`, ...lines.map((l) => `A ${l}`));
    }
    return id;
  };
  const body: string[] = [`T ${await state(m)}`, ...seed.rows, "G"];
  // How often each action has run in the case, for the `enabled` step.
  const ran = new Map<string, number>();
  const since: $Since = { step: 0, at: new Map() };
  const clock = new $Clock();
  const ranTo = async (call: readonly string[]): Promise<string> => {
    ran.set(call[0] ?? "", (ran.get(call[0] ?? "") ?? 0) + 1);
    return `C ${await state(m)} ${call.join(" ")}`;
  };
  const refusedAs = (call: readonly string[], kind: string): void => {
    if (kind !== $OPEN) {
      body.push(`X ${$refusal(call, kind)} ${call.join(" ")}`);
    }
  };
  const refused = new Map<string, number>();
  // What the model answers in the state it is in: asked again only after a call that ran.
  let known: $Answers | null = null;
  const start = seed.path.map((call): Step => ({ kind: "call", call }));
  for (const s of [...start, ...steps]) {
    let calls: readonly (readonly string[])[] | undefined;
    if (s.kind === "call") {
      calls = [$ordered(m, s.call, slots)];
    } else {
      known ??= await $answers(m, every, clock, slots);
      const digits = new $Digits(s.pick);
      if (s.kind === "interleave") {
        calls = await $pickRace(m, known.runs, digits);
      } else {
        const call = await (s.kind === "enabled" ? $pick(m, known.runs, ran, since, digits) : $pickRefused(m, known.refuses, refused, digits));
        calls = call === undefined ? undefined : [call];
      }
    }
    if (calls === undefined) {
      continue;
    }
    const day = clock.at;
    const [first = [], second] = clock.wait(calls);
    if (clock.at !== day) {
      known = null;
    }
    if (second === undefined) {
      const r = await $run(m, first);
      if (r.ok) {
        known = null;
        body.push(await ranTo(first));
      } else {
        refusedAs(first, r.kind);
      }
      continue;
    }
    known = null;
    const p = await $prepare(m, first);
    if (!p.ok) {
      refusedAs(first, p.kind);
      continue;
    }
    // A first call the model refuses even alone (a create of an id in use passes the prepare)
    // is a refusal, not an interleaving: an `I` line says the model runs it here.
    const solo = await $run(await $clone(m), first);
    if (!solo.ok) {
      refusedAs(first, solo.kind);
      continue;
    }
    const before = await $clone(m);
    const r = await $run(m, second);
    if (!r.ok) {
      // Nothing changed between the prepare and the commit: the first call runs as it would alone.
      refusedAs(second, r.kind);
      const late = await $commit(m, p.commit);
      body.push(late.ok ? await ranTo(first) : `X ${late.kind} ${first.join(" ")}`);
      continue;
    }
    const between = await state(m);
    const alone = await $clone(m);
    const seq = await $run(alone, first);
    const late = await $commit(m, p.commit);
    if (!late.ok) {
      body.push(`I ${between} ${first.join(" ")} | ${second.join(" ")}`);
      ran.set(second[0] ?? "", (ran.get(second[0] ?? "") ?? 0) + 1);
    } else if (seq.ok && $abstract(await alone.snapshot()).join("\n") === $abstract(await m.snapshot()).join("\n")) {
      body.push(`C ${between} ${second.join(" ")}`, await ranTo(first));
      ran.set(second[0] ?? "", (ran.get(second[0] ?? "") ?? 0) + 1);
    } else {
      const back = await $clone(before);
      await $run(back, second);
      await $restore(m, back);
      body.push(`C ${await state(m)} ${second.join(" ")}`);
      ran.set(second[0] ?? "", (ran.get(second[0] ?? "") ?? 0) + 1);
    }
  }
  return { text: [FORMAT, ...defs, ...body, ""].join("\n"), rows: $rows(await m.snapshot()) };
}

/** A generated case as a traces file: the model's answer at every step. */
export async function traces(seed: Seed, steps: readonly Step[], slots = 2): Promise<string> {
  return (await $case(seed, steps, slots)).text;
}

/** Every column of every row `s` holds, one line a row. Two spellings of one number or one time are one. */
function $rows(s: d.StoreSnapshot): readonly string[] {
  const canonical = (line: string): string =>
    line
      .replace(/=(-?\d+\.\d+)(?= |$)/g, (_, n: string) => `=${n.replace(/\.?0+$/, "")}`)
      .replace(/=(\d{4}-\d\d-\d\dT[\d:.]+(?:Z|[+-]\d\d:\d\d))(?= |$)/g, (_, t: string) => `=${new globalThis.Date(t).toISOString()}`);
  return [...new Set($confRows(s).map(canonical))].sort();
}

/** What the generated cases made the service do. */
export type PbtCoverage = Readonly<{
  /** The use cases' actions that ran in some case, those that never did, and the calls refused and the late commits refused. */
  ran: readonly string[];
  never: readonly string[];
  refusals: number;
  interleavings: number;
}>;

/**
 * Runs one case on a port of `newPort`: `conform` holds each answer and each state to the
 * model's, on the columns the model tracks; then the rows the service ends with must hold the
 * model's value in every column, as each value comes from a call or a row of the case. The
 * second part is left out for a service that leaves a call unimplemented.
 */
async function $check(
  newPort: () => d.ConformancePort,
  seed: Seed,
  steps: readonly Step[],
  slots: number,
  ran: Set<string>,
): Promise<Readonly<{ failure: string | null; refusals: number; interleavings: number }>> {
  const { text, rows } = await $case(seed, steps, slots);
  const ports: d.ConformancePort[] = [];
  const r = await d.conform(() => {
    const port = newPort();
    ports.push(port);
    return port;
  }, text);
  if (!r.ok) {
    return { failure: r.error, refusals: 0, interleavings: 0 };
  }
  for (const line of text.split("\n")) {
    if (line.startsWith("C ")) {
      ran.add(line.split(" ")[2] ?? "");
    }
  }
  const { refusals, interleavings } = r.value;
  const port = ports[0];
  if (port === undefined || globalThis.Object.keys(r.value.unimplemented).length > 0) {
    return { failure: null, refusals, interleavings };
  }
  const got = $rows(await port.snapshot());
  const only = (a: readonly string[], b: readonly string[], who: string): string =>
    a.filter((l) => !b.includes(l)).map((l) => `\n  ${who} only: ${l}`).join("");
  const diff = only(rows, got, "model") + only(got, rows, "store");
  return {
    failure: diff === "" ? null : `at the end of the case, the rows differ from the model's in a column the traces do not compare:${diff}`,
    refusals,
    interleavings,
  };
}

/** `c` in words: `88 of 90 actions run, 512 refusals, 40 interleavings; never run: A, B`. */
export function $covered(c: PbtCoverage): string {
  const never = c.never.length === 0 ? "" : `; never run: ${c.never.join(", ")}`;
  return `${c.ran.length} of ${c.ran.length + c.never.length} actions run, ${c.refusals} refusals, ${c.interleavings} interleavings${never}`;
}

export type PbtOptions = Readonly<{
  /** Generated cases (fast-check's numRuns). Default 200, or RDRA_PBT_RUNS. */
  numRuns?: number;
  /** fast-check's seed: the same seed generates the same cases. Default RDRA_PBT_SEED, else fast-check's. */
  seed?: number;
  /** Steps per case at most, after the calls of the trace it starts on. Default 64. */
  maxSteps?: number;
  /** Rows per entity a call may name. Default 2. */
  slots?: number;
  /** Weights of the kinds of step. Default call 3, enabled 10, refused 3, interleave 2. */
  weights?: Readonly<{ call?: number; enabled?: number; refused?: number; interleave?: number }>;
  /** Skip the exhaustive traces through the service (the model still runs them). */
  skipTraces?: boolean;
}>;

export type PbtReport = Readonly<{
  /** What the exhaustive traces checked of the service (of the model when skipped). */
  traces: d.ConformanceReport;
  /** The generated cases run, and the seeds they started at. */
  runs: number;
  seeds: number;
  /** What the generated cases made the service do. */
  coverage: PbtCoverage;
  /** The first difference, or null. */
  failure: string | null;
  /** The shrunk failing case as a traces file `conform` replays, or null. */
  counterexample: string | null;
  /**
   * The shell command that replays the counterexample through the model (`codegen --replay`),
   * which says whether the service or the generated core is wrong; null when no case failed.
   * `pbt` also prints it on stderr.
   */
  replay: string | null;
  shrinks: number;
  /** fast-check's seed of this run: rerun with it to generate the same cases. */
  seed: number;
}>;

/**
 * The conformance run, then the property: the traces through the model (a self-check of the
 * oracle at the traces' bound) and through the service; then `numRuns` generated cases
 * through the service, each a traces file of the model's answers that `conform` checks.
 */
export async function pbt(newPort: () => d.ConformancePort, lines: readonly string[], opts: PbtOptions = {}): Promise<PbtReport> {
  const text = lines.join("\n");
  const self = await d.conform(() => new ModelPort(), text);
  if (!self.ok) {
    throw new globalThis.Error(`rdra-ish pbt: the model fails the traces: ${self.error}`);
  }
  const all = seeds(lines);
  const ran = new Set<string>();
  let refusals = 0;
  let interleavings = 0;
  const envSeed = process.env["RDRA_PBT_SEED"];
  const seed = opts.seed ?? (envSeed === undefined || envSeed === "" ? globalThis.Date.now() ^ (globalThis.Math.random() * 0x100000000) : globalThis.Number(envSeed));
  const exhaustive = opts.skipTraces === true ? self : await d.conform(newPort, text);
  if (!exhaustive.ok) {
    const coverage: PbtCoverage = { ran: [], never: [], refusals, interleavings };
    return { traces: self.value, runs: 0, seeds: all.length, coverage, failure: `traces: ${exhaustive.error}`, counterexample: null, replay: null, shrinks: 0, seed };
  }
  const slots = opts.slots ?? 2;
  const prop = fc.asyncProperty(caseArbitrary(lines, opts), async ([start, steps]) => {
    const checked = await $check(newPort, start, steps, slots, ran);
    refusals += checked.refusals;
    interleavings += checked.interleavings;
    if (checked.failure !== null) {
      throw new globalThis.Error(checked.failure);
    }
  });
  const runs = opts.numRuns ?? globalThis.Number(process.env["RDRA_PBT_RUNS"] ?? "200");
  // fast-check 5 has no `fc.check`: a plugin, which 4.11 and later take, is given the same details.
  const reports: fc.RunDetails<[[Seed, Step[]]]>[] = [];
  let thrown: unknown;
  try {
    await fc.assert(prop, {
      numRuns: runs,
      seed,
      noDefaultPlugins: true, // the default plugins throw on a failure
      plugins: [() => ({ onAllRunsComplete: (details) => void reports.push(details) })],
    });
  } catch (e) {
    thrown = e;
  }
  const actions = globalThis.Object.keys(ACTIONS);
  const coverage: PbtCoverage = {
    ran: actions.filter((a) => ran.has(a)),
    never: actions.filter((a) => !ran.has(a)),
    refusals,
    interleavings,
  };
  const out = reports[0];
  if (out === undefined) {
    throw new globalThis.Error("rdra-ish pbt: fast-check reported no run; the property test needs fast-check 4.11 or later", { cause: thrown });
  }
  if (!out.failed || out.counterexample === null) {
    return { traces: exhaustive.value, runs: out.numRuns, seeds: all.length, coverage, failure: null, counterexample: null, replay: null, shrinks: 0, seed };
  }
  const [[start, steps]] = out.counterexample;
  const counterexample = await traces(start, steps, slots);
  const replay = `${REPLAY} <<'RDRA_CASE'\n${counterexample}RDRA_CASE`;
  const failure = out.errorInstance instanceof globalThis.Error ? out.errorInstance.message : globalThis.String(out.errorInstance);
  $stderr(`rdra-ish pbt: a generated case fails (seed ${seed}): ${failure}\nTo see whether the service or the generated core is wrong, replay it through the model:\n${replay}`);
  return { traces: exhaustive.value, runs: out.numRuns, seeds: all.length, coverage, failure, counterexample, replay, shrinks: out.numShrinks, seed };
}
"#;
