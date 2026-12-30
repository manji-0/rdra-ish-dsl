//! `check --code[=fresh|build|run]` (docs/design/code-check.md): does the service code
//! `[code.<lang>]` in rdra.toml names have what the model requires?
//!
//! rdra-ish parses none of the user's code. `fresh` generates every configured file again
//! and compares (by hash for the traces); `build` runs the language's compiler on the probe
//! and maps its errors back to model locations; `run` runs the conformance test the probe
//! holds. A language plugs in through [`Backend`]; the rest is shared.

mod go;
mod ledger;
pub(crate) mod map;
mod rust;
mod schema;
mod service_tests;
pub(crate) mod skeletons;
pub(crate) mod sqlc;
mod test_database;
pub(crate) mod ts;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use rdra_ish_core::project::{CodeTarget, Manifest, StoreDialect};
use rdra_ish_emit::codegen::adapter::{Ran, REPORT};
use rdra_ish_emit::codegen::conformance::replay::{Replayed, Verdict};
use rdra_ish_emit::codegen::conformance::{
    mutants, Mutant, MutantKind, PBT_CASE_END, PBT_REPORT, PBT_RUNS_ENV, PBT_SEED_ENV, READS_OK,
    STORES_OK, TRACES_ENV, UNIMPLEMENTED_REPORT,
};
use rdra_ish_emit::codegen::dto::route_names;
use rdra_ish_emit::codegen::http::{
    HTTP_FAULT, HTTP_NEVER_RAN, HTTP_OK, HTTP_REPORT, HTTP_UNWRITTEN,
};
use rdra_ish_emit::codegen::ir::{ContractDecl, PortMethod};
use rdra_ish_emit::codegen::probe::{ContractIndex, Probe};
use rdra_ish_emit::codegen::unlocked::{open_lists, OpenLists};
use rdra_ish_emit::sql::{kept_obligations, Dialect};

use self::service_tests::TestFile;
use self::test_database::{Container, TestDatabase};
use crate::cli::CodeLevel;
use crate::codegen_cmd::{configured_request, generate, Generated, Loaded, Request};
use crate::generated_file::{check_code, check_traces, stamp, table_settings};
use crate::paths::shown;
use map::{map_messages, CompilerMessage, Finding, Mapping};

/// One finding of the code check, printed as `error[Name]: message` with the model location,
/// the code location, and the fix on the lines under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CodeDiagnostic {
    /// `CodeMissingUseCase_ShipOrder`: a kind and the model name it is about.
    pub name: String,
    pub message: String,
    /// `path:line:col` and what is declared there.
    pub model: Option<String>,
    /// The compiler's or the scanner's location, and its message cut to one line.
    pub code: Option<String>,
    pub fix: Option<String>,
    /// A warning does not fail the check.
    pub warning: bool,
}

impl fmt::Display for CodeDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = if self.warning { "warning" } else { "error" };
        write!(f, "{level}[{}]: {}", self.name, self.message)?;
        for (key, value) in [
            ("model:", &self.model),
            ("code: ", &self.code),
            ("fix:  ", &self.fix),
        ] {
            if let Some(v) = value {
                // A value of several lines keeps them under its first.
                let v = v.replace('\n', "\n         ");
                write!(f, "\n  {key} {v}")?;
            }
        }
        Ok(())
    }
}

/// What a language's backend is given for one `[code.<lang>]` table. The fields the fresh-only
/// backends do not read yet are for the build backends.
#[allow(dead_code)]
pub(crate) struct Target<'a> {
    /// `rust`, `go`, or `ts`.
    pub name: &'static str,
    pub target: &'a CodeTarget,
    pub manifest: &'a Manifest,
    pub request: Request,
    pub generated: Generated,
    /// What its commands get beside the environment.
    pub env: Vec<(String, String)>,
}

impl Target<'_> {
    /// A path of the table, resolved against the directory of rdra.toml.
    pub fn path(&self, path: &Path) -> PathBuf {
        self.manifest.dir().join(path)
    }

    #[allow(dead_code)]
    /// The directory the build runs in and the ledger scans: `root`, else the nearest
    /// directory above `domain` holding a project file of any language.
    pub fn root(&self) -> PathBuf {
        if let Some(root) = &self.target.root {
            return self.path(root);
        }
        let domain = self.path(self.target.code_file());
        let start = domain.parent().map(Path::to_path_buf).unwrap_or_default();
        start
            .ancestors()
            .find(|d| {
                ["Cargo.toml", "go.mod", "package.json", "tsconfig.json"]
                    .iter()
                    .any(|f| d.join(f).is_file())
            })
            .map_or(start.clone(), Path::to_path_buf)
    }
}

/// A language's part of `check --code`: the probe it prints, the compiler it runs, and how
/// it reads the compiler's messages. The rest (freshness, running the command, mapping the
/// messages to use cases, the diagnostics) is shared. The default commands run only for
/// `--code=build` / `--code=run`, and so does a command `rdra.toml` gives in their place
/// (decision 7).
pub(crate) trait Backend {
    /// The probe: its path (relative to rdra.toml) and text with the line map; `None` when
    /// the language has none yet or the table names no `probe`.
    fn probe(&self, _target: &Target<'_>) -> Option<(PathBuf, Probe)> {
        None
    }

    /// The generated files beyond the domain code and the traces that `fresh` compares and
    /// `codegen --code` writes: `(path relative to rdra.toml, stamped text)`. The probe by
    /// default.
    fn extra_files(&self, target: &Target<'_>) -> Vec<(PathBuf, String)> {
        self.probe(target)
            .map(|(path, probe)| (path, stamp(&probe.text, &target.generated.model_hash)))
            .into_iter()
            .collect()
    }

    /// What makes the build see what it does not follow by itself.
    fn before_build(&self, _target: &Target<'_>) {}

    /// The command `build` runs in [`Target::root`] when rdra.toml gives none.
    fn build_command(&self, _target: &Target<'_>) -> Option<Vec<String>> {
        None
    }

    /// The command `run` runs in [`Target::root`] when rdra.toml gives none.
    fn run_command(&self, _target: &Target<'_>) -> Option<Vec<String>> {
        None
    }

    /// The command `run` runs in [`Target::root`] for the tests of the values functions in
    /// `files`; `None` when the language has none.
    fn service_tests_command(
        &self,
        _target: &Target<'_>,
        _files: &[TestFile],
    ) -> Option<Vec<String>> {
        None
    }

    /// Whether the output of a passing [`Backend::service_tests_command`] shows that a test of
    /// `file` ran, not one that is skipped.
    fn ran_a_test_of(&self, _target: &Target<'_>, _file: &TestFile, _output: &str) -> bool {
        false
    }

    /// The command `--code=run --pbt` runs in [`Target::root`]: the model-based property test
    /// the table names (docs/design/pbt-conformance.md), which prints what
    /// [`PBT_REPORT`] describes. `None` when the language has no property test yet; a
    /// finding when the table names none or the model is outside it.
    fn pbt_command(&self, _target: &Target<'_>) -> Option<Result<Vec<String>, CodeDiagnostic>> {
        None
    }

    /// A failed property test's output that says its test library is missing, as a finding.
    fn pbt_setup_failure(&self, _stdout: &str, _stderr: &str) -> Option<CodeDiagnostic> {
        None
    }

    /// What the project lacks for any build of it to say something of use, as a finding in its place.
    fn build_setup_failure(&self, _target: &Target<'_>) -> Option<CodeDiagnostic> {
        None
    }

    /// The compiler's errors in its output.
    fn parse_messages(&self, _stdout: &str, _stderr: &str) -> Vec<CompilerMessage> {
        Vec::new()
    }

    /// The build's output as a person reads it, printed before the findings that map it: by
    /// default all of stdout and stderr (tsc writes its errors to stdout, `go` to stderr).
    fn compiler_output(&self, stdout: &str, stderr: &str) -> String {
        format!("{stdout}{stderr}")
    }

    /// The `code:` line of a failed run: by default the output's last non-empty line; a
    /// language gives the harness's report of the first difference instead.
    fn run_failure(&self, stdout: &str, stderr: &str) -> Option<String> {
        last_line(&format!("{stdout}\n{stderr}"))
    }

    /// The members a message says are missing from a contract, and how many more it only
    /// counts ("and 3 more"): a message missing them all is the contract not implemented.
    fn missing_members(&self, _message: &CompilerMessage) -> Option<(Vec<String>, usize)> {
        None
    }

    /// One finding for a build that fails as a whole, for a cause no use case has (a project
    /// setting): it stands in for the per-use-case findings its messages would give.
    fn build_cause(&self, _messages: &[CompilerMessage]) -> Option<CodeDiagnostic> {
        None
    }

    /// What a message says about the contract it belongs to.
    fn classify(&self, _message: &CompilerMessage) -> Finding {
        Finding::Other
    }

    /// A port method's generated names in this language (Rust `prepare_pay`, `commit_pay`).
    fn method_names(&self, _method: &PortMethod) -> Vec<String> {
        Vec::new()
    }

    /// An entry point's generated names (#335), by its PascalCase name (Rust
    /// `run_create_charge`).
    fn entry_names(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }

    /// The `fix:` line of a contract not implemented, or implemented in part.
    fn implement_hint(&self, contract: &ContractDecl, service: &str, methods: &[&str]) -> String {
        format!(
            "implement {} for {service} ({})",
            contract.name,
            methods.join(", ")
        )
    }
}

/// The probe of `t` in `lang`: the model adapter's when the table names `adapter`, else the
/// contract probe of the domain code.
fn probe_of(
    t: &Target<'_>,
    lang: rdra_ish_emit::codegen::Lang,
    domain: &rdra_ish_emit::codegen::ir::DomainModel,
    binding: &rdra_ish_emit::codegen::ProbeBinding,
) -> Option<Probe> {
    if t.target.adapter.is_some() {
        rdra_ish_emit::codegen::adapter::probe(lang, domain, binding)
    } else {
        rdra_ish_emit::codegen::probe_for(lang, domain, binding)
    }
}

/// The table for a model with nothing that a probe could call yet, such as one of entities alone:
/// it names no probe, nor what the probe alone runs. `None` where there is something to call.
pub(crate) fn without_calls(target: &CodeTarget, generated: &Generated) -> Option<CodeTarget> {
    target.probe.as_ref()?;
    if target.adapter.is_some() {
        return None;
    }
    let port = generated.domain.as_ref()?.port_with_contracts();
    // The skeletons are a service for the use cases with a function alone.
    if port.is_some_and(|port| target.skeletons.is_none() || !port.methods.is_empty()) {
        return None;
    }
    Some(CodeTarget {
        probe: None,
        pbt: None,
        http_test: None,
        run: None,
        ..target.clone()
    })
}

/// `build`: the build command (rdra.toml's, else the backend's) in the root, its errors
/// mapped to use cases; `None` when there is no command.
fn build(backend: &dyn Backend, t: &Target<'_>) -> Option<Result<Stepped>> {
    let command = t
        .target
        .build
        .clone()
        .or_else(|| backend.build_command(t))?;
    if let Some(finding) = backend.build_setup_failure(t) {
        return Some(Ok((vec![finding], Vec::new())));
    }
    backend.before_build(t);
    Some(compile(backend, t, &command).map(|found| (found, Vec::new())))
}

/// What a step found, and the lines it adds to the coverage statement.
type Stepped = (Vec<CodeDiagnostic>, Vec<String>);

/// The calls of a passing run that reached the unimplemented port (docs/design/algebraic-codegen.md,
/// "The unimplemented port"), from the line the harness prints: `<prefix> none`, or `<prefix>
/// <traces> traces stopped; <action> <calls>, ...`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Unimplemented {
    /// Traces stopped at such a call (a refused call does not stop its trace).
    stopped: usize,
    /// Each action, with its calls that reached the stand-in.
    actions: Vec<(String, usize)>,
}

