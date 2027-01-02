//! `codegen --lang rust --conformance <TRACES> -o <FILE> --pbt <FILE>` (experimental,
//! docs/design/pbt-conformance.md, decision 5): the Rust property test, a module beside the
//! domain module that reads it as `super::<stem of -o>`, for proptest with
//! proptest-state-machine.
//!
//! Without proptest: the domain module is the same with and without `--pbt`; the module names
//! the model port, the harness's calls and the runner; and `-o` must name a Rust module.
//!
//! With proptest, a crate per model, built offline from the crates the flake vendors: on
//! `tests/fixtures/codegen/conformance.rdra` the model port passes the traces and 100 generated
//! cases at a pinned seed; the reference service of `conformance_service.rs` passes them too;
//! each planted fault of `pbt_faults.rs` (the Rust twin of `ts_service/pbt_faults.ts`), which
//! the traces pass, fails a generated case, whose shrunk
//! counterexample `conform` replays; `codegen --replay` attributes one of them to the service;
//! and `skip-core` fails the traces first. On `tests/fixtures/codegen/commit.rdra` (run marks,
//! a list of related rows) the reference service of `commit_service.rs` passes, and sampled
//! cases that run `Ship_2` and `Purge` replay to the service. On `samples/ec-site` the model
//! port passes its traces and generated cases, as it does on `replay/reserved.rdra`,
//! `replay/event-first.rdra`, `replay/mark-first.rdra` and `offsets.rdra`.
//!
//! `check --code=run --pbt` on a crate around the reference service: it passes; with
//! `cancel-by-customer`, which `--code=run` passes with its mutant self-check, a generated case
//! fails and is the service's fault (`CodePbtService`); a crate without proptest fails as
//! `CodePbtLibraryMissing`.
//!
//! `RDRA_PROPTEST` names a directory of vendored crates holding every crate
//! `nix/proptest/Cargo.lock` names (`cargo vendor` lays one out too); the flake's dev shell
//! sets it. Without it the cargo part is skipped, unless `RDRA_REQUIRE_PROPTEST=1`, which CI
//! sets.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tool};

const REQUIRE: &str = "RDRA_REQUIRE_PROPTEST";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-pbt-rust-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rdra(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(args)
        .output()
        .expect("runs rdra-ish")
}

/// `codegen --lang rust --conformance` of `model` into `dir` (`domain.rs`, `traces.txt`), with
/// `--pbt pbt.rs` when `pbt`.
fn generate(model: &Path, dir: &Path, pbt: bool) -> Output {
    let (out, traces, test) = (
        dir.join("domain.rs"),
        dir.join("traces.txt"),
        dir.join("pbt.rs"),
    );
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "rust".as_ref(),
        "--conformance".as_ref(),
        traces.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ];
    if pbt {
        args.extend(["--pbt".as_ref(), test.as_os_str()]);
    }
    let output = rdra(&args);
    assert!(output.status.success(), "{}", text(&output));
    output
}

