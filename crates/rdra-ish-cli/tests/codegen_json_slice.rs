use std::collections::BTreeSet;
use std::process::{Command, Output};

use serde_json::{json, Value};

fn codegen(input: &str, args: &[&str]) -> Output {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(root)
        .args(["codegen", input])
        .args(args)
        .output()
        .expect("run codegen")
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn contract(sample: &str, scope: &[&str]) -> Value {
    contract_at(&format!("samples/{sample}"), scope)
}

fn contract_at(input: &str, scope: &[&str]) -> Value {
    let args = [&["--format", "json"][..], scope].concat();
    serde_json::from_str(&stdout(codegen(input, &args))).expect("JSON contract")
}

fn items(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn id(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn usecases(contract: &Value) -> BTreeSet<&str> {
    items(&contract["usecases"])
        .iter()
        .map(|uc| id(&uc["id"]))
        .collect()
}

#[test]
fn json_hash_matches_the_generated_code_fingerprint() {
    let ts = stdout(codegen("samples/ec-site", &["--lang", "ts"]));
    let fingerprint = ts.lines().nth(1).unwrap();
    let (_, hashes) = fingerprint.split_once("fingerprint: model=").unwrap();
    let (model, _) = hashes.split_once(' ').unwrap();
    assert_eq!(model.len(), 16);
    assert!(model.bytes().all(|c| c.is_ascii_hexdigit()));
    let whole = contract("ec-site", &[]);
    assert_eq!(whole["model"], "samples/ec-site");
    assert_eq!(whole["model_hash"], model);
    assert_eq!(whole.get("scope"), Some(&Value::Null));
}

fn assert_subset(whole: &Value, slice: &Value) {
    for key in ["format", "generator", "model", "model_hash", "check"] {
        assert_eq!(slice[key], whole[key], "{key}");
    }
    for key in [
        "types",
        "states",
        "events",
        "usecases",
        "functions",
        "obligations",
    ] {
        let mut full = items(&whole[key]).iter();
        for item in items(&slice[key]) {
            assert!(full.any(|entry| entry == item), "{key}: {item}");
        }
    }
}

fn assert_closed(contract: &Value) {
    let mut declared: BTreeSet<_> = items(&contract["types"])
        .iter()
        .map(|ty| id(&ty["name"]))
        .collect();
    for state in items(&contract["states"]) {
        declared.extend(["name", "row", "kind"].map(|key| id(&state[key])));
        declared.extend(items(&state["variants"]).iter().map(|v| id(&v["name"])));
    }
    let check = |name: &Value| assert!(declared.contains(id(name)), "undeclared type {name}");
    let check_field = |field: &Value| {
        let ty = &field["type"];
        match ty.as_str() {
            Some(_) => check(ty),
            None if ty["kind"] == "scalar" => {}
            None => check(&ty["name"]),
        }
    };
    for ty in items(&contract["types"]) {
        if let Some(fields) = ty["fields"].as_array() {
            for field in fields {
                check_field(field);
            }
        }
    }
    for state in items(&contract["states"]) {
        check_field(&state["tag"]);
        for variant in items(&state["variants"]) {
            for field in items(&variant["fields"]) {
                check_field(field);
            }
        }
    }
    for event in items(&contract["events"]) {
        check(&event["name"]);
        for field in items(&event["fields"]) {
            check(&field["type"]);
        }
    }
    for uc in items(&contract["usecases"]) {
        if !uc["error"].is_null() {
            check(&uc["error"]);
        }
    }
    for f in items(&contract["functions"]) {
        check(&f["result"]);
        for key in ["rows", "marks", "inputs"] {
            for field in items(&f[key]) {
                check_field(field);
            }
        }
        if !f["event"].is_null() {
            check(&f["event"]["type"]);
        }
        for event in items(&f["raises"]) {
            check(event);
        }
    }
}

#[test]
fn clinic_slices_are_small_closed_and_preserve_whole_model_states() {
    let whole = contract("clinic-ops", &[]);
    let actions = |doc: &Value| {
        items(&doc["usecases"])
            .iter()
            .map(|uc| items(&uc["actions"]).len())
            .sum::<usize>()
    };
    for (flag, axis, root) in [
        ("--buc", "bucs", "BucVisitPayment"),
        ("--event", "events", "EvBillCalculated"),
    ] {
        let slice = contract("clinic-ops", &[flag, root]);
        assert_eq!(slice["scope"][axis], json!([root]));
        assert_subset(&whole, &slice);
        assert!(usecases(&slice).contains("CalculateVisitBill"));
        assert!(usecases(&slice).contains("CallPatientForPayment"));
        if flag == "--event" {
            assert_eq!(
                usecases(&slice),
                BTreeSet::from(["CalculateVisitBill", "CallPatientForPayment"])
            );
        }
        assert!(!items(&slice["functions"]).is_empty());
        assert!(actions(&slice) > 0 && actions(&slice) * 4 < actions(&whole));
        assert!(items(&slice["types"]).len() < items(&whole["types"]).len());
        assert_closed(&slice);
        let appointment = items(&slice["states"])
            .iter()
            .find(|s| s["entity"] == "Appointment")
            .unwrap();
        let completed = items(&appointment["variants"])
            .iter()
            .find(|v| v["name"] == "AppointmentCompleted")
            .unwrap();
        assert!(items(&completed["fields"])
            .iter()
            .any(|f| f["name"] == "completed_at" && f["nullable"] == false));
        assert!(items(&slice["obligations"])
            .iter()
            .any(|o| o["name"] == "OneTransaction"));
    }
}

#[test]
fn repeatable_roots_form_a_union_and_events_follow_buc_handoffs() {
    let slice = contract(
        "clinic-ops",
        &[
            "--usecase",
            "BookAppointment",
            "--usecase",
            "CalculateVisitBill",
            "--event",
            "EvAppointmentCheckedIn",
        ],
    );
    assert_eq!(
        slice["scope"]["usecases"],
        json!(["BookAppointment", "CalculateVisitBill"])
    );
    let ucs = usecases(&slice);
    for expected in [
        "BookAppointment",
        "CheckInPatient",
        "CompleteConsultation",
        "CalculateVisitBill",
        "CallPatientForPayment",
        "IssueReceipt",
    ] {
        assert!(ucs.contains(expected), "{ucs:?}");
    }
    assert_closed(&slice);
    assert_eq!(
        usecases(&contract(
            "clinic-ops",
            &["--usecase", "CalculateVisitBill"]
        )),
        BTreeSet::from(["CalculateVisitBill"])
    );
}

#[test]
fn entity_roots_follow_invoked_apis_and_keep_their_dtos() {
    let slice = contract("api-contract", &["--entity", "Store"]);
    assert_eq!(
        usecases(&slice),
        BTreeSet::from(["ChangeStoreParentOrganization"])
    );
    let dtos: BTreeSet<_> = items(&slice["types"])
        .iter()
        .filter(|ty| ty["kind"] == "dto")
        .map(|ty| id(&ty["id"]))
        .collect();
    assert_eq!(
        dtos,
        BTreeSet::from([
            "ChangeStoreParentOrganizationRequest",
            "StoreParentOrganizationResponse",
            "ApiErrorResponse",
        ])
    );
    assert_closed(&slice);
}

#[test]
fn split_usecase_keeps_run_marks_and_transitive_id_types() {
    let input = "crates/rdra-ish-cli/tests/fixtures/codegen/commit.rdra";
    let whole = contract_at(input, &[]);
    let slice = contract_at(input, &["--usecase", "Ship"]);
    assert_subset(&whole, &slice);
    assert_eq!(usecases(&slice), BTreeSet::from(["Ship"]));
    assert!(items(&slice["events"])
        .iter()
        .any(|event| event["id"] == "EvShipped" && event["name"] == "EvShipped"));
    assert!(items(&slice["functions"])
        .iter()
        .any(|f| !items(&f["marks"]).is_empty()));
    assert!(items(&slice["obligations"])
        .iter()
        .any(|o| o["name"] == "RunMarks_Ship"));
    for (name, kind) in [("Account", "entity"), ("AccountId", "id")] {
        assert!(items(&slice["types"])
            .iter()
            .any(|ty| ty["name"] == name && ty["kind"] == kind));
    }
    for kind in ["event", "mark", "expected-source", "result", "error"] {
        assert!(
            items(&slice["types"]).iter().any(|ty| ty["kind"] == kind),
            "{kind}"
        );
    }
    assert_closed(&slice);
}

#[test]
fn scope_rejects_non_json_modes_and_unknown_ids() {
    for args in [
        &["--lang", "ts"][..],
        &["--code"],
        &["--probe"],
        &["--replay", "-"],
        &["--format", "json", "--check", "out.json"],
        &["--format", "json", "--conformance", "traces"],
    ] {
        let output = codegen(
            "samples/clinic-ops",
            &[args, &["--buc", "BucVisitPayment"]].concat(),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && output.stdout.is_empty(),
            "{args:?}"
        );
        assert!(
            stderr.contains("--buc") || stderr.contains("--format json"),
            "{stderr}"
        );
    }
    for (flag, kind) in [
        ("--buc", "buc"),
        ("--usecase", "usecase"),
        ("--entity", "entity"),
        ("--event", "event"),
    ] {
        let output = codegen("samples/clinic-ops", &["--format", "json", flag, "Unknown"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(
            stderr.contains(&format!("unknown {kind} `Unknown`")),
            "{stderr}"
        );
    }
}
