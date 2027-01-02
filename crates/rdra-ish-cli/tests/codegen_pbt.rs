//! `codegen --lang ts --conformance <TRACES> -o <FILE> --pbt <FILE>` (experimental,
//! docs/design/pbt-conformance.md): the property test file it writes beside the domain module.
//!
//! Without Node: the domain module is the same with and without `--pbt`, and the flag's limits
//! (TypeScript only, with `--conformance` and `-o`, in the directory of `-o`).
//!
//! With Node, `tsc` and fast-check: on `tests/fixtures/codegen/conformance.rdra` the test file
//! type-checks under `--strict`; its model port passes the traces; the reference service of
//! `ts_service/order_service.ts` passes the traces and 100 generated cases at a pinned seed;
//! the planted fault `cancel-by-customer` (`ts_service/pbt_faults.ts`), which needs two orders
//! to show and which `check --code=run` passes, fails a generated case, whose shrunk
//! counterexample `conform` replays and `codegen --replay` attributes to the service; and
//! `skip-core` fails the traces first. A core edited so that Place gives a second order
//! another quantity (a bug the traces cannot see) fails a generated case against a service on
//! the unedited core, and `codegen --replay` attributes it to the core. On `samples/ec-site`
//! and on `tests/fixtures/codegen/offsets.rdra`, whose use cases add to a column up to its ceiling
//! and are refused past it, the model port passes its traces and generated cases. On
//! `tests/fixtures/codegen/replay/reserved.rdra`, whose seed row refers to an account not created
//! yet, generated cases create accounts in the model's order and replay to the service. On
//! `tests/fixtures/codegen/replay/event-first.rdra`, whose triggered use case has a condition,
//! the model port passes its traces, and generated refusals of that use case have the model's
//! kind and replay to the service. On `tests/fixtures/codegen/replay/mark-first.rdra`, whose
//! second step of a split use case moves a row the functions also refuse to move, the model port
//! checks the run mark after the core and passes its traces.
//!
//! On `tests/fixtures/codegen/composite_key.rdra` and `composite_key_many.rdra`, whose rows are named
//! by keys over several columns, the property finds a withdrawal by half the key.
//!
//! `RDRA_FAST_CHECK` names a `node_modules` directory that holds fast-check; the flake's dev
//! shell sets it to a pinned copy. Without it the Node part is skipped, unless
//! `RDRA_REQUIRE_FAST_CHECK=1`, which CI sets.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tools};

const REQUIRE: &str = "RDRA_REQUIRE_FAST_CHECK";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-pbt-{}", std::process::id()))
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

