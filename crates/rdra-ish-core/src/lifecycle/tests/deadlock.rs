//! A present instance at a state with a way out, from which no path moves it, is a deadlock:
//! an error, or a warning when only the instance bound blocks the way out.

use std::collections::BTreeSet;

use super::cone::{load, SAMPLES};
use super::witness::final_values;
use super::*;
use crate::lifecycle::{Blocked, GuardWhy, ModelRef, Need, ParamRole, Severity, Target, Value};

const DEADLOCK: &str = "samples/formal-verification/deadlock.rdra";

fn deadlocks(diags: &[Diag]) -> Vec<&StateDiag> {
    diags
        .iter()
        .map(|d| &d.diag)
        .filter(|d| matches!(d, StateDiag::Deadlock { .. }))
        .collect()
}

/// On every sample at `Bounds::STATES`, the deadlocks are the ones the samples explain.
#[test]
fn only_the_explained_samples_deadlock() {
    let mut found = Vec::new();
    for sample in SAMPLES {
        let report =
            super::super::derive_states(&load(sample), &Scope::ALL, Caps::for_instances(1));
        for d in deadlocks(&report.diags) {
            found.push((*sample, d.name(&[]), d.severity()));
        }
    }
    assert_eq!(
        found,
        [
            (
                DEADLOCK,
                "Deadlock_Order_status_paid".to_string(),
                Severity::Error
            ),
            (
                "samples/formal-verification/unwitnessed_state.rdra",
                "Deadlock_Order_status_shipped".to_string(),
                Severity::Error
            ),
        ]
    );
}

