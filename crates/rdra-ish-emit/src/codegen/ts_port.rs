//! The TypeScript contracts, conformance port and harness: one `<UseCase>UseCase` type per use
//! case (function-property notation, so a narrower parameter does not pass), `StoreSnapshot`,
//! `ConformancePort` as their composition, and `conform`, which drives a port along the traces
//! `conformance::traces` writes. The contracts are async (`Promise<Result<..>>`): a TypeScript
//! service reads its store asynchronously; the Rust and Go ones are sync.

use super::conformance::{
    id_types, READS_OK, READS_REPORT, STORES_OK, STORES_REPORT, STORES_UNWRITTEN, TRACES_ENV,
    TRACES_FORMAT,
};
use super::ir::{
    ContractDecl, DomainModel, Field, FieldType, PortArg, PortDecl, PortMethod, Scalar, Track,
};
use super::probe::{Probe, ProbeWriter};
use super::service::reads_check::print::{reads_check, Places};
use super::string_literal;
use super::ts::{
    args_type, args_value, doc, doc1, field_type, local, or_null, property, rewrap, wrapped_type,
};

/// `(name, type)` per argument of a method's `prepare`, after the caller.
pub(super) fn params(m: &PortMethod) -> Vec<(String, String)> {
    m.passed()
        .map(|a| match a {
            PortArg::Id(a) | PortArg::Event(a) | PortArg::Choice(a) => {
                (local(&a.name), a.ty.clone())
            }
            PortArg::Input(i) => {
                let ty = wrapped_type(field_type(&i.ty), i.wrapped);
                (local(&i.name), or_null(ty, i.nullable))
            }
        })
        .collect()
}

/// The parameters of a member of the contract `c`: the caller, then `args` as one object.
fn member_params(c: &ContractDecl, args: &[(String, String)]) -> Vec<String> {
    let by = c.caller.iter().map(|caller| format!("by: {}", caller.name));
    let args = (!args.is_empty()).then(|| format!("args: {}", args_type(args)));
    by.chain(args).collect()
}

/// The contract types, one per use case with printed functions.
fn print_contracts(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    if port.contracts.is_empty() {
        return;
    }
    print_capabilities(domain, port, out);
    out.push_str("// ── Contracts: one per use case, which the service implements ──\n\n");
    for c in &port.contracts {
        let mut lines = vec![format!(
            "What a service offers for the use case {} \"{}\"{}: per action, `prepare*` loads its rows",
            c.usecase,
            c.label,
            c.site
                .as_ref()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default()
        )];
        lines.push("by id and returns what the core returns, writing nothing; `commit*` stores that result in".to_string());
        lines.push("one transaction, each row only where it still is what the result expects. Either returns".to_string());
        lines.push("an error and changes nothing when the use case does not run. Async: a TypeScript store is.".to_string());
        lines.extend(c.intent.iter().cloned());
        out.push_str(&doc(&lines, ""));
        // `readonly` members rather than `Readonly<{..}>`: tsc then names the contract in its
        // messages ("missing ... from type 'ShipUseCase'"), which `check --code` reads.
        out.push_str(&format!("export type {} = {{\n", c.name));
        for m in c.methods.iter().map(|&i| &port.methods[i]) {
            out.push_str(&doc1_indent(&format!(
                "Runs {} (the action {}).",
                m.usecase, m.action
            )));
            let ps = member_params(c, &params(m));
            let [prepare, commit] = method_names(m);
            out.push_str(&format!(
                "  readonly {prepare}: ({}) => Promise<Result<{}, {}>>;\n",
                ps.join(", "),
                m.write,
                c.error
            ));
            out.push_str(&format!(
                "  readonly {commit}: (write: {}) => Promise<Result<void, {}>>;\n",
                m.write, c.error
            ));
        }
        for e in &c.entries {
            out.push_str(&doc1_indent(&format!(
                "Runs the action {} of {} whole, by the ids of its rows: the generator prints no function for it, so the service writes it and keeps the obligations.",
                e.action, c.usecase
            )));
            let rows: Vec<(String, String)> = e
                .rows
                .iter()
                .map(|(n, ty)| (local(n), ty.clone()))
                .collect();
            let ps = member_params(c, &rows);
            out.push_str(&format!(
                "  readonly {}: ({}) => Promise<Result<void, {}>>;\n",
                entry_name(&e.name),
                ps.join(", "),
                c.error
            ));
        }
        out.push_str("};\n\n");
    }
}

/// The capability of each actor and the caller type of each use case (#337): a prepare or an
/// entry point takes the caller first, so code with no capability of an actor that performs
/// the use case cannot run it. A capability carries a module-private `unique symbol`, so an
/// object literal cannot stand in for one; its companion's `issue` is the only way to make one
/// without a type assertion.
fn print_capabilities(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    if domain.capabilities.is_empty() {
        return;
    }
    out.push_str("// ── Capabilities: who may run each use case ──\n\n");
    out.push_str(&doc1(
        "The brand of the capabilities: the module does not export it, so code outside cannot write one.",
    ));
    out.push_str("const $capability: unique symbol = Symbol(\"rdra-ish capability\");\n\n");
    for cap in &domain.capabilities {
        out.push_str(&doc(
            &[
                format!(
                    "The capability of the actor {} ({}): the use cases it performs take it.",
                    cap.actor, cap.label
                ),
                format!(
                    "Made only by `{}.issue()`, which the code calls once it has authenticated a {}; rdra-ish",
                    cap.name, cap.actor
                ),
                "does not check who calls it, and a type assertion (`as`) still forges one.".to_string(),
            ],
            "",
        ));
        let kind = string_literal(&super::type_ident(&cap.actor));
        out.push_str(&format!(
            "export type {} = Readonly<{{ kind: {kind}; [$capability]: true }}>;\n\n",
            cap.name
        ));
        out.push_str(&doc1(&format!(
            "Makes the capability of {}, for code that has authenticated one.",
            cap.actor
        )));
        out.push_str(&format!(
            "export const {0} = {{\n  issue: (): {0} => ({{ kind: {kind}, [$capability]: true }}),\n}} as const;\n\n",
            cap.name
        ));
    }
    for c in &port.contracts {
        let Some(caller) = &c.caller else {
            continue;
        };
        out.push_str(&doc1(&format!(
            "Who may run {}: an actor that performs it, by its capability.",
            c.usecase
        )));
        let caps: Vec<&str> = caller
            .actors
            .iter()
            .map(|&i| domain.capabilities[i].name.as_str())
            .collect();
        out.push_str(&format!(
            "export type {} = {};\n\n",
            caller.name,
            caps.join(" | ")
        ));
    }
}

