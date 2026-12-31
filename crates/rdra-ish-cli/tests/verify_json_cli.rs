#[path = "common/scratch.rs"]
mod scratch;

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ORDER: &str = "samples/formal-verification/order.rdra";
const SPLIT: &str = "samples/formal-verification/cross_order_payment_split.rdra";
const SPLIT_RULE: &str = "MultiForbidden_Order_0";

fn repo() -> PathBuf {
    dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn have_tool(tool: &str) -> bool {
    Command::new("which")
        .arg(tool)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn verify(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env_remove("RDRA_Z3")
        .env_remove("RDRA_TLC_JAR")
        .env("RDRA_ISH_NO_PROOF_CACHE", "1")
        .arg("verify")
        .args(args)
        .output()
        .unwrap()
}

fn report(args: &[&str], code: i32) -> Value {
    let output = verify(&[args, &["--format", "json"]].concat());
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.starts_with(b"{\n"));
    assert!(output.stdout.ends_with(b"\n}\n"));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn check<'a>(json: &'a Value, name: &str) -> &'a Value {
    json["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("{name} missing from {}", json["checks"]))
}

fn violation<'a>(json: &'a Value, name: &str) -> &'a Value {
    json["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == name)
        .unwrap_or_else(|| panic!("{name} missing from {}", json["violations"]))
}

#[test]
fn whole_model_has_a_fingerprint_checks_and_proof() {
    let json = report(&[ORDER, "--instances", "Order=2"], 0);
    assert_eq!(json["format"], "rdra-ish verify json 1");
    assert_eq!(
        json["generator"],
        concat!("rdra-ish ", env!("CARGO_PKG_VERSION"))
    );
    let order = repo().join(ORDER);
    assert_eq!(
        json["model"]["inputs"],
        dunce::canonicalize(&order)
            .unwrap()
            .strip_prefix(repo())
            .unwrap()
            .to_str()
            .unwrap()
    );
    let hash = json["model"]["hash"].as_str().unwrap();
    let project = rdra_ish_core::load_project(&[order], None).unwrap();
    assert_eq!(
        hash,
        rdra_ish_core::fingerprint::program_hash(&project.program)
    );
    assert_eq!(hash.len(), 16);
    assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(json["bounds"]["instances"]["Order"], 2);
    assert_eq!(json["bounds"]["instance_count"], 2);
    assert!(json["scope"].is_null());
    assert!(json["tlc_result"].is_null());
    assert_eq!(json["result"], "ok");
    assert_eq!(json["state_models"]["state_models"], 1);
    assert_eq!(
        check(&json, "AfterAssert_DeliverOrder_0")["kind"],
        "after_assert"
    );
    let fallback = check(&json, "PaidLeadsToShipped");
    assert_eq!(fallback["verdict"], "ok");
    assert_eq!(fallback["cone"], "RdraSpec_PaidLeadsToShipped");
    assert_eq!(fallback["states"], 31);
    assert_eq!(json["violations"], serde_json::json!([]));
    if have_tool("z3") {
        assert!(json["proof"]["solver"].as_str().unwrap().contains("Z3"));
        assert_eq!(json["proof"]["whole_model"], true);
        assert!(json["proof"]["proved"].as_u64().unwrap() > 0);
        assert_eq!(check(&json, "Forbidden_Order_0")["proof"], "proved");
    }
}

