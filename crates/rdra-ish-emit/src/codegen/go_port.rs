//! The Go conformance port and harness: `StoreSnapshot`, `ConformancePort`, and `Conform`,
//! which drives a port along the traces `conformance::traces` writes.

use super::conformance::{
    id_types, READS_OK, READS_REPORT, STORES_OK, STORES_REPORT, STORES_UNWRITTEN, TRACES_ENV,
    TRACES_FORMAT,
};
use super::go::{doc, field_type, local, struct_decl, wrapped_type, Line};
use super::ir::{
    DomainModel, Field, FieldType, PortArg, PortDecl, PortMethod, Scalar, Track, SENSITIVE_OF,
};
use super::service::reads_check::print::{reads_check, Places};
use super::{string_literal, type_ident};

/// The first parameter of every method that reaches the store: a caller's deadline and
/// cancellation get to the store's client through it.
const CONTEXT: &str = "ctx context.Context";

/// The packages the harness imports.
pub(super) const IMPORTS: [&str; 5] = ["errors", "fmt", "sort", "strconv", "strings"];

/// `Issue<Actor>Capability`.
pub(super) fn issue(domain: &DomainModel, cap: &super::ir::CapabilityDecl) -> String {
    super::go::derived(domain, &format!("go:issue:{}", cap.actor), || {
        format!("Issue{}", cap.name)
    })
}

/// The unexported method that makes a capability a caller of `caller`.
fn caller_marker(caller: &super::ir::CallerDecl) -> String {
    format!("is{}", caller.name)
}

/// The capability of each actor and the caller interface of each use case (#337): a prepare
/// or an entry point takes the caller first, so code that holds no capability of an actor that
/// performs the use case does not compile. A capability is a struct with an unexported field:
/// only `Issue<Actor>Capability` makes a valid one. Go lets code outside the package write
/// the zero value, which `Valid` reports false for, and a nil caller; `CallerValid` refuses
/// both, and a service calls it.
fn print_capabilities(domain: &DomainModel, port: &super::ir::PortDecl, out: &mut String) {
    if domain.capabilities.is_empty() {
        return;
    }
    let valid = super::go::derived(domain, "go:callervalid", || "CallerValid".to_string());
    out.push_str("// ── Capabilities: who may run each use case ──\n\n");
    for cap in &domain.capabilities {
        let issue = issue(domain, cap);
        out.push_str(&doc(
            &cap.name,
            &[
                format!(
                    "is the capability of the actor {} ({}): the use cases it performs take it.",
                    cap.actor,
                    super::one_line(&cap.label)
                ),
                format!("Only {issue} makes a valid one, which the code calls once it has authenticated a {}; rdra-ish does not check who calls it. Go lets code outside this package write the zero value, {}{{}}: it is not valid (Valid reports false), and {valid} refuses it.", cap.actor, cap.name),
            ],
            "",
        ));
        out.push_str(&struct_decl(
            &cap.name,
            &[Line::Cells(vec!["issued".into(), "bool".into()])],
        ));
        out.push_str(&format!(
            "// {issue} returns the capability, for code that has authenticated a {1}.\nfunc {issue}() {0} {{\n\treturn {0}{{issued: true}}\n}}\n\n",
            cap.name, cap.actor
        ));
        out.push_str(&format!(
            "// Valid reports whether {issue} made the capability: the zero value is not valid.\nfunc (c {}) Valid() bool {{\n\treturn c.issued\n}}\n\n",
            cap.name
        ));
    }
    out.push_str(&format!(
        "// {valid} reports whether by is a capability an Issue function made: false for a nil caller\n// and for the zero value of a capability. A service refuses a call whose caller is not valid.\nfunc {valid}(by interface{{ Valid() bool }}) bool {{\n\treturn by != nil && by.Valid()\n}}\n\n"
    ));
    for c in &port.contracts {
        let Some(caller) = &c.caller else {
            continue;
        };
        let caps: Vec<&str> = caller
            .actors
            .iter()
            .map(|&i| domain.capabilities[i].name.as_str())
            .collect();
        out.push_str(&format!(
            "// {} is who may run {}: the capability of an actor that performs it ({}).\n// A capability of another actor does not implement it, so a call with one does not compile.\ntype {0} interface {{\n\t// Valid reports whether the capability was issued.\n\tValid() bool\n\t{}()\n}}\n\n",
            caller.name,
            c.usecase,
            caps.join(", "),
            caller_marker(caller)
        ));
        for cap in &caps {
            out.push_str(&format!(
                "func ({cap}) {}() {{}}\n\n",
                caller_marker(caller)
            ));
        }
    }
}

/// One interface per use case (docs/design/code-check.md, decision 6): the prepare and commit
/// methods of its actions. A service implements each; the probe names each.
fn print_contracts(domain: &DomainModel, port: &super::ir::PortDecl, out: &mut String) {
    if port.contracts.is_empty() {
        return;
    }
    print_capabilities(domain, port, out);
    out.push_str("// ── Contracts: one per use case, which the service implements ──\n\n");
    for c in &port.contracts {
        let at = c
            .site
            .as_ref()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        let mut lines = vec![
                format!("is the use case {}{at}: {}.", c.usecase, super::one_line(&c.label)),
                format!("Each action is two calls: Prepare* loads its rows by id and calls the dispatcher or transition function, writing nothing; the matching Commit* stores the rows, marks, and events the result holds in one transaction, each row only where it still is what the result's <Row>Expected names. Either returns an error, a *{} where the use case does not run, and changes nothing then.", c.error),
            ];
        lines.extend(c.intent.iter().cloned());
        out.push_str(&doc(&c.name, &lines, ""));
        out.push_str(&format!("type {} interface {{\n", c.name));
        let first = first_params(c);
        for &i in &c.methods {
            let m = &port.methods[i];
            let [prepare, commit] = method_names(m);
            out.push_str(&format!(
                "\t// {prepare} loads the rows of {} (the action {}) and runs it, writing nothing.\n\t{prepare}({}) ({}, error)\n",
                m.usecase,
                m.action,
                first.iter().cloned().chain(params(m)).collect::<Vec<_>>().join(", "),
                m.write
            ));
            out.push_str(&format!(
                "\t// {commit} stores what {prepare} returned in one transaction.\n\t{commit}({CONTEXT}, write {}) error\n",
                m.write
            ));
        }
        for e in &c.entries {
            out.push_str(&format!(
                "\t// {} runs the action {} of {} whole, by the ids of its rows: the generator prints no\n\t// function for it, so the service writes it and keeps the obligations.\n\t{0}({}) error\n",
                entry_name(&e.name),
                e.action,
                c.usecase,
                first.iter().cloned().chain(entry_params(e)).collect::<Vec<_>>().join(", ")
            ));
        }
        out.push_str("}\n\n");
    }
}