/// The member of an entry point (#335): `run<Action>`.
pub(super) fn entry_name(name: &str) -> String {
    format!("run{name}")
}

/// A port method's two members: `prepare<Action>` and `commit<Action>`.
pub(super) fn method_names(m: &PortMethod) -> [String; 2] {
    [format!("prepare{}", m.name), format!("commit{}", m.name)]
}

/// The probe of `check --code` (docs/design/code-check.md): one line per contract, a function
/// that takes the service and returns it as the contract, so tsc reports a missing or
/// mistyped member on that line; and with `binding.conformance`, the conformance test, which
/// Node runs as it is (type stripping). In TypeScript `binding.service` is
/// `<import specifier>#<exported type>` and `binding.module` the domain file's specifier, both
/// relative to the probe; the `new` expression sees the service module as `service`.
pub(super) fn probe(domain: &DomainModel, binding: &super::ProbeBinding) -> Option<Probe> {
    let port = domain.port_with_contracts()?;
    let (specifier, ty) = binding.service.rsplit_once('#')?;
    let test = binding
        .conformance
        .as_ref()
        .filter(|_| domain.harness().is_some());
    // Type-only imports unless the test runs: the probe alone loads nothing.
    let import = if test.is_some() {
        "import"
    } else {
        "import type"
    };
    let mut w = ProbeWriter::new(
        "// Generated by rdra-ish codegen (experimental): the contract probe of `check --code`.",
    );
    w.line("// Never edited by hand: `rdra-ish codegen --code` writes it again. A type error on a");
    w.line("// use case's line is that use case not implemented by the service.");
    w.line(&format!(
        "{import} * as domain from {};",
        string_literal(&binding.module)
    ));
    w.line(&format!(
        "{import} * as service from {};",
        string_literal(specifier)
    ));
    let reads = (binding.reads.as_ref())
        .filter(|_| test.is_some() && binding.stores.is_some())
        .and_then(|(module, stores)| {
            let places = Places {
                domain: "domain.",
                reads: "reads.",
                db: binding.stores.as_deref()?,
            };
            let check = reads_check(super::Lang::TypeScript, domain, stores, &places)?;
            Some((module, check))
        });
    if let Some((module, _)) = &reads {
        w.line(&format!(
            "import * as reads from {};",
            string_literal(module)
        ));
    }
    let http = binding.http.as_ref().filter(|_| test.is_some());
    if let Some(http) = http {
        w.line(&format!(
            "import * as http from {};",
            string_literal(&http.file)
        ));
    }
    w.line("");
    w.line(&format!("type Service = service.{ty};"));
    w.line("");
    for c in &port.contracts {
        w.usecase(
            &format!(
                "export const _{} = (it: Service): domain.{} => it; // usecase {}",
                c.usecase, c.name, c.usecase
            ),
            c,
        );
    }
    if let Some((new, traces)) = test {
        w.line("");
        w.line(
            "// The service against the model's traces, by the generated harness. What it needs of",
        );
        w.line("// Node is declared here, so the probe builds with or without @types/node.");
        for line in probe_traces(traces) {
            // The cases are read whole.
            let line = match http {
                Some(_) if line.contains("exitCode") => {
                    w.line(&line);
                    "  readonly exit: (code: number) => never;".to_string()
                }
                Some(_) => line.replace(
                    "Readonly<{ createReadStream: (path: string) => unknown }>",
                    "Readonly<{ createReadStream: (path: string) => unknown; readFileSync: (path: string, encoding: \"utf8\") => string }>",
                ),
                None => line,
            };
            w.line(&line);
        }
        if let Some((_, check)) = &reads {
            for line in check.text.lines() {
                w.line(line);
            }
        }
        w.line(&format!(
            "domain.conform((): Service => {new}, traces).then("
        ));
        w.line("  (r) => {");
        w.line("    if (r.ok) {");
        w.line("      const { traces: t, calls, refusals, interleavings } = r.value;");
        w.line("      console.log(`rdra-ish conformance: ok ${t} traces, ${calls} calls, ${refusals} refusals, ${interleavings} interleavings`);");
        w.line("      console.log(domain.unimplementedLine(r.value));");
        w.line("    } else {");
        w.line("      console.error(`rdra-ish conformance: ${r.error}`);");
        w.line("      process.exitCode = 1;");
        w.line("    }");
        w.line("  },");
        let threw = |w: &mut ProbeWriter| {
            w.line("  (e: unknown) => {");
            w.line("    console.error(`rdra-ish conformance: the service threw: ${globalThis.String(e)}`);");
            w.line("    process.exitCode = 1;");
            w.line("  },");
        };
        threw(&mut w);
        match binding.stores.as_ref().filter(|_| domain.keeps_stores()) {
            None => {}
            Some(db) => {
                w.line(&format!(
                    ").then(async () => (process.env[{}] ? null : domain.{}({db}))).then(",
                    string_literal(TRACES_ENV),
                    super::ts::fn_name(&super::service::check_name(domain))
                ));
                w.line("  // Each store by itself, but not on a substitute's traces.");
                w.line("  (wrong) => {");
                w.line("    if (wrong === null) {");
                w.line("      return;");
                w.line("    }");
                w.line("    const [first] = wrong;");
                w.line("    if (first === undefined) {");
                w.line(&format!("      console.log(\"{STORES_OK}\");"));
                w.line(&format!(
                    "    }} else if (!wrong.some((w) => w.includes({}))) {{",
                    string_literal(STORES_UNWRITTEN)
                ));
                w.line("      console.error(wrong.join(\"\\n\"));");
                w.line(&format!(
                    "      console.error(`{STORES_REPORT}${{first}}`);"
                ));
                w.line("      process.exitCode = 1;");
                w.line("    }");
                w.line("  },");
                threw(&mut w);
                if let Some((_, check)) = &reads {
                    w.line(&format!(
                        ").then(async () => (process.env[{}] || process.exitCode ? null : checkReads())).then(",
                        string_literal(TRACES_ENV)
                    ));
                    w.line("  // Each declared read by itself.");
                    w.line("  (wrong) => {");
                    w.line("    if (wrong === null) {");
                    w.line("      return;");
                    w.line("    }");
                    w.line("    const [first] = wrong;");
                    w.line("    if (first === undefined) {");
                    w.line(&format!(
                        "      console.log(\"{READS_OK}{}\");",
                        check.covers
                    ));
                    w.line("    } else {");
                    w.line("      console.error(wrong.join(\"\\n\"));");
                    w.line(&format!("      console.error(`{READS_REPORT}${{first}}`);"));
                    w.line("      process.exitCode = 1;");
                    w.line("    }");
                    w.line("  },");
                    threw(&mut w);
                }
            }
        }
        if let Some(http) = http {
            http_check(&mut w, domain, http);
            threw(&mut w);
        }
        w.line(");");
    }
    Some(w.finish())
}

