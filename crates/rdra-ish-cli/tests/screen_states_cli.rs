use std::process::{Command, Output};

use serde_json::{json, Value};

#[path = "common/samples.rs"]
mod samples;
#[path = "common/scratch.rs"]
mod scratch;

const WORKFLOW: &str = r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, review, approved, published) @default(draft)
  ready: Bool @default(false)
}
entity Slip "Slip" { id: Int @pk }
relate(Slip, Order, 1:1)

screen Desk "Order desk"
screen Receipt "Receipt screen"
field OrderStatus "Order status"
  access readonly
  required true
  source system
contains(Desk, OrderStatus)
shows(Desk, Slip)
maps_field(OrderStatus, Order.status)

usecase Prepare "Prepare order"
api OrderApi "Order API"
api SlipApi "Slip API"
invokes(Prepare, OrderApi)
updates(OrderApi, Order)
transitions(Prepare, Order.status, draft -> review)
invokes(Prepare, SlipApi)
creates(SlipApi, Slip)
displays(Prepare, Desk)

usecase SkipPrepare "Skip preparation"
transitions(SkipPrepare, Order.status, draft -> review)

usecase Approve "Approve order"
transitions(Approve, Order.status, review -> approved)
condition Ready "Order is ready"
holds(Ready, Order.ready == true)
applies_to(Ready, Approve)
displays(Approve, Desk)

usecase MarkReady "Mark order ready"
sets(MarkReady, Order.ready == true)
usecase Signal "Signal publication"
updates(Signal, Order)
event MayPublish "Publication signaled"
raises(Signal, MayPublish)

usecase Publish "Publish order"
transitions(Publish, Order.status, approved -> published)
triggers(MayPublish, Publish)
navigates(Desk, Receipt).via(Publish)
actor Clerk "Clerk"
performs(Clerk, Publish)

usecase ReadOrder "Read order"
reads(ReadOrder, Order)
displays(ReadOrder, Receipt)

usecase ReadSlip "Read slip"
reads(ReadSlip, Slip)
displays(ReadSlip, Desk)
"#;

fn states(input: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(samples::repo())
        .args(["states", input])
        .args(args)
        .output()
        .unwrap()
}

fn workflow(test: &str) -> std::path::PathBuf {
    let path = scratch::scratch(test).join("orders.rdra");
    std::fs::write(&path, WORKFLOW).unwrap();
    path
}

fn succeeded(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn action<'a>(state: &'a Value, id: &str) -> &'a Value {
    state["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["usecase_id"] == id)
        .unwrap()
}

