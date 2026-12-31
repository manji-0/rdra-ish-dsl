//! `sets(UC, E.col == E.col + k)` and `- k`: the step leaves the column at its own value
//! before the step plus `k`, and does not run where the sum leaves the Int range.

use super::*;
use crate::diagnostics::RdraError;
use crate::lifecycle::types::{Effect, GuardWhy, Pred, Value};

const COUNTER: &str = r#"
entity Counter "カウンタ" {
  id: Int @pk
  n: Int @default(0)
  label: String
}
usecase Open "開設"
usecase Visit "訪問"
usecase Leave "退出"
creates(Open, Counter)
updates(Visit, Counter)
updates(Leave, Counter)
sets(Visit, Counter.n == Counter.n + 2)
sets(Leave, Counter.n == Counter.n - 1)
"#;

fn model_errors(src: &str) -> Vec<RdraError> {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    let (_, diags) = build_model(&ast);
    (diags.into_iter())
        .filter(|d| !d.is_warning)
        .map(|d| d.error)
        .collect()
}

fn offset_reasons(src: &str) -> Vec<String> {
    (model_errors(src).into_iter())
        .filter_map(|e| match e {
            RdraError::SetsOffsetUnsupported { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn build_diags(src: &str) -> Vec<StateDiag> {
    let model = model_from(src);
    (TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL)
        .diags
        .into_iter())
    .map(|d| d.diag)
    .collect()
}

/// The column no rule reads still becomes a number: the addition alone names it. Visit
/// moves it up two from every value but the top two, behind a guard that reads the bound;
/// Leave moves it down one from every value but 0.
#[test]
fn an_addition_is_a_transition_of_the_sum_behind_its_room() {
    let ts = system_from(COUNTER, Bounds::STATES);
    let action = |name: &str| ts.actions.iter().find(|a| a.name == name).unwrap();
    let arms = |name: &str| -> (Vec<(u8, u8)>, Option<i64>) {
        match &action(name).effects[..] {
            [Effect::Transition { arms, offset, .. }] => {
                (arms.iter().map(|x| (x.from.0, x.to.0)).collect(), *offset)
            }
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(
        arms("Visit"),
        (vec![(0, 2), (1, 3), (2, 4), (3, 5)], Some(2))
    );
    assert_eq!(
        arms("Leave"),
        (vec![(1, 0), (2, 1), (3, 2), (4, 3), (5, 4)], Some(-1))
    );
    let whys =
        |name: &str| -> Vec<GuardWhy> { action(name).guards.iter().map(|g| g.why).collect() };
    assert!(
        whys("Visit").contains(&GuardWhy::Room),
        "{:?}",
        whys("Visit")
    );
    assert!(
        whys("Leave").contains(&GuardWhy::Floor),
        "{:?}",
        whys("Leave")
    );
}

/// Two Visits from 0 reach 4, and the third does not run: the sum, 6, is past the top, and no rule
/// names a number from the top up.
#[test]
fn the_step_does_not_run_where_the_sum_leaves_the_range() {
    let d = derive_src(&format!(
        "{COUNTER}\nforbidden(Counter, n == 4)\nforbidden(Counter, n < 0)\nforbidden(Counter, n == 3)\n"
    ));
    let mut violated: Vec<&str> = (d.diags.iter())
        .filter_map(|x| match &x.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    violated.sort();
    // n == 3: 4, then down one.
    assert_eq!(
        violated,
        ["Forbidden_Counter_0", "Forbidden_Counter_2"],
        "{:?}",
        d.diags
    );
    let rows = d.rows("Counter");
    assert!(rows.iter().all(|r| !r.contains("n=6")), "{rows:?}");
}

/// A larger range moves the top: the same model at `--int-range-max 9` reaches 8.
#[test]
fn the_range_is_the_run_bound() {
    let bounds = Bounds::uniform(std::num::NonZeroU8::MIN, 9);
    let ts = system_from(COUNTER, bounds);
    let visit = ts.actions.iter().find(|a| a.name == "Visit").unwrap();
    let Effect::Transition { arms, .. } = &visit.effects[0] else {
        panic!("{:?}", visit.effects);
    };
    assert_eq!(
        arms.last().map(|x| (x.from, x.to)),
        Some((Value(7), Value(9)))
    );
}

/// A row the use case creates has no value to add to.
#[test]
fn an_addition_on_a_created_row_is_refused() {
    let diags = build_diags(&format!(
        "{COUNTER}\nsets(Open, Counter.n == Counter.n + 1)\n"
    ));
    assert!(
        diags.iter().any(|d| matches!(d,
            StateDiag::OffsetOnCreatedRow { usecase, column, .. }
                if usecase == "Open" && column == "Counter.n")),
        "{diags:?}"
    );
}

/// An addition beside a literal, a copy or another addition of the column in one step is a
/// second write of it.
#[test]
fn an_addition_beside_another_write_of_the_column_conflicts() {
    for extra in [
        "sets(Visit, Counter.n == 3)",
        "sets(Visit, Counter.n == Counter.n + 1)",
        "entity Base \"基準\" {\n  id: Int @pk\n  n: Int @default(0)\n}\nrelate(Counter, Base, N:1)\nsets(Visit, Counter.n == Base.n)",
    ] {
        let diags = build_diags(&format!("{COUNTER}\n{extra}\n"));
        assert!(
            diags.iter().any(|d| matches!(d,
                StateDiag::ConflictingEffects { usecase, .. } if usecase == "Visit")),
            "{extra}: {diags:?}"
        );
    }
}

/// Every form but the column's own value plus or minus a literal is refused by name.
#[test]
fn an_unsupported_addition_names_the_supported_form() {
    let cases = [
        (
            "entity Other \"他\" {\n  id: Int @pk\n  k: Int\n}\nsets(Visit, Counter.n == Other.k + 1)",
            "a number is added to `Counter.n` itself only",
        ),
        (
            "entity Counter2 \"他\" {\n  id: Int @pk\n}\nsets(Visit, Counter.n == Counter.id + 1)",
            "a number is added to `Counter.n` itself only",
        ),
        ("sets(Visit, Counter.n != Counter.n + 1)", "the operator is `==`"),
        ("sets(Visit, Counter.label == Counter.label + 1)", "not an `Int`, `Money` or `Decimal`"),
        (
            "condition Low \"少\"\nholds(Low, Counter.n < 3)\nsets(Visit, Counter.n == Counter.n + 1).when(Low)",
            "`.when` guards a literal value",
        ),
        (
            "entity Other \"他\" {\n  id: Int @pk\n  k: Money\n}\nsets(Visit, Counter.n == Counter.n - Other.k)",
            "the amount `Other.k` is Money, not an `Int` without `@null`",
        ),
        (
            "entity Other \"他\" {\n  id: Int @pk\n  k: Int @null\n}\nsets(Visit, Counter.n == Counter.n - Other.k)",
            "the amount `Other.k` is Int @null, not an `Int` without `@null`",
        ),
    ];
    for (extra, reason) in cases {
        let reasons = offset_reasons(&format!("{COUNTER}\n{extra}\n"));
        assert!(
            reasons.iter().any(|r| r.contains(reason)),
            "{extra}: {reasons:?}"
        );
    }
    let nullable = COUNTER.replace("n: Int @default(0)", "n: Int @null");
    let reasons = offset_reasons(&nullable);
    assert!(
        reasons.iter().any(|r| r.contains("is `@null`")),
        "{reasons:?}"
    );
    let dated = COUNTER.replace("n: Int @default(0)", "n: Date @default(\"0\")");
    let reasons = offset_reasons(&dated);
    assert!(reasons.iter().any(|r| r.contains("Date")), "{reasons:?}");
    let errors = model_errors(&nullable);
    let text = errors
        .iter()
        .find(|e| matches!(e, RdraError::SetsOffsetUnsupported { .. }))
        .unwrap()
        .to_string();
    assert!(
        text.starts_with("`sets(Visit, Counter.n == Counter.n + 2)` cannot add to the column"),
        "{text}"
    );
}

/// `Money` and `Decimal` columns are numbers too.
#[test]
fn money_and_decimal_columns_take_an_addition() {
    for ty in ["Money", "Decimal"] {
        let src = COUNTER.replace("n: Int @default(0)", &format!("n: {ty} @default(0)"));
        let ts = system_from(&src, Bounds::STATES);
        let visit = ts.actions.iter().find(|a| a.name == "Visit").unwrap();
        assert!(
            matches!(
                &visit.effects[..],
                [Effect::Transition {
                    offset: Some(2),
                    ..
                }]
            ),
            "{ty}: {:?}",
            visit.effects
        );
    }
}

const SHELF: &str = r#"
entity Bin "B" { id: Int @pk  held: Int @default(3) }
entity Pick "P" { id: Int @pk  qty: Int @default(1) }
entity Delivery "D" { id: Int @pk  qty: Int @default(2)  status: Enum(sent, received) @default(sent) }
relate(Pick, Bin, N:1)
relate(Delivery, Bin, N:1)
usecase Take "take"
usecase Send "send"
usecase Receive "receive"
creates(Take, Pick)
updates(Take, Bin)
chooses(Take, Pick.qty)
sets(Take, Bin.held == Bin.held - Pick.qty)
creates(Send, Delivery)
updates(Receive, Bin)
transitions(Receive, Delivery.status, sent -> received)
sets(Receive, Bin.held == Bin.held + Delivery.qty)
"#;

fn violated(src: &str) -> Vec<String> {
    let mut names: Vec<String> = (derive_src(src).diags.into_iter())
        .filter_map(|x| match x.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name),
            _ => None,
        })
        .collect();
    names.sort();
    names
}

/// The amount is what the step gives the row it creates, or what the row it finds holds. A
/// step takes no more than there is, and none past the top of the range.
#[test]
fn a_sum_reads_its_amount_off_another_row() {
    let rules = "forbidden(Bin, held == 0)\nforbidden(Bin, held == 5)\nforbidden(Bin, held > 5)\n";
    assert_eq!(
        violated(&format!("{SHELF}{rules}")),
        ["Forbidden_Bin_0", "Forbidden_Bin_1"]
    );
}

/// The builder's steps are those of the semantic reference, which adds the numbers.
#[test]
fn a_sum_steps_as_the_reference_does() {
    let ts = system_from(SHELF, Bounds::VERIFY);
    assert!(
        ts.reference().is_some(),
        "the model is in the reference's subset"
    );
    assert_eq!(ts.probe_faults(), Vec::<String>::new());
}

/// `Guard::sum` reads back the terms the cases were written from, and two builds at two
/// ranges are one system to the prover.
#[test]
fn a_sum_is_one_equation_at_every_range() {
    let at = |top| system_from(SHELF, Bounds::uniform(std::num::NonZeroU8::MIN, top));
    let (a, mut b) = (at(4), at(7));
    let sums = (a.actions.iter().flat_map(|x| &x.guards))
        .filter_map(|g| Some((g.sum()?, g.pred.clone())))
        .collect::<Vec<_>>();
    assert_eq!(sums.len(), 2);
    for (sum, pred) in sums {
        assert_eq!(sum.pred(sum.ints(&a)), pred);
    }
    crate::lifecycle::prove::same_up_to_bound(&a, &b).unwrap();
    for g in b.actions.iter_mut().flat_map(|x| &mut x.guards) {
        if g.sum().is_some() {
            let Pred::Or(cases) = &mut g.pred else {
                unreachable!()
            };
            cases.pop();
        }
    }
    crate::lifecycle::prove::same_up_to_bound(&a, &b).expect_err("a case is missing");
}

/// A row the step creates has nothing to take from without a `@default`, and one amount per column.
#[test]
fn a_sum_on_a_created_row_or_beside_another_write_is_refused() {
    let on_created = SHELF.replace(
        "sets(Take, Bin.held == Bin.held - Pick.qty)",
        "sets(Take, Pick.qty == Pick.qty - Bin.held)",
    );
    let on_created = on_created.replace("chooses(Take, Pick.qty)\n", "");
    let on_created = on_created.replace("qty: Int @default(1)", "qty: Int");
    let diags = build_diags(&on_created);
    assert!(
        diags.iter().any(|d| matches!(d,
            StateDiag::OffsetOnCreatedRow { column, .. } if column == "Pick.qty")),
        "{diags:?}"
    );
    let diags = build_diags(&format!("{SHELF}sets(Take, Bin.held == Bin.held - 1)\n"));
    assert!(
        diags.iter().any(|d| matches!(d,
            StateDiag::ConflictingEffects { usecase, .. } if usecase == "Take")),
        "{diags:?}"
    );
}

const BILLS: &str = r#"
entity Bill "B" {
  id: Int @pk
  net: Int
  tax: Int
  total: Int @default(0)
  status: Enum(open, closed) @default(open)
}
entity Receipt "R" { id: Int @pk  due: Int }
relate(Receipt, Bill, N:1)
usecase Open "open"
usecase Close "close"
usecase Charge "charge"
creates(Open, Bill)
chooses(Open, Bill.net)
chooses(Open, Bill.tax)
transitions(Close, Bill.status, open -> closed)
sets(Close, Bill.total == Bill.net + Bill.tax)
creates(Charge, Receipt)
sets(Charge, Receipt.due == Bill.net - Bill.tax)
"#;

/// The base may be a column other than the one written, of the row itself or of another, and the
/// row written may be one the step creates.
#[test]
fn a_sum_of_two_columns_goes_to_a_third() {
    let rules = "forbidden(Bill, status == closed, total == 5)\nforbidden(Bill, status == closed, total > 5)\nforbidden(Bill, status == closed, Bill.total < Bill.net)\nforbidden(Receipt, due == 5)\nforbidden(Receipt, due > 5)\n";
    assert_eq!(
        violated(&format!("{BILLS}{rules}")),
        [
            "Forbidden_Bill_0",
            "Forbidden_Bill_1",
            "Forbidden_Receipt_3",
            "Forbidden_Receipt_4"
        ]
    );
    let ts = system_from(BILLS, Bounds::VERIFY);
    assert!(ts.reference().is_some());
    assert_eq!(ts.probe_faults(), Vec::<String>::new());
}

/// On a row the step creates, both columns are what the step gives the row.
#[test]
fn a_sum_on_a_created_row_reads_what_the_step_gives_it() {
    let src = BILLS.replace(
        "sets(Close, Bill.total == Bill.net + Bill.tax)",
        "sets(Open, Bill.total == Bill.net + Bill.tax)",
    );
    let rules = "forbidden(Bill, Bill.total < Bill.net)\nforbidden(Bill, total == 5)\n";
    assert_eq!(violated(&format!("{src}{rules}")), ["Forbidden_Bill_1"]);
    let ts = system_from(&src, Bounds::VERIFY);
    assert!(ts.reference().is_some());
    assert_eq!(ts.probe_faults(), Vec::<String>::new());
}

#[test]
fn a_sum_of_two_columns_wants_ints_and_a_number_goes_to_its_own_column() {
    for (from, to, why) in [
        (
            "net: Int",
            "net: Int @null",
            "the base `Bill.net` is Int @null",
        ),
        ("tax: Int", "tax: Money", "the amount `Bill.tax` is Money"),
        (
            "net: Int",
            "net: Int @derived(2 + 1)",
            "the base `Bill.net` is the same number on every row",
        ),
        (
            "net: Int",
            "fee: Int @null\n  net: Int @derived(tax - fee)",
            "the base `Bill.net` is null while `fee` is",
        ),
        (
            "Bill.net + Bill.tax",
            "Bill.net + 1",
            "a number is added to `Bill.total` itself only",
        ),
    ] {
        let src = BILLS.replace(from, to);
        let reasons = offset_reasons(&src);
        assert!(
            reasons.iter().any(|r| r.starts_with(why)),
            "{why}: {reasons:?}"
        );
    }
}

/// The column written has no value on a created row, on whichever side it stands; on a row the
/// step updates it is what the row held.
#[test]
fn a_created_row_adds_nothing_to_its_own_column() {
    let line = "sets(Charge, Receipt.due == Bill.net - Bill.tax)";
    for own in ["Bill.net - Receipt.due", "Receipt.due + Bill.net"] {
        let src = BILLS.replace(line, &format!("sets(Charge, Receipt.due == {own})"));
        assert!(
            (build_diags(&src).iter()).any(|d| matches!(d,
                StateDiag::OffsetOnCreatedRow { column, .. } if column == "Receipt.due")),
            "{own}"
        );
    }
    let src = BILLS.replace(
        "Bill.total == Bill.net + Bill.tax",
        "Bill.net == Bill.tax - Bill.net",
    );
    assert!(build_diags(&src).is_empty());
}

/// With a `@default` the created row has a value to add to: the column starts there.
#[test]
fn a_created_row_adds_to_its_default() {
    let shelf = SHELF
        .replace(
            "sets(Take, Bin.held == Bin.held - Pick.qty)",
            "sets(Take, Pick.qty == Pick.qty + Bin.held)",
        )
        .replace("chooses(Take, Pick.qty)\n", "")
        .replace("updates(Take, Bin)\n", "")
        .replace("held: Int @default(3)", "held: Int @default(1)");
    let without = shelf.replace("qty: Int @default(1)", "qty: Int");
    let refused = |src: &str| {
        (build_diags(src).iter()).any(|d| matches!(d, StateDiag::OffsetOnCreatedRow { .. }))
    };
    assert!(refused(&without));
    assert!(!refused(&shelf), "{:?}", build_diags(&shelf));
    let rules = "forbidden(Pick, qty == 1)\nforbidden(Pick, qty == 2)\n";
    assert_eq!(violated(&format!("{shelf}{rules}")), ["Forbidden_Pick_1"]);
}
