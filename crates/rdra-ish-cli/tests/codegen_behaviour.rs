//! The code `codegen` prints behaves as the model says, run in each language: on
//! `tests/fixtures/codegen/order.rdra`, a driver per language converts rows to states and
//! back, refuses a row that breaks its state's refinement, dispatches the use cases by state
//! (`NotEnabled`, `Rejected`, the writes, the raised event), and runs the rule checks. Code
//! outside the generated module or package cannot build a state or change one of its fields
//! (#331): the compiler refuses it. In Go, a state the model gains breaks every state
//! visitor that lacks its method (#363, P7). A compiler or runtime missing from PATH skips its language, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`, which CI sets in the dev shell.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, tools, CODEGEN};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(lang: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-behaviour-{}", std::process::id()))
        .join(lang);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn generate(lang: &str, out: &Path) {
    generate_with(lang, out, &[]);
}

fn generate_with(lang: &str, out: &Path, extra: &[&str]) {
    generate_model("order.rdra", lang, out, extra);
}

fn generate_model(model: &str, lang: &str, out: &Path, extra: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang])
        .args(extra)
        .arg("-o")
        .arg(out)
        .arg(fixture().join(model))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn run(cmd: &mut Command, what: &str) -> String {
    let output = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        output.status.success(),
        "{what}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn rust_behaves() {
    let dir = scratch("rust");
    generate("rust", &dir.join("domain.rs"));
    std::fs::copy(fixture().join("driver.rs"), dir.join("driver.rs")).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    run(
        Command::new(rustc)
            .args(["--edition", "2021", "-D", "warnings", "-o"])
            .arg(dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX)))
            .arg(dir.join("driver.rs")),
        "rustc on the driver",
    );
    let driver = dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
    let out = run(&mut Command::new(driver), "the Rust driver");
    assert_eq!(out.trim(), "ok");
}

#[test]
fn typescript_behaves() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    // The driver runs the same on sealed state types, the default, and without the seal.
    for (name, extra) in [("ts", &[][..]), ("ts-open", &["--no-seal"][..])] {
        let dir = scratch(name);
        generate_with("ts", &dir.join("domain.ts"), extra);
        std::fs::copy(fixture().join("driver.ts"), dir.join("driver.ts")).unwrap();
        run(
            Command::new("tsc")
                .args([
                    "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
                ])
                .arg(dir.join("out"))
                .arg(dir.join("driver.ts")),
            &format!("tsc on the driver ({name})"),
        );
        let out = run(
            Command::new("node").arg(dir.join("out/driver.js")),
            &format!("the TypeScript driver ({name})"),
        );
        assert_eq!(out.trim(), "ok");
    }
}

/// A TypeScript state written as an object literal outside the module: what tsc says with
/// the default seal (decision 9 of docs/design/code-check.md), and that with `--no-seal`, or through a type
/// assertion, tsc accepts it.
const TS_FORGERY: &str = "const o: d.OrderPaid = { kind: \"Paid\", id: 1 as d.OrderId, paid_at: \"2026-01-01T00:00:00Z\" as d.DateTime, method: \"card\", qty: 9, note: \"\", customer_id: 1 as d.CustomerId };";
const TS_CAST: &str = "const o = { kind: \"Paid\" } as unknown as d.OrderPaid;";

#[test]
fn typescript_sealed_states_are_not_built_outside() {
    if !tool("tsc", CODEGEN) {
        return;
    }
    let forge = |extra: &[&str], body: &str| {
        let dir = scratch("ts-forge");
        generate_with("ts", &dir.join("domain.ts"), extra);
        std::fs::write(
            dir.join("forge.ts"),
            format!("import * as d from \"./domain\";\n{body}\nexport const forged = o;\n"),
        )
        .unwrap();
        Command::new("tsc")
            .args(["--strict", "--noEmit", "--target", "es2020"])
            .arg(dir.join("forge.ts"))
            .output()
            .expect("runs tsc")
    };
    let sealed = forge(&[], TS_FORGERY);
    let says = String::from_utf8_lossy(&sealed.stdout);
    assert!(!sealed.status.success(), "tsc builds a forged sealed state");
    assert!(
        says.contains("TS2741") && says.contains("[$sealed]"),
        "{says}"
    );
    let open = forge(&["--no-seal"], TS_FORGERY);
    assert!(
        open.status.success(),
        "an unsealed state is a plain object type: {}",
        String::from_utf8_lossy(&open.stdout)
    );
    let cast = forge(&[], TS_CAST);
    assert!(
        cast.status.success(),
        "a type assertion gets around the seal: {}",
        String::from_utf8_lossy(&cast.stdout)
    );
}