/// The parameters a contract's `Prepare*` and `Run*` take before the call's own: the context
/// and, where actors perform the use case, the caller.
pub(super) fn first_params(c: &super::ir::ContractDecl) -> Vec<String> {
    let by = c.caller.iter().map(|caller| format!("by {}", caller.name));
    std::iter::once(CONTEXT.to_string()).chain(by).collect()
}

/// `ErrUnimplemented` and `UnimplementedConformancePort` (docs/design/algebraic-codegen.md,
/// "The unimplemented port"): every contract's method, and `Seed` and `Snapshot` with the
/// harness, returning the sentinel, for a service to embed while it is unfinished.
fn print_unimplemented(port: &PortDecl, out: &mut String) {
    if port.contracts.is_empty() && !port.harness {
        return;
    }
    let ty = super::conformance::UNIMPLEMENTED_PORT;
    out.push_str(
        "// ── The unimplemented port: embed it to build before every method exists ──\n\n",
    );
    out.push_str(&format!(
        "// ErrUnimplemented is what the methods of {ty} return: the service has not\n// implemented the call yet. Conform stops a trace at such a call and reports the calls by use\n// case; `rdra-ish check --code=run` lists them, and --deny-incomplete fails on any.\nvar ErrUnimplemented = errors.New(\"rdra-ish: not implemented\")\n\n"
    ));
    let lines = [
        format!(
            "has every Prepare and Commit method of the contracts{}, each returning ErrUnimplemented.",
            if port.harness { ", Seed, and Snapshot" } else { "" }
        ),
        "Embed it in a service to build before every method exists: a method the service declares takes the place of the embedded one, and `check --code=run` reports each call that still reaches it. A Run method of an entry point is not here: the harness drives none, so the service writes each.".to_string(),
    ];
    out.push_str(&doc(ty, &lines, ""));
    out.push_str(&format!("type {ty} struct{{}}\n\n"));
    let types = |ps: Vec<String>| -> String {
        ps.iter()
            .map(|p| p.split_once(' ').map_or(p.as_str(), |(_, t)| t))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for c in &port.contracts {
        let first = first_params(c);
        for &i in &c.methods {
            let m = &port.methods[i];
            let [prepare, commit] = method_names(m);
            out.push_str(&format!(
                "// {prepare} returns ErrUnimplemented.\nfunc ({ty}) {prepare}({}) (w {}, err error) {{\n\treturn w, ErrUnimplemented\n}}\n\n",
                types(first.iter().cloned().chain(params(m)).collect()),
                m.write
            ));
            out.push_str(&format!(
                "// {commit} returns ErrUnimplemented.\nfunc ({ty}) {commit}(context.Context, {}) error {{\n\treturn ErrUnimplemented\n}}\n\n",
                m.write
            ));
        }
    }
    if port.harness {
        out.push_str(&format!(
            "// Seed returns ErrUnimplemented.\nfunc ({ty}) Seed(context.Context, StoreSnapshot) error {{\n\treturn ErrUnimplemented\n}}\n\n// Snapshot returns ErrUnimplemented.\nfunc ({ty}) Snapshot(context.Context) (s StoreSnapshot, err error) {{\n\treturn s, ErrUnimplemented\n}}\n\n"
        ));
    }
}

/// The method of an entry point (#335): `Run<Action>`.
pub(super) fn entry_name(name: &str) -> String {
    format!("Run{name}")
}

/// A port method's two calls: `Prepare<Action>` and `Commit<Action>`.
pub(super) fn method_names(m: &PortMethod) -> [String; 2] {
    [format!("Prepare{}", m.name), format!("Commit{}", m.name)]
}

pub(super) fn entry_params(e: &super::ir::EntryDecl) -> Vec<String> {
    e.rows
        .iter()
        .map(|(n, ty)| format!("{} {ty}", local(n)))
        .collect()
}

/// The Go names of a contract's methods: `Prepare*` and `Commit*` per action with functions,
/// and `Run*` per entry point.
fn contract_methods(port: &super::ir::PortDecl, c: &super::ir::ContractDecl) -> Vec<String> {
    let mut out = Vec::new();
    for &i in &c.methods {
        out.extend(method_names(&port.methods[i]));
    }
    out.extend(c.entries.iter().map(|e| entry_name(&e.name)));
    out
}

/// The test the Go probe holds when bound to traces: `check --code=run` runs it.
pub const CONFORMANCE_TEST: &str = "TestRdraConformance";

/// The probe (docs/design/code-check.md): a test file of the service's package, `package
/// <svc>_test`, that assigns the service to each use case's contract on the use case's line and
/// names each of the contract's methods on a line of its own (Go names one missing method per
/// interface; a method expression per method names them all); and `TestRdraConformance` when
/// bound. `binding.service` is `<import path>.<Type>`, `binding.module` the domain's import
/// path, and the traces' path is from the probe's directory, where `go test` runs a test.
pub(super) fn probe(
    domain: &DomainModel,
    binding: &super::ProbeBinding,
) -> Option<super::probe::Probe> {
    let port = domain.port_with_contracts()?;
    let (svc_import, ty) = binding
        .service
        .rsplit_once('.')
        .filter(|(_, ty)| !ty.contains('/'))?;
    let qualifier = |path: &str| {
        path.rsplit('/')
            .next()
            .unwrap_or(path)
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect::<String>()
    };
    // The domain package by its `package` clause when the binding names it: an import path
    // need not end in the package's name.
    let dom = binding
        .package
        .clone()
        .unwrap_or_else(|| qualifier(&binding.module));
    let same = binding.module == svc_import;
    let svc = if same {
        dom.clone()
    } else {
        qualifier(svc_import)
    };
    let conformance = binding
        .conformance
        .as_ref()
        .filter(|_| domain.harness().is_some());
    let reads = conformance
        .and(binding.reads.as_ref())
        .and_then(|(reads, stores)| {
            let places = Places {
                domain: &format!("{dom}."),
                reads: &format!("{reads}."),
                db: binding.stores.as_deref()?,
            };
            reads_check(super::Lang::Go, domain, stores, &places)
        });
    let mut w =
        super::probe::ProbeWriter::new("// Code generated by rdra-ish codegen. DO NOT EDIT.");
    w.line(&format!(
        "//\n// The contract probe of `rdra-ish check --code`: each use case line states that *{svc}.{ty}\n// implements the use case's contract, and the lines under it name each of the contract's\n// methods, so the compiler names every method the service lacks. `check --code=build` compiles\n// it; `check --code=run` runs {CONFORMANCE_TEST}. `rdra-ish codegen --code` writes it again.\n\npackage {svc}_test\n"
    ));
    let mut imports = String::from("import (\n");
    if conformance.is_some() {
        let (context, strings) = match &binding.stores {
            Some(_) if domain.keeps_stores() => ("\t\"context\"\n", "\t\"strings\"\n"),
            _ if binding.http.is_some() => ("", "\t\"strings\"\n"),
            _ => ("", ""),
        };
        let text = reads.as_ref().map_or("", |check| &check.text);
        let [fmt, sort] =
            ["fmt", "sort"].map(|package| match text.contains(&format!("{package}.")) {
                true => format!("\t\"{package}\"\n"),
                false => String::new(),
            });
        imports.push_str(&format!(
            "{context}{fmt}\t\"os\"\n{sort}{strings}\t\"testing\"\n\n"
        ));
    }
    let dom_spec = (!same).then(|| (binding.module.as_str(), format!("{dom} ")));
    let http = conformance.and(binding.http.as_ref());
    let dto = http.map(|http| (http.dto.as_str(), "rdraDto ".to_string()));
    imports.push_str(&super::go::import_group(
        (dom_spec.into_iter().chain(dto)).chain([(svc_import, String::new())]),
    ));
    w.line(&imports);
    let receiver = format!("(*{svc}.{ty})");
    for c in &port.contracts {
        let site = c
            .site
            .as_ref()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        w.line(&format!(
            "// usecase {} {}{site}",
            c.usecase,
            string_literal(&super::one_line(&c.label))
        ));
        w.usecase(&format!("var _ {dom}.{} = {receiver}(nil)", c.name), c);
        for name in contract_methods(port, c) {
            w.line(&format!("var _ = {receiver}.{name}"));
        }
        w.line("");
    }
    if let Some((new, traces)) = conformance {
        let stores = binding
            .stores
            .as_ref()
            .filter(|_| domain.keeps_stores())
            .map(|db| {
                let reads = reads.as_ref().map_or(String::new(), |check| {
                    format!(
                        "\n\t// Each declared read by itself.\n\tif wrong := rdraCheckReads(context.Background()); len(wrong) > 0 {{\n\t\tt.Fatal(strings.Join(wrong, \"\\n\") + \"\\n{READS_REPORT}\" + wrong[0])\n\t}}\n\tt.Log(\"{READS_OK}{}\")",
                        check.covers
                    )
                });
                format!(
                    "\n\t// Each store by itself.\n\twrong := {dom}.{}(context.Background(), {db})\n\tfor _, w := range wrong {{\n\t\tif strings.Contains(w, {}) {{\n\t\t\treturn\n\t\t}}\n\t}}\n\tif len(wrong) > 0 {{\n\t\tt.Fatal(strings.Join(wrong, \"\\n\") + \"\\n{STORES_REPORT}\" + wrong[0])\n\t}}\n\tt.Log(\"{STORES_OK}\"){reads}",
                    super::service::check_name(domain),
                    string_literal(STORES_UNWRITTEN)
                )
            })
            .unwrap_or_default();
        let of_model = format!(
            "\n\tif path != {} {{\n\t\treturn\n\t}}",
            string_literal(traces)
        );
        // The check of the stores returns where they are not written, and the one after it runs.
        let (stores, after) = match (http, stores.is_empty()) {
            (Some(http), empty) => {
                let by_itself = match empty {
                    true => String::new(),
                    false => format!("\n\nfunc rdraCheckStores(t *testing.T) {{{stores}\n}}"),
                };
                let call = if empty { "" } else { "\n\trdraCheckStores(t)" };
                (
                    format!("{of_model}{call}\n\trdraCheckHttp(t)"),
                    format!("{by_itself}\n\n{}", http_check(domain, &dom, http)),
                )
            }
            (None, true) => (String::new(), String::new()),
            (None, false) => (format!("{of_model}{stores}"), String::new()),
        };
        w.line(&format!(
            "// {CONFORMANCE_TEST} drives a fresh service per trace along the model's traces\n// ({traces}): `rdra-ish check --code=run` runs it.\nfunc {CONFORMANCE_TEST}(t *testing.T) {{\n\tpath := {}\n\tif substitute := os.Getenv(\"{TRACES_ENV}\"); substitute != \"\" {{\n\t\tpath = substitute\n\t}}\n\ttraces, err := os.ReadFile(path)\n\tif err != nil {{\n\t\tt.Fatal(err)\n\t}}\n\treport, err := {dom}.Conform(func() {dom}.ConformancePort {{ return {new} }}, string(traces))\n\tif err != nil {{\n\t\tt.Fatal(\"rdra-ish conformance: \" + err.Error())\n\t}}\n\tt.Logf(\"ok %d traces, %d calls, %d refusals, %d interleavings\", report.Traces, report.Calls, report.Refusals, report.Interleavings)\n\tt.Log(report.UnimplementedLine()){stores}\n}}{after}",
            string_literal(traces)
        ));
    }
    if let Some(check) = &reads {
        w.line("");
        w.line(check.text.trim_end());
    }
    let mut probe = w.finish();
    // The file is written with one newline at its end.
    while probe.text.ends_with('\n') {
        probe.text.pop();
    }
    Some(probe)
}

/// The function that sends the calls of the model to the service's handlers. A package of the
/// project may have any name, so its own names start with `rdra`.
fn http_check(domain: &DomainModel, dom: &str, http: &super::HttpBinding) -> String {
    r#"// rdraCheckHttp sends the calls of the model through the handlers.
func rdraCheckHttp(t *testing.T) {
	rdraCases, rdraErr := os.ReadFile({cases})
	if rdraErr != nil {
		t.Fatal(rdraErr)
	}
	rdraStatus := func(status int, code, detail string) int {
		return httpStatus(rdraDto.ApiRefusal{Status: status, Code: code, Detail: detail})
	}
	rdraSent, rdraFaults := {dom}.ConformHttp(func() {dom}.{port} { return {db}.{port} }, string(rdraCases), httpSetsClock, {pages}, rdraStatus, httpSend)
	if len(rdraFaults) > 0 {
		t.Fatal("{report}\n" + strings.Join(rdraFaults, "\n"))
	}
	t.Log(rdraSent)
}"#
    .replace("{cases}", &string_literal(&http.cases))
    .replace("{dom}", dom)
    .replace("{pages}", if http.pages { "httpSendsPages" } else { "nil" })
    .replace("{db}", &http.database)
    .replace("{port}", &super::service::port_name(domain))
    .replace("{report}", super::http::HTTP_REPORT)
}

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
    print_snapshot(port, out);
    print_port_trait(port, out);
    print_conform(out);
    print_calls(domain, port, out);
    print_seed_rows(domain, port, out);
    let mut abstraction = String::new();
    print_abstraction(domain, port, &mut abstraction);
    print_decimal(
        &abstraction,
        skeletons && super::service::checks_decimals(domain),
        out,
    );
    out.push_str(&abstraction);
}

