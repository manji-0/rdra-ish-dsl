//! A test of each values function (`[code.<lang>] value_tests`), written once beside it. It has
//! the rows and the call of a trace of the model that runs the action, through the service's own
//! function, and leaves to its owner what the call must store: the traces hold those values
//! themselves, so no generated check can tell a wrong one.

use std::collections::BTreeMap;

use super::super::super::ir::{
    DomainModel, FieldType, PortArg, PortDecl, PortMethod, Scalar, SENSITIVE, SENSITIVE_OF,
};
use super::super::super::{go, type_ident};
use super::super::super::{go_port, rust as rs, rust_port, snake, string_literal, ts, ts_port};
use super::{d, d_val, further, name, values, ActionPlan, Go, Rust, TypeScript};
use super::{Stores, GO_DB, RS_UNWRITTEN};

/// How a trace of the model reaches one action, each line as its words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Case {
    /// The rows it starts from: the entity, and the value of each column.
    rows: Vec<Vec<String>>,
    /// The calls before it: the action, and its arguments.
    before: Vec<Vec<String>>,
    /// The arguments of the call itself.
    args: Vec<String>,
}

/// For each action that `traces` run, the case with the fewest calls before it.
pub fn cases(traces: &str) -> BTreeMap<String, Case> {
    let mut out: BTreeMap<String, Case> = BTreeMap::new();
    let (mut rows, mut before) = (Vec::new(), Vec::new());
    for line in traces.lines() {
        let words = |from: usize| -> Vec<String> {
            (line.split_whitespace().skip(from))
                .map(str::to_string)
                .collect()
        };
        match line.split_whitespace().next() {
            Some("T") => {
                rows.clear();
                before.clear();
            }
            Some("R") => rows.push(words(1)),
            Some("C") => {
                let call = words(2);
                let known = out.get(&call[0]);
                if known.is_none_or(|c| c.before.len() > before.len()) {
                    let case = Case {
                        rows: rows.clone(),
                        before: before.clone(),
                        args: call[1..].to_vec(),
                    };
                    out.insert(call[0].clone(), case);
                }
                before.push(call);
            }
            _ => {}
        }
    }
    out
}

/// What a test starts with: a case, or that the model has none.
fn intro(a: &ActionPlan<'_>, case: Option<&Case>) -> [String; 2] {
    let action = &a.method.name;
    match case {
        Some(_) => [
            format!("The rows and the call are of a trace of the model that runs {action}:"),
            "change them to what you want to test.".to_string(),
        ],
        None => [
            format!("No trace of the model runs {action}: store the rows it needs, call the"),
            "function, and compare what the store then holds.".to_string(),
        ],
    }
}

const COMPARE: [&str; 2] = [
    "Compare `after` with what the call must store, in place of the last line. The model does",
    "not decide:",
];

fn commented(lines: &[impl AsRef<str>], indent: &str) -> String {
    (lines.iter())
        .map(|l| format!("{indent}// {}\n", l.as_ref()))
        .collect()
}

/// A name for `name` that none of `reserved` is.
fn beside(name: &str, reserved: &[&str]) -> String {
    let mut name = name.to_string();
    while reserved.contains(&name.as_str()) {
        name.push('_');
    }
    name
}

/// The arguments of a call as `args` spells them, each with its text: one for an id, an input and
/// a choice, and one per field for an event.
fn spelled<'m>(
    domain: &DomainModel,
    m: &'m PortMethod,
    args: &'m [String],
) -> Vec<(PortArg<'m>, Vec<&'m str>)> {
    let mut rest = args.iter().map(String::as_str);
    m.args()
        .map(|a| {
            let n = match a {
                PortArg::Event(e) => {
                    let event = domain.events.iter().find(|d| d.name == e.ty);
                    event.map_or(0, |e| e.fields.len())
                }
                _ => 1,
            };
            (a, rest.by_ref().take(n).collect())
        })
        .collect()
}

/// The value of one language.
trait Literals {
    fn domain(&self) -> &DomainModel;
    /// `text` as a value of `ty`, which is not null.
    fn value(&self, ty: &FieldType, text: &str) -> String;
    fn wrapped(&self, value: String) -> String;
    fn nullable(&mut self, value: Option<String>, name: &str) -> String;
    /// The event `ty` with `(field, value)`s.
    fn event(&self, ty: &str, fields: &[(String, String)]) -> String;

