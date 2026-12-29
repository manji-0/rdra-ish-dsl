//! The Rust backend of `check --code`: the probe under the service crate's `tests/`, `cargo
//! check --test <probe>` for `build` and `cargo test --test <probe>` for `run`, and rustc's
//! JSON messages read by their error codes.

use std::path::{Path, PathBuf};

use rdra_ish_emit::codegen::ir::{ContractDecl, PortMethod};
use rdra_ish_emit::codegen::probe::Probe;
use rdra_ish_emit::codegen::{Lang, ProbeBinding};

use super::map::{CompilerMessage, Finding};
use super::ts::normal;
use super::{service_tests, Backend, CodeDiagnostic, Target, TestFile};
use crate::generated_file::stamp;
use crate::paths::relative;

pub(crate) struct Rust;

/// The probe's test target: its file name without `.rs`.
fn test_name(probe: &Path) -> Option<String> {
    Some(probe.file_stem()?.to_str()?.to_string())
}

impl Rust {
    /// The property test `[code.rust] pbt` names: its path (relative to rdra.toml) and text, or
    /// why there is none. `None` when the table names no `pbt`.
    fn pbt_file(t: &Target<'_>) -> Option<Result<(PathBuf, String), Vec<String>>> {
        let path = t.target.pbt.clone()?;
        let root = normal(&t.root());
        let traces = t.target.traces.as_ref().and_then(|traces| {
            normal(&t.path(traces))
                .strip_prefix(&root)
                .ok()
                .map(Path::to_path_buf)
        });
        let (Some(domain), Some(service), Some(module), Some(new), Some(traces)) = (
            t.generated.domain.as_ref(),
            t.target.service.as_ref(),
            t.target.module.as_ref(),
            t.target.new.as_ref(),
            traces,
        ) else {
            return Some(Err(vec![
                "`pbt` needs `domain`, `traces` (inside the crate), `service`, `module` and `new` in [code.rust]"
                    .to_string(),
            ]));
        };
        // The command the test prints for a failing case, from the crate's root it runs in.
        let model = match relative(&root, &normal(t.manifest.dir())) {
            rel if rel.is_empty() => ".".to_string(),
            rel => rel,
        };
        let replay = format!(
            "rdra-ish codegen {} --replay -",
            crate::next::shell_word(&model)
        );
        let traces = traces.to_string_lossy().replace('\\', "/");
        Some(
            rdra_ish_emit::codegen::rust_pbt::check_test(
                domain, module, service, new, &traces, &replay,
            )
            .map(|pbt| (path, pbt.text)),
        )
    }
}

impl Backend for Rust {
    /// The probe, and the property test `pbt` names.
    fn extra_files(&self, t: &Target<'_>) -> Vec<(PathBuf, String)> {
        let hash = &t.generated.model_hash;
        let mut out: Vec<(PathBuf, String)> = self
            .probe(t)
            .map(|(path, probe)| (path, stamp(&probe.text, hash)))
            .into_iter()
            .collect();
        if let Some(Ok((path, text))) = Self::pbt_file(t) {
            out.push((path, stamp(&text, hash)));
        }
        out
    }

    /// `cargo test --color never --test <pbt> -- rdra_pbt --nocapture` in the root, as `run` runs the probe;
    /// the reasons the model is outside the property test when it is.
    fn pbt_command(&self, t: &Target<'_>) -> Option<Result<Vec<String>, CodeDiagnostic>> {
        let unavailable = |message: String, fix: &str| CodeDiagnostic {
            name: "CodePbtUnavailable".to_string(),
            message,
            model: None,
            code: None,
            fix: Some(fix.to_string()),
            warning: false,
        };
        let Some(file) = Self::pbt_file(t) else {
            return Some(Err(unavailable(
                "--pbt: [code.rust] names no `pbt` file, so there is no property test to run".to_string(),
                "set `pbt = \"<the crate's tests/rdra_pbt.rs>\"` in [code.rust] of rdra.toml and run `rdra-ish codegen --code`",
            )));
        };
        Some(match file {
            Ok((path, _)) => match test_name(&path) {
                // Without colour: `CARGO_TERM_COLOR=always` (as CI sets it) wraps rustc's
                // `error[E0433]` in escapes, and `pbt_setup_failure` reads the plain line.
                Some(name) => Ok([
                    "cargo",
                    "test",
                    "--color",
                    "never",
                    "--test",
                    &name,
                    "--",
                    "rdra_pbt",
                    "--nocapture",
                ]
                .map(str::to_string)
                .to_vec()),
                None => Err(unavailable(
                    format!("pbt: `{}` names no test file", path.display()),
                    "set `pbt` to a .rs file under the crate's tests/",
                )),
            },
            Err(reasons) => Err(unavailable(
                format!(
                    "pbt: the property test does not cover this model: {}",
                    reasons.join("; ")
                ),
                "check it by the traces alone: remove `pbt` from the table, or run `--code=run --no-pbt`",
            )),
        })
    }