#[test]
fn counterexample_still_writes_json_on_exit_one() {
    let json = report(&[SPLIT, "--no-prove"], 1);
    assert_eq!(json["result"], "counterexample");
    assert!(json["proof"].is_null());
    assert_eq!(check(&json, SPLIT_RULE)["kind"], "invariant");
    assert_eq!(check(&json, SPLIT_RULE)["verdict"], "violated");
    let failure = violation(&json, SPLIT_RULE);
    assert_eq!(failure["severity"], "error");
    assert!(failure["site"]
        .as_str()
        .unwrap()
        .ends_with("cross_order_payment_split.rdra:44:1"));
    assert!(failure["trace"]
        .as_array()
        .unwrap()
        .iter()
        .any(|line| { line.as_str().unwrap().contains("3. Cancel [Order#1]") }));
    let steps = failure["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[1]["action"], "Pay_1");
    assert_eq!(steps[1]["usecase"], "Pay");
    let cancel = &steps[2];
    assert_eq!(cancel["action"], "Cancel");
    assert_eq!(cancel["usecase"], "Cancel");
    assert_eq!(cancel["bound"], serde_json::json!(["Order#1"]));
    assert!(cancel["site"]
        .as_str()
        .unwrap()
        .ends_with("cross_order_payment_split.rdra:19:1"));
    let change = &cancel["changes"][0];
    assert_eq!(change["kind"], "set");
    assert_eq!(change["at"], "Order#1");
    assert_eq!(change["field"], "status");
    assert_eq!(change["from"], "pending");
    assert_eq!(change["to"], "cancelled");
    assert!(change["site"]
        .as_str()
        .unwrap()
        .contains("cross_order_payment_split.rdra:38:"));
}

#[test]
fn capped_scope_keeps_the_same_verdict_when_denied() {
    let args = [
        ORDER,
        "--no-prove",
        "--buc",
        "BucOrderLifecycle",
        "--max-states",
        "1",
    ];
    let json = report(&args, 0);
    let denied = report(&[args.as_slice(), &["--deny-undecided"]].concat(), 1);
    assert_eq!(json, denied);
    assert_eq!(json["scope"]["flags"], "--buc BucOrderLifecycle");
    assert_eq!(
        json["scope"]["bucs"],
        serde_json::json!(["BucOrderLifecycle"])
    );
    assert_eq!(json["bounds"]["max_states"], 1);
    assert_eq!(json["result"], "not_decided");
    assert_eq!(check(&json, "Forbidden_Order_0")["verdict"], "not_decided");
    assert!(!json["undecided"].as_array().unwrap().is_empty());
}

#[test]
fn refinement_transfer_names_the_source() {
    let json = report(
        &[
            "samples/formal-verification/refines_order_protocol.rdra",
            "--no-prove",
        ],
        0,
    );
    let transferred = json["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["verdict"] == "transferred")
        .unwrap();
    assert!(transferred["transferred_from"]
        .as_str()
        .unwrap()
        .contains(".rdra"));
    assert!(transferred["states"].is_null());
}

#[test]
fn explicit_text_matches_default_and_json_conflicts_with_plan() {
    let default = verify(&[ORDER, "--no-prove"]);
    let text = verify(&[ORDER, "--no-prove", "--format", "text"]);
    assert_eq!(default.status.code(), Some(0));
    assert_eq!(default.status, text.status);
    assert_eq!(default.stdout, text.stdout);
    assert_eq!(default.stderr, text.stderr);
    let conflict = verify(&[ORDER, "--format", "json", "--plan", "plan.json"]);
    assert_eq!(conflict.status.code(), Some(2));
    assert!(conflict.stdout.is_empty());
}

#[test]
fn missing_required_solver_still_writes_a_tool_error_report() {
    let json = report(&[ORDER, "--prove", "--z3", "no-such-z3"], 1);
    assert_eq!(json["result"], "tool_error");
    assert!(json["proof"].is_null());
    assert_eq!(check(&json, "Forbidden_Order_0")["verdict"], "ok");
}

#[test]
fn property_and_state_model_failures_keep_their_own_findings() {
    let order_stability = report(
        &[
            "samples/formal-verification/order_stability.rdra",
            "--no-prove",
        ],
        1,
    );
    assert_eq!(
        check(&order_stability, "CancelledStaysCancelled")["kind"],
        "order_stability"
    );
    assert_eq!(
        check(&order_stability, "CancelledStaysCancelled")["verdict"],
        "violated"
    );
    assert_eq!(
        check(&order_stability, "ShippedStaysShipped")["verdict"],
        "ok"
    );

    let reach = report(
        &[
            "samples/formal-verification/can_reach_unmet.rdra",
            "--no-prove",
        ],
        1,
    );
    assert_eq!(check(&reach, "OrderCanFinish")["kind"], "can_reach");
    assert_eq!(check(&reach, "OrderCanFinish")["verdict"], "violated");

    let state = report(
        &[
            "samples/formal-verification/unwitnessed_state.rdra",
            "--no-prove",
        ],
        1,
    );
    assert_eq!(state["result"], "counterexample");
    assert!(state["state_models"]["errors"].as_u64().unwrap() > 0);
    let witness = violation(&state, "Witness_Order_status_refunded");
    assert_eq!(witness["trace"], serde_json::json!([]));
    assert!(witness.get("steps").is_none());
}

#[test]
fn escalated_counterexample_keeps_the_base_check_ok() {
    if !have_tool("z3") {
        assert_ne!(
            std::env::var("RDRA_REQUIRE_Z3").as_deref(),
            Ok("1"),
            "RDRA_REQUIRE_Z3=1 but z3 is not on PATH"
        );
        return;
    }
    let json = report(
        &[
            "crates/rdra-ish-cli/tests/engine_corpus/z3_two_ok_three_fails.rdra",
            "--prove",
        ],
        1,
    );
    let name = "Forbidden_Order_0";
    assert_eq!(json["result"], "counterexample");
    assert_eq!(json["bounds"]["instance_count"], 2);
    let checks: Vec<_> = json["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["name"] == name)
        .collect();
    assert_eq!(checks.len(), 2);
    let base = check(&json, name);
    assert!(base.get("escalated_instances").is_none());
    assert_eq!(base["verdict"], "ok");
    assert_eq!(base["cone"], "Cone_Forbidden_Order_0");
    assert_eq!(base["proof"], "unproved");
    assert!(base["states"].as_u64().unwrap() > 0);
    let escalated = checks
        .iter()
        .find(|c| c["escalated_instances"] == "3")
        .unwrap();
    assert_eq!(escalated["kind"], "invariant");
    assert_eq!(escalated["verdict"], "violated");
    assert!(escalated["cone"].is_null());
    assert!(escalated["states"].is_null());
    let steps = violation(&json, name)["steps"].as_array().unwrap();
    assert_eq!(steps.last().unwrap()["action"], "Top");
}

#[test]
fn denying_an_unproved_rule_does_not_change_its_bounded_verdict() {
    if !have_tool("z3") {
        return;
    }
    let json = report(
        &[
            "crates/rdra-ish-cli/tests/engine_corpus/z3_product_past_the_range.rdra",
            "--deny-unproved",
        ],
        1,
    );
    assert_eq!(json["result"], "not_decided");
    assert_eq!(json["proof"]["unproved"], 1);
    assert_eq!(check(&json, "Forbidden_Item_0")["verdict"], "ok");
    assert_eq!(check(&json, "Forbidden_Item_0")["proof"], "unproved");
}

#[test]
fn tlc_verdict_is_reported_without_progress_on_stdout() {
    if !have_tool("tlc") {
        return;
    }
    let json = report(&[ORDER, "--no-prove", "--with-tlc"], 0);
    assert_eq!(json["result"], "ok");
    assert_eq!(json["tlc_result"], "ok");
}

#[test]
fn tlc_only_counterexample_keeps_its_text_without_steps() {
    if !have_tool("tlc") && !have_tool("tlc2") {
        assert_ne!(
            std::env::var("RDRA_REQUIRE_TLC").as_deref(),
            Ok("1"),
            "RDRA_REQUIRE_TLC=1 but neither tlc nor tlc2 is on PATH"
        );
        return;
    }
    let out = scratch::scratch("verify_json_tlc_only");
    let json = report(
        &[
            SPLIT,
            "--no-prove",
            "--with-tlc",
            "--max-states",
            "1",
            "--deny-undecided",
            "-o",
            out.to_str().unwrap(),
        ],
        1,
    );
    assert_eq!(check(&json, SPLIT_RULE)["verdict"], "not_decided");
    assert_eq!(json["tlc_result"], "counterexample");
    let failure = violation(&json, SPLIT_RULE);
    assert!(failure.get("steps").is_none());
    assert!(failure["trace"]
        .as_array()
        .unwrap()
        .iter()
        .any(|line| line.as_str().unwrap().contains("from TLC")));
}

/// A rule that holds only because the run lacks a number passes with a warning, and fails the run
/// under `--deny-undecided`.
#[test]
fn a_check_that_holds_at_the_bound_says_so() {
    let model = "crates/rdra-ish-cli/tests/engine_corpus/z3_product_past_the_range.rdra";
    let name = "Forbidden_Item_0";
    let json = report(&[model, "--no-prove"], 0);
    assert_eq!(json["result"], "ok");
    assert_eq!(check(&json, name)["verdict"], "ok");
    let why = check(&json, name)["at_bound"].as_str().unwrap();
    assert!(why.contains("Item.qty") && why.contains("14"), "{why}");
    let denied = report(&[model, "--no-prove", "--deny-undecided"], 1);
    assert_eq!(denied["result"], "not_decided");
    assert_eq!(denied["undecided"], serde_json::json!([why]));
}
