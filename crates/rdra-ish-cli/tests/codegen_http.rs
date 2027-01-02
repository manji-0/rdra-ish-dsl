//! `http_test` (docs/design/http-check.md): `check --code=run` sends the calls of the traces through
//! the handlers of a service written by hand (`fixtures/codegen/http/app.*`), and names the mistakes
//! planted in them. Without the tools of the language its tests are skipped, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;

#[path = "common/output.rs"]
mod output;
use output::text_slashed;

#[path = "common/tools.rs"]
mod tools;
use tools::{tools, CODEGEN};

const TABLE: &str = r#"[model]
name = "ticket"

[code.rust]
domain = "../src/domain.rs"
harness = "../src/harness.rs"
traces = "../tests/rdra_traces.txt"
probe = "../tests/rdra_contract.rs"
dto = "../src/dto.rs"
skeletons = "../src/service"
stores = "memory"
http_test = "../tests/support/http.rs"
"#;

const CARGO: &str = r#"[package]
name = "ticket"
version = "0.1.0"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[workspace]
"#;

/// The body of `send` in the file as written, and what the service puts in its place.
const UNWRITTEN: &str =
    "    let _ = (db, request);\n    unimplemented!(\"rdra-ish unimplemented port\")\n";
const SEND: &str = r#"    // The model says who may call at all; the session says whose order it is.
    let account = request.left.get("parent_account").map_or(0, |id| id.parse().unwrap());
    let fault = std::env::var("FAULT").unwrap_or_default();
    let (mut account, mut path) = (account, request.path.clone());
    if fault == "any_account" {
        account = request.rows.account.first().map_or(0, |row| row.id.to_string().parse().unwrap());
    }
    if let (true, Some(any)) = (fault == "any_order", request.rows.order.first()) {
        path = path.replace("/orders/101", &format!("/orders/{}", any.id));
    }
    let body = request.body.unwrap_or_default();
    let (status, body) = ticket::app::answer(
        db,
        &request.method,
        &path,
        &body,
        request.caller.as_deref(),
        account,
    );
    HttpResponse { status, body }
"#;

const TS_TABLE: &str = r#"[model]
name = "ticket"

[code.ts]
domain = "../src/domain.ts"
harness = "../src/harness.ts"
traces = "../tests/rdra_traces.txt"
probe = "../tests/rdra_contract.ts"
dto = "../src/dto.ts"
skeletons = "../src/service"
stores = "memory"
http_test = "../tests/support/http.ts"
"#;

const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "strict": true,
    "target": "es2022",
    "module": "nodenext",
    "allowImportingTsExtensions": true,
    "noEmit": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "exactOptionalPropertyTypes": true,
    "noUncheckedIndexedAccess": true,
    "erasableSyntaxOnly": true
  },
  "include": ["src", "tests"]
}
"#;

const TS_UNWRITTEN: &str = "  return unwritten(\"send\", db, request);\n";
const TS_SEND: &str = r#"  // The model says who may call at all; the session says whose order it is.
  const fault = process.env["FAULT"];
  const [any, first] = [request.rows.account[0], request.rows.order[0]];
  const account = fault === "any_account" && any !== undefined ? any.id : Number(request.left["parent_account"] ?? "0");
  const path = fault === "any_order" && first !== undefined ? request.path.replace("/orders/101", `/orders/${first.id}`) : request.path;
  return answer(db, request.method, path, request.body ?? "", request.caller, account);
"#;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/http")
}

/// The ticket service before `codegen --code`; `more` is appended to the table.
fn project(name: &str, more: &str) -> PathBuf {
    project_of("ticket", name, more)
}

fn project_of(model: &str, name: &str, more: &str) -> PathBuf {
    let dir = files_of(model, name, &format!("{TABLE}{more}"));
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    write("Cargo.toml", CARGO);
    // The versions the workspace has fetched already.
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    std::fs::copy(lock, dir.join("Cargo.lock")).unwrap();
    write(
        "src/lib.rs",
        "pub mod domain;\npub mod dto;\npub mod service;\n",
    );
    dir
}

/// [`project_of`] in TypeScript.
fn ts_project_of(model: &str, name: &str) -> PathBuf {
    let dir = files_of(model, name, TS_TABLE);
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    std::fs::write(dir.join("tsconfig.json"), TSCONFIG).unwrap();
    dir
}

/// [`project_of`] in Go.
fn go_project_of(model: &str, name: &str) -> PathBuf {
    let dir = files_of(model, name, GO_TABLE);
    std::fs::write(dir.join("go.mod"), "module example.com/ticket\n\ngo 1.27\n").unwrap();
    dir
}

/// [`finish`] in Go.
fn go_finish(dir: &Path, app: &str, send: &str, imports: &str) {
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::copy(fixtures().join(app), dir.join("app/app.go")).unwrap();
    let sender = dir.join("service/http_test.go");
    replace(&sender, GO_UNWRITTEN, send);
    replace(
        &sender,
        "\t\"context\"\n\n",
        &format!("\t\"context\"\n{imports}\n\t\"example.com/ticket/app\"\n"),
    );
    let out = Command::new("gofmt").arg("-l").arg(dir).output().unwrap();
    assert_eq!(text_slashed(&out).trim(), "", "gofmt changes them");
}

/// A project with the fixture `model` and `table` as its rdra.toml.
fn files_of(model: &str, name: &str, table: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-http-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git", "src", "tests"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("model/rdra.toml"), table).unwrap();
    let from = fixtures().join(format!("{model}.rdra"));
    let to = dir.join("model").join(from.file_name().unwrap());
    std::fs::copy(from, to).unwrap();
    dir
}

fn rdra(dir: &Path, args: &[&str], fault: &str) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("FAULT", fault)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .expect("runs rdra-ish");
    (out.status.success(), text_slashed(&out))
}

fn generate(dir: &Path) -> String {
    let (ok, all) = rdra(dir, &["codegen", "model", "--code"], "");
    assert!(ok, "{all}");
    all
}

