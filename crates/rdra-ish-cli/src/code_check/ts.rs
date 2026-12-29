//! The TypeScript backend of `check --code`: the probe and a `tsconfig.rdra.json` that holds
//! it and the skeletons, `tsc --noEmit -p tsconfig.rdra.json` for `build`, and `node <probe>` for `run`
//! (Node's type stripping runs the probe and the service as they are, so the imports name the
//! `.ts` files). tsc's `file(line,col): error TSxxxx: text` lines are read with their indented
//! continuation lines.

use std::path::{Component, Path, PathBuf};

use rdra_ish_core::project::StoreKind;
use rdra_ish_emit::codegen::ir::{ContractDecl, PortMethod};
use rdra_ish_emit::codegen::probe::Probe;
use rdra_ish_emit::codegen::{Lang, ProbeBinding};

use super::map::{CompilerMessage, Finding};
use super::skeletons::is_sql;
use super::{Backend, CodeDiagnostic, Target, TestFile};
use crate::generated_file::stamp;
use crate::paths::relative;
use crate::paths::shown;

pub(crate) struct TypeScript;

/// The oldest Node that runs the probe as it is: type stripping without a flag (22.18), and
/// `process.getBuiltinModule` (22.3).
const NODE: &str = "22.18";

/// What the code of an error `reylo` reports through tsc begins with.
const REYLO: &str = "reylo";

/// The file tsc builds: in the root, beside the project's `tsconfig.json`.
const TSCONFIG: &str = "tsconfig.rdra.json";

/// An import specifier of `to` from a file in `from`: `./x.ts`, `../x.ts`.
pub(crate) fn specifier(from: &Path, to: &Path) -> String {
    let rel = relative(from, to);
    if rel.starts_with("../") {
        rel
    } else {
        format!("./{rel}")
    }
}

/// `path` without `.` and `..` components, so two spellings of one file compare equal.
pub(crate) fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// `[code.ts] service`: `<file relative to rdra.toml>#<exported type>`.
fn service(t: &Target<'_>) -> Option<(PathBuf, String)> {
    let (file, ty) = t.target.service.as_deref()?.rsplit_once('#')?;
    Some((normal(&t.path(Path::new(file))), ty.to_string()))
}

/// `reylo` 0.0.0, a placeholder with no code, which `npm install reylo` picks without a word on a
/// Node older than the 24 that every later release asks for.
fn empty_reylo(root: &Path) -> Option<CodeDiagnostic> {
    let manifest = (root.ancestors())
        .map(|dir| dir.join("node_modules/reylo/package.json"))
        .find(|file| file.is_file())?;
    let text = std::fs::read_to_string(&manifest).ok()?;
    (!text.contains("\"contentMapper\"")).then(|| CodeDiagnostic {
        name: "CodeReyloEmpty".to_string(),
        message: "the `reylo` installed is its empty first release, 0.0.0, which npm picks on a Node older than 24"
            .to_string(),
        model: None,
        code: Some(shown(&manifest)),
        fix: Some("install Node 24 or later, then `npm install reylo@0.13`".to_string()),
        warning: false,
    })
}

/// Whether the stores import `.sql` files, whose types and code are `reylo`'s.
fn by_reylo(t: &Target<'_>) -> bool {
    t.target.stores == Some(StoreKind::Reylo)
}

/// What runs `file` in the root.
fn node(t: &Target<'_>, file: &Path) -> Vec<String> {
    let mut command = vec!["node".to_string()];
    if by_reylo(t) {
        command.extend(["--import", "reylo/register"].map(str::to_string));
    }
    command.push(relative(&normal(&t.root()), &normal(&t.path(file))));
    command
}

/// What [`RAN_REPORTER`] prints before the file of a test that ran.
const RAN: &str = "rdra-ish ran a test of ";

/// A reporter for `node --test`: one [`RAN`] line for each test that passed and was not skipped. The other
/// reporters do not name the file, and Node counts a file with no test as a test of that name.
const RAN_REPORTER: &str = "data:text/javascript,export%20default%20async%20function*(all){for%20await(const%20{type,data}of%20all)if(type===%22test:pass%22&&data.details.type===%22test%22&&!data.skip&&!data.todo&&data.file&&!data.file.endsWith(data.name))yield%20%22rdra-ish%20ran%20a%20test%20of%20%22+data.file+%22%5Cn%22}";

