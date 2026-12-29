//! `[code.rust] http_test` (docs/design/http-check.md): `check --code=run` sends the calls of the
//! traces through the handlers of a service written by hand (`fixtures/codegen/http/app.rs`),
//! and names the mistakes planted in them. Without cargo the tests are skipped, except under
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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/http")
}

/// The ticket service before `codegen --code`; `more` is appended to the table.
fn project(name: &str, more: &str) -> PathBuf {
    project_of("ticket", name, more)
}

fn project_of(model: &str, name: &str, more: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-http-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git", "src", "tests"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    write("Cargo.toml", CARGO);
    // The versions the workspace has fetched already.
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    std::fs::copy(lock, dir.join("Cargo.lock")).unwrap();
    write(
        "src/lib.rs",
        "pub mod domain;\npub mod dto;\npub mod service;\n",
    );
    write("model/rdra.toml", &format!("{TABLE}{more}"));
    std::fs::copy(
        fixtures().join(format!("{model}.rdra")),
        dir.join(format!("model/{model}.rdra")),
    )
    .unwrap();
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

#[test]
fn a_mistake_in_the_lines_of_a_request_fails_the_run() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project_of("basket", "lines", "");
    generate(&dir);
    let send = r#"    let body = request.body.unwrap_or_default();
    let (status, body) = ticket::app::answer(db, &body, request.caller.as_deref());
    HttpResponse { status, body }
"#;
    finish(&dir, "basket.rs", send);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  http: "), "{all}");
    assert!(!all.contains("so a handler that"), "{all}");
    let api = "PlaceOrderApi";
    finds_each(
        &dir,
        &[
            ("first_alone", api, "the store has no new OrderLine"),
            ("equal_lines_once", api, "the store has no new OrderLine"),
            ("first_qty", api, "and the model has"),
            ("first_product", api, "and the model runs the call"),
            ("first_text", api, "OrderLine.text is"),
            ("refused_line_dropped", api, "the model refuses the call"),
            ("missing_product_dropped", api, "404, NotFound"),
            ("further_swapped", api, "in the new OrderLine"),
        ],
    );
}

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
    assert!(
        all.contains(" refused and 6 without a caller, through 7 APIs"),
        "{all}"
    );
    assert!(!all.contains("so a handler that"), "{all}");

    // Each mistake, the API it is reported for, and what the report says.
    let faults = [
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
    finds_each(&dir, &faults);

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
    says(
        TABLE.replace("[code.rust]", "[code.ts]"),
        "[code.ts] in model/rdra.toml: `http_test` is for [code.rust] only",
    );
    says(
        format!("{TABLE}service = \"ticket::other::Port\"\n"),
        "`http_test` needs the port of `skeletons`",
    );
    says(
        TABLE.replace("../tests/support/http.rs", ""),
        "names as `http_test` no Rust file",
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