fn replace(file: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(file).unwrap();
    assert!(
        text.contains(from),
        "{} lacks {from}: {text}",
        file.display()
    );
    std::fs::write(file, text.replace(from, to)).unwrap();
}

/// Puts the handlers of the fixture `app` in the project, and `send` that calls them.
fn finish(dir: &Path, app: &str, send: &str) {
    std::fs::copy(fixtures().join(app), dir.join("src/app.rs")).unwrap();
    replace(
        &dir.join("src/lib.rs"),
        "pub mod domain;",
        "pub mod app;\npub mod domain;",
    );
    replace(&dir.join("tests/support/http.rs"), UNWRITTEN, send);
}

/// [`finish`] in TypeScript.
fn ts_finish(dir: &Path, app: &str, send: &str) {
    std::fs::copy(fixtures().join(app), dir.join("src/app.ts")).unwrap();
    let sender = dir.join("tests/support/http.ts");
    replace(&sender, TS_UNWRITTEN, send);
    replace(
        &sender,
        "type HttpResponse, unwritten } from \"../../src/harness.ts\";\n",
        "type HttpResponse } from \"../../src/harness.ts\";\nimport { answer } from \"../../src/app.ts\";\n",
    );
    let text = std::fs::read_to_string(&sender).unwrap();
    let declared =
        "declare const process: { readonly env: { readonly [name: string]: string | undefined } };";
    std::fs::write(sender, format!("{text}\n{declared}\n")).unwrap();
}

const GO_TABLE: &str = r#"[model]
name = "ticket"

[code.go]
domain = "../domain/domain.go"
harness = "../domain/harness.go"
traces = "../service/testdata/rdra_traces.txt"
probe = "../service/rdra_contract_test.go"
dto = "../dto/dto.go"
skeletons = "../service"
stores = "memory"
http_test = "../service/http_test.go"
"#;

const GO_UNWRITTEN: &str = "\treturn domain.HttpResponse{}, domain.ErrUnimplemented\n";
const GO_SEND: &str = r#"	// The model says who may call at all; the session says whose order it is.
	account, path := request.Left["parent_account"], request.Path
	switch fault := os.Getenv("FAULT"); {
	case fault == "any_account" && len(request.Rows.Account) > 0:
		account = strconv.FormatInt(int64(request.Rows.Account[0].Id), 10)
	case fault == "any_order" && len(request.Rows.Order) > 0:
		path = strings.Replace(path, "/orders/101", "/orders/"+strconv.FormatInt(int64(request.Rows.Order[0].Id), 10), 1)
	}
	r := httptest.NewRequestWithContext(ctx, request.Method, path, strings.NewReader(request.Body))
	r.Header.Set("X-Caller", request.Caller)
	r.Header.Set("X-Account", account)
	w := httptest.NewRecorder()
	app.Router(db).ServeHTTP(w, r)
	return domain.HttpResponse{Status: w.Code, Body: w.Body.String()}, nil
"#;

/// Runs the check with each mistake, whose report names the API and says so.
fn finds_each(dir: &Path, faults: &[(&str, &str, &str)]) {
    let finds = |(fault, api, says): (&str, &str, &str)| {
        let (ok, all) = rdra(dir, &["check", "model", "--code=run"], fault);
        assert!(!ok, "{fault} passes: {all}");
        assert!(all.contains("error[CodeConformance]"), "{fault}: {all}");
        let finding = all.split("error[CodeConformance]").nth(1).unwrap();
        let line =
            (finding.lines()).find(|l| l.trim_start().starts_with(&format!("http: {api}: ")));
        assert!(line.is_some_and(|l| l.contains(says)), "{fault}: {finding}");
    };
    // The build is there: four runs of it at a time.
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(fault) = faults.get(next.fetch_add(1, Ordering::Relaxed)) {
                    finds(*fault);
                }
            });
        }
    });
}

/// The handler refuses every order of several lines, as it may for a total, which the model cannot
/// tell: the run passes, with a warning.
fn warns_of_several(dir: &Path) {
    let (ok, all) = rdra(dir, &["check", "model", "--code=run"], "several_refused");
    assert!(ok, "{all}");
    let says = "]: no call ran of PlaceOrderApi with several items: ";
    let finding = all.split("warning[CodeHttpNeverRan]").nth(1);
    assert!(finding.is_some_and(|f| f.contains(says)), "{all}");
}

/// The cases without the calls of several items that the model runs.
fn no_several_runs(cases: &str) -> String {
    let (format, rest) = cases.split_once('\n').unwrap();
    let mut out = format!("{format}\n");
    let mut case = String::new();
    for line in rest.lines() {
        case.push_str(line);
        case.push('\n');
        if line == "C" || line.starts_with("C ") || line.starts_with("X ") {
            let several = case.lines().any(|l| l.starts_with("N "));
            if !(several && line.starts_with('C')) {
                out.push_str(&case);
            }
            case.clear();
        }
    }
    out
}

/// Each mistake, the API it is reported for, and what the report says.
const LINE_FAULTS: [(&str, &str, &str); 9] = [
    (
        "first_alone",
        "PlaceOrderApi",
        "the store has no new OrderLine",
    ),
    (
        "equal_lines_once",
        "PlaceOrderApi",
        "422, Floor_Product_stock",
    ),
    ("first_qty", "PlaceOrderApi", "and the model has"),
    (
        "qty_one",
        "PlaceOrderApi",
        "OrderLine.qty is 1, and the model has",
    ),
    ("first_product", "PlaceOrderApi", "OrderLine.product_id is"),
    ("first_text", "PlaceOrderApi", "OrderLine.text is"),
    (
        "refused_line_dropped",
        "PlaceOrderApi",
        "the model refuses the call",
    ),
    ("missing_product_dropped", "PlaceOrderApi", "404, NotFound"),
    ("further_swapped", "PlaceOrderApi", "in the new OrderLine"),
];

/// At this cap the traces of the basket take no number over 1, as those of a larger model do at the
/// default one: the check itself has to find room for two unlike quantities.
const SMALL_NUMBERS: &str = "conformance_states = 64\n";

