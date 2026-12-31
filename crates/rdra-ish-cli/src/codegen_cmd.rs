//! `rdra-ish codegen`: the model's domain types as code, on stdout. Only the types are
//! covered by docs/compatibility.md; the rest is experimental.
//!
//! The second line of the output is a fingerprint: a hash of the model's source text and one
//! of the output without that line. `--check <FILE>` generates again and compares, and the
//! fingerprint tells an edited file from a model that changed. A traces file carries one too,
//! after its format line, and is compared by hash only: it can be hundreds of megabytes.
//!
//! `--code` generates every file `[code.<lang>]` in `rdra.toml` names, with paths and sites
//! relative to the directory of `rdra.toml`, so `check --code` (crate::code_check) generates
//! the same text wherever it runs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rdra_ish_core::fingerprint;
use rdra_ish_core::lifecycle::{CheckRun, Scope, Severity};
use rdra_ish_core::project::{CodeTarget, Manifest, StoreDialect, StoreKind};
use rdra_ish_core::{format_location, ResolvedProgram, SemanticModel};
use rdra_ish_emit::codegen::conformance::replay::{Replayed, Verdict};
use rdra_ish_emit::codegen::conformance::{Traces, DEFAULT_STATES};
use rdra_ish_emit::codegen::dto::DtoBinding;
use rdra_ish_emit::codegen::http::Cases as HttpCases;
use rdra_ish_emit::codegen::ir::{DomainModel, Lit};
use rdra_ish_emit::codegen::skeleton::{cases, Case, Skeleton, Stores};
use rdra_ish_emit::codegen::{
    generate_json, generate_with, rust_module, Ceilings, CheckStatus, CodegenError, JsonSlice,
    Lang, Options,
};
use rdra_ish_emit::sql::{cut_result, declared_reads, Dialect, StoreTables, Wire};
use rdra_ish_syntax::ast::Kind;

use crate::cli::CodegenLang;
use crate::code_check::skeletons::{is_sql, sql_dir};
use crate::code_check::sqlc::needed;
use crate::generated_file::{check_code, check_traces, stamp, stamp_traces, COMMAND_LINE};
use crate::generator_cache::Entry;
use crate::load::load_clean;
use crate::memory::generator_run;
use crate::paths::{label, shown};
use crate::state_findings::state_findings;

/// What to generate, once the flags or `[code.<lang>]` are read.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub lang: Lang,
    pub json: bool,
    pub slice: Option<JsonSlice>,
    pub package: String,
    pub allow_failing: bool,
    /// The states the BFS behind the traces explores at most, when the harness is asked for.
    pub conformance: Option<usize>,
    /// TypeScript: seal the state types (`--seal`, `[code.ts] seal`).
    pub seal: bool,
    /// Rust: derive serde on the data types (`[code.rust] serde`).
    pub serde: bool,
    /// Rust: async contracts (`[code.rust] async`).
    pub asynchronous: bool,
    /// The service layer the hand-written files are called by (`[code.<lang>] skeletons`).
    pub skeletons: bool,
    /// What the generated stores are over (`[code.<lang>] stores`).
    pub stores: Option<StoreKind>,
    /// The database of [`StoreKind::Sqlx`], [`StoreKind::Sqlc`] and [`StoreKind::Reylo`].
    pub dialect: Option<StoreDialect>,
    /// A test beside each values function (`[code.<lang>] value_tests`).
    pub value_tests: bool,
    /// The harness goes to a file of its own (`[code.<lang>] harness`): how that file and the
    /// domain code name each other (`codegen::harness::split`).
    pub harness: Option<String>,
    /// The DTOs go to a file of their own (`[code.<lang>] dto`): how that file names the domain
    /// code.
    pub dto: Option<DtoBinding>,
    /// The DTOs with a validator of the service's own (`[code.<lang>] validate`).
    pub validate: Vec<String>,
    /// Rust: the modules of the other files that are below the domain code's, which only it can
    /// declare.
    pub modules: BTreeSet<String>,
    /// Rust: the calls of the traces as requests, and their runner in the harness
    /// (`http_test`).
    pub http: bool,
    /// The code is the model adapter (`--adapter`, `[code.<lang>] adapter`), not the domain.
    pub adapter: bool,
    /// The inputs as the header names them.
    pub model_path: String,
    /// Sites print relative to this directory; the working directory when `None`.
    pub base: Option<PathBuf>,
}

/// The generated text: the code (stamped with its fingerprint, or JSON) and the traces
/// (stamped too).
pub(crate) struct Generated {
    pub code: String,
    /// The harness, stamped, when it is a file of its own.
    pub harness: Option<String>,
    /// The DTOs' file, stamped, when the table names a file for them.
    pub dto: Option<String>,
    /// The validators' files, by their names in the directory of `dto`.
    pub validators: Vec<Skeleton>,
    pub traces: Option<(String, Traces)>,
    /// The cases of the HTTP check, stamped, and what they cover.
    pub http: Option<(String, HttpCases)>,
    pub model_hash: String,
    /// The domain model the code was printed from (its contracts); none for JSON.
    pub domain: Option<DomainModel>,
    pub stores: Stores,
    /// What the tests of the values functions call, by action, when the table asks for them.
    pub value_tests: Option<BTreeMap<String, Case>>,
}

/// The model loaded for generating, with the hash of its source text.
pub(crate) struct Loaded {
    pub program: ResolvedProgram,
    pub model: SemanticModel,
    pub manifest: Option<Manifest>,
}

