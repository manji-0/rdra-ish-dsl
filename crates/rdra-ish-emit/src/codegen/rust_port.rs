//! The Rust conformance port and harness: `StoreSnapshot`, `ConformancePort`, and `conform`,
//! which drives a port along the traces `conformance::traces` writes.

use super::conformance::{
    READS_OK, READS_REPORT, STORES_OK, STORES_REPORT, STORES_UNWRITTEN, TRACES_ENV, TRACES_FORMAT,
};
use super::ir::{
    DomainModel, Field, FieldType, PortArg, PortDecl, PortMethod, Scalar, Track, SENSITIVE,
};
use super::rust::{doc, field_type, ident, wrapped_type, OPTION, STRING};
use super::service::reads_check::print::{reads_check, Places};
use super::snake;
use super::string_literal;

const VEC: &str = "::std::vec::Vec";
const RESULT: &str = "::core::result::Result";

/// The declaration of a trait method that a service writes, up to its body: a trait states an
/// async one as the future it returns, so that the future is `Send` for every service.
pub(super) fn declared(asynchronous: bool, name: &str, params: &str, returns: &str) -> String {
    if asynchronous {
        format!("fn {name}(&self{params}) -> impl ::core::future::Future<Output = {returns}> + ::core::marker::Send")
    } else {
        format!("fn {name}(&mut self{params}) -> {returns}")
    }
}

/// The head of an implementation of a method [`declared`] states.
pub(super) fn implemented(asynchronous: bool, name: &str, params: &str, returns: &str) -> String {
    if asynchronous {
        format!("async fn {name}(&self{params}) -> {returns}")
    } else {
        format!("fn {name}(&mut self{params}) -> {returns}")
    }
}

pub(super) fn print_port(domain: &DomainModel, out: &mut String) {
    let Some(port) = &domain.port else {
        return;
    };
    print_contracts(domain, port, out);
    if !port.harness {
        return;
    }
    print_snapshot(port, out);
    print_port_trait(port, out);
    print_conform(port, out);
    print_calls(domain, port, Callee::Port, out);
    print_seed_rows(domain, port, out);
    let mut abstraction = String::new();
    print_abstraction(domain, port, &mut abstraction);
    print_decimal(&abstraction, out);
    out.push_str(&abstraction);
}

/// The run marks and `StoreSnapshot`: everything a store holds, as the harness reads it.
fn print_snapshot(port: &PortDecl, out: &mut String) {
    out.push_str(
        "// ── Conformance: the port a finished service implements, and the harness that drives it ──\n\n",
    );
    for r in &port.runs {
        out.push_str(&format!(
            "/// A run mark of {} on a {} row, as a store keeps it: the last step of the run that wrote the row.\n",
            r.usecase, r.entity
        ));
        out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
        out.push_str(&format!(
            "pub struct {} {{\n    /// The id of the marked row.\n    pub id: {},\n    /// The last step of the run that wrote the row.\n    pub step: u8,\n}}\n\n",
            r.name, r.id_ty
        ));
    }
    out.push_str("/// Everything a store holds, as the conformance harness reads it: the rows of each entity,\n/// the pending run marks, and the events raised on rows that a triggered use case reads.\n");
    out.push_str("#[derive(Debug, Clone, Default, PartialEq, Eq)]\n");
    out.push_str("pub struct StoreSnapshot {\n");
    for e in &port.entities {
        out.push_str(&format!(
            "    /// The {} rows.\n    pub {}: {VEC}<{}>,\n",
            e.entity,
            ident(&e.field),
            e.ty
        ));
    }
    for r in &port.runs {
        out.push_str(&format!(
            "    /// The pending run marks of {} on {} rows.\n    pub {}: {VEC}<{}>,\n",
            r.usecase,
            r.entity,
            ident(&r.field),
            r.name
        ));
    }
    for ev in &port.events {
        out.push_str(&format!(
            "    /// The {} events raised.\n    pub {}: {VEC}<{}>,\n",
            ev.ty,
            ident(&ev.field),
            ev.ty
        ));
    }
    out.push_str("}\n\n");
}

/// `ConformancePort`, what a finished service offers the harness, and `ConformanceReport`.
fn print_port_trait(port: &PortDecl, out: &mut String) {
    out.push_str("/// What a finished service offers the conformance harness: every use case's contract, and\n/// a store the harness can seed and read back.\n");
    let supers: Vec<&str> = port.contracts.iter().map(|c| c.name.as_str()).collect();
    let bound = if supers.is_empty() {
        String::new()
    } else {
        format!(": {}", supers.join(" + "))
    };
    out.push_str(&format!("pub trait ConformancePort{bound} {{\n"));
    out.push_str(
        "    /// Empties the store and stores these rows: the initial state of a trace.\n",
    );
    out.push_str(&format!(
        "    {};\n",
        declared(port.asynchronous, "seed", ", rows: StoreSnapshot", "()")
    ));
    out.push_str("    /// Everything the store holds now.\n");
    out.push_str(&format!(
        "    {};\n",
        declared(port.asynchronous, "snapshot", "", "StoreSnapshot")
    ));
    if port.asynchronous {
        out.push_str(BLOCK_ON);
    }
    out.push_str("}\n\n");
    if port.asynchronous {
        out.push_str(CONF_BLOCK_ON);
    }

    out.push_str("/// What `conform` checked.\n");
    out.push_str("#[derive(Debug, Clone, Default, PartialEq, Eq)]\n");
    out.push_str("pub struct ConformanceReport {\n    /// The traces run.\n    pub traces: usize,\n    /// The calls the model runs, made.\n    pub calls: usize,\n    /// The calls the model refuses, made and refused.\n    pub refusals: usize,\n    /// The commits after another call changed a row they write, refused.\n    pub interleavings: usize,\n    /// The calls that reached an `Unimplemented<Contract>` method, by action.\n    pub unimplemented: ::std::collections::BTreeMap<::std::string::String, usize>,\n    /// The traces stopped at one (a refused call does not stop its trace).\n    pub stopped: usize,\n}\n\n");
    out.push_str(&format!(
        "impl ConformanceReport {{\n    /// The line `rdra-ish check --code=run` reads for the calls that reached an unimplemented\n    /// method: `none` when none did.\n    #[must_use]\n    pub fn unimplemented_line(&self) -> {STRING} {{\n        if self.unimplemented.is_empty() {{\n            return format!(\"{{}} none\", {0});\n        }}\n        let calls: {VEC}<{STRING}> = self.unimplemented.iter().map(|(a, n)| format!(\"{{a}} {{n}}\")).collect();\n        format!(\"{{}} {{}} traces stopped; {{}}\", {0}, self.stopped, calls.join(\", \"))\n    }}\n}}\n\n",
        string_literal(super::conformance::UNIMPLEMENTED_REPORT)
    ));
}