fn small_numbers(dir: &Path) {
    let table = dir.join("model/rdra.toml");
    let text = std::fs::read_to_string(&table).unwrap();
    std::fs::write(table, format!("{text}{SMALL_NUMBERS}")).unwrap();
}

#[test]
fn a_mistake_in_the_lines_of_a_request_fails_the_run() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project_of("basket", "lines", SMALL_NUMBERS);
    generate(&dir);
    let send = r#"    let body = request.body.unwrap_or_default();
    let (status, body) = ticket::app::answer(db, &body, request.caller.as_deref());
    HttpResponse { status, body }
"#;
    finish(&dir, "basket.rs", send);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    assert!(!all.contains("so a handler that"), "{all}");
    finds_each(&dir, &LINE_FAULTS);
    warns_of_several(&dir);

    // The use cases that no API of the model invokes stand as written: a run that denies what is
    // not complete stops there first.
    for file in ["place_order", "receive_product"] {
        let file = dir.join(format!("src/service/{file}.rs"));
        replace(&file, "\"rdra-ish unimplemented port\"", "");
    }
    let deny = ["check", "model", "--code=run", "--deny-incomplete"];
    let (ok, all) = rdra(&dir, &deny, "several_refused");
    assert!(!ok, "{all}");
    assert!(all.contains("error[CodeHttpNeverRan]"), "{all}");
    assert!(!all.contains("--deny-incomplete fails"), "{all}");

    // Where no such call is sent, that none ran is not the fault of the handler.
    let cases = dir.join("tests/rdra_traces_http.txt");
    let text = std::fs::read_to_string(&cases).unwrap();
    std::fs::write(&cases, no_several_runs(&text)).unwrap();
    let out = Command::new("cargo")
        .current_dir(&dir)
        .args(["test", "--test", "rdra_contract", "--", "--nocapture"])
        .env("FAULT", "several_refused")
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    let all = text_slashed(&out);
    assert!(out.status.success(), "{all}");
    assert!(
        all.contains("cannot tell: PlaceOrderApi with several items "),
        "{all}"
    );
    assert!(!all.contains("no call ran of"), "{all}");
}

/// The APIs of two calls of each_rows.rdra.
const EACH_APIS: &str = r#"
api CancelApi "Cancel" method POST path "/orders/{order_id}/cancel" auth none
api PostApi "Post" method POST path "/batches/{batch_id}/post" auth none
maps_field(CancelApi.order_id, Order.id)
maps_field(PostApi.batch_id, Batch.id)
invokes(CancelOrder, CancelApi)
invokes(Post, PostApi)
"#;

/// A call of `updates(..).each(..)` changes the rows that the model does, sent through a handler.
#[test]
fn a_call_on_every_matching_row_goes_through_a_handler() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project_of("../each_rows", "each", SMALL_NUMBERS);
    let model = dir.join("model/each_rows.rdra");
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}{EACH_APIS}")).unwrap();
    generate(&dir);
    let send = r#"    let status = ticket::app::answer(db, &request.path, &request.now);
    HttpResponse { status, body: String::new() }
"#;
    finish(&dir, "each.rs", send);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    let faults = [
        ("cancel_closes", "CancelApi", "and the model has"),
        ("refusal_hidden", "PostApi", "the model refuses the call"),
    ];
    finds_each(&dir, &faults);
}

/// The APIs of two calls of role_rows.rdra. A new price names the one it ends in the path.
const ROLE_APIS: &str = r#"
api SettleApi "Settle" method POST path "/transfers/{transfer_id}/settle" auth none
api ChangePriceApi "Change" method POST path "/prices/{old_id}/change" auth none
dto PriceRequest "Price" { amount: Int }
request(ChangePriceApi, PriceRequest)
maps_field(PriceRequest.amount, Price.amount)
maps_field(SettleApi.transfer_id, Transfer.id)
maps_field(ChangePriceApi.old_id, Price.replaces_id)
invokes(SettleTransfer, SettleApi)
invokes(ChangePrice, ChangePriceApi)
"#;

/// A call of `updates(..).role(..)` writes the rows that the model does, sent through a handler, and
/// the request names no row that another one holds the id of.
#[test]
fn a_call_on_rows_by_their_role_goes_through_a_handler() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    // Every state: under a small cap the traces hold no call that the model refuses.
    let dir = project_of("../role_rows", "roles", "");
    let model = dir.join("model/role_rows.rdra");
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}{ROLE_APIS}")).unwrap();
    generate(&dir);
    let send = r#"    let body = request.body.as_deref().unwrap_or_default();
    let status = ticket::app::answer(db, &request.path, body, &request.now);
    HttpResponse { status, body: String::new() }
"#;
    finish(&dir, "roles.rs", send);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    let faults = [
        ("settle_does_nothing", "SettleApi", "and the model has"),
        ("refusal_hidden", "SettleApi", "the model refuses the call"),
        ("new_beside_old", "ChangePriceApi", "and the model has"),
    ];
    finds_each(&dir, &faults);
}

/// The APIs of two calls of total_rows.rdra.
const TOTAL_APIS: &str = r#"
api EnrolApi "Enrol" method POST path "/courses/{course_id}/enrol" auth none
api FileClaimApi "File" method POST path "/claims/{claim_id}/file" auth none
maps_field(EnrolApi.course_id, Enrolment.course_id)
maps_field(FileClaimApi.claim_id, Claim.id)
invokes(Enrol, EnrolApi)
invokes(FileClaim, FileClaimApi)
"#;

/// A condition on a total refuses the calls that the model does, sent through a handler.
#[test]
fn a_condition_on_a_total_goes_through_a_handler() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project_of("../total_rows", "totals", SMALL_NUMBERS);
    let model = dir.join("model/total_rows.rdra");
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}{TOTAL_APIS}")).unwrap();
    generate(&dir);
    let send = r#"    let status = ticket::app::answer(db, &request.path);
    HttpResponse { status, body: String::new() }