impl Loaded {
    pub fn load(inputs: &[PathBuf]) -> Result<Self> {
        let (program, model, manifest) = load_clean(inputs)?;
        Ok(Self {
            program,
            model,
            manifest,
        })
    }

    pub fn model_hash(&self) -> String {
        fingerprint::program_hash(&self.program)
    }
}

pub(crate) struct CodegenArgs<'a> {
    pub inputs: &'a [PathBuf],
    pub lang: Option<CodegenLang>,
    pub json: bool,
    pub scope: JsonSlice,
    pub out: Option<&'a Path>,
    pub package: &'a str,
    pub allow_failing: bool,
    pub conformance: Option<(&'a Path, usize)>,
    pub no_seal: bool,
    pub check_file: Option<&'a Path>,
    pub code: bool,
    pub probe: bool,
    /// Also write the Verus crate to this directory (`--verus`).
    pub verus: Option<&'a Path>,
    /// Print the model adapter in place of the domain code (`--adapter`).
    pub adapter: bool,
    /// Also write the property test (fast-check for TypeScript, proptest for Rust) to this file (`--pbt`).
    pub pbt: Option<&'a Path>,
}

pub(crate) fn lang_of(lang: CodegenLang) -> Lang {
    match lang {
        CodegenLang::Ts => Lang::TypeScript,
        CodegenLang::Rust => Lang::Rust,
        CodegenLang::Go => Lang::Go,
    }
}

pub fn run_codegen(args: CodegenArgs<'_>) -> Result<()> {
    if !args.scope.is_empty() && !args.json {
        bail!("--buc, --usecase, --entity and --event apply only to --format json");
    }
    if args.json && (args.conformance.is_some() || args.check_file.is_some()) {
        bail!("--format json takes neither --conformance nor --check");
    }
    if args.json && args.adapter {
        bail!("--format json does not take --adapter");
    }
    let loaded = Loaded::load(args.inputs)?;
    if args.code || args.probe {
        return write_configured(&loaded, args.inputs, args.probe);
    }
    let slice = if args.scope.is_empty() {
        None
    } else {
        validate_scope(&loaded.model, &args.scope)?;
        Some(args.scope)
    };
    let lang = match (args.lang, args.json) {
        (Some(lang), _) => lang_of(lang),
        (None, true) => Lang::TypeScript,
        (None, false) => bail!("--lang is required, except with --code or --format json"),
    };
    if args.no_seal && lang != Lang::TypeScript {
        bail!("--no-seal is for --lang ts only");
    }
    if args.verus.is_some() && (lang != Lang::Rust || args.json) {
        bail!("--verus is for --lang rust only");
    }
    let request = Request {
        lang,
        json: args.json,
        slice,
        package: args.package.to_string(),
        allow_failing: args.allow_failing,
        conformance: args.conformance.map(|(_, states)| states),
        seal: lang == Lang::TypeScript && !args.no_seal,
        serde: false,
        asynchronous: false,
        skeletons: false,
        stores: None,
        dialect: None,
        value_tests: false,
        harness: None,
        dto: None,
        validate: Vec::new(),
        modules: BTreeSet::new(),
        http: false,
        adapter: args.adapter,
        model_path: args
            .inputs
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(" "),
        base: None,
    };
    let generated = generate(&loaded, &request)?;
    warn_unchanged(&generated);
    warn_unstated(&generated);
    if let Some(path) = args.check_file {
        let mut same = check_code(path, &generated.code, &generated.model_hash, COMMAND_LINE)?;
        if let (Some((traces, _)), Some((tpath, _))) = (&generated.traces, args.conformance) {
            same &= check_traces(tpath, traces, "traces", &generated.model_hash, COMMAND_LINE)?;
        }
        if !same {
            std::process::exit(1);
        }
        return Ok(());
    }
    if let (Some((path, _)), Some((text, stats))) = (args.conformance, &generated.traces) {
        write_traces(path, text, stats, unchecked(&generated))?;
    }
    match args.out {
        Some(path) => write_file(path, &generated.code)?,
        None => println!("{}", generated.code),
    }
    if let Some(dir) = args.verus {
        write_verus(dir, &loaded.model, generated.domain.as_ref())?;
    }
    if let (Some(path), Some(out)) = (args.pbt, args.out) {
        let replay: Vec<String> = ["rdra-ish", "codegen"]
            .into_iter()
            .map(str::to_string)
            .chain(
                args.inputs
                    .iter()
                    .map(|p| crate::next::shell_word(&p.display().to_string())),
            )
            .chain(["--replay", "-"].into_iter().map(str::to_string))
            .collect();
        let replay = replay.join(" ");
        if lang == Lang::Go {
            write_go_pbt(path, out, args.package, generated.domain.as_ref(), &replay)?;
        } else {
            write_pbt(path, out, lang, generated.domain.as_ref(), &replay)?;
        }
    }
    Ok(())
}

fn validate_scope(model: &SemanticModel, scope: &JsonSlice) -> Result<()> {
    for (kind, ids) in [
        (Kind::Buc, &scope.bucs),
        (Kind::UseCase, &scope.usecases),
        (Kind::Entity, &scope.entities),
        (Kind::Event, &scope.events),
    ] {
        for id in ids {
            if model.symbols.lookup_qualified(&kind, id).is_none() {
                bail!("unknown {} `{id}`", kind.name());
            }
        }
    }
    Ok(())
}