/// The lines of the conformance test that send the calls of the model to the service's handlers.
fn http_check(w: &mut ProbeWriter, domain: &DomainModel, http: &super::HttpBinding) {
    use super::http::HTTP_REPORT;
    let port = super::ts::fn_name(&super::service::port_name(domain));
    w.line(").then(async () => {");
    w.line("  // The calls of the model through the handlers, but not a substitute's.");
    w.line(&format!(
        "  if (process.env[{}] || process.exitCode) {{",
        string_literal(TRACES_ENV)
    ));
    w.line("    return null;");
    w.line("  }");
    w.line(&format!(
        "  const cases = process.getBuiltinModule(\"node:fs\").readFileSync({}, \"utf8\");",
        string_literal(&http.cases)
    ));
    w.line("  const open = () => {");
    w.line(&format!("    const db = {};", http.database));
    w.line(&format!("    return {{ db, port: domain.{port}(db) }};"));
    w.line("  };");
    let pages = match http.pages {
        true => "http.sendsPages",
        false => "null",
    };
    w.line(&format!(
        "  return domain.conformHttp(open, cases, http.setsClock, {pages}, http.status, http.send);"
    ));
    w.line("}).then(");
    w.line("  (sent) => {");
    w.line("    if (sent === null) {");
    w.line("      return;");
    w.line("    }");
    w.line("    if (sent.ok) {");
    w.line("      console.log(sent.value);");
    w.line("    } else {");
    w.line(&format!(
        "      console.error(`{HTTP_REPORT}\\n${{sent.error.join(\"\\n\")}}`);"
    ));
    w.line("      // A request with no answer may hold a connection, which keeps the process.");
    w.line("      process.exit(1);");
    w.line("    }");
    w.line("  },");
}

/// `Unimplemented` and `UnimplementedConformancePort` (docs/design/algebraic-codegen.md, "The
/// unimplemented port"): a class with every contract's member, and `seed` and `snapshot` with
/// the harness, each rejecting with `Unimplemented`, for a service class to extend while it is
/// unfinished. Members are properties, as a service's are, so a subclass overrides one with
/// its own arrow function.
fn print_unimplemented(port: &PortDecl, out: &mut String) {
    if port.contracts.is_empty() {
        return;
    }
    let ty = super::conformance::UNIMPLEMENTED_PORT;
    out.push_str("// ── Unfinished code: what it fails with ──\n\n");
    out.push_str(&doc(
        &[
            format!(
                "What the members of `{ty}` reject with: the service has not implemented the call"
            ),
            "yet. `conform` stops a trace at such a call and reports the calls by use case;"
                .to_string(),
            "`rdra-ish check --code=run` lists them, and `--deny-incomplete` fails on any."
                .to_string(),
        ],
        "",
    ));
    out.push_str("export class Unimplemented extends globalThis.Error {\n  constructor(member: string) {\n    super(`rdra-ish: not implemented: ${member}`);\n    this.name = \"Unimplemented\";\n  }\n}\n\n");
    out.push_str(
        "// ── The unimplemented port: extend it to build before every member exists ──\n\n",
    );
    out.push_str(&doc(
        &[
            format!(
                "The `prepare*` and `commit*` members of every contract{}, each rejecting with `Unimplemented`.",
                if port.harness { ", `seed`, and `snapshot`" } else { "" }
            ),
            "Extend it to build before every member exists: a member the service declares takes".to_string(),
            "the place of this one, and `check --code=run` reports each call that still reaches it.".to_string(),
            "An entry point's `run*` member is not here: the harness drives none, so the service".to_string(),
            "writes each.".to_string(),
        ],
        "",
    ));
    out.push_str(&format!("export class {ty} {{\n"));
    let member = |name: &str, ps: &[String], ret: &str| -> String {
        let ps: Vec<String> = ps.iter().map(|p| format!("_{p}")).collect();
        format!(
            "  readonly {name} = ({}): Promise<{ret}> => Promise.reject(new Unimplemented({}));\n",
            ps.join(", "),
            string_literal(name)
        )
    };
    for c in &port.contracts {
        for m in c.methods.iter().map(|&i| &port.methods[i]) {
            let [prepare, commit] = method_names(m);
            let ps = member_params(c, &params(m));
            out.push_str(&member(
                &prepare,
                &ps,
                &format!("Result<{}, {}>", m.write, c.error),
            ));
            out.push_str(&member(
                &commit,
                &[format!("write: {}", m.write)],
                &format!("Result<void, {}>", c.error),
            ));
        }
    }
    if port.harness {
        out.push_str(&member(
            "seed",
            &["rows: StoreSnapshot".to_string()],
            "void",
        ));
        out.push_str(&member("snapshot", &[], "StoreSnapshot"));
    }
    out.push_str("}\n\n");
}

