//! The tests of the functions the user writes (`value_tests`), which `check --code=run` runs after
//! the model's traces. The traces hold the values of their calls themselves, so they pass over a
//! function that computes a wrong one: these tests are what holds it.

use std::path::{Path, PathBuf};

use anyhow::Result;
use rdra_ish_emit::codegen::skeleton::{is_value_test, unwritten_mark};

use super::{
    dense, execute, in_name, panic_report, skeletons, test_database, Backend, CodeDiagnostic,
    Stepped, Target,
};
use crate::paths::shown;

/// The option of `node --test` that asks for the lines [`Backend::ran_a_test_of`] reads. The
/// command a message shows leaves it out: it is long, and no reader needs it.
pub(super) const REPORTER: &str = "--test-reporter";

/// The test file of one values function.
pub(crate) struct TestFile {
    /// The use case's function.
    pub subject: String,
    /// Relative to rdra.toml.
    pub path: PathBuf,
    pub text: String,
}

impl TestFile {
    /// Whether its code, not a comment, names the function: `placeOrder`, `place_order` or
    /// `PlaceOrder`, by the language.
    fn names_its_function(&self, lang: &str) -> bool {
        let function = match lang {
            "rust" => stem(&self.path),
            "ts" => {
                let mut chars = self.subject.chars();
                let first = chars.next().map(|c| c.to_ascii_lowercase());
                first.into_iter().chain(chars).collect()
            }
            _ => self.subject.clone(),
        };
        // One that is a word of the language has a `_` at its end.
        (dense(&self.text).split(|c| !in_name(c))).any(|w| w.trim_end_matches('_') == function)
    }
}

/// The test files of the table that somebody wrote, the functions with none, and the files that
/// nobody wrote.
fn files(t: &Target<'_>) -> (Vec<TestFile>, Vec<String>, Vec<PathBuf>) {
    let mark = unwritten_mark(t.request.lang);
    let once = skeletons::once(t);
    let (mut written, mut unwritten) = (Vec::new(), Vec::new());
    for (path, s) in once.iter().filter(|(_, s)| is_value_test(&s.about)) {
        let text = std::fs::read_to_string(t.path(path)).unwrap_or_default();
        if !text.is_empty() && !text.contains(mark) {
            written.push(TestFile {
                subject: s.subject.clone(),
                path: path.clone(),
                text,
            });
        } else if !text.is_empty() {
            unwritten.push(path.clone());
        }
    }
    let untested = (once.iter())
        .filter(|(_, s)| s.values && !written.iter().any(|f| f.subject == s.subject))
        .map(|(_, s)| s.subject.clone())
        .collect();
    (written, untested, unwritten)
}

/// Runs them: one finding when a test fails, and the line of the coverage statement on the
/// functions. `None` when none is written: [`skeletons::not_run`] says so then.
pub(super) fn step(backend: &dyn Backend, t: &Target<'_>) -> Option<Result<Stepped>> {
    let (written, untested, unwritten) = files(t);
    if written.is_empty() {
        return None;
    }
    if test_database::left_to_run(t.name, t.target, t.manifest) {
        return Some(Ok((
            Vec::new(),
            vec![format!(
                "  your functions: not tested: `run` of [code.{}] gives its own command a server, and the tests of your functions need one too: name an image as `test_database`, or set {}",
                t.name,
                test_database::URL
            )],
        )));
    }
    let command = backend.service_tests_command(t, &written)?;
    let asked: Vec<&str> = (command.iter().map(String::as_str))
        .filter(|word| !word.starts_with(REPORTER))
        .collect();
    let asked = asked.join(" ");
    eprintln!(
        "running the tests of {} of your functions: {asked}",
        written.len(),
    );
    Some(execute(t, &command, None, &[]).map(|(ok, stdout, stderr)| {
        let all = format!("{stdout}\n{stderr}");
        let ran: Vec<bool> = (written.iter())
            .map(|f| backend.ran_a_test_of(t, f, &all))
            .collect();
        if ok && !ran.contains(&true) {
            let files: Vec<String> = written.iter().map(|f| shown(&t.path(&f.path))).collect();
            return (
                vec![finding(
                    format!("[code.{}]: the command ran no test of your functions (`{asked}`)", t.name),
                    Some(files.join("\n")),
                    "write a test in each of these files, and skip none",
                )],
                Vec::new(),
            );
        }
        if ok {
            let (mut tested, mut untested) = (Vec::new(), untested);
            for (f, ran) in written.iter().zip(ran) {
                let name = &f.subject;
                match (ran, f.names_its_function(t.name)) {
                    (false, _) => untested.push(format!("{name} (no test of its file ran)")),
                    (_, false) => untested.push(format!("{name} (its tests never name it)")),
                    _ => tested.push(name.as_str()),
                }
            }
            let mut parts = Vec::new();
            if !tested.is_empty() {
                parts.push(format!("the tests of {} passed", tested.join(", ")));
            }
            if !untested.is_empty() {
                parts.push(format!("not tested: {}, where a wrong value passes", untested.join(", ")));
            }
            return (Vec::new(), vec![format!("  your functions: {}", parts.join("; "))]);
        }
        eprint!("{stdout}{stderr}");
        let failed = failed_tests(&all);
        // Such a file of an earlier release calls the function as it was generated.
        let broken = unwritten.iter().find(|file| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            failed.is_empty() && all.contains(&format!("{name}:"))
        });
        let fix = match broken {
            Some(file) => format!(
                "nobody has written {}, and it no longer compiles: delete it and run `rdra-ish codegen --code`, which writes one that does",
                shown(&t.path(file))
            ),
            None => "the service conforms to the model's traces, so look at the function and at what its test expects".to_string(),
        };
        let what = match failed.len() {
            0 => format!("[code.{}]: the tests of your functions fail (`{asked}`)", t.name),
            _ => format!("[code.{}]: a test of your functions fails: {}", t.name, failed.join(", ")),
        };
        (
            vec![finding(
                what,
                (panic_report(&all).map(|p| p.replacen("the service panicked", "it panicked", 1)))
                    .or_else(|| compile_error(&all))
                    .or_else(|| backend.run_failure(&stdout, &stderr)),
                &fix,
            )],
            Vec::new(),
        )
    }))
}