"#;
    finish(&dir, "totals.rs", send);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    let faults = [
        ("full_hidden", "EnrolApi", "the model refuses the call"),
        ("nothing_filed", "FileClaimApi", "and the model has"),
    ];
    finds_each(&dir, &faults);
}

/// Each mistake in a handler, as [`LINE_FAULTS`] has those of the lines.
const FAULTS: [(&str, &str, &str); 20] = [
    (
        "price_and_stock_swapped",
        "AddShowApi",
        "but in the new Show, Show.price is",
    ),
    ("close_opens", "CloseSalesApi", "is answered 409"),
    (
        "note_dropped",
        "PlaceOrderApi",
        "Order.note is null, and the model has",
    ),
    ("missing_row_500", "PayApi", "is answered 500"),
    ("every_error_400", "CancelApi", "is answered 400"),
    (
        "pay_cancels",
        "PayApi",
        "Order.status is Cancelled, and the model has paid",
    ),
    ("pay_error_200", "PayApi", "is answered 200"),
    (
        "quantity_1",
        "PlaceOrderApi",
        "Order.quantity is 1, and the model has",
    ),
    ("title_fixed", "AddShowApi", "Show.title is \"s\""),
    (
        "email_fixed",
        "RegisterApi",
        "Account.email is another value",
    ),
    ("cents_dropped", "AddShowApi", "and the model has 3.25"),
    ("any_order", "PayApi", "/orders/101/pay"),
    ("any_account", "PlaceOrderApi", "Order.account_id is"),
    (
        "total_0",
        "PlaceOrderApi",
        "Order.total is Money(\"12.50\"), and `total` of the body is 0",
    ),
    (
        "note_marked",
        "PayApi",
        "Order.note is null, and `note` of the body is ?",
    ),
    ("another_id", "CancelApi", "and `id` of the body is 999"),
    (
        "price_left_out",
        "OpenSalesApi",
        "but the body has no `price`",
    ),
    (
        "total_as_number",
        "PayApi",
        "but `total` of the body is no text",
    ),
    ("anyone", "CancelApi", "is answered 200"),
    ("two_lines", "PayApi", "is answered 500 one line another"),
];

#[test]
fn a_mistake_in_a_handler_fails_the_run() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project("faults", "");
    let all = generate(&dir);
    assert!(all.contains("rdra_traces_http.txt: "), "{all}");
    assert!(all.contains("through 7 of 7 APIs"), "{all}");
    finish(&dir, "app.rs", SEND);

    let check = ["check", "model", "--code=run"];
    let (ok, all) = rdra(&dir, &check, "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    assert!(
        all.contains(" refused and 6 without a caller, through 7 APIs"),
        "{all}"
    );
    assert!(!all.contains("so a handler that"), "{all}");

    finds_each(&dir, &FAULTS);

    // Every API that answers so is named, whatever lines its answer has.
    let (_, all) = rdra(&dir, &check, "two_lines");
    assert!(all.matches("one line another").count() > 1, "{all}");

    // The model cannot tell the total that the service computes, so its refusal is a right answer,
    // and the run says that no order was placed.
    let (ok, all) = rdra(&dir, &check, "total_negative");
    assert!(ok, "{all}");
    assert!(
        all.contains("PlaceOrderApi ") && all.contains(", and no call ran of PlaceOrderApi"),
        "{all}"
    );
    assert!(all.contains("warning[CodeHttpNeverRan]"), "{all}");

    // The cases are generated: an edited file is one of another model.
    let cases = dir.join("tests/rdra_traces_http.txt");
    replace(&cases, "X NotFound 404", "X NotFound 500");
    let (ok, all) = rdra(&dir, &["check", "model", "--code=fresh"], "");
    assert!(!ok, "{all}");
    assert!(
        all.contains("tests/rdra_traces_http.txt is not the HTTP cases `codegen` generates"),
        "{all}"
    );
}

/// Each mistake in a list, as [`FAULTS`] has those of the calls.
const LIST_FAULTS: [(&str, &str, &str); 17] = [
    ("any_status", "ListShowsApi", "items, and the model has"),
    ("by_id", "ListShowsApi", "of its list is not Show"),
    ("reversed", "ListShowsApi", "item 1 of its list is not Show"),
    ("last_left_out", "ListShowsApi", " is missing"),
    ("page_of_5", "ListShowsApi", "let `send` ask for more"),
    ("empty_404", "ListShowsApi", "the model lists 0 rows"),
    ("two_lists", "ListShowsApi", "the body has several lists"),
    ("no_list", "ListShowsApi", "the body has no list"),
    ("any_account", "ListOrdersApi", "for account_id "),
    (
        "oldest_first",
        "ListOrdersApi",
        "item 1 of its list is not Order",
    ),
    ("note_dropped", "ListOrdersApi", "Order.note is"),
    ("total_left_out", "ListOrdersApi", "the body has no `total`"),
    ("anyone", "ListOrdersApi", "the request has no caller"),
    ("one_show", "ListSalesApi", "no item of its list is Order"),
    ("twice", "ListSalesApi", " is too many"),
    (
        "note_dropped",
        "ListSalesApi",
        "no item of its list is Order",
    ),
    ("anyone", "ListSalesApi", "the request has no caller"),
];

/// The mistakes past the first page, and what the first page alone shows too.
const PAGE_FAULTS: [(&str, &str, &str); 10] = [
    (
        "offset_ignored",
        "ListShowsApi",
        "by pages of 1, after 1 items",
    ),
    (
        "offset_by_one",
        "ListShowsApi",
        "by pages of 1, after 2 items",
    ),
    ("last_left_out", "ListShowsApi", " is missing"),
    ("reversed", "ListShowsApi", "item 1 of its list is not Show"),
    (
        "no_next",
        "ListOrdersApi",
        "ends after 1 items, and the model has",
    ),
    (
        "after_ignored",
        "ListOrdersApi",
        "by pages of 1, after 1 items",
    ),
    (
        "next_is_first",
        "ListOrdersApi",
        "by pages of 3, after 3 items",
    ),
    ("ties_left_out", "ListOrdersApi", "by pages of 1, after "),
    ("one_too_many", "ListOrdersApi", "but its list has 2 items"),
    ("page_500", "ListOrdersApi", "is answered 500"),
];

