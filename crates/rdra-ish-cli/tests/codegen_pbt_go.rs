//! `codegen --lang go --conformance <TRACES> -o <FILE> --pbt <FILE>` (experimental,
//! docs/design/pbt-conformance.md, decision 5): the property test for `pgregory.net/rapid` it
//! writes, a `_test.go` file of a test package of its own that dot-imports the domain package.
//!
//! Without Go: the domain package is the same with and without `--pbt`; the test names every
//! action, the run marks and the lists of related rows; and the flag's limits (a `_test.go` file,
//! under a `go.mod` that names the domain's import path).
//!
//! With Go and rapid: the generated file is gofmt-clean and builds, offline, against rapid from
//! `RDRA_RAPID`. On `conformance.rdra`, the reference service of `go_service/service.go` and the
//! model port pass the traces and 100 generated cases at a pinned seed; the planted fault
//! `cancel-by-customer` (`go_service/pbt_faults_test.go`), which `check --code=run` passes, fails
//! a generated case whose shrunk counterexample `Conform` replays and `codegen --replay`
//! attributes to the service; `skip-core` fails the traces first. A store bug planted in the
//! model port (it keeps no second order), which the traces cannot see, fails a generated case
//! that `codegen --replay` attributes to the core. On `commit.rdra`, the model port and the
//! reference service of `commit_service_test.go` keep run marks and related rows. On
//! `replay/reserved.rdra`, `replay/event-first.rdra`, `replay/mark-first.rdra`, `offsets.rdra`
//! and `samples/ec-site`, the model port passes its traces and generated cases, and sampled cases
//! replay to the service: they are runs of the model.
//!
//! `RDRA_RAPID` names a Go module proxy directory (`GOPROXY=file://...`) that holds
//! `pgregory.net/rapid` v1.3.0; the flake's dev shell sets it to a pinned copy. Without it, or
//! without `go`, the Go part is skipped, unless `RDRA_REQUIRE_RAPID=1`, which CI sets.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tools};

const REQUIRE: &str = "RDRA_REQUIRE_RAPID";

/// The rapid release the flake pins, and its `go.sum` lines.
const RAPID: &str = "v1.3.0";
const GO_SUM: &str = "pgregory.net/rapid v1.3.0 h1:vBvO0VSqti75J1jjYqpgPNBLKMd1+gxa9fYo7vk/Exc=\npgregory.net/rapid v1.3.0/go.mod h1:dPlE4OBBxgXPqkP79flB6sJL1dx5azpI7HQ9MY9Z7uk=\n";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-pbt-go-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rdra(dir: &Path, args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("runs rdra-ish")
}

/// The module `dir` as `go.mod` names it, with rapid required.
fn module(dir: &Path, path: &str) {
    std::fs::write(
        dir.join("go.mod"),
        format!("module {path}\n\ngo 1.23\n\nrequire pgregory.net/rapid {RAPID}\n"),
    )
    .unwrap();
    std::fs::write(dir.join("go.sum"), GO_SUM).unwrap();
}

/// `codegen --lang go --conformance` of `model` in `dir`, `-o domain` and the traces relative to
/// it, with `--pbt pbt` when given: its output, which must succeed.
fn generate(model: &Path, dir: &Path, domain: &str, traces: &str, pbt: Option<&str>) -> Output {
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "codegen".as_ref(),
        model.as_os_str(),
        "--lang".as_ref(),
        "go".as_ref(),
        "--conformance".as_ref(),
        std::ffi::OsStr::new(traces),
        "-o".as_ref(),
        std::ffi::OsStr::new(domain),
    ];
    if let Some(pbt) = pbt {
        args.extend(["--pbt", pbt].map(std::ffi::OsStr::new));
    }
    let output = rdra(dir, &args);
    assert!(output.status.success(), "{}", text(&output));
    output
}

/// A module of `model`'s domain package alone (`example.com/domain`), with the test in package
/// `domain_test` beside it.
fn domain_module(name: &str, model: &Path, pbt: bool) -> PathBuf {
    let dir = scratch(name);
    module(&dir, "example.com/domain");
    generate(
        model,
        &dir,
        "domain.go",
        "traces.txt",
        pbt.then_some("pbt_test.go"),
    );
    dir
}