fn finding(message: String, code: Option<String>, fix: &str) -> CodeDiagnostic {
    CodeDiagnostic {
        name: "CodeServiceTest".to_string(),
        message,
        model: None,
        code,
        fix: Some(fix.to_string()),
        warning: false,
    }
}

/// The first error of `rustc` in `out`, with its place: the tests did not compile.
fn compile_error(out: &str) -> Option<String> {
    let mut lines = out.lines().skip_while(|l| !l.starts_with("error"));
    let error = lines.next()?;
    let place = lines.next().and_then(|l| l.trim().strip_prefix("--> "));
    Some(match place {
        Some(place) => format!("{place}: {error}"),
        None => error.to_string(),
    })
}

/// The failed tests in the output of `cargo test`, `go test` or `node --test`, by name.
fn failed_tests(out: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in out.lines().map(str::trim) {
        let rust = line
            .strip_prefix("test ")
            .and_then(|l| l.strip_suffix(" ... FAILED"));
        let go = line.strip_prefix("--- FAIL: ");
        let node = line.strip_prefix("✖ ").filter(|l| l.ends_with("ms)"));
        let name = rust.or_else(|| go.or(node).and_then(|l| Some(l.rsplit_once(" (")?.0)));
        if let Some(name) = name.filter(|n| !names.iter().any(|known| known == n)) {
            names.push(name.to_string());
        }
    }
    names
}

/// The name of each `func Test..` of a Go file.
pub(super) fn go_tests(text: &str) -> Vec<&str> {
    (text.lines())
        .filter_map(|l| l.strip_prefix("func ")?.split_once('('))
        .map(|(name, _)| name)
        .filter(|name| name.starts_with("Test") && *name != "TestMain")
        .collect()
}

/// The stem of the use case's file: `place_order` of `place_order.test.rs`.
pub(super) fn stem(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.split('.').next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::{failed_tests, go_tests};

    #[test]
    fn a_failed_test_is_named_in_each_language() {
        let rust =
            "test service::pay_test::pays ... ok\ntest service::pay_test::adds_up ... FAILED\n";
        assert_eq!(failed_tests(rust), ["service::pay_test::adds_up"]);
        let go =
            "--- PASS: TestShip (0.00s)\n--- FAIL: TestPayValues (0.01s)\n    pay_test.go:3: no\n";
        assert_eq!(failed_tests(go), ["TestPayValues"]);
        // Node lists a failed test again under `failing tests:`.
        let node = "✔ a (1ms)\n✖ Pay computes its values (2.5ms)\nℹ fail 1\n✖ failing tests:\n✖ Pay computes its values (2.5ms)\n";
        assert_eq!(failed_tests(node), ["Pay computes its values"]);
    }

    #[test]
    fn the_tests_of_a_go_file_are_its_test_functions() {
        let text = "package s\n\nfunc TestPayValues(t *testing.T) {\n}\n\nfunc helper() {}\nfunc TestMain(m *testing.M) {}\n";
        assert_eq!(go_tests(text), ["TestPayValues"]);
    }
}