/// The domain module does not change with `--pbt`; the module reads it as `super::domain` and
/// names every action.
#[test]
fn rust_pbt_leaves_the_domain_module_as_it_is() {
    let model = fixtures().join("conformance.rdra");
    let plain = scratch("plain");
    let with = scratch("with");
    generate(&model, &plain, false);
    generate(&model, &with, true);
    let a = std::fs::read_to_string(plain.join("domain.rs")).unwrap();
    let b = std::fs::read_to_string(with.join("domain.rs")).unwrap();
    assert_eq!(a, b, "--pbt changed the domain module");
    assert!(!a.contains("proptest"), "the domain module names proptest");
    let test = std::fs::read_to_string(with.join("pbt.rs")).unwrap();
    for line in [
        "use super::domain::*;",
        "pub struct ModelPort {",
        "impl ConformancePort for ModelPort {",
        "    fn prepare_pay(&mut self, order: OrderId, order_paid_at: DateTime) -> ::core::result::Result<PayOutcome, PayError> {",
        "        let pbt_out = run_pay(pbt_ok(Order::from_row(pbt_r0)), order_paid_at)?;",
        "        let pbt_raised = self.ev_ev_shipped.iter().any(|x| true && x.shipment_id == ev_shipped.shipment_id);",
        "            name: \"Place\",",
        "            args: ::std::vec![pbt_id(0, 1, slots, \"\"), pbt_slots(100, 1, slots, \"\"), pbt_values(&[\"card\", \"cash\"]), pbt_values(&[\"s0\", \"s1\", \"é'\\\"😀\"])],",
        "            creates: ::std::vec![(1, \"Order\")],",
        "fn conf_prepare(conf_port: &mut ModelPort, call: &[&str])",
        "fn conf_abstract(s: &StoreSnapshot)",
        "pub fn pbt<P: ConformancePort>(",
        "::proptest_state_machine::strategy::Sequential::new(",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
}

/// A use case split into transactions (Ship's two steps, linked by a run mark) and a function
/// that takes a list of related rows (Purge reads every Shipment): the model port keeps the
/// marks, checks them after the core, and loads the list as the quantifier ranges over it.
#[test]
fn rust_pbt_covers_run_marks_and_lists_of_related_rows() {
    let dir = scratch("commit-text");
    let output = generate(&fixtures().join("commit.rdra"), &dir, true);
    assert!(
        !text(&output).contains("--pbt leaves out"),
        "{}",
        text(&output)
    );
    let test = std::fs::read_to_string(dir.join("pbt.rs")).unwrap();
    assert!(
        !test
            .contains("unimplemented!(\"rdra-ish unimplemented port\")\n    }\n    fn commit_ship"),
        "{test}"
    );
    for line in [
        "            self.runs.insert(format!(\"Ship Order {}\", m.id), m.step);",
        "            ship_order_runs: self.runs.iter().filter_map(|(k, step)| k.strip_prefix(\"Ship Order \").map(|id| ShipOrderRun { id: pbt_parse(id), step: *step })).collect(),",
        "        let pbt_out = ship2(ShipOrderMark1 { id: order_mark }, shipment_id)?;",
        "        let pbt_marked0 = self.runs.get(&format!(\"Ship Order {}\", order_mark)).copied() == ::core::option::Option::Some(1);",
        "        if !pbt_marked0 {",
        "        if !self.pbt_marks_hold(&pbt_out.clone().into_writes().marks) {",
        "        let pbt_out = run_purge(pbt_ok(Order::from_row(pbt_r0)), &self.t_shipment.values().cloned().collect::<::std::vec::Vec<_>>())?;",
        "            name: \"Ship_2\",",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
    // Ship_2 loads no row, only its mark: it has no NotFound to compare.
    let ship2 = test.split("name: \"Ship_2\",").nth(1).unwrap_or_default();
    assert!(
        ship2
            .split("},")
            .next()
            .unwrap_or_default()
            .contains("one_row: false"),
        "{test}"
    );
}

/// For Rust, `-o` names the module the `--pbt` test reads.
#[test]
fn rust_pbt_takes_a_module_name() {
    let dir = scratch("flags");
    let model = fixtures().join("conformance.rdra");
    let traces = dir.join("t.txt");
    // Not an identifier, a keyword, a file that is no sibling module, the test's own name.
    for (out, test) in [
        ("my-domain.rs", "pbt.rs"),
        ("type.rs", "pbt.rs"),
        ("mod.rs", "pbt.rs"),
        ("domain.rs", "domain.rs"),
    ] {
        let refused = rdra(&[
            "codegen".as_ref(),
            model.as_os_str(),
            "--lang".as_ref(),
            "rust".as_ref(),
            "--conformance".as_ref(),
            traces.as_os_str(),
            "-o".as_ref(),
            dir.join(out).as_os_str(),
            "--pbt".as_ref(),
            dir.join(test).as_os_str(),
        ]);
        assert_eq!(refused.status.code(), Some(1), "{out}: {}", text(&refused));
        assert!(
            text(&refused).contains("name the file of -o as a Rust module"),
            "{out}: {}",
            text(&refused)
        );
    }
}

/// The directory of vendored crates that holds proptest, or `None` (and a skip) without one.
fn proptest() -> Option<PathBuf> {
    if !tool("cargo", REQUIRE) {
        return None;
    }
    let dir = std::env::var_os("RDRA_PROPTEST").map(PathBuf::from);
    let found = dir.as_ref().is_some_and(|d| {
        std::fs::read_dir(d).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("proptest-state-machine")
            })
        })
    });
    if !found_or_skip(
        found,
        "RDRA_PROPTEST names no directory of vendored crates holding proptest",
        REQUIRE,
    ) {
        return None;
    }
    dir
}