    fn arg(&mut self, arg: &PortArg<'_>, texts: &[&str]) -> String {
        match arg {
            PortArg::Id(a) => self.value(&FieldType::Id(a.ty.clone()), texts[0]),
            PortArg::Choice(a) => self.value(&FieldType::Enum(a.ty.clone()), texts[0]),
            PortArg::Event(a) => {
                let event = self.domain().events.iter().find(|e| e.name == a.ty);
                let fields: Vec<(String, String)> = (event.into_iter().flat_map(|e| &e.fields))
                    .zip(texts)
                    .map(|(f, text)| {
                        let value = self.value(&FieldType::Id(f.id_ty.clone()), text);
                        (f.name.clone(), value)
                    })
                    .collect();
                self.event(&a.ty, &fields)
            }
            PortArg::Input(i) => {
                let value = (!i.nullable || texts[0] != "~").then(|| {
                    let value = self.value(&i.ty, texts[0]);
                    if i.wrapped {
                        self.wrapped(value)
                    } else {
                        value
                    }
                });
                match value {
                    Some(value) if !i.nullable => value,
                    value => self.nullable(value, &i.name),
                }
            }
        }
    }

    fn args(&mut self, m: &PortMethod, args: &[String]) -> Vec<String> {
        let domain = self.domain().clone();
        (spelled(&domain, m, args).iter())
            .map(|(a, texts)| self.arg(a, texts))
            .collect()
    }
}

/// The parts of a key over several columns: `(field, its text)`.
fn parts<'d, 't>(
    domain: &'d DomainModel,
    id: &str,
    text: &'t str,
) -> Option<Vec<(&'d super::super::super::ir::Field, &'t str)>> {
    let fields = domain.id_parts(id)?;
    Some(fields.iter().zip(text.split(',')).collect())
}

fn method<'p>(port: &'p PortDecl, action: &str) -> &'p PortMethod {
    (port.methods.iter().find(|m| m.action == action)).expect("a trace runs the port's actions")
}

/// The contract `m` is of.
fn contract<'p>(port: &'p PortDecl, m: &PortMethod) -> &'p super::super::super::ir::ContractDecl {
    let at = port.methods.iter().position(|x| x.action == m.action);
    (port.contracts.iter())
        .find(|c| at.is_some_and(|k| c.methods.contains(&k)))
        .expect("each method is of a contract")
}

/// The rows of `case` by entity, in the port's order.
fn rows_of<'c>(port: &'c PortDecl, case: &'c Case) -> Vec<(usize, Vec<&'c [String]>)> {
    (port.entities.iter().enumerate())
        .map(|(k, e)| {
            let rows = case.rows.iter().filter(|r| r[0] == e.entity);
            (k, rows.map(|r| &r[1..]).collect())
        })
        .collect()
}

// ── TypeScript ───────────────────────────────────────────────────────────────

struct TsLiterals<'a>(&'a DomainModel);

impl Literals for TsLiterals<'_> {
    fn domain(&self) -> &DomainModel {
        self.0
    }

    fn value(&self, ty: &FieldType, text: &str) -> String {
        let parsed = |ty: &str, value: String| format!("ok({}.parse({value}))", d_val(ty));
        match ty {
            FieldType::Scalar(Scalar::Int | Scalar::Bool) => text.to_string(),
            FieldType::Scalar(Scalar::String) => string_literal(text),
            FieldType::Scalar(s) => parsed(s.name(), string_literal(text)),
            FieldType::Enum(_) => string_literal(text),
            FieldType::Id(id) => match parts(self.0, id, text) {
                Some(parts) => {
                    let parts: Vec<String> = (parts.iter())
                        .map(|(f, text)| {
                            format!("{}: {}", ts::property(&f.wire), self.value(&f.ty, text))
                        })
                        .collect();
                    format!("{{ {} }}", parts.join(", "))
                }
                None if self.0.id_repr(id) == Scalar::Int => parsed(id, text.to_string()),
                None => parsed(id, string_literal(text)),
            },
        }
    }

    fn wrapped(&self, value: String) -> String {
        format!("{}.of({value})", d_val(SENSITIVE))
    }

    fn nullable(&mut self, value: Option<String>, _: &str) -> String {
        value.unwrap_or_else(|| "null".to_string())
    }

    fn event(&self, ty: &str, fields: &[(String, String)]) -> String {
        let kind = format!("kind: {}", string_literal(ty));
        let fields = (fields.iter()).map(|(n, v)| format!("{}: {v}", ts::property(n)));
        let all: Vec<String> = std::iter::once(kind).chain(fields).collect();
        format!("{{ {} }}", all.join(", "))
    }
}

