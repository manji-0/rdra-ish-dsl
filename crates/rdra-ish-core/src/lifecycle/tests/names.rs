//! Every finding has a name that `error[<name>]:` can carry and the sample headers can match.

use super::{model_from, system_from};
use crate::lifecycle::trace::{Inst, Trace};
use crate::lifecycle::types::{ActionOrigin, InvText, LtlKind, ModelRef, Site};
use crate::lifecycle::{
    Blocked, Bounds, CapGrowth, Exit, Loop, RangeLeftOut, Scope, StateDiag, TransitionSystem,
    UnmetPremise,
};

/// One value of each variant, with key fields that hold characters a name cannot.
fn one_of_each() -> Vec<StateDiag> {
    let site = || Site::bare(ModelRef::EntityInvariant(0));
    let all = vec![
        StateDiag::UnreachableEnumVariant {
            column: "status".into(),
            variant: "paid".into(),
        },
        StateDiag::ConflictingEffects {
            usecase: "Pay".into(),
            column: "status".into(),
            sites: vec![],
        },
        StateDiag::DoubleModeledEnum {
            column: "status".into(),
            usecase: "Pay".into(),
            site: site(),
        },
        StateDiag::NoCreationPath,
        StateDiag::PreExistingChildOfCreatedParent {
            parent: "Order".into(),
            site: site(),
        },
        StateDiag::IdentityStartSlots {
            parent: "Order".into(),
            child_slots: 2,
            parent_slots: 1,
            site: site(),
        },
        StateDiag::DomainTooLarge {
            column: "amount".into(),
            values: 257,
            int: true,
            site: site(),
        },
        StateDiag::CountAboveBound {
            rule: "Quantifier_Claim_0".into(),
            guard: false,
            entity: "Estimate".into(),
            n: 3,
            slots: 2,
            site: site(),
        },
        StateDiag::MinCardOfPreExistingParent {
            child: "Line".into(),
            site: site(),
        },
        StateDiag::MinCardNeedsCreate {
            usecase: "Place".into(),
            child: "Line".into(),
            site: site(),
        },
        StateDiag::RowsCut {
            listed: 1,
            bound: 4,
        },
        StateDiag::PatternCapReached { cap: 1, bound: 4 },
        StateDiag::StateCapReached {
            cap: 1,
            growth: CapGrowth::default(),
        },
        StateDiag::ConstraintViolated {
            name: "Forbidden_Order_0".into(),
            text: InvText::Forbidden("status=paid".into()),
            label: None,
            pattern_desc: "status=paid".into(),
            site: site(),
            trace: Trace::default(),
        },
        StateDiag::AfterAssertViolated {
            name: "AfterAssert_Pay_0".into(),
            anchor: "Pay".into(),
            requireds: "Order.status=paid".into(),
            label: None,
            actual: "Order(status=pending)".into(),
            site: site(),
            trace: Trace::default(),
        },
        StateDiag::PropertyViolated {
            name: "NeverShipped".into(),
            kind: LtlKind::Always,
            instance: vec![Inst {
                entity: "Order".into(),
                slot: 1,
            }],
            witness: 3,
            lasso: Some(Loop::Stutter),
            site: site(),
            trace: Trace::default(),
        },
        StateDiag::GoalUnreachable {
            name: "OrderCanFinish".into(),
            instance: vec![Inst {
                entity: "Order".into(),
                slot: 1,
            }],
            confined: vec!["status = on_hold".into()],
            states: 1,
            site: site(),
            trace: Trace::default(),
            short: None,
        },
        StateDiag::NoWitness {
            entity: "Order".into(),
            column: "status".into(),
            value: "paid".into(),
            into: vec![],
            short: None,
        },
        StateDiag::NeverRuns {
            action: "Pay_2".into(),
            origin: ActionOrigin::Clock,
            site: site(),
            why: Blocked::Together,
            unlinked: vec![],
            short: None,
        },
        StateDiag::Deadlock {
            entity: "Order".into(),
            column: "status".into(),
            value: "paid".into(),
            at: Inst {
                entity: "Order".into(),
                slot: 1,
            },
            exits: vec![Exit {
                action: "Ship".into(),
                origin: ActionOrigin::Clock,
                to: Some("shipped".into()),
                site: site(),
                why: Blocked::Together,
            }],
            trace: Trace::default(),
            short: None,
        },
        StateDiag::AssertOnInertUseCase {
            anchor: "Noop".into(),
            site: site(),
        },
        StateDiag::FairOnInertUseCase {
            property: "Ends".into(),
            usecase: "Noop".into(),
            site: site(),
        },
        StateDiag::GoalMetByDelete {
            property: "Ends".into(),
            entity: "Order".into(),
            site: site(),
        },
        StateDiag::IntLiteralOutOfBounds {
            value: -7,
            min: 0,
            max: 5,
            site: site(),
        },
        StateDiag::UnbindableScope {
            constraint: "cross forbidden(Order, Payment)".into(),
            reason: "no relate path".into(),
            site: site(),
        },
        StateDiag::UnbindableCondition {
            condition: "Settled".into(),
            usecase: "Pay".into(),
            reason: "nothing to read".into(),
            site: site(),
        },
        StateDiag::UnboundCopySource {
            usecase: "Register".into(),
            column: "Permit.kind".into(),
            source: "Line.kind".into(),
            reason: "several Line rows".into(),
            site: site(),
        },
        StateDiag::OffsetOnCreatedRow {
            usecase: "Open".into(),
            column: "Counter.n".into(),
            site: site(),
        },
        StateDiag::StartOutsideRange {
            usecase: "Open".into(),
            column: "Counter.n".into(),
            range: "@range(1..9)".into(),
            site: site(),
        },
        StateDiag::RangeNotExplored {
            column: "Counter.n".into(),
            range: "@range(10..20)".into(),
            max: 5,
            left_out: RangeLeftOut::All,
            site: site(),
        },
        StateDiag::ClockTooShort {
            length: "days(90)".into(),
            marks: 5,
            max: 5,
            site: site(),
        },
        StateDiag::MovedDateOrderOnly {
            usecase: Some("Extend".into()),
            column: "Loan.due_on".into(),
            marks: "10 minutes = 1 mark".into(),
            site: site(),
        },
        StateDiag::AmbiguousOwnerLink {
            statement: ".none(Permit)".into(),
            a: "Application".into(),
            b: "Permit".into(),
            roles: "application, renews".into(),
            rewrite: ".none(Permit).role(application)".into(),
            site: site(),
        },
        StateDiag::ContradictoryDrivenComparison {
            usecase: "Pay".into(),
            proposition: "Order.amount > 3".into(),
            driven: true,
            sites: vec![],
        },
        StateDiag::UnwrittenConstrainedVar {
            column: "delivered_at".into(),
            row: None,
            site: site(),
        },
        StateDiag::UnsupportedComparison {
            comparison: "Order.note < 3".into(),
            reason: "not Int".into(),
            site: site(),
        },
        StateDiag::NoSuchMark {
            mark: "Door.in_run(Open)".into(),
            reason: "Open is not split".into(),
            site: site(),
        },
        StateDiag::DerivedColumnRead {
            column: "Audit.score".into(),
            reason: "it reads order_id, a key".into(),
            site: site(),
        },
        StateDiag::ArmNeverTaken {
            action: "Decide".into(),
            column: "Doc.status".into(),
            from: "searched".into(),
            to: "file".into(),
            conditions: vec!["Ready".into()],
            site: site(),
            short: None,
        },
        StateDiag::ValueNeverChosen {
            action: "Draft".into(),
            column: "Notice.scope".into(),
            value: "free".into(),
            conditions: vec!["NotFinal".into()],
            site: site(),
            short: None,
        },
        StateDiag::UnjoinedGuardRead {
            condition: "SettlementSigned".into(),
            usecase: "CompleteClaim".into(),
            entity: "Settlement".into(),
            fix: "add `.along(Claim, ClaimCase, Settlement)`".into(),
            site: site(),
        },
        StateDiag::UnboundAfterRead {
            anchor: "Pay".into(),
            entity: "Desk".into(),
            site: site(),
        },
        StateDiag::AmbiguousAfterRead {
            anchor: "Pay".into(),
            entity: "Desk".into(),
            paths: vec![
                "Open: Order -> Desk".into(),
                "Staffed: Order -> Clerk -> Desk".into(),
            ],
            site: site(),
        },
        StateDiag::DeleteLeavesChildren {
            usecase: "DeleteParent".into(),
            parent: "Parent".into(),
            child: "Child".into(),
            site: site(),
        },
        StateDiag::DeleteLeavesChildKeys {
            usecase: "DeleteParent".into(),
            parent: "Parent".into(),
            child: "Child".into(),
            action: crate::model::RefAction::SetNull,
            site: site(),
        },
        StateDiag::GuardReadsLaterStep {
            condition: "Captured".into(),
            usecase: "Pay".into(),
            entity: "Payment".into(),
            step: 2,
            apis: vec!["PaymentApi".into()],
            site: site(),
        },
        StateDiag::DrivenComparisonColumnWritten {
            usecase: "Restock".into(),
            column: "stock".into(),
            proposition: "Stock.stock < selling".into(),
            drivers: vec!["Sell".into()],
            sites: vec![],
        },
        StateDiag::DefaultOnVariationIgnored {
            column: "method".into(),
            value: "cash".into(),
            created: true,
            site: site(),
        },
        StateDiag::UnjoinedWrite {
            usecase: "Register".into(),
            a: "Account".into(),
            b: "Store".into(),
            path: vec!["Account".into(), "Device".into(), "Store".into()],
            site: site(),
        },
        StateDiag::UnsupportedMany {
            usecase: "PlaceOrder".into(),
            entity: "OrderLine".into(),
            why: "PlaceOrder runs as several transactions".into(),
            site: site(),
        },
        StateDiag::UnsupportedEach {
            usecase: "CancelOrder".into(),
            entity: "OrderLine".into(),
            parent: "Order".into(),
            why: "CancelOrder runs as several transactions".into(),
            site: site(),
        },
        StateDiag::UnsupportedRole {
            usecase: "Settle".into(),
            entity: "Account".into(),
            role: "debit".into(),
            why: "Settle runs as several transactions".into(),
            site: site(),
        },
        StateDiag::UncountedTrigger {
            event: "EvPaid".into(),
            usecase: "Post".into(),
            why: "EvPaid is free".into(),
            site: site(),
        },
        StateDiag::HeldAtBound {
            name: "Inv_Order_0".into(),
            label: None,
            site: site(),
            short: crate::lifecycle::Short {
                column: "Order.fee".into(),
                why: crate::lifecycle::Gap::Alone { number: 500 },
            },
        },
        StateDiag::VacuousRule {
            name: "Inv_Order_0".into(),
            label: None,
            unmet: vec![UnmetPremise::Rows {
                rows: vec!["Order".into()],
                text: "status=void".into(),
            }],
            one_instance: true,
            site: site(),
            short: None,
        },
        StateDiag::LiftFault {
            name: "Forbidden_Order_0".into(),
            site: site(),
            fault: crate::lifecycle::LassoFault::Satisfies,
        },
        StateDiag::TraceFault {
            name: "Deadlock_Order_status_open".into(),
            fault: crate::lifecycle::LassoFault::Satisfies,
        },
        StateDiag::StateTooWide {
            bits: 1 << 33,
            most: u64::from(u32::MAX),
        },
    ];
    // Fails to compile when a variant is added without a value above.
    for d in &all {
        match d {
            StateDiag::UnreachableEnumVariant { .. }
            | StateDiag::ConflictingEffects { .. }
            | StateDiag::DoubleModeledEnum { .. }
            | StateDiag::NoCreationPath
            | StateDiag::PreExistingChildOfCreatedParent { .. }
            | StateDiag::IdentityStartSlots { .. }
            | StateDiag::DomainTooLarge { .. }
            | StateDiag::StateTooWide { .. }
            | StateDiag::CountAboveBound { .. }
            | StateDiag::MinCardOfPreExistingParent { .. }
            | StateDiag::MinCardNeedsCreate { .. }
            | StateDiag::RowsCut { .. }
            | StateDiag::PatternCapReached { .. }
            | StateDiag::StateCapReached { .. }
            | StateDiag::MemoryCapReached { .. }
            | StateDiag::TimeBudgetReached { .. }
            | StateDiag::ConstraintViolated { .. }
            | StateDiag::VacuousRule { .. }
            | StateDiag::HeldAtBound { .. }
            | StateDiag::AfterAssertViolated { .. }
            | StateDiag::LiftFault { .. }
            | StateDiag::TraceFault { .. }
            | StateDiag::PropertyViolated { .. }
            | StateDiag::GoalUnreachable { .. }
            | StateDiag::NoWitness { .. }
            | StateDiag::NeverRuns { .. }
            | StateDiag::ArmNeverTaken { .. }
            | StateDiag::ValueNeverChosen { .. }
            | StateDiag::Deadlock { .. }
            | StateDiag::AssertOnInertUseCase { .. }
            | StateDiag::FairOnInertUseCase { .. }
            | StateDiag::GoalMetByDelete { .. }
            | StateDiag::IntLiteralOutOfBounds { .. }
            | StateDiag::UnbindableScope { .. }
            | StateDiag::UnbindableCondition { .. }
            | StateDiag::UnboundCopySource { .. }
            | StateDiag::OffsetOnCreatedRow { .. }
            | StateDiag::StartOutsideRange { .. }
            | StateDiag::RangeNotExplored { .. }
            | StateDiag::ClockTooShort { .. }
            | StateDiag::MovedDateOrderOnly { .. }
            | StateDiag::AmbiguousOwnerLink { .. }
            | StateDiag::ContradictoryDrivenComparison { .. }
            | StateDiag::UnwrittenConstrainedVar { .. }
            | StateDiag::UnsupportedComparison { .. }
            | StateDiag::NoSuchMark { .. }
            | StateDiag::DerivedColumnRead { .. }
            | StateDiag::UnjoinedGuardRead { .. }
            | StateDiag::UnjoinedWrite { .. }
            | StateDiag::UnsupportedMany { .. }
            | StateDiag::UnsupportedEach { .. }
            | StateDiag::UnsupportedRole { .. }
            | StateDiag::UnboundAfterRead { .. }
            | StateDiag::AmbiguousAfterRead { .. }
            | StateDiag::UnanchoredTrigger { .. }
            | StateDiag::UnjoinedTrigger { .. }
            | StateDiag::TriggerNeverRuns { .. }
            | StateDiag::UncountedTrigger { .. }
            | StateDiag::DeleteLeavesChildren { .. }
            | StateDiag::DeleteLeavesChildKeys { .. }
            | StateDiag::GuardReadsLaterStep { .. }
            | StateDiag::DrivenComparisonColumnWritten { .. }
            | StateDiag::DefaultOnVariationIgnored { .. } => {}
        }
    }
    all
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[test]
fn every_variant_has_a_name_of_word_characters() {
    for d in one_of_each() {
        for entities in [&[][..], &["Order"][..], &["Order", "Payment line"][..]] {
            let name = d.name(entities);
            assert!(is_name(&name), "{name:?} from {d:?}");
        }
    }
}

#[test]
fn names_keep_the_checks_own_names() {
    let names: Vec<String> = one_of_each().iter().map(|d| d.name(&["Order"])).collect();
    for kept in [
        "Forbidden_Order_0",
        "AfterAssert_Pay_0",
        "NeverShipped",
        "Witness_Order_status_paid",
        "Runs_Pay_2",
        "Deadlock_Order_status_paid",
        "DerivedColumnRead_Audit_score",
        "ContradictoryDrivenComparison_Order_Pay_Order_amount___3",
        "StateCapReached_Order",
    ] {
        assert!(names.iter().any(|n| n == kept), "{kept} not in {names:?}");
    }
}

#[test]
fn one_finding_on_two_entity_views_keeps_two_names() {
    let cap = StateDiag::StateCapReached {
        cap: 1,
        growth: CapGrowth::default(),
    };
    assert_eq!(cap.name(&["Order"]), "StateCapReached_Order");
    assert_eq!(cap.name(&["Payment"]), "StateCapReached_Payment");
    assert_eq!(StateDiag::NoCreationPath.name(&[]), "NoCreationPath");
}

fn check_names(src: &str) -> Vec<String> {
    let ts = system_from(src, Bounds::STATES);
    ts.invariants()
        .iter()
        .map(|i| i.name.clone())
        .chain(ts.after_asserts().iter().map(|a| a.name.clone()))
        .collect()
}

/// Ids may hold `_`, so `Check_Cart_Line_qty_0` is both `Cart.Line_qty`'s check and
/// `Cart_Line.qty`'s, and `MinCard_A_B_C` both `A_B`'s key to `C` and `A`'s to `B_C`: the
/// later check takes the next free name, and each finding names one rule.
#[test]
fn a_check_name_an_earlier_check_spells_takes_the_next_free_name() {
    let src = r#"
entity Cart "カート" { id: Int @pk  Line_qty: Int @default("1") @check(Line_qty >= 1) }
entity Cart_Line "明細" { id: Int @pk  qty: Int @default("1") @check(qty >= 1) }
entity A "A" { id: Int @pk }
entity A_B "AB" { id: Int @pk }
entity B_C "BC" { id: Int @pk }
entity C "C" { id: Int @pk }
usecase Make "作成"
creates(Make, Cart)
creates(Make, Cart_Line)
creates(Make, A)
creates(Make, A_B)
creates(Make, B_C)
creates(Make, C)
sets(Make, Cart.Line_qty == 1)
sets(Make, Cart_Line.qty == 1)
relate(A_B, C, 1..*:1)
relate(A, B_C, 1..*:1)
"#;
    let mut names = check_names(src);
    names.sort();
    assert_eq!(
        names,
        [
            "Check_Cart_Line_qty_0",
            "Check_Cart_Line_qty_0_2",
            "MinCard_A_B_C",
            "MinCard_A_B_C_2"
        ]
    );
}

/// A temporal property named like a generated check keeps its id; the check takes the next
/// free name. A use case named like one leaves the check its name: the TLA+ module renames
/// the action, whose name is not promised.
#[test]
fn a_check_name_a_property_spells_takes_the_next_free_name() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
usecase Submit "投入"
usecase Forbidden_Job_1 "開始"
creates(Submit, Job)
transitions(Forbidden_Job_1, Job.status, waiting -> running)
forbidden(Job, status == running)
forbidden(Job, status == waiting)
property Forbidden_Job_0 "作業は待つ"
  always(Job.status == waiting)
"#;
    assert_eq!(check_names(src), ["Forbidden_Job_0_2", "Forbidden_Job_1"]);
    let ts = system_from(src, Bounds::STATES);
    assert_eq!(ts.properties()[0].name, "Forbidden_Job_0");
    assert!(ts.actions().iter().any(|a| a.name == "Forbidden_Job_1"));
}