/// The harness's value parsers, each only where a call or a row reads one: staticcheck's U1000
/// names an unused one.
pub(super) fn print_conf_helpers(out: &mut String) {
    let helpers = [
        (
            "confA.bool(",
            r#"func (a *confArgs) bool(t string) bool {
	b, err := strconv.ParseBool(t)
	if err != nil && a.err == nil {
		a.err = err
	}
	return b
}
"#,
        ),
        (
            "confA.split(",
            r#"// split reads the next value, a key over several columns, as the values of its columns.
func (a *confArgs) split() {
	t := a.next()
	a.toks = append(strings.Split(t, ","), a.toks...)
}
"#,
        ),
        (
            "confEnum(",
            r#"func confEnum[T interface{ Valid() bool }](a *confArgs, v T) T {
	if !v.Valid() && a.err == nil {
		a.err = fmt.Errorf("not a value: %v", v)
	}
	return v
}
"#,
        ),
        (
            "confOpt(",
            r#"func confOpt[T any](t string, f func(string) T) *T {
	if t == "~" {
		return nil
	}
	v := f(t)
	return &v
}
"#,
        ),
        (
            "confText(",
            r#"func confText[T any](p *T, f func(T) string) string {
	if p == nil {
		return "~"
	}
	return f(*p)
}
"#,
        ),
        (
            "confSet(",
            r#"func confSet[T any](p *T) string {
	if p == nil {
		return "~"
	}
	return "+"
}
"#,
        ),
    ];
    for (call, text) in helpers {
        let name = call.trim_end_matches('(');
        if (call.contains('.') && out.contains(call)) || super::go::calls(out, name) {
            out.push_str(text);
            out.push('\n');
        }
    }
}