/// Writes the property test of `--pbt` to `path`, importing the domain module `out` from the
/// same directory (TypeScript), or reading it as the sibling module named by its file stem
/// (Rust), or says why the model is outside the prototype. `replay` is the command that
/// replays a counterexample read on stdin (`codegen --replay -`), which the test prints.
fn write_pbt(
    path: &Path,
    out: &Path,
    lang: Lang,
    domain: Option<&DomainModel>,
    replay: &str,
) -> Result<()> {
    let Some(domain) = domain else {
        bail!("--pbt needs the generated code");
    };
    let dir = |p: &Path| {
        let parent = p.parent().filter(|d| !d.as_os_str().is_empty());
        dunce::canonicalize(parent.unwrap_or(Path::new("."))).ok()
    };
    if dir(path) != dir(out) {
        bail!("--pbt: put the test in the directory of -o, which it imports");
    }
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let generated = if lang == Lang::Rust {
        let module = out
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // A keyword names no module, and `mod.rs`, `main.rs` and `lib.rs` are no sibling
        // module of the test's file.
        const NOT_A_MODULE: &[&str] = &[
            "_", "mod", "main", "lib", "abstract", "as", "async", "await", "become", "box",
            "break", "const", "continue", "crate", "do", "dyn", "else", "enum", "extern", "false",
            "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match",
            "move", "mut", "override", "priv", "pub", "ref", "return", "self", "Self", "static",
            "struct", "super", "trait", "true", "try", "type", "typeof", "unsafe", "unsized",
            "use", "virtual", "where", "while", "yield",
        ];
        if module.is_empty()
            || module.starts_with(|c: char| c.is_ascii_digit())
            || !module
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            || NOT_A_MODULE.contains(&module.as_str())
            || path.file_stem() == out.file_stem()
        {
            bail!("--pbt: name the file of -o as a Rust module, not a keyword, `mod`, `main`, `lib` or the test's own (`{name}` is not one): the test reads it as `super::<stem>`");
        }
        rdra_ish_emit::codegen::rust_pbt::generate(domain, &module, replay)
    } else {
        rdra_ish_emit::codegen::ts_pbt::generate(domain, &format!("./{name}"), replay)
    };
    let text = match generated {
        Ok(pbt) => {
            for line in &pbt.left_out {
                eprintln!("warning: --pbt leaves out {line}");
            }
            pbt.text
        }
        Err(reasons) => {
            for r in &reasons {
                eprintln!("  {r}");
            }
            bail!(
                "--pbt does not cover this model ({} reason(s) above); the ordinary output is unaffected",
                reasons.len()
            );
        }
    };
    write_file(path, &text)
}

/// Writes the Go property test of `--pbt` to `path`, a `_test.go` file, or says why it cannot.
/// The test dot-imports the domain package `out` by its import path, the module of the `go.mod`
/// above it and the directory under that; its own package is `<pkg>_test`, where `<pkg>` is the
/// domain's `package` beside `-o`, else the package clause of a Go file of its directory, else
/// the directory's name. `replay` is as for [`write_pbt`].
fn write_go_pbt(
    path: &Path,
    out: &Path,
    package: &str,
    domain: Option<&DomainModel>,
    replay: &str,
) -> Result<()> {
    let Some(domain) = domain else {
        bail!("--pbt needs the Go code");
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !name.ends_with("_test.go") {
        bail!("--pbt: name the Go test file *_test.go, so that rapid stays a dependency of the tests only");
    }
    let dir = |p: &Path| {
        let parent = p.parent().filter(|d| !d.as_os_str().is_empty());
        dunce::canonicalize(parent.unwrap_or(Path::new("."))).ok()
    };
    let (Some(domain_dir), Some(test_dir)) = (dir(out), dir(path)) else {
        bail!("--pbt: the directories of -o and of the test must exist");
    };
    let Some((root, module)) = domain_dir.ancestors().find_map(|d| {
        let text = std::fs::read_to_string(d.join("go.mod")).ok()?;
        let module = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("module "))?;
        Some((d.to_path_buf(), module.trim().trim_matches('"').to_string()))
    }) else {
        bail!("--pbt: no go.mod above -o names the domain package's import path; write the module's go.mod first");
    };
    let import = domain_dir
        .strip_prefix(&root)
        .ok()
        .into_iter()
        .flat_map(|rel| rel.components())
        .fold(module, |path, c| {
            format!("{path}/{}", c.as_os_str().to_string_lossy())
        });
    let base = if test_dir == domain_dir {
        package.to_string()
    } else {
        go_package_of(&test_dir, &name).unwrap_or_else(|| {
            test_dir
                .file_name()
                .map(|n| {
                    n.to_string_lossy()
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                        .collect()
                })
                .unwrap_or_else(|| "main".to_string())
        })
    };
    let package = format!("{}_test", base.trim_end_matches("_test"));
    let text = match rdra_ish_emit::codegen::go_pbt::generate(domain, &import, &package, replay) {
        Ok(pbt) => {
            for line in &pbt.left_out {
                eprintln!("warning: --pbt leaves out {line}");
            }
            pbt.text
        }
        Err(reasons) => {
            for r in &reasons {
                eprintln!("  {r}");
            }
            bail!(
                    "--pbt does not cover this model ({} reason(s) above); the ordinary output is unaffected",
                    reasons.len()
                );
        }
    };
    write_file(path, &text)
}