const TS_OK: &str = "/** What `result` holds: an error fails the test. */
const ok = <T>(result: @Result<T, unknown>): T => {
  if (!result.ok) {
    assert.ifError(result.error);
    throw result.error;
  }
  return result.value;
};

";

impl TypeScript<'_> {
    pub(super) fn value_test(
        &self,
        a: &ActionPlan<'_>,
        stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        const OWN: [&str; 7] = ["after", "assert", "db", "ok", "openTestDb", "port", "test"];
        let port = self.domain.port.as_ref().expect("a skeleton is of a port");
        let m = a.method;
        let what = string_literal(&format!("the values of {}", m.name));
        let title = string_literal(&format!("{} computes its values", m.name));
        let unwritten = d(&ts::fn_name(&name(self.domain, "Unwritten")));
        let intro = commented(&intro(a, case), "  ");
        let Some(case) = case else {
            return self.file(
                &self.binding.harness,
                about,
                "import { test } from \"node:test\";\n",
                &format!("test({title}, async () => {{\n{intro}  {unwritten}({what});\n}});\n"),
            );
        };
        let mut literals = TsLiterals(self.domain);
        let mut out = TS_OK.replace("@Result", &d("Result"));
        out.push_str(&format!("test({title}, async () => {{\n  const db = openTestDb();\n  const port = {}(db);\n{intro}  await port.seed({{\n", self.service_port()));
        for (k, rows) in rows_of(port, case) {
            let e = &port.entities[k];
            let rows: Vec<String> = (rows.iter())
                .map(|row| {
                    let columns: Vec<String> = (e.columns.iter().zip(*row))
                        .map(|(f, text)| {
                            let null = f.nullable && text == "~";
                            let value = (!null).then(|| literals.value(&f.ty, text));
                            let value = literals.nullable(value, &f.wire);
                            format!("{}: {value}", ts::property(&f.wire))
                        })
                        .collect();
                    format!("      {{ {} }},\n", columns.join(", "))
                })
                .collect();
            let rows = if rows.is_empty() {
                "[]".to_string()
            } else {
                format!("[\n{}    ]", rows.concat())
            };
            out.push_str(&format!("    {}: {rows},\n", ts::property(&e.field)));
        }
        let kept = (port.runs.iter().map(|r| &r.field)).chain(port.events.iter().map(|e| &e.field));
        for field in kept {
            out.push_str(&format!("    {}: [],\n", ts::property(field)));
        }
        out.push_str("  });\n");
        let by = |m: &PortMethod| {
            let caller = contract(port, m).caller.as_ref()?;
            let cap = &self.domain.capabilities[caller.actors[0]].name;
            Some(format!("{}.issue()", d_val(cap)))
        };
        for call in &case.before {
            let m = method(port, &call[0]);
            let args = literals.args(m, &call[1..]);
            let args: Vec<(String, String)> =
                (ts_port::params(m).into_iter().map(|(n, _)| n).zip(args)).collect();
            let given: Vec<String> = (by(m).into_iter())
                .chain((!args.is_empty()).then(|| ts::args_value(&args)))
                .collect();
            let [prepare, commit] = ts_port::method_names(m);
            out.push_str(&format!(
                "  ok(await port.{commit}(ok(await port.{prepare}({}))));\n",
                given.join(", ")
            ));
        }
        let function = ts::fn_name(&m.name);
        let called = beside(&function, &OWN);
        let mut args = Vec::new();
        for ((arg, texts), (n, _)) in
            (spelled(self.domain, m, &case.args).iter()).zip(ts_port::params(m))
        {
            if !matches!(arg, PortArg::Id(_) | PortArg::Event(_)) {
                continue;
            }
            let mut reserved = OWN.to_vec();
            reserved.push(&called);
            let local = beside(&n, &reserved);
            out.push_str(&format!(
                "  const {local} = {};\n",
                match arg {
                    // The texts of an object are literals, not any string.
                    _ if literals.arg(arg, texts).starts_with('{') => {
                        format!("{} as const", literals.arg(arg, texts))
                    }
                    _ => literals.arg(arg, texts),
                }
            ));
            args.push((n, local));
        }
        let given: String = std::iter::once("db".to_string())
            .chain(by(m))
            .chain((!args.is_empty()).then(|| ts::args_value(&args)))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "  ok(await {called}({given}));\n  const after = await port.snapshot();\n{}{}  {unwritten}({what}, after);\n}});\n",
            commented(&COMPARE, "  "),
            self.open_values(a, "  "),
        ));
        let import = if called == function {
            function
        } else {
            format!("{function} as {called}")
        };
        let siblings = format!(
            "import assert from \"node:assert/strict\";\nimport {{ test }} from \"node:test\";\nimport {{ openTestDb }} from \"./db.ts\";\nimport {{ {import} }} from {};\n",
            string_literal(&format!("./{stem}.ts"))
        );
        self.file(&self.binding.harness, about, &siblings, &out)
    }

    /// The function that makes the conformance port of a database.
    fn service_port(&self) -> String {
        d(&ts::fn_name(&name(self.domain, "ServicePort")))
    }

    /// A line for each value the function of `a` gives.
    pub(super) fn open_values(&self, a: &ActionPlan<'_>, indent: &str) -> String {
        let more = further(
            self.domain,
            a,
            ts::local,
            |ty| format!("readonly {ty}[]"),
            "May be left out.",
        );
        values(super::super::ts::value_args(a), &more, a, indent)
    }
}

