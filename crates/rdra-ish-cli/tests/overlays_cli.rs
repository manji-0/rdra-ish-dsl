//! Overlays (#724, docs/design/layered-lifecycles.md): a protocol layer written as a delta over an
//! app model, `overlays("app.rdra").implements(U).by(S, ...).commit(C)`. The tool elaborates the
//! whole lower model from the two, and `rdra-ish refines` decides it as it decides any pair. The
//! overlays are in tests/fixtures/overlays: `publish` is the HTTP layer of a publish with a
//! session (the evidence of the design note), `retrofit` a session added to an app that has none,
//! `degenerate` the two ways a refinement holds of an overlay that does not run, and `errors`
//! one fault per diagnostic.

mod common;

use std::process::Command;

#[path = "common/root.rs"]
mod root;
use root::repo;

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

const FIXTURES: &str = "crates/rdra-ish-cli/tests/fixtures/overlays";

/// The exit code, stdout and stderr of `rdra-ish <command> <file> <flags>` run at the repository
/// root, with sites relative to it.
fn run(command: &str, file: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .arg(command)
        .arg(file)
        .args(flags)
        .output()
        .expect("rdra-ish runs");
    let text = |b: &[u8]| common::relative_to(&String::from_utf8_lossy(b), &repo());
    (
        output.status.code(),
        text(&output.stdout),
        text(&output.stderr),
    )
}

fn refines(file: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    run("refines", file, flags)
}

fn fixture(name: &str) -> String {
    format!("{FIXTURES}/{name}.rdra")
}

/// The names of the `error[<name>]:` lines, in order.
fn errors(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix("error["))
        .filter_map(|l| l.split_once(']').map(|(n, _)| n.to_string()))
        .collect()
}

/// The `transferred: <name>:` names of `stderr` and `stdout`, in order.
fn transferred(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("transferred: "))
        .filter_map(|l| l.split_once(':').map(|(n, _)| n.to_string()))
        .collect()
}

