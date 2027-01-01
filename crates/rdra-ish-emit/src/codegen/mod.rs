//! `rdra-ish codegen`: the model as domain code an agent finishes, in TypeScript, Rust, or
//! Go. See docs/design/algebraic-codegen.md. docs/compatibility.md covers the types of
//! each (tests/codegen_contract.rs in the CLI pins them); the rest is experimental.
//!
//! [`build`] makes every choice once into a [`DomainModel`]; the printers only print it.
//! It prints the data layer and the states: variations and inline enums, an id type per
//! entity with a one-column primary key, entity and DTO records whose key columns take the
//! parent's id type, a sum per entity with a lifecycle column, and the obligations the data
//! layer's invariants put on the code.

mod actions;
pub mod adapter;
pub mod api_ir;
pub mod conformance;
mod dates;
pub mod dto;
mod go;
pub mod go_pbt;
mod go_port;
pub mod harness;
pub mod http;
mod intent;
/// The test the Go probe holds when bound to traces: `check --code=run` runs it.
pub use go_port::CONFORMANCE_TEST as GO_CONFORMANCE_TEST;
pub mod ir;
pub mod json;
mod limit;
pub mod probe;
mod progress;
mod rust;
pub mod rust_pbt;
mod rust_port;
mod service;
mod slice;
pub use service::{skeleton, unlocked};
pub use slice::JsonSlice;
mod states;
mod text_format;
mod ts;
pub mod ts_pbt;
mod ts_port;
mod validators;
pub mod verus;
mod writes;

use rdra_ish_syntax::ast::Kind;
use std::collections::{BTreeMap, BTreeSet};

use rdra_ish_core::lifecycle::{ActionOrigin, CheckRun};
use rdra_ish_core::location::LocatedSpan;
use rdra_ish_core::model::{
    ColumnType, DtoKey, DtoList, Entity, EntityKey, IdGeneration, Max, Min, ModelColumn, RefAction,
    TextFormat, ULID_LENGTH, UUID_LENGTH,
};
use rdra_ish_core::SemanticModel;

pub use states::Reached;

use ir::{
    DomainModel, EnumDecl, EnumValue, Field, FieldType, IdDecl, Issue, ListDecl, Numbering,
    Obligation, ObligationSubject, RecordDecl, RecordKind, RowDecl, Scalar, SumDecl, UseCaseDecl,
    VariantDecl, UUID_AFTER_A_NUMBER,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    TypeScript,
    Rust,
    Go,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub lang: Lang,
    /// The Go package name.
    pub package: String,
    /// The input paths as the user gave them, for the header.
    pub model_path: String,
    /// The whole-model fingerprint, when available for JSON output.
    pub model_hash: Option<String>,
    /// The roots to project into JSON after building the whole domain.
    pub slice: Option<JsonSlice>,
    /// The rdra-ish version, for the header.
    pub version: String,
    /// What `check` said of the model: the state sums refine only a model it passed.
    pub check: CheckStatus,
    /// Print the conformance port and harness, and write the traces of a BFS
    /// that stops at this many states.
    pub conformance: Option<usize>,
    /// TypeScript: brand the state types with a symbol only the module can name, so only its
    /// functions make a state (decision 9 of docs/design/code-check.md); the default of the command.
    pub seal: bool,
    /// Rust: derive serde's `Serialize` and `Deserialize` on the data types (`[code.rust]
    /// serde`): the scalars and value sets in their wire spelling, the ids, the rows, the
    /// entities with states through their rows, the records, events, and run marks.
    pub serde: bool,
    /// Rust: the contracts, `ConformancePort` and `CommitStore` are async (`[code.rust] async`).
    pub asynchronous: bool,
    /// Print the service layer (docs/design/codegen-skeletons.md): the stores, and `execute`
    /// per action, which the skeletons are written against.
    pub skeletons: bool,
    /// Rust and TypeScript: print the runner of the HTTP check (docs/design/http-check.md) into the
    /// harness, and write its cases (`http_test`).
    pub http: bool,
    /// `[code.ceilings]` of `rdra.toml`: the ceilings of the columns use cases add to.
    pub ceilings: Ceilings,
}

/// `[code.ceilings]`: the value of the ceiling constants, `default` for every column a use
/// case adds to and `"Entity.column"` for one. A value below the top of the Int range the
/// model was checked at is refused: the code would refuse calls the model runs.
#[derive(Clone, Debug, Default)]
pub struct Ceilings {
    pub default: Option<i64>,
    pub columns: std::collections::BTreeMap<String, i64>,
}

impl Ceilings {
    /// Reads `[code.ceilings]`: the key `default`, else `Entity.column`.
    pub fn of(table: &std::collections::BTreeMap<String, i64>) -> Ceilings {
        let mut out = Ceilings::default();
        for (key, value) in table {
            if key == "default" {
                out.default = Some(*value);
            } else {
                out.columns.insert(key.clone(), *value);
            }
        }
        out
    }

    /// Sets the ceilings of `domain`'s conditions; or why a value cannot be one.
    fn apply(&self, domain: &mut DomainModel) -> Result<(), CodegenError> {
        let mut used = std::collections::BTreeSet::new();
        for f in &mut domain.fns {
            for c in f.all_conditions_mut() {
                let mut label = None;
                for limit in c.expr.column_limits_mut() {
                    let Some(n) = self.columns.get(&limit.key()).copied() else {
                        continue;
                    };
                    limit.lower_to(n).map_err(CodegenError::Ceiling)?;
                    used.insert(limit.key());
                    label = Some(limit.label());
                }
                c.label = label.unwrap_or_else(|| std::mem::take(&mut c.label));
                let (ir::Expr::Ceiling { ceiling, .. }
                | ir::Expr::ValueCeiling { ceiling, .. }
                | ir::Expr::Amount {
                    ceiling: Some(ceiling),
                    ..
                }) = &mut c.expr
                else {
                    continue;
                };
                let key = ceiling.key();
                let set = self.columns.get(&key).copied().or(self.default);
                if let Some(n) = set {
                    if n < ceiling.top {
                        let at = if self.columns.contains_key(&key) {
                            format!("\"{key}\"")
                        } else {
                            "default".to_string()
                        };
                        return Err(CodegenError::Ceiling(format!(
                            "{at} = {n} is below {}, the top of the Int range the model was checked at: the code would refuse values of {key} the model runs",
                            ceiling.top
                        )));
                    }
                    used.insert(key);
                }
                ceiling.set = set;
            }
        }
        if let Some(key) = self.columns.keys().find(|k| !used.contains(*k)) {
            return Err(CodegenError::Ceiling(format!(
                "\"{key}\" names no column a generated function adds to (sets(UC, E.col == E.col + k)) or takes a number for (sets(UC, E.col == present))"
            )));
        }
        Ok(())
    }
}

/// The result of the `check` the generator ran before printing.
#[derive(Clone, Debug)]
pub enum CheckStatus {
    /// `check` reported no error, within these bounds (its `bounds:` line). The functions and
    /// the traces read the model at the bounds of `run`, and the candidate rules the states it
    /// reached.
    Passed {
        bounds: String,
        run: CheckRun,
        reached: Reached,
    },
    /// `check` reported these errors (`name: message`), and the caller asked for the code
    /// anyway: the state sums refine nothing, and each error is an unmet obligation.
    Failed { errors: Vec<String> },
}

