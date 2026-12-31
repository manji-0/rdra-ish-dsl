//! `rdra-ish refines`: the refinement check of a model pair
//! (docs/theory/refinement.md). The pairs are in tests/fixtures/refines: `order.rdra` is the
//! use-case level, each other file a protocol level that refines it or a fault planted in one.

mod common;

use std::process::Command;

#[path = "common/root.rs"]
mod root;
use root::repo;

#[path = "common/tools.rs"]
mod tools;
use tools::tool;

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

/// The sample refines its use-case level: every step of RecvPlaceAck, Pay and RecvConfirmOk is
/// a step of Place, Pay and Confirm, and the two sends write only `request`, which the mapping
/// drops, so Lemma P2 discharges them without comparing a step. The use-case level's rule and
/// `after` assertion hold there, so they hold here read through the mapping (R2, R3a), and so
/// do its `stable` and `precedes` properties (R3, R4a). Each
/// send lowers the variant, the orders with no request out, and the use-case level's two
/// liveness properties hold there under WF_vars(Next), so they hold here under this model's
/// (R15′).
#[test]
fn the_sample_refines_its_use_case_level() {
    // `--bounded`: the invariant on its states at these bounds, with no z3, so the output
    // does not depend on the solver.
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &["--bounded"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "\
refinement: established by the invariant (R6) on its states at these bounds, without a search and without z3
transferred: Forbidden_Order_0: holds on every reachable state of this model, read through the mapping (R2)
transferred: AfterAssert_Confirm_0: after Confirm: holds, read through the mapping, after every step of RecvConfirmOk that changes the image (R3a)
transferred: PaidStaysPaid: holds of every step of this model, a stutter included, read through the mapping (R3)
transferred: PaidBeforeConfirmed: holds of every finite trace of this model, read through the mapping (R4a)
transferred: PlacedConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
transferred: OrderConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
OK: no errors within 1 instance per entity, Int 0..5
"
    );
    assert_eq!(
        stderr,
        "\
refines: skills/rdra-ish-verify/samples/refines_order.rdra
bounds: 1 instance per entity, Int 0..5, for both models; no state cap
invariant (--bounded): Order.paid == true when Order.request == waiting, Order.status == placed; checked on its states at these bounds only, enumerated without a search (R6 at these bounds); with z3 it is proved for any number of rows
invariant: 13 of the 14 states at these bounds meet it, moves from them read: 10; SendPlace, SendConfirm discharged by the write set (Lemma P2)
checked: 1 initial state, 7 states and 8 steps of this model; 6 mapped steps checked against the steps of the refined model, 0 stutter steps compared with the image; the 2 stutter steps of SendPlace, SendConfirm not compared: they write no mapped variable (Lemma P2)
variant: the number of rows that meet Order.request == idle (0 to 1 on the reached states) falls on each of the 2 stutter steps that change the state (P3)
transfer: the refined model's state rules, `after` assertions and temporal properties, decided by its own search (5 states) at the bounds above, the liveness properties under WF_vars(Next) alone, read on this model through the mapping; what holds there holds here at these bounds (R2, R3, R3a, R4a, R14′ and R15′ of docs/theory/refinement.md)
"
    );
    // At two instances per entity both models are built with two slots of `Order`.
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &["--instance-count", "2", "--bounded"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("within 2 instances per entity"), "{stdout}");
    assert_eq!(
        transfer(&stdout).0,
        [
            "Forbidden_Order_0",
            "AfterAssert_Confirm_0",
            "PaidStaysPaid",
            "PaidBeforeConfirmed",
            "PlacedConfirmed",
            "OrderConfirmed"
        ]
    );
    assert!(stderr.contains("43 states and 98 steps"), "{stderr}");
    assert!(
        stderr.contains("169 of the 196 states at these bounds meet it"),
        "{stderr}"
    );
    // `--no-transfer` stops after the check.
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &["--no-transfer", "--bounded"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout,
        "refinement: established by the invariant (R6) on its states at these bounds, without a search and without z3\nOK: no errors within 1 instance per entity, Int 0..5\n"
    );
    assert!(!stderr.contains("transfer"), "{stderr}");
}