/// The member of an async `ConformancePort` that runs a call.
const BLOCK_ON: &str = "    /// Runs one call of the harness to its end. This one polls on the test's thread and starts no
    /// runtime: a service on tokio (sqlx, tokio-postgres) overrides it with its runtime's
    /// `block_on`.
    fn block_on<F: ::core::future::Future>(&self, call: F) -> F::Output {
        conf_block_on(call)
    }
";

const CONF_BLOCK_ON: &str = r#"/// Wakes the thread that waits in `conf_block_on`.
struct ConfWaker(::std::thread::Thread);

impl ::std::task::Wake for ConfWaker {
    fn wake(self: ::std::sync::Arc<Self>) {
        self.0.unpark();
    }
}

/// Polls `call` on this thread until it is ready.
fn conf_block_on<F: ::core::future::Future>(call: F) -> F::Output {
    let mut call = ::core::pin::pin!(call);
    let waker = ::core::task::Waker::from(::std::sync::Arc::new(ConfWaker(::std::thread::current())));
    let mut cx = ::core::task::Context::from_waker(&waker);
    loop {
        if let ::core::task::Poll::Ready(v) = call.as_mut().poll(&mut cx) {
            return v;
        }
        ::std::thread::park();
    }
}

"#;

/// `conform`, which drives a fresh port per trace, and the helpers it shares with every model.
fn print_conform(port: &PortDecl, out: &mut String) {
    out.push_str("/// A prepared write of any use case.\nenum ConfWrite {\n");
    for m in &port.methods {
        out.push_str(&format!("    {}({}),\n", m.name, m.write));
    }
    out.push_str("}\n\n");

    out.push_str(&format!(
        r##"/// Drives a fresh port per trace along `traces` (the file `codegen --conformance` writes): seeds
/// each trace's initial state, makes each call, and after each compares what the store holds
/// with the state the model reaches. A call the model refuses must return `Err` and change
/// nothing, and so must a commit whose rows another call changed after its prepare. Returns the
/// first difference.
///
/// # Errors
///
/// The first difference, or what is wrong with `traces`, as text naming its line.
pub fn conform<P: ConformancePort>(mut new_port: impl ::core::ops::FnMut() -> P, traces: &str) -> {RESULT}<ConformanceReport, {STRING}> {{
    let mut lines = traces.lines().enumerate();
    match lines.next() {{
        ::core::option::Option::Some((_, first)) if first.trim_end() == {format} => {{}}
        _ => return {RESULT}::Err("not a traces file of this version: generate the code and the traces again".to_string()),
    }}
    let mut states: ::std::collections::BTreeMap<{STRING}, {VEC}<{STRING}>> = ::std::collections::BTreeMap::new();
    let mut defining: {OPTION}<{STRING}> = None;
    let mut report = ConformanceReport::default();
    let mut conf_port: {OPTION}<P> = None;
    let mut seed = StoreSnapshot::default();
    let mut want: {VEC}<{STRING}> = {VEC}::new();
    let mut stopped = false;
    for (n, line) in lines {{
        let toks: {VEC}<&str> = line.split_whitespace().collect();
        let ::core::option::Option::Some((&kind, rest)) = toks.split_first() else {{
            continue;
        }};
        if stopped && matches!(kind, "R" | "G" | "C" | "X" | "I") {{
            continue;
        }}
        let at = |what: {STRING}| format!("traces line {{}}: {{what}}", n + 1);
        let state = |id: {OPTION}<&&str>| -> {RESULT}<{VEC}<{STRING}>, {STRING}> {{
            id.and_then(|id| states.get(*id)).cloned().ok_or_else(|| at("names no state defined above".to_string()))
        }};
        match kind {{
            "#" => {{}}
            "S" => {{
                let id = rest.first().ok_or_else(|| at("a state without a number".to_string()))?.to_string();
                states.insert(id.clone(), {VEC}::new());
                defining = Some(id);
            }}
            "A" => {{
                let id = defining.as_ref().ok_or_else(|| at("a row outside a state".to_string()))?;
                if let ::core::option::Option::Some(rows) = states.get_mut(id) {{
                    rows.push(rest.join(" "));
                }}
            }}
            "T" => {{
                want = state(rest.first())?;
                conf_port = Some(new_port());
                seed = StoreSnapshot::default();
                stopped = false;
                report.traces += 1;
            }}
            "R" => seed = conf_seed_row(&seed, rest).map_err(at)?,
            "G" => {{
                let p = conf_port.as_mut().ok_or_else(|| at("seeding outside a trace".to_string()))?;
                {seed};
                conf_compare(&conf_abstract(&{snapshot}), &want, "after seeding the initial state").map_err(at)?;
            }}
            "C" => {{
                let next = state(rest.first())?;
                let call = rest.get(1..).unwrap_or_default();
                let p = conf_port.as_mut().ok_or_else(|| at("a call outside a trace".to_string()))?;
                if let {RESULT}::Err(why) = conf_run(p, call).map_err(at)? {{
                    if why == CONF_UNIMPLEMENTED {{
                        stopped = conf_stop(&mut report, call);
                        continue;
                    }}
                    return {RESULT}::Err(at(conf_refused(call, &why)));
                }}
                conf_compare(&conf_abstract(&{snapshot}), &next, &format!("after `{{}}`", call.join(" "))).map_err(at)?;
                want = next;
                report.calls += 1;
            }}
            "X" => {{
                let ::core::option::Option::Some((&kind, rest)) = rest.split_first() else {{
                    return {RESULT}::Err(at("a refused call without its kind".to_string()));
                }};
                let p = conf_port.as_mut().ok_or_else(|| at("a call outside a trace".to_string()))?;
                match conf_run(p, rest).map_err(at)? {{
                    {RESULT}::Err(why) if why == CONF_UNIMPLEMENTED => {{
                        conf_count(&mut report, rest);
                        continue;
                    }}
                    {RESULT}::Ok(()) => return {RESULT}::Err(at(format!("the model refuses `{{}}` here, and the service ran it", rest.join(" ")))),
                    {RESULT}::Err(why) if why.starts_with(CONF_STORE_FAILED) => return {RESULT}::Err(at(conf_refused(rest, &why))),
                    {RESULT}::Err(why) if kind != "-" && !why.starts_with(&format!("{{kind}}: ")) => {{
                        return {RESULT}::Err(at(format!("the model refuses `{{}}` here with {{kind}}, and the service refused it with {{why}}", rest.join(" "))));
                    }}
                    {RESULT}::Err(_) => {{}}
                }}
                conf_compare(&conf_abstract(&{snapshot}), &want, &format!("after the refused `{{}}`", rest.join(" "))).map_err(at)?;
                report.refusals += 1;
            }}
            "I" => {{
                let next = state(rest.first())?;
                let split = rest.iter().position(|t| *t == "|").ok_or_else(|| at("an interleaving without `|`".to_string()))?;
                let (first, second) = (rest.get(1..split).unwrap_or_default(), rest.get(split + 1..).unwrap_or_default());
                let p = conf_port.as_mut().ok_or_else(|| at("a call outside a trace".to_string()))?;
                let early = match conf_prepare(p, first).map_err(at)? {{
                    {RESULT}::Ok(w) => w,
                    {RESULT}::Err(why) if why == CONF_UNIMPLEMENTED => {{
                        stopped = conf_stop(&mut report, first);
                        continue;
                    }}
                    {RESULT}::Err(why) => return {RESULT}::Err(at(conf_refused(first, &why))),
                }};
                if let {RESULT}::Err(why) = conf_run(p, second).map_err(at)? {{
                    if why == CONF_UNIMPLEMENTED {{
                        stopped = conf_stop(&mut report, second);
                        continue;
                    }}
                    return {RESULT}::Err(at(conf_refused(second, &why)));
                }}
                conf_compare(&conf_abstract(&{snapshot}), &next, &format!("after `{{}}`", second.join(" "))).map_err(at)?;
                match conf_commit(p, early) {{
                    {RESULT}::Err(why) if why == CONF_UNIMPLEMENTED => {{
                        stopped = conf_stop(&mut report, first);
                        continue;
                    }}
                    {RESULT}::Ok(()) => return {RESULT}::Err(at(format!("the service committed `{{}}`, prepared before `{{}}` changed a row it writes: the write must be conditional on what the row was", first.join(" "), second.join(" ")))),
                    {RESULT}::Err(why) if why.starts_with(CONF_STORE_FAILED) => return {RESULT}::Err(at(conf_refused(first, &why))),
                    {RESULT}::Err(_) => {{}}
                }}
                conf_compare(&conf_abstract(&{snapshot}), &next, &format!("after the refused commit of `{{}}`", first.join(" "))).map_err(at)?;
                want = next;
                report.interleavings += 1;
            }}
            other => return {RESULT}::Err(at(format!("unknown record {{other}}"))),
        }}
    }}
    {RESULT}::Ok(report)
}}

/// How the text of a `StoreFailed` starts: a failure of the service, never a refusal.
const CONF_STORE_FAILED: &str = "StoreFailed: ";

/// What is wrong when the service did not run `call`, which the model runs, or refused it with
/// `why`: a refusal, or, for `StoreFailed`, a failure of the service.
fn conf_refused(call: &[&str], why: &str) -> {STRING} {{
    if why.starts_with(CONF_STORE_FAILED) {{
        format!("the service failed on `{{}}`: {{why}}", call.join(" "))
    }} else {{
        format!("the model runs `{{}}` here, and the service refused it: {{why}}", call.join(" "))
    }}
}}

/// The store against the model's state: every line one holds and the other does not.
fn conf_compare(got: &[{STRING}], want: &[{STRING}], when: &str) -> {RESULT}<(), {STRING}> {{
    if got == want {{
        return {RESULT}::Ok(());
    }}
    let mut out = format!("{{when}}, the store differs from the model:");
    for line in want.iter().filter(|l| !got.contains(l)) {{
        out.push_str(&format!("\n  model only: {{line}}"));
    }}
    for line in got.iter().filter(|l| !want.contains(l)) {{
        out.push_str(&format!("\n  store only: {{line}}"));
    }}
    {RESULT}::Err(out)
}}

/// Prepares and commits a call: the outer `Err` is a call the port cannot make, the inner one
/// the use case's error, as text.
fn conf_run<P: ConformancePort>(conf_port: &mut P, call: &[&str]) -> {RESULT}<{RESULT}<(), {STRING}>, {STRING}> {{
    {RESULT}::Ok(match conf_prepare(conf_port, call)? {{
        {RESULT}::Ok(w) => conf_commit(conf_port, w),
        {RESULT}::Err(why) => {RESULT}::Err(why),
    }})
}}

/// The refusal `conf_catch` turns the panic of an `Unimplemented<Contract>` method into.
const CONF_UNIMPLEMENTED: &str = "not implemented: rdra-ish unimplemented port";

/// Counts a call that reached an unimplemented method.
fn conf_count(report: &mut ConformanceReport, call: &[&str]) {{
    let action = call.first().copied().unwrap_or_default().to_string();
    *report.unimplemented.entry(action).or_insert(0) += 1;
}}

/// Counts a call that reached an unimplemented method, and its trace as stopped there.
fn conf_stop(report: &mut ConformanceReport, call: &[&str]) -> bool {{
    conf_count(report, call);
    report.stopped += 1;
    true
}}

fn conf_next<'a>(args: &mut impl ::core::iter::Iterator<Item = &'a str>) -> {RESULT}<&'a str, {STRING}> {{
    args.next().ok_or_else(|| "too few values".to_string())
}}