// ── Rust ─────────────────────────────────────────────────────────────────────

struct RsLiterals<'a>(&'a DomainModel);

impl Literals for RsLiterals<'_> {
    fn domain(&self) -> &DomainModel {
        self.0
    }

    fn value(&self, ty: &FieldType, text: &str) -> String {
        match ty {
            FieldType::Scalar(Scalar::Int | Scalar::Bool) => text.to_string(),
            FieldType::Scalar(Scalar::String) => format!("{}.to_string()", string_literal(text)),
            FieldType::Id(id) if self.0.id_parts(id).is_some() => {
                let parts = parts(self.0, id, text).expect("checked");
                let parts: Vec<String> = (parts.iter())
                    .map(|(f, text)| format!("{}: {}", rs::ident(&f.wire), self.value(&f.ty, text)))
                    .collect();
                format!("{} {{ {} }}", d(id), parts.join(", "))
            }
            _ => format!("{}.parse().unwrap()", string_literal(text)),
        }
    }

    fn wrapped(&self, value: String) -> String {
        format!("{}::new({value})", d(SENSITIVE))
    }

    fn nullable(&mut self, value: Option<String>, _: &str) -> String {
        value.map_or("None".to_string(), |v| format!("Some({v})"))
    }

    fn event(&self, ty: &str, fields: &[(String, String)]) -> String {
        if fields.is_empty() {
            return d(ty);
        }
        let fields: Vec<String> = (fields.iter())
            .map(|(n, v)| format!("{}: {v}", rs::ident(n)))
            .collect();
        format!("{} {{ {} }}", d(ty), fields.join(", "))
    }
}

/// The columns of `s`, without the marks of the generated names.
fn width(s: &str) -> usize {
    s.replace([super::OPEN, super::CLOSE], "").chars().count()
}

/// `value` at the indent `tab`, a struct literal with a field a line where rustfmt breaks it. The
/// texts of the traces hold no space.
fn rs_laid_out(value: &str, tab: &str) -> String {
    let literal = (value.strip_suffix(" }")).and_then(|v| v.split_once(" { "));
    let Some((ty, fields)) = literal else {
        return value.to_string();
    };
    if width(fields) <= 18 {
        return value.to_string();
    }
    let (mut depth, mut out) = (0, vec![String::new()]);
    for part in fields.split(", ") {
        let last = out.last_mut().expect("starts with one");
        if !last.is_empty() {
            last.push_str(", ");
        }
        last.push_str(part);
        depth += part.matches(" { ").count();
        depth -= part.matches(" }").count();
        if depth == 0 {
            out.push(String::new());
        }
    }
    let fields: String = (out.iter().filter(|f| !f.is_empty()))
        .map(|f| {
            let (name, value) = f.split_once(": ").unwrap_or(("", f));
            format!(
                "{tab}    {name}: {},\n",
                rs_laid_out(value, &format!("{tab}    "))
            )
        })
        .collect();
    format!("{ty} {{\n{fields}{tab}}}")
}