/// The probe's declarations of what it needs of Node, and `traces`, which reads the traces
/// file line by line: a file past Node's longest string (about 512 MB) cannot be read whole.
pub(super) fn probe_traces(path: &str) -> Vec<String> {
    vec![
        "declare const process: {".to_string(),
        "  exitCode: number | undefined;".to_string(),
        "  readonly env: { readonly [name: string]: string | undefined };".to_string(),
        "  readonly getBuiltinModule: ((id: \"node:fs\") => Readonly<{ createReadStream: (path: string) => unknown }>) &".to_string(),
        "    ((id: \"node:readline\") => Readonly<{ createInterface: (options: Readonly<{ input: unknown; crlfDelay: number }>) => globalThis.AsyncIterable<string> }>);".to_string(),
        "};".to_string(),
        "declare const console: Readonly<{ log: (line: string) => void; error: (line: string) => void }>;".to_string(),
        format!(
            "const tracesPath = process.env[{}] || {};",
            string_literal(TRACES_ENV),
            string_literal(path)
        ),
        "const traces = (): globalThis.AsyncIterable<string> =>".to_string(),
        "  process.getBuiltinModule(\"node:readline\").createInterface({ input: process.getBuiltinModule(\"node:fs\").createReadStream(tracesPath), crlfDelay: Infinity });".to_string(),
    ]
}

fn doc1_indent(line: &str) -> String {
    doc(&[line.to_string()], "  ")
}

/// The contracts, and with `--conformance` the port and the harness.
/// `skeletons`: with the service layer, whose check of the stores reads decimals too.
pub(super) fn print_port(domain: &DomainModel, skeletons: bool, out: &mut String) {
    let Some(port) = &domain.port else {
        return;
    };
    print_contracts(domain, port, out);
    print_unimplemented(port, out);
    if !port.harness {
        return;
    }
    let mut p = String::new();
    let fields = print_snapshot(port, &mut p);
    print_port_trait(port, &mut p);
    print_conform(port, &fields, &mut p);
    print_calls(domain, port, &mut p);
    print_seed_rows(domain, port, &mut p);
    print_abstraction(domain, port, &mut p);

    // Only what a call, a row or the check of the stores uses, for `noUnusedLocals`.
    if p.contains("$confDecimal(") || (skeletons && super::service::checks_decimals(domain)) {
        p.push_str(CONF_DECIMAL);
    }
    for (name, text) in CONF_READERS {
        if p.contains(name) {
            p.push_str(text);
        }
    }
    out.push_str(&p);
}

/// The run marks and `StoreSnapshot`: everything a store holds, as the harness reads it.
/// Returns the snapshot's fields, `(property, row type)`.
fn print_snapshot(port: &PortDecl, p: &mut String) -> Vec<(String, String)> {
    p.push_str(
        "// ── Conformance: the port a finished service implements, and the harness that drives it ──\n\n",
    );
    for r in &port.runs {
        p.push_str(&doc1(&format!(
            "A run mark of {} on a {} row, as a store keeps it: the last step of the run that wrote the row.",
            r.usecase, r.entity
        )));
        p.push_str(&format!(
            "export type {} = Readonly<{{ id: {}; step: number }}>;\n\n",
            r.name, r.id_ty
        ));
    }
    p.push_str(&doc(
        &[
            "Everything a store holds, as the conformance harness reads it: the rows of each entity,".to_string(),
            "the pending run marks, and the events raised on rows that a triggered use case reads.".to_string(),
        ],
        "",
    ));
    let mut fields: Vec<(String, String)> = Vec::new();
    for e in &port.entities {
        fields.push((property(&e.field), e.ty.clone()));
    }
    for r in &port.runs {
        fields.push((property(&r.field), r.name.clone()));
    }
    for ev in &port.events {
        fields.push((property(&ev.field), ev.ty.clone()));
    }
    p.push_str("export type StoreSnapshot = Readonly<{\n");
    for (f, ty) in &fields {
        p.push_str(&format!("  {f}: readonly {ty}[];\n"));
    }
    p.push_str("}>;\n\n");
    fields
}

/// `ConformancePort`, what a finished service offers the harness, and `ConformanceReport`.
fn print_port_trait(port: &PortDecl, p: &mut String) {
    p.push_str(&doc(
        &[
            "What a finished service offers the conformance harness: `seed` empties the store and stores".to_string(),
            "the rows of a trace's initial state, `snapshot` returns everything it holds, and the".to_string(),
            "contract of every use case runs the calls.".to_string(),
        ],
        "",
    ));
    p.push_str("export type ConformancePort = Readonly<{\n  seed: (rows: StoreSnapshot) => Promise<void>;\n  snapshot: () => Promise<StoreSnapshot>;\n}>");
    for c in &port.contracts {
        p.push_str(&format!(" &\n  {}", c.name));
    }
    p.push_str(";\n\n");

    p.push_str(&doc(
        &[
            "What `conform` checked, and the calls that reached the unimplemented port, by action,"
                .to_string(),
            "with the number of traces stopped at one (a refused call does not stop its trace)."
                .to_string(),
        ],
        "",
    ));
    p.push_str("export type ConformanceReport = Readonly<{\n  traces: number;\n  calls: number;\n  refusals: number;\n  interleavings: number;\n  unimplemented: Readonly<Record<string, number>>;\n  stopped: number;\n}>;\n\n");
    p.push_str(&doc1(
        "The line `rdra-ish check --code=run` reads for the calls that reached the unimplemented port: `none` when none did.",
    ));
    p.push_str(&format!(
        "export function unimplementedLine(report: ConformanceReport): string {{\n  if (globalThis.Object.keys(report.unimplemented).length === 0) {{\n    return `${{{0}}} none`;\n  }}\n  const calls = globalThis.Object.keys(report.unimplemented).sort().map((a) => `${{a}} ${{report.unimplemented[a] ?? 0}}`);\n  return `${{{0}}} ${{report.stopped}} traces stopped; ${{calls.join(\", \")}}`;\n}}\n\n",
        string_literal(super::conformance::UNIMPLEMENTED_REPORT)
    ));
}

