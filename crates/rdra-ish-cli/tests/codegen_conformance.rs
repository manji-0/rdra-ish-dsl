//! The conformance harness `codegen --conformance` prints tells a service that keeps to the
//! model from one that does not. On `tests/fixtures/codegen/conformance.rdra`, an in-memory
//! service per language (Rust, Go, TypeScript) built on the generated core passes `conform` /
//! `Conform` along the traces, and each planted fault fails it at the call that shows it:
//!
//! - `skip-core`: Pay writes the tag itself, so `paid_at` and `qty` are not what the model
//!   holds after Pay.
//! - `drop-row`: Ship stores the order but not the shipment the core returns.
//! - `accept-disabled`: Cancel cancels a shipped order, a call the model refuses.
//! - `unconditional`: every commit writes without checking what its rows still are, so a
//!   second Place prepared before the first commits overwrites the order (#332).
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
            "rdra-ish-codegen-conformance-{}",
            std::process::id()
        ))
        .join(lang);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The code in `lang` and its traces, written into `dir`.
fn generate(lang: &str, dir: &Path, file: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(dir.join(file))
        .arg("--conformance")
        .arg(dir.join("traces.txt"))
        .arg(fixture().join("conformance.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The traces of the fixture where the caller of Place gives the order's key, written into `dir`.
/// The generated code stays the same but for what its comments say.
fn given_key_traces(dir: &Path) {
    let source = std::fs::read_to_string(fixture().join("conformance.rdra")).unwrap();
    let model = dir.join("given.rdra");
    std::fs::write(&model, format!("{source}chooses(Place, Order.id)\n")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "ts", "-o"])
        .arg(dir.join("given.ts.txt"))
        .arg("--conformance")
        .arg(dir.join(GIVEN))
        .arg(&model)
        .output()
        .expect("runs rdra-ish");
    assert!(output.status.success(), "{}", text(&output));
}

const TRACES: &str = "traces.txt";
const GIVEN: &str = "given-traces.txt";

/// Each fault, and what the harness reports for it.
const FAULTS: [(&str, &str); 6] = [
    (
        "skip-core",
        "after `Pay 101 2026-01-01T00:00:00Z`, the store differs from the model:\n  model only: Order 101 status=paid paid_at=+ qty=2 customer_id=1",
    ),
    ("drop-row", "model only: Shipment 201 status=packed order_id=101"),
    (
        "accept-disabled",
        "the model refuses `Cancel 101` here, and the service ran it",
    ),
    (
        "unconditional",
        "the service committed `Pay 101 2026-01-01T00:00:00Z`, prepared before `Pay 101 2026-01-01T00:00:00Z` changed a row it writes",
    ),
    (
        "missing-not-enabled",
        "here with NotFound, and the service refused it with NotEnabled",
    ),
    (
        "store-fails",
        "the service failed on `Place 1 101 card s`\nthe connection was lost",
    ),
];

fn check(lang: &str, run: impl Fn(&str, &str) -> Output) {
    let passed = run(TRACES, "");
    let out = text(&passed);
    assert!(
        passed.status.success(),
        "{lang}: the reference service fails:\n{out}"
    );
    assert!(
        out.contains("ok 11 traces, 21 calls, 11 refusals, 7 interleavings"),
        "{lang}: the reference service checked less than expected:\n{out}"
    );
    for (fault, report) in FAULTS {
        let failed = run(TRACES, fault);
        let out = text(&failed);
        assert!(!failed.status.success(), "{lang}: {fault} passes:\n{out}");
        // `go test` indents the lines of a message, so each line is looked for on its own.
        assert!(
            report.lines().all(|line| out.contains(line.trim())),
            "{lang}: {fault} fails for another reason:\n{out}"
        );
    }
    // Where the caller gives the key, a second Place with the key of a row is refused.
    let passed = run(GIVEN, "");
    let out = text(&passed);
    assert!(
        passed.status.success() && out.contains("12 refusals"),
        "{lang}: the reference service on a key the caller gives:\n{out}"
    );
    let out = text(&run(GIVEN, "unconditional"));
    assert!(
        out.contains("the model refuses `Place 1 101 card s` here, and the service ran it"),
        "{lang}: a service that stores a second row under one key:\n{out}"
    );
}

#[test]
fn rust_harness_tells_faults_apart() {
    let dir = scratch("rust");
    generate("rust", &dir, "domain.rs");
    given_key_traces(&dir);
    std::fs::copy(
        fixture().join("conformance_service.rs"),
        dir.join("service.rs"),
    )
    .unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("service{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new(rustc)
        .args(["--edition", "2021", "-D", "warnings", "-o"])
        .arg(&exe)
        .arg(dir.join("service.rs"))
        .output()
        .expect("runs rustc");
    assert!(built.status.success(), "rustc:\n{}", text(&built));
    check("rust", |traces, fault| {
        Command::new(&exe)
            .arg(dir.join(traces))
            .env("FAULT", fault)
            .output()
            .expect("runs the service")
    });
}

#[test]
fn go_harness_tells_faults_apart() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go");
    generate("go", &dir, "domain.go");
    given_key_traces(&dir);
    std::fs::copy(
        fixture().join("conformance_service_test.go"),
        dir.join("service_test.go"),
    )
    .unwrap();
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    check("go", |traces, fault| {
        Command::new("go")
            .args(["test", "-count=1", "-v", "./..."])
            .current_dir(&dir)
            .env("FAULT", fault)
            .env("TRACES", dir.join(traces))
            .output()
            .expect("runs go test")
    });
}

#[test]
fn typescript_harness_tells_faults_apart() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts");
    generate("ts", &dir, "domain.ts");
    given_key_traces(&dir);
    std::fs::copy(
        fixture().join("conformance_service.ts"),
        dir.join("service.ts"),
    )
    .unwrap();
    let built = Command::new("tsc")
        .args([
            "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
        ])
        .arg(dir.join("out"))
        .arg(dir.join("service.ts"))
        .output()
        .expect("runs tsc");
    assert!(built.status.success(), "tsc:\n{}", text(&built));
    check("ts", |traces, fault| {
        Command::new("node")
            .arg(dir.join("out/service.js"))
            .arg(dir.join(traces))
            .env("FAULT", fault)
            .output()
            .expect("runs the service")
    });
}

/// A use case that chooses the target of a lifecycle column other than the state column has
/// one function per target; the traces run every move of each, with the target the move
/// took (#439).
#[test]
fn every_target_of_a_second_lifecycle_column_is_run() {
    let dir = scratch("choice");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "rust", "-o"])
        .arg(dir.join("domain.rs"))
        .arg("--conformance")
        .arg(dir.join("traces.txt"))
        .arg(fixture().join("choice_column.rdra"))
        .output()
        .expect("runs rdra-ish");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("  patterns: 6 run and 5 refused, every one of the model\n"),
        "{stderr}"
    );
    let traces = std::fs::read_to_string(dir.join("traces.txt")).unwrap();
    for target in ["at_fault", "no_fault"] {
        assert!(
            traces
                .lines()
                .any(|l| l.starts_with("C ") && l.ends_with(&format!(" Decide 1 {target}"))),
            "{traces}"
        );
    }
}