/// `codegen --lang ts --conformance` of `model` into `dir`, with `--pbt pbt.ts` when `pbt`.
fn generate(model: &Path, dir: &Path, pbt: bool) -> Output {
    let (out, traces, test) = (
        dir.join("domain.ts"),
        dir.join("traces.txt"),
        dir.join("pbt.ts"),
    );
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "ts".as_ref(),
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

/// The domain module does not change with `--pbt`; the test imports it and names every action.
#[test]
fn pbt_leaves_the_domain_module_as_it_is() {
    let model = fixtures().join("conformance.rdra");
    let plain = scratch("plain");
    let with = scratch("with");
    generate(&model, &plain, false);
    generate(&model, &with, true);
    let a = std::fs::read_to_string(plain.join("domain.ts")).unwrap();
    let b = std::fs::read_to_string(with.join("domain.ts")).unwrap();
    assert_eq!(a, b, "--pbt changed the domain module");
    let test = std::fs::read_to_string(with.join("pbt.ts")).unwrap();
    for line in [
        "import * as fc from \"fast-check\";",
        "import * as d from \"./domain.ts\";",
        "export class ModelPort implements d.ConformancePort {",
        "  readonly preparePay = async ({ order, orderPaidAt }: Readonly<{ order: d.OrderId; orderPaidAt: d.DateTime }>): Promise<d.Result<d.PayOutcome, d.PayError>> => {",
        "    return d.runPay({ order: $ok(d.Order.fromRow($r0)), orderPaidAt });",
        "    if ($out.ok && !this.ev.EvShipped.some((x) => $idText(\"Shipment\", x.shipment_id) === $idText(\"Shipment\", evShipped.shipment_id))) return this.anyRefusal(\"Send\");",
        "  \"Place\": {",
        "    args: (k) => [$id(0, 1, k), $slots(100, 1, k), [\"card\", \"cash\"], [\"s0\", \"s1\", \"é'\\\"😀\"]],",
        "export async function pbt(",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
}

/// A use case split into transactions (Ship's two steps, linked by a run mark) and a function
/// that takes a list of related rows (Purge reads every Shipment, so that none names the order)
/// are in the test, with the domain module unchanged: the model port keeps the marks and loads
/// the list as the quantifier ranges over it, every present row of the entity.
#[test]
fn pbt_covers_run_marks_and_lists_of_related_rows() {
    let model = fixtures().join("commit.rdra");
    let plain = scratch("commit-plain");
    let with = scratch("commit-with");
    generate(&model, &plain, false);
    let output = generate(&model, &with, true);
    assert!(
        !text(&output).contains("--pbt leaves out"),
        "{}",
        text(&output)
    );
    let a = std::fs::read_to_string(plain.join("domain.ts")).unwrap();
    let b = std::fs::read_to_string(with.join("domain.ts")).unwrap();
    assert_eq!(a, b, "--pbt changed the domain module");
    let test = std::fs::read_to_string(with.join("pbt.ts")).unwrap();
    assert!(!test.contains("Unimplemented"), "{test}");
    for line in [
        "      ship_order_runs: new Map(s.ship_order_runs.map((m) => [$idText(\"Order\", m.id), m])),",
        "    ship_order_runs: [...this.runs.ship_order_runs.values()],",
        "    }) && this.marksHold(w.marks);",
        "    if ($out.ok && this.runs.ship_order_runs.get($idText(\"Order\", orderMark))?.step !== 1) return this.anyRefusal(\"Ship\");",
        "    const $out = d.ship2({ orderMark: { usecase: \"Ship\", step: 1, id: orderMark }, shipmentId });",
        "    if ($out.ok && !this.marksHold(d.Ship1Outcome.writes($out.value).marks)) return this.anyRefusal(\"Ship\");",
        "    return d.runPurge({ order: $ok(d.Order.fromRow($r0)), shipmentRows: [...this.t.Shipment.values()] });",
        "  \"Ship_2\": {",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
    // Ship_2 loads no row, only its mark: it has no NotFound to compare.
    assert!(
        test.contains("return r.ok ? { ok: true, value: (m2) => m2.commitShip2(r.value) } : r;\n    },\n    oneRow: false,"),
        "{test}"
    );
}

/// `--pbt` (here for TypeScript; Rust and Go in tests/codegen_pbt_rust.rs and
/// tests/codegen_pbt_go.rs) needs `--conformance` and `-o` in its own directory.
#[test]
fn pbt_takes_typescript_with_conformance_and_out() {
    let dir = scratch("flags");
    let model = fixtures().join("conformance.rdra");
    let (traces, out, test) = (dir.join("t.txt"), dir.join("domain.ts"), dir.join("pbt.ts"));
    let no_out = rdra(&[
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "ts".as_ref(),
        "--conformance".as_ref(),
        traces.as_os_str(),
        "--pbt".as_ref(),
        test.as_os_str(),
    ]);
    assert_eq!(no_out.status.code(), Some(2), "{}", text(&no_out));
    let elsewhere = dir.join("sub");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let apart = rdra(&[
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "ts".as_ref(),
        "--conformance".as_ref(),
        traces.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
        "--pbt".as_ref(),
        elsewhere.join("pbt.ts").as_os_str(),
    ]);
    assert_eq!(apart.status.code(), Some(1), "{}", text(&apart));
    assert!(
        text(&apart).contains("put the test in the directory of -o"),
        "{}",
        text(&apart)
    );
}

/// The `node_modules` directory that holds fast-check, or `None` (and a skip) without one.
fn fast_check() -> Option<PathBuf> {
    if !found_or_skip(
        cfg!(unix),
        "the fast-check project links node_modules, which needs Unix",
        REQUIRE,
    ) || !tools(&["node", "tsc"], REQUIRE)
    {
        return None;
    }
    let dir = std::env::var_os("RDRA_FAST_CHECK").map(PathBuf::from);
    let found = dir
        .as_ref()
        .is_some_and(|d| d.join("fast-check/package.json").is_file());
    if !found_or_skip(
        found,
        "RDRA_FAST_CHECK names no node_modules holding fast-check",
        REQUIRE,
    ) {
        return None;
    }
    dir
}

/// The `node_modules` directories of every fast-check major the generated test supports:
/// `RDRA_FAST_CHECK` (4.x), then `RDRA_FAST_CHECK_5`. Empty (and a skip) without the first.
fn every_fast_check() -> Vec<PathBuf> {
    let Some(four) = fast_check() else {
        return Vec::new();
    };
    let five = std::env::var_os("RDRA_FAST_CHECK_5")
        .map(PathBuf::from)
        .filter(|d| d.join("fast-check/package.json").is_file());
    found_or_skip(
        five.is_some(),
        "RDRA_FAST_CHECK_5 names no node_modules holding fast-check 5",
        REQUIRE,
    );
    std::iter::once(four).chain(five).collect()
}

/// What `run.ts` prints: one JSON line per service it runs.
const RUNNER: &str = r#"import { readFileSync } from "node:fs";
import * as d from "./domain.ts";
import { pbt, ModelPort } from "./pbt.ts";

declare const process: { env: Record<string, string | undefined>; argv: string[] };
declare const console: { log: (line: string) => void };

const lines = readFileSync("traces.txt", "utf8").split("\n");
const service = process.env["SERVICE"] ?? "model";
const make = async (): Promise<() => d.ConformancePort> => {
  if (service === "model") return () => new ModelPort();
  if (service === "unedited") {
    const u = await import("./unedited/order_service.ts");
    return () => new u.OrderService() as unknown as d.ConformancePort;
  }
  const m = await import("./pbt_faults.ts");
  return () => new m.FaultyService() as unknown as d.ConformancePort;
};
const newPort = await make();
const r = await pbt(newPort, lines, { numRuns: 100, seed: 7 });
const replay = r.counterexample === null ? null : await d.conform(newPort, r.counterexample);
console.log(JSON.stringify({ failure: r.failure, runs: r.runs, counterexample: r.counterexample, replay: replay === null ? null : replay.ok ? "passed" : replay.error, command: r.replay }));
"#;

const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "strict": true,
    "target": "es2022",
    "module": "nodenext",
    "noEmit": true,
    "allowImportingTsExtensions": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "exactOptionalPropertyTypes": true,
    "noUncheckedIndexedAccess": true
  },
  "files": ["pbt.ts"]
}
"#;

/// A project in `dir` for `model`: the generated files, fast-check, the runner.
fn project(model: &Path, dir: &Path, modules: &Path) {
    generate(model, dir, true);
    #[cfg(unix)]
    std::os::unix::fs::symlink(modules, dir.join("node_modules")).unwrap();
    #[cfg(not(unix))]
    std::fs::write(dir.join("node_modules.txt"), modules.display().to_string()).unwrap();
    std::fs::write(dir.join("run.ts"), RUNNER).unwrap();
    std::fs::write(dir.join("tsconfig.json"), TSCONFIG).unwrap();
}

/// The runner's JSON line for `service` under `fault`.
fn run(dir: &Path, service: &str, fault: &str) -> serde_json::Value {
    let out = Command::new("node")
        .arg("run.ts")
        .current_dir(dir)
        .env("SERVICE", service)
        .env("FAULT", fault.strip_prefix("pbt:").map_or(fault, |_| ""))
        .env("PBT_FAULT", fault.strip_prefix("pbt:").unwrap_or(""))
        .output()
        .expect("runs node");
    assert!(out.status.success(), "{}", text(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.lines().last().unwrap_or_default())
        .unwrap_or_else(|e| panic!("{e}: {stdout}"))
}

#[test]
fn the_property_finds_a_fault_check_code_run_passes() {
    for (i, modules) in every_fast_check().iter().enumerate() {
        the_property_finds_a_fault(&scratch(&format!("conformance-{i}")), modules);
    }
}

fn the_property_finds_a_fault(dir: &Path, modules: &Path) {
    project(&fixtures().join("conformance.rdra"), dir, modules);
    for file in ["order_service.ts", "pbt_faults.ts"] {
        std::fs::copy(fixtures().join("ts_service").join(file), dir.join(file)).unwrap();
    }
    let tsc = Command::new("tsc")
        .args(["-p", "tsconfig.json"])
        .current_dir(dir)
        .output()
        .expect("runs tsc");
    assert!(tsc.status.success(), "{}", text(&tsc));

    let model = run(dir, "model", "");
    assert_eq!(model["failure"], serde_json::Value::Null, "{model}");
    let reference = run(dir, "service", "");
    assert_eq!(reference["failure"], serde_json::Value::Null, "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");

    // Cancel writes every order of the customer, or overwrites a changed one: at one order the
    // traces cannot see it, and `check --code=run` passes it (docs/design/pbt-conformance.md,
    // "Measurements").
    for fault in ["cancel-by-customer", "lost-update"] {
        let found = run(dir, "service", &format!("pbt:{fault}"));
        let failure = found["failure"].as_str().unwrap_or_default();
        assert!(
            !failure.is_empty() && !failure.starts_with("traces:"),
            "{found}"
        );
        let counterexample = found["counterexample"].as_str().unwrap_or_default();
        assert!(
            counterexample.starts_with("# rdra-ish conformance traces 5\n"),
            "{found}"
        );
        assert!(
            found["replay"]
                .as_str()
                .is_some_and(|r| r != "passed" && r.starts_with("traces line")),
            "the counterexample does not replay: {found}"
        );
        // The model agrees with every step of the counterexample: the service is wrong.
        let replayed = replay_command(dir, &found);
        assert!(replayed.ends_with("\nverdict: service"), "{replayed}");
    }

    // The note is in no trace, so the harness passes the case; the property compares whole
    // rows at its end.
    let note = run(dir, "service", "pbt:ascii-note");
    assert!(
        note["failure"].as_str().is_some_and(|f| f.contains(
            "at the end of the case, the rows differ from the model's in a column the traces do not compare:"
        ) && f.contains("é'")),
        "{note}"
    );
    assert_eq!(note["replay"], "passed", "{note}");
    let replayed = replay_command(dir, &note);
    assert!(replayed.ends_with("\nverdict: service"), "{replayed}");

    // A fault the traces show stops the run before any generated case.
    let skip = run(dir, "service", "skip-core");
    assert!(
        skip["failure"]
            .as_str()
            .is_some_and(|f| f.starts_with("traces: ")),
        "{skip}"
    );
    assert_eq!(skip["runs"], 0, "{skip}");
}

/// Runs the `--replay` command the property printed for `report`'s counterexample, with this
/// build's `rdra-ish` on `PATH`: its output, the verdict word last (`... verdict: core`).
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

/// A bug planted in the generated core that the traces cannot see (Place gives an order
/// created with the second id another quantity): the model port, built on that core, answers
/// what the model does not, a service on the unedited core differs from it, and the
/// counterexample replays to the core.
#[test]
fn a_core_bug_replays_to_the_core() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("core-bug");
    project(&fixtures().join("conformance.rdra"), &dir, &modules);
    let unedited = dir.join("unedited");
    std::fs::create_dir_all(&unedited).unwrap();
    std::fs::copy(dir.join("domain.ts"), unedited.join("domain.ts")).unwrap();
    std::fs::copy(
        fixtures().join("ts_service/order_service.ts"),
        unedited.join("order_service.ts"),
    )
    .unwrap();
    let domain = std::fs::read_to_string(dir.join("domain.ts")).unwrap();
    let planted = "        qty: 1,\n        note: orderNote,";
    assert_eq!(domain.matches(planted).count(), 1, "Place's core moved");
    std::fs::write(
        dir.join("domain.ts"),
        domain.replace(
            planted,
            "        qty: Number(orderId) === 102 ? 3 : 1,\n        note: orderNote,",
        ),
    )
    .unwrap();

    let core = run(&dir, "unedited", "");
    let failure = core["failure"].as_str().unwrap_or_default();
    assert!(
        !failure.is_empty() && !failure.starts_with("traces:"),
        "the traces see the planted bug, or nothing fails: {core}"
    );
    let replayed = replay_command(&dir, &core);
    assert!(replayed.ends_with("\nverdict: core"), "{replayed}");
    assert!(
        replayed.contains("the model disagrees at line"),
        "{replayed}"
    );
}

/// The run marks and the lists of related rows: the model port passes the traces, which run
/// both steps of Ship, refuse a second step without its mark, and interleave two second steps,
/// and then generated cases at two rows per entity.
#[test]
fn the_model_port_keeps_run_marks_and_loads_related_rows() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("commit");
    project(&fixtures().join("commit.rdra"), &dir, &modules);
    let tsc = Command::new("tsc")
        .args(["-p", "tsconfig.json"])
        .current_dir(&dir)
        .output()
        .expect("runs tsc");
    assert!(tsc.status.success(), "{}", text(&tsc));
    let traces = std::fs::read_to_string(dir.join("traces.txt")).unwrap();
    let refused = "X - Ship_2 101 201";
    assert!(traces.contains(refused), "no {refused:?} in the traces");
    let interleaved = traces
        .lines()
        .any(|l| l.starts_with("I ") && l.ends_with(" Ship_2 101 201 | Ship_2 101 201"));
    assert!(interleaved, "no two second steps interleave in the traces");
    let model = run(&dir, "model", "");
    assert_eq!(model["failure"], serde_json::Value::Null, "{model}");
    assert_eq!(model["runs"], 100, "{model}");

    // The model port's answers are the model's: generated cases that run both steps of Ship
    // and Purge over its list of related rows replay to the service.
    let ran = sampled_cases_replay(&dir, &fixtures().join("commit.rdra"), 24);
    for action in ["Ship_2", "Purge"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with("C ") && l.split(' ').nth(2) == Some(action)),
            "no generated case runs {action}"
        );
    }
}