#[test]
fn a_mistake_in_a_list_fails_the_run() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project_of("lists", "lists", "");
    let all = generate(&dir);
    assert!(all.contains("through 3 of 3 APIs"), "{all}");
    let send = r#"    let account = request.left.get("account_id").map(String::as_str);
    let (status, body) = ticket::app::answer(db, &request.path, request.caller.as_deref(), account);
    HttpResponse { status, body }
"#;
    finish(&dir, "lists.rs", send);
    for correct in ["", "strict"] {
        let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], correct);
        assert!(ok, "{correct}: {all}");
        assert!(
            all.contains(" for a list, 0 refused and 2 without a caller, through 3 APIs"),
            "{all}"
        );
        assert!(!all.contains("so a handler that"), "{all}");
    }
    finds_each(&dir, &LIST_FAULTS);

    // The further pages, once `send` asks for them.
    let sender = dir.join("tests/support/http.rs");
    let run = ["check", "model", "--code=run"];
    let alone = "; checked on its first page alone: ListOrdersApi, ListShowsApi (";
    let says_false = format!("{alone}`sends_pages` says false for it)");
    let (ok, all) = rdra(&dir, &run, "no_next");
    assert!(ok && all.contains(&says_false), "{all}");
    replace(
        &sender,
        "    let (status, body) = ticket",
        r#"    let mut path = request.path.clone();
    if let Some(page) = &request.page {
        path += &format!("?limit={}", page.size);
        if request.api == "ListShowsApi" {
            path += &format!("&offset={}", page.skip);
        } else if let Some(last) = &page.last {
            let last: serde_json::Value = serde_json::from_str(last).unwrap();
            match last["next"].as_str() {
                Some(next) => path += &format!("&after={next}"),
                None => return HttpResponse::end(),
            }
        }
    }
    let (status, body) = ticket"#,
    );
    replace(&sender, "answer(db, &request.path,", "answer(db, &path,");
    let pages = "[\"ListShowsApi\", \"ListOrdersApi\"].contains(&api)\n";
    replace(&sender, "let _ = api;\n    false\n", pages);
    for correct in ["", "strict", "page_of_5"] {
        let (ok, all) = rdra(&dir, &run, correct);
        assert!(ok, "{correct}: {all}");
        assert!(!all.contains("first page alone"), "{all}");
    }
    finds_each(&dir, &PAGE_FAULTS);

    // A file written before there were pages has no such function, and stands as it is.
    let text = std::fs::read_to_string(&sender).unwrap();
    let from = text.find("/// Whether `send` asks `api`").unwrap();
    let to = text.find("/// The status the service answers").unwrap();
    std::fs::write(&sender, format!("{}{}", &text[..from], &text[to..])).unwrap();
    generate(&dir);
    let (ok, all) = rdra(&dir, &run, "no_next");
    let no_function = format!("{alone}the file of `send` has no `sends_pages`; add ");
    assert!(ok && all.contains(&no_function), "{all}");

    // Once the function is there, the probe is not the one to generate.
    let old = std::fs::read_to_string(&sender).unwrap();
    std::fs::write(&sender, &text).unwrap();
    let (ok, all) = rdra(&dir, &run, "");
    assert!(
        !ok && all.contains("generate them again: rdra-ish codegen"),
        "{all}"
    );
    std::fs::write(&sender, old).unwrap();

    // A `send` that reads no column of the list says where to look.
    replace(&sender, "\"account_id\"", "\"parent_account\"");
    finds_each(
        &dir,
        &[(
            "",
            "ListOrdersApi",
            "Has `send` put the value of `request.left`",
        )],
    );
}

/// Before `send` is written the check says so, and the rest of the run stands. The contracts are
/// async here, and so is `send`.
#[test]
fn a_run_says_that_send_is_not_written() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project("unwritten", "async = true\n");
    generate(&dir);
    let sender = std::fs::read_to_string(dir.join("tests/support/http.rs")).unwrap();
    assert!(
        sender.contains("pub async fn send(db: &Database, request: HttpRequest) -> HttpResponse {"),
        "{sender}"
    );
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: not run: no request reaches"), "{all}");
    assert!(
        all.contains("tests/support/http.rs (the HTTP check)"),
        "{all}"
    );
}

#[test]
fn a_mistake_in_a_typescript_handler_fails_the_run() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = ts_project_of("ticket", "ts-faults");
    generate(&dir);
    let check = ["check", "model", "--code=run"];
    let (ok, all) = rdra(&dir, &check, "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: not run: no request reaches"), "{all}");
    ts_finish(&dir, "app.ts", TS_SEND);
    typed(&dir);

    let (ok, all) = rdra(&dir, &check, "");
    assert!(ok, "{all}");
    assert!(
        all.contains(" refused and 6 without a caller, through 7 APIs"),
        "{all}"
    );
    // A value is told as JSON spells it.
    let says = |says: &'static str| match says {
        "Order.status is Cancelled, and the model has paid" => {
            "Order.status is \"cancelled\", and the model has paid"
        }
        "Order.total is Money(\"12.50\"), and `total` of the body is 0" => {
            "Order.total is \"12.50\", and `total` of the body is 0"
        }
        _ => says,
    };
    ts_finds_each(
        &dir,
        &FAULTS.map(|(fault, api, text)| (fault, api, says(text))),
    );

    let (ok, all) = rdra(&dir, &check, "total_negative");
    assert!(ok, "{all}");
    assert!(all.contains(", and no call ran of PlaceOrderApi"), "{all}");
    assert!(all.contains("warning[CodeHttpNeverRan]"), "{all}");

    // The service answers 500 for the error of a function that nobody has written.
    let (ok, all) = rdra(&dir, &check, "pay_unwritten");
    assert!(ok, "{all}");
    assert!(
        all.contains("; stopped at a function that is not written: PayApi "),
        "{all}"
    );

    // Node ends with 0 when only a promise that nothing settles is left.
    let (ok, all) = rdra(&dir, &check, "pay_never_answers");
    assert!(!ok, "{all}");
    assert!(all.contains("/pay is not answered within 10 s"), "{all}");
    // The stores have passed by then, which is not the reason.
    let (ok, all) = rdra(&dir, &check, "pay_leaves_a_rejection");
    assert!(!ok, "{all}");
    let thrown = all.lines().find(|l| l.contains("the service threw at"));
    assert!(
        thrown.is_some_and(|l| l.ends_with("mail server down")),
        "{all}"
    );
    let (ok, all) = rdra(&dir, &check, "pay_ends_the_process");
    assert!(!ok, "{all}");
    assert!(
        all.contains("the run ended before the HTTP check printed its result"),
        "{all}"
    );
}

