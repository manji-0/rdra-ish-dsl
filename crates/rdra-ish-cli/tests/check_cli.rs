//! What `check` prints for a violated rule: one verdict, its rule site, and a shortest
//! counterexample in model terms.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/root.rs"]
mod root;
use root::repo;

#[test]
fn check_prints_one_verdict_with_its_counterexample() {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .args([
            "check",
            "samples/formal-verification/cross_order_payment_split.rdra",
        ])
        .output()
        .expect("rdra-ish runs");
    assert_eq!(output.status.code(), Some(1));
    let stderr = common::relative_to(&String::from_utf8_lossy(&output.stderr), &repo());
    let file = "skills/rdra-ish-verify/samples/cross_order_payment_split.rdra";
    let expected = format!(
        "\
bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded
error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: multi-entity forbidden state is reachable across [Order, Payment]: Order.status=cancelled AND Payment.status=captured witnessed by Order(status=cancelled); Payment(status=captured)
  rule: {file}:44:1
  counterexample (3 steps):
    1. Place [Order#1, Payment#1]                            {file}:17:1
         + Order#1 (status=pending)
         + Payment#1 (status=pending, owner Order=Order#1)
    2. Pay_1, transaction 1 of Pay [Payment#1]               {file}:18:1
         Payment#1.status: pending -> captured               {file}:39:1
    3. Cancel [Order#1]                                      {file}:19:1
         Order#1.status: pending -> cancelled                {file}:38:1
"
    );
    assert_eq!(stderr, expected);
    let verdicts = stderr.lines().filter(|l| l.starts_with("error[")).count();
    assert_eq!(verdicts, 1, "a multi-entity rule prints once: {stderr}");
}

const BOUNDS: &str = "bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded";

/// Runs `args`; a `verify` runs with `--no-prove`, since no test here is about the proof.
fn run(args: &[&str]) -> std::process::Output {
    let (command, rest) = args.split_first().expect("a command");
    let no_prove: &[&str] = match *command {
        "verify" => &["--no-prove"],
        _ => &[],
    };
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .arg(command)
        .args(no_prove)
        .args(rest)
        .output()
        .expect("rdra-ish runs")
}

/// `--deny-deprecated` fails only on a deprecated form, so a model with none still passes.
#[test]
fn deny_deprecated_leaves_a_model_without_deprecated_forms_passing() {
    let check = run(&[
        "check",
        "--deny-deprecated",
        "samples/formal-verification/check_met.rdra",
    ]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

/// `check` and `states` state the bounds on stderr, and a clean `check` repeats them in its
/// `OK:` line.
#[test]
fn check_and_states_print_the_bounds_line() {
    let sample = "samples/formal-verification/check_met.rdra";
    let check = run(&["check", sample]);
    assert!(check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert_eq!(
        stderr.lines().find(|l| l.starts_with("bounds:")),
        Some(BOUNDS)
    );
    assert_eq!(
        String::from_utf8_lossy(&check.stdout),
        "OK: no errors within 1 instance per entity, Int 0..5\n"
    );

    let states = run(&["states", sample]);
    let stderr = String::from_utf8_lossy(&states.stderr);
    assert_eq!(
        stderr.lines().find(|l| l.starts_with("bounds:")),
        Some(BOUNDS)
    );
}

/// A use case that creates an entity only through the API it invokes: the slot it needs is
/// named with that API, in the message and in the `needs:` row.
#[test]
fn check_names_the_api_through_which_a_use_case_needs_a_free_slot() {
    let dir = std::env::temp_dir().join(format!("rdra-slot-via-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("slot_via_api.rdra");
    std::fs::write(
        &file,
        r#"entity Order "注文" { id: Int @pk  status: Enum(pending, awaiting_retry, paid) @default(pending) }
entity Payment "決済" { id: Int @pk  status: Enum(failed, captured) @default(failed) }
relate(Payment, Order, N:1)
usecase Place "注文確定"
usecase Pay "支払い"
usecase Fail "決済失敗"
usecase RetryPayment "再決済"
api PaymentApi "決済API"
creates(Place, Order)
updates(Pay, Order)
updates(Fail, Order)
creates(Fail, Payment)
invokes(RetryPayment, PaymentApi)
updates(PaymentApi, Order)
creates(PaymentApi, Payment)
transitions(Pay, Order.status, pending -> paid)
transitions(Fail, Order.status, pending -> awaiting_retry)
condition Unsettled "未決済"
holds(Unsettled, Payment.status == failed)
applies_to(Unsettled, RetryPayment)
transitions(RetryPayment, Order.status, awaiting_retry -> paid)
"#,
    )
    .unwrap();
    let output = run(&["check", file.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("RetryPayment needs a free Payment slot within the instance bound; RetryPayment creates Payment via api 'PaymentApi'"),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "needs: a free Payment slot within the instance bound (created via api 'PaymentApi')"
        ),
        "{stderr}"
    );
}

/// A never-run action names its transaction group and lists only the guards that hold in no
/// reachable state, each at its site: Pay's settlement condition, which both of its groups
/// carry, reads a state only Refund enters, and Refund leaves `paid`, which only Pay_2 enters.
#[test]
fn check_lists_only_the_guards_that_never_hold() {
    let dir = std::env::temp_dir().join(format!("rdra-never-runs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    let file = dir.join("never_runs.rdra");
    std::fs::write(
        &file,
        r#"entity Order "注文" { id: Int @pk  status: Enum(pending, paid, refunded) @default(pending) }
entity Payment "決済" { id: Int @pk  status: Enum(pending, captured) @default(pending) }
relate(Payment, Order, N:1)
usecase Place "注文確定"
usecase Pay "決済確定"
usecase Refund "返金"
api CapturePaymentApi "Capture"
api PayOrderApi "Pay order"
creates(Place, Order)
creates(Place, Payment)
invokes(Pay, CapturePaymentApi)
updates(CapturePaymentApi, Payment)
invokes(Pay, PayOrderApi)
updates(PayOrderApi, Order)
updates(Refund, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Pay, Payment.status, pending -> captured)
transitions(Refund, Order.status, paid -> refunded)
condition Settled "精算済み"
holds(Settled, Order.status == refunded)
applies_to(Settled, Pay)
"#,
    )
    .unwrap();
    let output = run(&["check", file.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let blocks: Vec<&str> = stderr
        .split("\nwarning[")
        .skip(1)
        .map(|b| {
            b.split_once("]: ")
                .unwrap()
                .1
                .split("\nerror[")
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(blocks.len(), 3, "{stderr}");
    let squash = |b: &str| {
        let squashed = b
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n");
        common::relative_to(&squashed, &dir)
    };
    // The condition is the precondition of the run, on its first step; the second step
    // waits for a run the first step started.
    assert_eq!(
        squash(blocks[0]),
        "\
transaction 1 of Pay (Pay_1) can never run: in no reachable state do its guards hold
declared: transaction 1 of Pay (Pay_1) never_runs.rdra:5:1
guard: condition Settled never_runs.rdra:20:1"
    );
    assert_eq!(
        squash(blocks[1]),
        "\
transaction 2 of Pay (Pay_2) can never run: in no reachable state do its guards hold
declared: transaction 2 of Pay (Pay_2) never_runs.rdra:5:1
guard: step 1 of Pay ran on the bound rows and step 2 has not never_runs.rdra:5:1"
    );
    assert_eq!(
        squash(blocks[2]),
        "\
use case Refund can never run: in no reachable state do its guards hold
declared: use case Refund never_runs.rdra:6:1
guard: Order.status is paid (transitions of Refund) never_runs.rdra:18:1"
    );
    let warnings = stderr
        .lines()
        .filter(|l| l.starts_with("warning[Runs_"))
        .count();
    assert_eq!(warnings, 3, "each action warns once: {stderr}");
}

/// A use case that creates a child under an `.optional()` key and guards on the parent it
/// only reads through a quantifier creates the child unlinked, so the guard never holds. The
/// warning says so and what to write instead; the same model with the parent written, the
/// key mandatory, or the parent read by a `holds` comparison (which links the child to it)
/// runs.
#[test]
fn check_says_why_a_child_created_unlinked_cannot_read_its_parent() {
    let dir = std::env::temp_dir().join(format!("rdra-unlinked-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let model = |relate: &str, extra: &str| {
        let file = dir.join("unlinked.rdra");
        std::fs::write(
            &file,
            format!(
                r#"usecase Issue "Issue"
usecase Renew "Renew"
entity Permit "許可" {{ id: Int @pk  status: Enum(valid, expired) @default(valid) }}
entity App "申請" {{ id: Int @pk  kind: Enum(renewal) @default(renewal) }}
{relate}
creates(Issue, Permit)
creates(Renew, App)
reads(Renew, Permit)
condition PermitValid "有効な許可"
{extra}
applies_to(PermitValid, Renew)

"#
            ),
        )
        .unwrap();
        String::from_utf8_lossy(&run(&["check", file.to_str().unwrap()]).stderr).into_owned()
    };
    let quantified = "holds(PermitValid, App.kind == renewal).has(Permit.status == valid)";
    let stderr = model("relate(App, Permit, N:1).optional()", quantified);
    assert!(stderr.contains("warning[Runs_Renew]"), "{stderr}");
    assert!(
        stderr.contains(
            "note: it creates App without writing Permit, so the App is unlinked and no Permit is its parent for a guard to read; compare a Permit column in a `holds` guard on the use case so the App links to the Permit it reads, write Permit in the use case (`updates`), or drop `.optional()` from the `relate`"
        ),
        "{stderr}"
    );
    let written = model(
        "relate(App, Permit, N:1).optional()",
        &format!("{quantified}\nupdates(Renew, Permit)"),
    );
    assert!(!written.contains("Runs_"), "{written}");
    let mandatory = model("relate(App, Permit, N:1)", quantified);
    assert!(!mandatory.contains("Runs_"), "{mandatory}");
    let compared = model(
        "relate(App, Permit, N:1).optional()",
        "holds(PermitValid, Permit.status == valid)",
    );
    assert!(!compared.contains("Runs_"), "{compared}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A state of a state model that no use case reaches is one error, with the arm that would
/// enter it; the Order that would leave shipped through it never does, a deadlock; the use
/// case that would enter it never runs, a warning with its declaration; `states` reports all
/// three on the entity's view, and each reachable pattern carries the path that reaches it.
#[test]
fn check_reports_a_state_no_use_case_reaches() {
    let sample = "samples/formal-verification/unwitnessed_state.rdra";
    let output = run(&["check", sample]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = common::relative_to(&String::from_utf8_lossy(&output.stderr), &repo());
    let file = "skills/rdra-ish-verify/samples/unwitnessed_state.rdra";
    assert_eq!(
        stderr,
        format!(
            "\
{BOUNDS}
error[Witness_Order_status_refunded]: state Order.status = refunded has no reachability witness: no sequence of use cases from the start reaches it
  state model: Order.status, entered by Refund (shipped -> refunded)   {file}:31:1
error[Deadlock_Order_status_shipped]: deadlock: Order#1 stays at status = shipped forever, and shipped is not an end state
  leaves shipped: Refund (shipped -> refunded)   {file}:31:1
    guard: condition RefundWindow                {file}:36:1
  reached by (3 steps):
    1. Place [Order#1]                                 {file}:13:1
         + Order#1 (status=pending, shipped_at=null)
    2. Pay [Order#1]                                   {file}:14:1
         Order#1.status: pending -> paid               {file}:29:1
    3. Ship [Order#1]                                  {file}:15:1
         Order#1.status: paid -> shipped               {file}:30:1
         Order#1.shipped_at: null -> present           {file}:33:1
warning[Runs_Refund]: use case Refund can never run: each of its guards holds in some reachable state, but never all of them in one
  declared: use case Refund   {file}:16:1
"
        )
    );

    let states = run(&["states", sample, "--format", "json"]);
    assert_eq!(states.status.code(), Some(1));
    let json: serde_json::Value =
        serde_json::from_slice(&states.stdout).expect("states prints JSON");
    let order = &json[0];
    assert!(order["diagnostics"][0]
        .as_str()
        .unwrap()
        .contains("Order.status = refunded has no reachability witness"));
    assert_eq!(
        order["diagnostics"][1],
        "[error][Deadlock_Order_status_shipped] deadlock: Order#1 stays at status = shipped forever, and shipped is not an end state"
    );
    assert_eq!(
        order["diagnostics"][2],
        "[warn][Runs_Refund] Refund can never run: each of its guards holds in some reachable state, but never all of them in one"
    );
    let shipped = order["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["values"]["status"] == "shipped")
        .expect("shipped is reachable");
    let actions: Vec<&str> = shipped["witness"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["Place", "Pay", "Ship"]);
}

/// An Order whose only way out of paid never opens is one deadlock error: the way out with
/// the guard that never holds while it is stuck, and a shortest path into it.
#[test]
fn check_reports_an_instance_that_never_leaves_its_state() {
    let sample = "samples/formal-verification/deadlock.rdra";
    let output = run(&["check", sample]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = common::relative_to(&String::from_utf8_lossy(&output.stderr), &repo());
    let file = "skills/rdra-ish-verify/samples/deadlock.rdra";
    assert_eq!(
        stderr,
        format!(
            "\
{BOUNDS}
error[Deadlock_Order_status_paid]: deadlock: Order#1 stays at status = paid forever, and paid is not an end state
  leaves paid: Ship (paid -> shipped)   {file}:29:1
    guard: condition Packed             {file}:33:1
  reached by (2 steps):
    1. Place [Order#1]                     {file}:12:1
         + Order#1 (status=pending)
    2. Pay [Order#1]                       {file}:13:1
         Order#1.status: pending -> paid   {file}:28:1
warning[Runs_Ship]: use case Ship can never run: each of its guards holds in some reachable state, but never all of them in one
  declared: use case Ship   {file}:14:1
"
        )
    );
}

/// `check` verifies safety only: it passes a model whose `can_reach` fails, and its note
/// sends the property to `verify`.
#[test]
fn check_leaves_a_can_reach_property_to_verify() {
    let output = run(&["check", "samples/formal-verification/can_reach_unmet.rdra"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "{BOUNDS}\nnote: 1 temporal properties were not model-checked by check; use verify\n"
        )
    );
}

/// From a relative input, `states --format json` names witness sites in the path form
/// `check`'s text renderer prints for the same file.
#[test]
fn witness_sites_use_the_path_form_of_check() {
    let sample = "samples/formal-verification/unwitnessed_state.rdra";
    let check = run(&["check", sample]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    let text_site = stderr
        .lines()
        .find(|l| l.contains("entered by Refund"))
        .and_then(|l| l.split_whitespace().last())
        .expect("check names the arm's site");
    let text_path = text_site.rsplitn(3, ':').nth(2).unwrap();

    let states = run(&["states", sample, "--format", "json"]);
    let json: serde_json::Value = serde_json::from_slice(&states.stdout).unwrap();
    let sites: Vec<String> = json[0]["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["witness"]["steps"].as_array().unwrap().clone())
        .map(|s| {
            s["site"]
                .as_str()
                .expect("a use case step has a site")
                .to_string()
        })
        .collect();
    assert!(!sites.is_empty());
    for site in &sites {
        assert_eq!(
            site.rsplitn(3, ':').nth(2),
            Some(text_path),
            "{site} vs {text_site}"
        );
    }
}

const NOT_CHECKED_ORDER: &str = "\
scope: --entity Order
not checked: 1 entity view (Audit), 1 invariant (Forbidden_Audit_1), 0 after-asserts; 1 build error deferred; 1 finding not decided
  deferred error[DerivedColumnRead_Audit_score]: Audit: Audit.score is derived by arithmetic, and it reads order_id, a key, whose value the lifecycle does not hold
  whether Record can run is not decided: no cone of a selected entity keeps it
";

/// Audit's build error fails the whole `check`; `--entity Order` defers it, lists it under
/// `not checked:`, and passes in the selected scope. `states` takes the same scope.
#[test]
fn an_entity_scope_defers_an_error_outside_its_cones() {
    let sample = "samples/formal-verification/partial_scope.rdra";
    let whole = run(&["check", sample]);
    let stderr = String::from_utf8_lossy(&whole.stderr);
    assert_eq!(whole.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "error[DerivedColumnRead_Audit_score]: state derivation for entity 'Audit': Audit.score is derived by arithmetic"
        ),
        "{stderr}"
    );

    let scoped = run(&["check", sample, "--entity", "Order"]);
    let stderr = String::from_utf8_lossy(&scoped.stderr);
    assert_eq!(scoped.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, format!("{BOUNDS}\n{NOT_CHECKED_ORDER}"));
    assert_eq!(
        String::from_utf8_lossy(&scoped.stdout),
        "OK: no errors in the selected scope, within 1 instance per entity, Int 0..5\n"
    );

    let states = run(&["states", sample, "--entity", "Order"]);
    let stderr = String::from_utf8_lossy(&states.stderr);
    assert_eq!(states.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, format!("{BOUNDS}\n{NOT_CHECKED_ORDER}"));
    assert!(String::from_utf8_lossy(&states.stdout).starts_with("Entity: Order "));
}

/// A column past a byte has no var, and its `DomainTooLarge` error says why (claim F4). Under
/// `--entity A` that error is outside A's cones and deferred: it still counts as the build's
/// error, so the read of B.n with no var is not a tool error.
#[test]
fn an_entity_scope_defers_a_domain_too_large_column_a_rule_reads() {
    const SRC: &str = r#"actor Clerk "Clerk"
entity A "A" {
  id: Int @pk
  status: Enum(open "Open", done "Done")
}
entity B "B" {
  id: Int @pk
  n: Int @null
}
usecase Close "Close"
performs(Clerk, Close)
transitions(Close, A.status, open -> done)
forbidden(B, n == 4)
"#;
    let deferred = "\n  deferred error[DomainTooLarge_B_n]: B: n takes 257 values";
    for command in ["check", "verify"] {
        // `check` reports on stderr, `verify` on stdout.
        let (code, stdout, stderr) = run_on_source(
            &format!("deferred-domain-{command}"),
            SRC,
            &[command, "--int-range-max", "255", "--entity", "A"],
        );
        let both = format!("{stdout}{stderr}");
        assert_eq!(code, Some(0), "{command}: {both}");
        assert!(both.contains(deferred), "{command}: {both}");
    }
}

/// A property that compares a column with no var (a non-null String) is a build error, as
/// the same comparison in a rule is, not a tool error.
#[test]
fn a_property_comparing_a_column_with_no_var_reports_unsupported_comparison() {
    const SRC: &str = r#"entity Item "i" {
  id: Int @pk
  title: String
  code: String
}
usecase Add "a"
creates(Add, Item)
property P always(Item.title != code)
"#;
    for command in ["check", "verify"] {
        let (code, stdout, stderr) =
            run_on_source(&format!("property-no-var-{command}"), SRC, &[command]);
        let both = format!("{stdout}{stderr}");
        assert_eq!(code, Some(1), "{command}: {both}");
        assert!(both.contains("UnsupportedComparison"), "{command}: {both}");
        assert!(!both.contains("tool error"), "{command}: {both}");
    }
}

/// `unchanged` of a column with no var (a non-null String, an Int nothing writes) holds: no
/// effect writes such a column. With `.when`, the condition still decides when the other
/// columns are kept. A column a `sets` writes has a var and is checked as before, and a
/// column a `drives` moves stays `UnsupportedComparison`.
#[test]
fn unchanged_of_a_column_with_no_var_holds() {
    const MODEL: &str = r#"entity Item "i" {
  id: Int @pk
  title: String
  amount: Int @default(0)
  st: Enum(a, b) @default(a)
}
usecase Add "a"
usecase Go "g"
creates(Add, Item)
transitions(Go, Item.st, a -> b)
"#;
    let holds = format!(
        "{MODEL}property P unchanged(Item.title)\n\
         property Q unchanged(Item.title, Item.amount).when(Item.st == a)\n\
         property R unchanged(Item.title, Item.st).when(Item.st == b)\n"
    );
    for command in ["check", "verify"] {
        let (code, stdout, stderr) =
            run_on_source(&format!("unchanged-no-var-{command}"), &holds, &[command]);
        let both = format!("{stdout}{stderr}");
        assert_eq!(code, Some(0), "{command}: {both}");
        assert!(!both.contains("UnsupportedComparison"), "{command}: {both}");
    }
    let (_, stdout, stderr) = run_on_source("unchanged-no-var-lines", &holds, &["verify"]);
    let both = format!("{stdout}{stderr}");
    for p in ["P", "Q", "R"] {
        assert!(
            both.contains(&format!("property {p} (BFS on its cone): ok")),
            "{p}: {both}"
        );
    }

    // `sets` gives `amount` a var, so `Go` breaks the same property.
    let written = format!(
        "{MODEL}sets(Go, Item.amount == 3)\n\
         property Q unchanged(Item.title, Item.amount).when(Item.st == a)\n"
    );
    let (code, stdout, stderr) = run_on_source("unchanged-written", &written, &["verify"]);
    let both = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{both}");
    assert!(
        both.contains("property Q (BFS on its cone): violated"),
        "{both}"
    );
    assert!(both.contains("Item#1.amount: 0 -> 3"), "{both}");

    // A `drives` moves `amount > 0` with no var for `amount`.
    let driven = format!(
        "{MODEL}drives(Go, Item.amount > 0, true)\n\
         property Q unchanged(Item.amount).when(Item.st == a)\n"
    );
    for command in ["check", "verify"] {
        let (code, stdout, stderr) =
            run_on_source(&format!("unchanged-driven-{command}"), &driven, &[command]);
        let both = format!("{stdout}{stderr}");
        assert_eq!(code, Some(1), "{command}: {both}");
        assert!(both.contains("UnsupportedComparison"), "{command}: {both}");
        assert!(both.contains("unchanged(Item.amount)"), "{command}: {both}");
        assert!(!both.contains("tool error"), "{command}: {both}");
    }
}

/// `unchanged` of a key column (one a relate's `.key(..)` adopts) reads the relate's owner
/// var: `relinks` moves a Case to another Handler, which breaks it.
#[test]
fn unchanged_of_a_key_column_reads_its_owner() {
    const MODEL: &str = r#"entity Handler "h" {
  id: Int @pk
  busy: Bool @default(false)
}
entity Case "c" {
  id: Int @pk
  handler_id: Int
  status: Enum(new, assigned) @default(new)
}
relate(Case, Handler, N:1).key(handler_id)
usecase MkH "mh"
usecase OpenCase "o"
usecase Reassign "r"
creates(MkH, Handler)
creates(OpenCase, Case)
updates(Reassign, Handler)
sets(Reassign, Handler.busy == true)
"#;
    let moved =
        format!("{MODEL}relinks(Reassign, Case, Handler)\nproperty P unchanged(Case.handler_id)\n");
    let (code, stdout, stderr) = run_on_source(
        "unchanged-key-moved",
        &moved,
        &["verify", "--instance-count", "2"],
    );
    let both = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{both}");
    assert!(
        both.contains("property P (BFS on its cone): violated"),
        "{both}"
    );
    assert!(both.contains("Reassign"), "{both}");

    // Without `relinks` nothing moves the Case.
    let kept = format!("{MODEL}property P unchanged(Case.handler_id)\n");
    let (code, stdout, stderr) = run_on_source(
        "unchanged-key-kept",
        &kept,
        &["verify", "--instance-count", "2"],
    );
    let both = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{both}");
    assert!(both.contains("property P (BFS on its cone): ok"), "{both}");
}

/// The lifecycle binds no row of a published entity, so a property that compares one of its
/// columns, names one in `unchanged`, or compares two of them is `UnsupportedComparison`,
/// not a tool error.
#[test]
fn a_property_reading_a_published_column_reports_unsupported_comparison() {
    const HEAD: &str = r#"entity Order "o" { id: Int @pk }
entity Line "l" {
  id: Int @pk
  amt: Int @default(1)
  qty: Int @default(1)
}
system Store "s"
exposes(Store, Line).append()
usecase Add "a"
creates(Add, Order)
creates(Add, Line)
"#;
    let props = [
        ("cmp", "property P always(Line.amt == 1)"),
        ("unchanged", "property P unchanged(Line.amt)"),
        ("columns", "property P always(Line.amt <= Line.qty)"),
    ];
    for (name, prop) in props {
        for command in ["check", "verify", "states"] {
            let (code, stdout, stderr) = run_on_source(
                &format!("published-column-{name}-{command}"),
                &format!("{HEAD}{prop}\n"),
                &[command],
            );
            let both = format!("{stdout}{stderr}");
            assert!(!both.contains("tool error"), "{name} {command}: {both}");
            assert_eq!(code, Some(1), "{name} {command}: {both}");
            assert!(
                both.contains("UnsupportedComparison"),
                "{name} {command}: {both}"
            );
            assert!(both.contains("Line.amt"), "{name} {command}: {both}");
        }
    }
}

/// `--buc` drops use cases, so whether a state is reached, a use case runs, or an instance
/// gets stuck is not decided: the whole run's errors become `not checked:` lines.
#[test]
fn a_buc_scope_lists_progress_findings_as_not_checked() {
    let output = run(&[
        "check",
        "samples/formal-verification/unwitnessed_state.rdra",
        "--buc",
        "BucOrderRefund",
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(
            "\nnot checked: 3 findings not decided\n  state Order.status = refunded is not decided: --buc leaves use cases out of the run\n"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("note:"), "{stderr}");
}

#[test]
fn an_unknown_scope_id_is_an_error() {
    let output = run(&[
        "check",
        "samples/formal-verification/partial_scope.rdra",
        "--entity",
        "Nope",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown entity `Nope`"));
}

/// The transaction, API, and system-boundary warnings that `diagram --kind sequence` used to
/// repeat are `check`'s: it prints each of them and still passes.
#[test]
fn check_warns_about_transactions_apis_and_system_boundaries() {
    let dir = std::env::temp_dir().join(format!("rdra-boundaries-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("boundaries.rdra");
    std::fs::write(
        &file,
        r#"entity Order "注文" { id: Int @pk }
entity OrderLine "注文明細" { id: Int @pk }
entity Cart "カート" { id: Int @pk }
relate(OrderLine, Order, N:1)
usecase PlaceOrder "注文を確定する"
creates(PlaceOrder, Order)
creates(PlaceOrder, OrderLine)
updates(PlaceOrder, Cart)
system Shop "Shop"
system Back "Back office"
api Lonely "Lonely"
contains(Shop, Lonely)
contains(Back, Lonely)
entity Receipt "Receipt (published)" { id: Int @pk }
usecase Refund "Refund"
creates(Refund, Order)
creates(Refund, OrderLine)
creates(Refund, Receipt)
exposes(Shop, Receipt).append()
"#,
    )
    .unwrap();
    let output = run(&["check", file.to_str().unwrap()]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&output.stderr);
    for warning in [
        "warning: usecase 'PlaceOrder' writes 'Cart' in its own transaction, transaction 2 of PlaceOrder (2 of 2)",
        "warning: api 'Lonely' is declared but never invoked by any use case",
        "warning: api 'Lonely' belongs to multiple systems (Back, Shop)",
    ] {
        assert!(stderr.contains(warning), "missing `{warning}` in:\n{stderr}");
    }
    assert!(
        !stderr.contains("writes 'Receipt'"),
        "a published write joins the FK group, so no SeparateTxInferred:\n{stderr}"
    );
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run_check(dir: &Path) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["check"])
        .arg(dir.join("src"))
        .output()
        .expect("rdra-ish runs");
    (
        output.status.code(),
        common::relative_to(&String::from_utf8_lossy(&output.stdout), dir),
        common::relative_to(&String::from_utf8_lossy(&output.stderr), dir),
    )
}

fn scratch_with_manifest(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&repo().join("tests/fixtures/xsys/manifest-above"), &dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

#[test]
fn check_prints_the_same_with_and_without_a_manifest() {
    let with = scratch_with_manifest("check_cli_manifest_with");
    let without = scratch_with_manifest("check_cli_manifest_without");
    std::fs::remove_file(without.join("rdra.toml")).unwrap();

    assert!(with.join("rdra.toml").is_file());
    assert_eq!(run_check(&with), run_check(&without));
}

#[test]
fn check_rejects_a_malformed_manifest_at_its_line() {
    let dir = scratch_with_manifest("check_cli_manifest_bad");
    std::fs::write(
        dir.join("rdra.toml"),
        "[model]\nname = \"m\"\nbroken = = 1\n",
    )
    .unwrap();

    let (code, _, stderr) = run_check(&dir);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("rdra.toml:3:"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn check_rejects_a_manifest_without_a_model_name() {
    let dir = scratch_with_manifest("check_cli_manifest_noname");
    std::fs::write(dir.join("rdra.toml"), "[model]\n").unwrap();

    let (code, _, stderr) = run_check(&dir);

    assert_eq!(code, Some(1));
    assert!(stderr.contains("rdra.toml:"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}

/// Two rules that fail in exactly the same states each print a verdict (#64).
#[test]
fn check_reports_every_rule_that_fails_in_the_same_state() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_cli_same_state");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let model = dir.join("m.rdra");
    std::fs::write(
        &model,
        r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending) }
entity Parcel "荷物" { id: Int @pk  state: Enum(packed, sent) @default(packed) }
relate(Parcel, Order, N:1)
usecase Place "注文"
usecase Pack "梱包"
usecase Send "発送"
creates(Place, Order)
creates(Pack, Parcel)
transitions(Send, Parcel.state, packed -> sent)
forbidden(Parcel, state == sent)
invariant(Order, Parcel).along(Parcel, Order).when(Parcel.state == sent).then(Order.status == paid)
"#,
    )
    .unwrap();
    let out = run(&["check", model.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let verdicts: Vec<&str> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("error[")?.split(']').next())
        .collect();
    assert_eq!(
        verdicts,
        ["Forbidden_Parcel_0", "MultiInv_Order_0"],
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--max-states` sets the cap the `bounds:` line prints, on `check` and on `states`, and a
/// cone past it fails closed with a message that names what its states vary in.
#[test]
fn max_states_sets_the_cap_and_the_cap_names_what_grows() {
    let sample = "samples/formal-verification/order.rdra";
    for cmd in ["check", "states"] {
        let out = run(&[cmd, "--max-states", "3", sample]);
        assert_eq!(out.status.code(), Some(1), "{cmd}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            stderr.lines().find(|l| l.starts_with("bounds:")),
            Some(
                BOUNDS
                    .replace("no state cap per cone", "3 states per cone")
                    .as_str()
            ),
            "{cmd}"
        );
    }
    let out = run(&["check", "--max-states", "3", sample]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "error[StateCapReached_Order]: state derivation for entity 'Order': state cap 3 \
             reached; results are incomplete: the cone has 3 variables, 2 of them vary (values \
             reached/domain: Order._exists 2/3, Order.status 2/5); new states first reached by: \
             CapturePay 1, PlaceOrder 1; raise --max-states, or narrow with --entity or --buc"
        ),
        "{stderr}"
    );
    assert!(run(&["check", "--max-states", "4096", sample])
        .status
        .success());
}

/// `states` prints an entity's build error whether or not the entity has state axes, in the
/// table (under `diagnostics:`) and in csv (on stderr, as `check` prints it, so stdout stays
/// CSV), and exits 1.
#[test]
fn states_prints_the_build_error_of_an_entity_with_no_state_axes() {
    let model = "crates/rdra-ish-cli/tests/engine_corpus/width_nullable_int_top.rdra";
    let flags = ["--int-range-max", "255", "--instance-count", "1"];
    let table = run(&[&["states", model][..], &flags].concat());
    let stdout = String::from_utf8_lossy(&table.stdout);
    assert_eq!(table.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("(no state axes)"), "{stdout}");
    assert!(
        stdout.contains("  diagnostics:\n    [error][DomainTooLarge_Item_n] "),
        "{stdout}"
    );
    let csv = run(&[&["states", model, "--format", "csv"][..], &flags].concat());
    let stderr = String::from_utf8_lossy(&csv.stderr);
    assert_eq!(csv.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("\nerror[DomainTooLarge_Item_n]: state derivation for entity 'Item': "),
        "{stderr}"
    );
    let stdout = String::from_utf8_lossy(&csv.stdout);
    assert!(stdout.starts_with("entity_id,"), "{stdout}");
    assert!(!stdout.contains("DomainTooLarge"), "{stdout}");
}

/// Use cases no selected entity's cone keeps are one `not checked:` line, not one line each.
#[test]
fn an_entity_scope_groups_the_use_cases_it_leaves_undecided() {
    let dir = std::env::temp_dir().join(format!("rdra-grouped-undecided-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending) }
entity Audit "監査" { id: Int @pk  status: Enum(open, closed) @default(open) }
usecase Place "注文確定"
usecase Pay "支払い"
usecase Open "監査開始"
usecase Close "監査終了"
usecase Review "監査確認"
creates(Place, Order)
updates(Pay, Order)
transitions(Pay, Order.status, pending -> paid)
creates(Open, Audit)
updates(Close, Audit)
transitions(Close, Audit.status, open -> closed)
updates(Review, Audit)
transitions(Review, Audit.status, open -> closed)
"#,
    )
    .expect("write model");
    let output = run(&["states", file.to_str().unwrap(), "--entity", "Order"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(
            "\n  whether 3 use cases (Close, Review, Open) can run is not decided: no cone of a selected entity keeps them\n"
        ),
        "{stderr}"
    );
    assert_eq!(stderr.matches("not decided").count(), 2, "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn check_source(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("rdra-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dunce::canonicalize(&dir).unwrap();
    let file = dir.join(format!("{name}.rdra"));
    std::fs::write(&file, src).unwrap();
    let output = run(&["check", file.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A guard on a split use case that reads what only its second transaction writes draws
/// `GuardReadsLaterStep`, and the `Runs_` row of the first transaction says why its guard
/// never holds (#89).
#[test]
fn check_says_a_guard_reads_a_later_transaction() {
    let stderr = check_source(
        "later-step",
        r#"entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending) }
entity Payment "決済" { id: Int @pk  status: Enum(captured, refunded) @default(captured) }
relate(Payment, Order, N:1)
api OrderApi "mark paid"
api PaymentApi "capture"
usecase Place "注文確定"
usecase Pay "決済"
creates(Place, Order)
invokes(Pay, OrderApi)
invokes(Pay, PaymentApi)
updates(OrderApi, Order)
creates(PaymentApi, Payment)
transitions(Pay, Order.status, pending -> paid)
condition Captured "決済済み"
holds(Captured, Payment.status == captured)
applies_to(Captured, Pay)
"#,
    );
    assert!(
        stderr.contains("warning[GuardReadsLaterStep_Payment_Captured_Pay]: ")
            && stderr.contains("applies_to(Captured, PaymentApi)"),
        "{stderr}"
    );
    let runs = stderr
        .split("warning[Runs_Pay_1]")
        .nth(1)
        .expect("Runs_Pay_1");
    assert!(
        runs.contains(
            "guard: condition Captured, read before the transaction that creates Payment (GuardReadsLaterStep)"
        ),
        "{runs}"
    );
}

/// A deadlock whose way out needs a row of an entity some use case creates, which the one
/// slot of `check` never leaves, ends with a row that says a second instance may clear it
/// (#89). The error keeps its name.
#[test]
fn check_says_a_one_instance_deadlock_may_clear_at_two() {
    let stderr = check_source(
        "one-slot",
        r#"entity Order "注文" { id: Int @pk  status: Enum(pending, done) @default(pending) }
entity Voucher "券" { id: Int @pk  used: Bool }
relate(Order, Voucher, N:1).optional()
usecase Issue "発券"
usecase Place "注文"
usecase Use "使用"
creates(Issue, Voucher)
creates(Place, Order)
deletes(Place, Voucher)
updates(Use, Order)
updates(Use, Voucher)
transitions(Use, Order.status, pending -> done)
sets(Use, Voucher.used == true)
forbidden(Voucher, used == true)
"#,
    );
    let deadlock = stderr
        .split("error[Deadlock_Order_status_pending]")
        .nth(1)
        .expect("Deadlock_Order_status_pending");
    assert!(
        deadlock.contains("the deadlock may clear at --instance-count 2"),
        "{stderr}"
    );
}

/// Two cases linked to one handler break `Unique_Case_Handler` only with a second slot per
/// entity (#95): `check` and `states` run one by default, and `--instance-count` and
/// `--int-range-max` size the system and the `bounds:` line they print.
const TWO_CASES_ONE_HANDLER: &str = r#"entity Handler "担当" { id: Int @pk  busy: Bool @default(false) }
entity Case "案件" { id: Int @pk  status: Enum(new, assigned) @default(new) }
relate(Case, Handler, 1:1).optional()
usecase OpenCase "受付"
usecase Assign "担当を割り当てる"
creates(OpenCase, Case)
updates(Assign, Handler)
transitions(Assign, Case.status, new -> assigned)
sets(Assign, Handler.busy == true)
links(Assign, Case, Handler)
"#;

fn run_on_source(name: &str, src: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("rdra-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.rdra"));
    std::fs::write(&file, src).unwrap();
    let (command, rest) = args.split_first().unwrap();
    let mut full = vec![*command, file.to_str().unwrap()];
    full.extend_from_slice(rest);
    let output = run(&full);
    let _ = std::fs::remove_dir_all(&dir);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn check_bounds_flags_size_the_system() {
    let (code, stdout, stderr) = run_on_source("bounds-default", TWO_CASES_ONE_HANDLER, &["check"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 1 instance per entity, Int 0..5; "),
        "{stderr}"
    );
    assert!(!stderr.contains("Unique_Case_Handler"), "{stderr}");
    assert!(
        stdout.ends_with("OK: no errors within 1 instance per entity, Int 0..5\n"),
        "{stdout}"
    );

    let (code, _, stderr) = run_on_source(
        "bounds-two",
        TWO_CASES_ONE_HANDLER,
        &["check", "--instance-count", "2", "--int-range-max", "3"],
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 2 instances per entity, Int 0..3; "),
        "{stderr}"
    );
    assert!(stderr.contains("Unique_Case_Handler"), "{stderr}");
    assert!(!stderr.contains("TLA+"), "{stderr}");
}

/// A numeric `@default` outside `0..--int-range-max` is `IntLiteralOutOfBounds` in `check`
/// and stops `verify` before any engine runs; the top of the range is a valid default (#180).
#[test]
fn a_default_past_the_int_range_is_an_error_and_the_top_is_not() {
    let src = |default: &str| {
        format!(
            r#"entity Item "商品" {{ id: Int @pk  stock: Int @default("{default}") }}
usecase Stock "商品登録"
usecase Restock "補充"
creates(Stock, Item)
sets(Restock, Item.stock == 3)
forbidden(Item, stock == 0)
"#
        )
    };
    for command in ["check", "verify"] {
        let (code, _, stderr) =
            run_on_source("default-top", &src("7"), &[command, "--int-range-max", "6"]);
        assert_eq!(code, Some(0), "{command}: {stderr}");
        assert!(!stderr.contains("IntLiteralOutOfBounds"), "{stderr}");

        let (code, _, stderr) = run_on_source(
            "default-past-top",
            &src("-7"),
            &[command, "--int-range-max", "6"],
        );
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains("error[IntLiteralOutOfBounds_Item__7]")
                && stderr.contains("@default(-7) of stock is outside the bounded domain 0..6"),
            "{command}: {stderr}"
        );
    }
    let (code, _, stderr) = run_on_source("default-past-top-verify", &src("-7"), &["verify"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(!stderr.contains("Forbidden_Item_0"), "{stderr}");
}

/// A state cell holds 256 values. A nullable Int column holds null and `0..=max`: 257 values
/// at `--int-range-max 255`, where a write of 255 wrapped to null, so every engine checked a
/// model whose use case writes null, and a rule the model breaks at 255 was `ok` (and
/// `proved` under `--prove`); at 254 it is a counterexample. Such a range is an error now,
/// before any engine runs; 256 is no range at all, and a model without a nullable Int column
/// still takes 255.
#[test]
fn a_nullable_int_column_takes_no_range_past_254() {
    let src = |top: &str, null: &str| {
        format!(
            r#"entity Item "商品" {{ id: Int @pk  n: Int {null} }}
usecase Add "追加"
usecase Top "最大"
creates(Add, Item)
updates(Top, Item)
sets(Top, Item.n == {top})
forbidden(Item, n == {top})
"#
        )
    };
    for command in ["check", "verify"] {
        let run = |name: &str, top: &str, null: &str, range: &str| {
            run_on_source(
                name,
                &src(top, null),
                &[command, "--int-range-max", range, "--instance-count", "1"],
            )
        };
        let (code, _, stderr) = run("nullable-top-254", "254", "@null", "254");
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(stderr.contains("Forbidden_Item_0"), "{command}: {stderr}");

        let (code, _, stderr) = run("nullable-top-255", "255", "@null", "255");
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains("error[DomainTooLarge_Item_n]")
                && stderr.contains("n takes 257 values, null and the Int range, more than the 256 a state holds; give --int-range-max 254 or less"),
            "{command}: {stderr}"
        );
        assert!(!stderr.contains("Forbidden_Item_0"), "{command}: {stderr}");

        let (code, _, stderr) = run("nullable-top-256", "256", "@null", "256");
        assert_ne!(code, Some(0), "{command}: {stderr}");
        assert!(
            stderr.contains("--int-range-max must be at most 255"),
            "{command}: {stderr}"
        );

        let (code, _, stderr) = run("int-top-255", "255", "", "255");
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(stderr.contains("Forbidden_Item_0"), "{command}: {stderr}");
    }
    // The TLA+ export renders values through the same system, so TLC would have checked the
    // same wrapped write: it writes 254 at 254 and refuses 255.
    let out = std::env::temp_dir().join(format!("rdra-nullable-top-{}.tla", std::process::id()));
    for (top, writes) in [("254", true), ("255", false)] {
        let _ = std::fs::remove_file(&out);
        let (code, _, stderr) = run_on_source(
            "nullable-top-tla",
            &src(top, "@null"),
            &[
                "export",
                "--kind",
                "tla",
                "-o",
                out.to_str().unwrap(),
                "--int-range-max",
                top,
            ],
        );
        match writes {
            true => {
                assert_eq!(code, Some(0), "{top}: {stderr}");
                let tla = std::fs::read_to_string(&out).unwrap();
                assert!(tla.contains("254"), "{tla}");
            }
            false => {
                assert_eq!(code, Some(1), "{top}: {stderr}");
                assert!(stderr.contains("error[DomainTooLarge_Item_n]"), "{stderr}");
                assert!(!out.exists(), "a TLA+ module was written at 255");
            }
        }
    }
    let _ = std::fs::remove_file(&out);
}

/// The same for Enums, at the default bounds: a nullable Enum of 256 values (257 with null)
/// wrote its last value as null, so `forbidden(Row, s != null)` was `ok` though `Create`
/// writes the last value; an Enum of 257 values wrote its last as its first. Both are errors
/// now, which stop `verify` before any engine runs (`check` lists the error beside what it
/// finds). A nullable Enum of 255 values and an Enum of 256 still build, and the write breaks
/// the rule there.
#[test]
fn an_enum_column_takes_no_more_values_than_a_state_holds() {
    let src = |n: usize, null: &str, rule: &str| {
        let values: Vec<String> = (0..n).map(|i| format!("v{i}")).collect();
        format!(
            r#"entity Row "行" {{ id: Int @pk  s: Enum({}) {null} }}
usecase Create "作成"
creates(Create, Row)
sets(Create, Row.s == v{})
forbidden(Row, {rule})
"#,
            values.join(","),
            n - 1
        )
    };
    for command in ["check", "verify"] {
        for (n, null, rule, fits) in [
            (255, "@null", "s != null", true),
            (256, "@null", "s != null", false),
            (256, "", "s != v0", true),
            (257, "", "s != v0", false),
        ] {
            let name = format!("enum-{n}{}", null.trim_start_matches('@'));
            let (code, _, stderr) = run_on_source(&name, &src(n, null, rule), &[command]);
            assert_eq!(code, Some(1), "{command} {n} {null}: {stderr}");
            match fits {
                true => assert!(
                    stderr.contains("Forbidden_Row_0") && !stderr.contains("DomainTooLarge"),
                    "{command} {n} {null}: {stderr}"
                ),
                false => assert!(
                    stderr.contains("error[DomainTooLarge_Row_s]")
                        && stderr.contains("s takes 257 values, more than the 256 a state holds")
                        && (command == "check" || !stderr.contains("Forbidden_Row_0")),
                    "{command} {n} {null}: {stderr}"
                ),
            }
        }
    }
    // The TLA+ export refuses the same columns, so TLC never checks the wrapped write.
    let out = std::env::temp_dir().join(format!("rdra-enum-top-{}.tla", std::process::id()));
    for (n, null, writes) in [
        (255, "@null", true),
        (256, "@null", false),
        (257, "", false),
    ] {
        let _ = std::fs::remove_file(&out);
        let (code, _, stderr) = run_on_source(
            "enum-tla",
            &src(n, null, "s != v0"),
            &["export", "--kind", "tla", "-o", out.to_str().unwrap()],
        );
        assert_eq!(
            code,
            Some(if writes { 0 } else { 1 }),
            "{n} {null}: {stderr}"
        );
        assert_eq!(out.exists(), writes, "{n} {null}: {stderr}");
        assert_eq!(
            stderr.contains("DomainTooLarge"),
            !writes,
            "{n} {null}: {stderr}"
        );
    }
    let _ = std::fs::remove_file(&out);
}

/// An Enum or Bool `@default` outside the column's values stops the model from loading, so
/// no engine explores from the first value (#187).
#[test]
fn an_enum_or_bool_default_outside_its_values_stops_the_model() {
    let src = |status: &str, flag: &str| {
        format!(
            r#"entity Item "商品" {{ id: Int @pk  status: Enum(open, closed) @default({status})  flag: Bool @default({flag}) }}
usecase Make "作る"
usecase Close "閉じる"
creates(Make, Item)
transitions(Close, Item.status, open -> closed)
sets(Close, Item.flag == true)
forbidden(Item, status == closed)
"#
        )
    };
    for command in ["check", "verify"] {
        let (code, _, stderr) =
            run_on_source("default-in-values", &src("open", "false"), &[command]);
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains("error[Forbidden_Item_0]"),
            "{command}: {stderr}"
        );

        let (code, _, stderr) =
            run_on_source("default-outside-values", &src("bogus", "maybe"), &[command]);
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains("column 'status' has no variant 'bogus'")
                && stderr.contains("column 'flag' set to 'maybe'"),
            "{command}: {stderr}"
        );
        assert!(!stderr.contains("Forbidden_Item_0"), "{command}: {stderr}");
    }
}

#[test]
fn states_bounds_flags_change_the_bounds_line() {
    let (_, _, stderr) = run_on_source("states-default", TWO_CASES_ONE_HANDLER, &["states"]);
    assert!(
        stderr.starts_with("bounds: 1 instance per entity, Int 0..5; "),
        "{stderr}"
    );
    let (_, _, stderr) = run_on_source(
        "states-two",
        TWO_CASES_ONE_HANDLER,
        &["states", "--instance-count", "2"],
    );
    assert!(
        stderr.starts_with("bounds: 2 instances per entity, Int 0..5; "),
        "{stderr}"
    );
}

#[test]
fn check_rejects_bounds_verify_rejects() {
    for (flag, value, message) in [
        (
            "--instance-count",
            "0",
            "--instance-count must be between 1 and 255",
        ),
        (
            "--instance-count",
            "256",
            "--instance-count must be between 1 and 255",
        ),
        ("--int-range-max", "0", "--int-range-max must be >= 1"),
        (
            "--int-range-max",
            "256",
            "--int-range-max must be at most 255",
        ),
    ] {
        let (code, _, stderr) =
            run_on_source("bounds-bad", TWO_CASES_ONE_HANDLER, &["check", flag, value]);
        assert_eq!(code, Some(1), "{flag} {value}: {stderr}");
        assert!(stderr.contains(message), "{flag} {value}: {stderr}");
    }
}

/// A failed `check` ends with one summary line, as a clean run ends with its `OK:` line.
#[test]
fn a_failed_check_ends_with_a_fail_line_that_counts_the_findings() {
    let check = run(&[
        "check",
        "samples/formal-verification/cross_order_payment_split.rdra",
    ]);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&check.stdout),
        "FAIL: 1 error, 0 warnings within 1 instance per entity, Int 0..5\n"
    );

    let (code, stdout, stderr) = run_on_source(
        "fail-two",
        TWO_CASES_ONE_HANDLER,
        &["check", "--instance-count", "2", "--int-range-max", "3"],
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stdout.ends_with(" within 2 instances per entity, Int 0..3\n")
            && stdout.starts_with("FAIL: "),
        "{stdout}"
    );
}

/// A model that does not load explores nothing, and its FAIL line says so.
#[test]
fn a_check_that_does_not_load_says_nothing_was_explored() {
    let (code, stdout, _) = run_on_source("fail-load", "module m\nentity E \"E\" {\n", &["check"]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.starts_with("FAIL: ")
            && stdout.ends_with("; the model did not load, so nothing was explored\n"),
        "{stdout}"
    );
}

#[test]
fn version_prints_the_package_version() {
    let output = run(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("rdra-ish {}\n", env!("CARGO_PKG_VERSION"))
    );
}

const SELF_SERVICE: &str = r#"
actor Staff "Staff"
actor Ops "Ops"
entity Account "Account" {
  id: Int @pk
  status: Enum(pending, active, deleted) @default(pending)
}
entity Browser "Browser" {
  id: Int @pk
  key_ok: Bool @default(true)
}
relate(Account, Browser, N:1)
buc BucSelf "Self-service"
buc BucOps "Ops"
usecase Create "Create"
usecase Activate "Activate"
usecase LoseKey "Lose key"
usecase Delete "Delete"
contains(BucSelf, Create)
contains(BucSelf, Activate)
contains(BucSelf, LoseKey)
contains(BucOps, Delete)
performs(Staff, BucSelf)
performs(Ops, BucOps)
creates(Create, Account)
updates(Activate, Account)
condition KeyOk "key matches"
holds(KeyOk, Browser.key_ok == true).along(Account, Browser)
applies_to(KeyOk, Activate)
transitions(Activate, Account.status, pending -> active)
updates(LoseKey, Browser)
sets(LoseKey, Browser.key_ok == false)
updates(Delete, Account)
transitions(Delete, Account.status, (pending, active) -> deleted)
"#;

/// `--actor` leaves the other actors' use cases out and still decides deadlocks, where
/// `--buc` leaves them undecided (#115).
#[test]
fn actor_scope_decides_the_deadlock_another_actor_hides() {
    let (code, stdout, stderr) = run_on_source("self-whole", SELF_SERVICE, &["check"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.starts_with("OK: "), "{stdout}");

    let (code, stdout, stderr) =
        run_on_source("self-actor", SELF_SERVICE, &["check", "--actor", "Staff"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("\nscope: --actor Staff (1 use case assumed not to run: Delete)\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("error[Deadlock_Account_status_pending]"),
        "{stderr}"
    );
    assert_eq!(
        stdout,
        "FAIL: 1 error, 1 warning in the selected scope, within 1 instance per entity, Int 0..5\n"
    );

    let (_, _, stderr) = run_on_source("self-buc", SELF_SERVICE, &["check", "--buc", "BucSelf"]);
    assert!(!stderr.contains("error[Deadlock"), "{stderr}");
}

const GADGET: &str = "crates/rdra-ish-cli/tests/fixtures/caps/gadget.rdra";

/// Two instances of `Gadget` have more than 256 rows. `check` lists none, so a pattern cap stops
/// nothing of it, and `states` says the same of the model with its list cut. `check` has no state cap unless `--max-states` gives one.
#[test]
fn a_pattern_cap_cuts_the_list_of_rows_and_check_has_no_state_cap() {
    let run_at = |extra: &[&str]| {
        let mut args = vec!["check", GADGET, "--instance-count", "2"];
        args.extend_from_slice(extra);
        let output = run(&args);
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    let (code, stderr) = run_at(&[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 2 instances per entity, Int 0..5; no state cap per cone;"),
        "{stderr}"
    );
    assert!(!stderr.contains("CapReached"), "{stderr}");

    let (code, capped) = run_at(&["--max-patterns", "256"]);
    assert_eq!(code, Some(0), "{capped}");
    assert_eq!(capped, stderr);

    // `states` lists the rows: past the cap the list ends, with a warning, and the rest is said.
    let listed = run(&[
        "states",
        GADGET,
        "--instance-count",
        "2",
        "--max-patterns",
        "256",
    ]);
    let stderr = String::from_utf8_lossy(&listed.stderr);
    let stdout = String::from_utf8_lossy(&listed.stdout);
    assert_eq!(listed.status.code(), Some(0), "{stderr}");
    assert!(
        stdout.contains("the list of rows ends after 256 of at most "),
        "{stdout}"
    );
    assert!(stdout.contains("(truncated)"), "{stdout}");
    assert!(
        stdout.contains("Gadget_e") || stdout.contains("'e"),
        "{stdout}"
    );

    let (code, stderr) = run_at(&["--max-states", "1000"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 2 instances per entity, Int 0..5; 1000 states per cone;"),
        "{stderr}"
    );
    assert!(stderr.contains("error[StateCapReached_Gadget]"), "{stderr}");
}

/// `check` on `body` appended to the run-mark model of the corpus (Open split in two steps),
/// with Shut raising EvShut on a sign, which Seal handles; its exit code and stderr.
fn check_marks(name: &str, body: &str) -> (Option<i32>, String) {
    let base = std::fs::read_to_string(
        repo().join("crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra"),
    )
    .unwrap();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        format!(
            r#"{base}
event EvShut "閉鎖済"
usecase Shut "閉鎖"
usecase Seal "封印"
transitions(Shut, Sign.state, lit -> dark)
raises(Shut, EvShut)
triggers(EvShut, Seal)
updates(Seal, Sign)
{body}
"#
        ),
    )
    .unwrap();
    let out = run(&["check", file.to_str().unwrap()]);
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A mark is read only by a `.lemma()` rule: a rule without `.lemma()`, a quantifier of a
/// lemma, and a condition body that read one each fail to load, naming the mark.
#[test]
fn a_mark_outside_a_lemma_fails_to_load() {
    for (name, body) in [
        (
            "mark_in_plain_rule",
            "forbidden(Light, Door, Light.state == off, Door.in_run(Open)).global()",
        ),
        (
            "mark_in_quantifier",
            "invariant(Sign).has(Sign.raised(EvShut)).lemma()",
        ),
        (
            "mark_in_condition",
            "condition Busy \"開放中\"\nholds(Busy, Door.in_run(Open))",
        ),
    ] {
        let (code, stderr) = check_marks(name, body);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains("only a `.lemma()` rule"),
            "{name}: {stderr}"
        );
    }
}

/// `check` reads a lemma's marks in every reached state: a lemma that a door in Open's run,
/// one past its first step, or a sign that raised EvShut breaks fails, and one that holds
/// passes.
#[test]
fn check_reads_the_marks_of_a_lemma() {
    for (name, body, broken) in [
        (
            "mark_in_run",
            "forbidden(Door, Door.in_run(Open)).lemma()",
            true,
        ),
        (
            "mark_in_run_step",
            "forbidden(Door, Door.in_run(Open, 1)).lemma()",
            true,
        ),
        (
            "mark_raised",
            "forbidden(Sign, Sign.raised(EvShut)).lemma()",
            true,
        ),
        (
            "mark_holds",
            "forbidden(Light, Door, Light.state == off, Door.in_run(Open)).global().lemma()",
            false,
        ),
        (
            "mark_raised_holds",
            "forbidden(Sign, Sign.raised(EvShut), Sign.state == lit).lemma()",
            false,
        ),
    ] {
        let (_, stderr) = check_marks(name, body);
        assert!(!stderr.contains("NoSuchMark"), "{name}: {stderr}");
        assert!(!stderr.contains("MarkOutsideLemma"), "{name}: {stderr}");
        assert_eq!(
            stderr.contains("error[Forbidden_") || stderr.contains("error[MultiForbidden_"),
            broken,
            "{name}: {stderr}"
        );
    }
}

/// A mark the lifecycle has no var for is an error naming it: a use case in one
/// transaction, an entity no step before the last writes, a step past the last, and an
/// event the row keeps no latch for.
#[test]
fn a_mark_the_lifecycle_lacks_is_an_error() {
    for (name, body, mark) in [
        (
            "mark_unsplit",
            "forbidden(Door, Door.in_run(Prop)).lemma()",
            "Door.in_run(Prop)",
        ),
        (
            "mark_last_step",
            "forbidden(Sign, Sign.in_run(Open)).lemma()",
            "Sign.in_run(Open)",
        ),
        (
            "mark_step_past",
            "forbidden(Door, Door.in_run(Open, 2)).lemma()",
            "Door.in_run(Open, 2)",
        ),
        (
            "mark_no_latch",
            "forbidden(Door, Door.raised(EvShut)).lemma()",
            "Door.raised(EvShut)",
        ),
    ] {
        let (code, stderr) = check_marks(name, body);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        assert!(stderr.contains("NoSuchMark"), "{name}: {stderr}");
        assert!(stderr.contains(&format!("{mark}: ")), "{name}: {stderr}");
    }
}

/// `check` prints the lint warning `negated-order-admits-null` at the `@check` it flags, with
/// its rule id and hint, and it does not fail the run (claim I2 of docs/theory/claims.md).
#[test]
fn check_warns_on_a_negated_order_over_a_nullable_column() {
    let dir = std::env::temp_dir().join(format!("rdra-negated-null-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("negated.rdra");
    std::fs::write(
        &file,
        "entity Item \"品\" { id: Int @pk  qty: Int @null @check(not (qty < 1)) }\nusecase Make \"作成\"\ncreates(Make, Item)\nsets(Make, Item.qty == 2)\n",
    )
    .unwrap();
    let check = run(&["check", file.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert_eq!(check.status.code(), Some(0), "{stderr}");
    let line = stderr
        .lines()
        .find(|l| l.contains("[negated-order-admits-null]"))
        .unwrap_or_else(|| panic!("no warning: {stderr}"));
    assert!(line.starts_with("warning: "), "{line}");
    assert!(line.contains("negated.rdra:1:"), "{line}");
    assert!(stderr.contains("hint: write `qty >= 1`"), "{stderr}");
    std::fs::remove_dir_all(&dir).ok();
}

/// A model whose one property is `always(<body>)`, in a fresh directory named `name`.
fn deep_model(name: &str, body: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("deep.rdra");
    std::fs::write(
        &file,
        format!(
            "entity Order \"注文\" {{\n  id: Int @pk\n  status: Enum(open, paid) @default(open)\n}}\n\
             usecase Pay \"支払\"\ntransitions(Pay, Order.status, open -> paid)\n\
             property Deep\n  always({body})\n"
        ),
    )
    .unwrap();
    file
}

/// A rule whose `and` chain nests past the parser's limit is a syntax error: `check` and `fmt`
/// exit 1 with the error at the expression, not 134 (a stack overflow) or 101 (a panic). The
/// chain is past the 2,500 operands at which a debug build of `check` overflows an 8 MiB stack
/// without the limit (claim S2 of docs/theory/syntax.md).
#[test]
fn a_chain_past_the_nesting_limit_is_a_syntax_error_not_a_crash() {
    let chain = vec!["(Order.status == paid)"; 4_000].join(" and ");
    let file = deep_model("check_cli_deep_chain", &chain);
    for command in ["check", "fmt"] {
        let out = run(&[command, file.to_str().unwrap()]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{command}: {stderr}");
        // `fmt` names the file but not the line.
        if command == "check" {
            assert!(stderr.contains("deep.rdra:8:10"), "{command}: {stderr}");
        }
        assert!(
            stderr.contains("nests more than 256 levels deep"),
            "{command}: {stderr}"
        );
    }
}

/// A rule at the limit loads, and `verify` decides it: every walk of its 256-deep tree, from the
/// lowering to the exploration and the report, fits the stack.
#[test]
fn a_chain_at_the_nesting_limit_is_checked() {
    let operands = ["(Order.status == open)", "(Order.status == paid)"];
    let chain: Vec<&str> = (0..256).map(|i| operands[i % 2]).collect();
    let file = deep_model("check_cli_limit_chain", &chain.join(" or "));
    for command in ["check", "verify"] {
        let out = run(&[command, file.to_str().unwrap()]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{command}: {stdout}{stderr}");
    }
}

/// `rdra_ish_cli::run_from` of `rdra-ish <command> <file>` on a thread of `stack` bytes, through
/// `on_tool_stack` (the CLI's entry, as `main` runs it) or not. A walk that overflows the stack
/// aborts the test process.
fn run_in_process(stack: usize, through_tool_stack: bool, command: &str, file: &Path) -> bool {
    let mut args = vec!["rdra-ish".to_string(), command.to_string()];
    if command == "verify" {
        args.push("--no-prove".to_string());
    }
    args.push(file.to_str().unwrap().to_string());
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            if through_tool_stack {
                rdra_ish_cli::on_tool_stack(move || rdra_ish_cli::run_from(args))
            } else {
                rdra_ish_cli::run_from(args)
            }
            .is_ok()
        })
        .unwrap()
        .join()
        .unwrap()
}

/// The CLI does not run on the stack it was started on: from a 1 MiB thread, the stack of a
/// Windows process's first thread, `check` and `verify` decide the chain at the limit. A debug
/// build's walks of it take about 1.1 MiB, so in such a build `run_from` on the 1 MiB thread
/// itself overflows.
#[test]
fn a_chain_at_the_nesting_limit_is_checked_from_a_one_mib_thread() {
    let operands = ["(Order.status == open)", "(Order.status == paid)"];
    let chain: Vec<&str> = (0..256).map(|i| operands[i % 2]).collect();
    let file = deep_model("check_cli_limit_chain_1mib", &chain.join(" or "));
    for command in ["check", "verify"] {
        assert!(run_in_process(1 << 20, true, command, &file), "{command}");
    }
}

/// The CLI's stack holds sixteen times what `check` and `verify` take on the chain at the limit:
/// both decide it on a sixteenth of `STACK_SIZE`.
#[test]
fn the_tool_stack_holds_sixteen_times_the_walks_at_the_nesting_limit() {
    let operands = ["(Order.status == open)", "(Order.status == paid)"];
    let chain: Vec<&str> = (0..256).map(|i| operands[i % 2]).collect();
    let file = deep_model("check_cli_limit_chain_margin", &chain.join(" or "));
    for command in ["check", "verify"] {
        let stack = rdra_ish_core::stack::STACK_SIZE / 16;
        assert!(run_in_process(stack, false, command, &file), "{command}");
    }
}

/// Two `@derived` columns that read each other are a model error: `check` and `verify` exit 1
/// with `DerivedColumnCycle` at the first column of the cycle, and do not overflow the stack.
#[test]
fn check_and_verify_refuse_derived_columns_that_read_each_other() {
    const CYCLE: &str = r#"entity Order "注文" {
  id: Int @pk
  status: Enum(open, paid) @default(open)
  a: Bool @derived(b == true)
  b: Bool @derived(a == true)
}
usecase Pay "支払う"
transitions(Pay, Order.status, open -> paid)
forbidden(Order, Order.a == true)
"#;
    for command in ["check", "verify"] {
        let name = format!("derived-cycle-{command}");
        let (code, _, stderr) = run_on_source(&name, CYCLE, &[command]);
        assert_eq!(code, Some(1), "{command}: {stderr}");
        assert!(
            stderr.contains(&format!(
                "{name}.rdra:4:3: derived columns of 'Order' read each other in a cycle: a -> b -> a\n"
            )),
            "{command}: {stderr}"
        );
    }
}

/// A chain of 64 `@derived` links, the most the limit admits, each declared before the one
/// that reads it and `x` read by nothing else: `verify` decides its rule, which reads the last
/// link, and the chain's stored column `x` is a variable.
#[test]
fn verify_reads_a_chain_of_derived_columns_at_the_limit() {
    let mut src = String::from(
        "entity Order \"注文\" {\n  id: Int @pk\n  status: Enum(open, paid) @default(open)\n  x: Int @default(0)\n  d0: Bool @derived(x >= 1)\n",
    );
    for i in 1..64 {
        src.push_str(&format!("  d{i}: Bool @derived(d{} == true)\n", i - 1));
    }
    src.push_str("}\nusecase Pay \"支払う\"\ntransitions(Pay, Order.status, open -> paid)\nforbidden(Order, Order.d63 == true)\n");
    let (code, stdout, stderr) = run_on_source("derived-chain", &src, &["verify"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("result: ok"), "{stdout}");
}

/// A chain whose links ask for null: `verify` reads each `d{i-1} == null` through
/// `d{i-1}`'s expression twice, so the predicate doubles per link and the limit admits six
/// links (63 comparisons). At six `verify` decides the rule; at seven (127) it refuses the
/// last link with `DerivedChainTooLarge` instead of building a predicate that doubles on.
#[test]
fn verify_bounds_a_chain_of_derived_columns_that_ask_for_null() {
    let src = |len: usize| {
        let mut src = String::from(
            "entity Order \"注文\" {\n  id: Int @pk\n  status: Enum(open, paid) @default(open)\n  x: Int @null\n  d0: Bool @null @derived(x >= 1)\n",
        );
        for i in 1..len {
            src.push_str(&format!(
                "  d{i}: Bool @null @derived(d{} == null)\n",
                i - 1
            ));
        }
        let last = len - 1;
        src.push_str(&format!("}}\nusecase Pay \"支払う\"\ntransitions(Pay, Order.status, open -> paid)\nforbidden(Order, Order.d{last} == true)\n"));
        src
    };
    let (code, stdout, stderr) = run_on_source("derived-null-chain", &src(6), &["verify"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("result: ok"), "{stdout}");
    let (code, _, stderr) = run_on_source("derived-null-chain-over", &src(7), &["verify"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "derived-null-chain-over.rdra:11:3: `@derived` of 'Order.d6' reads 127 comparisons"
        ),
        "{stderr}"
    );
}

/// `Handle`, the one-step handler of the event `ev`, binds a `Triggered` Order row (the only
/// Order it binds otherwise is the one it creates) and raises `EvB`, whose mark entity is
/// Order too.
fn latch_through_a_handler(ev: &str, rule: &str) -> String {
    format!(
        "entity Order \"注文\" {{ id: Int @pk  status: Enum(new, paid, done, closed) @default(new) }}
usecase Place \"注文\"
usecase Pay \"支払\"
usecase Handle \"処理\"
usecase Final \"完了\"
event {ev} \"支払済\"
event EvB \"処理済\"
creates(Place, Order)
transitions(Pay, Order.status, new -> paid)
raises(Pay, {ev})
triggers({ev}, Handle)
creates(Handle, Order)
sets(Handle, Order.status == done)
raises(Handle, EvB)
triggers(EvB, Final)
transitions(Final, Order.status, done -> closed)
{rule}
"
    )
}

/// A lemma's cone that keeps `EvB`'s latch and leaves out the mark `Handle`'s `Triggered` row
/// reads restricts the system without a tool error, whichever event has the lesser id. When
/// the raise set `EvB`'s latch on that row too, the restriction dropped the row under the
/// effect and panicked (`restrict.rs::renumber_by`). The lemma breaks on the row `Handle`
/// creates.
#[test]
fn a_cone_of_a_latch_a_handler_raises_restricts_without_a_tool_error() {
    for ev in ["EvA", "EvZ"] {
        let src = latch_through_a_handler(ev, "forbidden(Order, Order.raised(EvB)).lemma()");
        let (code, _, stderr) = run_on_source(
            &format!("latch-triggered-{ev}"),
            &src,
            &["check", "--instance-count", "2"],
        );
        assert!(!stderr.contains("tool error"), "{ev}: {stderr}");
        assert_eq!(code, Some(1), "{ev}: {stderr}");
        assert!(
            stderr.contains(
                "error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: multi-entity forbidden state is reachable across [Order]: Order.raised(EvB) witnessed by Order[2](status=done)"
            ),
            "{ev}: {stderr}"
        );
    }
}

/// A raise sets the latch on the raiser's own rows and never on its `Triggered` row (D11 of
/// docs/theory/semantics.md): the row the first event was raised on is paid and `Handle`
/// creates a done row, so no paid row carries `EvB`'s latch, whichever event has the lesser
/// id. When the build's order decided it, `EvA` broke the lemma and `EvZ` held it.
#[test]
fn a_raise_never_latches_the_raiser_s_triggered_row() {
    for ev in ["EvA", "EvZ"] {
        let src = latch_through_a_handler(
            ev,
            "forbidden(Order, Order.raised(EvB), Order.status == paid).lemma()",
        );
        for command in [
            &["check", "--instance-count", "2"][..],
            &["verify", "--instance-count", "2"],
        ] {
            let (code, stdout, stderr) = run_on_source(&format!("latch-order-{ev}"), &src, command);
            assert_eq!(code, Some(0), "{ev} {command:?}: {stdout}{stderr}");
            assert!(!stderr.contains("error["), "{ev} {command:?}: {stderr}");
        }
    }
}