/// The package clause of a Go file in `dir` other than `skip`: a non-test file's first, else a
/// test file's.
pub(crate) fn go_package_of(dir: &Path, skip: &str) -> Option<String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "go")
                && p.file_name().is_some_and(|n| n.to_string_lossy() != skip)
        })
        .collect();
    files.sort_by_key(|p| (p.to_string_lossy().ends_with("_test.go"), p.clone()));
    files.iter().find_map(|p| {
        let text = std::fs::read_to_string(p).ok()?;
        text.lines()
            .find_map(|l| l.trim().strip_prefix("package "))
            .map(|n| n.trim().to_string())
    })
}

/// Writes the Verus crate of `--verus` into `dir`, or says why the model is outside it.
fn write_verus(dir: &Path, model: &SemanticModel, domain: Option<&DomainModel>) -> Result<()> {
    let Some(domain) = domain else {
        bail!("--verus needs the Rust code");
    };
    let files = match rdra_ish_emit::codegen::verus::generate(model, domain) {
        Ok(files) => files,
        Err(reasons) => {
            for r in &reasons {
                eprintln!("  {r}");
            }
            bail!(
                "--verus does not cover this model ({} reason(s) above); the ordinary output is unaffected",
                reasons.len()
            );
        }
    };
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    for (name, text) in files {
        write_file(&dir.join(name), &text)?;
    }
    eprintln!(
        "wrote the Verus crate to {} (check it with `verus {}`)",
        shown(dir),
        shown(&dir.join("main.rs"))
    );
    Ok(())
}

/// `[code.ceilings]` of the manifest; none without one.
fn ceilings_of(manifest: Option<&Manifest>) -> Ceilings {
    (manifest.and_then(|m| m.code.as_ref()))
        .map(|code| Ceilings::of(&code.ceilings))
        .unwrap_or_default()
}

/// The generated code, with `check` run first: it refuses a model `check` rejects unless
/// `allow_failing`.
pub(crate) fn generate(loaded: &Loaded, request: &Request) -> Result<Generated> {
    let Loaded {
        program,
        model,
        manifest,
    } = loaded;
    let model_hash = loaded.model_hash();
    let run = generator_run(model, manifest.as_ref())?;
    let check = check_status(program, model, run.clone(), request.allow_failing)?;
    let ceilings = ceilings_of(manifest.as_ref());
    let options = Options {
        lang: request.lang,
        package: request.package.clone(),
        model_path: request.model_path.clone(),
        model_hash: request.json.then(|| model_hash.clone()),
        slice: request.slice.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        check,
        conformance: request.conformance,
        seal: request.seal,
        serde: request.serde,
        asynchronous: request.asynchronous,
        skeletons: request.skeletons,
        http: request.http,
        ceilings,
    };
    // A `[code.ceilings]` error names the manifest it is in.
    let in_manifest = |e: CodegenError| match (&e, manifest) {
        (CodegenError::Ceiling(_), Some(m)) => anyhow::anyhow!("{}: {e}", shown(&m.path)),
        _ => anyhow::Error::from(e),
    };
    let bases = bases(request.base.as_deref());
    let site = |loc: &_| Some(without_base(format_location(program, loc)?, &bases));
    if request.json {
        return Ok(Generated {
            code: generate_json(model, &options, &site).map_err(in_manifest)?,
            harness: None,
            dto: None,
            validators: Vec::new(),
            traces: None,
            http: None,
            model_hash,
            domain: None,
            stores: Stores::ByHand,
            value_tests: None,
        });
    }
    let entry = (options.conformance)
        .filter(|_| matches!(options.check, CheckStatus::Passed { .. }))
        .and_then(|_| Entry::traces(program, &run, &options));
    let kept = entry.as_ref().and_then(Entry::read_traces);
    let explored = kept.is_none();
    let generated = generate_with(model, &options, &site, kept).map_err(in_manifest)?;
    if let (true, Some(entry), Some(traces)) = (explored, &entry, &generated.traces) {
        entry.write_traces(traces);
    }
    let code = if request.adapter {
        rdra_ish_emit::codegen::adapter::generate(&generated.domain, &options)?
    } else {
        generated.code
    };
    let (code, harness) = match &request.harness {
        Some(path) => {
            let (code, harness) = rdra_ish_emit::codegen::harness::split(request.lang, &code, path);
            (code, Some(stamp(&harness, &model_hash)))
        }
        None => (code, None),
    };
    let code = if request.modules.is_empty() {
        code
    } else {
        let modules = request.modules.iter().map(|m| rust_module(m));
        format!(
            "{}\n\n{}",
            code.trim_end(),
            modules.collect::<Vec<_>>().join("\n")
        )
    };
    let dto = request.dto.as_ref().map(|binding| {
        let mut api = rdra_ish_emit::codegen::api_ir::build(model, &generated.domain);
        (api.validate(&request.validate)).map_err(|why| anyhow::anyhow!("`validate`: {why}"))?;
        let text =
            rdra_ish_emit::codegen::dto::generate(&api, binding, &options).context("`dto`")?;
        let validators = rdra_ish_emit::codegen::dto::validators(&api, binding, request.lang);
        anyhow::Ok((stamp(&text, &model_hash), validators))
    });
    let (dto, validators) = match dto.transpose()? {
        Some((text, validators)) => (Some(text), validators),
        None => (None, Vec::new()),
    };
    let over = |dialect| StoreTables::new(model, dialect).map(Stores::Database);
    let stores = match request.stores {
        None => Ok(Stores::ByHand),
        Some(StoreKind::Memory) => Ok(Stores::Memory),
        Some(StoreKind::Postgres) => over(Dialect::Postgres),
        Some(StoreKind::Sqlite) => over(Dialect::Sqlite),
        Some(kind @ (StoreKind::Sqlx | StoreKind::Sqlc | StoreKind::Reylo)) => {
            let dialect = match request.dialect {
                Some(StoreDialect::Sqlite) => Dialect::Sqlite,
                _ => Dialect::Postgres,
            };
            let (wire, stores): (_, fn(_, _) -> _) = match kind {
                StoreKind::Sqlc => (Wire::Sqlc, Stores::Sqlc),
                StoreKind::Reylo => (Wire::Reylo, Stores::Reylo),
                _ => (Wire::Sqlx, Stores::Sqlx),
            };
            StoreTables::new(model, dialect).and_then(|tables| {
                let reads = declared_reads(model, dialect, wire);
                match cut_result(model, &tables, &reads) {
                    Some(why) => Err(why),
                    None => Ok(stores(tables, reads)),
                }
            })
        }
    };
    let stores =
        stores.map_err(|why| anyhow::anyhow!("`stores`: {why}: write the stores by hand"))?;
    let value_tests = (generated.traces.as_ref())
        .filter(|_| request.value_tests)
        .map(|t| cases(&t.text));
    Ok(Generated {
        code: stamp(&code, &model_hash),
        harness,
        dto,
        validators,
        traces: generated
            .traces
            .map(|t| (stamp_traces(&t.text, &model_hash), t)),
        http: generated
            .http
            .map(|h| (stamp_traces(&h.text, &model_hash), h)),
        model_hash,
        domain: Some(generated.domain),
        stores,
        value_tests,
    })
}