#[test]
fn a_mistake_in_the_lines_of_a_typescript_request_fails_the_run() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = ts_project_of("basket", "ts-lines");
    small_numbers(&dir);
    generate(&dir);
    ts_finish(
        &dir,
        "basket.ts",
        "  return answer(db, request.body ?? \"\", request.caller);\n",
    );
    typed(&dir);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    ts_finds_each(&dir, &LINE_FAULTS);
    warns_of_several(&dir);
}

#[test]
fn a_mistake_in_a_typescript_list_fails_the_run() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = ts_project_of("lists", "ts-lists");
    let all = generate(&dir);
    assert!(all.contains("through 3 of 3 APIs"), "{all}");
    ts_finish(
        &dir,
        "lists.ts",
        "  return answer(db, request.path, request.caller, request.left[\"account_id\"]);\n",
    );
    typed(&dir);
    let run = ["check", "model", "--code=run"];
    for correct in ["", "strict"] {
        let (ok, all) = rdra(&dir, &run, correct);
        assert!(ok, "{correct}: {all}");
        assert!(
            all.contains(" for a list, 0 refused and 2 without a caller, through 3 APIs"),
            "{all}"
        );
        assert!(!all.contains("so a handler that"), "{all}");
    }
    ts_finds_each(&dir, &LIST_FAULTS);

    // The further pages, once `send` asks for them.
    let sender = dir.join("tests/support/http.ts");
    let alone = "; checked on its first page alone: ListOrdersApi, ListShowsApi (";
    let (ok, all) = rdra(&dir, &run, "no_next");
    let says_false = format!("{alone}`sendsPages` says false for it)");
    assert!(ok && all.contains(&says_false), "{all}");
    replace(
        &sender,
        "  return answer(db, request.path,",
        r#"  const { page } = request;
  let path = request.path;
  if (page !== null) {
    path += `?limit=${page.size}`;
    if (request.api === "ListShowsApi") {
      path += `&offset=${page.skip}`;
    } else if (page.last !== null) {
      const { next } = JSON.parse(page.last);
      if (next === null) {
        return httpEnd;
      }
      path += `&after=${next}`;
    }
  }
  return answer(db, path,"#,
    );
    replace(&sender, "import { type Http", "import { httpEnd, type Http");
    replace(
        &sender,
        "{\n  void api;\n  return false;\n}",
        "[\"ListShowsApi\", \"ListOrdersApi\"].includes(api)",
    );
    typed(&dir);
    for correct in ["", "strict", "page_of_5"] {
        let (ok, all) = rdra(&dir, &run, correct);
        assert!(ok, "{correct}: {all}");
        assert!(!all.contains("first page alone"), "{all}");
    }
    ts_finds_each(&dir, &PAGE_FAULTS);
    let late = "by pages of 1, after 1 items, is not answered within 10 s";
    ts_finds_each(
        &dir,
        &[
            ("page_throws", "ListOrdersApi", "throws: Error: no such"),
            ("page_never_answers", "ListOrdersApi", late),
        ],
    );

    // A file written before there were pages has no such function, and stands as it is.
    let text = std::fs::read_to_string(&sender).unwrap();
    let from = text.find("/**\n * Whether `send` asks `api`").unwrap();
    let to = text.find("/**\n * The status the service").unwrap();
    std::fs::write(&sender, format!("{}{}", &text[..from], &text[to..])).unwrap();
    generate(&dir);
    let (ok, all) = rdra(&dir, &run, "no_next");
    let no_function = format!("{alone}the file of `send` has no `sendsPages`; add ");
    assert!(ok && all.contains(&no_function), "{all}");

    // Once the function is there, the probe is not the one to generate.
    let old = std::fs::read_to_string(&sender).unwrap();
    std::fs::write(&sender, &text).unwrap();
    let (ok, all) = rdra(&dir, &run, "");
    let again = "generate them again: rdra-ish codegen";
    assert!(!ok && all.contains(again), "{all}");
    std::fs::write(&sender, old).unwrap();

    // A `send` that reads no column of the list says where to look.
    replace(&sender, "\"account_id\"", "\"parent_account\"");
    let hint = "Has `send` put the value of `request.left`";
    ts_finds_each(&dir, &[("", "ListOrdersApi", hint)]);
}

#[test]
fn a_use_case_may_have_a_name_of_the_typescript_check() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = ts_project_of("ticket", "ts-names");
    let model = dir.join("model/ticket.rdra");
    let rename = |from: &str, to: &str| {
        for (before, after) in [
            ("usecase ", " "),
            ("Member, ", ")"),
            ("BucBuy, ", ")"),
            ("creates(", ","),
            ("invokes(", ","),
        ] {
            let of = |name: &str| format!("{before}{name}{after}");
            replace(&model, &of(from), &of(to));
        }
    };
    rename("Register", "Unwritten");
    generate(&dir);
    typed(&dir);
    rename("Unwritten", "ConformHttp");
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(!ok, "{all}");
    assert!(all.contains("the name `conformHttp`, which"), "{all}");
}