/// The runner, after the service: one JSON line per run, or the sampled cases as files.
/// `{SERVICE}` is the arm that makes the reference service.
const RUNNER: &str = r#"
mod pbt;

/// `text` as a JSON string, `null` for none.
fn json(text: Option<&str>) -> String {
    let Some(text) = text else {
        return "null".to_string();
    };
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn report<P: domain::ConformancePort>(new: impl Fn() -> P, traces: &str) {
    let opts = pbt::PbtOptions { runs: Some(100), seed: Some(7), ..pbt::PbtOptions::default() };
    let r = pbt::pbt(&new, traces, &opts);
    let replay = r.counterexample.as_ref().map(|c| match domain::conform(&new, c) {
        Ok(_) => "passed".to_string(),
        Err(why) => why,
    });
    println!(
        "{{\"failure\":{},\"runs\":{},\"counterexample\":{},\"replay\":{},\"command\":{}}}",
        json(r.failure.as_deref()),
        r.runs,
        json(r.counterexample.as_deref()),
        json(replay.as_deref()),
        json(r.replay.as_deref())
    );
}

fn main() {
    let traces = std::fs::read_to_string("traces.txt").expect("reads the traces");
    if let Ok(n) = std::env::var("SAMPLE") {
        let opts = pbt::PbtOptions { seed: Some(11), ..pbt::PbtOptions::default() };
        for (k, case) in pbt::sample(&traces, &opts, n.parse().expect("a count")).iter().enumerate() {
            std::fs::write(format!("case{k}.txt"), case).expect("writes a case");
        }
        return;
    }
    let fault = std::env::var("FAULT").unwrap_or_default();
    let pbt_fault = std::env::var("PBT_FAULT").unwrap_or_default();
    let _ = (&fault, &pbt_fault);
    match std::env::var("SERVICE").as_deref() {
        Ok("service") => {SERVICE},
        _ => report(pbt::ModelPort::default, &traces),
    }
}
"#;

/// A crate in `dir` for `model`, built: the generated files, the runner after `service` (a
/// reference service whose `main` steps aside, `None` for the model port alone), `modules`
/// beside it, and the arm that makes the service. Its binary, named `name`.
fn project(
    model: &Path,
    dir: &Path,
    vendor: &Path,
    name: &str,
    service: Option<(&str, &str)>,
    modules: &[&str],
) -> PathBuf {
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(dir.join(".cargo")).unwrap();
    let (out, traces, test) = (
        src.join("domain.rs"),
        dir.join("traces.txt"),
        src.join("pbt.rs"),
    );
    let made = rdra(&[
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "rust".as_ref(),
        "--conformance".as_ref(),
        traces.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
        "--pbt".as_ref(),
        test.as_os_str(),
    ]);
    assert!(made.status.success(), "{}", text(&made));
    let deps = repo().join("nix/proptest");
    let manifest = std::fs::read_to_string(deps.join("Cargo.toml")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("{manifest}\n[[bin]]\nname = \"{name}\"\npath = \"src/main.rs\"\n"),
    )
    .unwrap();
    std::fs::copy(deps.join("Cargo.lock"), dir.join("Cargo.lock")).unwrap();
    std::fs::write(
        dir.join(".cargo/config.toml"),
        format!(
            "[source.crates-io]\nreplace-with = \"vendored\"\n\n[source.vendored]\ndirectory = {:?}\n",
            vendor.display().to_string()
        ),
    )
    .unwrap();
    let main = match service {
        Some((file, arm)) => {
            let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
            assert_eq!(
                text.matches("\nfn main() {").count(),
                1,
                "{file} moved its main"
            );
            let text = text.replace(
                "\nfn main() {",
                "\n#[allow(dead_code)]\nfn service_main() {",
            );
            format!("{text}{}", RUNNER.replace("{SERVICE}", arm))
        }
        None => format!(
            "#[allow(dead_code)]\nmod domain;\n{}",
            RUNNER.replace("{SERVICE}", "unreachable!()")
        ),
    };
    let mods: String = modules
        .iter()
        .map(|m| {
            std::fs::copy(fixtures().join(m), src.join(m)).unwrap();
            format!("mod {};\n", m.trim_end_matches(".rs"))
        })
        .collect();
    std::fs::write(src.join("main.rs"), format!("{main}{mods}")).unwrap();
    // One target directory for every crate of the run: proptest compiles once.
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("codegen-pbt-rust");
    let built = Command::new("cargo")
        .args(["build", "--offline", "--locked", "--quiet"])
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", &target)
        .env("RUSTFLAGS", "-D warnings")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .expect("runs cargo");
    assert!(built.status.success(), "{}", text(&built));
    let exe = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(
        target
            .join("debug")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        &exe,
    )
    .unwrap();
    exe
}

/// The runner's JSON line for `service` under `fault`.
fn run(exe: &Path, dir: &Path, service: &str, fault: &str) -> serde_json::Value {
    let out = Command::new(exe)
        .current_dir(dir)
        .env("SERVICE", service)
        .env("FAULT", fault.strip_prefix("pbt:").map_or(fault, |_| ""))
        .env("PBT_FAULT", fault.strip_prefix("pbt:").unwrap_or(""))
        .env_remove("RDRA_PBT_SEED")
        .env_remove("RDRA_PBT_RUNS")
        .output()
        .expect("runs the property");
    assert!(out.status.success(), "{}", text(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.lines().last().unwrap_or_default())
        .unwrap_or_else(|e| panic!("{e}: {stdout}"))
}

/// Runs the `--replay` command the property printed, with this build's `rdra-ish` on `PATH`:
/// its output, the verdict word last (`... verdict: service`).
fn replay_command(dir: &Path, report: &serde_json::Value) -> String {
    let command = report["command"].as_str().unwrap_or_default();
    assert!(
        command.starts_with("rdra-ish codegen ") && command.contains(" --replay - <<'RDRA_CASE'\n"),
        "{report}"
    );
    let bin = Path::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let out = Command::new("sh")
        .args(["-c", command])
        .current_dir(dir)
        .env("PATH", path)
        .output()
        .expect("runs sh");
    let shown = text(&out);
    let verdict = shown
        .lines()
        .find_map(|l| l.strip_prefix("verdict: "))
        .and_then(|r| r.split(':').next())
        .unwrap_or_default();
    format!("{shown}\nverdict: {verdict}")
}

/// The faults `check --code=run` passes, on the TypeScript service and on this one
/// (docs/design/pbt-conformance.md, "Measurements"): the traces pass them, and the
/// property finds each.
const FAULTS: [&str; 6] = [
    "cancel-by-customer",
    "one-order-per-customer",
    "idempotency-by-time",
    "long-history",
    "ascii-note",
    "lost-update",
];

#[test]
fn the_rust_property_finds_the_faults_check_code_run_passes() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("conformance");
    let exe = project(
        &fixtures().join("conformance.rdra"),
        &dir,
        &vendor,
        "pbt-conformance",
        Some((
            "conformance_service.rs",
            "report(|| pbt_faults::FaultyService::new(&fault, &pbt_fault), &traces)",
        )),
        &["pbt_faults.rs"],
    );
    let model = run(&exe, &dir, "model", "");
    assert_eq!(model["failure"], serde_json::Value::Null, "{model}");
    assert_eq!(model["runs"], 100, "{model}");
    let reference = run(&exe, &dir, "service", "");
    assert_eq!(reference["failure"], serde_json::Value::Null, "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");

    for fault in FAULTS {
        let found = run(&exe, &dir, "service", &format!("pbt:{fault}"));
        let failure = found["failure"].as_str().unwrap_or_default();
        assert!(
            !failure.is_empty() && !failure.starts_with("traces:"),
            "{fault}: {found}"
        );
        assert!(
            found["counterexample"]
                .as_str()
                .is_some_and(|c| c.starts_with("# rdra-ish conformance traces 5\n")),
            "{fault}: {found}"
        );
        // The shrunk case still fails the service; the harness passes one that differs only
        // in a column the traces do not compare.
        let untraced = failure
            .contains("the rows differ from the model's in a column the traces do not compare:");
        assert_eq!(untraced, fault == "ascii-note", "{fault}: {found}");
        assert!(
            found["replay"].as_str().is_some_and(|r| if untraced {
                r == "passed"
            } else {
                r.starts_with("traces line")
            }),
            "{fault}: the counterexample does not fail the service: {found}"
        );
        if ["cancel-by-customer", "ascii-note", "lost-update"].contains(&fault) {
            // The model agrees with every step of the counterexample: the service is wrong.
            let replayed = replay_command(&dir, &found);
            assert!(replayed.ends_with("\nverdict: service"), "{replayed}");
        }
    }

    // A fault the traces show stops the run before any generated case.
    let skip = run(&exe, &dir, "service", "skip-core");
    assert!(
        skip["failure"]
            .as_str()
            .is_some_and(|f| f.starts_with("traces: ")),
        "{skip}"
    );
    assert_eq!(skip["runs"], 0, "{skip}");
}

/// Writes `n` sampled cases with the crate's binary and replays each through the model, which
/// must agree with every step (`verdict: service`): the cases, one after another.
fn sampled_cases_replay(exe: &Path, dir: &Path, model: &Path, n: usize) -> String {
    let sampled = Command::new(exe)
        .current_dir(dir)
        .env("SAMPLE", n.to_string())
        .output()
        .expect("samples cases");
    assert!(sampled.status.success(), "{}", text(&sampled));
    let mut ran = String::new();
    for k in 0..n {
        let case = dir.join(format!("case{k}.txt"));
        ran.push_str(&std::fs::read_to_string(&case).unwrap());
        let out = rdra(&[
            "codegen".as_ref(),
            model.as_os_str(),
            "--replay".as_ref(),
            case.as_os_str(),
        ]);
        // The core takes a date the model never writes there (deadlines.rdra, Extend), and a
        // number of a `@range` the model was not checked at (value_limits.rdra).
        let beyond = [
            " writes the date ",
            " and the model was checked at the numbers ",
        ];
        let outside = text(&out).contains("outside the model: ")
            && beyond.iter().any(|why| text(&out).contains(why));
        if !outside {
            assert_eq!(out.status.code(), Some(0), "case{k}: {}", text(&out));
        }
    }
    ran
}

/// The run marks and the lists of related rows: the reference service of commit.rdra passes
/// the traces and generated cases, and sampled cases that run both steps of Ship and Purge
/// over its list replay to the service.
#[test]
fn the_rust_property_runs_run_marks_and_related_rows_on_the_commit_service() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("commit");
    let model = fixtures().join("commit.rdra");
    let exe = project(
        &model,
        &dir,
        &vendor,
        "pbt-commit",
        Some(("commit_service.rs", "report(Service::default, &traces)")),
        &[],
    );
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let reference = run(&exe, &dir, "service", "");
    assert_eq!(reference["failure"], serde_json::Value::Null, "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");
    let ran = sampled_cases_replay(&exe, &dir, &model, 24);
    for action in ["Ship_2", "Purge"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with("C ") && l.split(' ').nth(2) == Some(action)),
            "no generated case runs {action}"
        );
    }
}