/// `conform`, which drives a fresh port per trace, and the helpers it shares with every model.
/// `fields` are the snapshot's, as `print_snapshot` returns them.
fn print_conform(port: &PortDecl, fields: &[(String, String)], p: &mut String) {
    // A prepared write of any use case.
    p.push_str("type $ConfWrite =\n");
    if port.methods.is_empty() {
        p.push_str("  never;\n\n");
    } else {
        p.push_str(&super::ts::union(port.methods.iter().map(|m| {
            (
                format!(
                    "Readonly<{{ action: {}; write: {} }}>",
                    string_literal(&m.action),
                    m.write
                ),
                String::new(),
            )
        })));
        p.push('\n');
    }

    p.push_str(&format!(
        r##"/**
 * Drives a fresh port per trace along `traces` (the file `codegen --conformance` writes): seeds
 * each trace's initial state, makes each call, and after each compares what the store holds with
 * the state the model reaches. A call the model refuses must return an error and change nothing,
 * and so must a commit whose rows another call changed after its prepare. Returns the first
 * difference. `traces` is the file's text, or a function that reads its lines (a file too large
 * for one string: `readline` over `createReadStream`).
 */
export async function conform(newPort: () => ConformancePort, traces: string | (() => globalThis.AsyncIterable<string>)): Promise<Result<ConformanceReport, string>> {{
  const stale: Result<never, string> = {{ ok: false, error: "not a traces file of this version: generate the code and the traces again" }};
  const states = new Map<string, string[]>();
  let defining: string[] | null = null;
  let report: ConformanceReport = {{ traces: 0, calls: 0, refusals: 0, interleavings: 0, unimplemented: {{}}, stopped: 0 }};
  let stopped = false;
  const count = (call: readonly string[]): void => {{
    const action = call[0] ?? "";
    report = {{ ...report, unimplemented: {{ ...report.unimplemented, [action]: (report.unimplemented[action] ?? 0) + 1 }} }};
  }};
  const stop = (call: readonly string[]): void => {{
    count(call);
    report = {{ ...report, stopped: report.stopped + 1 }};
    stopped = true;
  }};
  let port: ConformancePort | null = null;
  let seed = $confEmpty();
  let want: readonly string[] = [];
  let n = 0;
  for await (const line of typeof traces === "string" ? traces.split("\n") : traces()) {{
    n++;
    if (n === 1) {{
      if (line.trimEnd() !== {format}) {{
        return stale;
      }}
      continue;
    }}
    const toks = line.split(/\s+/).filter((t) => t !== "");
    const [kind, ...rest] = toks;
    const at = (what: string): Result<never, string> => ({{ ok: false, error: `traces line ${{n}}: ${{what}}` }});
    if (kind === undefined || kind === "#") {{
      continue;
    }}
    const state = (id: string | undefined): readonly string[] | undefined => (id === undefined ? undefined : states.get(id));
    if (stopped && "RGCXI".includes(kind)) {{
      continue;
    }}
    switch (kind) {{
      case "S": {{
        const id = rest[0];
        if (id === undefined) {{
          return at("a state without a number");
        }}
        defining = [];
        states.set(id, defining);
        break;
      }}
      case "A": {{
        if (defining === null) {{
          return at("a row outside a state");
        }}
        defining.push(rest.join(" "));
        break;
      }}
      case "T": {{
        const s = state(rest[0]);
        if (s === undefined) {{
          return at("names no state defined above");
        }}
        want = s;
        port = newPort();
        seed = $confEmpty();
        stopped = false;
        report = {{ ...report, traces: report.traces + 1 }};
        break;
      }}
      case "R": {{
        const row = $confSeedRow(seed, rest);
        if (!row.ok) {{
          return at(row.error);
        }}
        seed = row.value;
        break;
      }}
      case "G": {{
        if (port === null) {{
          return at("seeding outside a trace");
        }}
        await port.seed(seed);
        const diff = $confCompare($confAbstract(await port.snapshot()), want, "after seeding the initial state");
        if (diff !== null) {{
          return at(diff);
        }}
        break;
      }}
      case "C": {{
        const next = state(rest[0]);
        if (next === undefined) {{
          return at("names no state defined above");
        }}
        const call = rest.slice(1);
        if (port === null) {{
          return at("a call outside a trace");
        }}
        const ran = await $confRun(port, call);
        if (!ran.ok) {{
          return at(ran.error);
        }}
        if (!ran.value.ok && ran.value.error === $confUnimplemented) {{
          stop(call);
          continue;
        }}
        if (!ran.value.ok) {{
          return at($confRefused(call, ran.value.error));
        }}
        const diff = $confCompare($confAbstract(await port.snapshot()), next, `after \`${{call.join(" ")}}\``);
        if (diff !== null) {{
          return at(diff);
        }}
        want = next;
        report = {{ ...report, calls: report.calls + 1 }};
        break;
      }}
      case "X": {{
        const [kind, ...call] = rest;
        if (port === null || kind === undefined) {{
          return at("a call outside a trace");
        }}
        const ran = await $confRun(port, call);
        if (!ran.ok) {{
          return at(ran.error);
        }}
        if (!ran.value.ok && ran.value.error === $confUnimplemented) {{
          count(call);
          continue;
        }}
        if (ran.value.ok) {{
          return at(`the model refuses \`${{call.join(" ")}}\` here, and the service ran it`);
        }}
        const got = $confKind(ran.value.error);
        if (got === "StoreFailed") {{
          return at($confRefused(call, ran.value.error));
        }}
        if (kind !== "-" && got !== kind) {{
          return at(`the model refuses \`${{call.join(" ")}}\` here with ${{kind}}, and the service refused it with ${{got}}`);
        }}
        const diff = $confCompare($confAbstract(await port.snapshot()), want, `after the refused \`${{call.join(" ")}}\``);
        if (diff !== null) {{
          return at(diff);
        }}
        report = {{ ...report, refusals: report.refusals + 1 }};
        break;
      }}
      case "I": {{
        const next = state(rest[0]);
        if (next === undefined) {{
          return at("names no state defined above");
        }}
        const split = rest.indexOf("|");
        if (split < 0) {{
          return at("an interleaving without `|`");
        }}
        const first = rest.slice(1, split);
        const second = rest.slice(split + 1);
        if (port === null) {{
          return at("a call outside a trace");
        }}
        const early = await $confPrepare(port, first);
        if (!early.ok) {{
          return at(early.error);
        }}
        if (!early.value.ok && early.value.error === $confUnimplemented) {{
          stop(first);
          continue;
        }}
        if (!early.value.ok) {{
          return at($confRefused(first, early.value.error));
        }}
        const ran = await $confRun(port, second);
        if (!ran.ok) {{
          return at(ran.error);
        }}
        if (!ran.value.ok && ran.value.error === $confUnimplemented) {{
          stop(second);
          continue;
        }}
        if (!ran.value.ok) {{
          return at($confRefused(second, ran.value.error));
        }}
        const between = $confCompare($confAbstract(await port.snapshot()), next, `after \`${{second.join(" ")}}\``);
        if (between !== null) {{
          return at(between);
        }}
        const late = await $confCommit(port, early.value.value);
        if (!late.ok && late.error === $confUnimplemented) {{
          stop(first);
          continue;
        }}
        if (late.ok) {{
          return at(`the service committed \`${{first.join(" ")}}\`, prepared before \`${{second.join(" ")}}\` changed a row it writes: the write must be conditional on what the row was`);
        }}
        if ($confKind(late.error) === "StoreFailed") {{
          return at($confRefused(first, late.error));
        }}
        const diff = $confCompare($confAbstract(await port.snapshot()), next, `after the refused commit of \`${{first.join(" ")}}\``);
        if (diff !== null) {{
          return at(diff);
        }}
        want = next;
        report = {{ ...report, interleavings: report.interleavings + 1 }};
        break;
      }}
      default:
        return at(`unknown record ${{kind}}`);
    }}
  }}
  return n === 0 ? stale : {{ ok: true, value: report }};
}}

/** The refusal `$confTry` turns a rejection with `Unimplemented` into. */
const $confUnimplemented: unique symbol = Symbol("rdra-ish unimplemented port");

function $confEmpty(): StoreSnapshot {{
  return {{ {empty} }};
}}

/** An error value as one line. */
function $confShow(error: unknown): string {{
  return globalThis.JSON.stringify(error) ?? "an error";
}}

/** The store against the model's state, both as sorted sets of lines: what one holds and the other does not, or null. */
function $confCompare(got: readonly string[], want: readonly string[], when: string): string | null {{
  const g = [...new Set(got)].sort();
  const w = [...new Set(want)].sort();
  if (g.length === w.length && g.every((line, i) => line === w[i])) {{
    return null;
  }}
  let out = `${{when}}, the store differs from the model:`;
  for (const line of w.filter((l) => !g.includes(l))) {{
    out += `\n  model only: ${{line}}`;
  }}
  for (const line of g.filter((l) => !w.includes(l))) {{
    out += `\n  store only: ${{line}}`;
  }}
  return out;
}}

/** What is wrong when the service did not run `call`, which the model runs: a refusal, or, for a StoreFailed, a failure of the service. */
function $confRefused(call: readonly string[], error: unknown): string {{
  return $confKind(error) === "StoreFailed"
    ? `the service failed on \`${{call.join(" ")}}\`: ${{$confShow(error)}}`
    : `the model runs \`${{call.join(" ")}}\` here, and the service refused it: ${{$confShow(error)}}`;
}}

/** The kind of a refusal: the `kind` of the error the service returned. */
function $confKind(error: unknown): string {{
  return typeof error === "object" && error !== null && "kind" in error && typeof error.kind === "string" ? error.kind : "an error of no kind";
}}

/** Prepares and commits a call: an error when the call cannot be read, else what the service returned. */
async function $confRun(port: ConformancePort, call: readonly string[]): Promise<Result<Result<void, unknown>, string>> {{
  const prepared = await $confPrepare(port, call);
  if (!prepared.ok) {{
    return prepared;
  }}
  if (!prepared.value.ok) {{
    return {{ ok: true, value: prepared.value }};
  }}
  return {{ ok: true, value: await $confCommit(port, prepared.value.value) }};
}}

/** The value at `values[i]`, read by `read`. */
function $confArg<T>(values: readonly string[], i: number, read: (text: string) => Result<T, string>): Result<T, string> {{
  const text = values[i];
  return text === undefined ? {{ ok: false, error: "too few values" }} : read(text);
}}

"##,
        format = string_literal(TRACES_FORMAT),
        empty = fields
            .iter()
            .map(|(f, _)| format!("{f}: []"))
            .collect::<Vec<_>>()
            .join(", "),
    ));
}