/// `<to><call>(<args>)<wait>.unwrap();`, broken where rustfmt breaks it.
fn rs_call(tab: &str, to: &str, call: &str, args: &[String], wait: &str) -> String {
    let on_line = format!("{call}({}){wait}.unwrap();", args.join(", "));
    let short = width(&args.join(", ")) <= 60 && args.iter().all(|a| !a.contains(" { "));
    // A chain of two calls is broken from 60 columns on.
    let chained = !wait.is_empty() && width(&on_line) > 61;
    if short && !chained && width(&format!("{tab}{to}{on_line}")) <= 100 {
        return format!("{tab}{to}{on_line}\n");
    }
    if short && !chained && !to.is_empty() && width(&format!("{tab}    {on_line}")) <= 100 {
        return format!("{tab}{}\n{tab}    {on_line}\n", to.trim_end());
    }
    let head = format!("{tab}{to}{call}({})", args.join(", "));
    if short && (to.is_empty() || !wait.is_empty()) && width(&head) <= 100 {
        let wait = match wait {
            "" => String::new(),
            wait => format!("{tab}    {wait}\n"),
        };
        return format!("{head}\n{wait}{tab}    .unwrap();\n");
    }
    let called = format!("{tab}    {call}({})", args.join(", "));
    if short && !to.is_empty() && width(&called) <= 100 {
        let wait = match wait {
            "" => String::new(),
            wait => format!("{tab}        {wait}\n"),
        };
        return format!(
            "{tab}{}\n{called}\n{wait}{tab}        .unwrap();\n",
            to.trim_end()
        );
    }
    let args: String = (args.iter())
        .map(|a| format!("{tab}    {},\n", rs_laid_out(a, &format!("{tab}    "))))
        .collect();
    let wait = if wait.is_empty() {
        String::new()
    } else {
        format!("{tab}{wait}\n")
    };
    format!("{tab}{to}{call}(\n{args}{tab})\n{wait}{tab}.unwrap();\n")
}