/// The run marks and `StoreSnapshot`: everything a store holds, as the harness reads it.
fn print_snapshot(port: &PortDecl, out: &mut String) {
    out.push_str(
        "// ── Conformance: the port a finished service implements, and the harness that drives it ──\n\n",
    );
    for r in &port.runs {
        out.push_str(&doc(
            &r.name,
            &[format!(
                "is a run mark of {} on a {} row, as a store keeps it: the last step of the run that wrote the row.",
                r.usecase, r.entity
            )],
            "",
        ));
        out.push_str(&format!(
            "type {} struct {{\n\tId   {}\n\tStep int\n}}\n\n",
            r.name, r.id_ty
        ));
    }
    out.push_str("// StoreSnapshot is everything a store holds, as the conformance harness reads it: the rows of\n// each entity, the pending run marks, and the events raised on rows that a triggered use case reads.\n");
    let mut lines = Vec::new();
    for e in &port.entities {
        lines.push(Line::Cells(vec![
            type_ident(&e.entity),
            format!("[]{}", e.ty),
        ]));
    }
    for r in &port.runs {
        lines.push(Line::Cells(vec![r.plural.clone(), format!("[]{}", r.name)]));
    }
    for ev in &port.events {
        lines.push(Line::Cells(vec![ev.ty.clone(), format!("[]{}", ev.ty)]));
    }
    out.push_str(&struct_decl("StoreSnapshot", &lines));
}