/// Each deadlock's trace ends in a state where the stuck instance holds the stuck state.
#[test]
fn every_deadlock_trace_ends_at_its_state() {
    let mut checked = 0;
    for sample in SAMPLES {
        let report =
            super::super::derive_states(&load(sample), &Scope::ALL, Caps::for_instances(1));
        for d in deadlocks(&report.diags) {
            let StateDiag::Deadlock {
                column,
                value,
                at,
                trace,
                ..
            } = d
            else {
                unreachable!()
            };
            let held = final_values(trace);
            assert_eq!(
                held[&(at.entity.clone(), at.slot)].get(column),
                Some(value),
                "{sample}: {d}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
}

/// The sample's paid Order: one error with its name, a shortest path, and the one way out
/// with the guard that never holds while the Order is stuck.
#[test]
fn a_paid_order_that_ship_never_leaves_is_one_error() {
    let model = sample_model(DEADLOCK);
    let d = derive(&model);
    let found = deadlocks(&d.diags);
    assert_eq!(found.len(), 1, "{found:?}");
    let diag = found[0];
    assert_eq!(diag.severity(), Severity::Error);
    assert_eq!(
        diag.to_string(),
        "deadlock: Order#1 stays at status = paid forever, and paid is not an end state"
    );
    let StateDiag::Deadlock { exits, trace, .. } = diag else {
        unreachable!()
    };
    let steps: Vec<&str> = trace.steps.iter().map(|s| s.action.as_str()).collect();
    assert_eq!(steps, ["Place", "Pay"]);
    assert_eq!(exits.len(), 1, "{exits:?}");
    assert_eq!(exits[0].action, "Ship");
    assert_eq!(exits[0].to.as_deref(), Some("shipped"));
    assert_eq!(exits[0].site.fact, ModelRef::Transition(1));
    let (packed, _) = model
        .conditions
        .iter()
        .find(|(_, c)| c.id == "Packed")
        .unwrap();
    let Blocked::Guards(guards) = &exits[0].why else {
        panic!("{:?}", exits[0].why)
    };
    let whys: Vec<GuardWhy> = guards.iter().map(|(why, _)| *why).collect();
    assert_eq!(
        whys,
        [GuardWhy::Condition {
            cond: packed,
            later: None
        }]
    );
    assert!(d.has("Order", |x| matches!(x, StateDiag::Deadlock { .. })));
}

/// A run whose pool has no room left for the predecessors finds the same deadlocks, traces and
/// states that leave as one with room: the reader sweeps the run's own moves instead
/// (`leave_sweeping`), and holds nothing more against `--memory`.
#[test]
fn a_full_pool_reads_the_same_deadlocks_without_the_predecessors() {
    use crate::memory::{Charge, MemoryPool, MemorySize};
    let two = Bounds::uniform(std::num::NonZeroU8::new(2).unwrap(), 3);
    let models = [
        sample_model(DEADLOCK),
        sample_model("samples/formal-verification/unwitnessed_state.rdra"),
        model_from(RETRY),
        model_from(BUSY),
        model_from(SEALED),
        model_from(RESEALED),
    ];
    let mut stuck = 0;
    for model in &models {
        let ts = TransitionSystem::build(model, two.clone(), &Scope::ALL).ts;
        let roomy = ts.clone().run(Caps::VERIFY);
        let pool = MemoryPool::for_command(MemorySize::gib(20), "--memory");
        let full = ts.clone().run(Caps::VERIFY.charged_to(pool));
        assert!(full.complete);
        let _rest = Charge::hold(pool, pool.left()).expect("what the pool has left");
        assert!(full.graph().hold(1).is_none(), "the pool has no room left");
        for e in ts.entity_ids() {
            let want = ts.state_model_findings(e, &roomy.graph());
            let got = ts.state_model_findings(e, &full.graph());
            stuck += (got.deadlocks.iter())
                .filter(|d| matches!(d.progress, crate::lifecycle::Progress::Stuck { .. }))
                .count();
            assert_eq!(got, want);
        }
    }
    assert!(stuck > 0, "some instance is stuck");
}

/// A paid Order leaves paid only once Seal has sealed its box: the states with the box open
/// leave by a path through another state at paid, not by a move of their own.
const SEALED: &str = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  box: Enum(open, sealed) @default(open)
}
usecase Place "注文確定"
usecase Pay "支払い"
usecase Seal "封緘"
usecase Ship "発送"
creates(Place, Order)
updates(Pay, Order)
updates(Seal, Order)
updates(Ship, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Seal, Order.box, open -> sealed)
transitions(Ship, Order.status, paid -> shipped)
condition Sealed "封緘済み"
holds(Sealed, Order.box == sealed)
applies_to(Sealed, Ship)
"#;

/// The box starts sealed and Unseal opens it: a paid Order with its box open, found after the
/// sealed one, leaves paid only through it, by Reseal. A sweep from the last state to the
/// first meets the open one before the sealed one is marked, so it takes a second sweep.
const RESEALED: &str = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  box: Enum(sealed, open) @default(sealed)
}
usecase Place "注文確定"
usecase Pay "支払い"
usecase Unseal "開封"
usecase Reseal "再封緘"
usecase Ship "発送"
creates(Place, Order)
updates(Pay, Order)
updates(Unseal, Order)
updates(Reseal, Order)
updates(Ship, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Unseal, Order.box, sealed -> open)
transitions(Reseal, Order.box, open -> sealed)
transitions(Ship, Order.status, paid -> shipped)
condition Sealed "封緘済み"
holds(Sealed, Order.box == sealed)
applies_to(Sealed, Ship)
"#;

/// RetryPayment leaves awaiting_retry, and it needs a new Payment. At one instance per
/// entity the failed Payment holds the only slot: a warning, since the model cannot fix the
/// bound. At two instances two failed Orders take both slots, and that is a warning too.
pub(super) const RETRY: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, awaiting_retry, paid) @default(pending) }
entity Payment "決済" { id: Int @pk  status: Enum(failed, captured) @default(failed) }
relate(Payment, Order, N:1)
usecase Place "注文確定"
usecase Pay "支払い"
usecase Fail "決済失敗"
usecase RetryPayment "再決済"
creates(Place, Order)
updates(Pay, Order)
updates(Fail, Order)
creates(Fail, Payment)
updates(RetryPayment, Order)
creates(RetryPayment, Payment)
transitions(Pay, Order.status, pending -> paid)
transitions(Fail, Order.status, pending -> awaiting_retry)
transitions(RetryPayment, Order.status, awaiting_retry -> paid)
condition Unsettled "未決済"
holds(Unsettled, Payment.status == failed)
applies_to(Unsettled, RetryPayment)
"#;