/// The value `t` spells, of the type `T`.
fn conf_parse<T: ::core::str::FromStr>(t: &str) -> {RESULT}<T, {STRING}>
where
    T::Err: {FMT}::Display,
{{
    t.parse::<T>().map_err(|e| format!("{{t}}: {{e}}"))
}}

"##,
        format = string_literal(TRACES_FORMAT),
        seed = called(port.asynchronous, "p", "seed(::core::mem::take(&mut seed))"),
        snapshot = called(port.asynchronous, "p", "snapshot()"),
        FMT = "::core::fmt",
    ));
}

/// A call of `method` on the port `place`, run to its end.
pub(super) fn called(asynchronous: bool, place: &str, method: &str) -> String {
    if asynchronous {
        format!("{place}.block_on({place}.{method})")
    } else {
        format!("{place}.{method}")
    }
}

/// The key of the type parameter of `conf_prepare` and `conf_commit`, which name the model's types
/// too.
pub(super) const PORT_PARAM: &str = "rust:port";

/// The key of the type parameter of an unimplemented contract, for the service.
pub(super) const SERVICE_PARAM: &str = "rust:service";

/// What `conf_prepare` and `conf_commit` call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Callee {
    /// Any `ConformancePort`.
    Port,
    /// The `ModelPort` of the property test, whose own methods are never async.
    Model,
}