/// Writes `case<k>.txt` for `k < argv[2]`: cases the property's own arbitrary generates at a
/// pinned seed, each the model port's answers as a traces file.
const SAMPLER: &str = r#"import { readFileSync, writeFileSync } from "node:fs";
import * as fc from "fast-check";
import { caseArbitrary, traces } from "./pbt.ts";

declare const process: { argv: string[] };

const lines = readFileSync("traces.txt", "utf8").split("\n");
const cases = fc.sample(caseArbitrary(lines), { numRuns: Number(process.argv[2]), seed: 11 });
let k = 0;
for (const [seed, steps] of cases) writeFileSync(`case${k++}.txt`, await traces(seed, steps, 2));
"#;

/// Samples `n` generated cases in the project `dir` of `model` and replays each through the
/// model, which must agree with every step (`verdict: service`): the cases, one after another.
fn sampled_cases_replay(dir: &Path, model: &Path, n: usize) -> String {
    std::fs::write(dir.join("sample.ts"), SAMPLER).unwrap();
    let sampled = Command::new("node")
        .args(["sample.ts", &n.to_string()])
        .current_dir(dir)
        .output()
        .expect("runs node");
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

/// A row that exists from the start (Balance) refers to an account not created yet, which the
/// model creates first, with that id. Generated cases create accounts in the model's order, so
/// every one is a run of the model, also where a case creates both accounts.
#[test]
fn generated_cases_create_rows_in_the_models_order() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("reserved");
    let model = fixtures().join("replay/reserved.rdra");
    project(&model, &dir, &modules);
    let ran = sampled_cases_replay(&dir, &model, 40);
    for created in ["Open 1", "Open 2"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with("C ") && l.ends_with(created)),
            "no generated case runs {created}"
        );
    }
}

