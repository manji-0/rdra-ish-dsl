//! An entity whose primary key is over several columns gets an id type of them, and contracts
//! and conformance traces that name its rows by it (docs/codegen.md, "Types"). On
//! `tests/fixtures/codegen/composite_key.rdra` a service per language, whose store is keyed by
//! the generated ids, passes the harness, and with `FAULT=half-key`, which finds a row by the
//! first column of its key, fails: the traces name rows that differ from a stored one in each
//! column of the key. The model adapter, which names a row by one value, says that it does not
//! cover the model. The property tests of `--pbt` on this fixture, and `--replay` on their cases,
//! are in tests/codegen_pbt.rs, tests/codegen_pbt_rust.rs and tests/codegen_pbt_go.rs.
//!
//! A compiler missing from PATH skips its language, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`, which CI sets in the dev shell.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, tools, CODEGEN};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(lang: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!(
            "rdra-ish-codegen-composite-key-{}",
            std::process::id()
        ))
        .join(lang);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The code of the fixture in `lang`, written to `dir/file`, with its traces.
fn generate(lang: &str, dir: &Path, file: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(dir.join(file))
        .arg("--conformance")
        .arg(dir.join("traces.txt"))
        .arg(fixture().join("composite_key.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn check(lang: &str, run: impl Fn(&str) -> Output) {
    let passed = run("");
    let out = text(&passed);
    assert!(
        passed.status.success() && out.contains("ok "),
        "{lang}: the service fails:\n{out}"
    );
    let failed = run("half-key");
    let out = text(&failed);
    assert!(!failed.status.success(), "{lang}: half-key passes:\n{out}");
    assert!(
        out.contains("the model refuses `"),
        "{lang}: half-key fails for another reason:\n{out}"
    );
}

fn run_ok(cmd: &mut Command, what: &str) {
    let out = cmd.output().expect(what);
    assert!(out.status.success(), "{what}:\n{}", text(&out));
}

#[test]
fn rust_service_finds_rows_by_every_column_of_a_key() {
    let dir = scratch("rust");
    generate("rust", &dir, "domain.rs");
    std::fs::copy(
        fixture().join("composite_key_service.rs"),
        dir.join("service.rs"),
    )
    .unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("service{}", std::env::consts::EXE_SUFFIX));
    run_ok(
        Command::new(rustc)
            .args(["--edition", "2021", "-D", "warnings", "-o"])
            .arg(&exe)
            .arg(dir.join("service.rs")),
        "rustc",
    );
    check("rust", |fault| {
        Command::new(&exe)
            .arg(dir.join("traces.txt"))
            .env("FAULT", fault)
            .output()
            .expect("runs the service")
    });
}

#[test]
fn go_service_finds_rows_by_every_column_of_a_key() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go");
    generate("go", &dir, "domain.go");
    std::fs::copy(
        fixture().join("composite_key_service_test.go"),
        dir.join("service_test.go"),
    )
    .unwrap();
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    check("go", |fault| {
        Command::new("go")
            .args(["test", "-count=1", "-v", "./..."])
            .current_dir(&dir)
            .env("FAULT", fault)
            .env("TRACES", dir.join("traces.txt"))
            .output()
            .expect("runs go test")
    });
}

#[test]
fn typescript_service_finds_rows_by_every_column_of_a_key() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts");
    generate("ts", &dir, "domain.ts");
    std::fs::copy(
        fixture().join("composite_key_service.ts"),
        dir.join("service.ts"),
    )
    .unwrap();
    run_ok(
        Command::new("tsc")
            .args([
                "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
            ])
            .arg(dir.join("out"))
            .arg(dir.join("service.ts")),
        "tsc",
    );
    check("ts", |fault| {
        Command::new("node")
            .arg(dir.join("out/service.js"))
            .arg(dir.join("traces.txt"))
            .env("FAULT", fault)
            .output()
            .expect("runs the service")
    });
}

/// The model adapter does not cover a key over several columns, and says which entity has one.
#[test]
fn the_adapter_refuses_the_model() {
    let dir = scratch("refused");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "rust", "--adapter", "-o"])
        .arg(dir.join("adapter.rs"))
        .arg("--conformance")
        .arg(dir.join("traces.txt"))
        .arg(fixture().join("composite_key.rdra"))
        .output()
        .expect("runs rdra-ish");
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(
        said.contains("the primary key of entity Enrollment is over several columns"),
        "{said}"
    );
}

/// The traces' own claims hold of a store that knows a row by its key: two use cases that create
/// rows with different keys do not race for a row, though the model creates each in the same slot;
/// a raise on a deleted row keeps the key the row had.
#[test]
fn the_traces_name_a_row_by_its_key_alone() {
    let dir = scratch("many");
    let traces = dir.join("traces.txt");
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "ts", "-o"])
        .arg(dir.join("domain.ts"))
        .arg("--conformance")
        .arg(&traces)
        .arg(fixture().join("composite_key_many.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(out.status.success(), "{}", text(&out));
    let traces = std::fs::read_to_string(traces).unwrap();
    let races: Vec<&str> = traces.lines().filter(|l| l.starts_with("I ")).collect();
    for action in ["AddFront", "AddVip"] {
        let twice = |l: &&&str| l.matches(action).count() == 2;
        assert!(
            races.iter().any(|l| twice(&l)),
            "no race of {action} with itself"
        );
    }
    let apart = |l: &&&str| l.contains("AddFront") && l.contains("AddVip");
    assert_eq!(races.iter().find(|l| apart(l)), None);

    // The model takes back no raise, so a trace's states only add to them.
    let mut states: std::collections::HashMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::HashMap::new();
    let mut state = "";
    let mut held: Option<&str> = None;
    let mut kept = 0;
    for l in traces.lines() {
        let words: Vec<&str> = l.split(' ').collect();
        match words[..] {
            ["S", id] => state = id,
            ["A", "raised", _, _, id] => {
                states.entry(state).or_default().insert(id);
            }
            ["T", id] => held = Some(id),
            ["C", id, action, ..] => {
                let before = held
                    .and_then(|h| states.get(h))
                    .cloned()
                    .unwrap_or_default();
                let after = states.get(id).cloned().unwrap_or_default();
                assert!(
                    before.is_subset(&after),
                    "`{l}` renames a raise: {before:?} to {after:?}"
                );
                kept += usize::from(action == "Remove" && before.len() == 2);
                held = Some(id);
            }
            _ => {}
        }
    }
    assert!(kept > 0, "no trace removes an item where two were raised");
}