/// What `codegen --conformance` says of the traces of `source` at `states` states.
fn coverage_at(name: &str, source: &str, states: &str) -> String {
    let dir = scratch(name);
    let model = dir.join("model.rdra");
    std::fs::write(&model, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args([
            "codegen",
            "--lang",
            "ts",
            "--conformance-states",
            states,
            "-o",
        ])
        .arg(dir.join("domain.ts"))
        .arg("--conformance")
        .arg(dir.join(TRACES))
        .arg(&model)
        .output()
        .expect("runs rdra-ish");
    assert!(output.status.success(), "{}", text(&output));
    text(&output)
}

/// Where the BFS stops at its cap over the numbers `check` runs at, the traces take fewer numbers
/// before they give up a row or the refused calls, and say so.
#[test]
fn traces_take_fewer_numbers_before_they_stop_at_the_cap() {
    let source = std::fs::read_to_string(fixture().join("stock_numbers.rdra")).unwrap();
    let whole = coverage_at("numbers-whole", &source, "262144");
    assert!(whole.contains("(Item=2, Line=2), Int 0..5\n"), "{whole}");
    let fewer = coverage_at("numbers-fewer", &source, "500");
    for part in [
        "(Item=2, Line=2), Int 0..1 (the model was checked at 0..5, where the BFS stops at its cap)",
        "BFS: complete",
    ] {
        assert!(fewer.contains(part), "{part}: {fewer}");
    }
    assert!(!fewer.contains("never run"), "{fewer}");
    // A `@range` asks for one of its numbers, not for one past its lowest.
    let ranged = source.replace("  qty: Int\n", "  qty: Int @range(1..8)\n");
    assert_ne!(ranged, source);
    let fewer = coverage_at("numbers-ranged", &ranged, "150");
    assert!(fewer.contains("Int 0..1 ("), "{fewer}");
}

/// A range at which a condition can only hold, or only fail, is not taken: `Bulk` runs from 3 on, and
/// `Few` refuses from 4 on.
#[test]
fn traces_keep_the_numbers_a_condition_compares_with() {
    let source = std::fs::read_to_string(fixture().join("stock_numbers.rdra")).unwrap();
    for (name, holds) in [("bulk", ">= 3"), ("few", "<= 3")] {
        let source = format!(
            "{source}usecase Clear \"Clear\"\nupdates(Clear, Item)\nsets(Clear, Item.stock == 0)\n\
             condition Limit \"Limit\"\nholds(Limit, Item.stock {holds})\napplies_to(Limit, Clear)\n"
        );
        let stopped = coverage_at(&format!("{name}-kept"), &source, "500");
        assert!(stopped.contains("Int 0..5\n"), "{stopped}");
        let stops = "BFS: stopped at its cap of 500 states";
        assert!(stopped.contains(stops), "{stopped}");
        let fewer = coverage_at(&format!("{name}-enough"), &source, "20000");
        assert!(fewer.contains("Int 0..4 ("), "{fewer}");
        assert!(
            fewer.contains("every one of the model at these numbers"),
            "{fewer}"
        );
        assert!(!fewer.contains("never run"), "{fewer}");
        assert!(fewer.contains("never refused: 1 (AddItem)"), "{fewer}");
    }
}

/// The model writes 0 for a number past its range, and the code writes the number: the traces keep
/// each number a `@default` or a `sets` writes.
#[test]
fn traces_keep_the_numbers_the_model_writes() {
    let source = std::fs::read_to_string(fixture().join("stock_numbers.rdra")).unwrap();
    let default = format!(
        "{}condition Few \"Few\"\nholds(Few, Line.qty <= Item.most)\napplies_to(Few, Sell)\n",
        source.replace("  stock: Int\n", "  stock: Int\n  most: Int @default(3)\n")
    );
    let sets = format!(
        "{source}usecase Reset \"Reset\"\nupdates(Reset, Item)\nsets(Reset, Item.stock == 3)\n"
    );
    for (name, source, states) in [("default", default, "20000"), ("sets", sets, "40000")] {
        let stopped = coverage_at(&format!("{name}-kept"), &source, "500");
        assert!(stopped.contains("Int 0..5\n"), "{stopped}");
        let fewer = coverage_at(&format!("{name}-enough"), &source, states);
        assert!(fewer.contains("Int 0..4 ("), "{fewer}");
        let dir = scratch(&format!("{name}-enough"));
        let traces = std::fs::read_to_string(dir.join(TRACES)).unwrap();
        assert!(traces.contains("\n# traces: Int 0..4, below those bounds\n"));
    }
    // A number that a condition reads through a derived column, or compares with the caller's.
    let source = source.replace(".many()", "");
    let step = "usecase Step \"Step\"\nupdates(Step, Item)\nchooses(Step, Item.price)\napplies_to(Limit, Step)\ncondition Limit \"Limit\"\n";
    let low = source.replace(
        "  stock: Int\n",
        "  stock: Int\n  low: Bool @derived(stock <= 3)\n",
    );
    let derived = format!("{low}{step}holds(Limit, Item.low == true)\n");
    let given = format!("{source}{step}holds(Limit, given(Item.price) <= 3)\n");
    for (name, source, states) in [("derived", derived, "120"), ("given", given, "500")] {
        let fewer = coverage_at(name, &source, states);
        assert!(fewer.contains("Int 0..4 ("), "{fewer}");
    }
}