#[test]
fn a_way_out_blocked_only_by_the_instance_bound_is_a_warning() {
    let model = model_from(RETRY);
    let report = super::super::derive_states(&model, &Scope::ALL, Caps::for_instances(1));
    let found = deadlocks(&report.diags);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].severity(), Severity::Warning);
    assert_eq!(
        found[0].to_string(),
        "deadlock at the bound: Order#1 stays at status = awaiting_retry forever; RetryPayment needs a free Payment slot within the instance bound"
    );
    let StateDiag::Deadlock { exits, .. } = found[0] else {
        unreachable!()
    };
    assert_eq!(
        exits[0].why,
        Blocked::Crowded(vec![Need {
            entity: "Payment".to_string(),
            role: ParamRole::New,
            via_api: None,
        }])
    );
    assert!(!report.has_errors(), "{:?}", report.diags);

    let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
    let run = built.ts.explore_targets(&built.ts.targets(), Caps::VERIFY);
    let found = deadlocks(run.verdicts());
    assert!(
        !found.is_empty() && found.iter().all(|d| d.severity() == Severity::Warning),
        "{found:?}"
    );
}

#[test]
fn a_free_slot_must_enable_the_same_step_including_its_post_guards() {
    for guard in [
        "Order.status == paid, Payment.status == failed",
        "Payment.status == captured",
    ] {
        let src = RETRY.replace("Payment.status == failed", guard);
        let report =
            super::super::derive_states(&model_from(&src), &Scope::ALL, Caps::for_instances(1));
        let found = deadlocks(&report.diags);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity(), Severity::Error, "{guard}");
        let StateDiag::Deadlock { exits, .. } = found[0] else {
            unreachable!()
        };
        assert!(
            matches!(&exits[0].why, Blocked::Guards(gs) if !gs.is_empty()),
            "{exits:?}"
        );
    }
}

const BUSY: &str = r#"
entity Order "Order" { id: Int @pk status: Enum(open, done) @default(open) ok: Bool @default(false) }
entity Payment "Payment" { id: Int @pk valid: Bool @default(true) }
relate(Payment, Order, N:1)
usecase Busy "Busy"
usecase Denied "Denied"
usecase Good "Good"
usecase Finish "Finish"
creates(Busy, Order)
creates(Busy, Payment)
sets(Busy, Order.ok == true)
creates(Denied, Order)
creates(Good, Order)
sets(Good, Order.ok == true)
creates(Finish, Payment)
transitions(Finish, Order.status, open -> done)
condition Ready "Ready"
holds(Ready, Order.ok == true, Payment.valid == true)
applies_to(Ready, Finish)
"#;

fn check_open(src: &str, bounds: Bounds, severity: Severity, last: &str) {
    use crate::lifecycle::{symbolic, Checks, Progress, StateModelFindings};
    let ts = system_from(src, bounds);
    let order = ent(&ts, "Order");
    let caps = Caps::VERIFY.without_views();
    let plain = ts.clone().run(caps);
    let set = symbolic::decide(
        &ts,
        &ts,
        caps,
        &Checks::none(),
        &[Target::Entity(order)],
        false,
    )
    .expect("the MDD reader decides this cone directly");
    let check = |findings: &StateModelFindings, explicit: bool| {
        let [one] = findings.deadlocks.as_slice() else {
            panic!("{findings:?}")
        };
        let Progress::Stuck { at, diag } = &one.progress else {
            panic!("{one:?}")
        };
        assert_eq!(diag.severity(), severity, "{diag:?}");
        let trace = if explicit {
            plain.trace_to(*at).unwrap()
        } else {
            diag.trace().unwrap().clone()
        };
        assert_eq!(trace.steps.last().unwrap().action, last, "{trace:?}");
    };
    check(&ts.state_model_findings(order, &plain.graph()), true);
    check(&set.entities[0].1, false);
}

#[test]
fn an_exit_that_runs_elsewhere_is_not_a_boundary_exit_on_a_denied_row() {
    let src = BUSY.replace("sets(Busy, Order.ok == true)", "").replace(
        "creates(Denied, Order)",
        "creates(Denied, Order)\nsets(Denied, Order.status == done)",
    );
    check_open(&src, Bounds::STATES, Severity::Error, "Busy");
}

#[test]
fn a_boundary_deadlock_never_hides_a_permanent_one() {
    for name in ["Busy", "ZBusy"] {
        let src = BUSY.replace("Busy", name).replace("\"ZBusy\"", "\"Busy\"");
        check_open(&src, Bounds::STATES, Severity::Error, "Denied");
    }
    let mut bounds = Bounds::VERIFY;
    bounds
        .per_entity
        .insert("Payment".into(), std::num::NonZeroU8::MIN);
    check_open(BUSY, bounds, Severity::Error, "Denied");
}