#[test]
fn the_rust_model_port_of_a_domain_sample_passes_its_traces() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("ec-site");
    let model = repo().join("samples/ec-site");
    let exe = project(&model, &dir, &vendor, "pbt-ec-site", None, &[]);
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    sampled_cases_replay(&exe, &dir, &model, 12);
}

/// Whether a case of `ran` books a slot, cancels it and books it again.
fn books_again(ran: &str) -> bool {
    let mut canceled: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    ran.lines().any(|l| {
        let words: Vec<&str> = l.split(' ').collect();
        match words[..] {
            ["T", ..] => canceled.clear(),
            ["C", _, "Cancel", id] => {
                canceled.insert(id.to_string());
            }
            ["C", _, "Book", course, no, room] => {
                return canceled.contains(&format!("{course},mon,{no},{room}"));
            }
            _ => {}
        }
        false
    })
}

/// Keys over several columns, on composite_key.rdra. The reference service passes the traces and
/// generated cases, which book a slot again after it is canceled. A withdrawal that deletes by
/// the student alone, half the key, takes two enrollments to show: the traces pass it, and a
/// generated case fails, whose counterexample replays to the service. On composite_key_many.rdra,
/// whose traces delete one of two rows of a junction table and create it again, and whose use
/// cases write parts of a key as literals, the model port passes the traces and generated cases.
/// Sampled cases of both replay to the service.
#[test]
fn the_rust_property_covers_keys_over_several_columns() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("composite-key");
    let model = fixtures().join("composite_key.rdra");
    let service = (
        "composite_key_service.rs",
        "report(Service::default, &traces)",
    );
    let exe = project(
        &model,
        &dir,
        &vendor,
        "pbt-composite-key",
        Some(service),
        &[],
    );
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let reference = run(&exe, &dir, "service", "");
    assert_eq!(reference["failure"], serde_json::Value::Null, "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");
    let found = run(&exe, &dir, "service", "withdraw-by-student");
    let failure = found["failure"].as_str().unwrap_or_default();
    assert!(
        !failure.is_empty() && !failure.starts_with("traces:"),
        "the traces see the fault, or nothing fails: {found}"
    );
    let replayed = replay_command(&dir, &found);
    assert!(replayed.ends_with("\nverdict: service"), "{replayed}");
    let ran = sampled_cases_replay(&exe, &dir, &model, 24);
    assert!(
        books_again(&ran),
        "no generated case creates a deleted key again"
    );

    let dir = scratch("composite-key-many");
    let model = fixtures().join("composite_key_many.rdra");
    let exe = project(&model, &dir, &vendor, "pbt-composite-many", None, &[]);
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    sampled_cases_replay(&exe, &dir, &model, 24);
}

