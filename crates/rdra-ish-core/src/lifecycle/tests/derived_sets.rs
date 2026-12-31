//! `sets` that take the value of an arithmetic `@derived` column: a copy, and an amount added to
//! or taken away from a column. The step writes the true value, and does not run where the Int
//! range does not hold the result.

use super::*;

/// The rules that fail on `model`, and every other diagnostic of its checks.
fn outcome(model: &str) -> (usize, Vec<StateDiag>) {
    let d = derive_src(model);
    let views = d.views.iter().flat_map(|v| &v.diagnostics);
    let all: Vec<StateDiag> = views
        .chain(d.diags.iter().map(|d| &d.diag))
        .cloned()
        .collect();
    let (failed, others): (Vec<_>, Vec<_>) =
        (all.into_iter()).partition(|x| matches!(x, StateDiag::ConstraintViolated { .. }));
    (failed.len(), others)
}

fn broken(model: &str) -> bool {
    let (failed, others) = outcome(model);
    let refused = (others.iter()).find(|x| {
        matches!(
            x,
            StateDiag::DerivedColumnRead { .. }
                | StateDiag::OffsetOnCreatedRow { .. }
                | StateDiag::IntLiteralOutOfBounds { .. }
        )
    });
    assert!(refused.is_none(), "{refused:?}");
    failed > 0
}

const LINE: &str = r#"
entity Line "明細" {
  id: Int @pk
  qty: Int
  price: Int
  off: Int @null
  amount: Int @derived(qty * price)
  net: Int @null @derived(amount - off)
  billed: Int @default(0)
  due: Int @null
}
usecase Add "追加"
usecase Bill "請求"
creates(Add, Line)
chooses(Add, Line.qty)
chooses(Add, Line.price)
"#;

#[test]
fn a_copy_takes_the_true_value_and_stops_past_the_range() {
    let line = |rest: &str| broken(&format!("{LINE}{rest}\n"));
    let copy = "sets(Bill, Line.billed == Line.amount)\n";
    // Whatever a step writes is what the row calculates.
    assert!(!line(&format!(
        "{copy}forbidden(Line, billed > 0, billed != amount)"
    )));
    // 4 = 2 * 2 is in 0..5; 6 = 2 * 3 is past it, so no step bills it, but where a rule names it.
    assert!(line(&format!("{copy}forbidden(Line, billed == 4)")));
    assert!(!line(&format!(
        "{copy}forbidden(Line, billed > 0, qty == 2, price == 3)"
    )));
    assert!(line(&format!(
        "{copy}forbidden(Line, billed > 0, amount > 5)"
    )));
    // On the row the step creates.
    let made = "sets(Add, Line.billed == Line.amount)\n";
    assert!(!line(&format!("{made}forbidden(Line, billed != amount)")));
    assert!(!line(&format!(
        "{made}forbidden(Line, qty == 2, price == 3)"
    )));
    assert!(line(&format!("{made}forbidden(Line, amount == 5)")));
}

#[test]
fn a_copy_of_a_value_a_null_operand_makes_null_is_null() {
    let line = |rest: &str| broken(&format!("{LINE}{rest}\n"));
    let copy = "sets(Add, Line.off == null)\nsets(Bill, Line.due == Line.net)\nsets(Bill, Line.billed == 1)\n";
    assert!(!line(&format!(
        "{copy}forbidden(Line, billed == 1, due != null)"
    )));
    // -1 is no number of the range, and is not null either: the step does not run.
    let cut = "usecase Cut \"値引き\"\nsets(Add, Line.off == null)\nsets(Cut, Line.off == 1)\nsets(Bill, Line.due == Line.net)\nsets(Bill, Line.billed == 1)\n";
    assert!(!line(&format!(
        "{cut}forbidden(Line, billed == 1, off == 1, amount == 0, due != null)"
    )));
    assert!(line(&format!(
        "{cut}forbidden(Line, billed == 1, off == 1, due == 3)"
    )));
}

fn stock(line: &str, rest: &str) -> String {
    format!(
        r#"
entity Account "口座" {{ id: Int @pk  balance: Int @default(3) }}
entity Item "品" {{ id: Int @pk  qty: Int  price: Int  amount: Int @derived(qty * price)  less: Int @derived(qty - 2) }}
relate(Item, Account, N:1)
usecase Open "開設"
usecase Buy "購入"
creates(Open, Account)
creates(Buy, Item)
chooses(Buy, Item.qty)
chooses(Buy, Item.price)
sets(Buy, Account.balance == Account.balance {line})
{rest}
"#
    )
}