/// `ConformancePort`, what a finished service offers the harness, and `ConformanceReport`.
fn print_port_trait(port: &PortDecl, out: &mut String) {
    out.push_str("// ConformancePort is what a finished service offers the conformance harness: every use case's\n// contract, and a store the harness can seed and read back.\n");
    out.push_str("type ConformancePort interface {\n");
    for c in &port.contracts {
        out.push_str(&format!("\t{}\n", c.name));
    }
    out.push_str(
        "\t// Seed empties the store and stores these rows: the initial state of a trace. An error\n\t// (the store failed) stops Conform, which reports it.\n",
    );
    out.push_str(&format!("\tSeed({CONTEXT}, rows StoreSnapshot) error\n"));
    out.push_str(
        "\t// Snapshot returns everything the store holds now, or why the store could not be read.\n",
    );
    out.push_str(&format!("\tSnapshot({CONTEXT}) (StoreSnapshot, error)\n"));
    out.push_str("}\n\n");

    out.push_str("// ConformanceReport is what Conform checked, and the calls that returned ErrUnimplemented, by\n// action, with the number of traces stopped at one (a refused call does not stop its trace).\ntype ConformanceReport struct {\n\tTraces        int\n\tCalls         int\n\tRefusals      int\n\tInterleavings int\n\tUnimplemented map[string]int\n\tStopped       int\n}\n\n");
    out.push_str(&format!(
        "// UnimplementedLine is the line `rdra-ish check --code=run` reads for the calls that returned\n// ErrUnimplemented: \"none\" when none did.\nfunc (r ConformanceReport) UnimplementedLine() string {{\n\tif len(r.Unimplemented) == 0 {{\n\t\treturn {} + \" none\"\n\t}}\n\tactions := make([]string, 0, len(r.Unimplemented))\n\tfor a := range r.Unimplemented {{\n\t\tactions = append(actions, a)\n\t}}\n\tsort.Strings(actions)\n\tfor i, a := range actions {{\n\t\tactions[i] = a + \" \" + strconv.Itoa(r.Unimplemented[a])\n\t}}\n\treturn {0} + \" \" + strconv.Itoa(r.Stopped) + \" traces stopped; \" + strings.Join(actions, \", \")\n}}\n\n",
        string_literal(super::conformance::UNIMPLEMENTED_REPORT)
    ));
}