/// The domain package does not change with `--pbt`; the test names every action.
#[test]
fn pbt_go_leaves_the_domain_package_as_it_is() {
    let model = fixtures().join("conformance.rdra");
    let plain = domain_module("plain", &model, false);
    let with = domain_module("with", &model, true);
    let a = std::fs::read_to_string(plain.join("domain.go")).unwrap();
    let b = std::fs::read_to_string(with.join("domain.go")).unwrap();
    assert_eq!(a, b, "--pbt changed the domain package");
    let test = std::fs::read_to_string(with.join("pbt_test.go")).unwrap();
    assert!(!a.contains("rapid"), "the domain package names rapid");
    for line in [
        "package domain_test\n",
        "\t. \"example.com/domain\"\n\t\"pgregory.net/rapid\"\n",
        "type ModelPort struct {\n\tUnimplementedConformancePort\n",
        "func (pbtM *ModelPort) PreparePay(_ context.Context, order OrderId, orderPaidAt DateTime) (PayOutcome, error) {",
        "\tpbtOut, pbtErr := RunPay(pbtOk(OrderFromRow(pbtR0.(OrderRow))), orderPaidAt)\n",
        "\tif pbtErr == nil && !pbtM.raised(func(pbtE any) bool {\n\t\tpbtX, pbtOK := pbtE.(EvShipped)\n\t\treturn pbtOK && pbtX.ShipmentId == evShipped.ShipmentId\n\t}) {\n\t\treturn pbtZero, pbtAny(\"Send\")\n",
        "\tpbtAct(\"Place\", true, []bool{true, true, false, false}, []pbtCreate{{1, \"Order\"}}, -1, []string{\"Customer\"}, func(k int) [][]string {\n\t\treturn [][]string{pbtIds(0, 1, k, \"\", true), pbtIds(100, 1, k, \"\", false), []string{\"card\", \"cash\"}, []string{\"s0\", \"s1\", \"é'\\\"😀\"}}\n",
        "func confPrepare(confP ConformancePort, call []string) (func() error, error, error) {",
        "func confAbstract(s StoreSnapshot) []string {",
        "func PbtRun(newPort func() ConformancePort, traces string, opts PbtOptions) (PbtReport, error) {",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
}

/// A use case split into transactions (Ship's two steps, linked by a run mark) and a function
/// that takes a list of related rows (Purge reads every Shipment): the model port keeps the marks
/// and loads the list as the quantifier ranges over it, every present row of the entity.
#[test]
fn pbt_go_covers_run_marks_and_lists_of_related_rows() {
    let dir = domain_module("commit-lines", &fixtures().join("commit.rdra"), true);
    let test = std::fs::read_to_string(dir.join("pbt_test.go")).unwrap();
    for line in [
        "\tfor _, x := range rows.ShipOrderRuns {\n\t\tpbtM.runs[pbtMarkKey{\"Ship\", \"Order\", x.Id}] = x.Step\n",
        "\t\ts.ShipOrderRuns = append(s.ShipOrderRuns, ShipOrderRun{Id: k.id.(OrderId), Step: pbtM.runs[k]})\n",
        "\tpbtOut, pbtErr := Ship2(ShipOrderMark1{Id: orderMark}, shipmentId)\n\tif pbtErr == nil && pbtM.runs[pbtMarkKey{\"Ship\", \"Order\", orderMark}] != 1 {\n",
        "\tif pbtErr == nil && !pbtM.marksHold(pbtOut.Writes().Marks) {\n",
        "\tpbtOut, pbtErr := RunPurge(pbtOk(OrderFromRow(pbtR0.(OrderRow))), pbtRows[ShipmentRow](pbtM, \"Shipment\"))\n",
        // Ship_2 loads no row, only its mark: it has no NotFound to compare.
        "\tpbtAct(\"Ship_2\", false, ",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
    assert!(!test.contains("// Left out"), "{test}");
}

/// For Go, `--pbt` names a `_test.go` file under a `go.mod`, which gives the domain package's
/// import path; in another directory the test takes the package clause there, as `<pkg>_test`.
#[test]
fn pbt_go_takes_a_test_file_under_a_go_mod() {
    let model = fixtures().join("conformance.rdra");
    let dir = scratch("flags");
    let not_test = rdra(
        &dir,
        &[
            "codegen".as_ref(),
            model.as_os_str(),
            "--lang".as_ref(),
            "go".as_ref(),
            "--conformance".as_ref(),
            "t.txt".as_ref(),
            "-o".as_ref(),
            "domain.go".as_ref(),
            "--pbt".as_ref(),
            "pbt.go".as_ref(),
        ],
    );
    assert_eq!(not_test.status.code(), Some(1), "{}", text(&not_test));
    assert!(
        text(&not_test).contains("name the Go test file *_test.go"),
        "{}",
        text(&not_test)
    );
    let no_module = rdra(
        &dir,
        &[
            "codegen".as_ref(),
            model.as_os_str(),
            "--lang".as_ref(),
            "go".as_ref(),
            "--conformance".as_ref(),
            "t.txt".as_ref(),
            "-o".as_ref(),
            "domain.go".as_ref(),
            "--pbt".as_ref(),
            "pbt_test.go".as_ref(),
        ],
    );
    // A go.mod above the scratch directory would name another module: the test needs none.
    if std::env::temp_dir()
        .ancestors()
        .all(|d| !d.join("go.mod").is_file())
    {
        assert_eq!(no_module.status.code(), Some(1), "{}", text(&no_module));
        assert!(
            text(&no_module).contains("no go.mod above -o"),
            "{}",
            text(&no_module)
        );
    }
    // The service's directory: its package clause, not its name.
    module(&dir, "example.com/shop");
    std::fs::create_dir_all(dir.join("store")).unwrap();
    std::fs::create_dir_all(dir.join("api")).unwrap();
    std::fs::write(dir.join("api/service.go"), "package shopapi\n").unwrap();
    generate(
        &model,
        &dir,
        "store/domain.go",
        "api/traces.txt",
        Some("api/pbt_test.go"),
    );
    let test = std::fs::read_to_string(dir.join("api/pbt_test.go")).unwrap();
    assert!(test.contains("\npackage shopapi_test\n"), "{test}");
    assert!(test.contains("\t. \"example.com/shop/store\"\n"), "{test}");
}

/// `go` and the module proxy that holds rapid, or `None` (and a skip) without them.
fn rapid() -> Option<PathBuf> {
    if !tools(&["go", "gofmt"], REQUIRE) {
        return None;
    }
    let dir = std::env::var_os("RDRA_RAPID").map(PathBuf::from);
    let found = dir.as_ref().is_some_and(|d| {
        d.join(format!("pgregory.net/rapid/@v/{RAPID}.zip"))
            .is_file()
    });
    if !found_or_skip(
        found,
        "RDRA_RAPID names no Go module proxy directory holding pgregory.net/rapid",
        REQUIRE,
    ) {
        return None;
    }
    dir
}

/// A `go` command in `dir` that reads modules from the proxy `proxy` alone, offline.
fn go(dir: &Path, proxy: &Path) -> Command {
    let mut cmd = Command::new("go");
    cmd.current_dir(dir)
        .env("GOPROXY", format!("file://{}", proxy.display()))
        .env("GOSUMDB", "off")
        .env("GOFLAGS", "-mod=readonly")
        .env_remove("GOROOT");
    cmd
}

/// The runner the test adds beside the generated file, in its package: `TestRdraPbtRun` prints
/// one JSON line of the property's run on the model port, or with SERVICE=service on `service`;
/// `TestRdraPbtSample` writes SAMPLE cases the property's own generator makes, `case<k>.txt`.
fn runner(package: &str, imports: &str, service: &str) -> String {
    format!(
        r#"package {package}

import (
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"testing"

{imports})

func TestRdraPbtRun(t *testing.T) {{
	traces, err := os.ReadFile("traces.txt")
	if err != nil {{
		t.Fatal(err)
	}}
	newPort := func() domain.ConformancePort {{ return NewModelPort() }}
	if os.Getenv("SERVICE") == "service" {{
		newPort = func() domain.ConformancePort {{ return {service} }}
	}}
	r, err := PbtRun(newPort, string(traces), PbtOptions{{Checks: 100, Seed: 7}})
	if err != nil {{
		t.Fatal(err)
	}}
	replay := ""
	if r.Counterexample != "" {{
		replay = "passed"
		if _, err := domain.Conform(newPort, r.Counterexample); err != nil {{
			replay = err.Error()
		}}
	}}
	line, _ := json.Marshal(map[string]any{{"failure": r.Failure, "runs": r.Runs, "counterexample": r.Counterexample, "replay": replay, "command": r.Replay}})
	fmt.Println(string(line))
}}

func TestRdraPbt(t *testing.T) {{
	traces, err := os.ReadFile("traces.txt")
	if err != nil {{
		t.Fatal(err)
	}}
	Pbt(t, func() domain.ConformancePort {{ return {service} }}, string(traces), PbtOptions{{Checks: 100, Seed: 7}})
}}

func TestRdraPbtSample(t *testing.T) {{
	traces, err := os.ReadFile("traces.txt")
	if err != nil {{
		t.Fatal(err)
	}}
	cases, err := PbtCases(string(traces), PbtOptions{{}})
	if err != nil {{
		t.Fatal(err)
	}}
	n, _ := strconv.Atoi(os.Getenv("SAMPLE"))
	for k := 0; k < n; k++ {{
		if err := os.WriteFile(fmt.Sprintf("case%d.txt", k), []byte(cases.Example(k+11)), 0o644); err != nil {{
			t.Fatal(err)
		}}
	}}
}}
"#
    )
}

/// Checks the generated file in `dir` is gofmt-clean and builds the test binary of the package
/// in `dir`, `pbt.test`.
fn build(dir: &Path, proxy: &Path, file: &str) {
    let fmt = Command::new("gofmt")
        .args(["-l", file])
        .current_dir(dir)
        .env_remove("GOROOT")
        .output()
        .expect("runs gofmt");
    assert!(
        fmt.status.success() && fmt.stdout.is_empty(),
        "gofmt: {}",
        text(&fmt)
    );
    let built = go(dir, proxy)
        .args(["test", "-c", "-o", "pbt.test", "."])
        .output()
        .expect("runs go");
    assert!(built.status.success(), "{}", text(&built));
}

/// The runner's JSON line for `service` under `fault` (`pbt:` for a fault of
/// `pbt_faults_test.go`).
fn run(dir: &Path, service: &str, fault: &str) -> serde_json::Value {
    let out = Command::new(dir.join("pbt.test"))
        .args(["-test.run", "^TestRdraPbtRun$"])
        .current_dir(dir)
        .env("SERVICE", service)
        .env("FAULT", fault.strip_prefix("pbt:").map_or(fault, |_| ""))
        .env("PBT_FAULT", fault.strip_prefix("pbt:").unwrap_or(""))
        .output()
        .expect("runs the test binary");
    assert!(out.status.success(), "{}", text(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout
        .lines()
        .find(|l| l.starts_with('{'))
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {stdout}"))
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

/// The reference service's module: `domain/` with the generated package, `svc/` with
/// `go_service/service.go`, its PBT faults, the generated test and the runner.
fn shop(name: &str) -> PathBuf {
    let dir = scratch(name);
    module(&dir, "example.com/shop");
    std::fs::create_dir_all(dir.join("svc")).unwrap();
    for file in ["service.go", "pbt_faults_test.go"] {
        std::fs::copy(
            fixtures().join("go_service").join(file),
            dir.join("svc").join(file),
        )
        .unwrap();
    }
    generate(
        &fixtures().join("conformance.rdra"),
        &dir,
        "domain/domain.go",
        "svc/traces.txt",
        Some("svc/rdra_pbt_test.go"),
    );
    std::fs::write(
        dir.join("svc/run_test.go"),
        runner(
            "svc_test",
            "\t\"example.com/shop/domain\"\n\t\"example.com/shop/svc\"\n",
            "svc.NewFaulty()",
        ),
    )
    .unwrap();
    dir.join("svc")
}

#[test]
fn the_go_property_finds_a_fault_check_code_run_passes() {
    let Some(proxy) = rapid() else {
        return;
    };
    let svc = shop("shop");
    build(&svc, &proxy, "rdra_pbt_test.go");
    let vet = go(&svc, &proxy)
        .args(["vet", "."])
        .output()
        .expect("runs go vet");
    assert!(vet.status.success(), "{}", text(&vet));

    let model = run(&svc, "model", "");
    assert_eq!(model["failure"], "", "{model}");
    assert_eq!(model["runs"], 100, "{model}");
    let reference = run(&svc, "service", "");
    assert_eq!(reference["failure"], "", "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");
    // `Pbt(t, ...)` prints the line `check --code=run --pbt` reads.
    let pbt = Command::new(svc.join("pbt.test"))
        .args(["-test.run", "^TestRdraPbt$"])
        .current_dir(&svc)
        .output()
        .expect("runs the test binary");
    assert!(pbt.status.success(), "{}", text(&pbt));
    assert!(
        text(&pbt).contains("rdra-ish pbt: ok 100 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && text(&pbt).contains(" (seed 7)\n"),
        "{}",
        text(&pbt)
    );

    // Cancel writes every order of the customer: at one order the traces cannot see it, and
    // `check --code=run` passes it (docs/design/pbt-conformance.md, "Measurements").
    let fault = run(&svc, "service", "pbt:cancel-by-customer");
    let failure = fault["failure"].as_str().unwrap_or_default();
    assert!(
        !failure.is_empty() && !failure.starts_with("traces:"),
        "{fault}"
    );
    let counterexample = fault["counterexample"].as_str().unwrap_or_default();
    assert!(
        counterexample.starts_with("# rdra-ish conformance traces 5\n"),
        "{fault}"
    );
    assert!(
        fault["replay"]
            .as_str()
            .is_some_and(|r| r.starts_with("traces line")),
        "the counterexample does not replay: {fault}"
    );
    // `Pbt(t, ...)` prints the failing case as `check --code=run --pbt` reads it: the report
    // line, then the case in a heredoc that `RDRA_CASE` ends.
    let failing = Command::new(svc.join("pbt.test"))
        .args(["-test.run", "^TestRdraPbt$"])
        .current_dir(&svc)
        .env("PBT_FAULT", "cancel-by-customer")
        .output()
        .expect("runs the test binary");
    assert!(!failing.status.success(), "{}", text(&failing));
    let shown = text(&failing);
    let (_, case) = shown
        .split_once("rdra-ish pbt: a generated case fails (seed 7): ")
        .and_then(|(_, rest)| rest.split_once(" --replay - <<'RDRA_CASE'\n"))
        .unwrap_or_else(|| panic!("no report line and heredoc in\n{shown}"));
    assert!(
        case.starts_with("# rdra-ish conformance traces 5\n") && case.contains("\nRDRA_CASE\n"),
        "{shown}"
    );
    // The model agrees with every step of the counterexample: the service is wrong.
    let replayed = replay_command(&svc, &fault);
    assert!(replayed.ends_with("\nverdict: service"), "{replayed}");

    // A fault the traces show stops the run before any generated case.
    let skip = run(&svc, "service", "skip-core");
    assert!(
        skip["failure"]
            .as_str()
            .is_some_and(|f| f.starts_with("traces: ")),
        "{skip}"
    );
    assert_eq!(skip["runs"], 0, "{skip}");
}

/// A bug planted in the model port's store that the traces cannot see (it keeps no order created
/// with the second id): the model port answers what the model does not, the reference service
/// differs from it, and the counterexample replays to the core (the generated core or the store
/// around it).
#[test]
fn a_go_model_port_bug_replays_to_the_core() {
    let Some(proxy) = rapid() else {
        return;
    };
    let svc = shop("model-bug");
    let file = svc.join("rdra_pbt_test.go");
    let test = std::fs::read_to_string(&file).unwrap();
    let planted = "\t\t\trows[r.Id] = r.Row\n";
    assert_eq!(test.matches(planted).count(), 1, "the store's put moved");
    std::fs::write(
        &file,
        test.replace(
            planted,
            "\t\t\tif r.Entity != \"Order\" || fmt.Sprint(r.Id) != \"102\" {\n\t\t\t\trows[r.Id] = r.Row\n\t\t\t}\n",
        ),
    )
    .unwrap();
    build(&svc, &proxy, "rdra_pbt_test.go");
    let report = run(&svc, "service", "");
    let failure = report["failure"].as_str().unwrap_or_default();
    assert!(
        !failure.is_empty() && !failure.starts_with("traces:"),
        "the traces see the planted bug, or nothing fails: {report}"
    );
    let replayed = replay_command(&svc, &report);
    assert!(replayed.ends_with("\nverdict: core"), "{replayed}");
    assert!(
        replayed.contains("the model disagrees at line"),
        "{replayed}"
    );
}

/// Samples `n` generated cases in the built project `dir` of `model` and replays each through
/// the model, which must agree with every step (`verdict: service`): the cases, one after
/// another.
fn sampled_cases_replay(dir: &Path, model: &Path, n: usize) -> String {
    let sampled = Command::new(dir.join("pbt.test"))
        .args(["-test.run", "^TestRdraPbtSample$"])
        .current_dir(dir)
        .env("SAMPLE", n.to_string())
        .output()
        .expect("runs the test binary");
    assert!(sampled.status.success(), "{}", text(&sampled));
    let mut ran = String::new();
    for k in 0..n {
        let case = dir.join(format!("case{k}.txt"));
        ran.push_str(&std::fs::read_to_string(&case).unwrap());
        let out = rdra(
            dir,
            &[
                "codegen".as_ref(),
                model.as_os_str(),
                "--replay".as_ref(),
                case.as_os_str(),
            ],
        );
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

/// A built module of `model` alone, its test in package `domain_test` with the runner; the
/// service is `service` (the model port when it names no fixture).
fn model_project(name: &str, model: &Path, proxy: &Path, service: Option<(&str, &str)>) -> PathBuf {
    let dir = domain_module(name, model, true);
    let expr = match service {
        Some((file, expr)) => {
            std::fs::copy(fixtures().join(file), dir.join("service_test.go")).unwrap();
            expr
        }
        None => "NewModelPort()",
    };
    std::fs::write(
        dir.join("run_test.go"),
        runner("domain_test", "\t\"example.com/domain\"\n", expr),
    )
    .unwrap();
    build(&dir, proxy, "pbt_test.go");
    dir
}

/// The model port passes the traces and 100 generated cases at seed 7.
fn model_passes(dir: &Path) {
    let model = run(dir, "model", "");
    assert_eq!(model["failure"], "", "{model}");
    assert_eq!(model["runs"], 100, "{model}");
}

/// The run marks and the lists of related rows: the model port and the reference service of
/// `commit_service_test.go` pass the traces, which run both steps of Ship and refuse a second
/// step without its mark, and generated cases at two rows per entity, which replay to the
/// service and run Ship_2 and Purge.
#[test]
fn the_go_model_port_keeps_run_marks_and_loads_related_rows() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("commit.rdra");
    let dir = model_project(
        "commit",
        &model,
        &proxy,
        Some(("commit_service_test.go", "&service{newStore(false)}")),
    );
    model_passes(&dir);
    let reference = run(&dir, "service", "");
    assert_eq!(reference["failure"], "", "{reference}");
    assert_eq!(reference["runs"], 100, "{reference}");
    let ran = sampled_cases_replay(&dir, &model, 24);
    for action in ["Ship_2", "Purge"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with("C ") && l.split(' ').nth(2) == Some(action)),
            "no generated case runs {action}"
        );
    }
}

/// A row that exists from the start (Balance) refers to an account not created yet, which the
/// model creates first, with that id: generated cases create accounts in the model's order.
#[test]
fn generated_go_cases_create_rows_in_the_models_order() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("replay/reserved.rdra");
    let dir = model_project("reserved", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 30);
    for created in ["Open 1", "Open 2"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with("C ") && l.ends_with(created)),
            "no generated case runs {created}"
        );
    }
}

/// A use case an event triggers, whose condition also refuses the call: generated refusals
/// have the model's kind, the condition's (`Rejected`) and the event's ids' (`InvalidArgument`).
#[test]
fn generated_go_refusals_of_a_triggered_use_case_take_the_models_kind() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("replay/event-first.rdra");
    let dir = model_project("event-first", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 20);
    for kind in ["Rejected", "InvalidArgument"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with(&format!("X {kind} Archive "))),
            "no generated case refuses Archive with {kind}"
        );
    }
}