/// The property passes on calls that give another version than the row's, and the model refuses
/// each such call where the core does.
#[test]
fn generated_calls_with_an_older_version_replay_to_the_service() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("seen-version");
    let model = fixtures().join("seen_version.rdra");
    project(&model, &dir, &modules);
    let ran = sampled_cases_replay(&dir, &model, 40);
    let ran = |start: &str| ran.lines().any(|l| l.starts_with(start));
    assert!(ran("X Rejected Rename "), "no older version is refused");
    assert!(ran("C 1 Rename ") || ran("C 2 Rename "), "no version fits");
}

#[test]
fn the_model_port_of_a_domain_sample_passes_its_traces() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("ec-site");
    project(&repo().join("samples/ec-site"), &dir, &modules);
    let model = run(&dir, "model", "");
    assert_eq!(model["failure"], serde_json::Value::Null, "{model}");
    assert_eq!(model["runs"], 100, "{model}");
}

/// A use case an event triggers, whose condition also refuses the call. Past one row per
/// entity, the rows, the core (with the event's ids) and the raise each refuse a call that
/// names an event, in the model's order: generated cases write the core's refusals of such a
/// call with their kind, the condition's (`Rejected`) and the event's ids' (`InvalidArgument`),
/// and a refusal for the raise alone with any kind (`X -`), as the traces do; every case
/// replays to the service.
#[test]
fn generated_refusals_of_a_triggered_use_case_take_the_models_kind() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("event-first");
    let model = fixtures().join("replay/event-first.rdra");
    project(&model, &dir, &modules);
    let ran = sampled_cases_replay(&dir, &model, 20);
    for kind in ["Rejected", "InvalidArgument"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with(&format!("X {kind} Archive "))),
            "no generated case refuses Archive with {kind}"
        );
    }
}