/// The calls: `$confPrepare` reads a call's values and prepares it; `$confCommit` commits it.
fn print_calls(domain: &DomainModel, port: &PortDecl, p: &mut String) {
    // A model whose every action is an entry point has no call: the harness names none.
    if port.methods.is_empty() {
        p.push_str("async function $confPrepare(_port: ConformancePort, call: readonly string[]): Promise<Result<Result<$ConfWrite, unknown>, string>> {\n  const [action] = call;\n  return { ok: false, error: `no use case ${action ?? \"\"} in this port` };\n}\n\n");
        p.push_str("function $confCommit(_port: ConformancePort, w: $ConfWrite): Promise<Result<void, unknown>> {\n  return assertNever(w);\n}\n\n");
        return;
    }
    // The calls.
    p.push_str(
        r##"/** What the service returned, or `$confUnimplemented` when it rejected with `Unimplemented`. */
function $confTry<T>(f: () => Promise<Result<T, unknown>>): Promise<Result<T, unknown>> {
  return f().then(undefined, (e: unknown): Result<T, unknown> | Promise<never> => (e instanceof Unimplemented ? { ok: false, error: $confUnimplemented } : Promise.reject(e)));
}

"##,
    );
    for a in port.methods.iter().flat_map(PortMethod::args) {
        for id in id_types(domain, &a) {
            print_key_reader(domain, id, p);
        }
    }
    p.push_str("async function $confPrepare(port: ConformancePort, call: readonly string[]): Promise<Result<Result<$ConfWrite, unknown>, string>> {\n");
    let from = p.len();
    p.push_str("  const [action, ...values] = call;\n  switch (action) {\n");
    for (k, m) in port.methods.iter().enumerate() {
        p.push_str(&format!("    case {}: {{\n", string_literal(&m.action)));
        let mut given = Vec::new();
        // The harness runs each call as the first actor that performs the use case.
        if let Some(caller) = port
            .contracts
            .iter()
            .find(|c| c.methods.contains(&k))
            .and_then(|c| c.caller.as_ref())
        {
            given.push(format!(
                "{}.issue()",
                domain.capabilities[caller.actors[0]].name
            ));
        }
        let mut i = 0usize;
        // The arguments of a trace that the port does not take.
        let skipped = std::cell::Cell::new(0usize);
        let mut arg = |p: &mut String, reader: String| -> String {
            i += skipped.take();
            let name = format!("$a{i}");
            p.push_str(&format!(
                "      const {name} = $confArg(values, {i}, {reader});\n      if (!{name}.ok) {{\n        return {name};\n      }}\n"
            ));
            i += 1;
            format!("{name}.value")
        };
        let mut args = Vec::new();
        let mut names = params(m).into_iter().map(|(name, _)| name);
        for a in m.args() {
            if a.named_by().is_some() {
                skipped.set(skipped.get() + 1);
                continue;
            }
            let name = names
                .next()
                .expect("each argument that is passed has a name");
            let value = match a {
                PortArg::Id(a) => arg(&mut *p, reader(domain, &FieldType::Id(a.ty.clone()), false)),
                PortArg::Event(a) => {
                    let event = domain.events.iter().find(|e| e.name == a.ty);
                    let mut parts = vec![format!("kind: {}", string_literal(&a.ty))];
                    for f in event.map(|e| e.fields.clone()).unwrap_or_default() {
                        let v = arg(
                            &mut *p,
                            reader(domain, &FieldType::Id(f.id_ty.clone()), false),
                        );
                        parts.push(format!("{}: {v}", property(&f.name)));
                    }
                    format!("{{ {} }}", parts.join(", "))
                }
                PortArg::Input(i) => {
                    let v = arg(&mut *p, reader(domain, &i.ty, i.nullable));
                    rewrap(v, i.nullable, false, i.wrapped)
                }
                PortArg::Choice(a) => arg(
                    &mut *p,
                    reader(domain, &FieldType::Enum(a.ty.clone()), false),
                ),
            };
            args.push((name, value));
        }
        given.extend((!args.is_empty()).then(|| args_value(&args)));
        p.push_str(&format!(
            "      const r = await $confTry(() => port.{}({}));\n      return {{ ok: true, value: r.ok ? {{ ok: true, value: {{ action: {}, write: r.value }} }} : r }};\n    }}\n",
            method_names(m)[0],
            given.join(", "),
            string_literal(&m.action)
        ));
    }
    p.push_str("    default:\n      return { ok: false, error: `no use case ${action ?? \"\"} in this port` };\n  }\n}\n\n");
    // No use case may take a value.
    if !p[from..].contains("(values, ") {
        let text = p[from..].replacen("[action, ...values]", "[action]", 1);
        p.replace_range(from.., &text);
    }

    p.push_str("function $confCommit(port: ConformancePort, w: $ConfWrite): Promise<Result<void, unknown>> {\n  const action = w.action;\n  switch (action) {\n");
    for m in &port.methods {
        p.push_str(&format!(
            "    case {}:\n      return $confTry(() => port.{}(w.write));\n",
            string_literal(&m.action),
            method_names(m)[1]
        ));
    }
    p.push_str("    default:\n      return assertNever(action);\n  }\n}\n\n");
}