    /// rustc cannot find proptest or proptest-state-machine from the property test.
    fn pbt_setup_failure(&self, stdout: &str, stderr: &str) -> Option<CodeDiagnostic> {
        let all = format!("{stdout}\n{stderr}");
        let missing = |l: &str| {
            l.starts_with("error[E0433]")
                && (l.contains("`proptest`") || l.contains("`proptest_state_machine`"))
        };
        let line = all.lines().find(|l| missing(l))?;
        Some(CodeDiagnostic {
            name: "CodePbtLibraryMissing".to_string(),
            message: "pbt: the crate does not have proptest and proptest-state-machine, which the property test uses".to_string(),
            model: None,
            code: Some(line.trim().to_string()),
            fix: Some(
                "add them as dev-dependencies: `cargo add --dev proptest@1 proptest-state-machine@0.9` in the crate"
                    .to_string(),
            ),
            warning: false,
        })
    }

    fn probe(&self, t: &Target<'_>) -> Option<(PathBuf, Probe)> {
        let path = t.target.probe.clone()?;
        let domain = t.generated.domain.as_ref()?;
        let traces = t.target.traces.as_ref().and_then(|traces| {
            let root = t.root();
            t.path(traces)
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        });
        let binding = ProbeBinding {
            service: t.target.service.clone()?,
            module: t.target.module.clone()?,
            conformance: t.target.new.clone().zip(traces),
            package: None,
            stores: super::skeletons::test_db(t),
            reads: super::skeletons::reads(t, &path),
            http: super::skeletons::http_binding(t, &path),
        };
        Some((path, super::probe_of(t, Lang::Rust, domain, &binding)?))
    }

    /// Cargo does not see that the database of `sqlx_checked` changed: an older build of the same
    /// files would stand.
    fn before_build(&self, t: &Target<'_>) {
        let checked = t.target.sqlx_checked == Some(true);
        let Some(dir) = t.target.skeletons.as_ref().filter(|_| checked) else {
            return;
        };
        for file in ["stores.rs", "reads.rs"] {
            let file = std::fs::File::options()
                .append(true)
                .open(t.path(&dir.join(file)));
            // The build is right without it where nothing but the files changed.
            let _ = file.and_then(|f| f.set_modified(std::time::SystemTime::now()));
        }
    }

    fn build_command(&self, t: &Target<'_>) -> Option<Vec<String>> {
        let command: &[&str] = match (&t.target.probe, &t.target.dto) {
            (Some(probe), _) => &["--test", &test_name(probe)?],
            (None, Some(_)) => &[],
            (None, None) => return None,
        };
        let command = [&["cargo", "check"], command, &["--message-format=json"]].concat();
        Some(command.into_iter().map(str::to_string).collect())
    }

    fn run_command(&self, t: &Target<'_>) -> Option<Vec<String>> {
        let name = test_name(t.target.probe.as_ref()?)?;
        t.target.new.as_ref()?;
        // The test prints what it ran and the calls that reached the unimplemented port, which
        // libtest shows only so.
        let command: Vec<String> = [
            "cargo",
            "test",
            "--test",
            &name,
            "--",
            "rdra_conformance",
            "--nocapture",
        ]
        .map(str::to_string)
        .to_vec();
        Some(command)
    }

    fn service_tests_command(&self, t: &Target<'_>, files: &[TestFile]) -> Option<Vec<String>> {
        let module = super::skeletons::module_in_crate(t)?;
        let tests = files
            .iter()
            .map(|f| format!("{module}::{}_test", service_tests::stem(&f.path)));
        let head = ["cargo", "test", "--lib", "--"].map(str::to_string);
        Some(head.into_iter().chain(tests).collect())
    }

    fn ran_a_test_of(&self, t: &Target<'_>, file: &TestFile, output: &str) -> bool {
        let Some(module) = super::skeletons::module_in_crate(t) else {
            return false;
        };
        let head = format!("test {module}::{}_test::", service_tests::stem(&file.path));
        (output.lines()).any(|l| l.starts_with(&head) && l.ends_with(" ... ok"))
    }