impl Rust<'_> {
    pub(super) fn value_test(
        &self,
        a: &ActionPlan<'_>,
        stem: &str,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        let port = self.domain.port.as_ref().expect("a skeleton is of a port");
        let m = a.method;
        let test = format!("{}_computes_its_values", snake(&m.name));
        let intro_lines = intro(a, case);
        let Some(case) = case else {
            return self.file(
                about,
                "",
                &format!(
                    "#[test]\nfn {test}() {{\n{}    {RS_UNWRITTEN}\n}}\n",
                    commented(&intro_lines, "    ")
                ),
            );
        };
        let asynchronous = self.asynchronous();
        let (tab, db, wait) = if asynchronous {
            ("        ", "&", ".await")
        } else {
            ("    ", "&mut ", "")
        };
        let mut literals = RsLiterals(self.domain);
        let (snapshot, conformance) = (d("StoreSnapshot"), d("ConformancePort"));
        let mut out = commented(&intro_lines, tab);
        out.push_str(&format!("{tab}let rows = {snapshot} {{\n"));
        let mut all = port.runs.is_empty() && port.events.is_empty();
        for (k, rows) in rows_of(port, case) {
            let e = &port.entities[k];
            if rows.is_empty() {
                all = false;
                continue;
            }
            // As rustfmt has it: one row opens on the line of the list.
            let (open, at, close) = match rows.len() {
                1 => ("", format!("{tab}    "), "]"),
                _ => ("\n", format!("{tab}        "), &*format!(",\n{tab}    ]")),
            };
            let rows: Vec<String> = (rows.iter())
                .map(|row| {
                    let columns: String = (e.columns.iter().zip(*row))
                        .map(|(f, text)| {
                            let value = if f.nullable {
                                let value = (text != "~").then(|| literals.value(&f.ty, text));
                                literals.nullable(value, &f.wire)
                            } else {
                                literals.value(&f.ty, text)
                            };
                            let value = rs_laid_out(&value, &format!("{at}    "));
                            format!("{at}    {}: {value},\n", rs::ident(&f.wire))
                        })
                        .collect();
                    let indent = if open.is_empty() { "" } else { &at };
                    format!("{indent}{} {{\n{columns}{at}}}", d(&e.ty))
                })
                .collect();
            out.push_str(&format!(
                "{tab}    {}: vec![{open}{}{close},\n",
                rs::ident(&e.field),
                rows.join(",\n")
            ));
        }
        if !all {
            out.push_str(&format!("{tab}    ..{snapshot}::default()\n"));
        }
        out.push_str(&format!(
            "{tab}}};\n{tab}{conformance}::seed({db}port, rows){wait};\n"
        ));
        let by = |m: &PortMethod| {
            let caller = contract(port, m).caller.as_ref()?;
            let cap = &self.domain.capabilities[caller.actors[0]].name;
            Some(format!("{}::from({}::issue())", d(&caller.name), d(cap)))
        };
        for call in &case.before {
            let m = method(port, &call[0]);
            let given: Vec<String> = std::iter::once(format!("{db}port"))
                .chain(by(m))
                .chain(literals.args(m, &call[1..]))
                .collect();
            let [prepare, commit] = rust_port::method_names(m);
            let of = d(&contract(port, m).name);
            let prepared = rs_call(
                tab,
                "let write = ",
                &format!("{of}::{prepare}"),
                &given,
                wait,
            );
            out.push_str(&format!(
                "{prepared}{}",
                rs_call(
                    tab,
                    "",
                    &format!("{of}::{commit}"),
                    &[format!("{db}port"), "write".to_string()],
                    wait
                )
            ));
        }
        // The database the tests may empty wraps the one of the service.
        let mut given = vec![match self.binding.stores {
            Stores::ByHand | Stores::Memory => format!("{db}port.0"),
            _ => "port.0.database()".to_string(),
        }];
        given.extend(by(m));
        for ((arg, texts), p) in
            (spelled(self.domain, m, &case.args).iter()).zip(rust_port::params(m))
        {
            if !matches!(arg, PortArg::Id(_) | PortArg::Event(_)) {
                continue;
            }
            let (n, ty) = p.split_once(": ").unwrap_or((&p, ""));
            let local = beside(n, &["port", "after"]);
            // The call takes the value: a test compares with it after.
            let copied = match arg {
                PortArg::Id(a) => rs::clone_of(self.domain, &FieldType::Id(a.ty.clone())),
                _ => ".clone()",
            };
            given.push(format!("{local}{copied}"));
            let value = rs_laid_out(&literals.arg(arg, texts), tab);
            // A struct literal names its type.
            let ty = if value.contains(".parse()") && !value.contains(" {") {
                format!(": {}", Self::typed(ty))
            } else {
                String::new()
            };
            out.push_str(&format!("{tab}let {local}{ty} = {value};\n"));
        }
        let function = format!("super::{}::{}", rs::ident(stem), rs::fn_ident(&m.name));
        let call = rs_call(tab, "", &function, &given, wait);
        out.push_str(&format!(
            "{call}{tab}let after = {conformance}::snapshot({db}port){wait};\n{}{}{tab}let _ = after;\n{tab}{RS_UNWRITTEN}\n",
            commented(&COMPARE, tab),
            self.open_values(a, tab),
        ));
        let body = if asynchronous {
            format!("#[test]\nfn {test}() {{\n    let port = test_port();\n    {conformance}::block_on(&port, async {{\n{out}    }})\n}}\n")
        } else {
            format!("#[test]\nfn {test}() {{\n    let mut port = test_port();\n{out}}}\n")
        };
        self.file(about, "use super::db::test_port;\n", &body)
    }

    /// A line for each value the function of `a` gives.
    pub(super) fn open_values(&self, a: &ActionPlan<'_>, indent: &str) -> String {
        let given = (a.method.args())
            .zip(rust_port::params(a.method))
            .filter(|(arg, _)| matches!(arg, PortArg::Input(_) | PortArg::Choice(_)))
            .map(|(_, p)| {
                let (n, ty) = p.split_once(": ").unwrap_or((&p, ""));
                let ty = Self::typed(ty).replace([super::OPEN, super::CLOSE], "");
                (n.to_string(), ty)
            });
        let more = further(
            self.domain,
            a,
            rs::ident,
            |ty| format!("Vec<{ty}>"),
            "`Vec::new()` for none.",
        );
        values(given, &more, a, indent)
    }
}