impl TypeScript {
    /// The project's tsconfig `tsconfig.rdra.json` extends: `[code.ts] tsconfig`, else the
    /// root's `tsconfig.json` when it exists.
    fn base_config(t: &Target<'_>) -> Option<PathBuf> {
        match &t.target.tsconfig {
            Some(path) => Some(normal(&t.path(path))),
            None => Some(normal(&t.root().join("tsconfig.json"))).filter(|p| p.is_file()),
        }
    }

    /// The property test `[code.ts] pbt` names: its path (relative to rdra.toml) and text, or
    /// why there is none. `None` when the table names no `pbt`.
    fn pbt_file(t: &Target<'_>) -> Option<Result<(PathBuf, String), Vec<String>>> {
        let path = t.target.pbt.clone()?;
        let (Some(domain), Some((service_file, ty)), Some(traces), Some(_)) = (
            t.generated.domain.as_ref(),
            service(t),
            t.target.traces.as_ref(),
            t.target.domain.as_ref(),
        ) else {
            return Some(Err(vec![
                "`pbt` needs `domain`, `traces` and `service` in [code.ts]".to_string(),
            ]));
        };
        let dir = normal(&t.path(&path))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let root = normal(&t.root());
        // The command the test prints for a failing case, from the root it runs in.
        let model = match relative(&root, &normal(t.manifest.dir())) {
            rel if rel.is_empty() => ".".to_string(),
            rel => rel,
        };
        let replay = format!(
            "rdra-ish codegen {} --replay -",
            crate::next::shell_word(&model)
        );
        let module = specifier(&dir, &normal(&t.path(t.target.harness_file())));
        let pbt = rdra_ish_emit::codegen::ts_pbt::generate(domain, &module, &replay);
        let new = t
            .target
            .new
            .clone()
            .unwrap_or_else(|| format!("new service.{ty}()"));
        Some(pbt.map(|pbt| {
            let mut text = pbt.text;
            text.push_str(&rdra_ish_emit::codegen::ts_pbt::runner(
                &specifier(&dir, &service_file),
                &new,
                &relative(&root, &normal(&t.path(traces))),
            ));
            (path, text)
        }))
    }

    fn tsconfig(&self, t: &Target<'_>, probe: Option<&Path>) -> String {
        let root = normal(&t.root());
        let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let mut out = String::from(
            "// Generated by rdra-ish codegen (experimental): what `check --code=build` runs tsc on.\n",
        );
        out.push_str("// Never edited by hand: `rdra-ish codegen --code` writes it again.\n{\n");
        let base = Self::base_config(t);
        if let Some(base) = &base {
            out.push_str(&format!(
                "  \"extends\": {},\n",
                quote(&specifier(&root, base))
            ));
        }
        out.push_str("  \"compilerOptions\": {\n");
        if base.is_none() {
            // No project tsconfig: the options the generated code is built with.
            for line in [
                "\"strict\": true,",
                "\"target\": \"es2022\",",
                "\"module\": \"nodenext\",",
                "\"skipLibCheck\": true,",
            ] {
                out.push_str(&format!("    {line}\n"));
            }
        }
        out.push_str("    \"noEmit\": true,\n");
        out.push_str("    \"allowImportingTsExtensions\": true\n");
        out.push_str("  },\n");
        // The probe imports only the service, which need not reach every skeleton or the DTOs.
        // A test needs the types of its runner, which the project's own tsconfig knows.
        let mut skeletons = super::skeletons::all(t);
        skeletons.retain(|(path, _)| !path.to_string_lossy().ends_with(".test.ts"));
        let files: Vec<String> = (probe.into_iter())
            .chain((skeletons.iter().map(|(path, _)| path.as_path())).filter(|p| !is_sql(p)))
            .chain(t.target.dto.as_deref())
            .map(|path| quote(&relative(&root, &normal(&t.path(path)))))
            .collect();
        match files.as_slice() {
            [file] => out.push_str(&format!("  \"files\": [{file}],\n")),
            files => out.push_str(&format!(
                "  \"files\": [\n    {}\n  ],\n",
                files.join(",\n    ")
            )),
        }
        if by_reylo(t) {
            // `extends` does not hand it on.
            out.push_str("  \"contentMappers\": [{ \"package\": \"reylo\" }],\n");
        }
        out.push_str("  \"include\": []\n}");
        out
    }
}