/// The diagnostic of a run some of whose calls reached the unimplemented port, or that did
/// not say: a warning, which `--deny-incomplete` makes an error.
const UNIMPLEMENTED_FINDING: &str = "CodeUnimplemented";

impl Unimplemented {
    /// The last such line of `output`, when it has one.
    fn read(output: &str) -> Option<Unimplemented> {
        let line = output.lines().rev().find_map(|l| {
            l.find(UNIMPLEMENTED_REPORT)
                .map(|at| l[at + UNIMPLEMENTED_REPORT.len()..].trim())
        })?;
        if line == "none" {
            return Some(Unimplemented::default());
        }
        let (stopped, actions) = line.split_once(" traces stopped; ")?;
        let actions = actions
            .split(", ")
            .map(|a| {
                let (name, n) = a.trim().rsplit_once(' ')?;
                Some((name.to_string(), n.parse().ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Unimplemented {
            stopped: stopped.parse().ok()?,
            actions,
        })
    }

    /// Whether a run of one mutant trace left its changed row `row` unchecked: the trace
    /// stopped at such a call, or the row's own call reached the stand-in.
    fn left_unchecked(output: &str, row: &str) -> bool {
        let action = row.split_whitespace().nth(2).unwrap_or_default();
        Unimplemented::read(output)
            .is_some_and(|u| u.stopped > 0 || u.actions.iter().any(|(a, _)| a == action))
    }

    /// The line of the coverage statement and the finding for a run of the generated port's
    /// harness: by use case, from the port's actions (an action the port does not name stands
    /// for itself); nothing when no call reached the stand-in; a `not reported` line and a
    /// finding when the run printed no line to read.
    fn statement(t: &Target<'_>, output: &str) -> (Vec<String>, Vec<CodeDiagnostic>) {
        let finding = |message: String| {
            CodeDiagnostic {
            name: UNIMPLEMENTED_FINDING.to_string(),
            message,
            model: None,
            code: None,
            fix: Some(
                "implement them in place of the unimplemented port's methods; --deny-incomplete fails the check on it"
                    .to_string(),
            ),
            warning: true,
        }
        };
        let Some(u) = Unimplemented::read(output) else {
            return (
                vec![format!(
                    "  unimplemented: not reported: the run command printed no `{}` line",
                    UNIMPLEMENTED_REPORT
                )],
                vec![CodeDiagnostic {
                    fix: Some(
                        "let the run command show the conformance test's output (the default does), so `check --code=run` can tell whether calls reached the unimplemented port; --deny-incomplete fails the check on it"
                            .to_string(),
                    ),
                    ..finding(format!(
                        "[code.{}]: the run printed no `{}` line: whether any call reached the unimplemented port is not known",
                        t.name, UNIMPLEMENTED_REPORT
                    ))
                }],
            );
        };
        if u.actions.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let methods = t
            .generated
            .domain
            .as_ref()
            .and_then(|d| d.port.as_ref())
            .map(|p| p.methods.as_slice())
            .unwrap_or_default();
        let mut usecases: Vec<(String, usize)> = Vec::new();
        for (action, n) in &u.actions {
            let uc = methods
                .iter()
                .find(|m| m.action == *action)
                .map_or(action.as_str(), |m| m.usecase.as_str());
            match usecases.iter_mut().find(|(u, _)| u == uc) {
                Some((_, total)) => *total += n,
                None => usecases.push((uc.to_string(), *n)),
            }
        }
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let calls: usize = usecases.iter().map(|(_, n)| n).sum();
        let names: Vec<&str> = usecases.iter().map(|(u, _)| u.as_str()).collect();
        let line = format!(
            "  unimplemented: {} ({}): {} reached the unimplemented port; {} stopped there",
            plural(names.len(), "use case", "use cases"),
            names.join(", "),
            plural(calls, "call", "calls"),
            plural(u.stopped, "trace", "traces"),
        );
        let each: Vec<String> = usecases
            .iter()
            .map(|(u, n)| format!("{u} ({})", plural(*n, "call", "calls")))
            .collect();
        let message = format!(
            "[code.{}]: the service has not implemented {}: a trace stops at such a call the model runs, so nothing after it is checked, and such a refused call is no refusal",
            t.name,
            each.join(", ")
        );
        (vec![line], vec![finding(message)])
    }
}

/// The line of the coverage statement that says what a passing model adapter ran (#439), from
/// the line its conformance test prints; empty for the generated port, whose test prints none.
fn ran_line(t: &Target<'_>, stdout: &str, stderr: &str) -> Vec<String> {
    if t.target.adapter.is_none() {
        return Vec::new();
    }
    let Some(ran) = Ran::read(&format!("{stdout}\n{stderr}")) else {
        return vec![format!(
            "  ran: not reported: the run command printed no `{}` line",
            REPORT.trim_end()
        )];
    };
    let mut line = format!(
        "  ran: {} traces, {} calls, {} refused calls, {} interleaved commits",
        ran.traces, ran.calls, ran.refusals, ran.interleavings
    );
    if ran.split > 0 {
        line.push_str(&format!(
            "; {} calls made again by prepare and commit",
            ran.split
        ));
    }
    if ran.skipped > 0 {
        line.push_str(&format!(
            "; {} interleavings run as plain calls: the adapter has no prepare and commit, so conditional writes are not checked",
            ran.skipped
        ));
    }
    vec![line]
}

/// `run`: the run command (rdra.toml's, else the backend's) in the root; a failure is one
/// diagnostic with the harness's report ([`Backend::run_failure`]), else the output's last
/// line. `None` when there is no command.
fn run_step(backend: &dyn Backend, t: &Target<'_>) -> Option<Result<Stepped>> {
    let command = t.target.run.clone().or_else(|| backend.run_command(t))?;
    Some((|| {
        if let Some((_, traces)) = &t.generated.traces {
            eprintln!(
                "running the model's {} calls and {} refused ones on the service: {}",
                traces.calls,
                traces.refusals,
                command.join(" ")
            );
            if traces.calls > MANY_CALLS {
                eprintln!("  so many calls take minutes over a database; a smaller `conformance_states` makes fewer");
            }
        }
        let (ok, stdout, stderr) = execute(t, &command, None, &[])?;
        if ok {
            let mut lines = ran_line(t, &stdout, &stderr);
            let mut found = Vec::new();
            // The generated port's harness says which calls reached the unimplemented port;
            // a model adapter has none.
            if t.target.adapter.is_none() && t.generated.traces.is_some() {
                let (more, findings) = Unimplemented::statement(t, &format!("{stdout}\n{stderr}"));
                lines.extend(more);
                found.extend(findings);
                if t.target.skeletons.is_some() {
                    lines.push(if format!("{stdout}\n{stderr}").contains(STORES_OK) {
                        "  stores: each tried by itself (columns, lookups, writes to a changed row, rollback)".to_string()
                    } else {
                        "  stores: not tried by themselves: the run printed no result of it".to_string()
                    });
                    let all = format!("{stdout}\n{stderr}");
                    let called = all
                        .split_once(READS_OK)
                        .and_then(|(_, rest)| rest.lines().next());
                    if let Some(covers) = called {
                        lines.push(format!("  reads: {covers} declared reads called on rows made for each (conditions, sort, pages, totals)"));
                    }
                }
                match http_lines(t, &format!("{stdout}\n{stderr}")) {
                    Some(said) => {
                        found.extend(said.iter().find_map(|line| never_ran(t, line)));
                        lines.extend(said);
                    }
                    None => found.push(no_http_result(t)),
                }
                found.extend(no_http_call(t));
            }
            return Ok((found, lines));
        }
        // The whole output first: the diagnostic quotes one line of it.
        eprint!("{stdout}");
        eprint!("{stderr}");
        Ok((
            vec![run_diagnostic(backend, &command, &stdout, &stderr)],
            Vec::new(),
        ))
    })())
}

/// The lines of the coverage statement on the HTTP check: what the run says it sent, and what the
/// cases do not cover. `None` when the run says nothing of a check that the table asks for.
fn http_lines(t: &Target<'_>, output: &str) -> Option<Vec<String>> {
    let Some((_, cases)) = &t.generated.http else {
        return Some(Vec::new());
    };
    let said = |mark: &str| {
        let (_, rest) = output.split_once(mark)?;
        rest.lines().next().map(|l| l.trim().to_string())
    };
    let sent =
        said(HTTP_OK).or_else(|| said(HTTP_UNWRITTEN).map(|why| format!("not run: {why}")))?;
    let covers = cases.coverage.iter().map(|line| format!("    {line}"));
    let said = std::iter::once(format!("  http: {sent}")).chain(covers);
    Some(said.collect())
}

/// The finding for a run that passed and says nothing of the HTTP check: Node ends with 0 when all
/// it still has is a promise that nothing settles.
fn no_http_result(t: &Target<'_>) -> CodeDiagnostic {
    CodeDiagnostic {
        name: "CodeConformance".to_string(),
        message: format!(
            "[code.{}]: the run ended before the HTTP check printed its result",
            t.name
        ),
        model: None,
        code: None,
        fix: Some(
            "look for an `await` that never ends in the service or its test database, and for a process that ends itself; a `run` command of the table has to print what the test prints"
                .to_string(),
        ),
        warning: false,
    }
}

const UNCALLED_FINDING: &str = "CodeHttpUncalled";

/// The finding for a table with `http_test` whose model has no API that the check can call.
fn no_http_call(t: &Target<'_>) -> Option<CodeDiagnostic> {
    let (_, cases) = t.generated.http.as_ref()?;
    (cases.called == 0).then(|| CodeDiagnostic {
        name: UNCALLED_FINDING.to_string(),
        message: format!(
            "[code.{}]: `http_test` is set, and the HTTP check can call none of the {} APIs, so no handler is checked",
            t.name, cases.apis
        ),
        model: None,
        code: None,
        fix: Some(
            "add what the `no call of` lines of the coverage name, such as a maps_field; --deny-incomplete fails the check on it"
                .to_string(),
        ),
        warning: true,
    })
}

const NEVER_RAN_FINDING: &str = "CodeHttpNeverRan";

/// The finding for `line`, the result of the HTTP check, where it names an API of which no call
/// ran: a handler that refuses every request passes so.
fn never_ran(t: &Target<'_>, line: &str) -> Option<CodeDiagnostic> {
    let (_, rest) = line.split_once(HTTP_NEVER_RAN)?;
    let apis = rest.split(';').next().unwrap_or(rest);
    Some(CodeDiagnostic {
        name: NEVER_RAN_FINDING.to_string(),
        message: format!(
            "[code.{}]: no call ran of {apis}: the service refused each one that the model runs, as it may for a value it picks itself, so what the handler does with them is not checked",
            t.name
        ),
        model: None,
        code: None,
        fix: Some(
            "see whether the handler refuses them all by mistake; where it is right to, such as for a total past a limit, make the service accept some of the rows and values of the calls; --deny-incomplete fails the check on it"
                .to_string(),
        ),
        warning: true,
    })
}

/// The calls past which a run over a database is no longer a matter of seconds, at 2 to 5 ms each.
const MANY_CALLS: usize = 20_000;

/// The diagnostic of a failed run: the command, and the `code:` line its backend reads.
fn run_diagnostic(
    backend: &dyn Backend,
    command: &[String],
    stdout: &str,
    stderr: &str,
) -> CodeDiagnostic {
    CodeDiagnostic {
        name: "CodeConformance".to_string(),
        message: format!(
            "the service does not conform to the model's traces (`{}`)",
            command.join(" ")
        ),
        model: None,
        code: backend.run_failure(stdout, stderr),
        fix: None,
        warning: false,
    }
}

/// Runs `command` in the target's root: whether it succeeded, its stdout and stderr. With
/// `traces`, the probe's conformance test reads them in place of its traces file
/// ([`TRACES_ENV`]); without, the variable is cleared, so a value in the environment never
/// stands in for the real traces.
fn execute(
    t: &Target<'_>,
    command: &[String],
    traces: Option<&Path>,
    env: &[(&str, &str)],
) -> Result<(bool, String, String)> {
    let (program, args) = command
        .split_first()
        .context("an empty command in [code]")?;
    let root = t.root();
    let mut cmd = Command::new(program);
    match traces {
        Some(path) => cmd.env(TRACES_ENV, path),
        None => cmd.env_remove(TRACES_ENV),
    };
    let output = cmd
        .envs(t.env.iter().map(|(k, v)| (k, v)))
        .envs(env.iter().copied())
        .args(args)
        .current_dir(&root)
        .output()
        .with_context(|| format!("failed to run `{}` in {}", command.join(" "), shown(&root)))?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

/// Runs the build command and maps its errors; a failure with no error the backend reads is
/// one `CodeBuildFailed`.
fn compile(
    backend: &dyn Backend,
    t: &Target<'_>,
    command: &[String],
) -> Result<Vec<CodeDiagnostic>> {
    let (ok, stdout, stderr) = execute(t, command, None, &[])?;
    let messages = backend.parse_messages(&stdout, &stderr);
    if ok && messages.is_empty() {
        return Ok(Vec::new());
    }
    // The whole output first: the findings quote it.
    eprint!("{}", backend.compiler_output(&stdout, &stderr));
    if !ok && messages.is_empty() {
        return Ok(vec![CodeDiagnostic {
            name: "CodeBuildFailed".to_string(),
            message: format!(
                "`{}` failed with no error rdra-ish reads",
                command.join(" ")
            ),
            model: None,
            code: None,
            fix: None,
            warning: false,
        }]);
    }
    let probe = backend.probe(t);
    let port = t.generated.domain.as_ref().and_then(|d| d.port.as_ref());
    let empty = Probe::default();
    let (probe_file, probe) = match &probe {
        Some((path, probe)) => (path.as_path(), probe),
        None => (Path::new(""), &empty),
    };
    let index = port.map_or_else(ContractIndex::default, |p| {
        ContractIndex::new(p, |m| backend.method_names(m))
            .with_entries(p, |e| backend.entry_names(&e.name))
    });
    let functions = match (t.generated.domain.as_ref(), port, lang_of(t.name)) {
        (Some(domain), Some(p), Some(lang)) => ContractIndex::of_functions(domain, p, |name| {
            rdra_ish_emit::codegen::function_name(lang, name)
        }),
        _ => ContractIndex::default(),
    };
    // The compiler's paths are relative to the root it ran in; the check shows paths relative
    // to the working directory.
    let root = t.root();
    let shown_file = |file: &str| shown(&root.join(file));
    let source_line = |msg: &CompilerMessage| {
        let text = std::fs::read_to_string(root.join(&msg.file)).ok()?;
        text.lines()
            .nth(msg.line.checked_sub(1)?)
            .map(str::to_string)
    };
    let table = format!("[code.{}]", t.name);
    // The sites are relative to rdra.toml, as the generated text has them; the diagnostics
    // show them as the other paths of the check are shown.
    let contracts: Vec<ContractDecl> = port
        .map(|p| p.contracts.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|mut c| {
            c.site = c.site.map(|s| rebase_site(t, &s));
            c
        })
        .collect();
    let mapping = Mapping {
        probe_file,
        probe,
        index: &index,
        contracts: &contracts,
        service: t.target.service.as_deref().unwrap_or("the service"),
        shown: &shown_file,
        functions: &functions,
        table: &table,
        source_line: &source_line,
    };
    Ok(map_messages(&messages, &mapping, backend))
}

/// The language of the `[code.<name>]` table.
fn lang_of(name: &str) -> Option<rdra_ish_emit::codegen::Lang> {
    use rdra_ish_emit::codegen::Lang;
    match name {
        "rust" => Some(Lang::Rust),
        "go" => Some(Lang::Go),
        "ts" => Some(Lang::TypeScript),
        _ => None,
    }
}

/// The last non-empty line of `out`, trimmed.
fn last_line(out: &str) -> Option<String> {
    out.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
}

/// The harness's report in the output of a failed run: the text after
/// `rdra-ish conformance: ` (the last one, when a run prints several), with the `model only:`
/// and `store only:` lines under it, one per row that differs, or the other faults of the HTTP
/// check.
pub(crate) fn harness_report(out: &str) -> Option<String> {
    let mark = "rdra-ish conformance: ";
    // A fault of the HTTP check quotes the service, which may say anything.
    let rest = match out.find(HTTP_REPORT) {
        Some(at) => &out[at + mark.len()..],
        // What passed before the failure is no report of it.
        None => (out
            .rmatch_indices(mark)
            .map(|(at, _)| &out[at + mark.len()..]))
        .find(|rest| {
            !["ok ", "unimplemented:"]
                .iter()
                .any(|s| rest.starts_with(s))
        })?,
    };
    let mut lines = rest.lines();
    let mut report = lines.next()?.trim_end().to_string();
    for line in lines {
        let line = line.trim();
        if ["model only: ", "store only: ", HTTP_FAULT]
            .iter()
            .any(|s| line.starts_with(s))
        {
            report.push_str("\n  ");
            report.push_str(line);
        } else {
            break;
        }
    }
    Some(report)
}

/// A panic in the output of a failed run, when the harness reported none: Rust's
/// `panicked at <file>:<line>:<col>:` with the message under it, Go's `panic: <message>` with
/// the function that panicked and its line, or a JavaScript error Node threw. `None` when
/// nothing panicked.
pub(crate) fn panic_report(out: &str) -> Option<String> {
    let lines: Vec<&str> = out.lines().collect();
    // Rust: "thread '..' panicked at src/x.rs:3:5:" then the message.
    if let Some(i) = lines.iter().position(|l| l.contains(" panicked at ")) {
        let (_, at) = lines[i].split_once(" panicked at ")?;
        let message = lines.get(i + 1).map_or("", |l| l.trim());
        return Some(format!(
            "the service panicked at {}: {message}",
            at.trim_end_matches(':')
        ));
    }
    // Go: "panic: <message>", and under "panic(" the frame that panicked: its function, then
    // its file and line.
    if let Some(i) = lines.iter().position(|l| l.starts_with("panic: ")) {
        let message = lines[i].trim_start_matches("panic: ").trim();
        let frame = lines
            .iter()
            .skip(i)
            .position(|l| l.starts_with("panic("))
            .and_then(|p| {
                let func = lines.get(i + p + 2)?.trim();
                // Its arguments are addresses.
                let func = func.rsplit_once('(').map_or(func, |(f, _)| f);
                let file = lines.get(i + p + 3)?.trim();
                let file = file.split(" +0x").next().unwrap_or(file);
                Some(format!(" in {func} at {file}"))
            })
            .unwrap_or_default();
        return Some(format!("the service panicked{frame}: {message}"));
    }
    // Node: an uncaught error is a line "<Name>Error: <message>" (or "Error [CODE]: ..")
    // followed by its stack, whose first frame is the place it was thrown.
    let i = lines.iter().position(|l| {
        let head = l.split([':', ' ']).next().unwrap_or("");
        head.ends_with("Error")
            && head.chars().all(|c| c.is_ascii_alphanumeric())
            && l.contains(": ")
    })?;
    let at = lines
        .get(i + 1)
        .map(|l| l.trim())
        .filter(|l| l.starts_with("at "))
        .map(|l| format!(" {l}"))
        .unwrap_or_default();
    Some(format!("the service threw{at}: {}", lines[i].trim()))
}

/// Whether two paths name one file, compared as written and as resolved.
fn same_path(a: &Path, b: &Path) -> bool {
    a == b || matches!((dunce::canonicalize(a), dunce::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// A site `path:line:col` relative to rdra.toml, as the check shows paths.
fn rebase_site(t: &Target<'_>, site: &str) -> String {
    let mut parts = site.rsplitn(3, ':');
    let (Some(col), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return site.to_string();
    };
    format!("{}:{line}:{col}", shown(&t.path(Path::new(path))))
}

/// The files beyond the code and the traces of one `[code.<lang>]` table, as `codegen --code`
/// writes them: `(path relative to rdra.toml, text)`.
pub(crate) struct Extra {
    /// Written on every run.
    pub generated: Vec<(PathBuf, String)>,
    /// The `.sql` files of the stores, written on every run too.
    pub sql: Vec<(PathBuf, String)>,
    /// The skeletons: written where there is no file, and their owner's after that.
    pub once: Vec<(PathBuf, String)>,
}

pub(crate) fn extra_files(
    name: &'static str,
    target: &CodeTarget,
    manifest: &Manifest,
    request: Request,
    generated: Generated,
) -> Result<(Extra, Generated)> {
    let t = Target {
        name,
        target,
        manifest,
        request,
        generated,
        env: Vec::new(),
    };
    let extra = Extra {
        generated: generated_extra(backend(name).as_ref(), &t),
        sql: skeletons::sql(&t),
        once: skeletons::once(&t)
            .into_iter()
            .map(|(path, s)| (path, s.text.trim_end().to_string()))
            .collect(),
    };
    apart(
        &t,
        (extra.generated.iter().chain(&extra.sql).chain(&extra.once)).map(|(p, _)| p.as_path()),
    )?;
    Ok((extra, t.generated))
}

/// Refuses a table that gives two of its files one path: a name in it can be one that another
/// file of the directory has. `written`: the files beyond the code, the harness and the traces.
fn apart<'p>(t: &Target<'p>, written: impl Iterator<Item = &'p Path>) -> Result<()> {
    let named = (std::iter::once(t.target.code_file()))
        .chain(t.target.harness.as_deref())
        .chain(t.target.traces.as_deref());
    let mut taken = std::collections::BTreeSet::new();
    let named = named.chain(written).map(Path::to_path_buf);
    for path in named.chain(t.target.http_cases()) {
        let path = go::normalize(&t.path(&path));
        if !taken.insert(path.clone()) {
            bail!(
                "[code.{}] in {}: two of the files it generates are {}: name another file, or another directory, for one of them",
                t.name,
                shown(&t.manifest.path),
                shown(&path)
            );
        }
    }
    Ok(())
}

/// The backend's extra files, the DTOs, and the one of the skeletons' directory that is
/// generated.
fn generated_extra(backend: &dyn Backend, t: &Target<'_>) -> Vec<(PathBuf, String)> {
    let mut extra = backend.extra_files(t);
    extra.extend(t.target.dto.clone().zip(t.generated.dto.clone()));
    extra.extend(skeletons::generated(t));
    extra
}

/// A level past `fresh`: [`build`] or [`run_step`].
type Step = fn(&dyn Backend, &Target<'_>) -> Option<Result<Stepped>>;

/// A language with no build or run check yet: `fresh` only.
struct FreshOnly;
impl Backend for FreshOnly {}

fn backend(name: &str) -> Box<dyn Backend> {
    match name {
        "rust" => Box::new(rust::Rust),
        "ts" => Box::new(ts::TypeScript),
        "go" => Box::new(go::GoBackend::default()),
        _ => Box::new(FreshOnly),
    }
}

/// The coverage statement of the traces `t` ran, and a finding when they are not complete: a
/// warning, or an error with `deny_incomplete`.
fn coverage(t: &Target<'_>, deny_incomplete: bool) -> (Vec<String>, Option<CodeDiagnostic>) {
    let Some((_, traces)) = &t.generated.traces else {
        return (Vec::new(), None);
    };
    let subject = format!("[code.{}]", t.name);
    let unchecked = t
        .generated
        .domain
        .as_ref()
        .and_then(|d| d.port.as_ref())
        .map(|p| p.unchecked.clone())
        .unwrap_or_default();
    let finding = traces.incomplete(&subject).map(|message| CodeDiagnostic {
        name: "CodeCoverageIncomplete".to_string(),
        message,
        model: None,
        code: None,
        fix: Some(format!(
            "{}{}",
            if traces.complete {
                "the statement's `untried refusals` and `never run` lines name what no trace checks: check it by other means".to_string()
            } else {
                format!(
                    "raise `conformance_states` in [code.{}] of rdra.toml and run `codegen --code` again",
                    t.name
                )
            },
            if deny_incomplete {
                ""
            } else {
                "; --deny-incomplete fails the check on it"
            }
        )),
        warning: !deny_incomplete,
    });
    (traces.coverage(&subject, &unchecked), finding)
}

/// How many mutant traces of each kind the self-check of `--code=run` runs, and the seed
/// that picks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SelfCheck {
    pub per_kind: usize,
    pub seed: u64,
}

/// The self-check of a run that passed (#439): the run command again on mutant traces, each
/// wrong at its last row, which a run of the harness on them fails at that row. The line of
/// the coverage statement, and a `CodeMutantSurvived` per mutant that did not fail there.
fn self_check(
    backend: &dyn Backend,
    t: &Target<'_>,
    how: SelfCheck,
) -> Result<(Vec<String>, Vec<CodeDiagnostic>)> {
    let (Some((text, traces)), Some(command)) = (
        &t.generated.traces,
        t.target.run.clone().or_else(|| backend.run_command(t)),
    ) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let set = mutants(
        text,
        &traces.one_row,
        &traces.guards,
        how.per_kind,
        how.seed,
    );
    let dir = std::env::temp_dir().join(format!(
        "rdra-ish-mutants-{}-{}",
        std::process::id(),
        t.name
    ));
    std::fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let mut survivors = Vec::new();
    // Mutants whose trace stopped at an unimplemented call before its changed row: the run
    // passed without reaching the row, which says nothing of the service.
    let mut unreached = 0usize;
    let result = (|| -> Result<()> {
        for (i, m) in set.mutants.iter().enumerate() {
            let path = dir.join(format!("{i}-{}.txt", m.kind.name()));
            std::fs::write(&path, &m.text)
                .with_context(|| format!("failed to write {}", path.display()))?;
            let (ok, stdout, stderr) = execute(t, &command, Some(&path), &[])?;
            let at = format!("traces line {}:", m.line);
            if !ok && format!("{stdout}\n{stderr}").contains(&at) {
                continue;
            }
            if ok && Unimplemented::left_unchecked(&format!("{stdout}\n{stderr}"), &m.now) {
                unreached += 1;
                continue;
            }
            let what = if ok {
                "the run passed".to_string()
            } else {
                format!(
                    "the run failed elsewhere: {}",
                    backend.run_failure(&stdout, &stderr).unwrap_or_default()
                )
            };
            survivors.push((m, what));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result?;
    // A run that fails no mutant of the harness's own kinds runs no harness on them, so an
    // absent row passing says nothing of the service then.
    let pipeline = set
        .mutants
        .iter()
        .filter(|m| m.kind != MutantKind::AbsentRow)
        .count();
    let harness_runs = survivors
        .iter()
        .filter(|(m, _)| m.kind != MutantKind::AbsentRow)
        .count()
        < pipeline;
    let total = set.mutants.len();
    let survivors: Vec<CodeDiagnostic> = survivors
        .into_iter()
        .map(|(m, what)| survived(m, &command, what, harness_runs))
        .collect();
    let mut line = format!(
        "  self-check: {} of {total} mutant traces failed at their changed row (seed {})",
        total - survivors.len() - unreached,
        how.seed
    );
    let guards: Vec<&str> = set
        .mutants
        .iter()
        .filter_map(|m| m.guard.as_deref())
        .collect();
    if !guards.is_empty() {
        line.push_str(&format!("; guard-removed mutants: {}", guards.join(", ")));
    }
    if unreached > 0 {
        line.push_str(&format!(
            "; {unreached} left unchecked by a call that reached the unimplemented port"
        ));
    }
    for (kind, why) in &set.none {
        line.push_str(&format!("; no {}: {why}", kind.name()));
    }
    Ok((vec![line], survivors))
}

/// The property test of one table at `--code=run`: the number of generated cases and the seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PbtRun {
    pub runs: usize,
    pub seed: u32,
}

/// The number of generated cases when neither `--pbt=N` nor `pbt_cases` gives one.
pub(crate) const PBT_DEFAULT_CASES: usize = 200;

/// Which tables' property tests `--code=run` runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PbtMode {
    /// `--no-pbt`: none.
    Off,
    /// The default: each table that names a `pbt` file; the others run their traces alone.
    Named,
    /// `--pbt`: every table, and a table without one is a finding.
    Every,
}

/// What the command line asks of the property tests: the mode, and the number of cases and
/// the seed, which override the table's `pbt_cases` and `pbt_seed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PbtAsk {
    pub mode: PbtMode,
    pub runs: Option<usize>,
    pub seed: Option<u32>,
}

impl PbtAsk {
    /// The property test `table` runs, if any: the flag, else the table's key, else the default.
    pub(crate) fn for_table(&self, table: &CodeTarget) -> Option<PbtRun> {
        match self.mode {
            PbtMode::Off => return None,
            PbtMode::Named if table.pbt.is_none() => return None,
            PbtMode::Named | PbtMode::Every => {}
        }
        Some(PbtRun {
            runs: self.runs.or(table.pbt_cases).unwrap_or(PBT_DEFAULT_CASES),
            seed: self.seed.or(table.pbt_seed).unwrap_or(0),
        })
    }
}

/// A failing case in a property test's output: the seed and what failed, from the line
/// `rdra-ish pbt: a generated case fails (seed <seed>): <why>`, and the case, from the heredoc
/// after it (docs/design/pbt-conformance.md, [`PBT_REPORT`]).
#[derive(Clone, Debug, PartialEq, Eq)]
struct FailingCase {
    seed: String,
    why: String,
    case: String,
}

impl FailingCase {
    fn read(out: &str) -> Option<FailingCase> {
        let head = format!("{PBT_REPORT} a generated case fails (seed ");
        let at = out.find(&head)?;
        let rest = &out[at + head.len()..];
        let (seed, rest) = rest.split_once("): ")?;
        // The first line, and the lines indented under it (`model only:`, `store only:`).
        let mut lines = rest.split_inclusive('\n');
        let mut why = lines.next()?.trim_end().to_string();
        let mut rest: Vec<&str> = Vec::new();
        for l in lines.by_ref() {
            if !l.starts_with([' ', '\t']) {
                rest.push(l);
                break;
            }
            why.push('\n');
            why.push_str(l.trim_end());
        }
        rest.extend(lines);
        let rest: String = rest.concat();
        let start = format!("<<'{PBT_CASE_END}'\n");
        let (_, rest) = rest.split_once(start.as_str())?;
        let end = rest
            .split_inclusive('\n')
            .position(|l| l.trim_end() == PBT_CASE_END)?;
        let case: String = rest.split_inclusive('\n').take(end).collect();
        Some(FailingCase {
            seed: seed.to_string(),
            why,
            case,
        })
    }
}

/// `--pbt` on a table whose traces passed: the property test the backend runs, with `how`'s
/// number of cases and seed. A failing case is replayed through the model's step relation, as
/// `codegen --replay` does, and its finding says whether the service, the generated core, or
/// the generator is wrong; the case and the command that replays it are printed on stderr.
/// `None` when the language has no property test.
fn pbt_step(
    backend: &dyn Backend,
    t: &Target<'_>,
    how: PbtRun,
    loaded: &Loaded,
    inputs: &[PathBuf],
) -> Option<Result<Stepped>> {
    let command = match backend.pbt_command(t)? {
        Ok(command) => command,
        Err(finding) => return Some(Ok((vec![finding], Vec::new()))),
    };
    // Built as (statement lines, findings), returned as a step's (findings, lines).
    let run = || -> Result<(Vec<String>, Vec<CodeDiagnostic>)> {
        let runs = how.runs.to_string();
        let seed = how.seed.to_string();
        let env = [(PBT_RUNS_ENV, runs.as_str()), (PBT_SEED_ENV, seed.as_str())];
        let (ok, stdout, stderr) = execute(t, &command, None, &env)?;
        let all = format!("{stdout}\n{stderr}");
        let shown_command = command.join(" ");
        if ok {
            let passed = all.lines().find_map(|l| {
                l.find(PBT_REPORT)
                    .and_then(|at| l[at + PBT_REPORT.len()..].trim().strip_prefix("ok "))
            });
            return Ok(match passed {
                Some(what) => (
                    vec![format!(
                        "  pbt: {what}: no difference from the model port"
                    )],
                    Vec::new(),
                ),
                None => (
                    vec!["  pbt: not reported".to_string()],
                    vec![CodeDiagnostic {
                        name: "CodePbtError".to_string(),
                        message: format!(
                            "[code.{}]: `{shown_command}` passed and printed no `{PBT_REPORT} ok` line",
                            t.name
                        ),
                        model: None,
                        code: last_line(&all),
                        fix: None,
                        warning: false,
                    }],
                ),
            });
        }
        if let Some(finding) = backend.pbt_setup_failure(&stdout, &stderr) {
            return Ok((Vec::new(), vec![finding]));
        }
        let Some(failing) = FailingCase::read(&all) else {
            eprint!("{stdout}");
            eprint!("{stderr}");
            return Ok((
                Vec::new(),
                vec![CodeDiagnostic {
                    name: "CodePbtError".to_string(),
                    message: format!(
                        "[code.{}]: `{shown_command}` failed with no generated case to replay",
                        t.name
                    ),
                    model: None,
                    code: backend.run_failure(&stdout, &stderr),
                    fix: None,
                    warning: false,
                }],
            ));
        };
        let replayed = crate::codegen_cmd::replay(loaded, &failing.case)?;
        let (word, _) = crate::codegen_cmd::verdict_words(replayed.verdict);
        let replay_command = format!(
            "rdra-ish codegen {} --replay - <<'{PBT_CASE_END}'\n{}{PBT_CASE_END}",
            inputs
                .iter()
                .map(|p| crate::next::shell_word(&p.display().to_string()))
                .collect::<Vec<_>>()
                .join(" "),
            failing.case
        );
        eprintln!(
            "[code.{}] pbt: a generated case fails (seed {}). It replays through the model, which says `{word}`, with:\n{replay_command}",
            t.name, failing.seed
        );
        let (line, finding) = pbt_finding(t.name, failing, &replayed);
        Ok((vec![line], vec![finding]))
    };
    Some(run().map(|(lines, found)| (found, lines)))
}

/// The statement line and the finding of a failing generated case of the table `table`, by
/// the verdict of its replay through the model: `service` is the service's fault; `core` and
/// `outside` are rdra-ish's, and fail the run too, since it then shows nothing of the service.
fn pbt_finding(table: &str, failing: FailingCase, replayed: &Replayed) -> (String, CodeDiagnostic) {
    let (word, _) = crate::codegen_cmd::verdict_words(replayed.verdict);
    let printed = "the case and the `codegen --replay` command that replays it are printed above";
    let (name, message, fix) = match replayed.verdict {
        Verdict::Service => (
            "CodePbtService",
            "the model agrees with every step of it, so the service is wrong",
            format!("make the service pass the case: {printed}"),
        ),
        Verdict::Core => (
            "CodePbtCore",
            "the model disagrees with the model port's answer, so the generated core or the model port is wrong: a bug in rdra-ish's generator, not in the service",
            format!("report it to rdra-ish with the case; {printed}"),
        ),
        Verdict::Outside => (
            "CodePbtOutside",
            "the model cannot hold the case, so the property test's generator made a case outside the model: a bug in rdra-ish's generator; whether the service is wrong there is not known",
            format!("report it to rdra-ish with the case; {printed}"),
        ),
    };
    (
        format!(
            "  pbt: a generated case fails (seed {}); replayed through the model: {word}",
            failing.seed
        ),
        CodeDiagnostic {
            name: name.to_string(),
            message: format!(
                "[code.{table}]: a generated case fails (seed {}), and {message}",
                failing.seed
            ),
            model: Some(replayed.lines.join("\n")).filter(|l| !l.is_empty()),
            code: Some(failing.why),
            fix: Some(fix),
            warning: false,
        },
    )
}

/// The error of a mutant the run did not fail at its changed row.
fn survived(m: &Mutant, command: &[String], what: String, harness_runs: bool) -> CodeDiagnostic {
    let fix = match m.kind {
        MutantKind::AbsentRow if harness_runs => "the service must look the row up by the id it is given and refuse a call on a row that does not exist".to_string(),
        _ => format!(
            "`{}` must run the probe's conformance test on the traces {TRACES_ENV} names, and fail when it fails",
            command.join(" ")
        ),
    };
    CodeDiagnostic {
        name: "CodeMutantSurvived".to_string(),
        message: format!(
            "the run did not fail the {} mutant of traces line {} at its changed row: `{}` became `{}`, which the model never does",
            m.guard.as_ref().map_or_else(
                || m.kind.name().to_string(),
                |g| format!("{} ({g})", m.kind.name())
            ),
            m.was.0,
            m.was.1,
            m.now
        ),
        model: None,
        code: Some(what),
        fix: Some(fix),
        warning: false,
    }
}

/// A table whose `dto` has the routes of the model's APIs, while no file of the service calls the
/// function that lists them: nothing then says that the service serves each.
struct Unrouted {
    table: &'static str,
    function: &'static str,
    dto: PathBuf,
}

impl Unrouted {
    fn of(t: &Target<'_>) -> Option<Self> {
        let function = route_names(t.request.lang)[2];
        let has_apis = t.generated.dto.as_ref()?.contains(function);
        has_apis.then_some(Self {
            table: t.name,
            function,
            dto: t.path(t.target.dto.as_ref()?),
        })
    }

    fn routed_by(&self, file: &Path, text: &str) -> bool {
        let extension = match self.table {
            "rust" => "rs",
            other => other,
        };
        file.extension().is_some_and(|e| e == extension)
            && text.contains(&format!("{}(", self.function))
    }

    fn finding(&self) -> CodeDiagnostic {
        CodeDiagnostic {
            name: "CodeRoutesUnchecked".to_string(),
            message: format!(
                "[code.{}]: nothing checks that the service has a route for each API of the model",
                self.table
            ),
            model: None,
            code: None,
            fix: Some(format!(
                "make the routes with `{}` of {}: it takes a handler for each API, so one that is missing does not compile",
                self.function,
                shown(&self.dto)
            )),
            warning: true,
        }
    }
}

/// What the hand-written code of a table reads in a use case's transaction that no lock keeps as it
/// is: over PostgreSQL alone, whose transactions run beside each other, and while `db` leaves them
/// at a level that finds no such conflict.
struct Unlocked {
    table: &'static str,
    extension: &'static str,
    db: PathBuf,
    lists: Vec<OpenLists>,
    found: Vec<String>,
}

impl Unlocked {
    fn of(t: &Target<'_>) -> Option<Self> {
        if t.target.database() != Some(StoreDialect::Postgres) {
            return None;
        }
        let extension = match t.name {
            "rust" => "rs",
            other => other,
        };
        let dir = t.path(t.target.skeletons.as_ref()?);
        let db = dir.join(format!("db.{extension}"));
        let settings = std::fs::read_to_string(&db).unwrap_or_default();
        if dense(&settings).to_lowercase().contains("serializable") {
            return None;
        }
        Some(Self {
            table: t.name,
            extension,
            db,
            lists: open_lists(t.request.lang, t.generated.domain.as_ref()?),
            found: Vec::new(),
        })
    }

    fn read(&mut self, file: &Path, text: &str) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let tests = [".test.", ".spec.", "_test."];
        if file.extension().is_none_or(|e| e != self.extension)
            || tests.iter().any(|t| name.contains(t))
        {
            return;
        }
        let code = dense(text);
        let run: Vec<&OpenLists> = (self.lists.iter())
            .filter(|l| l.runs.iter().any(|run| calls(&code, run)))
            .collect();
        // Where a file runs several use cases, a list that one of them locks may be read in that one.
        let Some((first, others)) = run.split_first() else {
            return;
        };
        let open = (first.calls.iter())
            .filter(|call| others.iter().all(|l| l.calls.contains(call)))
            .filter(|call| calls(&code, call));
        let file = shown(file);
        (self.found).extend(open.map(|call| format!("{file}: {call}..)")));
    }

    fn finding(mut self) -> Option<CodeDiagnostic> {
        self.found.sort();
        self.found.dedup();
        let (reads, keeps) = match self.found.len() {
            0 => return None,
            1 => ("a list is", "it"),
            _ => ("lists are", "them"),
        };
        Some(CodeDiagnostic {
            name: "CodeReadUnlocked".to_string(),
            message: format!(
                "[code.{}]: {reads} read in the transaction of a use case, and no lock keeps new rows out of {keeps}: a call at the same time can add one before this one commits",
                self.table
            ),
            model: None,
            code: Some(self.found.join("\n")),
            fix: Some(format!(
                "where the use case decides on it, state the rule as a condition of the model, whose rows the stores lock, or run every transaction of the service at SERIALIZABLE in {}; where a row more or less changes nothing, leave it",
                shown(&self.db)
            )),
            warning: true,
        })
    }
}

/// `text` without its comment lines, and with no white space but between two words: a call can be
/// split over lines.
fn dense(text: &str) -> String {
    let code = (text.lines().map(str::trim_start))
        .filter(|l| !["//", "/*", "* ", "*/"].iter().any(|c| l.starts_with(c)));
    let mut out = String::new();
    for word in code.flat_map(str::split_whitespace) {
        if out.ends_with(in_name) && word.starts_with(in_name) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn in_name(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphanumeric()
}

/// Whether `code` has `call` as a name of its own, not as the end of a longer one.
fn calls(code: &str, call: &str) -> bool {
    (code.match_indices(call)).any(|(at, _)| !code[..at].ends_with(in_name))
}

/// Checks the code `manifest`'s `[code]` names at `level`; prints the findings on stderr and
/// a summary line on stdout, after the coverage statement of each conformance run. With
/// `deny_incomplete`, traces whose BFS stopped at its cap fail the run. Whether it passed.
pub(crate) fn run(
    inputs: &[PathBuf],
    manifest: &Manifest,
    level: CodeLevel,
    deny_incomplete: bool,
    mutation: SelfCheck,
    pbt: PbtAsk,
) -> Result<bool> {
    let loaded = Loaded::load(inputs)?;
    // The tables `--pbt` reached: whose property test ran, or whose traces failed first.
    let mut pbt_reached = 0usize;
    let code = manifest.code.as_ref().expect("the caller checked [code]");
    let mut failed = 0usize;
    let mut findings: Vec<CodeDiagnostic> = Vec::new();
    let mut statements: Vec<String> = Vec::new();
    // The ledger's inputs: the model's obligations (sites as the check shows them), the
    // roots to scan for markers, and the generated files, which are not scanned.
    let mut obligations: Option<Vec<rdra_ish_emit::codegen::ir::Obligation>> = None;
    // What the generated stores keep, and the first database a table has stores for.
    let mut kept: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut hints: BTreeMap<String, String> = BTreeMap::new();
    let mut database = None;
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut generated_files: Vec<PathBuf> = Vec::new();
    let mut unrouted: Vec<Unrouted> = Vec::new();
    let mut unlocked: Vec<Unlocked> = Vec::new();
    // Whether each table came as far as its obligations, which the ledger is about.
    let mut all_read = true;
    for (name, target) in code.targets() {
        let target = &skeletons::bound(name, target, manifest)?;
        let request = configured_request(manifest, name, target, inputs)?;
        // Before the traces and the build, which take the longest.
        let server = match level {
            CodeLevel::Run => TestDatabase::of(name, target, manifest)?,
            _ => TestDatabase::AsIs,
        };
        let image = match server {
            TestDatabase::AsIs => None,
            TestDatabase::Image(image) => Some(image),
            TestDatabase::Missing(finding) => {
                failed += 1;
                findings.push(finding);
                all_read = false;
                continue;
            }
        };
        let generated = generate(&loaded, &request)?;
        let without_calls = without_calls(target, &generated);
        let target = without_calls.as_ref().unwrap_or(target);
        let mut t = Target {
            name,
            target,
            manifest,
            request,
            generated,
            env: Vec::new(),
        };
        let backend = backend(name);
        if obligations.is_none() {
            obligations = t.generated.domain.as_ref().map(|d| {
                d.obligations
                    .iter()
                    .map(|o| rdra_ish_emit::codegen::ir::Obligation {
                        site: o.site.as_ref().map(|s| rebase_site(&t, s)),
                        ..o.clone()
                    })
                    .collect()
            });
        }
        skeletons::keeps(&t, &mut kept, &mut hints);
        database = database.or(target.database());
        let root = t.root();
        if !roots.contains(&root) {
            roots.push(root);
        }
        let extra = generated_extra(backend.as_ref(), &t);
        unrouted.extend(Unrouted::of(&t));
        unlocked.extend(Unlocked::of(&t));
        generated_files.push(t.path(target.code_file()));
        generated_files.extend(target.harness.as_ref().map(|p| t.path(p)));
        generated_files.extend(target.traces.as_ref().map(|p| t.path(p)));
        generated_files.extend(target.http_cases().map(|p| t.path(&p)));
        generated_files.extend(extra.iter().map(|(p, _)| t.path(p)));
        let sql = skeletons::sql(&t);
        let once = skeletons::once(&t);
        apart(
            &t,
            (extra.iter().chain(&sql).map(|(p, _)| p.as_path()))
                .chain(once.iter().map(|(p, _)| p.as_path())),
        )?;
        generated_files.extend(sql.iter().map(|(p, _)| t.path(p)));
        let stale = fresh(&t, &extra)? + usize::from(!skeletons::sql_fresh(&t, &sql)?);
        if stale > 0 {
            failed += stale;
            eprintln!(
                "  generate them again: rdra-ish codegen {} --code",
                inputs
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            continue;
        }
        let mut found = skeletons::check(&t, deny_incomplete)?;
        found.extend(sqlc::stale(&t, &sql));
        let errors = found.iter().filter(|d| !d.warning).count();
        findings.extend(found);
        if errors > 0 {
            failed += errors;
            continue;
        }
        // It lives until the steps of this table are done.
        let started = match image.map(|image| Container::of(name, &image)).transpose() {
            Ok(started) => started,
            Err(finding) => {
                failed += 1;
                findings.push(*finding);
                continue;
            }
        };
        t.env = started.iter().flat_map(Container::env).collect();
        let steps: [(CodeLevel, &str, Step); 2] = [
            (CodeLevel::Build, "build", build),
            (CodeLevel::Run, "run", run_step),
        ];
        for (at, what, step) in steps {
            if level < at {
                break;
            }
            match step(backend.as_ref(), &t) {
                None if without_calls.is_some() => {
                    eprintln!("note: --code={what} has nothing to {what} for [code.{name}]: the model has no use case with a function to call yet");
                    break;
                }
                None => {
                    eprintln!("note: --code={what} is not supported for [code.{name}]; checked up to the level before it");
                    break;
                }
                Some(result) => {
                    let (mut found, ran) = result?;
                    if at == CodeLevel::Run && deny_incomplete {
                        for d in found.iter_mut().filter(|d| {
                            [UNIMPLEMENTED_FINDING, UNCALLED_FINDING, NEVER_RAN_FINDING]
                                .contains(&d.name.as_str())
                        }) {
                            d.warning = false;
                            d.fix = d.fix.take().map(|f| {
                                f.trim_end_matches("; --deny-incomplete fails the check on it")
                                    .to_string()
                            });
                        }
                    }
                    if at == CodeLevel::Run {
                        let passed = found.iter().all(|d| d.warning);
                        let (lines, finding) = coverage(&t, deny_incomplete);
                        statements.extend(lines);
                        statements.extend(ran);
                        found.extend(finding);
                        if passed {
                            match service_tests::step(backend.as_ref(), &t) {
                                Some(result) => {
                                    let (more, lines) = result?;
                                    statements.extend(lines);
                                    found.extend(more);
                                }
                                None => statements.extend(skeletons::not_run(&t)),
                            }
                        }
                        if passed && mutation.per_kind > 0 {
                            let (lines, survivors) = self_check(backend.as_ref(), &t, mutation)?;
                            statements.extend(lines);
                            found.extend(survivors);
                        }
                        if let Some(how) = pbt.for_table(t.target) {
                            if !passed {
                                pbt_reached += 1;
                            } else if let Some(result) =
                                pbt_step(backend.as_ref(), &t, how, &loaded, inputs)
                            {
                                pbt_reached += 1;
                                let (more, lines) = result?;
                                statements.extend(lines);
                                found.extend(more);
                            } else {
                                eprintln!("note: the property test is not supported for [code.{name}] yet; its traces ran alone");
                            }
                        }
                    }
                    let errors = found.iter().filter(|d| !d.warning).count();
                    findings.extend(found);
                    if errors > 0 {
                        failed += errors;
                        break;
                    }
                }
            }
        }
    }
    if pbt.mode == PbtMode::Every && level == CodeLevel::Run && pbt_reached == 0 && failed == 0 {
        failed += 1;
        findings.push(CodeDiagnostic {
            name: "CodePbtUnavailable".to_string(),
            message: "--pbt: no [code] table has a property test to run".to_string(),
            model: None,
            code: None,
            fix: Some(
                "set `pbt` in [code.ts], [code.rust] or [code.go] of rdra.toml and run `rdra-ish codegen --code`"
                    .to_string(),
            ),
            warning: false,
        });
    }
    let mut markers = Vec::new();
    for root in &roots {
        for file in ledger::files_under(root) {
            if generated_files.iter().any(|g| same_path(g, &file)) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            unrouted.retain(|u| !u.routed_by(&file, &text));
            unlocked.iter_mut().for_each(|u| u.read(&file, &text));
            if !text.contains(ledger::MARKER) {
                continue;
            }
            for m in ledger::scan(&file.display().to_string(), &text) {
                markers.push((root.clone(), m));
            }
        }
    }
    findings.extend(unrouted.iter().map(Unrouted::finding));
    findings.extend(unlocked.into_iter().filter_map(Unlocked::finding));
    let shown_path = |p: &Path| shown(p);
    let site = |s: &str| s.to_string();
    let obligations = obligations.unwrap_or_default();
    let dialect = match database {
        Some(StoreDialect::Sqlite) => Dialect::Sqlite,
        Some(StoreDialect::Postgres) | None => Dialect::Postgres,
    };
    let in_schema: Vec<String> = kept_obligations(&loaded.model, dialect, &obligations)
        .into_iter()
        .map(str::to_string)
        .collect();
    if let Some(schema) = &code.schema {
        let path = manifest.dir().join(schema);
        let found = schema::check(&loaded.model, dialect, &path, inputs);
        failed += found.iter().filter(|d| !d.warning).count();
        findings.extend(found);
        kept.extend(in_schema.iter().map(|name| (name.clone(), path.clone())));
    } else {
        let hint =
            "or set `schema` under [code] to the file of `export --kind sql`, which keeps it";
        hints.extend(in_schema.into_iter().map(|name| (name, hint.to_string())));
    }
    let book = ledger::Ledger {
        obligations: &obligations,
        markers: &markers,
        table: &code.obligations,
        kept: &kept,
        schema: code.schema.is_some(),
        hints: &hints,
        manifest_dir: manifest.dir(),
        shown: &shown_path,
        site: &site,
    };
    if !all_read {
        // A name or an owner would look missing that is there.
    } else if book.active() {
        let found = ledger::check(&book);
        failed += found.iter().filter(|d| !d.warning).count();
        findings.extend(found);
    } else if !obligations.is_empty() {
        eprintln!(
            "note: no obligation has an owner yet: mark one with `// rdra: obligation <name> [file]` list it under [code.obligations], or set `schema` under [code] to keep the ledger"
        );
    }
    for d in &findings {
        eprintln!("{d}");
    }
    let level_name = match level {
        CodeLevel::Fresh => "fresh",
        CodeLevel::Build => "build",
        CodeLevel::Run => "run",
    };
    for line in &statements {
        println!("{line}");
    }
    if failed > 0 {
        println!("FAIL: code: {failed} error(s) at --code={level_name}");
        return Ok(false);
    }
    println!("OK: code: what the model requires, at --code={level_name}");
    Ok(true)
}

/// `fresh`: how many of the domain code, the traces and the `extra` files of `t` are not
/// what the model generates (one error each); prints each difference on stderr.
fn fresh(t: &Target<'_>, extra: &[(PathBuf, String)]) -> Result<usize> {
    let hash = &t.generated.model_hash;
    let settings = table_settings(t.name);
    let mut fresh = vec![compare(&t.path(t.target.code_file()), |p| {
        check_code(p, &t.generated.code, hash, &settings)
    })?];
    if let (Some(path), Some(text)) = (&t.target.harness, &t.generated.harness) {
        fresh.push(compare(&t.path(path), |p| {
            check_code(p, text, hash, &settings)
        })?);
    }
    if let (Some(path), Some((text, _))) = (&t.target.traces, &t.generated.traces) {
        fresh.push(compare(&t.path(path), |p| {
            check_traces(p, text, "traces", hash, &settings)
        })?);
    }
    if let (Some(path), Some((text, _))) = (t.target.http_cases(), &t.generated.http) {
        fresh.push(compare(&t.path(&path), |p| {
            check_traces(p, text, "HTTP cases", hash, &settings)
        })?);
    }
    for (path, text) in extra {
        fresh.push(compare(&t.path(path), |p| {
            check_code(p, text, hash, &settings)
        })?);
    }
    Ok(fresh.iter().filter(|f| !**f).count())
}

/// Runs `check` on `path`, or reports that the file is missing.
fn compare(path: &Path, check: impl FnOnce(&Path) -> Result<bool>) -> Result<bool> {
    if !path.is_file() {
        eprintln!(
            "error: {} does not exist: `codegen --code` writes it",
            shown(path)
        );
        return Ok(false);
    }
    check(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backend of a made-up language whose harness reports `DIFF: <why>`.
    struct Toy;
    impl Backend for Toy {
        fn run_failure(&self, stdout: &str, _stderr: &str) -> Option<String> {
            stdout
                .lines()
                .find_map(|l| l.strip_prefix("DIFF: "))
                .map(str::to_string)
        }
    }

    #[test]
    fn a_failed_run_quotes_the_line_its_backend_reads() {
        let command = ["toy".to_string(), "test".to_string()];
        let d = run_diagnostic(&Toy, &command, "start\nDIFF: Order 1 differs\nFAIL\n", "");
        assert_eq!(d.name, "CodeConformance");
        assert_eq!(d.code.as_deref(), Some("Order 1 differs"));
        assert!(d.message.contains("`toy test`"), "{}", d.message);
        // The default: the output's last non-empty line.
        let d = run_diagnostic(&FreshOnly, &command, "a\n", "b\nFAIL\n\n");
        assert_eq!(d.code.as_deref(), Some("FAIL"));
    }

    #[test]
    fn a_report_keeps_the_rows_that_differ() {
        // go/logs/fault_dropped_row.txt of a dogfooding run.
        let out = "--- FAIL: TestRdraConformance (1.30s)\n    rdra_contract_test.go:473: rdra-ish conformance: traces line 28086: after `SendIntakeForms 1 1 1 1 1 2026-01-01T00:00:00Z 1 email 2026-01-01T00:00:00Z`, the store differs from the model:\n          model only: PatientMessage 1 status=sent sent_at=+ patientaccount_id=1\n          store only: PatientMessage 1 status=queued sent_at=- patientaccount_id=1\nFAIL\nFAIL\texample.com/clinic/clinic\t1.548s\nFAIL\n";
        let d = run_diagnostic(&go::GoBackend::default(), &["go".to_string()], out, "");
        assert_eq!(
            d.to_string(),
            "error[CodeConformance]: the service does not conform to the model's traces (`go`)\n  \
             code:  traces line 28086: after `SendIntakeForms 1 1 1 1 1 2026-01-01T00:00:00Z 1 email 2026-01-01T00:00:00Z`, the store differs from the model:\n           \
             model only: PatientMessage 1 status=sent sent_at=+ patientaccount_id=1\n           \
             store only: PatientMessage 1 status=queued sent_at=- patientaccount_id=1"
        );
    }

    #[test]
    fn a_panic_of_the_service_is_the_code_line() {
        // go/logs/run2.txt of a dogfooding run, the paths cut.
        let go_out = "--- FAIL: TestRdraConformance (1.23s)\npanic: runtime error: invalid memory address or nil pointer dereference [recovered, repanicked]\n[signal SIGSEGV: segmentation violation code=0x2 addr=0x10 pc=0x104c60e1c]\n\ngoroutine 8 [running]:\ntesting.tRunner.func1.2({0x10504f0c0, 0x1050ff560})\n\t/go/src/testing/testing.go:1974 +0x1a0\ntesting.tRunner.func1()\n\t/go/src/testing/testing.go:1977 +0x318\npanic({0x10504f0c0?, 0x1050ff560?})\n\t/go/src/runtime/panic.go:860 +0x12c\nexample.com/clinic/clinic.(*Service).commit(0x182280d1e0b8, {0x104c8ce96, 0xf}, {0x105086400?, 0x182280fc0ca8?})\n\t/svc/clinic/service.go:172 +0x43c\nexample.com/clinic/clinic.(*Service).CommitCheckInPatient1(0x182280d1e0b8, {0x182280fbb780, 0x0, 0x0})\n\t/svc/clinic/usecases_glue.go:1138 +0x54\nFAIL\texample.com/clinic/clinic\t1.513s\nFAIL\n";
        assert_eq!(
            go::GoBackend::default().run_failure(go_out, "").as_deref(),
            Some("the service panicked in example.com/clinic/clinic.(*Service).commit at /svc/clinic/service.go:172: runtime error: invalid memory address or nil pointer dereference [recovered, repanicked]")
        );
        // rustc 1.99's panic, as libtest prints it.
        let rust_out = "running 1 test\n\nthread 'rdra_conformance' (398749682) panicked at src/service.rs:1:47:\nindex out of bounds: the len is 0 but the index is 3\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\ntest rdra_conformance ... FAILED\n";
        assert_eq!(
            rust::Rust.run_failure(rust_out, "").as_deref(),
            Some("the service panicked at src/service.rs:1:47: index out of bounds: the len is 0 but the index is 3")
        );
        // Node 24's uncaught error.
        let node_out = "file:///svc/p.ts:1\nclass Svc { prepare() { return m.get(1) .a; } }\n                                         ^\n\nTypeError: Cannot read properties of undefined (reading 'a')\n    at Svc.prepare (file:///svc/p.ts:1:91)\n    at Object.<anonymous> (file:///svc/p.ts:2:11)\n\nNode.js v24.21.0\n";
        assert_eq!(
            ts::TypeScript.run_failure("", node_out).as_deref(),
            Some("the service threw at Svc.prepare (file:///svc/p.ts:1:91): TypeError: Cannot read properties of undefined (reading 'a')")
        );
    }

    /// What a property test prints for a failing case (`pbt()` of the TypeScript test), the
    /// case being `case`.
    fn failing_output(case: &str) -> String {
        format!(
            "rdra-ish pbt: a generated case fails (seed 7): traces line 15: after `Pay 102 2026-01-01T00:00:00Z`, the store differs from the model:\n  model only: Order 102 status=paid\n  store only: Order 102 status=cancelled\nTo see whether the service or the generated core is wrong, replay it through the model:\nrdra-ish codegen ../model --replay - <<'RDRA_CASE'\n{case}RDRA_CASE\n"
        )
    }

    /// A table runs its property test by default when it names one; `--no-pbt` runs none,
    /// `--pbt` every table's. The count and seed come from the flag, else the table's key,
    /// else 200 and 0.
    #[test]
    fn the_flags_override_the_tables_pbt_keys() {
        let named = CodeTarget {
            pbt: Some("pbt.ts".into()),
            pbt_cases: Some(50),
            pbt_seed: Some(9),
            ..CodeTarget::default()
        };
        let bare = CodeTarget::default();
        let ask = |mode, runs, seed| PbtAsk { mode, runs, seed };
        let run = |runs, seed| Some(PbtRun { runs, seed });
        let default = ask(PbtMode::Named, None, None);
        assert_eq!(default.for_table(&named), run(50, 9));
        assert_eq!(default.for_table(&bare), None);
        assert_eq!(ask(PbtMode::Off, Some(3), None).for_table(&named), None);
        let every = ask(PbtMode::Every, None, None);
        assert_eq!(every.for_table(&bare), run(PBT_DEFAULT_CASES, 0));
        assert_eq!(
            ask(PbtMode::Named, Some(3), Some(4)).for_table(&named),
            run(3, 4)
        );
    }

    #[test]
    fn a_failing_case_is_read_from_the_output() {
        let case = "# rdra-ish conformance traces 5\nS 0\nA Customer 1\nT 0\nR Customer 1\nG\n";
        let read = FailingCase::read(&format!("noise\n{}", failing_output(case))).unwrap();
        assert_eq!(read.seed, "7");
        assert_eq!(
            read.why,
            "traces line 15: after `Pay 102 2026-01-01T00:00:00Z`, the store differs from the model:\n  model only: Order 102 status=paid\n  store only: Order 102 status=cancelled"
        );
        assert_eq!(read.case, case);
        assert_eq!(
            FailingCase::read("rdra-ish pbt: ok 200 cases (seed 0)"),
            None
        );
    }

    /// Hand-written cases of tests/fixtures/codegen/replay on conformance.rdra, as a property
    /// test would print them, replayed as `--pbt` does: each verdict is its own finding, and
    /// every one fails the run.
    #[test]
    fn each_verdict_of_a_failing_case_is_its_own_finding() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen");
        let loaded = Loaded::load(&[fixtures.join("conformance.rdra")]).unwrap();
        for (case, name, says) in [
            ("agrees.txt", "CodePbtService", "so the service is wrong"),
            (
                "wrong-state.txt",
                "CodePbtCore",
                "a bug in rdra-ish's generator, not in the service",
            ),
            (
                "outside-action.txt",
                "CodePbtOutside",
                "made a case outside the model",
            ),
        ] {
            let text = std::fs::read_to_string(fixtures.join("replay").join(case)).unwrap();
            let failing = FailingCase::read(&failing_output(&text)).unwrap();
            let replayed = crate::codegen_cmd::replay(&loaded, &failing.case).unwrap();
            let (line, d) = pbt_finding("ts", failing, &replayed);
            assert_eq!(d.name, name, "{case}");
            assert!(!d.warning, "{case}");
            assert!(
                d.message
                    .starts_with("[code.ts]: a generated case fails (seed 7), and "),
                "{case}: {}",
                d.message
            );
            assert!(d.message.contains(says), "{case}: {}", d.message);
            let (word, _) = crate::codegen_cmd::verdict_words(replayed.verdict);
            assert!(
                line.ends_with(&format!("replayed through the model: {word}")),
                "{case}: {line}"
            );
            assert!(d.code.unwrap().starts_with("traces line 15:"), "{case}");
        }
    }
}