// ── Go ───────────────────────────────────────────────────────────────────────

struct GoLiterals<'a> {
    domain: &'a DomainModel,
    /// The declarations of what a pointer is taken of.
    lets: Vec<String>,
}

impl GoLiterals<'_> {
    /// The declarations since the last call of this, one a line.
    fn declared(&mut self, held: &mut usize) -> String {
        let new = self.lets[*held..].concat();
        *held = self.lets.len();
        new
    }
}

impl Literals for GoLiterals<'_> {
    fn domain(&self) -> &DomainModel {
        self.domain
    }

    fn value(&self, ty: &FieldType, text: &str) -> String {
        match ty {
            FieldType::Scalar(Scalar::Int) => format!("int64({text})"),
            FieldType::Scalar(Scalar::Bool) => text.to_string(),
            FieldType::Scalar(Scalar::String) => string_literal(text),
            FieldType::Scalar(s) => format!("{}({})", d(s.name()), string_literal(text)),
            FieldType::Enum(ty) => format!("{}({})", d(ty), string_literal(text)),
            FieldType::Id(id) => match parts(self.domain, id, text) {
                Some(parts) => {
                    let parts: Vec<String> = (parts.iter())
                        .map(|(f, text)| format!("{}: {}", f.pascal, self.value(&f.ty, text)))
                        .collect();
                    format!("{}{{{}}}", d(id), parts.join(", "))
                }
                None if self.domain.id_repr(id) == Scalar::Int => format!("{}({text})", d(id)),
                None => format!("{}({})", d(id), string_literal(text)),
            },
        }
    }

    fn wrapped(&self, value: String) -> String {
        format!("{}({value})", d(SENSITIVE_OF))
    }

    fn nullable(&mut self, value: Option<String>, name: &str) -> String {
        let Some(value) = value else {
            return "nil".to_string();
        };
        let local = format!("{}{}", go::local(name), self.lets.len() + 1);
        self.lets.push(format!("\t{local} := {value}\n"));
        format!("&{local}")
    }

    fn event(&self, ty: &str, fields: &[(String, String)]) -> String {
        let fields: Vec<String> = (fields.iter())
            .map(|(n, v)| format!("{}: {v}", type_ident(n)))
            .collect();
        format!("{}{{{}}}", d(ty), fields.join(", "))
    }
}