/// With z3, the sample's invariant is proved inductive and the refinement shown action by
/// action for any number of rows (Theorem R6); the refined model's rule z3 proves transfers
/// for any number of rows.
#[test]
fn the_sample_refines_for_any_number_of_rows_with_z3() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &[],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.starts_with("refinement: established by the invariant (R6), with z3, for any number of rows at Int 0..5\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("transferred: Forbidden_Order_0: holds on every reachable state of this model, read through the mapping, for any number of rows at Int 0..5"),
        "{stdout}"
    );
    for line in [
        "invariant: inductive: Order.paid == true when Order.request == waiting, Order.status == placed",
        "invariant: Definition P under the invariant: initial states: map to initial states; RecvPlaceAck -> Place: holds; RecvConfirmOk -> Confirm: holds; Open -> Open: holds; Pay -> Pay: holds; SendPlace, SendConfirm: stutters discharged by their write sets (Lemma P2)",
        "invariant: the lifted conditions held to 18 native moves of this model at these bounds, from the 7 states its search reaches and the 12 states where the invariant and its lemmas hold, reached or not",
    ] {
        assert!(stderr.contains(line), "{line}\n{stderr}");
    }
}

/// The invariant's failures: one that misses an initial state, one that is not inductive, and
/// one inductive but too weak, which lets a mapped step's guard fall short of its use case's
/// on a state no search reaches. Each fails Theorem R6 where the search (R6a) passes, so the
/// refinement holds at these bounds and transfers there, and `refines` exits 1. Both ways:
/// with z3 for any number of rows and at these bounds.
#[test]
fn an_invariant_that_does_not_establish_the_refinement_fails() {
    let z3 = tool("z3", "RDRA_REQUIRE_Z3");
    for (name, want) in [
        ("inv_init", "RefinesInvariantInit"),
        ("inv_open", "RefinesInvariant"),
        ("inv_weak", "RefinesLocalStep"),
    ] {
        let modes: &[&[&str]] = match z3 {
            true => &[&[], &["--bounded"]],
            false => &[&["--bounded"]],
        };
        for flags in modes {
            let (code, stdout, stderr) = refines(&fixture(name), flags);
            assert_eq!(code, Some(1), "{name} {flags:?}: {stderr}");
            assert!(
                errors(&stderr).iter().all(|e| e == want),
                "{name} {flags:?}: {stderr}"
            );
            assert!(
                stdout.starts_with("refinement: established by the search (R6a) at these bounds; the invariant does not establish it"),
                "{name} {flags:?}: {stdout}"
            );
            assert!(
                name == "inv_init" || stdout.contains("transferred: "),
                "{name} {flags:?}: {stdout}"
            );
        }
    }
    // The weak invariant's counterexample is the waiting, placed, unpaid order.
    let (_, _, stderr) = refines(&fixture("inv_weak"), &["--bounded"]);
    assert!(
        stderr.contains("from: Order#1 {status=placed, paid=false, request=waiting}"),
        "{stderr}"
    );
    if z3 {
        let (_, _, stderr) = refines(&fixture("inv_weak"), &[]);
        assert!(
            stderr.contains("Order#1 (present) status=placed, paid=false, request=waiting -> status=confirmed, request=idle"),
            "{stderr}"
        );
    }
}