#[test]
fn a_mistake_in_a_go_handler_fails_the_run() {
    if !tools(&["go"], CODEGEN) {
        return;
    }
    let dir = go_project_of("ticket", "go-faults");
    generate(&dir);
    let check = ["check", "model", "--code=run"];
    let (ok, all) = rdra(&dir, &check, "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: not run: no request reaches"), "{all}");
    go_finish(
        &dir,
        "app.go",
        GO_SEND,
        "\t\"net/http/httptest\"\n\t\"os\"\n\t\"strconv\"\n\t\"strings\"\n",
    );
    let (ok, all) = rdra(&dir, &check, "");
    assert!(ok, "{all}");
    assert!(
        all.contains(" refused and 6 without a caller, through 7 APIs"),
        "{all}"
    );
    let says = |says: &'static str| match says {
        "Order.status is Cancelled, and the model has paid" => {
            "Order.status is \"cancelled\", and the model has paid"
        }
        "Order.total is Money(\"12.50\"), and `total` of the body is 0" => {
            "Order.total is \"12.5\", and `total` of the body is 0"
        }
        _ => says,
    };
    finds_each(
        &dir,
        &FAULTS.map(|(fault, api, text)| (fault, api, says(text))),
    );
    finds_each(
        &dir,
        &[
            ("pay_panics", "PayApi", "panics: no rows"),
            // The memory stores run one transaction at a time.
            (
                "pay_in_a_transaction",
                "PayApi",
                "is not answered within 10 seconds",
            ),
            (
                "pay_leaves_a_transaction",
                "PayApi",
                "but then the database does not answer",
            ),
        ],
    );

    let (ok, all) = rdra(&dir, &check, "total_negative");
    assert!(ok, "{all}");
    assert!(all.contains(", and no call ran of PlaceOrderApi"), "{all}");
    assert!(all.contains("warning[CodeHttpNeverRan]"), "{all}");
    let (ok, all) = rdra(&dir, &check, "pay_unwritten");
    assert!(ok, "{all}");
    assert!(
        all.contains("; stopped at a function that is not written: PayApi "),
        "{all}"
    );
}

/// The packages of a project have names that the probe could use for its own variables.
#[test]
fn the_go_check_compiles_beside_any_package() {
    if !tools(&["go"], CODEGEN) {
        return;
    }
    let dir = go_project_of("ticket", "go-names");
    let table = GO_TABLE
        .replace("harness = \"../domain/harness.go\"\n", "")
        .replace("../domain/", "../x/dto/")
        .replace("../dto/dto.go", "../status/dto.go")
        .replace("../service", "../status");
    std::fs::write(dir.join("model/rdra.toml"), table).unwrap();
    generate(&dir);
    let out = Command::new("gofmt").arg("-l").arg(&dir).output().unwrap();
    assert_eq!(text_slashed(&out).trim(), "", "gofmt changes them");
    let out = Command::new("go")
        .current_dir(&dir)
        .args(["vet", "./..."])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text_slashed(&out));

    let model = dir.join("model/ticket.rdra");
    let text = std::fs::read_to_string(&model).unwrap();
    let kind = "variation Http \"Http\" { request \"Request\" response \"Response\" }\n";
    let text = text.replacen(
        "entity Show \"Show\" {\n",
        &format!("{kind}entity Show \"Show\" {{\n  via: Http @default(request)\n"),
        1,
    );
    std::fs::write(&model, text).unwrap();
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(!ok, "{all}");
    assert!(all.contains("the name `HttpRequest`, which"), "{all}");
}

#[test]
fn a_mistake_in_the_lines_of_a_go_request_fails_the_run() {
    if !tools(&["go"], CODEGEN) {
        return;
    }
    let dir = go_project_of("basket", "go-lines");
    small_numbers(&dir);
    generate(&dir);
    let send = r#"	r := httptest.NewRequestWithContext(ctx, request.Method, request.Path, strings.NewReader(request.Body))
	r.Header.Set("X-Caller", request.Caller)
	w := httptest.NewRecorder()
	app.Router(db).ServeHTTP(w, r)
	return domain.HttpResponse{Status: w.Code, Body: w.Body.String()}, nil
"#;
    let imports = "\t\"net/http/httptest\"\n\t\"strings\"\n";
    go_finish(&dir, "basket.go", send, imports);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("CodeHttpNeverRan"), "{all}");
    finds_each(&dir, &LINE_FAULTS);
    warns_of_several(&dir);
}