#[test]
fn a_longer_path_to_a_permanent_deadlock_wins_over_a_shorter_warning() {
    let src = BUSY.replace(
        "creates(Denied, Order)",
        "updates(Denied, Order)\nsets(Denied, Order.ok == false)",
    );
    check_open(&src, Bounds::STATES, Severity::Error, "Denied");
}

#[test]
fn a_stuck_row_can_reach_a_boundary_exit_in_a_later_state() {
    let src = BUSY.replace("sets(Busy, Order.ok == true)", "").replace(
        "creates(Denied, Order)",
        "updates(Denied, Order)\nsets(Denied, Order.ok == true)",
    );
    check_open(&src, Bounds::STATES, Severity::Warning, "Busy");
}

/// RETRY with the Payment created through an API: the bound names the API that makes
/// RetryPayment a creator of Payment.
pub(super) fn retry_via_api() -> String {
    RETRY
        .replace("updates(RetryPayment, Order)\n", "")
        .replace(
            "creates(RetryPayment, Payment)",
            "api PaymentApi \"決済API\"\ninvokes(RetryPayment, PaymentApi)\nupdates(PaymentApi, Order)\ncreates(PaymentApi, Payment)",
        )
}

#[test]
fn a_way_out_blocked_by_a_slot_an_api_creates_names_the_api() {
    let model = model_from(&retry_via_api());
    let report = super::super::derive_states(&model, &Scope::ALL, Caps::for_instances(1));
    let found = deadlocks(&report.diags);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].to_string(),
        "deadlock at the bound: Order#1 stays at status = awaiting_retry forever; RetryPayment needs a free Payment slot within the instance bound; RetryPayment creates Payment via api 'PaymentApi'"
    );
}

/// Toggle flips the Order's light forever, so every reachable state has a move that changes
/// it: no state is stuck as a whole. The Order still never leaves paid, and that is the
/// deadlock.
#[test]
fn a_loop_that_always_runs_does_not_hide_a_stuck_instance() {
    let src = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  light: Enum(off, on) @default(off)
}
usecase Place "注文確定"
usecase Pay "支払い"
usecase Ship "発送"
usecase Toggle "点灯切替"
creates(Place, Order)
updates(Pay, Order)
updates(Ship, Order)
updates(Toggle, Order)
transitions(Pay, Order.status, pending -> paid)
transitions(Ship, Order.status, paid -> shipped)
transitions(Toggle, Order.light, off -> on)
transitions(Toggle, Order.light, on -> off)
condition Packed "梱包済み"
holds(Packed, Order.status == pending)
applies_to(Packed, Ship)
"#;
    let model = model_from(src);
    let built = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL);
    let ts = &built.ts;
    let run = ts.explore_targets(&ts.targets(), Caps::for_instances(1));
    let order = ts.local_entity(model.entities.keys().next().unwrap());
    let g = run.cone_of(Target::Entity(order)).run.graph();
    let mut moves = vec![false; g.states.len()];
    for (from, to, _) in g.edges() {
        moves[from as usize] |= from != to;
    }
    assert!(moves.iter().all(|m| *m), "every reachable state has a move");
    let names: Vec<String> = deadlocks(run.verdicts())
        .iter()
        .map(|d| d.name(&[]))
        .collect();
    assert_eq!(names, ["Deadlock_Order_status_paid"]);
}

/// `@end(paid)` declares that an Order may stay paid, so the sample's deadlock is gone and
/// paid no longer carries a deadlock check; the other states keep theirs.
#[test]
fn an_end_value_is_no_deadlock() {
    let src = std::fs::read_to_string(repo_root().join(DEADLOCK))
        .expect("sample readable")
        .replace(
            "status: Enum(pending, paid, shipped) @default(pending)",
            "status: Enum(pending, paid, shipped) @default(pending) @end(paid)",
        );
    let model = model_from(&src);
    let d = derive(&model);
    assert!(deadlocks(&d.diags).is_empty(), "{:?}", deadlocks(&d.diags));

    let built = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL);
    let order = ent(&built.ts, "Order");
    let checks: Vec<(String, Option<String>)> = built
        .ts
        .state_model_states(order)
        .into_iter()
        .map(|s| (built.ts.value_text(s.var, s.value), s.deadlock))
        .collect();
    assert_eq!(
        checks,
        [
            (
                "pending".to_string(),
                Some("Deadlock_Order_status_pending".to_string())
            ),
            ("paid".to_string(), None),
            ("shipped".to_string(), None),
        ]
    );
}