/// Calls of `updates(..).role(..)` (tests/fixtures/codegen/role_rows.rdra): generated cases settle a
/// transfer, whose accounts no case names, and change a price, and sampled cases replay.
#[test]
fn the_rust_property_covers_rows_by_their_role() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("role-rows");
    let model = fixtures().join("role_rows.rdra");
    let exe = project(&model, &dir, &vendor, "pbt-role-rows", None, &[]);
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&exe, &dir, &model, 24);
    for call in ["SettleTransfer", "ChangePrice"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Conditions on a total (tests/fixtures/codegen/total_rows.rdra): generated cases take the last seat,
/// post an entry and file a claim, and sampled cases replay.
#[test]
fn the_rust_property_covers_a_total() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("total-rows");
    let model = fixtures().join("total_rows.rdra");
    let exe = project(&model, &dir, &vendor, "pbt-total-rows", None, &[]);
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&exe, &dir, &model, 24);
    for call in ["Enrol", "PostEntry", "FileClaim"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Calls of `updates(..).each(..)` (tests/fixtures/codegen/each_rows.rdra): generated cases cancel an
/// order and post a batch, and sampled cases replay to the service.
#[test]
fn the_rust_property_covers_a_call_on_every_matching_row() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = scratch("each-rows");
    let model = fixtures().join("each_rows.rdra");
    let exe = project(&model, &dir, &vendor, "pbt-each-rows", None, &[]);
    let ported = run(&exe, &dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&exe, &dir, &model, 24);
    for call in ["CancelOrder", "Post"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// The fixtures of codegen_pbt.rs's edge cases: a seed row that refers to a row not created
/// yet (reserved), a triggered use case with a condition (event-first), a later split step
/// that moves a row the core also refuses to move (mark-first), additions up to a ceiling
/// (offsets), numbers the caller passes for a nullable column (nullable-inputs), and the current time, which
/// only goes on (deadlines), three-step runs (three-steps), and a key of an entity to itself
/// (self-key). The model port passes its traces and generated cases, and sampled cases replay
/// to the service.
#[test]
fn the_rust_model_port_passes_the_edge_fixtures() {
    let Some(vendor) = proptest() else {
        return;
    };
    for (name, model) in [
        ("reserved", "replay/reserved.rdra"),
        ("event-first", "replay/event-first.rdra"),
        ("mark-first", "replay/mark-first.rdra"),
        ("offsets", "offsets.rdra"),
        ("sum-columns", "sum_columns.rdra"),
        ("derived-sets", "derived_sets.rdra"),
        ("derived-copies", "derived_copies.rdra"),
        ("moved-times", "moved_times.rdra"),
        ("moved-days", "moved_days.rdra"),
        ("derived-times", "derived_times.rdra"),
        ("derived-days", "derived_days.rdra"),
        ("created-copies", "created_copies.rdra"),
        ("given-values", "given_values.rdra"),
        ("given-fields", "given_fields.rdra"),
        ("many-total", "many_total.rdra"),
        ("value-limits", "value_limits.rdra"),
        ("value-formats", "value_formats.rdra"),
        ("id-formats", "id_formats.rdra"),
        ("nullable-inputs", "nullable_inputs.rdra"),
        ("derived-values", "derived_values.rdra"),
        ("caller-values", "caller_values.rdra"),
        ("deadlines", "deadlines.rdra"),
        ("quorum", "quorum"),
        ("compare_keys", "compare_keys"),
        ("same_columns", "same_columns"),
        ("peer_order", "peer_order"),
        ("peer_amount", "peer_amount"),
        ("written_values", "written_values.rdra"),
        ("compare-columns", "compare_columns.rdra"),
        ("compare-amounts", "compare_amounts.rdra"),
        ("compare-times", "compare_times.rdra"),
        ("personal-data", "personal_data.rdra"),
        ("three-steps", "three_steps.rdra"),
        ("self-key", "self_key.rdra"),
        ("key-spellings", "key_spellings.rdra"),
        ("time-keys", "time_keys.rdra"),
        ("clock-keys", "clock_keys.rdra"),
        ("commit-type-entities", "commit_type_entities.rdra"),
    ] {
        let dir = scratch(&format!("edge-{name}"));
        let model = fixtures().join(model);
        let exe = project(&model, &dir, &vendor, &format!("pbt-{name}"), None, &[]);
        let ported = run(&exe, &dir, "model", "");
        assert_eq!(
            ported["failure"],
            serde_json::Value::Null,
            "{name}: {ported}"
        );
        assert_eq!(ported["runs"], 100, "{name}: {ported}");
        sampled_cases_replay(&exe, &dir, &model, 12);
    }
}

/// rdra.toml of a `check --code` project around the Rust reference service with its PBT
/// faults, with the property test `pbt` names.
const PBT_MANIFEST: &str = r#"[model]
name = "shop"

[code.rust]
domain = "../svc/src/domain.rs"
traces = "../svc/tests/traces.txt"
conformance_states = 4096
probe = "../svc/tests/rdra_contract.rs"
service = "svc::service::pbt_faults::FaultyService"
module = "svc::domain"
new = "svc::service::pbt_faults::FaultyService::new(&std::env::var(\"FAULT\").unwrap_or_default(), &std::env::var(\"PBT_FAULT\").unwrap_or_default())"
pbt = "../svc/tests/rdra_pbt.rs"
"#;

/// A project for `check --code`: `model/` with conformance.rdra and [`PBT_MANIFEST`], `svc/` a
/// library crate holding the reference service and its PBT faults, with proptest and
/// proptest-state-machine as dev-dependencies from `vendor` when it is given, and the files
/// `codegen --code` writes.
fn code_project(name: &str, vendor: Option<&Path>) -> PathBuf {
    let dir = scratch(name);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", "svc/src", "svc/tests", "svc/.cargo", ".git"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::copy(
        fixtures().join("conformance.rdra"),
        dir.join("model/order.rdra"),
    )
    .unwrap();
    std::fs::write(dir.join("model/rdra.toml"), PBT_MANIFEST).unwrap();
    let deps = match vendor {
        Some(vendor) => {
            std::fs::write(
                dir.join("svc/.cargo/config.toml"),
                format!(
                    "[source.crates-io]\nreplace-with = \"vendored\"\n\n[source.vendored]\ndirectory = {:?}\n\n[net]\noffline = true\n",
                    vendor.display().to_string()
                ),
            )
            .unwrap();
            "\n[dev-dependencies]\nproptest = \"=1.12.0\"\nproptest-state-machine = \"=0.9.0\"\n"
        }
        None => "",
    };
    std::fs::write(
        dir.join("svc/Cargo.toml"),
        format!("[package]\nname = \"svc\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n{deps}"),
    )
    .unwrap();
    std::fs::write(
        dir.join("svc/src/lib.rs"),
        "#[allow(dead_code)]\npub mod domain;\npub mod service;\n",
    )
    .unwrap();
    let service = std::fs::read_to_string(fixtures().join("conformance_service.rs")).unwrap();
    let service = service.replace(
        "#[path = \"domain.rs\"]\n#[allow(dead_code)] // the service uses part of the module\nmod domain;\nuse domain::*;",
        "use crate::domain::*;",
    );
    let main = service.find("\nfn main()").expect("the service has a main");
    std::fs::write(
        dir.join("svc/src/service.rs"),
        format!(
            "{}\n#[path = \"pbt_faults.rs\"]\npub mod pbt_faults;\n",
            &service[..main]
        ),
    )
    .unwrap();
    let faults = std::fs::read_to_string(fixtures().join("pbt_faults.rs")).unwrap();
    std::fs::write(
        dir.join("svc/src/pbt_faults.rs"),
        faults.replace("use super::domain::*;", "use crate::domain::*;"),
    )
    .unwrap();
    let out = check(&dir, &["codegen", "model", "--code"], "", "");
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        text(&out).contains("rdra_pbt.rs"),
        "codegen --code did not write the property test: {}",
        text(&out)
    );
    dir
}

