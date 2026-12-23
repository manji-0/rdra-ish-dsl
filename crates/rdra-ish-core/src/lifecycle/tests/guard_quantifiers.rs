//! `holds(..).has(..)` and `.none(..)`: a condition guard over the related rows of its entities.

use super::conditions::{clinic, reaches_paid};
use super::*;

/// The certificate model of issue 2: revoking needs no active assignment.
fn certificates(revoke_guard: &str, extra: &str) -> String {
    format!(
        r#"
entity ClientCertificate "証明書" {{ id: Int @pk  status: Enum(active, revoked) @default(active) }}
entity TerminalCertAssignment "端末割当" {{ id: Int @pk  status: Enum(active, ended) @default(active) }}
usecase Issue "発行"
usecase Assign "割当"
usecase End "割当終了"
usecase Revoke "失効"
creates(Issue, ClientCertificate)
creates(Assign, TerminalCertAssignment)
transitions(End, TerminalCertAssignment.status, active -> ended)
transitions(Revoke, ClientCertificate.status, active -> revoked)
relate(TerminalCertAssignment, ClientCertificate, N:1)
condition CertActive "有効な証明書にだけ割り当てる"
holds(CertActive, ClientCertificate.status == active)
applies_to(CertActive, Assign)
{revoke_guard}
invariant(ClientCertificate).when(status == revoked).none(TerminalCertAssignment.status == active)
{extra}
"#
    )
}

const NO_ACTIVE_ASSIGNMENT: &str = r#"condition NoActiveAssignment "有効な割当がない証明書だけ失効できる"
holds(NoActiveAssignment, ClientCertificate.status == active).none(TerminalCertAssignment.status == active)
applies_to(NoActiveAssignment, Revoke)"#;

fn quantifier_violated(d: &Derived) -> bool {
    d.has("ClientCertificate", |x| {
        matches!(
            x,
            StateDiag::ConstraintViolated {
                text: crate::lifecycle::InvText::Quantifier { .. },
                ..
            }
        )
    })
}

#[test]
fn a_none_guard_keeps_the_revoke_from_running_while_a_linked_row_matches() {
    let without = derive_src(&certificates("", ""));
    assert!(quantifier_violated(&without));
    let guarded = derive_src(&certificates(NO_ACTIVE_ASSIGNMENT, ""));
    assert!(
        !quantifier_violated(&guarded),
        "{:?}",
        guarded.entity("ClientCertificate").diagnostics
    );
    let two = derive_scoped(
        &model_from(&certificates(NO_ACTIVE_ASSIGNMENT, "")),
        Bounds::VERIFY,
        &Scope::ALL,
    );
    assert!(!quantifier_violated(&two), "{:?}", two.diags);
}

/// Packing needs no sent parcel of the order; `last` records whether the latest step packed.
/// Pack creates the entity its guard quantifies over (#63).
const PACK_AFTER_SEND: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending)  last: Enum(none, pack, send) @default(none) }
entity Parcel "荷物" { id: Int @pk  state: Enum(packed, sent) @default(packed) }
relate(Parcel, Order, N:1)
usecase Place "注文"
usecase Pay "支払"
usecase Pack "梱包"
usecase Send "発送"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
creates(Pack, Parcel)
sets(Pack, Order.last == pack)
transitions(Send, Parcel.state, packed -> sent)
sets(Send, Order.last == send)
condition Packable "梱包可"
holds(Packable, Order.status == paid).none(Parcel.state == sent)
applies_to(Packable, Pack)
invariant(Order).when(last == pack).none(Parcel.state == sent)
"#;

#[test]
fn a_none_guard_on_the_created_entity_quantifies_the_existing_rows() {
    let two = derive_scoped(&model_from(PACK_AFTER_SEND), Bounds::VERIFY, &Scope::ALL);
    let violated = two.diags.iter().any(|d| {
        matches!(
            d.diag,
            StateDiag::ConstraintViolated {
                text: crate::lifecycle::InvText::Quantifier { .. },
                ..
            }
        )
    });
    assert!(!violated, "{:?}", two.diags);
    let without = derive_scoped(
        &model_from(&PACK_AFTER_SEND.replace("applies_to(Packable, Pack)", "")),
        Bounds::VERIFY,
        &Scope::ALL,
    );
    assert!(without.diags.iter().any(|d| matches!(
        d.diag,
        StateDiag::ConstraintViolated {
            text: crate::lifecycle::InvText::Quantifier { .. },
            ..
        }
    )));
}

#[test]
fn a_none_guard_still_lets_the_use_case_run_once_the_linked_rows_end() {
    let d = derive_src(&certificates(NO_ACTIVE_ASSIGNMENT, ""));
    assert!(d
        .rows("ClientCertificate")
        .contains(&"status=revoked".to_string()));
}