/// `refines_order_protocol.rdra` rewritten as an overlay of `refines_order.rdra`: the overlay is
/// the request column, the sends and the receives, and the elaborated model gives the verdict of
/// the one written out in full, with the same checks transferred. The `// expect refines` lines
/// of the two samples are the same.
#[test]
fn the_order_protocol_as_an_overlay_gives_the_verdict_of_the_one_written_out() {
    let written = "samples/formal-verification/refines_order_protocol.rdra";
    let overlay = "samples/formal-verification/refines_order_overlay.rdra";
    let expects = |file: &str| -> Vec<String> {
        std::fs::read_to_string(repo().join(file))
            .expect("a sample")
            .lines()
            .filter(|l| l.starts_with("// expect refines"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(expects(written), expects(overlay));
    for flags in [&["--bounded"][..], &["--bounded", "--instance-count", "2"]] {
        let (code, stdout, stderr) = refines(overlay, flags);
        assert_eq!(code, Some(0), "{stderr}");
        let (code_w, stdout_w, stderr_w) = refines(written, flags);
        assert_eq!(code_w, Some(0), "{stderr_w}");
        assert_eq!(stdout, stdout_w, "{flags:?}");
    }
}

/// The Publish probe of the design note: the member signs in, the client sends the request, the
/// server handles it. With the session checked where the server handles it, `HandlePublish`
/// refines `Publish`, and the app's `after` assertion transfers.
#[test]
fn a_guard_on_the_commit_step_refines_publish() {
    let (code, stdout, stderr) = refines(&fixture("publish/good"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.contains("refinement: established by the search (R6a) at these bounds"),
        "{stdout}"
    );
    assert_eq!(transferred(&stdout), ["AfterAssert_Publish_0"], "{stdout}");
    assert!(
        stderr.contains("the 2 stutter steps of SendPublish, RejectPublish not compared"),
        "the sends and the reject are stutters: {stderr}"
    );
}

/// The same layer with the session checked on the send only: the author signs out between the
/// send and the handling, and the server publishes. The step that does it is `HandlePublish`
/// where `Publish` is not enabled, and the trace says how it got there.
#[test]
fn a_guard_on_the_send_only_fails_with_the_trace_of_the_sign_out() {
    let (code, stdout, stderr) = refines(&fixture("publish/bad"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesStep"], "{stderr}");
    let steps: Vec<&str> = stderr
        .lines()
        .filter_map(|l| {
            let (n, rest) = l.trim_start().split_once(". ")?;
            n.chars().all(|c| c.is_ascii_digit()).then_some(rest)
        })
        .map(|rest| rest.split_whitespace().next().unwrap_or(""))
        .collect();
    assert_eq!(
        steps,
        ["SignIn", "SendPublish", "SignOut", "HandlePublish"],
        "{stderr}"
    );
    assert!(
        stderr.contains("a step of HandlePublish maps to Publish"),
        "{stderr}"
    );
    assert!(stderr.contains("Publish is not enabled there"), "{stderr}");
    assert!(
        stderr.contains("transfer: none, since the refinement does not hold at these bounds"),
        "{stderr}"
    );
    assert!(stdout.contains("FAIL: 1 error"), "{stdout}");
    // The faulty step is the overlay's own, read in its file; the effects it inherited are the
    // app's, read in that.
    assert!(
        stderr.contains("overlays/publish/bad.rdra:9:1"),
        "HandlePublish is at the overlay: {stderr}"
    );
    assert!(
        stderr.contains("overlays/publish/app.rdra:31:1"),
        "Publish's effect is at the app: {stderr}"
    );
}

/// An app that knows nothing of a session, with one added by an overlay that only guards the app's
/// Publish: the overlay implements nothing, and the app's `after` assertion and its `stable`
/// property transfer as they are.
#[test]
fn a_session_retrofitted_onto_an_app_transfers_its_checks() {
    let (code, stdout, stderr) = refines(&fixture("retrofit/low"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        transferred(&stdout),
        ["AfterAssert_Publish_0", "PublishedStays"],
        "{stdout}"
    );
}

/// A commit step no step of the search takes is an error: the refinement holds of it because
/// there is nothing to hold, and nothing transfers.
#[test]
fn a_commit_step_that_never_runs_is_an_error() {
    let (code, stdout, stderr) = refines(&fixture("degenerate/never_runs"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesNeverRuns"], "{stderr}");
    assert!(
        stderr.contains("no step of HandlePublish is reachable"),
        "{stderr}"
    );
    assert!(transferred(&stdout).is_empty(), "{stdout}");
    assert!(stderr.contains("transfer: none"), "{stderr}");
    assert!(stdout.contains("FAIL: 1 error"), "{stdout}");
}

/// A reached state of the overlay no step leaves, where the app can move, is an error: R15's
/// deadlock condition, with the trace to the state.
#[test]
fn a_state_no_step_leaves_is_an_error() {
    let (code, stdout, stderr) = refines(&fixture("degenerate/stuck"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesStuck"], "{stderr}");
    assert!(
        stderr.contains("where the refined model can move (Publish)"),
        "{stderr}"
    );
    let at = stderr.find("1. SendPublish").expect("the trace");
    assert!(
        !stderr[at..].contains("2. "),
        "the state is one send from the start: {stderr}"
    );
    assert!(
        transferred(&stdout).is_empty(),
        "nothing transfers from a stuck overlay: {stdout}"
    );
    assert!(stdout.contains("FAIL: 1 error"), "{stdout}");
}

/// A search that stops at a cap has states it did not expand, and no step leaves those. An
/// overlay's stuck state is read on a complete search only, so a cap is a note and not a
/// `RefinesStuck` (the sample has a variant, so its search is read for the liveness transfer too).
#[test]
fn a_search_that_stops_at_a_cap_finds_no_stuck_state() {
    let overlay = "samples/formal-verification/refines_order_overlay.rdra";
    // `--bounded`: the verdict does not depend on a solver.
    let (code, stdout, stderr) = refines(overlay, &["--bounded", "--max-states", "4"]);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    assert!(stderr.contains("(StateCapReached)"), "{stderr}");
    assert!(errors(&stderr).is_empty(), "{stderr}");
    assert!(!stderr.contains("RefinesStuck"), "{stderr}");
    assert!(
        transferred(&stdout).is_empty() && transferred(&stderr).is_empty(),
        "a cap transfers nothing: {stderr}{stdout}"
    );
    assert!(stdout.contains("OK: no errors"), "{stdout}");
}

/// Each fault of an overlay is an error that points at the overlay's file, at the place that is
/// wrong, and the model does not load, so nothing is checked.
#[test]
fn each_fault_of_an_overlay_is_a_load_error_in_its_file() {
    let faults: &[(&str, &str, &str)] = &[
        (
            "upper_missing",
            "13:1",
            "the upper model `missing.rdra` of this overlay cannot be read: no such file or directory",
        ),
        (
            "unknown_upper",
            "14:15",
            "`.implements(Missing)` names no use case of the upper model `app.rdra`",
        ),
        (
            "step_of_the_app",
            "12:40",
            "`Archive` is a use case of the upper model, so it cannot be a step of `.implements(Publish)`",
        ),
        (
            "hidden",
            "12:21",
            "`Publish` is hidden in this overlay: `.implements(Publish)` replaces it with `HandlePublish`",
        ),
        (
            "redeclared",
            "3:3",
            "this overlay declares column `status` of `Post` again, and the upper model already has it",
        ),
        (
            "writes_a_column_of_the_app",
            "11:26",
            "`SendPublish` writes column `Post.status`, which the upper model declares",
        ),
        (
            "writes_rows_of_the_app",
            "9:22",
            "`SendPublish` writes rows of `Post` (`creates`), which the upper model declares",
        ),
        (
            "implements_an_invoker",
            "14:15",
            "`Notify` is implemented by an overlay and `invokes(...)` of the upper model names it",
        ),
        (
            "commit_is_no_step",
            "14:47",
            "`.commit(HandlePublish)` is not one of the steps of `.implements(Publish)`",
        ),
        (
            "no_commit",
            "14:3",
            "`.implements(Publish)` needs a `.by(...)` of its steps and a `.commit(...)` of the one that commits it",
        ),
        (
            "implemented_twice",
            "17:15",
            "`Publish` is implemented twice",
        ),
        (
            "step_of_two",
            "16:38",
            "`HandlePublish` is a step of `.implements(Publish)` already",
        ),
        (
            "chained",
            "11:1",
            "the upper model `ok.rdra` is itself an overlay",
        ),
        (
            "refines_and_overlays",
            "16:1",
            "a model refines at most one other model, and this one already has a `refines(...)`",
        ),
        (
            "extension_clause",
            "3:1",
            "`entity Post` of this overlay extends the entity of the upper model, and carries `table`, which an extension drops",
        ),
        (
            "retry_out_of_range",
            "17:76",
            "`.retries(n)` takes a number of retries from 0 to 8, got 9",
        ),
        (
            "retry_without_request",
            "17:76",
            "no step of `.implements(Publish)` other than its commit creates an entity this overlay adds, so `.retries` has no request to count",
        ),
        (
            "retry_without_key",
            "19:76",
            "`Request`, the request of `.implements(Publish)`, has no mandatory N:1 key to an entity of the upper model",
        ),
    ];
    for (name, at, message) in faults {
        load_error(&format!("errors/{name}"), at, message);
    }
    load_error(
        "retry/creates_its_row",
        "21:64",
        "`Open` does not update `Order`, the entity `OpenRequest` is keyed to",
    );
}

/// `check` and `refines` of the fixture `name` fail to load it, with `message` at `at` of its
/// file.
fn load_error(name: &str, at: &str, message: &str) {
    for command in ["check", "refines"] {
        let (code, stdout, stderr) = run(command, &fixture(name), &[]);
        let file = format!("{FIXTURES}/{name}.rdra");
        let site = format!("error: {file}:{at}: {message}");
        assert_eq!(code, Some(1), "{name} {command}: {stderr}{stdout}");
        assert!(
            stderr.contains(&site),
            "{name} {command}: want `{site}` in\n{stderr}"
        );
        assert!(
            stdout.contains("the model did not load, so nothing was"),
            "{name} {command}: {stdout}"
        );
    }
}

/// The well-formed overlay the faults are made from loads and checks, and so does one that says
/// `updates(HandlePublish, Post)`, which its commit step inherits from `Publish` anyway.
#[test]
fn the_well_formed_overlay_of_the_faults_loads() {
    for name in ["ok", "updates_the_commit_step"] {
        let file = fixture(&format!("errors/{name}"));
        let (code, stdout, stderr) = run("check", &file, &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}{stdout}");
        assert!(errors(&stderr).is_empty(), "{name}: {stderr}");
        let (code, stdout, stderr) = refines(&file, &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}{stdout}");
    }
}

/// An app model of three files and two modules, one of them a closed scope (it has an `import`),
/// overlaid by a file that has an `import` too and by one that has none. The elaboration puts
/// the commit step into the app's files, which could not name it, and the overlay names the
/// app's `Post`, `Archive`, `BucApp` and `IsDraft` through neither a module nor an import. The
/// overlay implements `Publish`, adds the column `req` to `Post`, and guards `Archive`, which it
/// inherits; `audit.rdra` names `Publish` as `ps.Publish`, so it is renamed through the alias.
#[test]
fn an_app_with_modules_and_imports_can_be_overlaid() {
    for name in ["modules/good", "modules/plain"] {
        let file = fixture(name);
        let (code, stdout, stderr) = run("check", &file, &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}{stdout}");
        assert!(errors(&stderr).is_empty(), "{name}: {stderr}");
        let (code, stdout, stderr) = refines(&file, &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}{stdout}");
        assert_eq!(
            transferred(&stdout),
            ["AfterAssert_Publish_0"],
            "{name}: {stdout}"
        );
        // HandlePublish takes Publish's steps, and Archive keeps its own, guarded by `req`.
        assert!(
            stderr.contains("2 mapped steps checked"),
            "{name}: {stderr}"
        );
        let (code, stdout, stderr) = run("states", &file, &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}{stdout}");
        assert!(
            stdout.contains("axes: status[draft|published], req[idle|sent]"),
            "{name}: {stdout}"
        );
    }
}

/// An alias names what it stands for: `ps.Publish`, with `ps` an alias of the module posts, is
/// the use case the overlay implements, and `P.status` and `ps.Post`, with `P` a local name for
/// `Post`, are the app's column and rows.
#[test]
fn an_aliased_name_is_read_for_what_it_stands_for() {
    load_error(
        "modules/hidden_aliased",
        "20:21",
        "`Publish` is hidden in this overlay: `.implements(Publish)` replaces it with `HandlePublish`",
    );
    load_error(
        "modules/writes_aliased",
        "18:26",
        "`SendPublish` writes column `Post.status`, which the upper model declares",
    );
    load_error(
        "modules/writes_aliased",
        "19:22",
        "`SendPublish` writes rows of `Post` (`creates`), which the upper model declares",
    );
}

/// A file of the layer with an `import` sees the app's declarations by their bare ids, as the
/// layer's files without one do, and reads them the same way: a bare `Publish`, which the layer
/// implements, is `OverlayHidden`, and a bare `Post`, whose rows the send creates, is
/// `OverlayEffect`. Were the app's names bound only after the layer is read, the first would be
/// an undefined symbol and the second would load.
#[test]
fn a_bare_app_name_in_a_file_with_an_import_is_read_as_the_apps() {
    load_error(
        "modules/bare_names",
        "14:22",
        "`SendPublish` writes rows of `Post` (`creates`), which the upper model declares",
    );
    load_error(
        "modules/bare_names",
        "15:21",
        "`Publish` is hidden in this overlay: `.implements(Publish)` replaces it with `HandlePublish`",
    );
}

/// An overlay that publishes an entity of the app model takes it out of the lifecycle `refines`
/// compares. The advice to add a `.maps(...)` is for a `refines(...)` block, which an overlay
/// does not write: the error names the overlay.
#[test]
fn an_overlay_that_publishes_an_app_entity_is_told_so() {
    let (code, stdout, stderr) = refines(&fixture("publishes/low"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("error[RefinesUnsupported]: this overlay publishes `Tag` to other models"),
        "{stderr}"
    );
    assert!(!stderr.contains(".maps("), "{stderr}");
    assert!(!stderr.contains("RefinesUnmapped"), "{stderr}");
    assert!(stdout.contains("FAIL:"), "{stdout}");
}

/// `check` and `verify` of an overlay load the elaborated model: the column the overlay adds to
/// Post is in it, with the app's, and so are the overlay's steps and the app's other use cases.
#[test]
fn check_and_verify_load_the_elaborated_model() {
    let (code, stdout, stderr) = run("check", &fixture("publish/good"), &[]);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    assert!(
        stdout.contains("OK: no errors within 1 instance per entity"),
        "{stdout}"
    );
    // `--no-prove`: what is asserted does not depend on a solver.
    let (code, stdout, stderr) = run("verify", &fixture("publish/good"), &["--no-prove"]);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    assert!(stdout.contains("result: ok"), "{stdout}");
    assert!(
        stdout.contains(
            "3 state models, 6 states witnessed, 0 deadlocks, 0 use cases that never run"
        ),
        "{stdout}"
    );
    // Post's columns are the app's `status` and the overlay's `req`.
    let (code, stdout, stderr) = run("states", &fixture("publish/good"), &[]);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    assert!(
        stdout.contains("axes: status[draft|published], req[idle|sent]"),
        "{stdout}"
    );
    // The elaborated model is the one the overlay's own diagnostics read: a deadlock in it names
    // the app's use case that moved the column and the overlay's.
    let (code, _, stderr) = run("check", &fixture("degenerate/stuck"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("Deadlock_Post_req_sent"), "{stderr}");
    assert!(
        stderr.contains("overlays/degenerate/stuck.rdra:"),
        "{stderr}"
    );
}

/// What `--print-elaborated` prints, saved beside the app model and run as a plain model, gives
/// the verdict of the overlay: the same lines on stdout, so the same checks transferred. The two
/// non-vacuity errors (`RefinesNeverRuns`, `RefinesStuck`) are the overlay's: a `refines(...)`
/// block that holds does not ask that the model it refines moves.
#[test]
fn the_elaborated_model_run_as_a_plain_one_gives_the_same_verdict() {
    let cases: Vec<(String, Vec<&str>)> = vec![
        (fixture("publish/good"), vec![]),
        (fixture("publish/bad"), vec![]),
        (fixture("retrofit/low"), vec![]),
        (
            "samples/formal-verification/refines_order_overlay.rdra".to_string(),
            vec!["--bounded"],
        ),
        (
            "samples/formal-verification/refines_order_retry.rdra".to_string(),
            vec!["--instances", "PayRequest=3"],
        ),
        (fixture("retry/resend"), vec!["--instances", "PayRequest=3"]),
    ];
    for (n, (overlay, flags)) in cases.iter().enumerate() {
        let dir = scratch(&format!("elaborated_{n}"));
        let (code, printed, stderr) = refines(overlay, &["--print-elaborated"]);
        assert_eq!(code, Some(0), "{overlay}: {stderr}");
        assert!(printed.contains("\nrefines(\""), "{overlay}: {printed}");
        // The upper model beside the printed one, under the name the overlay gives it.
        let source = repo().join(overlay);
        let written = std::fs::read_to_string(&source).expect("an overlay");
        let name = written
            .split("overlays(\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .expect("a path");
        std::fs::copy(source.parent().unwrap().join(name), dir.join(name))
            .expect("the upper model");
        let plain = dir.join("plain.rdra");
        std::fs::write(&plain, &printed).unwrap();
        let (code_o, stdout_o, stderr_o) = refines(overlay, flags);
        let (code_p, stdout_p, stderr_p) = refines(plain.to_str().unwrap(), flags);
        assert_eq!(code_o, code_p, "{overlay}\n{stderr_o}\n{stderr_p}");
        assert_eq!(stdout_o, stdout_p, "{overlay}");
        assert_eq!(errors(&stderr_o), errors(&stderr_p), "{overlay}");
    }
}

/// The limit of the test above: the printed `refines(...)` block is a plain block, which asks
/// that the model refines and nothing of whether the overlay runs. An overlay that never runs, or
/// is stuck, fails `refines`; what it prints, run as a plain model, passes.
#[test]
fn the_elaborated_model_of_a_vacuous_overlay_passes_as_a_plain_one() {
    for (n, name) in ["degenerate/never_runs", "degenerate/stuck"]
        .iter()
        .enumerate()
    {
        let overlay = fixture(name);
        let (code, _, stderr) = refines(&overlay, &[]);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        let (code, printed, stderr) = refines(&overlay, &["--print-elaborated"]);
        assert_eq!(code, Some(0), "{name}: {stderr}");
        let dir = scratch(&format!("vacuous_{n}"));
        let upper = repo().join(FIXTURES).join("degenerate/app.rdra");
        std::fs::copy(upper, dir.join("app.rdra")).expect("the upper model");
        let plain = dir.join("plain.rdra");
        std::fs::write(&plain, printed).unwrap();
        let (code, _, stderr) = refines(plain.to_str().unwrap(), &[]);
        assert_eq!(code, Some(0), "{name}: {stderr}");
    }
}

/// `--print-elaborated` of a model that writes its own `refines(...)` block has nothing to
/// elaborate, and says so.
#[test]
fn print_elaborated_of_a_refines_block_is_refused() {
    let (code, stdout, stderr) = refines(
        "crates/rdra-ish-cli/tests/fixtures/refines/protocol.rdra",
        &["--print-elaborated"],
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stdout.is_empty(), "{stdout}");
    assert!(stderr.contains("not an `overlays(...)` block"), "{stderr}");
}

/// The flags every run of the retry overlays takes: three requests of one order need three rows.
const THREE_REQUESTS: &[&str] = &["--instances", "PayRequest=3"];

/// Pay as requests of their own, at most three per order (`.retries(2)`): the client may stop
/// waiting and send another, and the server answers a duplicate of a paid order without paying
/// again. The refinement holds, and the variant `.retries` derives falls on every stutter, so
/// the liveness of the app model transfers with its safety. The printed model holds the counter
/// and its writes as ordinary items, and the variant in the block.
#[test]
fn bounded_retries_transfer_the_liveness_of_the_app() {
    let sample = "samples/formal-verification/refines_order_retry.rdra";
    let (code, stdout, stderr) = refines(sample, THREE_REQUESTS);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    assert!(errors(&stderr).is_empty(), "{stderr}");
    let all = format!("{stdout}{stderr}");
    for name in ["PlacedConfirmed", "OrderConfirmed", "Forbidden_Order_0"] {
        assert!(transferred(&all).iter().any(|n| n == name), "{name}: {all}");
    }
    let variant = "variant: the number of rows that meet Order.pay_tries in (t0, t1, t2)";
    assert!(all.contains(variant), "{all}");

    let (code, printed, stderr) = refines(sample, &["--print-elaborated"]);
    assert_eq!(code, Some(0), "{stderr}");
    for line in [
        "pay_tries: Enum(t0, t1, t2, t3) @default(t0) @end(t0, t1, t2, t3)",
        "transitions(SendPay, Order.pay_tries, t2 -> t3)",
        "transitions(HandlePay, Order.pay_tries, (t0, t1, t2, t3) -> t0)",
        ".variant(Order.pay_tries in (t0, t1, t2), ",
        "PayRequest.state in (sent, timed_out), PayRequest.state in (sent))",
    ] {
        assert!(printed.contains(line), "want `{line}` in\n{printed}");
    }
}

/// A retry that sends the same request again rather than a new one escapes the counter: the
/// requests of an order can go round for ever. The derived variant is checked, not trusted, so
/// the search finds the step that raises it, and nothing of the app's liveness transfers.
#[test]
fn a_retry_the_counter_does_not_see_fails_the_variant() {
    let (code, stdout, stderr) = refines(&fixture("retry/resend"), THREE_REQUESTS);
    assert_eq!(code, Some(1), "{stderr}{stdout}");
    assert_eq!(errors(&stderr), ["RefinesVariant"], "{stderr}");
    let step = "a step of ResendPay is a stutter, but the variant goes from";
    assert!(stderr.contains(step), "{stderr}");
    let all = format!("{stdout}{stderr}");
    let lost = "not transferred: PlacedConfirmed: the variant does not fall";
    assert!(all.contains(lost), "{all}");
}

/// A server that pays whatever request it receives pays a duplicate that arrives after the
/// order is confirmed. The trace has two requests in flight for one order.
#[test]
fn a_duplicate_paid_after_confirm_fails_the_refinement() {
    let (code, stdout, stderr) = refines(&fixture("retry/duplicate"), THREE_REQUESTS);
    assert_eq!(code, Some(1), "{stderr}{stdout}");
    assert_eq!(errors(&stderr), ["RefinesStep"], "{stderr}");
    let steps: Vec<&str> = (stderr.lines())
        .filter_map(|l| l.trim_start().split_once(". "))
        .filter(|(n, _)| n.parse::<u32>().is_ok())
        .map(|(_, rest)| rest.split(" [").next().unwrap_or(""))
        .collect();
    let want = [
        "Open",
        "Place",
        "SendPay",
        "SendPay",
        "HandlePay",
        "Confirm",
        "HandlePay",
    ];
    assert_eq!(steps, want, "{stderr}");
}

/// A server that pays again on a duplicate of a paid order refines the app, since Pay may run on
/// a paid order, but that step leaves the image where it was, so no liveness transfers (R14′).
#[test]
fn a_duplicate_that_pays_again_keeps_the_liveness_here() {
    let (code, stdout, stderr) = refines(&fixture("retry/repays"), THREE_REQUESTS);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    let all = format!("{stdout}{stderr}");
    for name in ["PlacedConfirmed", "OrderConfirmed"] {
        let line = format!("not transferred: {name}: a step of this model maps to a step of the refined model but leaves the image unchanged");
        assert!(all.contains(&line), "{all}");
    }
}

/// The bound caps the requests sent, not those lost: once every try is lost the order can send
/// no more, and the app could still pay it, so the overlay is stuck.
#[test]
fn requests_that_are_all_lost_leave_the_overlay_stuck() {
    let (code, stdout, stderr) = refines(&fixture("retry/lost"), THREE_REQUESTS);
    assert_eq!(code, Some(1), "{stderr}{stdout}");
    assert_eq!(errors(&stderr), ["RefinesStuck"], "{stderr}");
}

/// A variant written in the block replaces the one `.retries` derives: the counter is still added,
/// and the written variant, which counts the requests sent and so rises on a send, is the one
/// checked.
#[test]
fn a_written_variant_replaces_the_derived_one() {
    let (code, stdout, stderr) = refines(&fixture("retry/written_variant"), THREE_REQUESTS);
    assert_eq!(code, Some(1), "{stderr}{stdout}");
    assert!(
        errors(&stderr).iter().all(|e| e == "RefinesVariant"),
        "{stderr}"
    );
    assert!(
        stderr.contains("a step of SendPay is a stutter"),
        "{stderr}"
    );
    let all = format!("{stdout}{stderr}");
    let written = "variant: the number of rows that meet PayRequest.state == sent does not fall";
    assert!(all.contains(written), "{all}");
    assert!(!all.contains("pay_tries in"), "{all}");
}

/// An `.implements` without `.retries` beside one with it: the derived variant ranks the arms of
/// every stutter of the block, so the send of Place, `idle -> waiting`, lowers it too, and the
/// liveness of the app transfers.
#[test]
fn the_derived_variant_covers_an_implementation_without_retries() {
    let file = fixture("retry/mixed");
    let (code, stdout, stderr) = refines(&file, THREE_REQUESTS);
    assert_eq!(code, Some(0), "{stderr}{stdout}");
    let all = format!("{stdout}{stderr}");
    for name in ["PlacedConfirmed", "OrderConfirmed"] {
        assert!(transferred(&all).iter().any(|n| n == name), "{name}: {all}");
    }
    let (code, printed, stderr) = refines(&file, &["--print-elaborated"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(printed.contains("Order.request in (idle)"), "{printed}");
}