/// What `check` says of the model: the state types rest on the rules it verifies, so the
/// generator runs it first, as `check` with no flag does. A model it rejects is an
/// error unless `allow_failing`.
fn check_status(
    program: &ResolvedProgram,
    model: &SemanticModel,
    run: CheckRun,
    allow_failing: bool,
) -> Result<CheckStatus> {
    let entry = Entry::states(program, &run);
    if let Some((bounds, reached)) = entry.as_ref().and_then(Entry::read_states) {
        return Ok(CheckStatus::Passed {
            bounds,
            run,
            reached,
        });
    }
    let found = state_findings(program, model, &Scope::ALL, run.bounds.clone(), run.caps);
    let errors: Vec<String> = found
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| format!("{}: {}", f.name, first_line(&f.message)))
        .collect();
    if errors.is_empty() {
        found.keep(program, run.bounds.clone(), run.caps);
        return Ok(CheckStatus::Passed {
            bounds: found.bounds_text(),
            run,
            reached: found.reached.unwrap_or_default(),
        });
    }
    if allow_failing {
        eprintln!(
            "note: `check` reports {} error(s); the state types narrow no column, and the obligations list the errors",
            errors.len()
        );
        return Ok(CheckStatus::Failed { errors });
    }
    for finding in found
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
    {
        eprintln!("{finding}");
    }
    bail!(
        "`check` reports {} error(s); refusing to generate code for a model it rejects (--allow-failing generates it anyway)",
        errors.len()
    );
}

/// `codegen --replay <CASE>`: the case followed through the model's step relation
/// (docs/design/pbt-conformance.md, "Attributing a failure"). Prints a line per trace and the
/// verdict; `true` when the model agrees with every step.
pub(crate) fn run_replay(inputs: &[PathBuf], case: &Path) -> Result<bool> {
    let text = if case.as_os_str() == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
            .context("reading the case from stdin")?;
        text
    } else {
        fs::read_to_string(case).with_context(|| format!("reading {}", case.display()))?
    };
    let loaded = Loaded::load(inputs)?;
    let replayed = replay(&loaded, &text)?;
    for line in &replayed.lines {
        println!("{line}");
    }
    let (word, what) = verdict_words(replayed.verdict);
    println!("verdict: {word}: {what}");
    Ok(replayed.verdict == Verdict::Service)
}

/// The case `text` (the traces format) followed through the model's step relation: what
/// `codegen --replay` prints and what `check --code=run --pbt` attributes a failing case by.
pub(crate) fn replay(loaded: &Loaded, text: &str) -> Result<Replayed> {
    let check = check_status(
        &loaded.program,
        &loaded.model,
        generator_run(&loaded.model, loaded.manifest.as_ref())?,
        false,
    )?;
    let options = Options {
        lang: Lang::TypeScript,
        package: "domain".to_string(),
        model_path: String::new(),
        model_hash: None,
        slice: None,
        version: env!("CARGO_PKG_VERSION").to_string(),
        check,
        conformance: None,
        seal: false,
        serde: false,
        asynchronous: false,
        skeletons: false,
        http: false,
        ceilings: ceilings_of(loaded.manifest.as_ref()),
    };
    let site = |loc: &_| format_location(&loaded.program, loc);
    Ok(rdra_ish_emit::codegen::replay_case(
        &loaded.model,
        &options,
        &site,
        text,
    )?)
}

/// A verdict's word and what it means, as `codegen --replay` prints them.
pub(crate) fn verdict_words(verdict: Verdict) -> (&'static str, &'static str) {
    match verdict {
        Verdict::Service => (
            "service",
            "the model agrees with every step, so a service that fails this case is wrong",
        ),
        Verdict::Core => (
            "core",
            "the model disagrees with the case, so the generated core or the model port's store is wrong (a bug in rdra-ish's generator)",
        ),
        Verdict::Outside => (
            "outside",
            "the case is outside what the model can hold, so it shows neither the service nor the core wrong",
        ),
    }
}