impl Backend for TypeScript {
    fn probe(&self, t: &Target<'_>) -> Option<(PathBuf, Probe)> {
        let path = t.target.probe.clone()?;
        let domain = t.generated.domain.as_ref()?;
        let (service_file, ty) = service(t)?;
        let probe_dir = normal(&t.path(&path))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let root = normal(&t.root());
        let traces = t
            .target
            .traces
            .as_ref()
            .map(|traces| relative(&root, &normal(&t.path(traces))));
        let new = t
            .target
            .new
            .clone()
            .unwrap_or_else(|| format!("new service.{ty}()"));
        let binding = ProbeBinding {
            service: format!("{}#{ty}", specifier(&probe_dir, &service_file)),
            module: specifier(&probe_dir, &normal(&t.path(t.target.harness_file()))),
            conformance: traces.map(|traces| (new, traces)),
            package: None,
            stores: super::skeletons::test_db(t),
            reads: super::skeletons::reads(t, &probe_dir),
            http: super::skeletons::http_binding(t, &path),
        };
        Some((
            path,
            super::probe_of(t, Lang::TypeScript, domain, &binding)?,
        ))
    }

    /// The probe, `tsconfig.rdra.json` in the root (for the DTOs' file without a probe too), and the property test `pbt` names.
    fn extra_files(&self, t: &Target<'_>) -> Vec<(PathBuf, String)> {
        let hash = &t.generated.model_hash;
        let pbt = match Self::pbt_file(t) {
            Some(Ok((path, text))) => Some((path, stamp(&text, hash))),
            _ => None,
        };
        let probe = self.probe(t);
        // The DTOs' file is built without a probe too.
        let dto_alone = t.target.probe.is_none() && t.target.dto.is_some();
        if probe.is_none() && !dto_alone {
            return pbt.into_iter().collect();
        }
        let config = self.tsconfig(t, probe.as_ref().map(|(path, _)| path.as_path()));
        let root = normal(&t.root());
        let dir = normal(t.manifest.dir());
        let config_path = PathBuf::from(relative(&dir, &root)).join(TSCONFIG);
        let mut out: Vec<_> = (probe.into_iter())
            .map(|(path, probe)| (path, stamp(&probe.text, hash)))
            .collect();
        out.push((config_path, stamp(&config, hash)));
        out.extend(pbt);
        out
    }