/// A `@null` lifecycle column starts null without a default, and its null is no state of the
/// state model, which keeps the declared values a `transitions` arm or a start names (#359).
#[test]
fn the_null_of_a_nullable_lifecycle_column_is_no_state() {
    let model = model_from(
        r#"
entity Doc "文書" { id: Int @pk  status: Enum(draft, done) @null }
usecase Write "作成"
usecase Finish "完了"
creates(Write, Doc)
transitions(Finish, Doc.status, draft -> done)
"#,
    );
    let built = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL);
    let doc = built.ts.entity_ids().next().expect("Doc");
    let states: Vec<String> = built
        .ts
        .state_model_states(doc)
        .into_iter()
        .map(|s| built.ts.value_text(s.var, s.value))
        .collect();
    assert_eq!(states, ["draft", "done"]);
    let d = derive(&model);
    assert_eq!(d.rows("Doc"), vec!["status=null"]);
}

/// The `Cert` stock of issue #116: free waits for an Account to take it, and every Account
/// may be deleted first, so free is a state to stay at by design.
#[test]
fn a_stock_row_may_wait_at_a_declared_end() {
    let src = |cert: &str| {
        format!(
            r#"
entity Account "Account" {{
  id: Int @pk
  status: Enum(registered, allocated, deleted) @default(registered)
}}
entity Cert "Cert" {{
  id: Int @pk
  {cert}
}}
usecase Create "Create"
usecase Allocate "Allocate"
usecase Delete "Delete"
creates(Create, Account)
updates(Allocate, Account)
updates(Allocate, Cert)
transitions(Allocate, Account.status, registered -> allocated)
transitions(Allocate, Cert.status, free -> used)
updates(Delete, Account)
transitions(Delete, Account.status, (registered, allocated) -> deleted)
"#
        )
    };
    let stuck = derive_src(&src("status: Enum(free, used) @default(free)"));
    let names: Vec<String> = deadlocks(&stuck.diags)
        .iter()
        .map(|d| d.name(&[]))
        .collect();
    assert_eq!(names, ["Deadlock_Cert_status_free"]);
    let declared = derive_src(&src("status: Enum(free, used) @default(free) @end(free)"));
    assert!(deadlocks(&declared.diags).is_empty());
}

/// Each Acquire takes the next token, so a Lock is stuck at `free` only where the token
/// reached the top of the Int range: a number the bound lacks, not a missing way out.
const LOCK: &str = r#"
entity Lock "ロック" { id: Int @pk  state: Enum(free, held) @default(free)  token: Int @default(0) }
usecase Open "開設"
usecase Acquire "取得"
usecase Release "解放"
creates(Open, Lock)
updates(Acquire, Lock)
updates(Release, Lock)
transitions(Acquire, Lock.state, free -> held)
transitions(Release, Lock.state, held -> free)
sets(Acquire, Lock.token == Lock.token + 1)
"#;

/// Expire waits until the time is past `until`, and the clock stops at the top of the range.
const LEASE: &str = r#"
entity Lease "リース" { id: Int @pk  state: Enum(live, expired) @default(live)  until: DateTime }
usecase Grant "付与"
usecase Expire "失効"
creates(Grant, Lease)
chooses(Grant, Lease.until)
transitions(Expire, Lease.state, live -> expired)
condition Past "期限切れ"
holds(Past, Lease.until < now)
applies_to(Past, Expire)
"#;

/// Expire waits for the fixed grace of 3 to end, which the range holds, on a lease the caller
/// opened as blocked: no later time or larger number opens it.
const BLOCKED_LEASE: &str = r#"
entity Lease "リース" { id: Int @pk  state: Enum(live, expired) @default(live)  until: DateTime  held: Bool @default(true) }
usecase Grant "付与"
usecase Expire "失効"
creates(Grant, Lease)
chooses(Grant, Lease.until)
transitions(Expire, Lease.state, live -> expired)
condition Past "期限切れ"
holds(Past, Lease.until < now, Lease.held == false)
applies_to(Past, Expire)
"#;

fn deadlocks_at_one_row(src: &str) -> Vec<(Severity, String)> {
    let report = super::super::derive_states(&model_from(src), &Scope::ALL, Caps::for_instances(1));
    (deadlocks(&report.diags).into_iter())
        .map(|d| (d.severity(), d.to_string()))
        .collect()
}