#[test]
fn go_behaves() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go");
    generate("go", &dir.join("domain.go"));
    std::fs::copy(fixture().join("driver_test.go"), dir.join("driver_test.go")).unwrap();
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    run(
        Command::new("go").args(["test", "./..."]).current_dir(&dir),
        "go test on the driver",
    );
}

/// Code outside the generated module that builds a state, writes a field of one, or makes a
/// scalar or an id without its parser, and what rustc says.
const RUST_FORGERIES: [(&str, &str); 4] = [
    (
        "let o = OrderPaid { id: OrderId::from(1), paid_at: \"2026-01-01T00:00:00Z\".parse().unwrap(), method: Method::Card, qty: 9, note: String::new(), customer_id: CustomerId::from(1) }; let _ = o;",
        "E0451",
    ),
    (
        "let mut o = Order::from_row(OrderRow { id: OrderId::from(1), status: OrderStatus::Pending, paid_at: None, method: Method::Card, qty: 1, note: String::new(), customer_id: CustomerId::from(1) }).unwrap(); if let Order::Pending(p) = &mut o { p.qty = 7; }",
        "E0616",
    ),
    ("let t = DateTime(String::from(\"t\")); let _ = t;", "E0423"),
    ("let id = OrderId(1); let _ = id;", "E0423"),
];

/// The same in Go, outside the generated package, and what the compiler says. A state type is
/// an interface whose one implementation is unexported, so not even its zero value is a state
/// (#363, P7): the zero value of the interface is nil, which every function refuses.
const GO_FORGERIES: [(&str, &str); 4] = [
    (
        "o := domain.OrderPaid{}; _ = o",
        "invalid composite literal type domain.OrderPaid",
    ),
    (
        "var o domain.OrderPaid; o.qty = 7; _ = o",
        "o.qty undefined",
    ),
    // `go vet` says `undefined: domain.orderPaidState` or `name orderPaidState not exported`.
    ("o := domain.orderPaidState{}; _ = o", "orderPaidState"),
    (
        "var o domain.Order = struct{ domain.OrderKind }{}; _ = o",
        "does not implement domain.Order",
    ),
];

#[test]
fn rust_states_are_not_built_outside() {
    let dir = scratch("rust-forge");
    generate("rust", &dir.join("domain.rs"));
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    for (body, code) in RUST_FORGERIES {
        std::fs::write(
            dir.join("forge.rs"),
            format!("#[path = \"domain.rs\"]\nmod domain;\nuse domain::*;\nfn main() {{\n    {body}\n}}\n"),
        )
        .unwrap();
        let output = Command::new(&rustc)
            .args(["--edition", "2021", "-o"])
            .arg(dir.join("forge"))
            .arg(dir.join("forge.rs"))
            .output()
            .expect("runs rustc");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "rustc builds {body}");
        assert!(err.contains(code), "{body}: {err}");
    }
}

/// A visitor outside the package, over the three states of `order.rdra`'s `Order`.
const GO_VISITOR: &str = r#"package domain_test

import (
	"errors"
	"testing"

	"example.com/domain"
)

type label struct{}

func (label) Pending(domain.OrderPending) string     { return "pending" }
func (label) Paid(domain.OrderPaid) string           { return "paid" }
func (label) Cancelled(domain.OrderCancelled) string { return "cancelled" }