/// A use case an event triggers whose condition also refuses the call. The model port checks
/// the raise after the core, as the model's functions do, so it passes the traces, which give
/// a call without its raise the functions' kind, and `pbt()` runs its cases.
#[test]
fn the_model_port_of_a_triggered_use_case_with_a_condition_passes_its_traces() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("event-first-model");
    project(&fixtures().join("replay/event-first.rdra"), &dir, &modules);
    let model = run(&dir, "model", "");
    assert_eq!(model["failure"], serde_json::Value::Null, "{model}");
    assert_eq!(model["runs"], 100, "{model}");
}

/// A later step of a split use case whose function also refuses a call that continues no run
/// mark. The model port checks the mark after the rows and the core, as the model's functions
/// do, so it passes the traces, which give such a call the functions' kind, and `pbt()` runs
/// its cases. Generated cases write the second step's refusals with the model's kind, the
/// label's state (`NotEnabled`) and its missing row (`NotFound`), and replay to the service.
#[test]
fn the_model_port_checks_a_run_mark_after_the_core() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("mark-first");
    let model = fixtures().join("replay/mark-first.rdra");
    project(&model, &dir, &modules);
    let traces = std::fs::read_to_string(dir.join("traces.txt")).unwrap();
    assert!(
        traces.contains("X NotEnabled Ship_2 1 101"),
        "no refusal of Ship_2 with the label's kind in the traces"
    );
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&dir, &model, 12);
    for kind in ["NotEnabled", "NotFound"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with(&format!("X {kind} Ship_2 "))),
            "no generated case refuses Ship_2 with {kind}"
        );
    }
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
fn the_property_covers_keys_over_several_columns() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("composite-key");
    let model = fixtures().join("composite_key.rdra");
    project(&model, &dir, &modules);
    // The service of codegen_composite_key.rs is a CommonJS script: here it is a module.
    let service = std::fs::read_to_string(fixtures().join("composite_key_service.ts")).unwrap();
    let (service, _) = service
        .split_once("\nasync function main(")
        .expect("the service has a main");
    let service = service
        .replace("from \"./domain\";", "from \"./domain.ts\";")
        .replace("const fs = require(\"node:fs\");\n", "");
    std::fs::write(
        dir.join("service.ts"),
        format!("{service}\nexport {{ service }};\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("pbt_faults.ts"),
        "import { service } from \"./service.ts\";\nexport class FaultyService {\n  constructor() {\n    return service();\n  }\n}\n",
    )
    .unwrap();
    let tsc = Command::new("tsc")
        .args(["-p", "tsconfig.json"])
        .current_dir(&dir)
        .output()
        .expect("runs tsc");
    assert!(tsc.status.success(), "{}", text(&tsc));
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let reference = run(&dir, "service", "");
    assert_eq!(reference["failure"], serde_json::Value::Null, "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");
    let found = run(&dir, "service", "withdraw-by-student");
    let failure = found["failure"].as_str().unwrap_or_default();
    assert!(
        !failure.is_empty() && !failure.starts_with("traces:"),
        "the traces see the fault, or nothing fails: {found}"
    );
    let replayed = replay_command(&dir, &found);
    assert!(replayed.ends_with("\nverdict: service"), "{replayed}");
    let ran = sampled_cases_replay(&dir, &model, 24);
    assert!(
        books_again(&ran),
        "no generated case creates a deleted key again"
    );

    let dir = scratch("composite-key-many");
    let model = fixtures().join("composite_key_many.rdra");
    project(&model, &dir, &modules);
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    sampled_cases_replay(&dir, &model, 24);
}