#[test]
fn workflow_states_report_steps_witnesses_and_blockers_in_all_formats() {
    let path = workflow("screen-workflow");
    let path = path.to_str().unwrap();
    let output = succeeded(states(
        path,
        &[
            "--screen", "Receipt", "--screen", "Desk", "--format", "json",
        ],
    ));
    let report: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["format"], "rdra-ish screen-states json 1");
    assert_eq!(
        report["scope"],
        json!({"screens": ["Receipt", "Desk"], "bucs": [], "without_flags": []})
    );
    let screen = &report["screens"][0];
    assert_eq!(screen["screen_id"], "Desk");
    assert_eq!(screen["entities"], json!(["Order", "Slip"]));
    assert_eq!(
        screen["fields"][0],
        json!({
            "id": "OrderStatus", "label": "Order status", "access": "readonly",
            "required": true, "source": "system", "mapped_entity": "Order", "mapped_column": "status"
        })
    );
    assert_eq!(
        screen["navigations"][0],
        json!({"to_screen": "Receipt", "to_label": "Receipt screen", "via_usecase": "Publish"})
    );
    let patterns = screen["states"].as_array().unwrap();
    let initial = &patterns[0];
    assert_eq!(initial["is_initial"], true);
    assert_eq!(initial["values"]["Order.status"], "draft");
    assert_eq!(initial["witness"]["steps"], json!([]));
    assert_eq!(
        action(initial, "Prepare")["active_steps"],
        json!(["Prepare_1"])
    );
    assert_eq!(
        action(initial, "ReadSlip")["blocked_by"],
        json!([{"kind": "entity_absent", "entity": "Slip"}])
    );
    let intermediate = patterns
        .iter()
        .find(|p| {
            p["values"]["run_mark:Prepare:1"] == true
                && p["values"]["Order.ready"] == false
                && p["values"]["event:MayPublish"] == false
        })
        .unwrap();
    assert_eq!(intermediate["values"]["Order.status"], "review");
    assert_eq!(intermediate["is_terminal"], false);
    assert_eq!(intermediate["witness"]["steps"][0]["action"], "Prepare_1");
    assert_eq!(
        action(intermediate, "Prepare")["active_steps"],
        json!(["Prepare_2"])
    );
    assert_eq!(
        action(intermediate, "Approve")["blocked_by"],
        json!([{
            "kind": "condition_failed", "condition": "Ready",
            "label": "Order is ready", "formula": "Order.ready=true"
        }])
    );
    assert!(action(intermediate, "Publish")["blocked_by"]
        .as_array()
        .unwrap()
        .contains(&json!({"kind": "missing_trigger", "event": "MayPublish"})));

    let prepared = patterns
        .iter()
        .find(|p| {
            p["values"]["Order.status"] == "review"
                && p["values"]["run_mark:Prepare:1"] == false
                && p["values"]["Slip.@exists"] == "present"
        })
        .unwrap();
    let reasons = action(prepared, "Prepare")["blocked_by"]
        .as_array()
        .unwrap();
    assert!(reasons.contains(&json!({
        "kind": "state_mismatch", "entity": "Order", "column": "status",
        "expected": ["draft"], "actual": "review"
    })));
    assert!(reasons.contains(&json!({"kind": "target_bound_reached", "entity": "Slip"})));
    assert_eq!(action(prepared, "ReadSlip")["read_only"], true);
    assert_eq!(action(prepared, "ReadSlip")["enabled"], true);
    let skipped = patterns
        .iter()
        .find(|p| {
            p["values"]["Order.status"] == "review"
                && p["values"]["run_mark:Prepare:1"] == false
                && p["values"]["Slip.@exists"] == "absent"
        })
        .unwrap();
    assert!(action(skipped, "Prepare")["blocked_by"]
        .as_array()
        .unwrap()
        .contains(&json!({
            "kind": "in_flight_mark", "step": "Prepare_2",
            "detail": "expected a run after step 1; found run mark none"
        })));

    let waiting = patterns
        .iter()
        .find(|p| {
            p["values"]["Order.status"] == "approved" && p["values"]["event:MayPublish"] == false
        })
        .unwrap();
    assert_eq!(
        action(waiting, "Publish")["blocked_by"],
        json!([{"kind": "missing_trigger", "event": "MayPublish"}])
    );
    let ready = patterns
        .iter()
        .find(|p| {
            p["values"]["Order.status"] == "approved" && p["values"]["event:MayPublish"] == true
        })
        .unwrap();
    assert_eq!(action(ready, "Publish")["enabled"], true);
    assert_eq!(action(ready, "Publish")["actors"], json!(["Clerk"]));
    assert_eq!(action(ready, "Publish")["navigates_to"], json!(["Receipt"]));
    assert!(patterns
        .iter()
        .any(|p| p["values"]["Order.status"] == "published" && p["is_terminal"] == true));
    let receipt = &report["screens"][1];
    assert_eq!(receipt["screen_id"], "Receipt");
    assert_eq!(receipt["entities"], json!(["Order"]));
    assert_eq!(action(&receipt["states"][0], "ReadOrder")["enabled"], true);

    let table = succeeded(states(path, &["--screen", "Desk", "--format", "table"]));
    for text in [
        "Screen: Desk (Order desk)",
        "run_mark:Prepare:1=true",
        "Prepare_1 -> Prepare_2",
        "state_mismatch",
        "condition_failed",
        "missing_trigger",
        "in_flight_mark",
    ] {
        assert!(table.contains(text), "{text} missing from:\n{table}");
    }

    let csv = succeeded(states(path, &["--screen", "Desk", "--format", "csv"]));
    assert!(csv.starts_with("screen_id,screen_label,pattern_idx,usecase_id,state_summary,"));
    for text in [
        "run_mark:Prepare:1=true",
        "Prepare_1 -> Prepare_2",
        "state_mismatch",
        "condition_failed",
        "missing_trigger",
        "in_flight_mark",
    ] {
        assert!(csv.contains(text), "{text} missing from:\n{csv}");
    }
}

#[test]
fn hidden_guard_rows_enable_the_visible_pattern_without_changing_its_witness() {
    let path = scratch::scratch("screen-hidden-guard").join("order.rdra");
    std::fs::write(
        &path,
        r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, done) @default(draft)
}
entity Gate "Gate" { id: Int @pk  ready: Bool @default(false) }
relate(Order, Gate, 1:1)
usecase OpenGate "Open gate"
sets(OpenGate, Gate.ready == true)
usecase Finish "Finish"
transitions(Finish, Order.status, draft -> done)
condition CanFinish "Gate is open"
holds(CanFinish, Gate.ready == true)
applies_to(CanFinish, Finish)
screen Desk "Order desk"
shows(Desk, Order)
displays(Finish, Desk)
"#,
    )
    .unwrap();
    let output = succeeded(states(
        path.to_str().unwrap(),
        &[
            "--screen",
            "Desk",
            "--format",
            "json",
            "--max-patterns",
            "2",
        ],
    ));
    let report: Value = serde_json::from_str(&output).unwrap();
    let screen = &report["screens"][0];
    assert_eq!(screen["entities"], json!(["Order"]));
    let patterns = screen["states"].as_array().unwrap();
    assert_eq!(patterns.len(), 2);
    assert_eq!(patterns[0]["values"]["Order.status"], "draft");
    assert_eq!(patterns[0]["witness"]["steps"], json!([]));
    assert_eq!(
        action(&patterns[0], "Finish")["active_steps"],
        json!(["Finish"])
    );
    assert_eq!(action(&patterns[0], "Finish")["blocked_by"], json!([]));
    assert_eq!(patterns[0]["is_terminal"], false);
    assert_eq!(patterns[1]["values"]["Order.status"], "done");
    assert_eq!(patterns[1]["witness"]["steps"][0]["action"], "OpenGate");
    assert_eq!(patterns[1]["witness"]["steps"][1]["action"], "Finish");
    assert_eq!(patterns[1]["is_terminal"], true);
}