/// The calls: `conf_prepare` reads a call's values and prepares it; `conf_commit` commits it.
pub(super) fn print_calls(domain: &DomainModel, port: &PortDecl, callee: Callee, out: &mut String) {
    let asynchronous = port.asynchronous && callee == Callee::Port;
    let (generic, ty) = match callee {
        Callee::Port => {
            let name = domain.derived(PORT_PARAM).unwrap_or("P");
            (format!("<{name}: ConformancePort>"), name)
        }
        Callee::Model => (String::new(), "ModelPort"),
    };
    // A model whose every action is an entry point has no call: the harness names none.
    if port.methods.is_empty() {
        out.push_str(&format!(
            "fn conf_prepare{generic}(_conf_port: &mut {ty}, call: &[&str]) -> {RESULT}<{RESULT}<ConfWrite, {STRING}>, {STRING}> {{\n    let action = call.first().copied().unwrap_or_default();\n    {RESULT}::Err(format!(\"no use case {{action}} in this port\"))\n}}\n\n"
        ));
        out.push_str(&format!(
            "fn conf_commit{generic}(_conf_port: &mut {ty}, write: ConfWrite) -> {RESULT}<(), {STRING}> {{\n    match write {{}}\n}}\n\n"
        ));
        return;
    }
    // The calls.
    out.push_str(&format!(
        r##"/// Calls `f`: its value, or `Err(CONF_UNIMPLEMENTED)` when it panicked as an
/// `Unimplemented<Contract>` method does. Any other panic goes on.
fn conf_catch<T>(f: impl ::core::ops::FnOnce() -> T) -> {RESULT}<T, {STRING}> {{
    ::std::thread_local! {{
        static CATCHING: ::core::cell::Cell<bool> = const {{ ::core::cell::Cell::new(false) }};
    }}
    struct Reset(bool);
    impl ::core::ops::Drop for Reset {{
        fn drop(&mut self) {{
            CATCHING.with(|c| c.set(self.0));
        }}
    }}
    static QUIET: ::std::sync::Once = ::std::sync::Once::new();
    // The panic of an unimplemented method is the harness's to report, not the test's to print.
    QUIET.call_once(|| {{
        let previous = ::std::panic::take_hook();
        ::std::panic::set_hook(::std::boxed::Box::new(move |info| {{
            let quiet = CATCHING.with(::core::cell::Cell::get)
                && conf_message(info.payload()) == {OPTION}::Some(CONF_UNIMPLEMENTED);
            if !quiet {{
                previous(info);
            }}
        }}));
    }});
    let _reset = Reset(CATCHING.with(|c| c.replace(true)));
    match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(f)) {{
        {RESULT}::Ok(v) => {RESULT}::Ok(v),
        {RESULT}::Err(payload) if conf_message(&*payload) == {OPTION}::Some(CONF_UNIMPLEMENTED) => {{
            {RESULT}::Err(CONF_UNIMPLEMENTED.to_string())
        }}
        {RESULT}::Err(payload) => ::std::panic::resume_unwind(payload),
    }}
}}

/// The text of a panic.
fn conf_message(payload: &(dyn ::core::any::Any + ::core::marker::Send)) -> {OPTION}<&str> {{
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<{STRING}>().map({STRING}::as_str))
}}

"##
    ));
    out.push_str(&format!(
        "#[allow(unused_mut, unused_variables)] // a model whose calls take no values reads none\nfn conf_prepare{generic}(conf_port: &mut {ty}, call: &[&str]) -> {RESULT}<{RESULT}<ConfWrite, {STRING}>, {STRING}> {{\n"
    ));
    out.push_str("    let ::core::option::Option::Some((&action, values)) = call.split_first() else {\n        return ::core::result::Result::Err(\"a call names no use case\".to_string());\n    };\n");
    out.push_str("    let mut conf_args = values.iter().copied();\n");
    out.push_str("    match action {\n");
    for (k, m) in port.methods.iter().enumerate() {
        out.push_str(&format!("        {} => {{\n", string_literal(&m.action)));
        let mut args = Vec::new();
        // The harness runs each call as the first actor that performs the use case.
        let caller = port
            .contracts
            .iter()
            .find(|c| c.methods.contains(&k))
            .and_then(|c| c.caller.as_ref());
        if let Some(caller) = caller {
            let cap = &domain.capabilities[caller.actors[0]];
            args.push(format!("{}::from({}::issue())", caller.name, cap.name));
        }
        for a in m.args() {
            if a.named_by().is_some() {
                out.push_str("            let _ = conf_args.next();\n");
                continue;
            }
            let value = match a {
                PortArg::Id(a) => parse(domain, &FieldType::Id(a.ty.clone()), false),
                PortArg::Event(a) => {
                    let event = domain.events.iter().find(|e| e.name == a.ty);
                    let fields: Vec<String> = event
                        .map(|e| e.fields.clone())
                        .unwrap_or_default()
                        .iter()
                        .map(|f| {
                            format!(
                                "{}: {}",
                                ident(&f.name),
                                parse(domain, &FieldType::Id(f.id_ty.clone()), false)
                            )
                        })
                        .collect();
                    if fields.is_empty() {
                        a.ty.clone()
                    } else {
                        format!("{} {{ {} }}", a.ty, fields.join(", "))
                    }
                }
                PortArg::Input(i) => parse_wrapped(domain, &i.ty, i.nullable, i.wrapped),
                PortArg::Choice(a) => parse(domain, &FieldType::Enum(a.ty.clone()), false),
            };
            // The names of the function around it.
            let own = if ["args", "catch", "next", "parse", "port", "why"].contains(&a.name()) {
                "_"
            } else {
                ""
            };
            let v = ident(&format!("conf_{}{own}", a.name()));
            out.push_str(&format!("            let {v} = {value};\n"));
            args.push(v);
        }
        out.push_str(&format!(
            "            {RESULT}::Ok(conf_catch(|| {}).and_then(|r| r.map(ConfWrite::{}).map_err(|e| conf_why(&e))))\n        }}\n",
            called(
                asynchronous,
                "conf_port",
                &format!("{}({})", method_names(m)[0], args.join(", "))
            ),
            m.name
        ));
    }
    out.push_str(&format!(
        "        other => {RESULT}::Err(format!(\"no use case {{other}} in this port\")),\n    }}\n}}\n\n"
    ));
    out.push_str(&format!(
        "fn conf_commit{generic}(conf_port: &mut {ty}, write: ConfWrite) -> {RESULT}<(), {STRING}> {{\n    match write {{\n"
    ));
    for m in &port.methods {
        out.push_str(&format!(
            "        ConfWrite::{}(w) => conf_catch(|| {}).and_then(|r| r.map_err(|e| conf_why(&e))),\n",
            m.name,
            called(
                asynchronous,
                "conf_port",
                &format!("{}(w)", method_names(m)[1])
            )
        ));
    }
    out.push_str("    }\n}\n\n");
    out.push_str(&format!(
        "/// Why the service refused a call: the kind of its error, `: `, and its text.\nfn conf_why(e: &(dyn ::std::error::Error + 'static)) -> {STRING} {{\n    let kind = match e.source() {{\n        {OPTION}::Some(d) if d.is::<NotEnabled>() => \"NotEnabled\",\n        {OPTION}::Some(d) if d.is::<NotFound>() => \"NotFound\",\n        {OPTION}::Some(d) if d.is::<StoreFailed>() => \"StoreFailed\",\n        {OPTION}::Some(d) if d.is::<Rejected>() => \"Rejected\",\n        {OPTION}::Some(d) if d.is::<InvalidArgument>() => \"InvalidArgument\",\n        _ => \"an error of no kind\",\n    }};\n    format!(\"{{kind}}: {{e}}\")\n}}\n\n"
    ));
}