/// `Conform`, which drives a fresh port per trace, and the helpers it shares with every model.
fn print_conform(out: &mut String) {
    out.push_str(&format!(
        r##"// Conform drives a fresh port per trace along traces (the file `codegen --conformance` writes):
// it seeds each trace's initial state, makes each call, and after each compares what the store
// holds with the state the model reaches. A call the model refuses must return an error and
// change nothing, and so must a commit whose rows another call changed after its prepare. It
// returns the first difference. A call that returns ErrUnimplemented is counted; one the model
// runs stops its trace, and the next trace starts.
func Conform(newPort func() ConformancePort, traces string) (ConformanceReport, error) {{
	report := ConformanceReport{{Unimplemented: map[string]int{{}}}}
	stopped := false
	unimplemented := func(call []string, err error, stop bool) bool {{
		if !errors.Is(err, ErrUnimplemented) || len(call) == 0 {{
			return false
		}}
		report.Unimplemented[call[0]]++
		if stop {{
			report.Stopped++
			stopped = true
		}}
		return true
	}}
	lines := strings.Split(traces, "\n")
	if len(lines) == 0 || strings.TrimRight(lines[0], "\r ") != {format} {{
		return report, errors.New("not a traces file of this version: generate the code and the traces again")
	}}
	states := map[string][]string{{}}
	defining := ""
	var port ConformancePort
	var seed StoreSnapshot
	var want []string
	for n, line := range lines[1:] {{
		at := func(err error) error {{ return fmt.Errorf("traces line %d: %w", n+2, err) }}
		toks := strings.Fields(line)
		if len(toks) == 0 {{
			continue
		}}
		rest := toks[1:]
		state := func(i int) ([]string, error) {{
			if i < len(rest) {{
				if s, ok := states[rest[i]]; ok {{
					return s, nil
				}}
			}}
			return nil, at(errors.New("names no state defined above"))
		}}
		if stopped && strings.Contains("RGCXI", toks[0]) {{
			continue
		}}
		switch toks[0] {{
		case "#":
		case "S":
			if len(rest) == 0 {{
				return report, at(errors.New("a state without a number"))
			}}
			defining = rest[0]
			states[defining] = []string{{}}
		case "A":
			states[defining] = append(states[defining], strings.Join(rest, " "))
		case "T":
			s, err := state(0)
			if err != nil {{
				return report, err
			}}
			want = s
			port = newPort()
			seed = StoreSnapshot{{}}
			stopped = false
			report.Traces++
		case "R":
			if err := confSeedRow(&seed, rest); err != nil {{
				return report, at(err)
			}}
		case "G":
			if port == nil {{
				return report, at(errors.New("seeding outside a trace"))
			}}
			if err := port.Seed(context.Background(), seed); err != nil {{
				return report, at(fmt.Errorf("the service's Seed failed: %w", err))
			}}
			seed = StoreSnapshot{{}}
			if err := confObserve(port, want, "after seeding the initial state"); err != nil {{
				return report, at(err)
			}}
		case "C":
			next, err := state(0)
			if err != nil {{
				return report, err
			}}
			if port == nil || len(rest) < 2 {{
				return report, at(errors.New("a call outside a trace"))
			}}
			call := rest[1:]
			refused, err := confRun(port, call)
			if err != nil {{
				return report, at(err)
			}}
			if unimplemented(call, refused, true) {{
				continue
			}}
			if refused != nil {{
				return report, at(confRefused(call, refused))
			}}
			if err := confObserve(port, next, "after `"+strings.Join(call, " ")+"`"); err != nil {{
				return report, at(err)
			}}
			want = next
			report.Calls++
		case "X":
			if port == nil || len(rest) < 1 {{
				return report, at(errors.New("a call outside a trace"))
			}}
			kind, rest := rest[0], rest[1:]
			refused, err := confRun(port, rest)
			if err != nil {{
				return report, at(err)
			}}
			if unimplemented(rest, refused, false) {{
				continue
			}}
			if refused == nil {{
				return report, at(fmt.Errorf("the model refuses `%s` here, and the service ran it", strings.Join(rest, " ")))
			}}
			if errors.Is(refused, ErrStoreFailed) {{
				return report, at(confRefused(rest, refused))
			}}
			if got := confKind(refused); kind != "-" && got != kind {{
				return report, at(fmt.Errorf("the model refuses `%s` here with %s, and the service refused it with %s: %v", strings.Join(rest, " "), kind, got, refused))
			}}
			if err := confObserve(port, want, "after the refused `"+strings.Join(rest, " ")+"`"); err != nil {{
				return report, at(err)
			}}
			report.Refusals++
		case "I":
			next, err := state(0)
			if err != nil {{
				return report, err
			}}
			split := -1
			for i, t := range rest {{
				if t == "|" {{
					split = i
					break
				}}
			}}
			if port == nil || split < 1 {{
				return report, at(errors.New("an interleaving outside a trace, or without `|`"))
			}}
			first, second := rest[1:split], rest[split+1:]
			commit, refused, err := confPrepare(port, first)
			if err != nil {{
				return report, at(err)
			}}
			if unimplemented(first, refused, true) {{
				continue
			}}
			if refused != nil {{
				return report, at(confRefused(first, refused))
			}}
			refused, err = confRun(port, second)
			if err != nil {{
				return report, at(err)
			}}
			if unimplemented(second, refused, true) {{
				continue
			}}
			if refused != nil {{
				return report, at(confRefused(second, refused))
			}}
			if err := confObserve(port, next, "after `"+strings.Join(second, " ")+"`"); err != nil {{
				return report, at(err)
			}}
			late := commit()
			if unimplemented(first, late, true) {{
				continue
			}}
			if late == nil {{
				return report, at(fmt.Errorf("the service committed `%s`, prepared before `%s` changed a row it writes: the write must be conditional on what the row was", strings.Join(first, " "), strings.Join(second, " ")))
			}} else if errors.Is(late, ErrStoreFailed) {{
				return report, at(confRefused(first, late))
			}}
			if err := confObserve(port, next, "after the refused commit of `"+strings.Join(first, " ")+"`"); err != nil {{
				return report, at(err)
			}}
			want = next
			report.Interleavings++
		default:
			return report, at(fmt.Errorf("unknown record %s", toks[0]))
		}}
	}}
	return report, nil
}}

// confRefused is what is wrong when the service did not run call, which the model runs: a
// refusal, or, for a StoreFailed, a failure of the service.
func confRefused(call []string, refused error) error {{
	if errors.Is(refused, ErrStoreFailed) {{
		return fmt.Errorf("the service failed on `%s`: %v", strings.Join(call, " "), refused)
	}}
	return fmt.Errorf("the model runs `%s` here, and the service refused it: %v", strings.Join(call, " "), refused)
}}

// confKind is the kind of a refusal: the detail its error wraps. A StoreFailed is checked first,
// since its cause may wrap anything.
func confKind(refused error) string {{
	switch {{
	case errors.Is(refused, ErrStoreFailed):
		return "StoreFailed"
	case errors.Is(refused, ErrNotEnabled):
		return "NotEnabled"
	case errors.Is(refused, ErrNotFound):
		return "NotFound"
	case errors.Is(refused, ErrRejected):
		return "Rejected"
	case errors.Is(refused, ErrInvalidArgument):
		return "InvalidArgument"
	}}
	return "an error of no kind"
}}

// confRun prepares and commits a call: the refusal, or an error in the trace.
func confRun(confP ConformancePort, call []string) (error, error) {{
	commit, refused, err := confPrepare(confP, call)
	if err != nil || refused != nil {{
		return refused, err
	}}
	return commit(), nil
}}

// confObserve reads the store through port and compares it with the model's state want.
func confObserve(port ConformancePort, want []string, when string) error {{
	snapshot, err := port.Snapshot(context.Background())
	if err != nil {{
		return fmt.Errorf("%s, the service's Snapshot failed: %w", when, err)
	}}
	return confCompare(confAbstract(snapshot), want, when)
}}

// confCompare reports every line the store and the model's state do not share.
func confCompare(got, want []string, when string) error {{
	if strings.Join(got, "\n") == strings.Join(want, "\n") {{
		return nil
	}}
	has := func(lines []string, line string) bool {{
		for _, l := range lines {{
			if l == line {{
				return true
			}}
		}}
		return false
	}}
	out := when + ", the store differs from the model:"
	for _, l := range want {{
		if !has(got, l) {{
			out += "\n  model only: " + l
		}}
	}}
	for _, l := range got {{
		if !has(want, l) {{
			out += "\n  store only: " + l
		}}
	}}
	return errors.New(out)
}}

"##,
        format = string_literal(TRACES_FORMAT),
    ));
    out.push_str(CONF_ARGS);
}

/// `confArgs`, which reads the values of a trace record: the harness's, and the `--pbt` test's,
/// which reads calls as the harness does.
pub(super) const CONF_ARGS: &str = r#"// confArgs reads the values of a trace record; the first error sticks.
type confArgs struct {
	toks []string
	err  error
}

func (a *confArgs) next() string {
	if len(a.toks) == 0 {
		if a.err == nil {
			a.err = errors.New("too few values")
		}
		return "~"
	}
	t := a.toks[0]
	a.toks = a.toks[1:]
	return t
}

func (a *confArgs) int(t string) int64 {
	n, err := strconv.ParseInt(t, 10, 64)
	if err != nil && a.err == nil {
		a.err = err
	}
	return n
}

"#;