/// `$confSeedRow`: the rows of an initial state.
fn print_seed_rows(domain: &DomainModel, port: &PortDecl, p: &mut String) {
    // The rows of an initial state.
    p.push_str("function $confSeedRow(seed: StoreSnapshot, toks: readonly string[]): Result<StoreSnapshot, string> {\n");
    p.push_str("  const [entity, ...values] = toks;\n  switch (entity) {\n");
    for e in &port.entities {
        p.push_str(&format!("    case {}: {{\n", string_literal(&e.entity)));
        let mut parts = Vec::new();
        for (i, f) in e.columns.iter().enumerate() {
            p.push_str(&format!(
                "      const $a{i} = $confArg(values, {i}, {});\n      if (!$a{i}.ok) {{\n        return $a{i};\n      }}\n",
                reader(domain, &f.ty, f.nullable)
            ));
            parts.push(format!("{}: $a{i}.value", property(&f.wire)));
        }
        let field = property(&e.field);
        p.push_str(&format!(
            "      return {{ ok: true, value: {{ ...seed, {field}: [...seed.{field}, {{ {} }}] }} }};\n    }}\n",
            parts.join(", ")
        ));
    }
    p.push_str("    default:\n      return { ok: false, error: `no entity ${entity ?? \"\"} in this port` };\n  }\n}\n\n");
}

/// The id of type `id_ty` at `place`, in a template literal, as the harness compares it: a key over
/// several columns is its columns, joined by `,`, and a decimal number has no zeros that do not count.
fn compared_id(domain: &DomainModel, id_ty: &str, place: &str) -> String {
    match domain.id_parts(id_ty) {
        Some(parts) => parts
            .iter()
            .map(|f| {
                let place = format!("{place}.{}", property(&f.wire));
                format!("${{{}}}", compared(domain, &f.ty, place))
            })
            .collect::<Vec<_>>()
            .join(","),
        None => format!(
            "${{{}}}",
            compared(domain, &FieldType::Id(id_ty.to_string()), place.to_string())
        ),
    }
}

/// The value at `place` as the harness compares it.
fn compared(domain: &DomainModel, ty: &FieldType, place: String) -> String {
    if domain.is_decimal(ty) {
        format!("$confDecimal({place})")
    } else {
        place
    }
}

/// `$confDecimal`, which the abstraction and the check of the stores read a decimal by.
pub(super) const CONF_DECIMAL: &str = "/** The text of a number without the zeros that do not count: a database may give `1` back as `1.00`. */\nconst $confDecimal = (text: string | null): string | null => (text?.includes(\".\") ? text.replace(/\\.?0+$/, \"\") : text);\n\n";