    /// `node <pbt>` in the root, as `run` runs the probe; the reasons the model is outside the
    /// property test when it is.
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
                "--pbt: [code.ts] names no `pbt` file, so there is no property test to run".to_string(),
                "set `pbt = \"<a .ts file beside the probe>\"` in [code.ts] of rdra.toml and run `rdra-ish codegen --code`",
            )));
        };
        Some(match file {
            Ok((path, _)) => Ok(node(t, &path)),
            Err(reasons) => Err(unavailable(
                format!(
                    "pbt: the property test does not cover this model: {}",
                    reasons.join("; ")
                ),
                "check it by the traces alone: remove `pbt` from the table, or run `--code=run --no-pbt`",
            )),
        })
    }

    /// Node cannot find fast-check from the property test, or finds one before 4.11.
    fn pbt_setup_failure(&self, stdout: &str, stderr: &str) -> Option<CodeDiagnostic> {
        let all = format!("{stdout}\n{stderr}");
        let (sign, message) = [
            (
                "Cannot find package 'fast-check'",
                "pbt: node cannot find fast-check, which the property test imports",
            ),
            (
                "the property test needs fast-check 4.11 or later",
                "pbt: the installed fast-check is older than 4.11, which the property test needs",
            ),
        ]
        .into_iter()
        .find(|(sign, _)| all.contains(sign))?;
        Some(CodeDiagnostic {
            name: "CodePbtLibraryMissing".to_string(),
            message: message.to_string(),
            model: None,
            code: all
                .lines()
                .find(|l| l.contains(sign))
                .map(|l| l.trim().to_string()),
            fix: Some(
                "install it where the property test resolves it: `npm install --save-dev fast-check@5` (4.11 or later works too) in the root"
                    .to_string(),
            ),
            warning: false,
        })
    }

    fn build_setup_failure(&self, t: &Target<'_>) -> Option<CodeDiagnostic> {
        by_reylo(t).then(|| empty_reylo(&t.root()))?
    }

    fn build_command(&self, t: &Target<'_>) -> Option<Vec<String>> {
        t.target.probe.as_ref().or(t.target.dto.as_ref())?;
        let mut command = vec!["tsc", "--noEmit", "--pretty", "false", "-p", TSCONFIG];
        if by_reylo(t) {
            command.push("--runExternalCode");
        }
        Some(command.into_iter().map(str::to_string).collect())
    }

    fn run_command(&self, t: &Target<'_>) -> Option<Vec<String>> {
        let probe = t.target.probe.as_ref()?;
        t.target.traces.as_ref()?;
        Some(node(t, probe))
    }

    fn service_tests_command(&self, t: &Target<'_>, files: &[TestFile]) -> Option<Vec<String>> {
        let mut command = node(t, &files.first()?.path);
        let first = command.pop()?;
        command.push("--test".to_string());
        let reporters = [("spec", "stdout"), (RAN_REPORTER, "stderr")];
        command.extend(reporters.iter().flat_map(|(reporter, to)| {
            [
                format!("{}={reporter}", super::service_tests::REPORTER),
                format!("{}-destination={to}", super::service_tests::REPORTER),
            ]
        }));
        command.push(first);
        command.extend(
            (files[1..].iter()).map(|f| relative(&normal(&t.root()), &normal(&t.path(&f.path)))),
        );
        Some(command)
    }

    fn ran_a_test_of(&self, t: &Target<'_>, file: &TestFile, output: &str) -> bool {
        let real = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let file = real(&t.path(&file.path));
        (output.lines())
            .filter_map(|l| l.strip_prefix(RAN))
            .any(|ran| real(Path::new(ran)) == file)
    }

    fn parse_messages(&self, stdout: &str, stderr: &str) -> Vec<CompilerMessage> {
        let mut out: Vec<CompilerMessage> = Vec::new();
        for line in stdout.lines().chain(stderr.lines()) {
            if let Some(m) = compiler_message(line) {
                out.push(m);
            } else if line.starts_with(' ') {
                if let Some(last) = out.last_mut() {
                    last.text.push('\n');
                    last.text.push_str(line.trim());
                }
            }
        }
        out
    }

    /// ES module syntax in a file tsc compiles as CommonJS under `verbatimModuleSyntax`
    /// (TS1286, TS1287, TS1295): the package says `"type": "commonjs"`, or says nothing and
    /// the tsconfig's `module` reads that as CommonJS. Every generated file then fails, so
    /// the cause is named once instead of a `CodeError` per use case.
    ///
    /// The same for a statement of `stores = "reylo"` that has no type: what imports it then
    /// fails too.
    fn build_cause(&self, messages: &[CompilerMessage]) -> Option<CodeDiagnostic> {
        let sql: Vec<&CompilerMessage> = (messages.iter())
            .filter(|m| m.code.as_deref().is_some_and(|c| c.starts_with(REYLO)))
            .collect();
        if let Some(first) = sql.first() {
            return Some(CodeDiagnostic {
                name: "CodeSqlUntyped".to_string(),
                message: format!(
                    "`reylo` refuses {} statement(s) over the development database: {}",
                    sql.len(),
                    first.text
                ),
                model: None,
                code: Some(first.shown(&|f: &str| f.to_string())),
                fix: Some(
                    "make that database, which DATABASE_URL or `direct_url` in .reylo.yaml names, from `export --kind sql` and the files of `sql/schema/`"
                        .to_string(),
                ),
                warning: false,
            });
        }
        let cjs: Vec<&CompilerMessage> = messages
            .iter()
            .filter(|m| matches!(m.code.as_deref(), Some("TS1286" | "TS1287" | "TS1295")))
            .collect();
        let first = cjs.first()?;
        Some(CodeDiagnostic {
            name: "CodeCommonJs".to_string(),
            message: format!(
                "tsc compiles the probe and the domain code as CommonJS, and they are ES modules: {} of the build's {} error(s) say so",
                cjs.len(),
                messages.len()
            ),
            model: None,
            code: Some(first.shown(&|f: &str| f.to_string())),
            fix: Some(
                "set \"type\": \"module\" in the package.json above them (npm 11's `npm init -y` writes \"commonjs\")"
                    .to_string(),
            ),
            warning: false,
        })
    }

    /// The probe line's function returns the service as the contract: TS2741 is one member
    /// missing, TS2739 / TS2740 several, TS2322 a member of another type. tsc has no code for
    /// a contract missing whole; the shared mapping tells it by every member named.
    fn classify(&self, m: &CompilerMessage) -> Finding {
        match m.code.as_deref() {
            Some("TS2739" | "TS2740" | "TS2741" | "TS2420") => Finding::Incomplete,
            Some("TS2322" | "TS2416") => Finding::Signature,
            _ => Finding::Other,
        }
    }

    /// TS2741 names one missing member (`Property 'a' is missing in type ...`); TS2739 lists
    /// them after the type (`... from type 'ShipUseCase': a, b`); TS2740 lists four and counts
    /// the rest (`: a, b, c, d, and 3 more.`).
    fn missing_members(&self, m: &CompilerMessage) -> Option<(Vec<String>, usize)> {
        let first = m.text.lines().next()?;
        match m.code.as_deref()? {
            "TS2741" => {
                let (_, rest) = first.split_once("Property '")?;
                let (name, _) = rest.split_once('\'')?;
                Some((vec![name.to_string()], 0))
            }
            "TS2739" | "TS2740" => {
                let (_, list) = first.rsplit_once("': ")?;
                let mut names = Vec::new();
                let mut more = 0;
                for item in list.trim_end_matches('.').split(", ") {
                    match item
                        .strip_prefix("and ")
                        .and_then(|r| r.strip_suffix(" more"))
                    {
                        Some(n) => more = n.parse().ok()?,
                        None => names.push(item.to_string()),
                    }
                }
                Some((names, more))
            }
            _ => None,
        }
    }

    /// The harness's report (`rdra-ish conformance: ` and the rows that differ), with a file
    /// the probe could not open named as such; a Node that runs no TypeScript as it is, or a
    /// package that makes the probe CommonJS, said as such; else an error the service threw;
    /// else the output's last line.
    fn run_failure(&self, stdout: &str, stderr: &str) -> Option<String> {
        let all = format!("{stdout}\n{stderr}");
        if let Some(report) = super::harness_report(&all) {
            return Some(missing_file(&report).unwrap_or(report));
        }
        if all.contains("ERR_UNKNOWN_FILE_EXTENSION")
            || all.contains("getBuiltinModule is not a function")
        {
            return Some(format!("node runs no TypeScript as it is: `check --code=run` needs Node {NODE} or later (type stripping), or a `run` command in [code.ts]"));
        }
        if all.contains("Cannot use import statement outside a module") {
            return Some("node ran the probe as CommonJS: the probe and the domain code are ES modules, so the package.json above them needs \"type\": \"module\" (npm 11's `npm init -y` writes \"commonjs\")".to_string());
        }
        super::panic_report(&all)
            .map(|thrown| missing_file(&thrown).unwrap_or(thrown))
            .or_else(|| super::last_line(&all))
    }

    fn method_names(&self, m: &PortMethod) -> Vec<String> {
        rdra_ish_emit::codegen::method_names(Lang::TypeScript, m).to_vec()
    }

    fn entry_names(&self, name: &str) -> Vec<String> {
        vec![rdra_ish_emit::codegen::entry_name(Lang::TypeScript, name)]
    }

    fn implement_hint(&self, contract: &ContractDecl, service: &str, methods: &[&str]) -> String {
        let ty = service.rsplit_once('#').map_or(service, |(_, ty)| ty);
        format!(
            "give {ty} the members of {} ({})",
            contract.name,
            methods.join(", ")
        )
    }
}