/// The prefixes a site drops: `dir` as given and as resolved, each with a trailing `/`.
fn bases(dir: Option<&Path>) -> Vec<String> {
    let dir = match dir {
        Some(d) => Some(d.to_path_buf()),
        None => std::env::current_dir().ok(),
    };
    let Some(dir) = dir else {
        return Vec::new();
    };
    let sep = std::path::MAIN_SEPARATOR;
    let mut out = vec![format!("{}{sep}", dir.display())];
    if let Ok(canon) = dunce::canonicalize(&dir) {
        out.push(format!("{}{sep}", canon.display()));
    }
    out
}

fn without_base(text: String, bases: &[String]) -> String {
    let rest = bases
        .iter()
        .find_map(|b| text.strip_prefix(b.as_str()))
        .map_or(text.clone(), str::to_string);
    // A site is data in the generated code and the JSON contract, so it reads the same on
    // every OS: Windows' separator is written as `/`.
    if std::path::MAIN_SEPARATOR == '/' {
        rest
    } else {
        rest.replace(std::path::MAIN_SEPARATOR, "/")
    }
}

/// The module of the file `domain` that `file` is, or is in: Rust looks for them in the directory
/// of a `mod.rs`, and in the one named as any other file.
fn module_below(domain: &Path, file: &Path) -> Option<String> {
    let dir = match domain.file_name()?.to_str()? {
        "mod.rs" | "lib.rs" | "main.rs" => domain.parent()?.to_path_buf(),
        _ => domain.with_extension(""),
    };
    let first = file.strip_prefix(dir).ok()?.components().next()?;
    let module = Path::new(first.as_os_str()).file_stem()?;
    Some(module.to_string_lossy().into_owned())
}

/// The request `[code.<name>]` makes: paths and sites relative to the directory of
/// `rdra.toml`, and the inputs as seen from there, so the text does not depend on where the
/// command runs.
pub(crate) fn configured_request(
    manifest: &Manifest,
    name: &str,
    target: &CodeTarget,
    inputs: &[PathBuf],
) -> Result<Request> {
    let lang = match name {
        "rust" => Lang::Rust,
        "go" => Lang::Go,
        _ => Lang::TypeScript,
    };
    let at = |p: &Path| crate::code_check::ts::normal(&manifest.dir().join(p));
    let dir = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    let package = (target.package.clone()).unwrap_or_else(|| "domain".to_string());
    let dto = target.dto.as_ref().map(|dto| {
        let table = format!("[code.{name}] in {}", shown(&manifest.path));
        crate::code_check::skeletons::dto_binding(
            &table,
            lang,
            &at(dto),
            &at(target.code_file()),
            &package,
        )
    });
    Ok(Request {
        lang,
        json: false,
        slice: None,
        package: package.clone(),
        allow_failing: false,
        conformance: target
            .traces
            .as_ref()
            .map(|_| target.conformance_states.unwrap_or(DEFAULT_STATES)),
        seal: lang == Lang::TypeScript && target.seal.unwrap_or(true),
        serde: lang == Lang::Rust && target.serde.unwrap_or(false),
        asynchronous: lang == Lang::Rust && target.asynchronous.unwrap_or(false),
        skeletons: target.skeletons.is_some(),
        stores: target.stores,
        dialect: target.dialect,
        value_tests: target.value_tests == Some(true),
        harness: target.harness.as_ref().map(|harness| {
            let (domain, harness) = (at(target.code_file()), at(harness));
            match lang {
                Lang::TypeScript => crate::code_check::ts::specifier(&dir(&harness), &domain),
                _ => crate::paths::relative(&dir(&domain), &harness),
            }
        }),
        dto: dto.transpose()?,
        validate: target.validate.clone(),
        modules: match lang {
            Lang::Rust => (target.dto.iter().chain(&target.skeletons))
                .filter_map(|file| module_below(&at(target.code_file()), &at(file)))
                .collect(),
            _ => BTreeSet::new(),
        },
        http: target.http_test.is_some(),
        adapter: target.adapter.is_some(),
        model_path: inputs
            .iter()
            .map(|p| label(p, manifest.dir()))
            .collect::<Vec<_>>()
            .join(" "),
        base: Some(manifest.dir().to_path_buf()),
    })
}