/// Credit adds the amount to a balance that may be at the top of the range already.
const CREDIT: &str = r#"
entity Account "口座" { id: Int @pk  balance: Int }
entity Transfer "振込" { id: Int @pk  state: Enum(sent, posted) @default(sent)  amount: Int }
relate(Transfer, Account, N:1)
usecase Open "開設"
usecase Send "送金"
usecase Credit "入金"
creates(Open, Account)
chooses(Open, Account.balance)
creates(Send, Transfer)
chooses(Send, Transfer.amount)
updates(Credit, Account)
transitions(Credit, Transfer.state, sent -> posted)
sets(Credit, Account.balance == Account.balance + Transfer.amount)
"#;

/// Charge writes a calculated number, up to 25 where the range ends at 5.
const CHARGE: &str = r#"
entity Bill "請求" {
  id: Int @pk
  state: Enum(open, done) @default(open)
  qty: Int
  price: Int
  amount: Int @derived(qty * price)
  charged: Int @default(0)
}
usecase Write "作成"
usecase Charge "請求"
creates(Write, Bill)
chooses(Write, Bill.qty)
chooses(Write, Bill.price)
transitions(Charge, Bill.state, open -> done)
sets(Charge, Bill.charged == Bill.amount)
"#;

#[test]
fn a_way_out_blocked_only_by_the_int_range_is_a_warning() {
    let added = CHARGE.replace("== Bill.amount", "== Bill.charged + Bill.amount");
    for (src, stuck) in [
        (CREDIT, "Transfer#1 stays at state = sent forever; Credit"),
        (LOCK, "Lock#1 stays at state = free forever; Acquire"),
        (LEASE, "Lease#1 stays at state = live forever; Expire"),
        (CHARGE, "Bill#1 stays at state = open forever; Charge"),
        (&added, "Bill#1 stays at state = open forever; Charge"),
    ] {
        let text = format!(
            "deadlock at the bound: {stuck} needs a number above 5, the top of the Int bound"
        );
        assert_eq!(deadlocks_at_one_row(src), [(Severity::Warning, text)]);
    }
}

#[test]
fn a_way_out_no_larger_number_opens_stays_an_error() {
    // The column has a top of its own.
    let ranged = CHARGE.replace("@default(0)", "@default(0) @range(0..4)");
    for src in [BLOCKED_LEASE, &ranged] {
        let found = deadlocks_at_one_row(src);
        assert!(matches!(&found[..], [(Severity::Error, _)]), "{found:?}");
    }
}

#[test]
fn both_engines_find_the_int_range_deadlock_at_the_same_severity() {
    let bounds = Bounds::uniform(std::num::NonZeroU8::MIN, 2);
    let lock =
        (LOCK.replace("Lock", "Order")).replace("@default(free)", "@default(free) @end(held)");
    check_open(&lock, bounds.clone(), Severity::Warning, "Release");
    let credit = CREDIT.replace("Transfer", "Order");
    check_open(&credit, bounds, Severity::Warning, "Send");
}

/// Another reviewer than the author approves, and at one Reviewer row the author is the only
/// one: Hire would bring another, had it a slot.
const FOUR_EYES: &str = r#"
entity Reviewer "査読者" { id: Int @pk }
entity Order "稟議" { id: Int @pk  status: Enum(open, passed) @default(open)  author_id: Int }
relate(Order, Reviewer, N:1).role(author).key(author_id)
relate(Order, Reviewer, N:1).optional().role(approver)
usecase Hire "採用"
usecase Draft "起案"
usecase Pass "承認"
creates(Hire, Reviewer)
creates(Draft, Order)
transitions(Pass, Order.status, open -> passed)
links(Pass, Order, Reviewer).role(approver)
condition Another "起案者以外"
holds(Another, Reviewer.id != Order.author_id)
applies_to(Another, Pass)
"#;

#[test]
fn a_way_out_that_needs_one_more_row_is_at_the_bound() {
    let text = "deadlock at the bound: Order#1 stays at status = open forever; Pass needs another Reviewer, and Hire needs a free Reviewer slot within the instance bound";
    assert_eq!(
        deadlocks_at_one_row(FOUR_EYES),
        [(Severity::Warning, text.to_string())]
    );
    // The MDD reader leaves a cone where a use case never runs to the BFS, so an order with no
    // author gives Pass a state to run in.
    let src = (FOUR_EYES.replace("author_id: Int }", "author_id: Int @null }"))
        .replace("N:1).role(author)", "N:1).optional().role(author)")
        .replace(
            "creates(Draft, Order)",
            "creates(Draft, Order)\nlinks(Draft, Order, Reviewer).role(author)\nusecase Import \"取込\"\ncreates(Import, Order)",
        );
    let one = Bounds::uniform(std::num::NonZeroU8::MIN, 5);
    check_open(&src, one, Severity::Warning, "Draft");
}