/// With the invariant established, a search that stops at its cap decides nothing on its own
/// but does not undo the refinement: the invariant needs no search.
#[test]
fn the_invariant_establishes_the_refinement_without_a_complete_search() {
    let (code, stdout, stderr) = refines(&fixture("inv_ok"), &["--bounded", "--max-states", "3"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.starts_with(
            "refinement: established by the invariant (R6) on its states at these bounds"
        ),
        "{stdout}"
    );
    assert!(
        stderr.contains("note: the search of this model stopped after"),
        "{stderr}"
    );
    // The liveness transfer reads the search, so it is not made.
    assert!(
        stdout.contains(
            "not transferred: PlacedConfirmed: the search of this model stopped at a cap"
        ),
        "{stdout}"
    );
}

/// With the refinement established by the invariant with z3, a rule of the refined model that
/// z3 proves transfers for any number of rows (Corollary R2∞) though the refined model's search
/// stopped at a cap: the proof does not read that search, and a rule the search left undecided
/// is not refuted.
#[test]
fn a_rule_z3_proves_transfers_for_any_number_of_rows_past_a_stopped_search() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let (code, stdout, stderr) = refines(
        "samples/formal-verification/refines_order_protocol.rdra",
        &["--max-states", "3"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.starts_with("refinement: established by the invariant (R6), with z3, for any number of rows at Int 0..5\n"),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("transferred: Forbidden_Order_0: ")
                && l.contains("for any number of rows at Int 0..5")),
        "{stdout}"
    );
    // What reads the search alone stays undecided.
    assert!(
        stdout.contains("not transferred: AfterAssert_Confirm_0: undecided on the refined model"),
        "{stdout}"
    );
}

/// The names of the `transferred: <name>:` and `not transferred: <name>:` lines, in order.
fn transfer(stdout: &str) -> (Vec<&str>, Vec<&str>) {
    let names = |prefix: &str| -> Vec<&str> {
        (stdout.lines())
            .filter_map(|l| l.strip_prefix(prefix))
            .filter_map(|l| l.split_once(':').map(|(n, _)| n))
            .collect()
    };
    (names("transferred: "), names("not transferred: "))
}

/// A run holds the constants a model names (docs/state-derivation.md). Where one of the two models
/// alone names one, both hold it: the mapped columns take the same numbers.
#[test]
fn both_models_hold_the_constants_either_names() {
    let (code, stdout, stderr) = refines(&fixture("constants"), &[]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stderr.contains("Int 0..5, 39..41, 499..501, for both models"),
        "{stderr}"
    );
    assert!(
        stdout.contains("refinement: established by the search"),
        "{stdout}"
    );
}