/// A later step of a split use case whose function also refuses a call that continues no run
/// mark: the Go model port checks the mark after the rows and the core, so generated refusals of
/// the second step have the label's kind (`NotEnabled`) and its missing row's (`NotFound`).
#[test]
fn the_go_model_port_checks_a_run_mark_after_the_core() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("replay/mark-first.rdra");
    let dir = model_project("mark-first", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 12);
    for kind in ["NotEnabled", "NotFound"] {
        assert!(
            ran.lines()
                .any(|l| l.starts_with(&format!("X {kind} Ship_2 "))),
            "no generated case refuses Ship_2 with {kind}"
        );
    }
}

/// Use cases that add to a column up to its ceiling, and a domain sample: the model port passes
/// its traces and generated cases, and sampled cases are runs of the model.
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
fn the_go_property_covers_keys_over_several_columns() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("composite_key.rdra");
    let service = ("composite_key_service_test.go", "&service{newStore()}");
    let dir = model_project("composite-key", &model, &proxy, Some(service));
    model_passes(&dir);
    let reference = run(&dir, "service", "");
    assert_eq!(reference["failure"], "", "{reference}");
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

    let model = fixtures().join("composite_key_many.rdra");
    let dir = model_project("composite-key-many", &model, &proxy, None);
    model_passes(&dir);
    sampled_cases_replay(&dir, &model, 24);
}