#[test]
fn screen_states_work_on_public_samples() {
    let clinic: Value = serde_json::from_str(&succeeded(states(
        "samples/clinic-ops",
        &["--screen", "PaymentWindowScreen", "--format", "json"],
    )))
    .unwrap();
    let window = &clinic["screens"][0];
    assert_eq!(window["screen_id"], "PaymentWindowScreen");
    assert_eq!(window["entities"], json!(["PaymentTransaction"]));
    assert!(window["states"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| { action(p, "SettleAtWindow")["enabled"] == true && p["witness"].is_object() }));

    let shop: Value = serde_json::from_str(&succeeded(states(
        "samples/ec-site",
        &["--screens", "--format", "json"],
    )))
    .unwrap();
    assert_eq!(
        shop["generator"],
        concat!("rdra-ish ", env!("CARGO_PKG_VERSION"))
    );
    let project =
        rdra_ish_core::load_project(&[samples::repo().join("samples/ec-site")], None).unwrap();
    assert_eq!(
        shop["model"],
        json!({
            "inputs": std::path::Path::new("samples").join("ec-site").display().to_string(),
            "hash": rdra_ish_core::fingerprint::program_hash(&project.program)
        })
    );
    assert_eq!(shop.get("scope"), Some(&Value::Null));
    assert_eq!(shop["bounds"]["max_patterns"], 1024);
    assert_eq!(shop["bounds"].get("max_states"), Some(&Value::Null));
    let screens = shop["screens"].as_array().unwrap();
    assert!(screens.len() > 1);
    assert!(screens
        .iter()
        .all(|s| !s["states"].as_array().unwrap().is_empty()));
}

#[test]
fn screen_json_reports_effective_bounds_and_lifecycle_scope() {
    let path = scratch::scratch("screen-json-scope").join("order.rdra");
    std::fs::write(
        &path,
        r#"
entity Order "Order" { id: Int @pk }
buc ManageOrders "Manage orders"
usecase ReadOrder "Read order"
contains(ManageOrders, ReadOrder)
reads(ReadOrder, Order)
screen Desk "Order desk"
displays(ReadOrder, Desk)
shows(Desk, Order)
"#,
    )
    .unwrap();
    let output = states(
        path.to_str().unwrap(),
        &[
            "--screens",
            "--format",
            "json",
            "--buc",
            "ManageOrders",
            "--without-usecase",
            "ReadOrder",
            "--instances",
            "Order=2",
            "--int-range-max",
            "3",
            "--max-states",
            "100",
            "--max-patterns",
            "50",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report: Value = serde_json::from_str(&succeeded(output)).unwrap();
    let bounds = stderr.lines().find(|s| s.starts_with("bounds: ")).unwrap();
    let scope = stderr.lines().find(|s| s.starts_with("scope: ")).unwrap();
    assert_eq!(
        report["bounds"],
        json!({
            "instance_count": 1,
            "instances": {"Order": 2},
            "int_range_max": 3,
            "max_states": 100,
            "max_patterns": 50,
            "text": format!("{bounds}\n{scope}"),
        })
    );
    assert_eq!(
        report["scope"],
        json!({"screens": [], "bucs": ["ManageOrders"], "without_flags": ["--without-usecase ReadOrder"]})
    );
}

#[test]
fn bad_screen_selection_returns_an_error_without_a_report() {
    let path = workflow("screen-selection");
    let output = states(path.to_str().unwrap(), &["--screen", "Missing"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown screen `Missing`"));

    let path = scratch::scratch("screen-none").join("no-screen.rdra");
    std::fs::write(&path, "entity Order \"Order\" { id: Int @pk }\n").unwrap();
    let output = states(path.to_str().unwrap(), &["--screens"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("model declares no screens"));
}

#[test]
fn screen_projection_caps_fail_closed() {
    let path = workflow("screen-caps");
    for (flag, code) in [
        ("--max-states", "StateCapReached_Desk"),
        ("--max-patterns", "PatternCapReached_Desk"),
    ] {
        let output = states(
            path.to_str().unwrap(),
            &["--screen", "Desk", "--format", "json", flag, "1"],
        );
        assert_eq!(output.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let screen = &report["screens"][0];
        assert_eq!(screen["truncated"], true);
        assert_eq!(screen["states"].as_array().unwrap().len(), 1);
        assert_eq!(screen["diagnostics"][0]["code"], code);
    }
}