/// Calls of `updates(..).role(..)` (tests/fixtures/codegen/role_rows.rdra): generated cases settle a
/// transfer, whose accounts no case names, and change a price, and sampled cases replay.
#[test]
fn the_property_covers_rows_by_their_role() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("role-rows");
    let model = fixtures().join("role_rows.rdra");
    project(&model, &dir, &modules);
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["SettleTransfer", "ChangePrice"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Conditions on a total (tests/fixtures/codegen/total_rows.rdra): generated cases take the last seat,
/// post an entry and file a claim, and sampled cases replay.
#[test]
fn the_property_covers_a_total() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("total-rows");
    let model = fixtures().join("total_rows.rdra");
    project(&model, &dir, &modules);
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["Enrol", "PostEntry", "FileClaim"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Calls of `updates(..).each(..)` (tests/fixtures/codegen/each_rows.rdra): generated cases cancel an
/// order and post a batch, and sampled cases replay to the service.
#[test]
fn the_property_covers_a_call_on_every_matching_row() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("each-rows");
    let model = fixtures().join("each_rows.rdra");
    project(&model, &dir, &modules);
    let ported = run(&dir, "model", "");
    assert_eq!(ported["failure"], serde_json::Value::Null, "{ported}");
    assert_eq!(ported["runs"], 100, "{ported}");
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["CancelOrder", "Post"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

#[test]
fn the_model_port_of_additions_and_nullable_inputs_passes_its_traces() {
    let Some(modules) = fast_check() else {
        return;
    };
    for name in [
        "offsets",
        "sum_columns",
        "derived_sets",
        "derived_copies",
        "moved_times",
        "moved_days",
        "derived_times",
        "derived_days",
        "created_copies",
        "given_values",
        "given_fields",
        "many_total",
        "value_limits",
        "value_formats",
        "id_formats",
        "nullable_inputs",
        "caller_values",
        "deadlines",
        "compare_columns",
        "compare_amounts",
        "compare_times",
        "written_values",
        "store_values",
        "derived_values",
        "three_steps",
        "personal_data",
        "self_key",
        "key_spellings",
        "time_keys",
        "clock_keys",
        "commit_type_entities",
    ] {
        let dir = scratch(name);
        project(&fixtures().join(format!("{name}.rdra")), &dir, &modules);
        let tsc = Command::new("tsc")
            .args(["-p", "tsconfig.json"])
            .current_dir(&dir)
            .output()
            .expect("runs tsc");
        assert!(tsc.status.success(), "{name}: {}", text(&tsc));
        let model = run(&dir, "model", "");
        assert_eq!(model["failure"], serde_json::Value::Null, "{name}: {model}");
        assert_eq!(model["runs"], 100, "{name}: {model}");
    }
}

/// The traces of a model with deadlines run each use case before, at and after its deadline: a
/// core that ignores one of the comparisons fails them.
#[test]
fn a_core_that_ignores_a_deadline_fails_the_traces() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = scratch("ignored-deadline");
    project(&fixtures().join("deadlines.rdra"), &dir, &modules);
    let domain = std::fs::read_to_string(dir.join("domain.ts")).unwrap();
    for (kept, planted, report) in [
        (
            "$compareDateTimes(coupon.expires_at, now) > 0",
            "true",
            "the model refuses `Use ",
        ),
        (
            "$compareDateTimes(coupon.expires_at, now) <= 0",
            "$compareDateTimes(coupon.expires_at, now) < 0",
            "`Expire ",
        ),
    ] {
        assert!(domain.contains(kept), "no {kept:?} in\n{domain}");
        std::fs::write(dir.join("domain.ts"), domain.replace(kept, planted)).unwrap();
        let out = Command::new("node")
            .arg("run.ts")
            .current_dir(&dir)
            .output()
            .expect("runs node");
        assert!(!out.status.success(), "{planted}: {}", text(&out));
        assert!(
            (text(&out).lines())
                .any(|l| l.contains("the model fails the traces: ") && l.contains(report)),
            "{planted}: {}",
            text(&out)
        );
    }
}

/// rdra.toml of a `check --code` project around the reference service with its PBT faults,
/// with the property test `pbt` names, at 100 cases and seed 7.
const PBT_MANIFEST: &str = r#"[model]
name = "shop"

[code.ts]
domain = "../svc/src/domain.ts"
traces = "../svc/src/traces.txt"
conformance_states = 4096
probe = "../svc/src/rdra_contract.ts"
service = "../svc/src/pbt_faults.ts#FaultyService"
pbt = "../svc/src/rdra_pbt.ts"
pbt_cases = 100
pbt_seed = 7
"#;

/// A project for `check --code`: `model/` with conformance.rdra and [`PBT_MANIFEST`], `svc/` a
/// TypeScript project holding the reference service and its PBT faults, fast-check linked as
/// its `node_modules` when `modules` is given, and the files `codegen --code` writes.
fn code_project(name: &str, modules: Option<&Path>) -> PathBuf {
    let dir = scratch(name);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", "svc/src", ".git"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::copy(
        fixtures().join("conformance.rdra"),
        dir.join("model/order.rdra"),
    )
    .unwrap();
    std::fs::write(dir.join("model/rdra.toml"), PBT_MANIFEST).unwrap();
    std::fs::write(dir.join("svc/tsconfig.json"), TSCONFIG).unwrap();
    for file in ["order_service.ts", "pbt_faults.ts"] {
        std::fs::copy(
            fixtures().join("ts_service").join(file),
            dir.join("svc/src").join(file),
        )
        .unwrap();
    }
    #[cfg(unix)]
    if let Some(modules) = modules {
        std::os::unix::fs::symlink(modules, dir.join("svc/node_modules")).unwrap();
    }
    let out = check(&dir, &["codegen", "model", "--code"], "");
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        text(&out).contains("rdra_pbt.ts"),
        "codegen --code did not write the property test: {}",
        text(&out)
    );
    dir
}