#[derive(Debug, thiserror::Error)]
pub enum CodegenError {
    #[error("codegen: two declarations generate the type name `{name}`: {first} and {second}")]
    NameCollision {
        name: String,
        first: String,
        second: String,
    },
    #[error("codegen: no conformance harness for this model: {0}")]
    Conformance(String),
    #[error("codegen: {owner}.{column} gives the Go type `{ty}` a member `{method}`, the method that keeps a marked column's value out of its logs: rename the column")]
    LogMethod {
        owner: String,
        column: String,
        ty: String,
        method: &'static str,
    },
    #[error("[code.ceilings]: {0}")]
    Ceiling(String),
    #[error("http_test: {0}")]
    Http(String),
}

/// The code, and the traces when the options ask for the conformance harness.
pub struct Generated {
    pub code: String,
    pub traces: Option<conformance::Traces>,
    /// The domain model the code was printed from: its contracts, for the probe and the
    /// mapping of compiler errors (`check --code=build`).
    pub domain: DomainModel,
    /// The cases of the HTTP check, when the options ask for it.
    pub http: Option<http::Cases>,
}

/// The generated code for `options.lang`. `site` formats a source location as `path:line:col`.
pub fn generate(
    model: &SemanticModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<String, CodegenError> {
    generate_all(model, options, site).map(|g| g.code)
}

/// The generated code, with the conformance traces when `options.conformance` asks for them.
pub fn generate_all(
    model: &SemanticModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<Generated, CodegenError> {
    generate_with(model, options, site, None)
}

/// [`generate_all`] with the traces an earlier call with the same model and options wrote, when
/// there are some: it explores the model for none.
pub fn generate_with(
    model: &SemanticModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
    kept: Option<conformance::Traces>,
) -> Result<Generated, CodegenError> {
    let refine = match &options.check {
        CheckStatus::Passed { run, .. } => Some(run),
        CheckStatus::Failed { .. } => None,
    };
    let run = match (options.conformance, refine) {
        (Some(_), None) => {
            return Err(CodegenError::Conformance(
                "`check` rejects the model, so there are no transition functions to drive"
                    .to_string(),
            ))
        }
        (cap, run) => cap.zip(run),
    };
    let mut domain = domain_of(model, options, options.conformance.is_some(), site)?;
    if let Some(port) = &mut domain.port {
        port.asynchronous = options.lang == Lang::Rust && options.asynchronous;
    }
    let traces = run
        .map(|(cap, run)| {
            if let Some(kept) = kept {
                return Ok(kept);
            }
            let mut header = vec![format!("model: {}", options.model_path)];
            if let CheckStatus::Passed { bounds, .. } = &options.check {
                header.push(format!("bounds: {bounds}"));
            }
            conformance::traces(model, &domain, &run.bounds, cap, &header)
        })
        .transpose()?;
    let http = (traces.as_ref().filter(|_| options.http))
        .map(|traces| http_cases(model, &domain, options, &traces.text))
        .transpose()?;
    let mut code = match options.lang {
        Lang::TypeScript => ts::print(&domain, options, traces.as_ref()),
        Lang::Rust => rust::print(&domain, options, traces.as_ref()),
        Lang::Go => go::print(&domain, options, traces.as_ref()),
    };
    if let (Some(_), Some(port)) = (&http, &domain.port) {
        match options.lang {
            Lang::Rust => http::rust::add(&domain, port, &mut code)?,
            Lang::TypeScript => http::ts::add(&domain, port, &mut code)?,
            Lang::Go => http::go::add(&domain, port, &mut code)?,
        }
    }
    Ok(Generated {
        code,
        traces,
        domain,
        http,
    })
}

/// The cases of the HTTP check, or why the model has none to write.
fn http_cases(
    model: &SemanticModel,
    domain: &DomainModel,
    options: &Options,
    traces: &str,
) -> Result<http::Cases, CodegenError> {
    let cases = http::cases(
        model,
        domain,
        traces,
        &[format!("model: {}", options.model_path)],
        options.lang,
    );
    if cases.apis == 0 {
        return Err(CodegenError::Http(
            "the model has no API with a method and a path".to_string(),
        ));
    }
    if domain.errors.is_empty() || domain.port.as_ref().is_none_or(|p| p.methods.is_empty()) {
        return Err(CodegenError::Http(
            "the model has no use case with a generated function".to_string(),
        ));
    }
    Ok(cases)
}

/// snake_case of a model identifier, as the printers spell function and method names:
/// `CustomerAccount` is `customer_account`.
pub fn snake(id: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in id.chars() {
        if ch == '-' || ch == ' ' {
            out.push('_');
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() {
            if prev_lower {
                out.push('_');
            }
            out.extend(ch.to_lowercase());
            prev_lower = false;
        } else {
            out.push(ch);
            prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

/// The names of a port method's two calls in `lang`, `[prepare, commit]`: Rust
/// `prepare_pay`, Go `PreparePay`, TypeScript `preparePay`.
pub fn method_names(lang: Lang, method: &ir::PortMethod) -> [String; 2] {
    match lang {
        Lang::Rust => rust_port::method_names(method),
        Lang::Go => go_port::method_names(method),
        Lang::TypeScript => ts_port::method_names(method),
    }
}

/// The line of Rust that declares the module of the file `stem`.
pub fn rust_module(stem: &str) -> String {
    format!("pub mod {};", rust::ident(stem))
}

/// The name of an entry point's method in `lang` (#335), by the entry's PascalCase name:
/// Rust `run_create_charge`, Go `RunCreateCharge`, TypeScript `runCreateCharge`.
pub fn entry_name(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Rust => rust_port::entry_name(name),
        Lang::Go => go_port::entry_name(name),
        Lang::TypeScript => ts_port::entry_name(name),
    }
}

/// The name of a transition function or a dispatcher in `lang`, by its PascalCase name in the
/// IR: Rust `run_pay`, Go `RunPay`, TypeScript `runPay`.
pub fn function_name(lang: Lang, pascal: &str) -> String {
    match lang {
        Lang::Rust => rust::fn_ident(pascal),
        Lang::Go => pascal.to_string(),
        Lang::TypeScript => ts::fn_name(pascal),
    }
}

/// What the probe binds (`[code.<lang>]` in rdra.toml): the service type, the path of the
/// generated module, and for the conformance test, the expression that makes a fresh service
/// and the traces' path from the build directory.
#[derive(Clone, Debug, Default)]
pub struct ProbeBinding {
    pub service: String,
    pub module: String,
    pub conformance: Option<(String, String)>,
    /// Go: the name in the domain package's `package` clause (`[code.go] package`), which the
    /// probe names it by; `None` names it by the last element of `module`.
    pub package: Option<String>,
    /// The expression that makes the test database of the skeletons, whose stores the
    /// conformance test then tries each by itself.
    pub stores: Option<String>,
    /// The generated reads, which the test then calls each: the module they are in, as the probe
    /// names it, and what they are over.
    pub reads: Option<(String, skeleton::Stores)>,
    /// What the HTTP check of the conformance test names.
    pub http: Option<HttpBinding>,
}

/// The names of the HTTP check in the probe.
#[derive(Clone, Debug)]
pub struct HttpBinding {
    /// The file that sends the requests, from the probe's directory: in TypeScript its specifier.
    /// Empty in Go, whose probe is of one package with it.
    pub file: String,
    /// The cases, from the build directory; in Go from the probe's.
    pub cases: String,
    /// The module of the DTOs, in Go its import path; empty in TypeScript, whose probe names none.
    pub dto: String,
    /// The database of the service `port` holds; in TypeScript a new one, for a port of its own, and
    /// in Go the port that holds it.
    pub database: String,
    /// Whether the file says of which APIs it asks for the pages of a list (`sends_pages`): one
    /// written before that was there does not.
    pub pages: bool,
}

/// The probe of `domain` in `lang`: one line per contract stating the service implements it,
/// and the conformance test when the binding has one. `None` for a model with no contracts.
pub fn probe_for(lang: Lang, domain: &DomainModel, binding: &ProbeBinding) -> Option<probe::Probe> {
    match lang {
        Lang::Rust => rust_port::probe(domain, binding),
        Lang::TypeScript => ts_port::probe(domain, binding),
        Lang::Go => go_port::probe(domain, binding),
    }
}

/// The contract as JSON (`codegen --format json`): the same choices the printers print, with
/// model locations. `options.lang` does not change it.
pub fn generate_json(
    model: &SemanticModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<String, CodegenError> {
    let domain = domain_of(model, options, false, site)?;
    Ok(json::print(model, &domain, options, site))
}

/// `codegen --replay`: the case `text` (the traces format) followed through the model's step
/// relation ([`conformance::replay`]). It builds the domain and its port, and writes no traces.
pub fn replay_case(
    model: &SemanticModel,
    options: &Options,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
    text: &str,
) -> Result<conformance::replay::Replayed, CodegenError> {
    if matches!(options.check, CheckStatus::Failed { .. }) {
        return Err(CodegenError::Conformance(
            "`check` rejects the model, so there are no transition functions to replay".to_string(),
        ));
    }
    let domain = domain_of(model, options, true, site)?;
    conformance::replay::replay(model, &domain, text).map_err(CodegenError::Conformance)
}

/// The domain model the options ask for: refined when `check` passed, with an unmet
/// obligation per error when it did not.
fn domain_of(
    model: &SemanticModel,
    options: &Options,
    port: bool,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<DomainModel, CodegenError> {
    let refine = match &options.check {
        CheckStatus::Passed { run, reached, .. } => Some((run, reached)),
        CheckStatus::Failed { .. } => None,
    };
    let mut domain = build_for(model, refine, port, Some(options.lang), site)?;
    options.ceilings.apply(&mut domain)?;
    if let CheckStatus::Failed { errors } = &options.check {
        for error in errors {
            let name = error.split_once(':').map_or(error.as_str(), |(n, _)| n);
            domain.obligations.push(Obligation {
                name: format!("NotMet_{}", name.trim()),
                subject: ObligationSubject::of("not-met"),
                checked: false,
                text: format!("NOT MET by the model, which `check` rejects: {error}"),
                site: None,
            });
        }
        unique_names(&mut domain.obligations);
    }
    Ok(domain)
}

/// The header every language prints as comment lines. Compatibility covers the types
/// of a model `check` passes, so only that output says so.
fn header_lines(options: &Options) -> Vec<String> {
    let covered = matches!(options.check, CheckStatus::Passed { .. });
    let mut lines = if covered {
        let (results, signatures) = match options.lang {
            Lang::TypeScript => (
                "`Result`, `InvalidValue`, `InvalidRow`, the",
                "and the signatures of their companions and `parse<Entity>Row` (docs/compatibility.md).",
            ),
            Lang::Rust | Lang::Go => (
                "`InvalidValue`, `InvalidRow`, the",
                "and the signatures of their functions and methods (docs/compatibility.md).",
            ),
        };
        vec![
            format!(
                "Generated by rdra-ish {} codegen from {}.",
                options.version, options.model_path
            ),
            format!("rdra-ish's compatibility contract covers {results}"),
            "scalars, ids, value sets, state types, `<Entity>Kind` and `<Entity>Row` types below,"
                .to_string(),
            signatures.to_string(),
            "The rest is experimental: a later release may generate different names or shapes"
                .to_string(),
            "from the same model.".to_string(),
        ]
    } else {
        vec![
            format!(
                "Generated by rdra-ish {} codegen (experimental) from {}.",
                options.version, options.model_path
            ),
            "Code generation is outside rdra-ish's compatibility contract: a later release may"
                .to_string(),
            "generate different names or shapes from the same model. Generate again after an"
                .to_string(),
            "upgrade and compare.".to_string(),
        ]
    };
    lines.extend([
        String::new(),
        "The types below are the model's data layer and its states. The code that finishes"
            .to_string(),
        "this output must keep every obligation listed: `check` and `verify` assume them."
            .to_string(),
        String::new(),
    ]);
    match &options.check {
        CheckStatus::Passed { bounds, .. } => {
            lines.push(
                "`check` passed. A state type narrows a column only where a rule says so, and"
                    .to_string(),
            );
            lines.push(format!(
                "`check` verified those rules within these bounds: {bounds}."
            ));
            lines.push("Run `rdra-ish verify` to check them at larger bounds.".to_string());
        }
        CheckStatus::Failed { .. } => {
            lines.push(
                "`check` FAILED on this model, and the output was asked for anyway: the state"
                    .to_string(),
            );
            lines.push("types narrow no column, and the obligations list each error.".to_string());
        }
    }
    lines
}

/// The obligations as comment lines, each wrapped under its id.
fn obligation_lines(domain: &DomainModel) -> Vec<String> {
    let mut lines = obligations_only(domain);
    if !domain.candidates.is_empty() {
        lines.push(String::new());
        lines.push(
            "Candidate rules: every reachable row of the state agrees, and no rule says so. A rule"
                .to_string(),
        );
        lines.push(
            "the business holds narrows the state type; one that is an accident of the model is a gap:"
                .to_string(),
        );
        for c in &domain.candidates {
            lines.push(format!("- {c}"));
        }
    }
    if !domain.skipped.is_empty() {
        lines.push(String::new());
        lines.push(
            "Use cases with no function (the code that finishes this output writes them):"
                .to_string(),
        );
        for s in &domain.skipped {
            lines.push(format!("- {}: {}", s.action, s.reason));
        }
    }
    if let Some(why) = &domain.no_port {
        lines.push(String::new());
        lines.push(format!("No contracts: {why}."));
        lines.push(
            "The functions, rule checks and dispatchers are below; there is no contract, entry"
                .to_string(),
        );
        lines.push(
            "point, caller or conformance port, and --conformance fails on this model.".to_string(),
        );
    }
    lines
}

/// What the conformance harness checks, as comment lines; none without the harness.
fn conformance_lines(
    domain: &DomainModel,
    traces: Option<&conformance::Traces>,
    conform: &str,
    port: &str,
) -> Vec<String> {
    let (Some(decl), Some(t)) = (domain.harness(), traces) else {
        return Vec::new();
    };
    let mut lines = vec![
        String::new(),
        format!("Conformance: the service that finishes this output implements {port}: it seeds"),
        "an empty store, reads the store back, and runs each use case by the ids of its rows in"
        .to_string(),
        "two calls, a prepare that reads and a commit that writes in one transaction. It must pass"
        .to_string(),
        format!("{conform} with the traces written with this file."),
        format!(
            "The traces run the {} patterns of the printed use cases at `check`'s bounds{}{} (a call,",
            t.patterns,
            if t.int_max < t.checked_int_max {
                format!(", but Int 0..{} alone", t.int_max)
            } else {
                String::new()
            },
            t.more_rows
        ),
        format!(
            "the values it reads and writes, and what it leaves) and try the {} the model refuses,",
            t.refused_patterns
        ),
        format!(
            "in {} traces of {} calls and {} refused ones, through {} states,",
            t.traces, t.calls, t.refusals, t.states
        ),
        format!(
            "and {} commits after another call changed a row they write.",
            t.interleavings
        ),
    ];
    if !t.complete {
        lines.push(
            "BFS stopped at its state cap on the cone of these use cases: their patterns past it"
                .to_string(),
        );
        lines.push(format!(
            "are not in the traces, and none is tried as refused: {}.",
            t.capped.join(", ")
        ));
    }
    if !t.left_out.is_empty() {
        lines.push(format!(
            "Left out, a use case with no function or a tick: {}.",
            t.left_out.join(", ")
        ));
    }
    if !t.unfit.is_empty() {
        lines.push("Left out, moves whose dates the lengths of time do not give, since the marks of the clock".to_string());
        lines.push(format!(
            "keep only the order of the lengths, or where two `.when` lines hold: {}.",
            t.unfit.join(", ")
        ));
    }
    if !decl.unchecked.is_empty() {
        lines.push("The harness does not compare:".to_string());
        for u in &decl.unchecked {
            lines.push(format!("- {u}"));
        }
    }
    lines
}

fn obligations_only(domain: &DomainModel) -> Vec<String> {
    if domain.obligations.is_empty() {
        return vec!["Obligations: none.".to_string()];
    }
    let mut lines = vec![
        "Obligations, each by a name that stays when the model changes elsewhere (`check` and"
            .to_string(),
        "`verify` report the ones marked [checked] by the same name):".to_string(),
    ];
    for o in &domain.obligations {
        let checked = if o.checked { " [checked]" } else { "" };
        lines.push(format!("{}{checked}: {}", o.name, o.text));
        if let Some(site) = &o.site {
            lines.push(format!("    at {site}"));
        }
    }
    lines
}

/// Builds the domain model of the data layer. `refine` is the `check` run the model
/// passed, explored here again: with it the state types narrow by the rules; with `None` they
/// narrow nothing.
pub fn build(
    model: &SemanticModel,
    refine: Option<&CheckRun>,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<DomainModel, CodegenError> {
    build_with(model, refine, false, site)
}

/// [`build`], with the conformance port when `port` asks for it.
pub fn build_with(
    model: &SemanticModel,
    refine: Option<&CheckRun>,
    port: bool,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<DomainModel, CodegenError> {
    let reached = refine.map(|run| Reached::of(&run.derive(model)));
    build_for(model, refine.zip(reached.as_ref()), port, None, site)
}

/// The names a language's printer writes unqualified beside the generated types, so a
/// model type of that name is a collision ([`build_for`]).
pub fn reserved_names(lang: Lang) -> &'static [&'static str] {
    match lang {
        // From `Symbol` on, the globals the printers write, which a type of the module would hide,
        // and `E`, their type parameter for the store's error.
        Lang::TypeScript => &[
            "Result",
            "assertNever",
            "Symbol",
            "Boolean",
            "Map",
            "Object",
            "Promise",
            "Readonly",
            "Record",
            "Set",
            "E",
        ],
        // The sentinels errors.Is matches each case of a `<UseCase>Error` with.
        Lang::Go => &[
            "ErrNotEnabled",
            "ErrNotFound",
            "ErrRejected",
            "ErrInvalidArgument",
            "ErrStoreFailed",
        ],
        // The type parameter for the store's error.
        Lang::Rust => &["E"],
    }
}

/// A name a language's printer derives from a model name (Go `<Entity>Visitor`), which a model
/// type of the same name would break: [`build_for`] claims it after every name of the IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedName {
    /// What the printer looks it up by, with [`DomainModel::derived`]: `<lang>:<what>:<from>`,
    /// such as `go:visitor:Order`.
    pub key: String,
    /// The name the printer would like: the claimed name is this, or this with `_` appended
    /// when a model type has it already.
    pub name: String,
    /// What it is, for a collision's message.
    pub by: String,
}

/// The names `lang`'s printer derives from the IR's names, beyond the IR's own fields.
/// Each language's pull request fills in its arm.
pub fn derived_names(lang: Lang, domain: &DomainModel) -> Vec<DerivedName> {
    let mut names = lang_derived_names(lang, domain);
    // The commit part's types and helper, in every language.
    names.extend(writes::derived_names());
    names.extend(service::derived_names(domain));
    if lang == Lang::Rust {
        names.extend(service::check_names(domain));
    }
    names
}

fn lang_derived_names(lang: Lang, domain: &DomainModel) -> Vec<DerivedName> {
    match lang {
        // Every name the Rust output declares in the module scope is a field of the IR. A type
        // parameter hides a type of the model.
        Lang::Rust => {
            let of = |(key, name, of): (&str, &str, &str)| DerivedName {
                key: key.to_string(),
                name: name.to_string(),
                by: format!("the type parameter for the {of}"),
            };
            let params = [
                (rust_port::PORT_PARAM, "P", "port"),
                (rust_port::SERVICE_PARAM, "T", "service"),
                (service::RUST_DB, "D", "database"),
            ];
            params.map(of).into()
        }
        Lang::Go => go::derived_names(domain),
        // The boundary parser of each row type, `parse<Row>`, claimed in PascalCase as the
        // functions are (the printer writes it in camelCase).
        Lang::TypeScript => {
            let rows = domain
                .records
                .iter()
                .map(|r| r.stored().0.as_str())
                .chain(domain.sums.iter().map(|s| s.row.as_str()));
            let parsers = rows.map(|row| DerivedName {
                key: format!("ts:parse:{row}"),
                name: format!("Parse{row}"),
                by: format!("the parser of {row}"),
            });
            // A type parameter hides a type of the model in the functions that have it.
            let refusal = DerivedName {
                key: service::TS_REFUSAL.to_string(),
                name: "F".to_string(),
                by: "the type parameter for what an `allow` refuses with".to_string(),
            };
            parsers.chain([refusal]).collect()
        }
    }
}

/// [`build_with`] for the printer of `lang`: the names it writes unqualified
/// ([`reserved_names`]) are claimed first, and the names it derives ([`derived_names`]) last,
/// each as it is or with `_` appended, into [`DomainModel::derived`].
pub fn build_for(
    model: &SemanticModel,
    refine: Option<(&CheckRun, &Reached)>,
    port: bool,
    lang: Option<Lang>,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<DomainModel, CodegenError> {
    let mut names = Names::default();
    for name in lang.map_or(&[][..], reserved_names) {
        names.claim(
            name.to_string(),
            "a name the printer of this language writes".to_string(),
        )?;
    }
    let mut columns = (model.entities.values().flat_map(|e| &e.columns))
        .chain(model.dtos.values().flat_map(|d| &d.fields));
    if columns.any(|c| c.sensitivity.is_some()) {
        let by = "the type of a @personal or @secret column";
        names.claim(ir::SENSITIVE.to_string(), by.to_string())?;
        if lang == Some(Lang::Go) {
            names.claim(ir::SENSITIVE_OF.to_string(), by.to_string())?;
        }
    }
    let mut domain = DomainModel::default();
    // The prelude's names, and `Self`, which no language takes as a type name.
    for scalar in Scalar::PRELUDE {
        names.claim(scalar.name().to_string(), "the prelude".to_string())?;
    }
    // Names a language reserves where the printers write them unqualified.
    for reserved in [
        "Self",
        "Some",
        "None",
        "Ok",
        "Err",
        "Refused",
        ir::INVALID_ROW,
        "InvalidValue",
    ]
    .into_iter()
    .chain(ir::ERROR_CASES)
    {
        names.claim(reserved.to_string(), "a reserved word".to_string())?;
    }

    for (_, variation) in &model.variations {
        let name = names.claim(
            type_ident(&variation.id),
            format!("variation {}", variation.id),
        )?;
        domain.enums.push(EnumDecl {
            name,
            doc: doc_of(&variation.label, variation.description.as_deref()),
            values: distinct(
                variation
                    .values
                    .iter()
                    .map(|v| enum_value(&v.value, v.label.clone()))
                    .collect(),
                |v| &mut v.ident,
            ),
        });
    }

    // Ids first, so a key column can name its parent's id whatever the entity order.
    let mut id_of: BTreeMap<EntityKey, String> = BTreeMap::new();
    for (key, entity) in &model.entities {
        let [pk] = entity.primary_key.as_slice() else {
            continue;
        };
        let Some(column) = entity.columns.iter().find(|c| c.name == *pk) else {
            continue;
        };
        let Some(repr) = scalar_of(&column.col_type) else {
            continue;
        };
        let name = names.claim(
            format!("{}Id", type_ident(&entity.id)),
            format!("the id of entity {}", entity.id),
        )?;
        id_of.insert(key, name.clone());
        domain.ids.push(IdDecl {
            name,
            entity: entity.id.clone(),
            alias: None,
            repr,
            column: Some(pk.clone()),
            numbering: numbering(column),
            parts: Vec::new(),
        });
    }
    share_primary_keys(model, &id_of, &mut domain.ids);

    // Each state type waits for its discriminant's name: (type name, entity, the rest).
    let mut sums = Vec::new();
    for (key, entity) in &model.entities {
        let name = names.claim(type_ident(&entity.id), format!("entity {}", entity.id))?;
        let mut fields = Vec::new();
        for column in &entity.columns {
            let ty = column_type(model, key, entity, column, &id_of, &mut names, &mut domain)?;
            fields.push(field(column, ty));
        }
        let fields = distinct(fields, |f| &mut f.pascal);
        let doc = doc_of(&entity.label, entity.description.as_deref());
        match states::tag_column(model, key, entity) {
            Some((tag, values)) => {
                let refinements = if refine.is_some() {
                    states::refinements(model, key, entity, tag, values)
                } else {
                    states::Refinements::new()
                };
                let sum = sum_decl(
                    name.clone(),
                    entity,
                    doc,
                    fields,
                    (tag, values),
                    &refinements,
                    &mut names,
                    site,
                )?;
                sums.push((name, &entity.id, sum));
            }
            None => {
                let row = if fields.iter().any(|f| f.mark.is_some()) {
                    Some(RowDecl {
                        name: names.claim(
                            format!("{name}Row"),
                            format!("the row type of {}", entity.id),
                        )?,
                        fields: fields.clone(),
                    })
                } else {
                    None
                };
                domain.records.push(RecordDecl {
                    name,
                    id: entity.id.clone(),
                    kind: RecordKind::Entity,
                    doc,
                    fields: fields.into_iter().map(Field::domain).collect(),
                    lists: Vec::new(),
                    row,
                });
            }
        }
    }

    for (_, dto) in &model.dtos {
        let name = names.claim(type_ident(&dto.id), format!("dto {}", dto.id))?;
        let mut fields = Vec::new();
        for column in &dto.fields {
            let ty = match &column.col_type {
                ColumnType::Enum(values) => {
                    inline_enum_type(&mut names, &mut domain, &name, &dto.id, column, values)?
                }
                other => value_type(model, other),
            };
            fields.push(field(column, ty));
        }
        let lists = (dto.lists.iter()).map(|list| list_decl(model, list));
        let (fields, lists) = distinct_members(fields, lists.collect());
        domain.records.push(RecordDecl {
            name,
            id: dto.id.clone(),
            kind: RecordKind::Dto,
            doc: doc_of(&dto.label, dto.description.as_deref()),
            fields,
            lists,
            row: None,
        });
    }

    // The discriminant types, once every type of the data layer has its name: the one name
    // a column's enum or a state may already have is `<Entity>Kind`.
    for (name, entity, sum) in sums {
        let kind = claim_first(
            &mut names,
            [format!("{name}Kind"), format!("{name}StateKind")],
            format!("the kind of {entity}"),
        )?;
        domain.sums.push(sum(kind));
    }

    // The ids of keys over several columns, whose parts are columns of the row type. An
    // `<Entity>Id` the model declares itself keeps its name.
    for (_, entity) in &model.entities {
        if entity.primary_key.len() < 2 {
            continue;
        }
        let sum = domain.sums.iter().find(|s| s.entity == entity.id);
        // A state type holds its state column in its type, so no id could read it there.
        if sum.is_some_and(|s| entity.primary_key.contains(&s.tag.wire)) {
            continue;
        }
        let fields = sum.map(|s| &s.row_fields).or_else(|| {
            domain
                .records
                .iter()
                .find(|r| r.id == entity.id && r.kind == RecordKind::Entity)
                .map(|r| &r.fields)
        });
        let Some(parts) = entity
            .primary_key
            .iter()
            .map(|c| fields?.iter().find(|f| f.wire == *c).cloned())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let base = type_ident(&entity.id);
        let name = claim_first(
            &mut names,
            [format!("{base}Id"), format!("{base}Key")],
            format!("the id of entity {}", entity.id),
        )?;
        domain.ids.push(IdDecl {
            name,
            entity: entity.id.clone(),
            alias: None,
            repr: Scalar::String,
            column: None,
            numbering: None,
            parts,
        });
    }

    if lang == Some(Lang::Go) {
        go::check_log_methods(&domain)?;
    }

    domain.obligations = obligations(model, site);
    domain.usecases = usecases(model, site);

    // Transition functions and rule checks rest on the verified system: only a model `check`
    // passed gets them.
    if let Some((run, reached)) = refine {
        let built =
            rdra_ish_core::lifecycle::TransitionSystem::build_for_code(model, run.bounds.clone());
        actions::add_functions(model, &built.ts, &mut domain, &mut names, lang, site)?;
        validators::add_validators(&built.ts, &mut domain, &mut names, site)?;
        domain.candidates = states::candidates(&domain.sums, reached);
        // The port's contracts are printed with or without the harness, so the probe has
        // them; a model the harness cannot name the rows of has none, and is an error only
        // when the harness is asked for.
        let mut trial = names.clone();
        match conformance::port(model, &built.ts, &domain, &mut trial) {
            Ok(mut decl) => {
                if port {
                    conformance::names_every_row(&domain, &decl)?;
                }
                names = trial;
                decl.harness = port;
                domain.port = Some(decl);
                conformance::add_entries(&built.ts, &mut domain, &mut names)?;
                conformance::add_callers(model, &mut domain, &mut names)?;
                conformance::claim_unimplemented(&domain, &mut names)?;
            }
            Err(e) if port => return Err(e),
            Err(CodegenError::Conformance(why)) => domain.no_port = Some(why),
            Err(e) => domain.no_port = Some(e.to_string()),
        }
        for uc in &mut domain.usecases {
            uc.actions = built
                .ts
                .actions()
                .iter()
                .filter(|a| {
                    matches!(&a.origin, ActionOrigin::UseCase { uc: k, .. }
                        if model.use_cases[*k].id == uc.id)
                })
                .map(|a| a.name.clone())
                .collect();
            uc.error = domain
                .errors
                .iter()
                .find(|e| e.usecase == uc.id)
                .map(|e| e.name.clone());
        }
        let progress = progress::obligations(model, &domain.usecases, site);
        domain.obligations.extend(progress);
    }
    unique_names(&mut domain.obligations);

    // Go declares `<Enum>Values` and one `<Enum><Value>` constant per value in the package
    // scope the types share, so those names are claimed too.
    for decl in &domain.enums {
        names.claim(
            format!("{}Values", decl.name),
            format!("the values of {}", decl.name),
        )?;
        names.claim(
            format!("Parse{}", decl.name),
            format!("the parser of {}", decl.name),
        )?;
        for value in &decl.values {
            names.claim(
                format!("{}{}", decl.name, value.ident),
                format!("the value {} of {}", value.wire, decl.name),
            )?;
        }
    }
    if let Some(lang) = lang {
        let derived = derived_names(lang, &domain);
        claim_derived(&mut names, &mut domain, derived)?;
    }
    Ok(domain)
}

/// Claims each derived name as it is, or with `_` appended when a model type has it, into
/// `domain.derived`; a collision of both spellings is an error naming both claimants.
fn claim_derived(
    names: &mut Names,
    domain: &mut DomainModel,
    derived: Vec<DerivedName>,
) -> Result<(), CodegenError> {
    for d in derived {
        let name = claim_first(names, [d.name.clone(), format!("{}_", d.name)], d.by)?;
        domain.derived.insert(d.key, name);
    }
    Ok(())
}

/// The sum of an entity with a lifecycle column: one variant per value of its tag, each
/// with the columns the refinements narrow. It is complete once its discriminant type has
/// a name, which is claimed after every type of the data layer.
#[allow(clippy::too_many_arguments)]
fn sum_decl(
    name: String,
    entity: &Entity,
    doc: Vec<String>,
    fields: Vec<Field>,
    (tag, values): (&str, &[String]),
    refinements: &states::Refinements,
    names: &mut Names,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Result<impl FnOnce(String) -> SumDecl, CodegenError> {
    let row_fields = fields.clone();
    let row = names.claim(
        format!("{name}Row"),
        format!("the row type of {}", entity.id),
    )?;
    let (tag_field, rest): (Vec<Field>, Vec<Field>) =
        (fields.into_iter().map(Field::domain)).partition(|f| f.wire == tag);
    let tag_field = tag_field
        .into_iter()
        .next()
        .expect("the tag column is a column of the entity");
    let mut variants = Vec::new();
    let values = values.iter().map(|v| enum_value(v, None)).collect();
    for value in distinct(values, |v| &mut v.ident) {
        let variant_name = names.claim(
            format!("{name}{}", value.ident),
            format!("the state {} of {}.{tag}", value.wire, entity.id),
        )?;
        let mut fields = Vec::new();
        let mut always_null = Vec::new();
        for field in &rest {
            let refinement = refinements.get(&(value.wire.clone(), field.wire.clone()));
            let mut field = field.clone();
            if field.wire == "kind" {
                // `kind` is the discriminant of a state type; the column keeps its name in the row.
                field.name = "kind_".to_string();
            }
            let at = refinement
                .and_then(|r| r.site.as_ref())
                .and_then(site)
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            match refinement.map(|r| r.refined) {
                Some(states::Refined::Present) => {
                    field.nullable = false;
                    field
                        .doc
                        .push(format!("Present in this state by a rule{at}."));
                    fields.push(field);
                }
                Some(states::Refined::Null) => {
                    field.doc.push(format!("Null in this state by a rule{at}."));
                    always_null.push(field);
                }
                None => fields.push(field),
            }
        }
        variants.push(VariantDecl {
            name: variant_name,
            doc: vec![format!(
                "{} in the state `{}` of {tag}.",
                entity.id, value.wire
            )],
            value,
            fields,
            always_null,
        });
    }
    let entity = entity.id.clone();
    Ok(move |kind| SumDecl {
        name,
        entity,
        doc,
        tag: tag_field,
        variants,
        row,
        row_fields,
        kind,
    })
}

fn column_type(
    model: &SemanticModel,
    key: EntityKey,
    entity: &Entity,
    column: &ModelColumn,
    id_of: &BTreeMap<EntityKey, String>,
    names: &mut Names,
    domain: &mut DomainModel,
) -> Result<FieldType, CodegenError> {
    if let Some(id) = key_column_id(model, key, &column.name, id_of, &mut BTreeSet::new()) {
        return Ok(FieldType::Id(id));
    }
    Ok(match &column.col_type {
        ColumnType::Enum(values) => inline_enum_type(
            names,
            domain,
            &type_ident(&entity.id),
            &entity.id,
            column,
            values,
        )?,
        other => value_type(model, other),
    })
}

/// A foreign key that is the whole primary key at both ends unifies their id types.
/// Link roots, not individual ids, so chains and cycles never produce circular aliases.
/// Keep the names distinct: the port and replay use them to identify the entity.
fn share_primary_keys(
    model: &SemanticModel,
    id_of: &BTreeMap<EntityKey, String>,
    ids: &mut [IdDecl],
) {
    fn root<'a>(links: &BTreeMap<&'a str, &'a str>, mut id: &'a str) -> &'a str {
        while let Some(parent) = links.get(id) {
            id = parent;
        }
        id
    }
    let mut links = BTreeMap::new();
    for (_, fk) in model.foreign_keys() {
        let [(child, parent)] = fk.columns.as_slice() else {
            continue;
        };
        if model.entities[fk.child].primary_key.as_slice() != [child.as_str()]
            || model.entities[fk.parent].primary_key.as_slice() != [parent.as_str()]
        {
            continue;
        }
        if let (Some(c), Some(p)) = (id_of.get(&fk.child), id_of.get(&fk.parent)) {
            let (c, p) = (root(&links, c), root(&links, p));
            if c != p {
                links.insert(c, p);
            }
        }
    }
    for id in ids {
        if let Some(parent) = links.get(id.name.as_str()) {
            id.alias = Some(root(&links, parent).to_string());
        }
    }
}

/// The id type a key column holds: its entity's own (possibly an alias) when it is the
/// whole primary key; the parent's when it names that key; or, in a composite key to a
/// primary key, the one the parent's column holds. `None` for a `.references` to another
/// unique column, and where the parent's column holds a plain value.
fn key_column_id(
    model: &SemanticModel,
    entity: EntityKey,
    column: &str,
    id_of: &BTreeMap<EntityKey, String>,
    seen: &mut BTreeSet<(EntityKey, String)>,
) -> Option<String> {
    if !seen.insert((entity, column.to_string())) {
        return None;
    }
    if model.entities[entity].primary_key.as_slice() == [column] {
        return id_of.get(&entity).cloned();
    }
    let mut keys: Vec<_> = model
        .foreign_keys()
        .filter(|(_, fk)| fk.child == entity)
        .filter_map(|(_, fk)| {
            let (_, held) = fk.columns.iter().find(|(child, _)| child == column)?;
            let named = &model.entities[fk.parent].primary_key;
            let whole = named.len() == fk.columns.len()
                && fk.columns.iter().all(|(_, p)| named.contains(p));
            whole.then_some((fk, held))
        })
        .collect();
    // A key of its own says more of the column than a part of another.
    keys.sort_by_key(|(fk, _)| fk.columns.len());
    keys.into_iter()
        .find_map(|(fk, held)| key_column_id(model, fk.parent, held, id_of, seen))
}

fn value_type(model: &SemanticModel, col_type: &ColumnType) -> FieldType {
    match col_type {
        ColumnType::Variation(v) => FieldType::Enum(type_ident(&model.variations[*v].id)),
        other => FieldType::Scalar(scalar_of(other).unwrap_or(Scalar::String)),
    }
}

/// How a store numbers new rows by the key `column`, within its range or length.
fn numbering(column: &ModelColumn) -> Option<Numbering> {
    let spelled = |issue, width, suffix| Numbering {
        first: 1,
        width,
        suffix,
        issue,
    };
    let made = match column.generated {
        Some(IdGeneration::Uuid) => Some(TextFormat::Uuid),
        Some(IdGeneration::Ulid) => Some(TextFormat::Ulid),
        _ => column.format,
    };
    match column.col_type {
        ColumnType::Int => Some(Numbering {
            first: column.range.clone().unwrap_or_default().first_positive()?,
            width: 1,
            suffix: "",
            issue: Issue::Number,
        }),
        ColumnType::String if made.is_some() => match made? {
            TextFormat::Uuid | TextFormat::Guid => {
                Some(spelled(Issue::Uuid, 8, UUID_AFTER_A_NUMBER))
            }
            TextFormat::Ulid => Some(spelled(Issue::Ulid, ULID_LENGTH, "")),
            // No number is an email address, and none is the base64 of anything a row is known by.
            TextFormat::Email | TextFormat::Base64 => None,
        },
        ColumnType::String => {
            let width = column.detail.min_length.unwrap_or(1) as usize;
            // The database reads up to 18 digits back as a number.
            (width <= 18 || column.detail.takes_characters(UUID_LENGTH)).then_some(spelled(
                Issue::Number,
                width,
                "",
            ))
        }
        _ => None,
    }
}

fn scalar_of(col_type: &ColumnType) -> Option<Scalar> {
    Some(match col_type {
        ColumnType::Int => Scalar::Int,
        ColumnType::String => Scalar::String,
        ColumnType::Bool => Scalar::Bool,
        ColumnType::Money => Scalar::Money,
        ColumnType::Decimal => Scalar::Decimal,
        ColumnType::Date => Scalar::Date,
        ColumnType::DateTime => Scalar::DateTime,
        ColumnType::Enum(_) | ColumnType::Variation(_) => return None,
    })
}

/// The type of an Enum column that has no variation: a new enum named after its owner's type
/// and the column.
fn inline_enum_type(
    names: &mut Names,
    domain: &mut DomainModel,
    owner_type: &str,
    owner: &str,
    column: &ModelColumn,
    values: &[String],
) -> Result<FieldType, CodegenError> {
    let name = names.claim(
        format!("{owner_type}{}", type_ident(&column.name)),
        format!("the Enum of {owner}.{}", column.name),
    )?;
    domain
        .enums
        .push(inline_enum(name.clone(), owner, column, values));
    Ok(FieldType::Enum(name))
}

fn inline_enum(name: String, owner: &str, column: &ModelColumn, values: &[String]) -> EnumDecl {
    EnumDecl {
        name,
        doc: vec![format!("The values of {owner}.{}.", column.name)],
        values: distinct(
            values
                .iter()
                .enumerate()
                .map(|(i, v)| enum_value(v, column.value_labels.get(i).cloned().flatten()))
                .collect(),
            |v| &mut v.ident,
        ),
    }
}

/// Items whose names coincide (`paid` and `Paid`, `due_at` and `dueAt`) keep the first as it is
/// and number the others, `Paid2`, so every name among them is distinct.
fn distinct<T>(mut items: Vec<T>, name: fn(&mut T) -> &mut String) -> Vec<T> {
    let mut seen: Vec<String> = Vec::new();
    for item in &mut items {
        let base = name(item).clone();
        let mut candidate = base.clone();
        let mut n = 2;
        while seen.contains(&candidate) {
            candidate = format!("{base}{n}");
            n += 1;
        }
        seen.push(candidate.clone());
        *name(item) = candidate;
    }
    items
}

/// `fields` and `lists` of one DTO, no two of a PascalCase name.
fn distinct_members(
    mut fields: Vec<Field>,
    mut lists: Vec<ListDecl>,
) -> (Vec<Field>, Vec<ListDecl>) {
    let names: Vec<&mut String> = (fields.iter_mut().map(|f| &mut f.pascal))
        .chain(lists.iter_mut().map(|l| &mut l.pascal))
        .collect();
    distinct(names, |name| name);
    (fields, lists)
}

fn list_decl(model: &SemanticModel, list: &DtoList) -> ListDecl {
    ListDecl {
        wire: list.name.clone(),
        pascal: type_ident(&list.name),
        of: type_ident(&model.dtos[list.of].id),
        nullable: list.is_nullable,
        min: list.min,
        max: list.max,
        redacts: redacts(model, list.of),
        doc: list.label.iter().cloned().collect(),
    }
}

/// Whether a value of `dto` holds a marked field, in itself or in a DTO it holds.
fn redacts(model: &SemanticModel, dto: DtoKey) -> bool {
    let dto = &model.dtos[dto];
    dto.fields.iter().any(|f| f.sensitivity.is_some())
        || dto.lists.iter().any(|list| redacts(model, list.of))
}

fn enum_value(wire: &str, label: Option<String>) -> EnumValue {
    EnumValue {
        wire: wire.to_string(),
        ident: type_ident(wire),
        label,
    }
}

fn field(column: &ModelColumn, ty: FieldType) -> Field {
    let mut doc = Vec::new();
    if let Some(label) = &column.label {
        doc.push(label.clone());
    }
    if column.is_pk {
        doc.push("Primary key.".to_string());
    }
    if let Some(default) = &column.default_val {
        doc.push(format!("Default: {default}."));
    }
    if let Some(expr) = &column.derived_expr {
        doc.push(format!(
            "Derived: {}. It follows from the other columns: never set it on its own (see the obligations).",
            expr.display()
        ));
    }
    Field {
        wire: column.name.clone(),
        name: column.name.clone(),
        pascal: type_ident(&column.name),
        ty,
        nullable: column.is_nullable,
        doc,
        mark: column.sensitivity,
        wrapped: false,
        limit: ir::Limit::of(column),
        detail: column.detail,
        derived: column.derived_expr.clone().map(Box::new),
    }
}

fn doc_of(label: &str, description: Option<&str>) -> Vec<String> {
    let mut doc = vec![label.to_string()];
    if let Some(d) = description.map(str::trim).filter(|d| !d.is_empty()) {
        doc.push(d.to_string());
    }
    doc
}

/// What the data layer's invariants and constraints ask of the code, in entity order. Each
/// name is built from the model's identifiers, never from a position, so adding an unrelated
/// declaration moves none.
fn obligations(
    model: &SemanticModel,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Vec<Obligation> {
    let mut out: Vec<Obligation> = Vec::new();
    let mut push = |name: String,
                    checked: bool,
                    text: String,
                    at: Option<&LocatedSpan>,
                    subject: ObligationSubject| {
        out.push(Obligation {
            name,
            checked,
            text,
            subject,
            site: at.and_then(site),
        });
    };
    for (key, entity) in &model.entities {
        // An obligation with no declaration of its own is at its entity's.
        let entity_at = model.decl_sites.located(Kind::Entity, &entity.id);
        let on = |kind: &'static str, columns: &[&str]| ObligationSubject {
            kind,
            entity: Some(entity.id.clone()),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            parent: None,
            ..ObligationSubject::default()
        };
        for (_, fk) in model.foreign_keys().filter(|(_, fk)| fk.child == key) {
            if fk.columns.is_empty() {
                continue;
            }
            let parent = &model.entities[fk.parent];
            let role = model.key_role(fk);
            let cols = fk
                .columns
                .iter()
                .map(|(c, _)| format!("{}.{c}", entity.id))
                .collect::<Vec<_>>()
                .join(", ");
            let col_names = fk
                .columns
                .iter()
                .map(|(c, _)| c.as_str())
                .collect::<Vec<_>>()
                .join("_");
            let nullable = if fk.optional() { " when set" } else { "" };
            let keyed = |kind: &'static str| ObligationSubject {
                kind,
                entity: Some(entity.id.clone()),
                columns: fk.columns.iter().map(|(c, _)| c.clone()).collect(),
                parent: Some(parent.id.clone()),
                ..ObligationSubject::default()
            };
            push(
                format!("Ref_{}_{col_names}", entity.id),
                false,
                format!("{cols} names a present {}{nullable}.", parent.id),
                fk.site.as_ref(),
                keyed("reference"),
            );
            if fk.children.max == Max::One {
                push(
                    format!("Unique_{}_{role}", entity.id),
                    true,
                    format!(
                        "no two {} rows share one {} through {cols}.",
                        entity.id, parent.id
                    ),
                    fk.site.as_ref(),
                    keyed("unique"),
                );
            }
            if fk.children.min == Min::One {
                push(
                    format!("MinCard_{}_{role}", entity.id),
                    true,
                    format!(
                        "every present {} has at least one {} through {cols}.",
                        parent.id, entity.id
                    ),
                    fk.site.as_ref(),
                    keyed("min-children"),
                );
            }
            if let Some(most) = fk.children.most {
                push(
                    format!("MaxCard_{}_{role}", entity.id),
                    true,
                    format!(
                        "every present {} has at most {most} {} through {cols}.",
                        parent.id, entity.id
                    ),
                    fk.site.as_ref(),
                    keyed("max-children"),
                );
            }
            for (what, prefix, kind, action) in [
                ("delete", "OnDelete", "on-delete", fk.on_delete),
                ("update", "OnUpdate", "on-update", fk.on_update),
            ] {
                if let Some(action) = action {
                    push(
                        format!("{prefix}_{}_{col_names}", entity.id),
                        false,
                        format!(
                            "on {what} of a {}, apply {} to its {} rows through {cols}.",
                            parent.id,
                            ref_action(action),
                            entity.id
                        ),
                        fk.site.as_ref(),
                        keyed(kind),
                    );
                }
            }
        }
        // A 1:1 key column is unique through its `Unique_*` obligation above.
        let one_to_one = |column: &str| {
            model
                .column_fk(key, column)
                .is_some_and(|(_, fk)| fk.unique())
        };
        for column in &entity.columns {
            if column.is_unique && !column.is_pk && !one_to_one(&column.name) {
                push(
                    format!("Unique_{}_{}", entity.id, column.name),
                    false,
                    format!("no two {} rows share {}.", entity.id, column.name),
                    entity_at.as_ref(),
                    on("unique", &[column.name.as_str()]),
                );
            }
            for (i, check) in column.check_constraints.iter().enumerate() {
                push(
                    format!("Check_{}_{}_{i}", entity.id, column.name),
                    true,
                    format!(
                        "every {} row satisfies {} (@check on {}).",
                        entity.id,
                        check.expr.display(),
                        column.name
                    ),
                    check.site.as_ref(),
                    on("check", &[column.name.as_str()]),
                );
            }
            if let Some(expr) = &column.derived_expr {
                push(
                    format!("Derived_{}_{}", entity.id, column.name),
                    false,
                    format!(
                        "{}.{} always equals {}.",
                        entity.id,
                        column.name,
                        expr.display()
                    ),
                    entity_at.as_ref(),
                    on("derived", &[column.name.as_str()]),
                );
            }
        }
        // A one-column set is the column's own `@unique`, listed above.
        for unique in model
            .unique_keys(key)
            .into_iter()
            .filter(|u| u.columns.len() > 1)
        {
            push(
                format!("Unique_{}_{}", entity.id, unique.columns.join("_")),
                false,
                format!(
                    "no two {} rows share ({}).",
                    entity.id,
                    unique.columns.join(", ")
                ),
                entity_at.as_ref(),
                on(
                    "unique",
                    &unique
                        .columns
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                ),
            );
        }
        for (name, rule) in model.no_overlaps_of(key) {
            let mut columns = vec![rule.start.as_str(), rule.end.as_str()];
            columns.extend(rule.by.iter().map(String::as_str));
            push(
                name,
                false,
                format!("{}: {}.", entity.id, rule.text()),
                rule.site.as_ref(),
                on("no-overlap", &columns),
            );
        }
        for (_, name, unique) in model.filtered_uniques(key) {
            let columns = unique.column_names();
            push(
                name,
                false,
                format!(
                    "no two {} rows{} share ({}).",
                    entity.id,
                    unique.filter_text(),
                    columns.join(", ")
                ),
                unique.site.as_ref(),
                on(
                    "unique",
                    &columns.iter().map(String::as_str).collect::<Vec<_>>(),
                ),
            );
        }
    }
    out
}

/// Every use case of the model, without its actions: [`build_with`] adds them from the
/// transition system of a model `check` passed.
fn usecases(
    model: &SemanticModel,
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Vec<UseCaseDecl> {
    model
        .use_cases
        .iter()
        .map(|(key, uc)| UseCaseDecl {
            id: uc.id.clone(),
            label: uc.label.clone(),
            site: model
                .decl_sites
                .located(Kind::UseCase, &uc.id)
                .as_ref()
                .and_then(site),
            intent: intent::of(model, key),
            actions: Vec::new(),
            error: None,
        })
        .collect()
}

/// Obligations that share a name. A second one of an invariant `check` names is the same
/// invariant seen from elsewhere (an `@check` the data layer lists and no one-row check
/// prints): it goes. Two others (two keys from one child to one parent through one role)
/// keep the first as it is and number the rest from 2, in model order.
fn unique_names(obligations: &mut Vec<Obligation>) {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    obligations.retain(|o| !o.checked || seen.insert(o.name.clone()));
    for o in obligations.iter_mut().filter(|o| !o.checked) {
        let mut candidate = o.name.clone();
        let mut n = 2;
        while seen.contains(&candidate) {
            candidate = format!("{}_{n}", o.name);
            n += 1;
        }
        seen.insert(candidate.clone());
        o.name = candidate;
    }
}

fn ref_action(action: RefAction) -> &'static str {
    match action {
        RefAction::Cascade => "cascade",
        RefAction::Restrict => "restrict (refuse while rows refer to it)",
        RefAction::SetNull => "set null",
        RefAction::SetDefault => "set default",
        RefAction::NoAction => "no action",
    }
}

/// The type names given out, with the declaration that claimed each.
#[derive(Clone, Default)]
struct Names(BTreeMap<String, String>);

impl Names {
    fn claim(&mut self, name: String, by: String) -> Result<String, CodegenError> {
        if let Some(first) = self.0.get(&name) {
            return Err(CodegenError::NameCollision {
                name,
                first: first.clone(),
                second: by,
            });
        }
        self.0.insert(name.clone(), by);
        Ok(name)
    }
}

/// The first of `candidates` no declaration has, claimed; a collision naming the last when
/// every one is taken.
fn claim_first<const N: usize>(
    names: &mut Names,
    candidates: [String; N],
    by: String,
) -> Result<String, CodegenError> {
    let last = candidates.len() - 1;
    for (i, name) in candidates.into_iter().enumerate() {
        if i == last || !names.0.contains_key(&name) {
            return names.claim(name, by);
        }
    }
    unreachable!("the last candidate is always claimed")
}

/// An identifier in PascalCase: `_` and `-` split words, and the first letter of each word
/// is upper-cased. One that would not start with a letter gets the prefix `V`.
pub(crate) fn type_ident(id: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in id.chars() {
        if ch == '_' || ch == '-' || ch == ' ' {
            upper = true;
            continue;
        }
        if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    match out.chars().next() {
        Some(c) if c.is_ascii_uppercase() => out,
        _ => format!("V{out}"),
    }
}

/// A string literal every printer accepts: `"..."` with `\` and `"` escaped.
pub(crate) fn string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Comment text on one line: a newline inside a doc would end the comment.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;

/// camelCase of a PascalCase name.
pub(crate) fn camel(pascal: &str) -> String {
    let mut chars = pascal.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}