/// `codegen --code`: every file the `[code]` tables name.
/// Writes the files `[code]` names; only the probes with `probe_only`.
fn write_configured(loaded: &Loaded, inputs: &[PathBuf], probe_only: bool) -> Result<()> {
    let manifest = code_manifest(loaded.manifest.as_ref())?;
    let code = manifest.code.as_ref().expect("checked");
    for (nth, (name, target)) in code.targets().into_iter().enumerate() {
        let target = &crate::code_check::skeletons::bound(name, target, manifest)?;
        let request = configured_request(manifest, name, target, inputs)?;
        let generated = generate(loaded, &request)?;
        let without_calls = crate::code_check::without_calls(target, &generated);
        let target = without_calls.as_ref().unwrap_or(target);
        if nth == 0 {
            // Every language's functions write the same rows.
            warn_unchanged(&generated);
            warn_unstated(&generated);
        }
        let dir = manifest.dir();
        // What cannot be written is said before anything is.
        let (extra, generated) =
            crate::code_check::extra_files(name, target, manifest, request, generated)?;
        // Such as the values of a use case `Reads`, before the model declared a read.
        for path in extra.generated.iter().map(|(p, _)| dir.join(p)) {
            if crate::code_check::skeletons::by_hand(&path) {
                bail!(
                    "[code.{name}] in {}: `codegen --code` generates {}, and a hand-written file is there: move it first",
                    shown(&manifest.path),
                    shown(&path)
                );
            }
        }
        if !probe_only {
            write_file(&dir.join(target.code_file()), &generated.code)?;
            if let (Some(path), Some(text)) = (&target.harness, &generated.harness) {
                write_file(&dir.join(path), text)?;
            }
            if let (Some(path), Some((text, stats))) = (&target.traces, &generated.traces) {
                write_traces(&dir.join(path), text, stats, unchecked(&generated))?;
            }
            if let (Some(path), Some((text, cases))) = (target.http_cases(), &generated.http) {
                write_http_cases(&dir.join(path), text, cases)?;
            }
        }
        for (path, text) in &extra.generated {
            write_file(&dir.join(path), text)?;
        }
        write_statements(dir, &extra.sql)?;
        if !probe_only {
            // The owner's from the first time on.
            for (path, text) in extra.once.iter().filter(|(p, _)| !dir.join(p).exists()) {
                write_file(&dir.join(path), text)?;
            }
        }
    }
    Ok(())
}

/// The manifest, when it has a `[code]` table with a language in it.
pub(crate) fn code_manifest(manifest: Option<&Manifest>) -> Result<&Manifest> {
    let Some(manifest) = manifest else {
        bail!("--code needs an rdra.toml with a [code.rust], [code.go] or [code.ts] table; this model has no rdra.toml");
    };
    match &manifest.code {
        Some(code) if !code.targets().is_empty() => {
            for (name, target) in code.targets() {
                if name != "ts" && (target.seal.is_some() || target.tsconfig.is_some()) {
                    bail!(
                        "[code.{name}] in {}: `seal` and `tsconfig` are for [code.ts] only",
                        shown(&manifest.path)
                    );
                }
                if target.seal.is_some() && target.adapter.is_some() {
                    bail!(
                        "[code.{name}] in {}: `seal` is about the state types of the domain code, and this table names `adapter`",
                        shown(&manifest.path)
                    );
                }
                let ext = if name == "rust" { "rs" } else { name };
                if (target.http_test.as_ref())
                    .is_some_and(|file| file.extension().is_none_or(|e| e != ext))
                {
                    bail!(
                        "[code.{name}] in {}: `http_test` names no .{ext} file, such as `../tests/support/http.{ext}`: `codegen --code` writes it once",
                        shown(&manifest.path)
                    );
                }
                // Go compiles a test file with the package of its directory.
                let beside = |file: &Path| {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    // `go` leaves out a file whose name starts so.
                    let read = name.ends_with("_test.go") && !name.starts_with(['_', '.']);
                    let at =
                        |file: &Path| crate::code_check::ts::normal(&manifest.dir().join(file));
                    read && (target.probe.as_ref()).is_some_and(|probe| {
                        at(file).parent() == at(probe).parent() && at(file) != at(probe)
                    })
                };
                if name == "go" && target.http_test.as_deref().is_some_and(|f| !beside(f)) {
                    bail!(
                        "[code.go] in {}: `http_test` names no `_test.go` file in the directory of `probe`, such as `../service/http_test.go`: `codegen --code` writes it once, and the probe calls it",
                        shown(&manifest.path)
                    );
                }
                if name != "rust" && target.serde.is_some() {
                    bail!(
                        "[code.{name}] in {}: `serde` is for [code.rust] only",
                        shown(&manifest.path)
                    );
                }
                if name != "go" && target.stores == Some(StoreKind::Sqlc) {
                    bail!(
                        "[code.{name}] in {}: `stores = \"sqlc\"` is for [code.go] only",
                        shown(&manifest.path)
                    );
                }
                if name != "ts" && target.stores == Some(StoreKind::Reylo) {
                    bail!(
                        "[code.{name}] in {}: `stores = \"reylo\"` is for [code.ts] only",
                        shown(&manifest.path)
                    );
                }
                if name != "rust" && target.asynchronous.is_some() {
                    bail!(
                        "[code.{name}] in {}: `async` is for [code.rust] only",
                        shown(&manifest.path)
                    );
                }
                if target.asynchronous == Some(true) && target.adapter.is_some() {
                    bail!(
                        "[code.{name}] in {}: `async` changes the contracts of the domain code, and this table names `adapter`",
                        shown(&manifest.path)
                    );
                }
                if target.pbt.is_none() && (target.pbt_cases.is_some() || target.pbt_seed.is_some())
                {
                    bail!(
                        "[code.{name}] in {}: `pbt_cases` and `pbt_seed` need `pbt`, the property test they set",
                        shown(&manifest.path)
                    );
                }
                if target.pbt_cases == Some(0) {
                    bail!(
                        "[code.{name}] in {}: `pbt_cases` is at least 1; to skip the property test, run `check --code=run --no-pbt`",
                        shown(&manifest.path)
                    );
                }
                if target.pbt.is_some() && (target.adapter.is_some() || target.traces.is_none()) {
                    bail!(
                        "[code.{name}] in {}: `pbt` needs `domain` and `traces`: the property test runs the domain code's harness",
                        shown(&manifest.path)
                    );
                }
                let dir =
                    |p: &Path| crate::code_check::ts::normal(p.parent().unwrap_or(Path::new("")));
                if name == "go"
                    && (target.harness.as_ref()).is_some_and(|h| {
                        dir(h) != dir(target.code_file())
                            || h.to_string_lossy().ends_with("_test.go")
                    })
                {
                    bail!(
                        "[code.go] in {}: `harness` is a file of the package of `domain` that is no `_test.go`: the probe imports both",
                        shown(&manifest.path)
                    );
                }
                if target.serde == Some(true) && target.adapter.is_some() {
                    bail!(
                        "[code.{name}] in {}: `serde` derives on the domain code, and this table names `adapter`",
                        shown(&manifest.path)
                    );
                }
            }
            Ok(manifest)
        }
        _ => bail!(
            "--code needs a [code.rust], [code.go] or [code.ts] table in {}",
            shown(&manifest.path)
        ),
    }
}