#[test]
fn a_mistake_in_a_go_list_fails_the_run() {
    if !tools(&["go"], CODEGEN) {
        return;
    }
    let dir = go_project_of("lists", "go-lists");
    let all = generate(&dir);
    assert!(all.contains("through 3 of 3 APIs"), "{all}");
    let send = r#"	path := request.Path
	r := httptest.NewRequestWithContext(ctx, request.Method, path, strings.NewReader(request.Body))
	r.Header.Set("X-Caller", request.Caller)
	r.Header.Set("X-Account", request.Left["account_id"])
	w := httptest.NewRecorder()
	app.Router(db).ServeHTTP(w, r)
	return domain.HttpResponse{Status: w.Code, Body: w.Body.String()}, nil
"#;
    let imports = "\t\"net/http/httptest\"\n\t\"strings\"\n";
    go_finish(&dir, "lists.go", send, imports);
    let run = ["check", "model", "--code=run"];
    for correct in ["", "strict"] {
        let (ok, all) = rdra(&dir, &run, correct);
        assert!(ok, "{correct}: {all}");
        assert!(
            all.contains(" for a list, 0 refused and 2 without a caller, through 3 APIs"),
            "{all}"
        );
        assert!(!all.contains("so a handler that"), "{all}");
    }
    let says = |says: &'static str| match says {
        "let `send` ask for more" => "let `httpSend` ask for more",
        _ => says,
    };
    finds_each(
        &dir,
        &LIST_FAULTS.map(|(fault, api, text)| (fault, api, says(text))),
    );
    // A handler that appends to a nil slice answers null for a list with no items.
    let nil = "a nil slice is in JSON";
    finds_each(
        &dir,
        &[
            ("nil_list", "ListShowsApi", nil),
            ("nil_list", "ListOrdersApi", "`items`"),
        ],
    );

    // The further pages, once `httpSend` asks for them.
    let sender = dir.join("service/http_test.go");
    let alone = "; checked on its first page alone: ListOrdersApi, ListShowsApi (";
    let (ok, all) = rdra(&dir, &run, "no_next");
    let says_false = format!("{alone}`httpSendsPages` says false for it)");
    assert!(ok && all.contains(&says_false), "{all}");
    replace(
        &sender,
        "\tpath := request.Path\n",
        r#"	path := request.Path
	if page := request.Page; page != nil {
		path += fmt.Sprintf("?limit=%d", page.Size)
		if request.Api == "ListShowsApi" {
			path += fmt.Sprintf("&offset=%d", page.Skip)
		} else if page.Last != "" {
			var last struct{ Next *string }
			if err := json.Unmarshal([]byte(page.Last), &last); err != nil {
				return domain.HttpResponse{}, err
			}
			if last.Next == nil {
				return domain.HttpResponse{}, domain.ErrHttpEnd
			}
			path += "&after=" + *last.Next
		}
	}
"#,
    );
    replace(
        &sender,
        "\t\"net/http/httptest\"\n",
        "\t\"encoding/json\"\n\t\"fmt\"\n\t\"net/http/httptest\"\n",
    );
    replace(
        &sender,
        "\treturn false\n",
        "\treturn api == \"ListShowsApi\" || api == \"ListOrdersApi\"\n",
    );
    for correct in ["", "strict", "page_of_5"] {
        let (ok, all) = rdra(&dir, &run, correct);
        assert!(ok, "{correct}: {all}");
        assert!(!all.contains("first page alone"), "{all}");
    }
    finds_each(&dir, &PAGE_FAULTS);
    let late = "by pages of 1, after 1 items, is not answered within 10 seconds";
    finds_each(
        &dir,
        &[
            ("page_panics", "ListOrdersApi", "panics: no such cursor"),
            ("page_never_answers", "ListOrdersApi", late),
        ],
    );

    // A file written before there were pages has no such function, and stands as it is.
    let text = std::fs::read_to_string(&sender).unwrap();
    let start = text.find("// httpSendsPages says").unwrap();
    let end = text.find("// httpStatus is the status").unwrap();
    let old = format!("{}{}", &text[..start], &text[end..]);
    std::fs::write(&sender, &old).unwrap();
    generate(&dir);
    let (ok, all) = rdra(&dir, &run, "no_next");
    let no_function = format!("{alone}the file of `httpSend` has no `httpSendsPages`; add ");
    assert!(ok && all.contains(&no_function), "{all}");

    // Once the function is there, the probe is not the one to generate.
    std::fs::write(&sender, &text).unwrap();
    let (ok, all) = rdra(&dir, &run, "");
    let again = "generate them again: rdra-ish codegen";
    assert!(!ok && all.contains(again), "{all}");
    std::fs::write(&sender, old).unwrap();

    // An `httpSend` that reads no column of the list says where to look.
    replace(&sender, "\"account_id\"", "\"parent_account\"");
    let hint = "Has `httpSend` put the value of `request.Left`";
    finds_each(&dir, &[("", "ListOrdersApi", hint)]);
}

/// [`finds_each`] in TypeScript: the check itself for the first mistake alone, since each would run
/// `tsc` again, and what it runs for all.
fn ts_finds_each(dir: &Path, faults: &[(&str, &str, &str)]) {
    finds_each(dir, &faults[..1]);
    for (fault, api, says) in faults {
        let out = Command::new("node")
            .current_dir(dir)
            .arg("tests/rdra_contract.ts")
            .env("FAULT", fault)
            .output()
            .expect("runs node");
        let all = text_slashed(&out);
        assert!(!out.status.success(), "{fault} passes: {all}");
        let line = (all.lines()).find(|l| l.starts_with(&format!("http: {api}: ")));
        assert!(line.is_some_and(|l| l.contains(says)), "{fault}: {all}");
    }
}

/// The project compiles under the strictest flags of its own.
fn typed(dir: &Path) {
    let out = Command::new("tsc")
        .current_dir(dir)
        .args(["-p", "."])
        .output()
        .expect("runs tsc");
    assert!(out.status.success(), "{}", text_slashed(&out));
}

#[test]
fn a_table_that_cannot_hold_the_check_is_refused() {
    let dir = project("refused", "");
    let says = |table: String, why: &str| {
        std::fs::write(dir.join("model/rdra.toml"), table).unwrap();
        let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
        assert!(!ok, "{all}");
        assert!(all.contains(why), "{all}");
    };
    says(
        TABLE.replace("dto = \"../src/dto.rs\"\n", ""),
        "names `http_test` without `dto`, `traces`, `probe` and `skeletons`",
    );
    for beside in [
        "../service/http.go",
        "../service/_http_test.go",
        "../tests/http_test.go",
    ] {
        says(
            GO_TABLE.replace("../service/http_test.go", beside),
            "[code.go] in model/rdra.toml: `http_test` names no `_test.go` file in the directory of `probe`",
        );
    }
    says(
        format!("{TABLE}service = \"ticket::other::Port\"\n"),
        "`http_test` needs the port of `skeletons`",
    );
    says(
        TABLE.replace("../tests/support/http.rs", ""),
        "`http_test` names no .rs file",
    );
    let model = std::fs::read_to_string(dir.join("model/ticket.rdra")).unwrap();
    let without: Vec<&str> = (model.lines())
        .filter(|l| {
            ![
                "api ",
                "maps_field(",
                "invokes(",
                "request(",
                "response(",
                "error_response(",
            ]
            .iter()
            .any(|p| l.starts_with(p))
        })
        .collect();
    std::fs::write(dir.join("model/ticket.rdra"), without.join("\n")).unwrap();
    says(
        TABLE.to_string(),
        "http_test: the model has no API with a method and a path",
    );
}