/// A report of an error Node threw opening a file that does not exist (`ENOENT: no such
/// file or directory, open '<path>'`), as what it is: most often the traces, at a path the
/// probe reads relative to the root `run` runs in.
fn missing_file(report: &str) -> Option<String> {
    let (_, rest) = report.split_once("ENOENT: no such file or directory, open '")?;
    let (path, _) = rest.split_once('\'')?;
    Some(format!(
        "the probe could not open {path}: no such file. It reads the traces at the path `traces` in [code.ts] gives, relative to the directory `run` runs in; `rdra-ish codegen --code` writes them"
    ))
}

/// One `file(line,col): error TSxxxx: text` line of tsc's plain output.
fn compiler_message(line: &str) -> Option<CompilerMessage> {
    let (head, text) = line.split_once("): error ")?;
    let (file, at) = head.rsplit_once('(')?;
    let (l, c) = at.split_once(',')?;
    let (code, text) = text.split_once(": ")?;
    if !code.starts_with("TS") && !code.starts_with(REYLO) {
        return None;
    }
    Some(CompilerMessage {
        file: file.to_string(),
        line: l.parse().ok()?,
        column: c.parse().ok()?,
        code: Some(code.to_string()),
        text: text.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_check_too_old_for_the_property_test_is_named() {
        let stderr = "Error: rdra-ish pbt: fast-check reported no run; the property test needs fast-check 4.11 or later\n";
        let found = TypeScript.pbt_setup_failure("", stderr).unwrap();
        assert_eq!(found.name, "CodePbtLibraryMissing");
        assert!(
            found.message.contains("older than 4.11"),
            "{}",
            found.message
        );
        assert!(TypeScript.pbt_setup_failure("", "traces line 3").is_none());
    }

    #[test]
    fn tsc_errors_are_read_with_their_continuation_lines() {
        let out = "src/rdra_contract.ts(9,65): error TS2322: Type 'OrderService' is not assignable to type 'Readonly<{ preparePlace: ... }>'.\n  The types returned by 'preparePlace(...)' are incompatible between these types.\nsrc/order_service.ts(3,1): error TS2304: Cannot find name 'x'.\n";
        let ms = TypeScript.parse_messages(out, "");
        assert_eq!(ms.len(), 2);
        assert_eq!(
            (
                ms[0].file.as_str(),
                ms[0].line,
                ms[0].column,
                ms[0].code.as_deref()
            ),
            ("src/rdra_contract.ts", 9, 65, Some("TS2322"))
        );
        assert!(ms[0].text.contains("'preparePlace(...)'"), "{}", ms[0].text);
        assert_eq!(TypeScript.classify(&ms[0]), Finding::Signature);
        assert_eq!(TypeScript.classify(&ms[1]), Finding::Other);
    }

    #[test]
    fn the_placeholder_of_reylo_is_told_from_a_release() {
        let dir = std::env::temp_dir().join(format!("rdra-ish-reylo-{}", std::process::id()));
        let package = dir.join("node_modules/reylo");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(dir.join("service")).unwrap();
        let found = |text: &str| {
            std::fs::write(package.join("package.json"), text).unwrap();
            empty_reylo(&dir.join("service")).map(|d| d.name)
        };
        let empty = r#"{ "name": "reylo", "version": "0.0.0", "files": ["README.md"] }"#;
        assert_eq!(found(empty).as_deref(), Some("CodeReyloEmpty"));
        let release =
            r#"{ "name": "reylo", "version": "0.13.0", "typescript": { "contentMapper": {} } }"#;
        assert_eq!(found(release), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_statement_without_a_type_is_the_cause() {
        let out = "src/svc/stores.ts(9,2): error TS2345: Argument of type 'A' is not assignable to parameter of type 'B'.\nsrc/svc/sql/queries/order_load.sql(1,1): error reylo6: no such table: Order\n";
        let cause = (TypeScript.build_cause(&TypeScript.parse_messages(out, ""))).unwrap();
        assert_eq!(cause.name, "CodeSqlUntyped");
        assert!(
            cause.message.contains("1 statement(s)") && cause.message.contains("no such table"),
            "{}",
            cause.message
        );
        assert!(cause.code.unwrap().contains("order_load.sql"));
    }

    #[test]
    fn missing_members_are_read_from_each_code() {
        let message = |code: &str, text: &str| CompilerMessage {
            file: "p.ts".to_string(),
            line: 1,
            column: 1,
            code: Some(code.to_string()),
            text: text.to_string(),
        };
        let some = message(
            "TS2739",
            "Type 'Svc' is missing the following properties from type 'ShipUseCase': prepareShip, commitShip",
        );
        assert_eq!(
            TypeScript.missing_members(&some),
            Some((vec!["prepareShip".to_string(), "commitShip".to_string()], 0))
        );
        let many = message(
            "TS2740",
            "Type 'Svc' is missing the following properties from type 'OrderUseCase': prepareA, commitA, prepareB, commitB, and 2 more.",
        );
        let (names, more) = TypeScript.missing_members(&many).unwrap();
        assert_eq!((names.len(), more), (4, 2));
        let one = message(
            "TS2741",
            "Property 'commitSend' is missing in type 'Svc' but required in type 'SendUseCase'.",
        );
        assert_eq!(
            TypeScript.missing_members(&one),
            Some((vec!["commitSend".to_string()], 0))
        );
        assert_eq!(TypeScript.missing_members(&message("TS2322", "x")), None);
    }

    #[test]
    fn a_node_without_type_stripping_or_esm_is_named() {
        let old = "node:internal/modules/esm/get_format:218\n  throw new ERR_UNKNOWN_FILE_EXTENSION(ext, filepath);\nTypeError [ERR_UNKNOWN_FILE_EXTENSION]: Unknown file extension \".ts\"\n\nNode.js v20.11.0";
        let said = TypeScript.run_failure("", old).unwrap();
        assert!(said.contains("needs Node 22.18 or later"), "{said}");
        let cjs = "SyntaxError: Cannot use import statement outside a module\n    at wrapSafe (node:internal/modules/cjs/loader:1861:18)\n\nNode.js v24.21.0";
        let said = TypeScript.run_failure("", cjs).unwrap();
        assert!(said.contains("\"type\": \"module\""), "{said}");
        let report = "rdra-ish conformance: traces line 7: after `Pay 1`, the store differs";
        assert_eq!(
            TypeScript.run_failure("", report).as_deref(),
            Some("traces line 7: after `Pay 1`, the store differs")
        );
    }

    #[test]
    fn a_file_the_probe_cannot_open_is_named() {
        let out = "rdra-ish conformance: the service threw: Error: ENOENT: no such file or directory, open 'src/gen/traces.txt'\n";
        let said = TypeScript.run_failure("", out).unwrap();
        assert!(
            said.starts_with("the probe could not open src/gen/traces.txt: no such file."),
            "{said}"
        );
    }

    #[test]
    fn a_commonjs_build_is_one_finding() {
        let messages = TypeScript.parse_messages(
            "src/rdra_contract.ts(12,1): error TS1287: A top-level 'export' modifier cannot be used on value declarations in a CommonJS module when 'verbatimModuleSyntax' is enabled.\nsrc/domain.ts(46,1): error TS1287: A top-level 'export' modifier cannot be used on value declarations in a CommonJS module when 'verbatimModuleSyntax' is enabled.\n",
            "",
        );
        let cause = TypeScript.build_cause(&messages).unwrap();
        assert_eq!(cause.name, "CodeCommonJs");
        assert!(
            cause
                .message
                .ends_with("2 of the build's 2 error(s) say so"),
            "{}",
            cause.message
        );
        assert!(cause
            .code
            .unwrap()
            .starts_with("src/rdra_contract.ts:12:1  TS1287"));
        assert!(cause.fix.unwrap().contains("\"type\": \"module\""));
        let other = TypeScript.parse_messages(
            "src/rdra_contract.ts(12,1): error TS2741: Property 'commitShip' is missing.\n",
            "",
        );
        assert!(TypeScript.build_cause(&other).is_none());
    }

    #[test]
    fn paths_are_spelled_relative() {
        assert_eq!(
            specifier(Path::new("/p/svc/src"), Path::new("/p/svc/src/d.ts")),
            "./d.ts"
        );
        assert_eq!(
            specifier(Path::new("/p/svc/test"), Path::new("/p/svc/src/d.ts")),
            "../src/d.ts"
        );
        assert_eq!(
            normal(Path::new("/p/model/../svc/./src")),
            PathBuf::from("/p/svc/src")
        );
    }
}