fn write_file(path: &Path, text: &str) -> Result<()> {
    write_text(path, text)?;
    eprintln!("wrote {}", shown(path));
    Ok(())
}

/// Writes the `.sql` files of the stores, which are too many to name each.
fn write_statements(dir: &Path, files: &[(PathBuf, String)]) -> Result<()> {
    let mut sql = files.iter().filter(|(path, _)| is_sql(path));
    let Some((first, _)) = sql.next() else {
        return Ok(());
    };
    let count = 1 + sql.count();
    for (path, text) in files {
        write_text(&dir.join(path), text)?;
    }
    let sql = dir.join(sql_dir(first));
    eprintln!("wrote {}: {count} SQL files", shown(&sql));
    if let Some((settings, _)) = files.iter().find(|(path, _)| !is_sql(path)) {
        let settings = dir.join(settings);
        let package = settings.parent().unwrap_or(dir);
        let next = if needed(package, files) {
            ": run `sqlc generate` in its directory, whose Go package the stores are over"
        } else {
            ""
        };
        eprintln!("wrote {}{next}", shown(&settings));
    }
    Ok(())
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    fs::write(path, format!("{text}\n"))
        .with_context(|| format!("failed to write {}", path.display()))
}

/// Says on stderr which updates write a row back as they read it: the generated code returns ok
/// and changes nothing, which is right only for a row the use case touches to lock it.
fn warn_unchanged(generated: &Generated) {
    let found = generated.domain.as_ref().map(|d| d.unchanged_updates());
    for (usecase, entity) in found.into_iter().flatten() {
        eprintln!(
            "warning: `{usecase}` updates `{entity}` but changes no column of it: write `chooses({usecase}, {entity}.<column>)` for a value the caller gives, or `sets(..)` for one the model fixes"
        );
    }
}

/// Says on stderr which columns no line of the model gives a value: the generated code takes no
/// input for one, so it holds the same in every row.
fn warn_unstated(generated: &Generated) {
    for c in generated.domain.iter().flat_map(|d| &d.unstated) {
        let (value, or) = match &c.value {
            None => ("null".to_string(), String::new()),
            Some(lit) => {
                let value = match lit {
                    Lit::Bool(b) => b.to_string(),
                    Lit::Int(n) => n.to_string(),
                    Lit::Enum { value, .. } => value.wire.clone(),
                };
                let or = format!(", or `@default({value})` on the column if that is meant");
                (value, or)
            }
        };
        let creators: Vec<String> = c.usecases.iter().map(|u| format!("`{u}`")).collect();
        eprintln!(
            "warning: `{0}.{1}` is {value} in every row, since no use case writes it (created by {2}): write `chooses(<UseCase>, {0}.{1})` where the caller gives the value{or}",
            c.entity,
            c.column,
            creators.join(", ")
        );
    }
}

/// What the harness of `generated` does not compare (`PortDecl::unchecked`).
fn unchecked(generated: &Generated) -> &[String] {
    generated
        .domain
        .as_ref()
        .and_then(|d| d.port.as_ref())
        .map_or(&[], |p| &p.unchecked[..])
}

/// Writes the traces, then their summary and coverage statement on stderr, with a warning
/// when their BFS stopped at its cap.
fn write_traces(path: &Path, text: &str, traces: &Traces, unchecked: &[String]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))?;
    eprintln!(
        "wrote {}: {} patterns run and {} refused in {} traces, {} calls, {} refused calls, {} interleaved commits{}",
        shown(path),
        traces.patterns,
        traces.refused_patterns,
        traces.traces,
        traces.calls,
        traces.refusals,
        traces.interleavings,
        if traces.complete {
            ""
        } else {
            "; BFS stopped at --conformance-states"
        }
    );
    let subject = shown(path);
    for line in traces.coverage(&subject, unchecked) {
        eprintln!("{line}");
    }
    if let Some(warning) = traces.incomplete(&subject) {
        eprintln!("warning: {warning}");
    }
    Ok(())
}

/// Writes the cases of the HTTP check, then what they cover on stderr.
fn write_http_cases(path: &Path, text: &str, cases: &HttpCases) -> Result<()> {
    fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))?;
    eprintln!("wrote {}: {}", shown(path), cases.summary());
    for line in &cases.coverage {
        eprintln!("  {line}");
    }
    Ok(())
}

/// The first line of a finding's message: a counterexample follows it.
fn first_line(message: &str) -> String {
    message
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}