/// `rdra-ish <args>` in `dir`, the reference service's PBT fault `fault` set.
fn check(dir: &Path, args: &[&str], fault: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("FAULT", "")
        .env("PBT_FAULT", fault)
        .output()
        .expect("runs rdra-ish")
}

/// `check --code=run` runs the property test `pbt` names by default (decisions 1 and 4 of
/// docs/design/pbt-conformance.md): the reference service passes the traces and the
/// generated cases, at the count and seed `pbt_cases` and `pbt_seed` give, which `--pbt=N`
/// and `--pbt-seed` override. Cancel writing every order of the customer
/// (`cancel-by-customer`) passes with `--no-pbt`, since the traces never hold two orders;
/// without it, a generated case fails, is replayed through the model, and is the service's
/// fault (`CodePbtService`). The command printed for it replays the case from where `check`
/// ran and says the same.
#[test]
fn check_code_run_pbt_attributes_a_fault_the_traces_miss() {
    let Some(modules) = fast_check() else {
        return;
    };
    let dir = code_project("check-pbt", Some(&modules));
    let args = ["check", "model", "--code=run", "--mutants", "0"];
    let pass = check(&dir, &args, "");
    let shown = text(&pass);
    assert!(pass.status.success(), "{shown}");
    assert!(
        shown.contains("  pbt: 100 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && shown.contains(" (seed 7): no difference from the model port"),
        "{shown}"
    );
    let flags = check(
        &dir,
        &[
            "check",
            "model",
            "--code=run",
            "--mutants",
            "0",
            "--pbt=20",
            "--pbt-seed",
            "3",
        ],
        "",
    );
    assert!(flags.status.success(), "{}", text(&flags));
    assert!(
        text(&flags).contains("  pbt: 20 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && text(&flags).contains(" (seed 3)"),
        "{}",
        text(&flags)
    );

    let traces_alone = check(
        &dir,
        &["check", "model", "--code=run", "--no-pbt"],
        "cancel-by-customer",
    );
    assert!(
        !text(&traces_alone).contains("  pbt:"),
        "{}",
        text(&traces_alone)
    );
    assert!(traces_alone.status.success(), "{}", text(&traces_alone));

    let fails = check(&dir, &args, "cancel-by-customer");
    let shown = text(&fails);
    assert_eq!(fails.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("error[CodePbtService]: [code.ts]: a generated case fails (seed 7), and the model agrees with every step of it, so the service is wrong"),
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

/// A table with `pbt` where node cannot find fast-check fails `--code=run` with one named
/// finding, after the traces pass; with `--no-pbt` the run does not need it.
#[test]
fn check_code_run_pbt_without_fast_check_is_named() {
    if !tools(&["node", "tsc"], REQUIRE) {
        return;
    }
    let dir = code_project("check-pbt-no-fast-check", None);
    let out = check(
        &dir,
        &["check", "model", "--code=run", "--mutants", "0"],
        "",
    );
    let shown = text(&out);
    assert_eq!(out.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("error[CodePbtLibraryMissing]: pbt: node cannot find fast-check"),
        "{shown}"
    );
    let plain = check(
        &dir,
        &["check", "model", "--code=run", "--no-pbt", "--mutants", "0"],
        "",
    );
    assert!(plain.status.success(), "{}", text(&plain));
}