/// `conf_seed_row`: the rows of an initial state.
fn print_seed_rows(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    // The rows of an initial state.
    out.push_str(&format!(
        "#[allow(unused_mut)] // an entity of one column takes it without advancing\nfn conf_seed_row(seed: &StoreSnapshot, toks: &[&str]) -> {RESULT}<StoreSnapshot, {STRING}> {{\n"
    ));
    out.push_str("    let ::core::option::Option::Some((&entity, values)) = toks.split_first() else {\n        return ::core::result::Result::Err(\"a row names no entity\".to_string());\n    };\n");
    out.push_str("    let mut conf_args = values.iter().copied();\n");
    out.push_str("    let mut next = seed.clone();\n");
    out.push_str("    match entity {\n");
    for e in &port.entities {
        let fields: Vec<String> = e
            .columns
            .iter()
            .map(|f| format!("{}: {}", ident(&f.wire), parse(domain, &f.ty, f.nullable)))
            .collect();
        out.push_str(&format!(
            "        {} => next.{}.push({} {{ {} }}),\n",
            string_literal(&e.entity),
            ident(&e.field),
            e.ty,
            fields.join(", ")
        ));
    }
    out.push_str(&format!(
        "        other => return {RESULT}::Err(format!(\"no entity {{other}} in this port\")),\n    }}\n    {RESULT}::Ok(next)\n}}\n\n"
    ));
}