/// The calls: `confPrepare` reads a call's values, prepares it, and returns its commit.
pub(super) fn print_calls(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    for a in port.methods.iter().flat_map(PortMethod::args) {
        for id in id_types(domain, &a) {
            print_key_reader(domain, id, out);
        }
    }
    // The calls: the commit, the refusal, or an error in the trace.
    out.push_str(
        "func confPrepare(confP ConformancePort, call []string) (func() error, error, error) {\n",
    );
    out.push_str(
        "\tif len(call) == 0 {\n\t\treturn nil, nil, errors.New(\"a call names no use case\")\n\t}\n",
    );
    out.push_str("\tconfA := &confArgs{toks: call[1:]}\n\t_ = confA\n");
    out.push_str("\tswitch call[0] {\n");
    for (k, m) in port.methods.iter().enumerate() {
        out.push_str(&format!("\tcase {}:\n", string_literal(&m.action)));
        let mut args = Vec::new();
        // The harness runs each call as the first actor that performs the use case.
        let caller = port
            .contracts
            .iter()
            .find(|c| c.methods.contains(&k))
            .and_then(|c| c.caller.as_ref());
        args.push("context.Background()".to_string());
        if let Some(caller) = caller {
            args.push(format!(
                "{}()",
                issue(domain, &domain.capabilities[caller.actors[0]])
            ));
        }
        for a in m.args() {
            if a.named_by().is_some() {
                out.push_str("\t\tconfA.next()\n");
                continue;
            }
            let value = match a {
                PortArg::Id(a) => parse(domain, &FieldType::Id(a.ty.clone()), false),
                PortArg::Event(a) => {
                    let fields: Vec<String> = domain
                        .events
                        .iter()
                        .find(|e| e.name == a.ty)
                        .map(|e| e.fields.clone())
                        .unwrap_or_default()
                        .iter()
                        .map(|f| {
                            format!(
                                "{}: {}",
                                type_ident(&f.name),
                                parse(domain, &FieldType::Id(f.id_ty.clone()), false)
                            )
                        })
                        .collect();
                    format!("{}{{{}}}", a.ty, fields.join(", "))
                }
                PortArg::Input(i) => parse_wrapped(domain, &i.ty, i.nullable, i.wrapped),
                PortArg::Choice(a) => parse(domain, &FieldType::Enum(a.ty.clone()), false),
            };
            // The names of the harness that the function uses.
            let own = if ["a", "p", "enum"].contains(&a.name()) {
                "Arg"
            } else {
                ""
            };
            let v = format!("{}{own}", local(&format!("conf_{}", a.name())));
            out.push_str(&format!("\t\t{v} := {value}\n"));
            args.push(v);
        }
        out.push_str("\t\tif confA.err != nil {\n\t\t\treturn nil, nil, confA.err\n\t\t}\n");
        let [prepare, commit] = method_names(m);
        out.push_str(&format!(
            "\t\tw, refused := confP.{prepare}({})\n\t\treturn func() error {{\n\t\t\treturn confP.{commit}(context.Background(), w)\n\t\t}}, refused, nil\n",
            args.join(", ")
        ));
    }
    out.push_str(
        "\t}\n\treturn nil, nil, fmt.Errorf(\"no use case %s in this port\", call[0])\n}\n\n",
    );
}

/// `confSeedRow`: the rows of an initial state.
fn print_seed_rows(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    // The rows of an initial state.
    out.push_str("func confSeedRow(seed *StoreSnapshot, toks []string) error {\n");
    out.push_str("\tif len(toks) == 0 {\n\t\treturn errors.New(\"a row names no entity\")\n\t}\n");
    out.push_str("\tconfA := &confArgs{toks: toks[1:]}\n\t_ = confA\n");
    out.push_str("\tswitch toks[0] {\n");
    for e in &port.entities {
        let fields: Vec<String> = e
            .columns
            .iter()
            .map(|f| format!("{}: {}", f.pascal, parse(domain, &f.ty, f.nullable)))
            .collect();
        let field = type_ident(&e.entity);
        out.push_str(&format!(
            "\tcase {}:\n\t\tseed.{field} = append(seed.{field}, {}{{{}}})\n\t\treturn confA.err\n",
            string_literal(&e.entity),
            e.ty,
            fields.join(", ")
        ));
    }
    out.push_str("\t}\n\treturn fmt.Errorf(\"no entity %s in this port\", toks[0])\n}\n\n");
}

/// `confAbstract`: the store as the traces spell a state.
pub(super) fn print_abstraction(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    // The abstraction.
    out.push_str("// confAbstract spells the store as the traces spell a state: one line per row with the columns\n// the model tracks, per pending run mark, and per raise a triggered use case reads; sorted.\n");
    out.push_str("func confAbstract(s StoreSnapshot) []string {\n\tout := []string{}\n");
    for e in &port.entities {
        out.push_str(&format!(
            "\tfor _, row := range s.{} {{\n",
            type_ident(&e.entity)
        ));
        let id: Vec<String> = e
            .key
            .parts
            .iter()
            .map(|f| compared(domain, &format!("row.{}", f.pascal), &f.ty))
            .collect();
        let mut parts = vec![format!(
            "{}+{}",
            string_literal(&format!("{} ", e.entity)),
            id.join("+\",\"+")
        )];
        for (field, how) in &e.tracked {
            parts.push(format!(
                "{}+{}",
                string_literal(&format!(" {}=", field.wire)),
                abstracted(domain, field, *how)
            ));
        }
        out.push_str(&format!(
            "\t\tout = append(out, {})\n\t}}\n",
            parts.join("+")
        ));
    }
    for r in &port.runs {
        out.push_str(&format!(
            "\tfor _, m := range s.{} {{\n\t\tout = append(out, {}+{}+\" \"+strconv.Itoa(m.Step))\n\t}}\n",
            r.plural,
            string_literal(&format!("mark {} {} ", r.usecase, r.entity)),
            compared(domain, "m.Id", &FieldType::Id(r.id_ty.clone()))
        ));
    }
    for ev in &port.events {
        out.push_str(&format!("\tfor _, ev := range s.{} {{\n", ev.ty));
        for (field, tracked) in &ev.ids {
            if *tracked {
                out.push_str(&format!(
                    "\t\tout = append(out, {}+{})\n",
                    string_literal(&format!("raised {} {} ", ev.ty, field.entity)),
                    compared(
                        domain,
                        &format!("ev.{}", type_ident(&field.name)),
                        &FieldType::Id(field.id_ty.clone())
                    )
                ));
            }
        }
        out.push_str("\t}\n");
    }
    out.push_str("\tsort.Strings(out)\n\tdedup := out[:0]\n\tfor i, l := range out {\n\t\tif i == 0 || l != out[i-1] {\n\t\t\tdedup = append(dedup, l)\n\t\t}\n\t}\n\treturn dedup\n}\n\n");
}