func TestVisitor(t *testing.T) {
	row := domain.OrderRow{Id: 1, Status: domain.OrderStatusPending, Method: domain.MethodCard, Qty: 1, Note: "n", CustomerId: 7}
	order, err := domain.OrderFromRow(row)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := domain.MatchOrder[string](order, label{}); err != nil || got != "pending" {
		t.Fatalf("MatchOrder: %q %v", got, err)
	}
	if _, err := domain.MatchOrder[string](nil, label{}); !errors.Is(err, domain.ErrInvalidArgument) {
		t.Fatalf("MatchOrder refuses a nil state: %v", err)
	}
}
"#;

/// P7 of docs/design/code-check.md: Go's type switch says nothing of a state it misses, so the
/// Go output has a visitor per state type. A visitor over the states of `order.rdra` runs; once
/// the model gains a state, the same visitor no longer compiles, and the compiler names the
/// method it lacks.
#[test]
fn go_visitor_fails_to_compile_on_a_new_state() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-visitor");
    generate("go", &dir.join("domain.go"));
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    std::fs::write(dir.join("visitor_test.go"), GO_VISITOR).unwrap();
    run(
        Command::new("go").args(["test", "./..."]).current_dir(&dir),
        "go test on the visitor",
    );

    let model = std::fs::read_to_string(fixture().join("order.rdra")).unwrap();
    let grown = model.replace(
        "Enum(pending, paid, cancelled)",
        "Enum(pending, paid, cancelled, refunded)",
    );
    assert_ne!(grown, model, "the fixture's status column moved");
    std::fs::write(dir.join("order.rdra"), grown).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "go", "-o"])
        .arg(dir.join("domain.go"))
        .arg(dir.join("order.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new("go")
        .args(["vet", "./..."])
        .current_dir(&dir)
        .output()
        .expect("runs go");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "the visitor compiles with a state missing"
    );
    assert!(
        err.contains("does not implement domain.OrderVisitor[string] (missing method Refunded)"),
        "{err}"
    );
}

#[test]
fn go_states_are_not_built_outside() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-forge");
    generate("go", &dir.join("domain.go"));
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    for (body, says) in GO_FORGERIES {
        std::fs::write(
            dir.join("forge_test.go"),
            format!("package domain_test\n\nimport (\n\t\"testing\"\n\n\t\"example.com/domain\"\n)\n\nfunc TestForge(t *testing.T) {{\n\t{body}\n}}\n"),
        )
        .unwrap();
        let output = Command::new("go")
            .args(["vet", "./..."])
            .current_dir(&dir)
            .output()
            .expect("runs go");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "go builds {body}");
        assert!(err.contains(says), "{body}: {err}");
    }
}

/// Code that calls a use case of oidc-auth, and what rustc says (#337): `DenyDevice` is
/// performed by EndUser only, so its prepare takes a `DenyDeviceCaller`, which only an
/// `EndUserCapability` makes.
const RUST_CAPABILITY_CALLS: [(&str, Option<&str>); 3] = [
    (
        "fn f<S: DenyDeviceUseCase>(s: &mut S, d: DeviceAuthorizationId) { let _ = s.prepare_deny_device(DenyDeviceCaller::from(EndUserCapability::issue()), d); }",
        None,
    ),
    (
        "fn f<S: DenyDeviceUseCase>(s: &mut S, d: DeviceAuthorizationId) { let _ = s.prepare_deny_device(d); }",
        Some("E0061"),
    ),
    (
        "fn f<S: DenyDeviceUseCase>(s: &mut S, d: DeviceAuthorizationId) { let _ = s.prepare_deny_device(DenyDeviceCaller::RelyingParty(RelyingPartyCapability::issue()), d); }",
        Some("E0599"),
    ),
];

