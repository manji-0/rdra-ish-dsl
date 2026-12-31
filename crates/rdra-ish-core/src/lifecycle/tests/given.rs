//! `given(E.col)`: a condition reads the value the caller gives a column, on the state the step
//! leaves, beside the values the row holds before it.

use super::*;

const LOT: &str = r#"
entity Lot "Lot" {
  id: Int @pk
  status: Enum(open, sold) @default(open) @end(sold)
  price: Int @default(0)
  most: Int @default(3)
}
usecase Enter "Enter"
usecase Raise "Raise"
creates(Enter, Lot)
chooses(Raise, Lot.price)
condition Ok "Ok"
applies_to(Ok, Raise)
forbidden(Lot, price == 5)
"#;

fn prices(src: &str) -> Vec<String> {
    let mut rows: Vec<String> = derive_src(src)
        .rows("Lot")
        .iter()
        .filter_map(|row| {
            Some(
                row.split("price=")
                    .nth(1)?
                    .split([',', ' '])
                    .next()?
                    .to_string(),
            )
        })
        .collect();
    rows.sort();
    rows.dedup();
    rows
}

fn unsupported(src: &str) -> Vec<(String, String)> {
    let diags = derive_src(src).diags;
    (diags.iter())
        .filter_map(|x| match &x.diag {
            StateDiag::UnsupportedComparison {
                comparison, reason, ..
            } => Some((comparison.clone(), reason.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_condition_limits_the_value_the_caller_gives() {
    let with = |body: &str| prices(&format!("{LOT}holds(Ok, {body})\n"));
    assert_eq!(with("given(Lot.price) <= Lot.most"), ["0", "1", "2", "3"]);
    assert_eq!(with("Lot.most > given(Lot.price)"), ["0", "1", "2"]);
    assert_eq!(with("given(Lot.price) == 4"), ["0", "4"]);
    // From 0, only a price that is lower: none.
    assert_eq!(with("given(Lot.price) < Lot.price"), ["0"]);
    // Without `given` the condition reads the price before the step, so any price follows a 0.
    assert_eq!(with("Lot.price <= 1"), ["0", "1", "2", "3", "4", "5", "6"]);
}

#[test]
fn an_arm_is_taken_by_the_value_the_caller_gives() {
    let src = format!(
        "{}transitions(Raise, Lot.status, open -> sold).when(Ok)\nholds(Ok, given(Lot.price) >= Lot.most)\nrequired(Lot, most >= 0)\nforbidden(Lot, status == sold, price < 3)\n",
        LOT.replace("applies_to(Ok, Raise)\n", "")
    );
    let d = derive_src(&src);
    assert!(
        !(d.diags.iter()).any(|x| matches!(x.diag, StateDiag::ConstraintViolated { ref name, .. } if name != "Forbidden_Lot_0")),
        "{:?}",
        d.diags
    );
    assert_eq!(prices(&src), ["0", "3", "4", "5", "6", "7"]);
}

/// On a created row the value given is the value the row holds, so the two compare as one column.
#[test]
fn a_created_row_holds_the_value_given() {
    let created = |body: &str| {
        format!(
            "{}chooses(Enter, Lot.price)\napplies_to(Ok, Enter)\nholds(Ok, {body})\n",
            LOT.replace("applies_to(Ok, Raise)\n", "")
                .replace("chooses(Raise, Lot.price)\n", "")
        )
    };
    assert_eq!(
        prices(&created("given(Lot.price) < Lot.most")),
        ["0", "1", "2"]
    );
    assert_eq!(prices(&created("Lot.price < Lot.most")), ["0", "1", "2"]);
    let itself = unsupported(&created("given(Lot.price) > Lot.price"));
    assert!(
        matches!(itself.as_slice(), [(_, reason)] if reason.contains("of the same row")),
        "{itself:?}"
    );
}

/// A split use case checks a condition in the step of the API it is applied to: one that writes no
/// row of the entity takes no value for it.
#[test]
fn a_step_that_does_not_write_the_row_takes_no_value_for_it() {
    let split = |target: &str| {
        format!(
            r#"
entity Order "o" {{ id: Int @pk  sum: Int }}
entity Payment "p" {{ id: Int @pk  paid: Int }}
relate(Payment, Order, N:1)
usecase Place "Place"
usecase Pay "Pay"
api PaymentApi "Payment"
api OrderApi "Order"
creates(Place, Order)
creates(Place, Payment)
invokes(Pay, PaymentApi)
updates(PaymentApi, Payment)
invokes(Pay, OrderApi)
updates(OrderApi, Order)
chooses(Pay, Payment.paid)
chooses(Pay, Order.sum)
condition Some "Some"
holds(Some, given(Order.sum) >= 1)
applies_to(Some, {target})
forbidden(Order, sum == 5)
forbidden(Payment, paid == 5)
"#
        )
    };
    let wrong = unsupported(&split("PaymentApi"));
    assert!(
        matches!(wrong.as_slice(), [(what, reason)]
            if what == "given(Order.sum)" && reason.contains("does not write Order")),
        "{wrong:?}"
    );
    assert_eq!(unsupported(&split("OrderApi")), []);
}