/// With no use case that creates a Reviewer, no bound brings another one.
#[test]
fn a_way_out_that_needs_a_row_nothing_creates_stays_an_error() {
    let src = FOUR_EYES
        .replace("usecase Hire \"採用\"\n", "")
        .replace("creates(Hire, Reviewer)\n", "");
    let found = deadlocks_at_one_row(&src);
    assert!(matches!(&found[..], [(Severity::Error, _)]), "{found:?}");
}

/// A contract is signed once its lines add up to the amount left.
const LINES: &str = r#"
entity Contract "契約" { id: Int @pk  status: Enum(drafting, signed) @default(drafting)  left: Int }
entity Line "明細" { id: Int @pk  amount: Int @range(1..*) }
relate(Line, Contract, N:1)
usecase Draft "起案"
usecase AddLine "明細を足す"
usecase Sign "締結"
creates(Draft, Contract)
chooses(Draft, Contract.left)
creates(AddLine, Line)
chooses(AddLine, Line.amount)
updates(AddLine, Contract)
sets(AddLine, Contract.left == Contract.left - Line.amount)
transitions(Sign, Contract.status, drafting -> signed)
condition AddsUp "合計が合う"
holds(AddsUp, Contract.left == 0)
applies_to(AddsUp, Sign)
"#;

/// The way out reads a number of the parent, not the child rows: one more row still opens it.
#[test]
fn a_way_out_that_needs_a_number_one_more_row_gives_is_at_the_bound() {
    let text = "deadlock at the bound: Contract#1 stays at status = drafting forever; Sign needs another Line, and AddLine needs a free Line slot within the instance bound";
    assert_eq!(
        deadlocks_at_one_row(LINES),
        [(Severity::Warning, text.to_string())]
    );
    // Lines that raise the number take it no nearer to zero, however many there are.
    let away = LINES.replace("left - Line.amount", "left + Line.amount");
    let found = deadlocks_at_one_row(&away);
    assert!(matches!(&found[..], [(Severity::Error, _)]), "{found:?}");
}

/// An order needs two estimates of its own, and `Drop` deletes one for good: its slot is taken
/// from then on, as a present row's is.
const TWO_ESTIMATES: &str = r#"
entity Order "請求" { id: Int @pk  status: Enum(open, done) @default(open) }
entity Estimate "見積" { id: Int @pk }
relate(Estimate, Order, N:1)
usecase File "請求登録"
usecase AddEstimate "見積追加"
usecase Drop "見積取消"
usecase Assess "査定"
creates(File, Order)
creates(AddEstimate, Estimate)
updates(AddEstimate, Order)
deletes(Drop, Estimate)
transitions(Assess, Order.status, open -> done)
condition Two "見積が2件以上"
holds(Two, Order.status == open).at_least(2, Estimate)
applies_to(Two, Assess)
"#;

/// With both slots gone to one order, one more slot gives the other a single estimate, so its
/// deadlock is permanent: not only at the bound, however few states a test of the bound sees.
#[test]
fn a_deleted_rows_slot_is_not_free_at_a_wider_bound() {
    check_open(TWO_ESTIMATES, Bounds::VERIFY, Severity::Error, "File");
}

/// Close creates a report by its first api and another by its second, which closes the ticket.
/// Once the reports are full, a ticket whose own Close has not begun lacks room for the first,
/// and one whose Close has begun lacks room for the second.
const TWO_REPORTS: &str = r#"
entity Ticket "チケット" { status: Enum(open, closed) @default(open) }
entity Report "報告" { }
usecase Close "閉じる"
api Draft "下書き"
api Send "送付"
invokes(Close, Draft)
invokes(Close, Send)
creates(Draft, Report)
creates(Send, Report)
updates(Send, Ticket)
transitions(Close, Ticket.status, open -> closed)
usecase Note "記録"
creates(Note, Report)
"#;