#[test]
fn rust_a_use_case_takes_the_capability_of_an_actor_that_performs_it() {
    let dir = scratch("rust-capability");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(fixture().join("../../../../.."))
        .args(["codegen", "samples/oidc-auth", "--lang", "rust", "-o"])
        .arg(dir.join("domain.rs"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    for (body, code) in RUST_CAPABILITY_CALLS {
        std::fs::write(
            dir.join("call.rs"),
            format!("#[path = \"domain.rs\"]\n#[allow(dead_code)]\nmod domain;\nuse domain::*;\n#[allow(dead_code)]\n{body}\nfn main() {{}}\n"),
        )
        .unwrap();
        let output = Command::new(&rustc)
            .args(["--edition", "2021", "-o"])
            .arg(dir.join("call"))
            .arg(dir.join("call.rs"))
            .output()
            .expect("runs rustc");
        let err = String::from_utf8_lossy(&output.stderr);
        match code {
            None => assert!(output.status.success(), "{body}: {err}"),
            Some(code) => {
                assert!(!output.status.success(), "rustc builds {body}");
                assert!(err.contains(code), "{body}: {err}");
            }
        }
    }
}

/// Code that calls a use case of oidc-auth in TypeScript, and what tsc says (#337): `DenyDevice`
/// is performed by EndUser only, so its prepare takes a `DenyDeviceCaller`, which only
/// `EndUserCapability.issue()` makes. An object literal cannot stand in for the capability; a
/// type assertion can, as with the state brand.
const TS_CAPABILITY_CALLS: [(&str, Option<&str>); 5] = [
    (
        "void s.prepareDenyDevice(d.EndUserCapability.issue(), { deviceAuthorization: id });",
        None,
    ),
    ("void s.prepareDenyDevice({ deviceAuthorization: id });", Some("TS2554")),
    (
        "void s.prepareDenyDevice(d.RelyingPartyCapability.issue(), { deviceAuthorization: id });",
        Some("TS2345"),
    ),
    (
        "void s.prepareDenyDevice({ kind: \"EndUser\" }, { deviceAuthorization: id });",
        Some("TS2741"),
    ),
    (
        "void s.prepareDenyDevice({ kind: \"EndUser\" } as unknown as d.EndUserCapability, { deviceAuthorization: id });",
        None,
    ),
];

#[test]
fn typescript_a_use_case_takes_the_capability_of_an_actor_that_performs_it() {
    if !tool("tsc", CODEGEN) {
        return;
    }
    let dir = scratch("ts-capability");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(fixture().join("../../../../.."))
        .args(["codegen", "samples/oidc-auth", "--lang", "ts", "-o"])
        .arg(dir.join("domain.ts"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (call, code) in TS_CAPABILITY_CALLS {
        std::fs::write(
            dir.join("call.ts"),
            format!("import * as d from \"./domain\";\nexport function f(s: d.DenyDeviceUseCase, id: d.DeviceAuthorizationId): void {{\n  {call}\n}}\n"),
        )
        .unwrap();
        let output = Command::new("tsc")
            .args([
                "--strict", "--noEmit", "--pretty", "false", "--target", "es2022",
            ])
            .arg(dir.join("call.ts"))
            .output()
            .expect("runs tsc");
        let said = String::from_utf8_lossy(&output.stdout);
        match code {
            None => assert!(output.status.success(), "{call}: {said}"),
            Some(code) => {
                assert!(!output.status.success(), "tsc builds {call}");
                assert!(said.contains(code), "{call}: {said}");
            }
        }
    }
}

/// Code outside the package that calls a use case of oidc-auth, and what `go vet` says
/// (#337): `DenyDevice` is performed by EndUser only, so its prepare takes a
/// `DenyDeviceCaller`, which only `EndUserCapability` implements.
const GO_CAPABILITY_CALLS: [(&str, Option<&str>); 3] = [
    (
        "_, _ = s.PrepareDenyDevice(context.Background(), domain.IssueEndUserCapability(), d)",
        None,
    ),
    (
        "_, _ = s.PrepareDenyDevice(context.Background(), d)",
        Some("not enough arguments in call to s.PrepareDenyDevice"),
    ),
    (
        "_, _ = s.PrepareDenyDevice(context.Background(), domain.IssueRelyingPartyCapability(), d)",
        Some("domain.RelyingPartyCapability does not implement domain.DenyDeviceCaller (missing method isDenyDeviceCaller)"),
    ),
];

/// What Go cannot refuse at compile time, refused by `CallerValid`: the zero value of a
/// capability, and a nil caller.
const GO_CAPABILITY_VALID: &str = "\tif !domain.CallerValid(domain.IssueEndUserCapability()) {\n\t\tt.Fatal(\"an issued capability is valid\")\n\t}\n\tif domain.CallerValid(domain.EndUserCapability{}) {\n\t\tt.Fatal(\"the zero value is no capability\")\n\t}\n\tvar none domain.DenyDeviceCaller\n\tif domain.CallerValid(none) {\n\t\tt.Fatal(\"a nil caller is no capability\")\n\t}";

#[test]
fn go_a_use_case_takes_the_capability_of_an_actor_that_performs_it() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-capability");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(fixture().join("../../../../.."))
        .args(["codegen", "samples/oidc-auth", "--lang", "go", "-o"])
        .arg(dir.join("domain.go"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    let call = |decl: &str, body: &str| {
        std::fs::write(
            dir.join("call_test.go"),
            format!("package domain_test\n\nimport (\n\t\"context\"\n\t\"testing\"\n\n\t\"example.com/domain\"\n)\n\nvar _ context.Context\n\n{decl}\n\nfunc TestCall(t *testing.T) {{\n{body}\n}}\n"),
        )
        .unwrap();
    };
    for (body, says) in GO_CAPABILITY_CALLS {
        call(
            &format!("func call(s domain.DenyDeviceUseCase, d domain.DeviceAuthorizationId) {{\n\t{body}\n}}\n\nvar _ = call"),
            "",
        );
        let output = Command::new("go")
            .args(["vet", "./..."])
            .current_dir(&dir)
            .output()
            .expect("runs go");
        let err = String::from_utf8_lossy(&output.stderr);
        match says {
            None => assert!(output.status.success(), "{body}: {err}"),
            Some(says) => {
                assert!(!output.status.success(), "go builds {body}");
                assert!(err.contains(says), "{body}: {err}");
            }
        }
    }
    call("", GO_CAPABILITY_VALID);
    let output = Command::new("go")
        .args(["test", "-count=1", "-run", "^TestCall$", "./..."])
        .current_dir(&dir)
        .output()
        .expect("runs go");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const GO_PURITY_MODEL: &str = r#"
variation Method "Method" {
  card "Card"
  bank "Bank"
}

entity Customer "Customer" {
  id: Int @pk
  memo: String @null
}

entity Order "Order" {
  id: Int @pk
  customer_id: Int
  status: Enum(pending, paid)
  method: Method
  note: String @null
  memo: String @null
}

relate(Customer, Order, 1:N).key(customer_id)

usecase CreateCustomer "CreateCustomer"
creates(CreateCustomer, Customer)
chooses(CreateCustomer, Customer.memo)

usecase PlaceOrder "PlaceOrder"
creates(PlaceOrder, Order)
sets(PlaceOrder, Order.status == pending)
sets(PlaceOrder, Order.memo == Customer.memo)
chooses(PlaceOrder, Order.method)
chooses(PlaceOrder, Order.note)

usecase PayOrder "PayOrder"
transitions(PayOrder, Order.status, pending -> paid)
"#;

const GO_PURITY_TEST: &str = r#"package domain_test

import (
	"errors"
	"testing"

	"example.com/domain"
)

func TestTransitionCopiesNullablePointers(t *testing.T) {
	memo := "customer-memo"
	custRes, err := domain.CreateCustomer(1, &memo)
	if err != nil {
		t.Fatalf("CreateCustomer: %v", err)
	}
	memo = "mutated-input"
	if custRes.Customer.Memo == nil || *custRes.Customer.Memo != "customer-memo" {
		t.Fatalf("CreateCustomer aliased memo pointer: %v", custRes.Customer.Memo)
	}

	note := "order-note"
	orderRes, err := domain.PlaceOrder(custRes.Customer, 10, domain.MethodCard, &note)
	if err != nil {
		t.Fatalf("PlaceOrder: %v", err)
	}
	note = "mutated-note"
	*custRes.Customer.Memo = "mutated-customer-memo"

	if got := orderRes.Order.Note(); got == nil || *got != "order-note" {
		t.Fatalf("PlaceOrder aliased note input pointer into sealed state: %v", got)
	}
	if got := orderRes.Order.Memo(); got == nil || *got != "customer-memo" {
		t.Fatalf("PlaceOrder aliased flat record pointer into sealed state: %v", got)
	}

	paidRes, err := domain.PayOrder(orderRes.Order)
	if err != nil {
		t.Fatalf("PayOrder: %v", err)
	}
	if got := paidRes.Order.Note(); got == nil || *got != "order-note" {
		t.Fatalf("PayOrder lost note: %v", got)
	}
	if got := paidRes.Order.Memo(); got == nil || *got != "customer-memo" {
		t.Fatalf("PayOrder lost memo: %v", got)
	}
}

func TestEnumValidIgnoresValuesSliceMutation(t *testing.T) {
	origMethod := append([]domain.Method(nil), domain.MethodValues...)
	origStatus := append([]domain.OrderStatus(nil), domain.OrderStatusValues...)
	defer func() {
		domain.MethodValues = origMethod
		domain.OrderStatusValues = origStatus
	}()

	domain.MethodValues[0] = domain.Method("tampered")
	domain.OrderStatusValues = nil

	if !domain.MethodCard.Valid() || domain.Method("tampered").Valid() {
		t.Fatalf("Method.Valid depended on mutated MethodValues")
	}
	if _, err := domain.ParseMethod("card"); err != nil {
		t.Fatalf("ParseMethod failed after MethodValues mutation: %v", err)
	}
	if !domain.OrderStatusPending.Valid() || domain.OrderStatus("bogus").Valid() {
		t.Fatalf("OrderStatus.Valid depended on mutated OrderStatusValues")
	}

	cust := domain.Customer{Id: 1}
	if _, err := domain.PlaceOrder(cust, 11, domain.MethodCard, nil); err != nil {
		t.Fatalf("PlaceOrder rejected valid MethodCard after MethodValues mutation: %v", err)
	}
	if _, err := domain.PlaceOrder(cust, 12, domain.Method("tampered"), nil); !errors.Is(err, domain.ErrInvalidArgument) {
		t.Fatalf("PlaceOrder accepted tampered Method after MethodValues mutation: %v", err)
	}
}
"#;

#[test]
fn go_transitions_copy_nullable_pointers_and_enum_valid_is_pure() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-purity");
    std::fs::write(dir.join("purity.rdra"), GO_PURITY_MODEL).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "go", "-o"])
        .arg(dir.join("domain.go"))
        .arg(dir.join("purity.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    if tool("gofmt", CODEGEN) {
        let fmt = run(
            Command::new("gofmt").arg("-l").arg(dir.join("domain.go")),
            "gofmt on generated Go",
        );
        assert!(fmt.trim().is_empty(), "gofmt differed:\n{fmt}");
    }
    std::fs::write(dir.join("go.mod"), "module example.com/domain\n\ngo 1.21\n").unwrap();
    std::fs::write(dir.join("purity_test.go"), GO_PURITY_TEST).unwrap();
    run(
        Command::new("go").args(["vet", "./..."]).current_dir(&dir),
        "go vet on purity test",
    );
    run(
        Command::new("go")
            .args(["test", "-v", "-count=1", "./..."])
            .current_dir(&dir),
        "go test on purity test",
    );
}

#[test]
fn rust_amount_guards_and_updates_do_not_overflow_panic() {
    let dir = scratch("rust-overflow");
    let model = r#"
entity Product "Product" {
  id: Int @pk
  stock: Int @default(0)
}
entity Line "Line" {
  id: Int @pk
  qty: Int
}
entity Delivery "Delivery" {
  id: Int @pk
  qty: Int
}
relate(Line, Product, N:1)
relate(Delivery, Product, N:1)
usecase Place "Place"
usecase Receive "Receive"
usecase SendBack "Send back"
creates(Place, Line)
chooses(Place, Line.qty)
updates(Place, Product)
sets(Place, Product.stock == Product.stock - Line.qty)
creates(Receive, Delivery)
chooses(Receive, Delivery.qty)
updates(Receive, Product)
sets(Receive, Product.stock == Product.stock + Delivery.qty)
deletes(SendBack, Delivery)
updates(SendBack, Product)
sets(SendBack, Product.stock == Product.stock - Delivery.qty)
"#;
    let model_path = dir.join("shop.rdra");
    std::fs::write(&model_path, model).unwrap();
    let out_rs = dir.join("domain.rs");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", "rust", "-o"])
        .arg(&out_rs)
        .arg(&model_path)
        .output()
        .expect("runs rdra-ish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let driver = r#"
#[allow(dead_code)]
mod domain;
use domain::*;

fn main() {
    let pid = ProductId::from(1);
    let lid = LineId::from(1);
    let did = DeliveryId::from(1);

    let product = Product { id: pid, stock: 5 };
    let res = place(product, lid, 3).expect("5 - 3 fits");
    assert_eq!(res.product.stock, 2);

    // Extreme values that would panic under unchecked debug arithmetic (or wrap in release)
    // must return Err(Rejected) cleanly.
    let neg_product = Product {
        id: pid,
        stock: i64::MIN,
    };
    assert!(matches!(
        place(neg_product, lid, 1),
        Err(PlaceError::Rejected(_))
    ));

    let max_product = Product {
        id: pid,
        stock: i64::MAX,
    };
    assert!(matches!(
        receive(max_product, did, 1),
        Err(ReceiveError::Rejected(_))
    ));

    let one_product = Product { id: pid, stock: 1 };
    assert!(matches!(
        receive(one_product, did, i64::MIN),
        Err(ReceiveError::Rejected(_))
    ));

    let min_delivery = Delivery {
        id: did,
        product_id: pid,
        qty: i64::MIN,
    };
    let one_product_again = Product { id: pid, stock: 1 };
    assert!(matches!(
        send_back(min_delivery, one_product_again),
        Err(SendBackError::Rejected(_))
    ));

    let neg_product_again = Product {
        id: pid,
        stock: i64::MIN,
    };
    let pos_delivery = Delivery {
        id: did,
        product_id: pid,
        qty: 1,
    };
    assert!(matches!(
        send_back(pos_delivery, neg_product_again),
        Err(SendBackError::Rejected(_))
    ));

    println!("ok");
}
"#;
    let driver_path = dir.join("driver.rs");
    std::fs::write(&driver_path, driver).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let bin = dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
    run(
        Command::new(rustc)
            .args(["--edition", "2021", "-D", "warnings", "-o"])
            .arg(&bin)
            .arg(&driver_path),
        "rustc on overflow driver",
    );
    let out = run(&mut Command::new(&bin), "rust overflow driver");
    assert_eq!(out.trim(), "ok");
}

/// What `Place` of `state_conditions.rdra` is refused with, by the states of its two parents:
/// the labels of the conditions those states break.
const UNMET: &str = "closed unverified: The shop is open, The customer is verified
closed active: The shop is open
open unverified: The customer is verified
";

#[test]
fn rust_not_enabled_names_the_conditions_the_states_break() {
    let dir = scratch("rust-unmet");
    generate_model("state_conditions.rdra", "rust", &dir.join("domain.rs"), &[]);
    let main = r#"#![allow(dead_code)]
mod domain;
use domain::*;
fn main() {
    for (shop, customer) in [("closed", "unverified"), ("closed", "active"), ("open", "unverified")] {
        let s = Shop::from_row(ShopRow { id: 1.into(), status: shop.parse().unwrap() }).unwrap();
        let c = Customer::from_row(CustomerRow { id: 1.into(), status: customer.parse().unwrap() }).unwrap();
        let Err(PlaceError::NotEnabled(e)) = run_place(s, c, 1.into()) else { panic!("ran") };
        let labels: Vec<&str> = e.conditions.iter().map(|c| c.label).collect();
        assert!(labels.iter().all(|l| e.to_string().contains(l)), "{e}");
        println!("{shop} {customer}: {}", labels.join(", "));
    }
}
"#;
    std::fs::write(dir.join("main.rs"), main).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    run(
        Command::new(rustc)
            .args(["--edition", "2021", "-D", "warnings", "-o"])
            .arg(&exe)
            .arg(dir.join("main.rs")),
        "rustc",
    );
    assert_eq!(run(&mut Command::new(exe), "the program"), UNMET);
}

#[test]
fn typescript_not_enabled_names_the_conditions_the_states_break() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts-unmet");
    generate_model("state_conditions.rdra", "ts", &dir.join("domain.ts"), &[]);
    let main = r#"import * as d from "./domain";
declare const console: { log: (line: string) => void };
const ok = <T>(r: d.Result<T, unknown>): T => {
  if (!r.ok) throw new Error("a row is refused");
  return r.value;
};
for (const [shop, customer] of [["closed", "unverified"], ["closed", "active"], ["open", "unverified"]] as const) {
  const parentShop = ok(d.Shop.fromRow({ id: ok(d.ShopId.parse(1)), status: shop }));
  const parentCustomer = ok(d.Customer.fromRow({ id: ok(d.CustomerId.parse(1)), status: customer }));
  const r = d.runPlace({ parentShop, parentCustomer, saleId: ok(d.SaleId.parse(1)) });
  if (r.ok || r.error.kind !== "NotEnabled") throw new Error("not refused");
  console.log(`${shop} ${customer}: ${(r.error.conditions ?? []).map((c) => c.label).join(", ")}`);
}
"#;
    std::fs::write(dir.join("main.ts"), main).unwrap();
    run(
        Command::new("tsc")
            .args([
                "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
            ])
            .arg(dir.join("out"))
            .arg(dir.join("main.ts")),
        "tsc",
    );
    let out = run(Command::new("node").arg(dir.join("out/main.js")), "node");
    assert_eq!(out, UNMET);
}

#[test]
fn go_not_enabled_names_the_conditions_the_states_break() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-unmet");
    generate_model(
        "state_conditions.rdra",
        "go",
        &dir.join("domain/domain.go"),
        &[],
    );
    std::fs::write(dir.join("go.mod"), "module unmet\n\ngo 1.21\n").unwrap();
    let main = r#"package main

import (
	"errors"
	"fmt"
	"strings"

	"unmet/domain"
)

func main() {
	for _, states := range [][2]string{{"closed", "unverified"}, {"closed", "active"}, {"open", "unverified"}} {
		shop, err := domain.ShopFromRow(domain.ShopRow{Id: 1, Status: domain.ShopStatus(states[0])})
		if err != nil {
			panic(err)
		}
		customer, err := domain.CustomerFromRow(domain.CustomerRow{Id: 1, Status: domain.CustomerStatus(states[1])})
		if err != nil {
			panic(err)
		}
		_, err = domain.RunPlace(shop, customer, 1)
		var refused *domain.NotEnabled
		if !errors.As(err, &refused) {
			panic("not refused")
		}
		var labels []string
		for _, c := range refused.Conditions {
			labels = append(labels, c.Label)
			if !strings.Contains(err.Error(), c.Label) {
				panic(err)
			}
		}
		fmt.Printf("%s %s: %s\n", states[0], states[1], strings.Join(labels, ", "))
	}
}
"#;
    std::fs::write(dir.join("main.go"), main).unwrap();
    let out = run(
        Command::new("go").args(["run", "."]).current_dir(&dir),
        "go run",
    );
    assert_eq!(out, UNMET);
}