#[test]
fn a_has_guard_needs_some_linked_row_to_match() {
    let end_when = |status: &str| {
        certificates(
            &format!(
                "condition Linked \"有効な証明書の割当だけ終了できる\"\nholds(Linked, TerminalCertAssignment.status == active).has(ClientCertificate.status == {status})\napplies_to(Linked, End)"
            ),
            "",
        )
    };
    let ended = |d: &Derived| {
        d.rows("TerminalCertAssignment")
            .contains(&"status=ended".to_string())
    };
    assert!(ended(&derive_src(&end_when("active"))));
    let revoked_only = end_when("revoked").replace(
        "transitions(Revoke, ClientCertificate.status, active -> revoked)",
        "",
    );
    assert!(!ended(&derive_src(&revoked_only)));
}

#[test]
fn a_guard_over_an_unrelated_entity_quantifies_every_row() {
    let guarded = |quantifier: &str, occupy: bool| {
        let model = clinic(
            &format!("holds(Ready, Payment.status == open).{quantifier}(Room.state == busy)"),
            "",
        );
        if occupy {
            model
        } else {
            model.replace("transitions(Occupy, Room.state, free -> busy)", "")
        }
    };
    assert!(reaches_paid(&derive_src(&guarded("none", true))));
    assert!(reaches_paid(&derive_src(&guarded("none", false))));
    assert!(reaches_paid(&derive_src(&guarded("has", true))));
    assert!(!reaches_paid(&derive_src(&guarded("has", false))));
}

/// An order keyed to a shop and a desk (#911). `First` leaves its desk busy, and `Take` runs
/// under `guard`, which compares only the shop. `desk_free` applies a second
/// condition, on the desk, to `Take`.
fn orders(guard: &str, desk_free: bool) -> String {
    let desk = if desk_free {
        "applies_to(DeskFree, Take)"
    } else {
        ""
    };
    format!(
        r#"
entity Shop "Shop" {{ id: Int @pk  open: Bool @default(true) }}
entity Desk "Desk" {{ id: Int @pk  busy: Bool @default(false) }}
entity Order "Order" {{ id: Int @pk  active: Bool @default(true) }}
relate(Order, Shop, N:1)
relate(Order, Desk, N:1)
usecase NewShop "Open a shop"
usecase NewDesk "Add a desk"
usecase First "The first order of a desk"
usecase Take "A desk takes an order"
creates(NewShop, Shop)
creates(NewDesk, Desk)
{guard}
applies_to(OfShop, Take)
creates(Take, Order)
updates(Take, Shop)
condition DeskFree "The desk is free"
holds(DeskFree, Desk.busy == false)
{desk}
"#
    )
}

const FIRST: &str = "creates(First, Order)\nupdates(First, Desk)\nsets(First, Desk.busy == true)\n";

/// The counted rows are those of the shop the condition compares: neither the desk the use
/// case binds as the new order's parent nor a second condition that reads it narrows them.
#[test]
fn an_unrelated_condition_does_not_narrow_a_none_guard() {
    for quantifier in [
        ".none(Order.active == true)",
        ".none(Order.active == true).role(Shop)",
        ".none(Order.active == true).along(Shop, Order)",
    ] {
        for desk_free in [false, true] {
            let src = orders(
                &format!(
                    "condition OfShop \"No active order\"\nholds(OfShop, Shop.open == true){quantifier}\n\
                     invariant(Shop).at_most(1, Order.active == true)"
                ),
                desk_free,
            );
            let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
            let violated = d
                .diags
                .iter()
                .any(|x| matches!(x.diag, StateDiag::ConstraintViolated { .. }));
            assert!(!violated, "{quantifier} {desk_free}: {:?}", d.diags);
        }
    }
}

/// The one order of the shop is of a busy desk, so a guard that also asked for the free desk
/// of the new order would never let `Take` run.
#[test]
fn an_unrelated_condition_does_not_narrow_a_has_or_counted_guard() {
    for quantifier in [
        ".has(Order.active == true)",
        ".exactly(1, Order.active == true)",
    ] {
        for desk_free in [false, true] {
            let src = orders(
                &format!(
                    "{FIRST}condition OfShop \"An active order\"\n\
                     holds(OfShop, Shop.open == true){quantifier}"
                ),
                desk_free,
            );
            let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
            let never = d.diags.iter().any(
                |x| matches!(&x.diag, StateDiag::NeverRuns { action, .. } if action == "Take"),
            );
            assert!(!never, "{quantifier} {desk_free}: {:?}", d.diags);
        }
    }
}