/// A rule or property the refined model breaks transfers nothing: its counterexample in the
/// refined model is printed and the run still passes, since the refinement holds. An
/// `unchanged` it holds transfers to every step of this model (R3); its `leads_to` without a
/// variant and its `can_reach` are left to this model.
#[test]
fn a_rule_the_refined_model_breaks_does_not_transfer() {
    let (code, stdout, stderr) = refines(&fixture("transfer"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        transfer(&stdout),
        (
            vec!["AfterAssert_Confirm_0", "ConfirmedKept"],
            vec![
                "Forbidden_Order_0",
                "AfterAssert_Place_1",
                "ConfirmedFirst",
                "PlacedLeadsToConfirmed",
                "CanConfirm"
            ]
        )
    );
    assert!(
        stdout.contains("transferred: ConfirmedKept: holds of every step of this model, a stutter included, read through the mapping (R3)\n"),
        "{stdout}"
    );
    assert!(
        stderr.contains("in the refined model: property ConfirmedFirst is violated"),
        "{stderr}"
    );
    assert!(
        stdout.contains("not transferred: Forbidden_Order_0: the refined model breaks it, so nothing follows for this model; decide it here with `verify`\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("not transferred: PlacedLeadsToConfirmed: a liveness property transfers only under a variant: declare `.variant(...)` in the `refines` block (R14′, R15′)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("not transferred: CanConfirm: a `can_reach` goal does not transfer"),
        "{stdout}"
    );
    let file = fixture("order_rules");
    assert!(
        stderr.contains(&format!(
            "in the refined model: invariant Forbidden_Order_0 is violated: forbidden state is reachable: status=confirmed witnessed by status=confirmed\n  rule: {file}:28:1\n  counterexample (3 steps):\n"
        )),
        "{stderr}"
    );
}

/// A pair that does not refine transfers nothing.
#[test]
fn a_failed_refinement_transfers_nothing() {
    let (code, stdout, stderr) = refines(&fixture("step_wrong"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(transfer(&stdout), (vec![], vec![]));
    assert!(
        stderr.contains("transfer: none, since the refinement does not hold at these bounds\n"),
        "{stderr}"
    );
}

/// A stutter that writes a mapped column is compared with its image, and passes when it
/// writes the value the column holds.
#[test]
fn a_stutter_that_writes_a_mapped_column_is_compared() {
    let (code, _, stderr) = refines(&fixture("stutter_same"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("1 stutter step compared with the image; the 1 stutter step of SendConfirm not compared: it writes no mapped variable"),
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

/// A failing step whose trace passes through an earlier failing step: that trace has no
/// image in the refined model (R4 maps a trace only when each of its steps meets the step
/// condition), so the failure names the earlier step instead of printing an image trace.
#[test]
fn a_trace_through_an_earlier_failing_step_has_no_image() {
    let (code, _, stderr) = refines(&fixture("step_after_failing"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesStep", "RefinesStep"]);
    let (_, back) = stderr
        .split_once("error[RefinesStep]: a step of Back")
        .expect("Back fails");
    assert!(
        back.contains(
            "  the trace before the step passes through step 2, a failing step of Jump, so it has no image in the refined model; the image of the step's source: Order#1 {status=confirmed}\n"
        ),
        "{stderr}"
    );
    assert!(
        !back.contains("image in the refined model of the trace"),
        "{stderr}"
    );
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
    let (_, _, stderr) = refines(&fixture("range"), &[]);
    assert!(
        stderr.contains("`O.a` (0..5, default 1) and `O.a` (0..5, default 0) have different domains or defaults: a column with a `@range` starts at the lowest number of it, so give both the same lowest number"),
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
    assert!(
        stderr.contains("no `refines(...)` or `overlays(...)` block"),
        "{stderr}"
    );
}

/// A search past `--max-states` decides nothing.
#[test]
fn a_search_past_the_state_cap_is_undecided() {
    let (code, _, stderr) = refines(&fixture("protocol"), &["--max-states", "3"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesUndecided"]);
}

/// Under the variant, a liveness property the refined model holds under WF_vars(Next) alone
/// transfers under this model's WF_vars(Next) (R15′); one that holds there only under
/// `.fair(...)` does not (R13), and the refined model's counterexample without it is printed.
#[test]
fn a_liveness_property_transfers_under_the_variant() {
    let (code, stdout, stderr) = refines(&fixture("live"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        transfer(&stdout),
        (vec!["PlacedConfirmed"], vec!["DraftPlaced"])
    );
    assert!(
        stdout.contains("transferred: PlacedConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "not transferred: DraftPlaced: the refined model breaks it without its `.fair(...)`"
        ),
        "{stdout}"
    );
    assert!(
        stderr.contains("variant: the number of rows that meet Order.request == idle (0 to 1 on the reached states) falls on each of the 8 stutter steps that change the state (P3)\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("in the refined model: property DraftPlaced is violated"),
        "{stderr}"
    );
}

/// A stutter step that does not lower the variant is an error with its trace, and no
/// liveness property transfers; the refinement holds, so the rules still would.
#[test]
fn a_stutter_that_does_not_lower_the_variant_fails() {
    let (code, stdout, stderr) = refines(&fixture("variant_rises"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(errors(&stderr), ["RefinesVariant", "RefinesVariant"]);
    assert_eq!(
        transfer(&stdout),
        (vec![], vec!["PlacedConfirmed", "DraftPlaced"])
    );
    assert!(
        stdout.contains("not transferred: PlacedConfirmed: the variant does not fall on every stutter step (error above)"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("FAIL: 2 errors, 0 warnings within 1 instance per entity, Int 0..5\n"),
        "{stdout}"
    );
    assert!(
        stderr.contains("error[RefinesVariant]: a step of SendPlace is a stutter, but the variant goes from 0 to 1 on it; it must fall on every stutter step that changes the state\n  trace of this model (2 steps):\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("  image in the refined model of the trace before the step: Open, reaching Order#1 {status=draft, note=n0, reviewed=false}\n"),
        "{stderr}"
    );
}

/// A step of a mapped use case that changes this model's state but not the image stops the
/// liveness transfer: the image of a behaviour could stand still where the refined model must
/// move. It is no error.
#[test]
fn a_mapped_step_that_leaves_the_image_stops_the_liveness_transfer() {
    let (code, stdout, stderr) = refines(&fixture("variant_still"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        transfer(&stdout),
        (vec![], vec!["PlacedConfirmed", "DraftPlaced"])
    );
    assert!(
        stderr.contains("note: a step of Remind maps to Review and changes this model's state, but not the image in the refined model, so no liveness property transfers\n  trace of this model"),
        "{stderr}"
    );
}

/// A model that stops where the refined model moves takes a liveness property only on the
/// behaviours that never stop (R14′): here every behaviour that places an order stops there.
#[test]
fn a_model_that_stops_where_the_refined_one_moves_takes_liveness_on_endless_behaviours() {
    let (code, stdout, stderr) = refines(&fixture("variant_stuck"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        transfer(&stdout),
        (vec!["PlacedConfirmed"], vec!["DraftPlaced"])
    );
    assert!(
        stdout.contains("transferred: PlacedConfirmed: holds, read through the mapping, on every behaviour of this model that never stops; this model can stop where the refined model moves, so not under WF_vars(Next) (R14′)\n"),
        "{stdout}"
    );
    assert!(
        stderr.contains("note: this model can stop where the refined model can move (Confirm), so a liveness property transfers only to the behaviours of this model that never stop (R14′, not R15′)\n  image: Order#1 {status=placed, note=n0, reviewed=true}\n"),
        "{stderr}"
    );
}

/// The forms of `.variant(...)` are checked as the model is read.
#[test]
fn a_malformed_variant_is_refused_when_the_model_is_read() {
    let (code, stdout, stderr) = refines(&fixture("variant_forms"), &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(
        stdout,
        "FAIL: the model did not load, so nothing was checked\n"
    );
    for want in [
        "`.variant(...)` takes conditions on the rows of an entity, such as `Order.request == idle`, got `Order`",
        "`.variant(...)`: `nope` is no column of an entity of this model",
        "each condition of `.variant(...)` reads the rows of one entity, and `Order.status == Line.status` reads 2",
        "a block takes one `.variant(...)`",
    ] {
        assert!(stderr.contains(want), "no `{want}` in {stderr}");
    }
}

/// The exit code, stdout and stderr of `rdra-ish verify <file> --no-prove <flags>` at the
/// repository root.
fn verify(file: &str, flags: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .args(["verify", file, "--no-prove"])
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

/// Per check a `verify` run names on stdout, its verdict: a cone or property line's for each of
/// its checks, `ok` for a `transferred: <name>: ok (by refinement: ...)` line, and the names
/// of the `error[<name>]:` lines as `counterexample`.
fn verdicts(stdout: &str, stderr: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("transferred: ") {
            let (name, verdict) = rest.split_once(": ").expect("a transferred line");
            assert!(verdict.starts_with("ok (by refinement: "), "{line}");
            out.insert(name.to_string(), "ok".to_string());
        } else if let Some(rest) = line.strip_prefix("property ") {
            if let Some((name, verdict)) = rest.split_once(" (BFS on its cone): ") {
                out.insert(name.to_string(), verdict.to_string());
            }
        } else if let Some((head, verdict)) = line.split_once("]: ") {
            if let Some((_, checks)) = head.split_once(" [") {
                let verdict = verdict.split(' ').next().unwrap_or("").to_string();
                for c in checks.split(", ") {
                    out.insert(c.to_string(), verdict.clone());
                }
            }
        }
    }
    for name in errors(stderr) {
        out.insert(name, "counterexample".to_string());
    }
    out
}

/// `verify` leaves to the refinement the sample's own copies of the use-case level's rule and
/// `leads_to`: it explores neither, and prints each as decided by the refinement (R2, R15′).
/// With `--no-refines-skip` it explores both, and every check has the verdict it has without
/// the flag.
#[test]
fn verify_leaves_the_samples_copies_of_the_refined_checks_to_the_refinement() {
    let file = "samples/formal-verification/refines_order_protocol.rdra";
    let (code, stdout, stderr) = verify(file, &[]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    for want in [
        "refines: refines_order.rdra: the refinement is established by the search (R6a) at these bounds; 2 of the 2 checks of this model that are its checks read through the mapping hold there",
        "transferred: Forbidden_Order_0: ok (by refinement: Forbidden_Order_0 on refines_order.rdra, R2)",
        "transferred: PlacedConfirmed: ok (by refinement: PlacedConfirmed on refines_order.rdra, R15′)",
        "cones: 0 for 0 invariant(s)",
    ] {
        assert!(stdout.contains(want), "no `{want}` in {stdout}");
    }
    assert!(!stdout.contains("Cone_"), "{stdout}");
    let (direct_code, direct, direct_err) = verify(file, &["--no-refines-skip"]);
    assert_eq!(direct_code, Some(0), "{direct}\n{direct_err}");
    assert!(
        !direct.contains("refines:") && !direct.contains("transferred:"),
        "{direct}"
    );
    assert!(
        direct.contains("Cone_Forbidden_Order_0 [Forbidden_Order_0]: ok"),
        "{direct}"
    );
    assert!(
        direct.contains("Cone_PlacedConfirmed [PlacedConfirmed]: ok"),
        "{direct}"
    );
    let (skipped, checked) = (verdicts(&stdout, &stderr), verdicts(&direct, &direct_err));
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    for (name, verdict) in &skipped {
        assert_eq!(
            checked.get(name),
            Some(verdict),
            "{name}: {skipped:?} {checked:?}"
        );
    }
}

/// swap.rdra maps its two Bool columns crosswise. Its rule on `shipped` is the refined model's
/// rule on `paid` read through the mapping, so `verify` leaves it to the refinement; its rule
/// on `paid`, written as the refined model's rule is, is another rule here, which this model
/// breaks: `verify` explores it and fails. The same for the two `stable` properties, which
/// both hold. `--no-refines-skip` gives every check the same verdict.
#[test]
fn a_check_with_the_refined_models_column_names_but_other_columns_is_explored() {
    let file = &fixture("swap");
    let (code, stdout, stderr) = verify(file, &[]);
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert_eq!(errors(&stderr), ["Forbidden_Order_0"], "{stderr}");
    for want in [
        "transferred: Forbidden_Order_1: ok (by refinement: Forbidden_Order_0 on swap_high.rdra, R2)",
        "transferred: ShippedStays: ok (by refinement: PaidStays on swap_high.rdra, R3)",
        "Cone_Forbidden_Order_0 [Forbidden_Order_0]: counterexample",
        "property PaidStays (BFS on its cone): ok",
    ] {
        assert!(stdout.contains(want), "no `{want}` in {stdout}");
    }
    let (direct_code, direct, direct_err) = verify(file, &["--no-refines-skip"]);
    assert_eq!(direct_code, Some(1), "{direct}\n{direct_err}");
    let (skipped, checked) = (verdicts(&stdout, &stderr), verdicts(&direct, &direct_err));
    assert_eq!(skipped, checked);
    assert_eq!(skipped.len(), 4, "{skipped:?}");
}

/// A block that decides nothing says why, and every check is explored: here the refinement
/// fails.
#[test]
fn verify_explores_every_check_when_the_refinement_fails() {
    let (_, stdout, _) = verify(&fixture("step_wrong"), &[]);
    let line = (stdout.lines())
        .find(|l| l.starts_with("refines: "))
        .expect("a refines line");
    assert!(
        line.ends_with(", so each check of this model is checked here"),
        "{line}"
    );
    assert!(!stdout.contains("transferred:"), "{stdout}");
}