    fn parse_messages(&self, stdout: &str, _stderr: &str) -> Vec<CompilerMessage> {
        stdout.lines().filter_map(compiler_message).collect()
    }

    /// The probe's test panics with `rdra-ish conformance: <report>`: the report (`traces
    /// line N: ...` and the rows that differ); else a panic of the service; else the output's
    /// last line.
    fn run_failure(&self, stdout: &str, stderr: &str) -> Option<String> {
        let all = format!("{stdout}\n{stderr}");
        super::harness_report(&all)
            .or_else(|| super::panic_report(&all))
            .or_else(|| super::last_line(&all))
    }

    /// The `rendered` text of each error in cargo's JSON, as rustc prints it, then stderr.
    fn compiler_output(&self, stdout: &str, stderr: &str) -> String {
        let mut out = String::new();
        for line in stdout.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let message = v.get("message");
            let level = message
                .and_then(|m| m.get("level"))
                .and_then(|l| l.as_str());
            if v.get("reason").and_then(|r| r.as_str()) == Some("compiler-message")
                && level == Some("error")
            {
                if let Some(text) = message
                    .and_then(|m| m.get("rendered"))
                    .and_then(|r| r.as_str())
                {
                    out.push_str(text);
                }
            }
        }
        out.push_str(stderr);
        out
    }

    /// `sqlx_checked`: the macros of `sqlx` refuse statements, or are not there. What calls them
    /// then fails too, so the cause is named once.
    fn build_cause(&self, messages: &[CompilerMessage]) -> Option<CodeDiagnostic> {
        let refused: Vec<&CompilerMessage> = (messages.iter())
            .filter(|m| m.code.as_deref().is_some_and(|c| c.starts_with(SQLX)))
            .collect();
        let missing = |m: &&CompilerMessage| {
            m.code.as_deref() == Some("E0433") && m.text.contains("`query_file")
        };
        let first = *(refused.first()).or(messages.iter().find(missing).as_ref())?;
        let (what, fix) = if refused.is_empty() {
            (
                "the crate has no macros of `sqlx`, which `sqlx_checked` calls".to_string(),
                "name the feature `macros` of `sqlx` in Cargo.toml",
            )
        } else {
            let said = first.text.lines().next().unwrap_or_default();
            (
                format!(
                    "`sqlx` refuses {} statement(s) over the development database: {said}",
                    refused.len()
                ),
                "make that database, which DATABASE_URL names, from `export --kind sql` and `sql/store_schema.sql`; where the build uses the files of `.sqlx/`, run `cargo sqlx prepare` after it",
            )
        };
        Some(CodeDiagnostic {
            name: "CodeSqlUntyped".to_string(),
            message: what,
            model: None,
            code: Some(first.shown(&|f: &str| f.to_string())),
            fix: Some(fix.to_string()),
            warning: false,
        })
    }

    /// E0046: "not all trait items implemented, missing: `a`, `b`".
    fn missing_members(&self, m: &CompilerMessage) -> Option<(Vec<String>, usize)> {
        if m.code.as_deref() != Some("E0046") {
            return None;
        }
        let (_, list) = m.text.split_once("missing: ")?;
        let names = list
            .split(", ")
            .map(|n| n.trim().trim_matches('`').to_string())
            .filter(|n| !n.is_empty())
            .collect();
        Some((names, 0))
    }

    fn classify(&self, m: &CompilerMessage) -> Finding {
        match m.code.as_deref() {
            Some("E0277") => Finding::NotImplemented,
            Some("E0046") => Finding::Incomplete,
            Some("E0053" | "E0050" | "E0185" | "E0186" | "E0195") => Finding::Signature,
            _ => Finding::Other,
        }
    }

    fn method_names(&self, m: &PortMethod) -> Vec<String> {
        rdra_ish_emit::codegen::method_names(Lang::Rust, m).to_vec()
    }

    fn entry_names(&self, name: &str) -> Vec<String> {
        vec![rdra_ish_emit::codegen::entry_name(Lang::Rust, name)]
    }

    fn implement_hint(&self, contract: &ContractDecl, service: &str, methods: &[&str]) -> String {
        format!(
            "impl {} for {service} ({})",
            contract.name,
            methods.join(", ")
        )
    }
}