/// The states a stuck instance stays in can lack different bounds, and the engines list them in
/// different orders. The reason once was that of the first state listed.
#[test]
fn what_blocks_a_way_out_does_not_depend_on_the_order_of_the_states() {
    let bounds = Bounds::uniform(std::num::NonZeroU8::MIN, 1);
    let ts = TransitionSystem::build(&model_from(TWO_REPORTS), bounds, &Scope::ALL).ts;
    let run = ts.clone().run(Caps::for_instances(1));
    assert!(run.complete);
    let e = (ts.entity_ids().find(|&e| ts.entity(e).id == "Ticket")).expect("the ticket");
    let exists = ts.entity(e).exists;
    let mut firsts = BTreeSet::new();
    let mut stuck = 0;
    for (var, value, exits) in ts.open_states(e, &ts.state_model_values(e)) {
        for at in 0..run.states.len() as u32 {
            let held: Vec<_> = (run.graph().reach_from(at).iter())
                .map(|&i| run.states.at(i as usize))
                .collect();
            if !(held.iter())
                .all(|s| s.get(&ts, exists, 0) == Value::PRESENT && s.get(&ts, var, 0) == value)
            {
                continue;
            }
            stuck += 1;
            let whole = ts.deadlock(e, var, value, 0, &exits, &held);
            for k in 0..held.len() {
                let mut turned = held.clone();
                turned.rotate_left(k);
                assert_eq!(ts.deadlock(e, var, value, 0, &exits, &turned), whole);
                let alone = ts.deadlock(e, var, value, 0, &exits, &turned[..1]);
                firsts.insert(alone.to_string());
            }
        }
    }
    assert!(stuck > 0);
    assert!(firsts.len() > 1, "the states lack one bound: {firsts:?}");
}

/// Exit needs an ok note, room for a report, and one more on the count. Spoil leaves the ticket
/// stuck for want of another note. Fill goes on from there to a state with an ok note, where the
/// report's slot is taken and the count is at the top of its range. Read keeps the reports in the
/// ticket's cone.
const TWO_BOUNDS_LATER: &str = r#"
entity Ticket "チケット" { id: Int @pk  status: Enum(open, closed) @default(open)  n: Int @default(0)  read: Bool @default(false) }
entity Report "報告" { id: Int @pk  st: Enum(draft, final) @default(draft) }
entity Note "メモ" { id: Int @pk  ok: Bool @default(true) }
relate(Report, Ticket, N:1)
relate(Note, Ticket, N:1)
usecase Open "開く"
creates(Open, Ticket)
usecase Write "書く"
creates(Write, Note)
condition Fine "よい"
holds(Fine, Note.ok == true)
condition Spoilt "悪い"
holds(Spoilt, Note.ok == false)
usecase Exit "閉じる"
updates(Exit, Ticket)
creates(Exit, Report)
sets(Exit, Ticket.n == Ticket.n + 1)
transitions(Exit, Ticket.status, open -> closed)
applies_to(Fine, Exit)
usecase Spoil "汚す"
updates(Spoil, Note)
sets(Spoil, Note.ok == false)
usecase Fill "埋める"
updates(Fill, Ticket)
creates(Fill, Report)
updates(Fill, Note)
sets(Fill, Note.ok == true)
sets(Fill, Ticket.n == Ticket.n + 1)
applies_to(Spoilt, Fill)
usecase Finish "仕上げる"
transitions(Finish, Report.st, draft -> final)
condition Final "仕上がった"
holds(Final, Report.st == final)
usecase Read "読む"
updates(Read, Ticket)
sets(Read, Ticket.read == true)
applies_to(Final, Read)
"#;

/// A wider Int range alone does not free the state after Fill, so it is not the reason named
/// while a state before it lacks one bound alone.
#[test]
fn a_state_that_lacks_two_bounds_gives_the_reason_only_where_none_lacks_one() {
    let bounds = Bounds::uniform(std::num::NonZeroU8::MIN, 1);
    let model = model_from(TWO_BOUNDS_LATER);
    let caps = Caps::for_instances(1);
    let (report, _) = super::super::states::derive_states_built(
        &model,
        &Scope::ALL,
        bounds,
        caps,
        super::super::Rows::Listed,
    );
    let found: Vec<String> = (deadlocks(&report.diags).into_iter())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        found,
        ["deadlock at the bound: Ticket#1 stays at status = open forever; Exit needs another Note, and Write needs a free Note slot within the instance bound"]
    );
}