/// `{}`, `row.id` as `conf_abstract` formats the id of type `id_ty` at `place`: a key over
/// several columns has one per column.
pub(super) fn id_text(domain: &DomainModel, id_ty: &str, place: &str) -> (String, String) {
    match domain.id_parts(id_ty) {
        Some(parts) => (
            vec!["{}"; parts.len()].join(","),
            parts
                .iter()
                .map(|f| format!("{place}.{}", ident(&f.wire)))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        None => ("{}".to_string(), place.to_string()),
    }
}

/// [`id_text`] as the harness compares it: a decimal number by its value.
fn compared_id(domain: &DomainModel, id_ty: &str, place: &str) -> (String, String) {
    let (holes, args) = id_text(domain, id_ty, place);
    let args = match domain.id_parts(id_ty) {
        Some(parts) => parts
            .iter()
            .map(|f| compared(domain, &f.ty, format!("{place}.{}", ident(&f.wire))))
            .collect::<Vec<_>>()
            .join(", "),
        None => compared(domain, &FieldType::Id(id_ty.to_string()), args),
    };
    (holes, args)
}

/// The value at `place` as a format argument the harness compares.
fn compared(domain: &DomainModel, ty: &FieldType, place: String) -> String {
    if domain.is_decimal(ty) {
        format!("conf_decimal(&{place})")
    } else {
        place
    }
}

/// `conf_decimal`, where `text` calls it.
pub(super) fn print_decimal(text: &str, out: &mut String) {
    if text.contains("conf_decimal(") {
        out.push_str(CONF_DECIMAL);
    }
}

const CONF_DECIMAL: &str = r#"/// The text of a number without the zeros that do not count: a database may give `1` back as `1.00`.
fn conf_decimal(value: &impl ::std::string::ToString) -> ::std::string::String {
    let text = value.to_string();
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

"#;

/// `conf_abstract`: the store as the traces spell a state.
pub(super) fn print_abstraction(domain: &DomainModel, port: &PortDecl, out: &mut String) {
    // The abstraction.
    out.push_str(&format!(
        "/// The store as the traces spell a state: one line per row with the columns the model\n/// tracks, per pending run mark, and per raise a triggered use case reads; sorted.\n#[allow(unused_mut)]\nfn conf_abstract(s: &StoreSnapshot) -> {VEC}<{STRING}> {{\n    let mut out: {VEC}<{STRING}> = {VEC}::new();\n"
    ));
    for e in &port.entities {
        out.push_str(&format!("    for row in &s.{} {{\n", ident(&e.field)));
        out.push_str(&format!(
            "        let mut line = format!(\"{} {}\", {});\n",
            e.entity,
            vec!["{}"; e.key.parts.len()].join(","),
            e.key
                .parts
                .iter()
                .map(|f| compared(domain, &f.ty, format!("row.{}", ident(&f.wire))))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        for (field, how) in &e.tracked {
            out.push_str(&format!(
                "        line.push_str(&format!(\" {}={{}}\", {}));\n",
                field.wire,
                abstracted(domain, field, *how)
            ));
        }
        out.push_str("        out.push(line);\n    }\n");
    }
    for r in &port.runs {
        let (holes, id) = compared_id(domain, &r.id_ty, "m.id");
        out.push_str(&format!(
            "    for m in &s.{} {{\n        out.push(format!(\"mark {} {} {holes} {{}}\", {id}, m.step));\n    }}\n",
            ident(&r.field),
            r.usecase,
            r.entity
        ));
    }
    for ev in &port.events {
        out.push_str(&format!("    for ev in &s.{} {{\n", ident(&ev.field)));
        for (field, tracked) in &ev.ids {
            if *tracked {
                let (holes, id) =
                    compared_id(domain, &field.id_ty, &format!("ev.{}", ident(&field.name)));
                out.push_str(&format!(
                    "        out.push(format!(\"raised {} {} {holes}\", {id}));\n",
                    ev.ty, field.entity
                ));
            }
        }
        out.push_str("    }\n");
    }
    out.push_str("    out.sort();\n    out.dedup();\n    out\n}\n\n");
}

/// The probe (docs/design/code-check.md): a test file of the service's crate that states, one
/// line per use case, that the service implements its contract, so a use case nobody
/// implements is a compile error on its line; and the conformance test, when bound.
pub(super) fn probe(
    domain: &DomainModel,
    binding: &super::ProbeBinding,
) -> Option<super::probe::Probe> {
    let port = domain.port_with_contracts()?;
    let mut w = super::probe::ProbeWriter::new(
        "// Generated by rdra-ish codegen (experimental): the contract probe of `check --code`.",
    );
    w.line(
        "// Never edited by hand: `rdra-ish codegen --code` writes it again. A compile error on a",
    );
    w.line("// use case's line is that use case not implemented by the service.");
    w.line(
        "//! The contract probe of `rdra-ish check --code`: the service implements every use case.",
    );
    w.line("");
    w.line(&format!("type Service = {};", binding.service));
    w.line("");
    let module = &binding.module;
    for c in &port.contracts {
        w.usecase(
            &format!(
                "const _: fn() = || {{ fn uc<T: {module}::{}>() {{}} uc::<Service>(); }}; // usecase {}",
                c.name, c.usecase
            ),
            c,
        );
    }
    if let (Some((new, traces)), true) = (&binding.conformance, domain.harness().is_some()) {
        let reads = binding.reads.as_ref().and_then(|(reads, stores)| {
            let places = Places {
                domain: &format!("{module}::"),
                reads: &format!("{reads}::"),
                db: binding.stores.as_deref()?,
            };
            reads_check(super::Lang::Rust, domain, stores, &places)
        });
        w.line("");
        w.line("/// The service against the model's traces, by the generated harness.");
        w.line("#[test]");
        w.line("fn rdra_conformance() {");
        w.line(&format!(
            "    let traces = match std::env::var({}) {{",
            string_literal(TRACES_ENV)
        ));
        w.line("        Ok(path) if !path.is_empty() => std::fs::read_to_string(&path)");
        w.line("            .unwrap_or_else(|e| panic!(\"rdra-ish conformance: cannot read {path}: {e}\")),");
        w.line(&format!(
            "        _ => include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {})).to_string(),",
            string_literal(&format!("/{traces}"))
        ));
        w.line("    };");
        w.line(&format!(
            "    match {module}::conform(|| -> Service {{ {new} }}, &traces) {{"
        ));
        w.line("        Err(why) => panic!(\"rdra-ish conformance: {why}\"),");
        w.line("        Ok(report) => println!(\"{}\", report.unimplemented_line()),");
        w.line("    }");
        if let Some(db) = binding.stores.as_ref().filter(|_| domain.keeps_stores()) {
            w.line("    // Each store by itself, but not on a substitute's traces.");
            w.line(&format!(
                "    if std::env::var({}).map_or(true, |path| path.is_empty()) {{",
                string_literal(TRACES_ENV)
            ));
            let reference = if port.asynchronous { "&" } else { "&mut " };
            w.line(&format!(
                "        let wrong = {module}::{}({reference}{db});",
                super::snake(&super::service::check_name(domain))
            ));
            w.line(&format!(
                "        if !wrong.is_empty() && !wrong.iter().any(|w| w.contains({})) {{",
                string_literal(STORES_UNWRITTEN)
            ));
            w.line("            println!(\"{}\", wrong.join(\"\\n\"));");
            w.line(&format!(
                "            panic!(\"{STORES_REPORT}{{}}\", wrong[0]);"
            ));
            w.line("        }");
            w.line("        if wrong.is_empty() {");
            w.line(&format!("            println!(\"{STORES_OK}\");"));
            w.line("        }");
            if let Some(check) = &reads {
                w.line("        // Each declared read by itself.");
                w.line("        let wrong = check_reads();");
                w.line("        if !wrong.is_empty() {");
                w.line("            println!(\"{}\", wrong.join(\"\\n\"));");
                w.line(&format!(
                    "            panic!(\"{READS_REPORT}{{}}\", wrong[0]);"
                ));
                w.line("        }");
                w.line(&format!(
                    "        println!(\"{READS_OK}{}\");",
                    check.covers
                ));
            }
            w.line("    }");
        }
        if let Some(http) = &binding.http {
            http_check(&mut w, module, new, http, port.asynchronous);
        }
        w.line("}");
        if let Some(http) = &binding.http {
            w.line("");
            w.line("/// What sends the requests of the HTTP check to the router of the service.");
            w.line(&format!("#[path = {}]", string_literal(&http.file)));
            w.line("mod http_test;");
        }
        if let Some(check) = &reads {
            w.line("");
            for line in check.text.lines() {
                w.line(line);
            }
        }
    }
    Some(w.finish())
}

/// The lines of the conformance test that send the calls of the model to the service's handlers.
fn http_check(
    w: &mut super::probe::ProbeWriter,
    module: &str,
    new: &str,
    http: &super::HttpBinding,
    asynchronous: bool,
) {
    use super::http::HTTP_REPORT;
    let send = match asynchronous {
        true => format!(
            "{module}::ConformancePort::block_on(port, http_test::send({}, request))",
            http.database
        ),
        false => format!("http_test::send({}, request)", http.database),
    };
    w.line("    // The calls of the model through the handlers, but not a substitute's.");
    w.line(&format!(
        "    if std::env::var({}).map_or(true, |path| path.is_empty()) {{",
        string_literal(TRACES_ENV)
    ));
    w.line(&format!(
        "        let cases = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {}));",
        string_literal(&format!("/{}", http.cases))
    ));
    w.line("        let status = |status: u16, code: &str, detail: &str| {");
    w.line("            let code: &'static str = code.to_string().leak();");
    w.line(&format!(
        "            http_test::status(&{}::ApiRefusal {{ status, code, detail: detail.to_string() }})",
        http.dto
    ));
    w.line("        };");
    w.line(&format!(
        "        let send = |port: &mut Service, request: {module}::HttpRequest| {{"
    ));
    w.line(&format!("            {send}"));
    w.line("        };");
    let pages = match http.pages {
        true => "Some(http_test::sends_pages)",
        false => "None",
    };
    w.line(&format!(
        "        match {module}::conform_http(|| -> Service {{ {new} }}, cases, http_test::SETS_CLOCK, {pages}, status, send) {{"
    ));
    w.line("            Ok(line) => println!(\"{line}\"),");
    w.line(&format!(
        "            Err(faults) => panic!(\"{HTTP_REPORT}\\n{{}}\", faults.join(\"\\n\")),"
    ));
    w.line("        }");
    w.line("    }");
}

/// The capability of each actor and the caller type of each use case (#337): a prepare or an
/// entry point takes the caller, so code that has no capability of an actor that performs the
/// use case cannot run it.
fn print_capabilities(domain: &DomainModel, port: &super::ir::PortDecl, out: &mut String) {
    if domain.capabilities.is_empty() {
        return;
    }
    out.push_str("// ── Capabilities: who may run each use case ──\n\n");
    for cap in &domain.capabilities {
        out.push_str(&doc(
            &[
                format!("The capability of the actor {} ({}): the use cases it performs take it.", cap.actor, cap.label),
                format!("Made only by `issue`, which the code calls once it has authenticated a {}; rdra-ish does not check who calls it.", cap.actor),
            ],
            "",
        ));
        out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
        out.push_str(&format!("pub struct {}(());\n\n", cap.name));
        out.push_str(&format!(
            "impl {} {{\n    /// The capability, for code that has authenticated a {}.\n    pub fn issue() -> Self {{\n        Self(())\n    }}\n}}\n\n",
            cap.name, cap.actor
        ));
    }
    for c in &port.contracts {
        let Some(caller) = &c.caller else {
            continue;
        };
        out.push_str(&format!(
            "/// Who may run {}: an actor that performs it, by its capability.\n",
            c.usecase
        ));
        out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
        out.push_str(&format!("pub enum {} {{\n", caller.name));
        for &i in &caller.actors {
            let cap = &domain.capabilities[i];
            out.push_str(&format!(
                "    /// The actor {}.\n    {}({}),\n",
                cap.actor,
                super::type_ident(&cap.actor),
                cap.name
            ));
        }
        out.push_str("}\n\n");
        for &i in &caller.actors {
            let cap = &domain.capabilities[i];
            out.push_str(&format!(
                "impl ::core::convert::From<{0}> for {1} {{\n    fn from(cap: {0}) -> Self {{\n        Self::{2}(cap)\n    }}\n}}\n\n",
                cap.name,
                caller.name,
                super::type_ident(&cap.actor)
            ));
        }
    }
}

/// One trait per use case (docs/design/code-check.md, decision 6): the prepare and commit
/// methods of its actions. A service implements each; the probe names each.
/// A port method's two calls: `prepare_<action>` and `commit_<action>`.
pub(super) fn method_names(m: &PortMethod) -> [String; 2] {
    let snake = snake(&m.name);
    [format!("prepare_{snake}"), format!("commit_{snake}")]
}

/// The method of an entry point (#335): `run_<action>`.
pub(super) fn entry_name(name: &str) -> String {
    format!("run_{}", snake(name))
}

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
                format!("The use case {}{at}: {}.", c.usecase, c.label),
                "Each action with functions is two calls: `prepare_*` loads its rows by id and calls the dispatcher or transition function, writing nothing; the matching `commit_*` stores the rows, marks, and events the result holds in one transaction, each row only where it still is what the result's `<row>_expected` names. Either returns the use case's error and changes nothing when the use case does not run.".to_string(),
            ];
        lines.extend(c.intent.iter().cloned());
        out.push_str(&doc(&lines, ""));
        out.push_str(&format!("pub trait {} {{\n", c.name));
        for &i in &c.methods {
            let m = &port.methods[i];
            let error = &c.error;
            out.push_str(&doc(
                &[format!(
                    "Loads the rows of {} (the action {}) and runs it, writing nothing.",
                    m.usecase, m.action
                )],
                "    ",
            ));
            let mut params = params(m);
            if let Some(caller) = &c.caller {
                params.insert(0, format!("by: {}", caller.name));
            }
            out.push_str(&super::rust::allow_arguments(params.len() + 1, "    "));
            let [prepare, commit] = method_names(m);
            out.push_str(&format!(
                "    {};\n",
                declared(
                    port.asynchronous,
                    &prepare,
                    &params.iter().map(|p| format!(", {p}")).collect::<String>(),
                    &format!("{RESULT}<{}, {error}>", m.write)
                )
            ));
            out.push_str(&doc(
                &[format!(
                    "Stores what `{prepare}` returned in one transaction."
                )],
                "    ",
            ));
            out.push_str(&format!(
                "    {};\n",
                declared(
                    port.asynchronous,
                    &commit,
                    &format!(", write: {}", m.write),
                    &format!("{RESULT}<(), {error}>")
                )
            ));
        }
        for e in &c.entries {
            out.push_str(&doc(
                &[format!(
                    "Runs the action {} of {} whole, by the ids of its rows: the generator prints no function for it, so the service writes it and keeps the obligations.",
                    e.action, c.usecase
                )],
                "    ",
            ));
            let mut params: Vec<String> = e
                .rows
                .iter()
                .map(|(n, ty)| format!(", {}: {ty}", ident(n)))
                .collect();
            if let Some(caller) = &c.caller {
                params.insert(0, format!(", by: {}", caller.name));
            }
            out.push_str(&super::rust::allow_arguments(params.len() + 1, "    "));
            out.push_str(&format!(
                "    {};\n",
                declared(
                    port.asynchronous,
                    &entry_name(&e.name),
                    &params.concat(),
                    &format!("{RESULT}<(), {}>", c.error)
                )
            ));
        }
        out.push_str("}\n\n");
        print_unimplemented(domain, port, c, out);
    }
}

/// `Unimplemented<Contract>` (docs/design/algebraic-codegen.md, "The unimplemented port"): a
/// marker a service implements for a contract it has not implemented yet, and the impl of the
/// contract for every type that has it, whose methods panic as `unimplemented!` does with the
/// message the harness tells apart. Rust has no embedding, so the unit is the contract.
/// A contract with an entry point (`run_<action>`) gets none.
fn print_unimplemented(
    domain: &DomainModel,
    port: &PortDecl,
    c: &super::ir::ContractDecl,
    out: &mut String,
) {
    // An entry point's method is the service's to write: the harness drives none, so a
    // stand-in for it would never be reported. A contract with one gets no marker.
    if !c.entries.is_empty() {
        return;
    }
    let marker = super::conformance::unimplemented_contract(&c.name);
    out.push_str(&doc(
        &[
            format!("Implement it for a service that does not implement `{}` yet: the service then has `{0}`, each method of which panics as `unimplemented!` does. `conform` stops a trace at such a call and reports the calls by use case; `rdra-ish check --code=run` lists them, and `--deny-incomplete` fails on any. Remove the impl when the service implements `{0}`.", c.name),
        ],
        "",
    ));
    out.push_str(&format!("pub trait {marker} {{}}\n\n"));
    // The future of an async method holds `&self`, so it is `Send` for a `Sync` service.
    let sync = if port.asynchronous {
        " + ::core::marker::Sync"
    } else {
        ""
    };
    let service = domain.derived(SERVICE_PARAM).unwrap_or("T");
    out.push_str(&format!(
        "impl<{service}: {marker}{sync}> {} for {service} {{\n",
        c.name
    ));
    let error = &c.error;
    let blank = |p: &String| format!(", _: {}", p.split_once(": ").map_or(p.as_str(), |(_, t)| t));
    for &i in &c.methods {
        let m = &port.methods[i];
        let mut params = params(m);
        if let Some(caller) = &c.caller {
            params.insert(0, format!("by: {}", caller.name));
        }
        let [prepare, commit] = method_names(m);
        out.push_str(&super::rust::allow_arguments(params.len() + 1, "    "));
        out.push_str(&format!(
            "    {} {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
            implemented(
                port.asynchronous,
                &prepare,
                &params.iter().map(blank).collect::<String>(),
                &format!("{RESULT}<{}, {error}>", m.write)
            )
        ));
        out.push_str(&format!(
            "    {} {{\n        unimplemented!(\"rdra-ish unimplemented port\")\n    }}\n",
            implemented(
                port.asynchronous,
                &commit,
                &format!(", _: {}", m.write),
                &format!("{RESULT}<(), {error}>")
            )
        ));
    }
    out.push_str("}\n\n");
}

pub(super) fn params(m: &super::ir::PortMethod) -> Vec<String> {
    m.passed()
        .map(|a| match a {
            PortArg::Id(a) | PortArg::Event(a) | PortArg::Choice(a) => {
                format!("{}: {}", ident(&a.name), a.ty)
            }
            PortArg::Input(i) => {
                let ty = wrapped_type(field_type(&i.ty), i.wrapped);
                let ty = if i.nullable {
                    format!("{OPTION}<{ty}>")
                } else {
                    ty
                };
                format!("{}: {ty}", ident(&i.name))
            }
        })
        .collect()
}

/// An expression that reads the next value of `conf_args` as `ty`, through the parser of the
/// type: the harness meets the module at its boundary as a store would.
pub(super) fn parse(domain: &DomainModel, ty: &FieldType, nullable: bool) -> String {
    parse_wrapped(domain, ty, nullable, false)
}

/// [`parse`], into the wrapper of a marked column where `wrapped`.
fn parse_wrapped(domain: &DomainModel, ty: &FieldType, nullable: bool, wrapped: bool) -> String {
    // The id of a key over several columns is one value: its columns, joined by `,`.
    if let FieldType::Id(name) = ty {
        if let Some(parts) = domain.id_parts(name) {
            let fields: Vec<String> = parts
                .iter()
                .map(|f| format!("{}: {}", ident(&f.wire), parse(domain, &f.ty, f.nullable)))
                .collect();
            return format!(
                "{{ let mut conf_args = conf_next(&mut conf_args)?.split(','); {name} {{ {} }} }}",
                fields.join(", ")
            );
        }
    }
    let value = |t: &str| -> String {
        let value = match ty {
            FieldType::Scalar(Scalar::String) => format!("{t}.to_string()"),
            other => format!("conf_parse::<{}>({t})?", field_type(other)),
        };
        if wrapped {
            format!("{SENSITIVE}::new({value})")
        } else {
            value
        }
    };
    if nullable {
        format!(
            "{{ let t = conf_next(&mut conf_args)?; if t == \"~\" {{ {OPTION}::None }} else {{ {OPTION}::Some({}) }} }}",
            value("t")
        )
    } else {
        format!("{{ let t = conf_next(&mut conf_args)?; {} }}", value("t"))
    }
}

/// The tracked column `field` of `row`, abstracted as the model holds it: a format argument.
fn abstracted(domain: &DomainModel, field: &Field, how: Track) -> String {
    let place = format!("row.{}", ident(&field.wire));
    match (how, field.nullable) {
        (Track::Presence, true) => {
            format!("if {place}.is_some() {{ \"+\" }} else {{ \"~\" }}")
        }
        (Track::Presence, false) => "\"+\"".to_string(),
        (Track::Exact, true) => format!(
            "match &{place} {{ {OPTION}::Some(x) => {}, {OPTION}::None => \"~\".to_string() }}",
            if domain.is_decimal(&field.ty) {
                "conf_decimal(x)"
            } else {
                "x.to_string()"
            }
        ),
        (Track::Exact, false) => compared(domain, &field.ty, place),
    }
}