/// `$confAbstract`: the store as the traces spell a state.
pub(super) fn print_abstraction(domain: &DomainModel, port: &PortDecl, p: &mut String) {
    // The abstraction.
    p.push_str(&doc(
        &[
            "The store as the traces spell a state: one line per row with the columns the model"
                .to_string(),
            "tracks, per pending run mark, and per raise a triggered use case reads.".to_string(),
        ],
        "",
    ));
    p.push_str("function $confAbstract(s: StoreSnapshot): readonly string[] {\n  const out: string[] = [];\n");
    for e in &port.entities {
        let id: Vec<String> = e
            .key
            .parts
            .iter()
            .map(|f| {
                let place = format!("row.{}", property(&f.wire));
                format!("${{{}}}", compared(domain, &f.ty, place))
            })
            .collect();
        let mut line = format!("{} {}", e.entity, id.join(","));
        for (field, how) in &e.tracked {
            line.push_str(&format!(
                " {}=${{{}}}",
                field.wire,
                abstracted(domain, field, *how)
            ));
        }
        p.push_str(&format!(
            "  for (const row of s.{}) {{\n    out.push(`{}`);\n  }}\n",
            property(&e.field),
            line
        ));
    }
    for r in &port.runs {
        p.push_str(&format!(
            "  for (const m of s.{}) {{\n    out.push(`mark {} {} {} ${{m.step}}`);\n  }}\n",
            property(&r.field),
            r.usecase,
            r.entity,
            compared_id(domain, &r.id_ty, "m.id")
        ));
    }
    for ev in &port.events {
        let tracked: Vec<_> = ev.ids.iter().filter(|(_, t)| *t).collect();
        if tracked.is_empty() {
            continue;
        }
        p.push_str(&format!(
            "  for (const ev of s.{}) {{\n",
            property(&ev.field)
        ));
        for (field, _) in tracked {
            p.push_str(&format!(
                "    out.push(`raised {} {} {}`);\n",
                ev.ty,
                field.entity,
                compared_id(
                    domain,
                    &field.id_ty,
                    &format!("ev.{}", property(&field.name))
                )
            ));
        }
        p.push_str("  }\n");
    }
    p.push_str("  return out;\n}\n\n");
}

/// The readers of the traces' text that only some ports use.
const CONF_READERS: [(&str, &str); 4] = [
    (
        "$confText",
        r#"/** A reader of the traces' text through a parser of values. */
function $confText<T>(parse: (value: unknown) => Result<T, InvalidValue>): (text: string) => Result<T, string> {
  return (text) => {
    const r = parse(text);
    return r.ok ? r : { ok: false, error: `${text}: ${r.error.type}: ${r.error.reason}` };
  };
}

"#,
    ),
    (
        "$confNum",
        r#"/** A reader of an integer in the traces' text through a parser of values. */
function $confNum<T>(parse: (value: unknown) => Result<T, InvalidValue>): (text: string) => Result<T, string> {
  return (text) => {
    if (!/^-?[0-9]+$/.test(text)) {
      return { ok: false, error: `not an integer: ${text}` };
    }
    const r = parse(globalThis.Number(text));
    return r.ok ? r : { ok: false, error: `${text}: ${r.error.type}: ${r.error.reason}` };
  };
}

"#,
    ),
    (
        "$confBool",
        r#"function $confBool(text: string): Result<boolean, string> {
  return text === "true" ? { ok: true, value: true } : text === "false" ? { ok: true, value: false } : { ok: false, error: `not a bool: ${text}` };
}

"#,
    ),
    (
        "$confNullable",
        r#"/** A reader that takes `~` as null. */
function $confNullable<T>(read: (text: string) => Result<T, string>): (text: string) => Result<T | null, string> {
  return (text) => (text === "~" ? { ok: true, value: null } : read(text));
}

"#,
    ),
];

/// `$conf<Id>`: the reader of an id of a key over several columns, one value in the traces: its
/// columns, joined by `,`. Nothing for another id, or one printed already.
fn print_key_reader(domain: &DomainModel, id: &str, p: &mut String) {
    let head = format!("function $conf{id}(text: string)");
    let Some(parts) = domain.id_parts(id).filter(|_| !p.contains(&head)) else {
        return;
    };
    p.push_str(&format!(
        "{head}: Result<{id}, string> {{\n  const values = text.split(\",\");\n"
    ));
    let mut fields = Vec::new();
    for (i, f) in parts.iter().enumerate() {
        p.push_str(&format!(
            "  const $a{i} = $confArg(values, {i}, {});\n  if (!$a{i}.ok) {{\n    return $a{i};\n  }}\n",
            reader(domain, &f.ty, f.nullable)
        ));
        fields.push(format!("{}: $a{i}.value", property(&f.wire)));
    }
    p.push_str(&format!(
        "  return {{ ok: true, value: {{ {} }} }};\n}}\n\n",
        fields.join(", ")
    ));
}

/// The reader of a value of `ty` from the traces' text: `(text: string) => Result<T, string>`.
pub(super) fn reader(domain: &DomainModel, ty: &FieldType, nullable: bool) -> String {
    let read = match ty {
        FieldType::Scalar(Scalar::Int) => "$confNum($int)".to_string(),
        FieldType::Scalar(Scalar::Bool) => "$confBool".to_string(),
        FieldType::Scalar(Scalar::String) => "$confText($string)".to_string(),
        FieldType::Scalar(s) => format!("$confText({}.parse)", s.name()),
        FieldType::Enum(name) => format!("$confText({name}.parse)"),
        FieldType::Id(name) if domain.id_parts(name).is_some() => format!("$conf{name}"),
        FieldType::Id(name) => {
            let repr = domain.id_repr(name);
            if repr == Scalar::Int {
                format!("$confNum({name}.parse)")
            } else {
                format!("$confText({name}.parse)")
            }
        }
    };
    if nullable {
        format!("$confNullable({read})")
    } else {
        read
    }
}

/// The tracked column `field` of `row`, abstracted as the model holds it.
fn abstracted(domain: &DomainModel, field: &Field, how: Track) -> String {
    let place = format!("row.{}", property(&field.wire));
    let value = compared(domain, &field.ty, place.clone());
    match (how, field.nullable) {
        (Track::Presence, true) => format!("{place} === null ? \"~\" : \"+\""),
        (Track::Presence, false) => "\"+\"".to_string(),
        (Track::Exact, true) => format!("{place} === null ? \"~\" : {value}"),
        (Track::Exact, false) => value,
    }
}