pub(super) fn params(m: &super::ir::PortMethod) -> Vec<String> {
    m.passed()
        .map(|a| match a {
            PortArg::Id(a) | PortArg::Event(a) | PortArg::Choice(a) => {
                format!("{} {}", local(&a.name), a.ty)
            }
            PortArg::Input(i) => {
                let ty = wrapped_type(field_type(&i.ty), i.wrapped);
                let ty = if i.nullable { format!("*{ty}") } else { ty };
                format!("{} {ty}", local(&i.name))
            }
        })
        .collect()
}

/// `confKeyOf<Id>`: reads an id of a key over several columns, one value in the traces: its
/// columns, joined by `,`. Nothing for another id, or one printed already.
fn print_key_reader(domain: &DomainModel, id: &str, out: &mut String) {
    let head = format!("func confKeyOf{id}(confA *confArgs) {id} {{");
    let Some(parts) = domain.id_parts(id).filter(|_| !out.contains(&head)) else {
        return;
    };
    let fields: Vec<String> = parts
        .iter()
        .map(|f| format!("{}: {}", f.pascal, parse(domain, &f.ty, f.nullable)))
        .collect();
    out.push_str(&format!(
        "{head}\n\tconfA.split()\n\treturn {id}{{{}}}\n}}\n\n",
        fields.join(", ")
    ));
}

/// An expression that reads the next value of `confA` as `ty`.
pub(super) fn parse(domain: &DomainModel, ty: &FieldType, nullable: bool) -> String {
    parse_wrapped(domain, ty, nullable, false)
}

/// [`parse`], into the wrapper of a marked column where `wrapped`.
fn parse_wrapped(domain: &DomainModel, ty: &FieldType, nullable: bool, wrapped: bool) -> String {
    if let FieldType::Id(name) = ty {
        if domain.id_parts(name).is_some() {
            return format!("confKeyOf{name}(confA)");
        }
    }
    let value = |t: &str| -> String {
        let value = match ty {
            FieldType::Scalar(s) => scalar_parse(*s, t),
            FieldType::Enum(name) => format!("confEnum(confA, {name}({t}))"),
            FieldType::Id(name) => match domain.id_repr(name) {
                Scalar::Int => format!("{name}(confA.int({t}))"),
                _ => format!("{name}({t})"),
            },
        };
        if wrapped {
            format!("{SENSITIVE_OF}({value})")
        } else {
            value
        }
    };
    if nullable {
        format!(
            "confOpt(confA.next(), func(t string) {} {{ return {} }})",
            wrapped_type(field_type(ty), wrapped),
            value("t")
        )
    } else {
        value("confA.next()")
    }
}

fn scalar_parse(s: Scalar, t: &str) -> String {
    match s {
        Scalar::Int => format!("confA.int({t})"),
        Scalar::Bool => format!("confA.bool({t})"),
        Scalar::String => t.to_string(),
        other => format!("{}({t})", other.name()),
    }
}

/// [`text`] as the harness compares it: a decimal number by its value.
pub(super) fn compared(domain: &DomainModel, e: &str, ty: &FieldType) -> String {
    if let FieldType::Id(name) = ty {
        if let Some(parts) = domain.id_parts(name) {
            return parts
                .iter()
                .map(|f| compared(domain, &format!("{e}.{}", f.pascal), &f.ty))
                .collect::<Vec<_>>()
                .join("+\",\"+");
        }
    }
    let text = text(domain, e, ty);
    if domain.is_decimal(ty) {
        format!("{DECIMAL}({text})")
    } else {
        text
    }
}

const DECIMAL: &str = "confDecimal";

/// `confDecimal`, where `text` or the check of the stores calls it.
pub(super) fn print_decimal(text: &str, checked: bool, out: &mut String) {
    if checked || text.contains(&format!("{DECIMAL}(")) {
        out.push_str("// confDecimal returns the text of a number without the zeros that do not count: a database may\n// give 1 back as 1.00.\nfunc confDecimal(text string) string {\n\tif !strings.Contains(text, \".\") {\n\t\treturn text\n\t}\n\treturn strings.TrimSuffix(strings.TrimRight(text, \"0\"), \".\")\n}\n\n");
    }
}

/// The text of the value `e` of type `ty` (not null), as the traces spell it.
pub(super) fn text(domain: &DomainModel, e: &str, ty: &FieldType) -> String {
    if let FieldType::Id(name) = ty {
        if let Some(parts) = domain.id_parts(name) {
            return parts
                .iter()
                .map(|f| text(domain, &format!("{e}.{}", f.pascal), &f.ty))
                .collect::<Vec<_>>()
                .join("+\",\"+");
        }
    }
    match ty {
        FieldType::Scalar(Scalar::Int) => format!("strconv.FormatInt({e}, 10)"),
        FieldType::Scalar(Scalar::Bool) => format!("strconv.FormatBool({e})"),
        FieldType::Scalar(_) | FieldType::Enum(_) => format!("string({e})"),
        FieldType::Id(name) => match domain.id_repr(name) {
            Scalar::Int => format!("strconv.FormatInt(int64({e}), 10)"),
            Scalar::Bool => format!("strconv.FormatBool(bool({e}))"),
            _ => format!("string({e})"),
        },
    }
}

/// The tracked column `field` of `row`, abstracted as the model holds it.
pub(super) fn abstracted(domain: &DomainModel, field: &Field, how: Track) -> String {
    let place = format!("row.{}", field.pascal);
    match (how, field.nullable) {
        (Track::Presence, true) => format!("confSet({place})"),
        (Track::Presence, false) => "\"+\"".to_string(),
        (Track::Exact, true) => format!(
            "confText({place}, func(v {}) string {{ return {} }})",
            field_type(&field.ty),
            compared(domain, "v", &field.ty)
        ),
        (Track::Exact, false) => compared(domain, &place, &field.ty),
    }
}