#[test]
fn an_amount_that_is_calculated_moves_the_column_and_stops_at_either_end() {
    let verdict = |line: &str, rest: &str| broken(&stock(line, rest));
    let related = |line: &str, atoms: &str| {
        verdict(
            line,
            &format!("forbidden(Item, Account, {atoms}).along(Item, Account)"),
        )
    };
    // The account starts at 3: no item costs more, and one of 3 takes all.
    let take = "- Item.amount";
    assert!(related(
        take,
        "Item.qty == 1, Item.price == 3, Account.balance == 0"
    ));
    assert!(!related(take, "Item.amount > 3"));
    assert!(!related(take, "Item.amount == 1, Account.balance > 2"));
    // Added, the top of the range is the limit.
    let add = "+ Item.amount";
    assert!(related(add, "Item.amount == 2, Account.balance == 5"));
    assert!(!related(add, "Item.amount > 2"));
    // `less` is -2 for an item of 0: taking it away raises the balance.
    let less = "- Item.less";
    assert!(related(less, "Item.qty == 0, Account.balance == 5"));
    assert!(!related(less, "Item.qty == 0, Account.balance < 2"));
}

/// The lines of one call each add their own number.
#[test]
fn a_total_of_many_rows_adds_each_calculated_number() {
    let model = |rule: &str| {
        format!(
            r#"
entity Order "注文" {{ id: Int @pk  total: Int @default(0) }}
entity Line "明細" {{ id: Int @pk  qty: Int  price: Int  amount: Int @derived(qty * price) }}
relate(Line, Order, N:1)
usecase Place "注文する"
creates(Place, Order)
creates(Place, Line).many()
chooses(Place, Line.qty)
chooses(Place, Line.price)
sets(Place, Order.total == Order.total + Line.amount)
{rule}
"#
        )
    };
    let at = Bounds::uniform(std::num::NonZeroU8::new(2).unwrap(), 2);
    let verdict = |rule: &str| {
        let d = derive_scoped(&model_from(&model(rule)), at.clone(), &Scope::ALL);
        let views = d.views.iter().flat_map(|v| &v.diagnostics);
        views
            .chain(d.diags.iter().map(|d| &d.diag))
            .any(|x| matches!(x, StateDiag::ConstraintViolated { .. }))
    };
    let along = |atoms: &str| format!("forbidden(Order, Line, {atoms}).along(Line, Order)");
    assert!(!verdict(&along("Line.amount > Order.total")));
    // Two lines of 1 make 2.
    assert!(verdict(&along("Line.amount == 1, Order.total == 2")));
}

/// What no step can write is refused: a number the lifecycle cannot hold, and one of the created
/// row that reads the column it goes to.
#[test]
fn a_value_no_step_can_write_is_refused() {
    let big = r#"
entity Line "明細" {
  id: Int @pk
  a: Int
  a2: Int @derived(a * a)
  a4: Int @derived(a2 * a2)
  a8: Int @derived(a4 * a4)
  a12: Int @derived(a8 * a4)
  a13: Int @derived(a12 * 8)
  top: Int @derived(a13 + 194358647)
  sum: Int @default(1)
  own: Int @derived(sum + a)
}
usecase Add "追加"
usecase Go "進める"
creates(Add, Line)
chooses(Add, Line.a)
"#;
    let found = |line: &str| outcome(&format!("{big}{line}\n")).1;
    let reads = |line: &str, why: &str| {
        let found = found(line);
        assert!(
            found.iter().any(
                |d| matches!(d, StateDiag::DerivedColumnRead { reason, .. } if reason.contains(why))
            ),
            "{line}: {found:?}"
        );
    };
    // At Int 0..5 `top` runs to 2147483647, so a copy is worked out and a sum of it is not.
    assert!(!found("sets(Go, Line.sum == Line.top)")
        .iter()
        .any(|d| matches!(d, StateDiag::DerivedColumnRead { .. })));
    reads(
        "sets(Go, Line.sum == Line.sum + Line.top)",
        "the sum it goes into can pass 2147483647",
    );
    assert!(found("sets(Add, Line.sum == Line.own)")
        .iter()
        .any(|d| matches!(d, StateDiag::OffsetOnCreatedRow { .. })));
    assert!(!found("sets(Go, Line.sum == Line.own)")
        .iter()
        .any(|d| matches!(d, StateDiag::OffsetOnCreatedRow { .. })));
}