/// What the code of an error begins with that a macro of `sqlx` gives of a statement.
const SQLX: &str = "sqlx";

/// An error of cargo's `--message-format=json` line, at its primary span, or where the project's
/// code calls the macro that has the span.
fn compiler_message(line: &str) -> Option<CompilerMessage> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v.get("reason")?.as_str()? != "compiler-message" {
        return None;
    }
    let msg = v.get("message")?;
    if msg.get("level")?.as_str()? != "error" {
        return None;
    }
    let spans = msg.get("spans")?.as_array()?;
    let span = spans
        .iter()
        .find(|s| s.get("is_primary").and_then(|p| p.as_bool()) == Some(true))
        .or_else(|| spans.first())?;
    let mut code = (msg.get("code").and_then(|c| c.get("code")))
        .and_then(|c| c.as_str())
        .map(str::to_string);
    let mut span = span;
    while let Some(call) = span.get("expansion").filter(|e| !e.is_null()) {
        let of = call.get("macro_decl_name").and_then(|n| n.as_str());
        if of.is_some_and(|n| n.starts_with("sqlx::query_file")) {
            code = Some(match code {
                Some(code) => format!("{SQLX} {code}"),
                None => SQLX.to_string(),
            });
        }
        span = call.get("span")?;
    }
    Some(CompilerMessage {
        file: span.get("file_name")?.as_str()?.to_string(),
        line: span.get("line_start")?.as_u64()? as usize,
        column: span.get("column_start")?.as_u64()? as usize,
        code,
        text: msg.get("message")?.as_str()?.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_json_errors_are_read_at_their_primary_span() {
        let line = r#"{"reason":"compiler-message","message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `Svc: ShipUseCase` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":1,"column_start":1,"is_primary":false},{"file_name":"tests/rdra_contract.rs","line_start":9,"column_start":59,"is_primary":true}]}}"#;
        let m = compiler_message(line).unwrap();
        assert_eq!(
            (m.file.as_str(), m.line, m.column, m.code.as_deref()),
            ("tests/rdra_contract.rs", 9, 59, Some("E0277"))
        );
        assert_eq!(Rust.classify(&m), Finding::NotImplemented);
        let warning = line.replace("\"level\":\"error\"", "\"level\":\"warning\"");
        assert_eq!(compiler_message(&warning), None);
        assert_eq!(
            compiler_message(r#"{"reason":"build-finished","success":false}"#),
            None
        );
        let e0046 = CompilerMessage {
            code: Some("E0046".to_string()),
            text: "not all trait items implemented, missing: `prepare_ship`, `commit_ship`"
                .to_string(),
            ..m
        };
        assert_eq!(
            Rust.missing_members(&e0046),
            Some((
                vec!["prepare_ship".to_string(), "commit_ship".to_string()],
                0
            ))
        );
    }

    #[test]
    fn a_statement_the_macros_of_sqlx_refuse_is_the_cause_at_its_call() {
        let refused = r#"{"reason":"compiler-message","message":{"level":"error","code":null,"message":"error returned from database: column \"note\" does not exist","spans":[{"file_name":"/registry/sqlx-0.9.1/src/macros/mod.rs","line_start":9,"column_start":9,"is_primary":true,"expansion":{"macro_decl_name":"$crate::sqlx_macros::expand_query!","span":{"file_name":"/registry/sqlx-0.9.1/src/macros/mod.rs","line_start":5,"column_start":5,"expansion":{"macro_decl_name":"sqlx::query_file_as!","span":{"file_name":"src/svc/stores.rs","line_start":70,"column_start":9,"expansion":null}}}}}]}}"#;
        let after = r#"{"reason":"compiler-message","message":{"level":"error","code":{"code":"E0599"},"message":"no method named `is_some` found for type `!`","spans":[{"file_name":"src/svc/stores.rs","line_start":71,"column_start":10,"is_primary":true,"expansion":null}]}}"#;
        let messages = Rust.parse_messages(&format!("{after}\n{refused}\n"), "");
        let cause = Rust.build_cause(&messages).unwrap();
        assert_eq!(cause.name, "CodeSqlUntyped");
        assert!(
            cause.message.contains("1 statement(s)"),
            "{}",
            cause.message
        );
        let at = "src/svc/stores.rs:70:9  sqlx: error returned from database: column \"note\" does not exist";
        assert_eq!(cause.code.as_deref(), Some(at));
        assert!(Rust.build_cause(&messages[..1]).is_none());
    }
}