/// A use case named like a check leaves the check its name whether the use case makes no
/// action (it has no effect) or splits into steps `<UC>_1` and `<UC>_2`.
#[test]
fn a_use_case_named_like_a_check_leaves_the_check_its_name() {
    let inert = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
usecase Forbidden_Job_0 "何もしない"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
forbidden(Job, status == running)
"#;
    assert_eq!(check_names(inert), ["Forbidden_Job_0"]);
    let ts = TransitionSystem::build(
        &model_from(SPLIT_NAMED_LIKE_A_CHECK),
        Bounds::STATES,
        &Scope::ALL,
    )
    .ts;
    assert_eq!(
        ts.invariants()
            .iter()
            .map(|i| i.name.as_str())
            .collect::<Vec<_>>(),
        ["Forbidden_Order_0"]
    );
    let steps: Vec<&str> = ts
        .actions()
        .iter()
        .map(|a| a.name.as_str())
        .filter(|n| n.starts_with("Forbidden_Order_0"))
        .collect();
    assert_eq!(steps, ["Forbidden_Order_0_1", "Forbidden_Order_0_2"]);
}

/// A use case `Forbidden_Order_0` split into two steps beside the check `Forbidden_Order_0`.
const SPLIT_NAMED_LIKE_A_CHECK: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid, cancelled) @default(pending) }
entity Payment "決済" { id: Int @pk  status: Enum(pending, captured) @default(pending) }
usecase Place "注文確定"
usecase Forbidden_Order_0 "決済確定"
usecase Cancel "キャンセル"
api PayOrderApi "Order payment API"
api CapturePaymentApi "Payment capture API"
buc B "b"
contains(B, Place)
contains(B, Forbidden_Order_0)
contains(B, Cancel)
creates(Place, Order)
creates(Place, Payment)
invokes(Forbidden_Order_0, CapturePaymentApi)
updates(CapturePaymentApi, Payment)
invokes(Forbidden_Order_0, PayOrderApi)
updates(PayOrderApi, Order)
updates(Cancel, Order)
transitions(Forbidden_Order_0, Order.status, pending -> paid)
transitions(Cancel, Order.status, pending -> cancelled)
transitions(Forbidden_Order_0, Payment.status, pending -> captured)
relate(Payment, Order, N:1)
forbidden(Order, status == cancelled)
"#;

/// A renamed check skips a suffix another check is named: beside a property
/// `Forbidden_Job_0`, the first forbidden becomes `Forbidden_Job_0_3`, as entity `Job_0`'s
/// forbidden, the third, is `Forbidden_Job_0_2`.
#[test]
fn a_renamed_check_skips_another_checks_name() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
entity Job_0 "x" { id: Int @pk  status: Enum(a, b) @default(a) }
usecase Submit "投入"
creates(Submit, Job)
creates(Submit, Job_0)
forbidden(Job, status == running)
forbidden(Job, status == waiting)
forbidden(Job_0, status == b)
property Forbidden_Job_0 "作業は待つ"
  always(Job.status == waiting)
"#;
    assert_eq!(
        check_names(src),
        ["Forbidden_Job_0_3", "Forbidden_Job_1", "Forbidden_Job_0_2"]
    );
}