impl Go<'_> {
    /// The function of the action `name` in the service's package.
    pub(super) fn function(name: &str) -> String {
        if GO_DB.contains(&name) {
            format!("{name}Action")
        } else {
            name.to_string()
        }
    }

    pub(super) fn value_test(
        &self,
        a: &ActionPlan<'_>,
        case: Option<&Case>,
        about: &str,
    ) -> String {
        let port = self.domain.port.as_ref().expect("a skeleton is of a port");
        let m = a.method;
        let intro = commented(&intro(a, case), "\t");
        let mut test = format!("Test{}Values", m.name);
        while (port.methods.iter()).any(|m| Self::function(&m.name) == test) {
            test.push('_');
        }
        let head = format!("func {test}(t *testing.T) {{\n");
        let first = super::header(about);
        let Some(case) = case else {
            return self.file_with(
                &first,
                &["testing"],
                &format!("{head}{intro}\tt.Fatal({})\n}}\n", self.unwritten()),
            );
        };
        let mut literals = GoLiterals {
            domain: self.domain,
            lets: Vec::new(),
        };
        let mut held = 0;
        let mut rows = String::new();
        for (k, of) in rows_of(port, case) {
            let e = &port.entities[k];
            if of.is_empty() {
                continue;
            }
            rows.push_str(&format!(
                "\t\t{}: []{}{{\n",
                type_ident(&e.entity),
                d(&e.ty)
            ));
            for row in of {
                let columns: Vec<String> = (e.columns.iter().zip(row))
                    .map(|(f, text)| {
                        let value = if f.nullable {
                            let value = (text != "~").then(|| literals.value(&f.ty, text));
                            literals.nullable(value, &f.wire)
                        } else {
                            literals.value(&f.ty, text)
                        };
                        format!("{}: {value}", f.pascal)
                    })
                    .collect();
                rows.push_str(&format!("\t\t\t{{{}}},\n", columns.join(", ")));
            }
            rows.push_str("\t\t},\n");
        }
        let open = if rows.is_empty() { "" } else { "\n" };
        let close = if rows.is_empty() { "" } else { "\t" };
        let rows = format!("\trows := {}{{{open}{rows}{close}}}\n", d("StoreSnapshot"));
        let mut out = format!(
            "{head}\tctx := context.Background()\n\tport := NewTestPort()\n{intro}{}{rows}\tif err := port.Seed(ctx, rows); err != nil {{\n\t\tt.Fatal(err)\n\t}}\n",
            literals.declared(&mut held)
        );
        let by = |m: &PortMethod| {
            let caller = contract(port, m).caller.as_ref()?;
            let cap = &self.domain.capabilities[caller.actors[0]];
            Some(format!("{}()", d(&go_port::issue(self.domain, cap))))
        };
        for call in &case.before {
            let m = method(port, &call[0]);
            let given: String = std::iter::once("ctx".to_string())
                .chain(by(m))
                .chain(literals.args(m, &call[1..]))
                .collect::<Vec<_>>()
                .join(", ");
            let [prepare, commit] = go_port::method_names(m);
            out.push_str(&literals.declared(&mut held));
            out.push_str(&format!(
                "\tif write, err := port.{prepare}({given}); err != nil {{\n\t\tt.Fatal({what}, err)\n\t}} else if err := port.{commit}(ctx, write); err != nil {{\n\t\tt.Fatal({what}, err)\n\t}}\n",
                what = string_literal(&format!("{}:", m.name)),
            ));
        }
        let mut given = vec!["ctx".to_string(), "port.Db".to_string()];
        given.extend(by(m));
        for ((arg, texts), p) in
            (spelled(self.domain, m, &case.args).iter()).zip(go_port::params(m))
        {
            if !matches!(arg, PortArg::Id(_) | PortArg::Event(_)) {
                continue;
            }
            let pointed = (literals.lets.iter()).filter_map(|l| l.trim_start().split(' ').next());
            let own = [
                "after",
                "context",
                "ctx",
                "err",
                "port",
                "rows",
                "t",
                "testing",
                &self.binding.package,
            ];
            let own: Vec<&str> = own.into_iter().chain(pointed).collect();
            let local = beside(super::super::go::name_of(&p), &own);
            out.push_str(&format!("\t{local} := {}\n", literals.arg(arg, texts)));
            given.push(local);
        }
        let function = Self::function(&m.name);
        out.push_str(&format!(
            "\tif _, err := {function}({}); err != nil {{\n\t\tt.Fatal({}, err)\n\t}}\n\tafter, err := port.Snapshot(ctx)\n\tif err != nil {{\n\t\tt.Fatal(err)\n\t}}\n{}{}\t_ = after\n\tt.Fatal({})\n}}\n",
            given.join(", "),
            string_literal(&format!("{}:", m.name)),
            commented(&COMPARE, "\t"),
            self.open_values(a, "\t"),
            self.unwritten(),
        ));
        self.file_with(&first, &["context", "testing"], &out)
    }

    /// A line for each value the function of `a` gives.
    pub(super) fn open_values(&self, a: &ActionPlan<'_>, indent: &str) -> String {
        let cx = super::super::go::cx(self.domain).expect("a skeleton is of a service");
        let given: Vec<(String, String)> = (cx.value_params(a).iter())
            .map(|p| {
                let of = [super::super::go::name_of(p), super::super::go::type_of(p)];
                (of[0].to_string(), of[1].to_string())
            })
            .collect();
        let more = further(
            self.domain,
            a,
            type_ident,
            |ty| format!("[]{ty}"),
            "May be left out.",
        );
        values(given, &more, a, indent)
    }
}
