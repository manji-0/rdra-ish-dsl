//! `rdra-ish refines`: the refinement check of a model pair (#683,
//! docs/theory/refinement.md). The pairs are in tests/fixtures/refines: `order.rdra` is the
//! use-case level, each other file a protocol level that refines it or a fault planted in one.

mod common;

use std::process::Command;

#[path = "common/root.rs"]
mod root;
use root::repo;

const FIXTURES: &str = "crates/rdra-ish-cli/tests/fixtures/refines";

/// The exit code, stdout and stderr of `rdra-ish refines <file> <flags>` run at the
/// repository root, with sites relative to it.
fn refines(file: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .arg("refines")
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

/// The sample refines its use-case level: every step of RecvPlaceAck and RecvConfirmOk is a
/// step of Place and Confirm, and the two sends write only `request`, which the mapping drops,
/// so Lemma P2 discharges them without comparing a step.
#[test]
fn the_sample_refines_its_use_case_level() {
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &[],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "OK: no errors within 1 instance per entity, Int 0..5\n"
    );
    assert_eq!(
        stderr,
        "\
refines: skills/rdra-ish-verify/samples/refines_order.rdra
bounds: 1 instance per entity, Int 0..5, for both models; no state cap, memory 4GiB
checked: 1 initial state, 6 states and 5 steps of this model; 3 mapped steps checked against the steps of the refined model, 0 stutter steps compared with their image; SendPlace, SendConfirm write no mapped variable, so their 2 stutter steps were not compared (Lemma P2)
"
    );
    // At two instances per entity both models are built with two slots of `Order`.
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &["--instance-count", "2"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("within 2 instances per entity"), "{stdout}");
    assert!(stderr.contains("31 states and 50 steps"), "{stderr}");
}

/// A stutter that writes a mapped column is compared with its image, and passes when it
/// writes the value the column holds.
#[test]
fn a_stutter_that_writes_a_mapped_column_is_compared() {
    let (code, _, stderr) = refines(&fixture("stutter_same"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("1 stutter step compared with their image; SendConfirm write no mapped variable, so their 1 stutter step was not compared"),
        "{stderr}"
    );
}

/// A mapped step that writes a value its use case of the refined model does not: the trace
/// of this model to the step, the image of the trace before it (R4), what the step does to
/// the image, and what the use case does from there.
#[test]
fn a_wrong_step_prints_its_trace_and_the_step_it_should_have_been() {
    let file = fixture("step_wrong");
    let (code, stdout, stderr) = refines(&file, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(
        stdout,
        "FAIL: 1 error, 0 warnings within 1 instance per entity, Int 0..5\n"
    );
    let expected = format!(
        "\
error[RefinesStep]: a step of RecvPlaceAck maps to Place, but no step of Place in the refined model goes from the image of its source to the image of its target
  trace of this model (3 steps):
    1. Open [Order#1]                             {file}:8:1
         + Order#1 (status=draft, request=idle)
    2. SendPlace [Order#1]                        {file}:9:1
         Order#1.request: idle -> waiting         {file}:35:1
    3. RecvPlaceAck [Order#1]                     {file}:10:1
         Order#1.status: draft -> confirmed       {file}:37:1
         Order#1.request: waiting -> idle         {file}:36:1
  image in the refined model of the trace before the step: Open, reaching Order#1 {{status=draft}}
  image of the step, which should be a step of Place:
         Order#1.status: draft -> confirmed
  the steps of Place from there:
         Order#1.status: draft -> placed
"
    );
    assert!(stderr.contains(&expected), "{stderr}");
}

/// A stutter that changes a mapped column, which Lemma P2 does not discharge: its step is
/// compared and fails. The mapped step after it then finds its use case disabled.
#[test]
fn a_stutter_that_changes_the_image_fails() {
    let (code, _, stderr) = refines(&fixture("stutter_writes"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesStutter", "RefinesStep"]);
    assert!(
        stderr.contains(
            "error[RefinesStutter]: a step of SendPlace is a stutter, but it changes the image in the refined model"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("  image of the step, which should change nothing:\n         Order#1.status: draft -> placed\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("  Place is not enabled there\n"),
        "{stderr}"
    );
}

/// An initial state of this model whose image is not initial in the refined model.
#[test]
fn an_initial_state_outside_the_refined_models_fails() {
    let (code, _, stderr) = refines(&fixture("init"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesInit"]);
    assert!(
        stderr.contains(
            "  image: Order#1 {status=draft}\n  the initial state of this model:\n         + Order#1 (status=draft, request=idle)\n"
        ),
        "{stderr}"
    );
}

/// The mapping's errors are found before any state is explored, each at its pair or at the
/// block.
#[test]
fn mapping_errors_are_reported_before_the_search() {
    for (name, want) in [
        ("unmapped", &["RefinesUnmapped", "RefinesUnmapped"][..]),
        (
            "unknown",
            &[
                "RefinesUnknownName",
                "RefinesUnmapped",
                "RefinesUnknownName",
            ][..],
        ),
        ("domain", &["RefinesDomainMismatch"][..]),
    ] {
        let (code, stdout, stderr) = refines(&fixture(name), &[]);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        assert_eq!(errors(&stderr), want, "{name}: {stderr}");
        assert!(
            stdout.ends_with("in the refinement mapping, so nothing was checked\n"),
            "{name}: {stdout}"
        );
        assert!(!stderr.contains("checked:"), "{name}: {stderr}");
    }
    let (_, _, stderr) = refines(&fixture("unknown"), &[]);
    let file = fixture("unknown");
    assert!(
        stderr.contains(&format!(
            "error[RefinesUnknownName]: the refined model has no use case `Placing`\n  at {file}:46:3\n"
        )),
        "{stderr}"
    );
    let (_, _, stderr) = refines(&fixture("unmapped"), &[]);
    assert!(
        stderr.contains("use case `RecvConfirmOk` of this model is not mapped: add `.maps(RecvConfirmOk, <use case of the refined model>)` or `.stutter(RecvConfirmOk)`"),
        "{stderr}"
    );
    let (_, _, stderr) = refines(&fixture("domain"), &[]);
    assert!(
        stderr.contains("`Order.status` (draft | placed | confirmed | cancelled, default draft) and `Order.status` (draft | placed | confirmed, default draft) have different domains or defaults"),
        "{stderr}"
    );
}

/// Names of this model are resolved when it is read, so `check` reports them too.
#[test]
fn names_of_this_model_are_resolved_when_it_is_read() {
    let file = fixture("names");
    let (code, stdout, stderr) = refines(&file, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(
        stdout,
        "FAIL: the model did not load, so nothing was checked\n"
    );
    assert!(
        stderr.contains(&format!("error: {file}:43:9: undefined symbol: Ordr")),
        "{stderr}"
    );
    assert!(
        stderr.contains("'RecvPlaceAck' is mapped twice in `refines(...)`"),
        "{stderr}"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .args(["check", &file])
        .output()
        .expect("rdra-ish runs");
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("undefined symbol: Ordr"));
}

/// A model without the block has nothing to refine.
#[test]
fn a_model_without_the_block_is_refused() {
    let (code, _, stderr) = refines(&fixture("order"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("no `refines(...)` block"), "{stderr}");
}

/// A search past `--max-states` decides nothing.
#[test]
fn a_search_past_the_state_cap_is_undecided() {
    let (code, _, stderr) = refines(&fixture("protocol"), &["--max-states", "3"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesUndecided"]);
}