/// `rdra-ish <args>` in `dir`, the reference service's fault `fault` and PBT fault `pbt_fault`
/// set, with a target directory per project.
fn check(dir: &Path, args: &[&str], fault: &str, pbt_fault: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("FAULT", fault)
        .env("PBT_FAULT", pbt_fault)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env_remove("RDRA_PBT_SEED")
        .env_remove("RDRA_PBT_RUNS")
        .output()
        .expect("runs rdra-ish")
}

/// `check --code=run` on a Rust table with `pbt` (decision 4 of
/// docs/design/pbt-conformance.md): the reference service passes the traces and the generated
/// cases, at the seed given and printed. `cancel-by-customer` passes `--code=run --no-pbt`,
/// the mutant self-check included; without `--no-pbt`, a generated case fails, is replayed through the model, and is the service's fault
/// (`CodePbtService`). The command printed for it replays the case and says the same.
#[test]
fn rust_check_code_run_pbt_attributes_a_fault_the_traces_miss() {
    let Some(vendor) = proptest() else {
        return;
    };
    let dir = code_project("check-pbt", Some(&vendor));
    let args = [
        "check",
        "model",
        "--code=run",
        "--pbt=100",
        "--pbt-seed",
        "7",
        "--mutants",
        "0",
    ];
    let pass = check(&dir, &args, "", "");
    let shown = text(&pass);
    assert!(pass.status.success(), "{shown}");
    assert!(
        shown.contains("  pbt: 100 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && shown.contains(" (seed 7): no difference from the model port"),
        "{shown}"
    );

    let traces_alone = check(
        &dir,
        &["check", "model", "--code=run", "--no-pbt"],
        "",
        "cancel-by-customer",
    );
    assert!(traces_alone.status.success(), "{}", text(&traces_alone));

    let fails = check(&dir, &args, "", "cancel-by-customer");
    let shown = text(&fails);
    assert_eq!(fails.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("error[CodePbtService]: [code.rust]: a generated case fails (seed 7), and the model agrees with every step of it, so the service is wrong"),
        "{shown}"
    );
    assert!(
        shown.contains(
            "  pbt: a generated case fails (seed 7); replayed through the model: service"
        ),
        "{shown}"
    );
    let stderr = String::from_utf8_lossy(&fails.stderr);
    let start = stderr
        .find("rdra-ish codegen model --replay - <<'RDRA_CASE'\n")
        .unwrap_or_else(|| panic!("no replay command in {stderr}"));
    let end = start
        + stderr[start..]
            .find("\nRDRA_CASE\n")
            .unwrap_or_else(|| panic!("no end of the case in {stderr}"))
        + "\nRDRA_CASE".len();
    let replayed = replay_command(&dir, &serde_json::json!({ "command": &stderr[start..end] }));
    assert!(replayed.ends_with("\nverdict: service"), "{replayed}");
}

/// A table with `pbt` on a crate without proptest fails `--code=run` with one named finding,
/// after the traces pass; with `--no-pbt` the run does not need it.
#[test]
fn rust_check_code_run_pbt_without_proptest_is_named() {
    if !tool("cargo", tools::CODEGEN) {
        return;
    }
    let dir = code_project("check-pbt-no-proptest", None);
    let out = check(
        &dir,
        &["check", "model", "--code=run", "--mutants", "0"],
        "",
        "",
    );
    let shown = text(&out);
    assert_eq!(out.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("error[CodePbtLibraryMissing]: pbt: the crate does not have proptest"),
        "{shown}"
    );
    let plain = check(
        &dir,
        &["check", "model", "--code=run", "--no-pbt", "--mutants", "0"],
        "",
        "",
    );
    assert!(plain.status.success(), "{}", text(&plain));
}