/// Calls of `updates(..).role(..)` (tests/fixtures/codegen/role_rows.rdra): generated cases settle a
/// transfer, whose accounts no case names, and change a price, and sampled cases replay.
#[test]
fn the_go_property_covers_rows_by_their_role() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("role_rows.rdra");
    let dir = model_project("role-rows", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["SettleTransfer", "ChangePrice"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Conditions on a total (tests/fixtures/codegen/total_rows.rdra): generated cases take the last seat,
/// post an entry and file a claim, and sampled cases replay.
#[test]
fn the_go_property_covers_a_total() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("total_rows.rdra");
    let dir = model_project("total-rows", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["Enrol", "PostEntry", "FileClaim"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

/// Calls of `updates(..).each(..)` (tests/fixtures/codegen/each_rows.rdra): generated cases cancel an
/// order and post a batch, and sampled cases replay to the service.
#[test]
fn the_go_property_covers_a_call_on_every_matching_row() {
    let Some(proxy) = rapid() else {
        return;
    };
    let model = fixtures().join("each_rows.rdra");
    let dir = model_project("each-rows", &model, &proxy, None);
    model_passes(&dir);
    let ran = sampled_cases_replay(&dir, &model, 24);
    for call in ["CancelOrder", "Post"] {
        let called = |l: &str| l.starts_with("C ") && l.split(' ').nth(2) == Some(call);
        assert!(ran.lines().any(called), "no generated case runs {call}");
    }
}

#[test]
fn the_go_model_port_of_additions_and_of_a_domain_sample_passes_its_traces() {
    let Some(proxy) = rapid() else {
        return;
    };
    for (name, model) in [
        ("offsets", fixtures().join("offsets.rdra")),
        ("sum-columns", fixtures().join("sum_columns.rdra")),
        ("derived-sets", fixtures().join("derived_sets.rdra")),
        ("derived-copies", fixtures().join("derived_copies.rdra")),
        ("moved-times", fixtures().join("moved_times.rdra")),
        ("moved-days", fixtures().join("moved_days.rdra")),
        ("derived-times", fixtures().join("derived_times.rdra")),
        ("derived-days", fixtures().join("derived_days.rdra")),
        ("created-copies", fixtures().join("created_copies.rdra")),
        ("given-values", fixtures().join("given_values.rdra")),
        ("given-fields", fixtures().join("given_fields.rdra")),
        ("many-total", fixtures().join("many_total.rdra")),
        ("value-limits", fixtures().join("value_limits.rdra")),
        ("value-formats", fixtures().join("value_formats.rdra")),
        ("id-formats", fixtures().join("id_formats.rdra")),
        ("deadlines", fixtures().join("deadlines.rdra")),
        ("quorum", fixtures().join("quorum")),
        ("compare_keys", fixtures().join("compare_keys")),
        ("same_columns", fixtures().join("same_columns")),
        ("peer_order", fixtures().join("peer_order")),
        ("peer_amount", fixtures().join("peer_amount")),
        ("written_values", fixtures().join("written_values.rdra")),
        ("compare-columns", fixtures().join("compare_columns.rdra")),
        ("compare-amounts", fixtures().join("compare_amounts.rdra")),
        ("compare-times", fixtures().join("compare_times.rdra")),
        ("personal-data", fixtures().join("personal_data.rdra")),
        ("self-key", fixtures().join("self_key.rdra")),
        ("key-spellings", fixtures().join("key_spellings.rdra")),
        ("time-keys", fixtures().join("time_keys.rdra")),
        ("clock-keys", fixtures().join("clock_keys.rdra")),
        ("three-steps", fixtures().join("three_steps.rdra")),
        (
            "commit-type-entities",
            fixtures().join("commit_type_entities.rdra"),
        ),
        ("nullable-inputs", fixtures().join("nullable_inputs.rdra")),
        ("caller-values", fixtures().join("caller_values.rdra")),
        ("derived-values", fixtures().join("derived_values.rdra")),
        // A use case with no function, whose contract asks for an entry point.
        (
            "composite-foreign-key",
            fixtures().join("composite_foreign_key.rdra"),
        ),
        // An entity named as the list of a use case's run marks.
        ("own-names", fixtures().join("own_names.rdra")),
        ("ec-site", repo().join("samples/ec-site")),
    ] {
        let dir = model_project(name, &model, &proxy, None);
        model_passes(&dir);
        sampled_cases_replay(&dir, &model, 8);
    }
}

/// rdra.toml of a `check --code` project around the reference service with its PBT faults
/// (`svc.NewFaulty()`), with the property test `pbt` names beside the probe.
const PBT_MANIFEST: &str = r#"[model]
name = "shop"

[code.go]
domain = "../domain/domain.go"
traces = "../svc/traces.txt"
conformance_states = 4096
probe = "../svc/rdra_contract_test.go"
service = "example.com/shop/svc.Service"
new = "svc.NewFaulty()"
pbt = "../svc/rdra_pbt_test.go"
"#;

/// A project for `check --code`: `model/` with conformance.rdra and [`PBT_MANIFEST`], `svc/`
/// with the reference service and its PBT faults, a `go.mod` that requires rapid when
/// `with_rapid`, and the files `codegen --code` writes.
fn code_project(name: &str, with_rapid: bool) -> PathBuf {
    let dir = scratch(name);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", "svc", ".git"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::copy(
        fixtures().join("conformance.rdra"),
        dir.join("model/order.rdra"),
    )
    .unwrap();
    std::fs::write(dir.join("model/rdra.toml"), PBT_MANIFEST).unwrap();
    if with_rapid {
        module(&dir, "example.com/shop");
    } else {
        std::fs::write(dir.join("go.mod"), "module example.com/shop\n\ngo 1.23\n").unwrap();
    }
    for file in ["service.go", "pbt_faults_test.go"] {
        std::fs::copy(
            fixtures().join("go_service").join(file),
            dir.join("svc").join(file),
        )
        .unwrap();
    }
    let out = check(&dir, &["codegen", "model", "--code"], "", None);
    assert!(out.status.success(), "{}", text(&out));
    let test = std::fs::read_to_string(dir.join("svc/rdra_pbt_test.go"))
        .unwrap_or_else(|e| panic!("codegen --code did not write the property test: {e}"));
    for line in [
        "\n//go:build rdra_pbt\n\npackage svc_test\n",
        "\t. \"example.com/shop/domain\"\n\t\"example.com/shop/svc\"\n\t\"pgregory.net/rapid\"\n",
        "\tPbt(t, func() ConformancePort { return svc.NewFaulty() }, string(traces), PbtOptions{SkipTraces: true})\n",
    ] {
        assert!(test.contains(line), "no {line:?} in\n{test}");
    }
    let fmt = Command::new("gofmt")
        .arg("-l")
        .arg(dir.join("svc/rdra_pbt_test.go"))
        .env_remove("GOROOT")
        .output()
        .expect("runs gofmt");
    assert!(
        fmt.stdout.is_empty(),
        "gofmt names the property test:\n{test}"
    );
    dir
}

/// `rdra-ish <args>` in `dir`, the reference service's PBT fault `fault` set; Go reads modules
/// from the proxy `proxy` alone, or from none.
fn check(dir: &Path, args: &[&str], fault: &str, proxy: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.current_dir(dir)
        .args(args)
        .env("FAULT", "")
        .env("PBT_FAULT", fault)
        .env("GOSUMDB", "off")
        .env("GOFLAGS", "-mod=mod")
        .env_remove("GOROOT");
    match proxy {
        Some(proxy) => cmd.env("GOPROXY", format!("file://{}", proxy.display())),
        None => cmd.env("GOPROXY", "off"),
    };
    cmd.output().expect("runs rdra-ish")
}

/// `check --code=run --pbt` on `[code.go]` (decision 4 of docs/design/pbt-conformance.md): the
/// reference service passes the traces and the generated cases, at the seed given and
/// printed. Each of the four PBT faults passes `--code=run` without `--pbt`, the mutant
/// self-check with it; with `--pbt`, a generated case fails, is replayed through the model, and
/// is the service's fault (`CodePbtService`). The command printed for one replays the case from
/// where `check` ran and says the same.
#[test]
fn check_code_run_pbt_attributes_go_faults_the_traces_miss() {
    let Some(proxy) = rapid() else {
        return;
    };
    let dir = code_project("check-pbt", true);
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
    let pass = check(&dir, &args, "", Some(&proxy));
    let shown = text(&pass);
    assert!(pass.status.success(), "{shown}");
    assert!(
        shown.contains("  pbt: 100 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && shown.contains(" (seed 7): no difference from the model port"),
        "{shown}"
    );
    // A table that names `pbt` runs it without a flag: the shared default, 200 cases at seed 0.
    let default = check(
        &dir,
        &["check", "model", "--code=run", "--mutants", "0"],
        "",
        Some(&proxy),
    );
    let shown = text(&default);
    assert!(default.status.success(), "{shown}");
    assert!(
        shown.contains("  pbt: 200 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, ")
            && shown.contains(" (seed 0): no difference from the model port"),
        "{shown}"
    );
    for fault in [
        "cancel-by-customer",
        "one-order-per-customer",
        "idempotency-by-time",
        "long-history",
        "ascii-note",
        "lost-update",
    ] {
        let traces_alone = check(
            &dir,
            &["check", "model", "--code=run", "--no-pbt"],
            fault,
            Some(&proxy),
        );
        let shown = text(&traces_alone);
        assert!(traces_alone.status.success(), "{fault}: {shown}");
        assert!(
            shown.contains("  self-check: 5 of 5 mutant traces failed"),
            "{fault}: {shown}"
        );
        let fails = check(&dir, &args, fault, Some(&proxy));
        let shown = text(&fails);
        assert_eq!(fails.status.code(), Some(1), "{fault}: {shown}");
        assert!(
            shown.contains("error[CodePbtService]: [code.go]: a generated case fails (seed 7), and the model agrees with every step of it, so the service is wrong"),
            "{fault}: {shown}"
        );
        if fault != "cancel-by-customer" {
            continue;
        }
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
}

/// A table that names `pbt` in a module without rapid fails with one named finding, after the
/// traces pass; with `--no-pbt` the run does not need rapid: the build tag keeps the property
/// test out of the probe's build.
#[test]
fn check_code_run_pbt_without_rapid_is_named() {
    if !tools(&["go"], "RDRA_REQUIRE_CODEGEN_TOOLS") {
        return;
    }
    let dir = code_project("check-pbt-no-rapid", false);
    let out = check(
        &dir,
        &["check", "model", "--code=run", "--mutants", "0"],
        "",
        None,
    );
    let shown = text(&out);
    assert_eq!(out.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains(
            "error[CodePbtLibraryMissing]: pbt: the module does not provide pgregory.net/rapid"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("`go get pgregory.net/rapid@v1.3.0`"),
        "{shown}"
    );
    let plain = check(
        &dir,
        &["check", "model", "--code=run", "--no-pbt", "--mutants", "0"],
        "",
        None,
    );
    assert!(plain.status.success(), "{}", text(&plain));
}
