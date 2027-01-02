//! `sum(..)` and `count(..)` in a comparison: a total over the linked rows.

use super::*;

const ORDER: &str = r#"
entity Order "O" { id: Int @pk  total: Int @default(0)  seen: Int @default(0) }
entity Line "L" { id: Int @pk  amount: Int @range(0..2)  kept: Bool @default(false) }
relate(Line, Order, N:1)
usecase Start "start"
usecase Add "add"
usecase Remove "remove"
creates(Start, Order)
creates(Add, Line)
chooses(Add, Line.amount)
updates(Add, Order)
sets(Add, Order.total == Order.total + Line.amount)
sets(Add, Order.seen == Order.seen + 1)
deletes(Remove, Line)
updates(Remove, Order)
"#;
const BACK: &str = "sets(Remove, Order.total == Order.total - Line.amount)\nsets(Remove, Order.seen == Order.seen - 1)\n";

/// The violated checks of `src` at two rows, by name.
fn violated(src: &str) -> Vec<String> {
    let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    (d.diags.iter())
        .filter(|x| matches!(x.diag, StateDiag::ConstraintViolated { .. }))
        .map(|x| x.diag.name(&[]))
        .collect()
}

#[test]
fn a_total_is_that_of_the_linked_rows() {
    let rules = "required(Order, total == sum(Line.amount), seen == count(Line))\n";
    let none: [&str; 0] = [];
    assert_eq!(violated(&format!("{ORDER}{BACK}{rules}")), none);
    // A removed line that gives nothing back.
    let both = ["Quantifier_Order_0", "Quantifier_Order_1"];
    assert_eq!(violated(&format!("{ORDER}{rules}")), both);
}

#[test]
fn either_side_may_hold_the_total() {
    let rules =
        "required(Order, sum(Line.amount) <= total)\nrequired(Order, total < sum(Line.amount))\n";
    // No line: both are 0, so the second fails.
    assert_eq!(
        violated(&format!("{ORDER}{BACK}{rules}")),
        ["Quantifier_Order_1"]
    );
}

#[test]
fn a_condition_reads_the_rows_before_the_call() {
    let at_most = |n: u8, rule: u8| {
        format!("{ORDER}{BACK}condition Room \"room\"\nholds(Room, sum(Line.amount) <= {n})\napplies_to(Room, Add)\nrequired(Order, sum(Line.amount) <= {rule})\n")
    };
    let none: [&str; 0] = [];
    // A line of 2 comes on top of what the condition read.
    assert_eq!(violated(&at_most(1, 3)), none);
    assert_eq!(violated(&at_most(1, 2)), ["Quantifier_Order_0"]);
}

#[test]
fn a_condition_names_its_row_where_the_keys_do_not() {
    let other = ORDER.replace(
        "usecase Start",
        "entity Bin \"B\" { id: Int @pk }\nrelate(Line, Bin, N:1).optional()\nusecase Start",
    );
    let guard = |row: &str| {
        let src = format!("{other}{BACK}condition Room \"room\"\nholds(Room, {row}sum(Line.amount) <= 1)\napplies_to(Room, Add)\n");
        let (ast, errors) = parse(&src);
        assert!(errors.is_empty(), "{errors:?}");
        let (_, diags) = build_model(&ast);
        (diags.iter().filter(|d| !d.is_warning))
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    };
    assert!(guard("Order, ").is_empty(), "{:?}", guard("Order, "));
    let [err] = &guard("")[..] else {
        panic!("{:?}", guard(""))
    };
    assert!(err.contains("holds(Room, Order, ..)"), "{err}");
}

/// The errors of `rule` beside lines of orders, and a bin nothing links.
fn errors_of(rule: &str) -> Vec<String> {
    let src = format!("{ORDER}{BACK}entity Bin \"B\" {{ id: Int @pk  size: Int }}\ncondition Room \"room\"\n{rule}\napplies_to(Room, Add)\n");
    let (ast, errors) = parse(&src);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, diags) = build_model(&ast);
    (diags.iter().filter(|d| !d.is_warning))
        .map(|d| d.error.to_string())
        .collect()
}

#[test]
fn a_total_of_rows_no_key_links_is_an_error() {
    for (rule, says) in [
        ("holds(Room, Order.seen == 0, sum(Bin.size) <= 1)", "no key links Bin to Order"),
        ("holds(Room, Bin, sum(Line.amount) <= 1)", "no key links Line to Bin"),
        ("holds(Room, sum(Line.amount) <= Bin.size)", "no key links Line to Bin"),
        ("holds(Room, sum(Bin.size) <= 1)", "no key links Bin to a parent"),
        ("holds(Room, Order.seen == 0)\nrequired(Order, total == sum(Bin.size))", "no key links Bin to Order"),
        ("holds(Room, sum(Line.amount, Bin.size == 1) <= 1)\nrequired(Order, sum(Line.amount, Bin.size == 1) <= 1)", "`sum(..)` compares Bin"),
    ] {
        let errors = errors_of(rule);
        assert!(errors.iter().any(|e| e.contains(says)), "{rule}: {errors:?}");
    }
}

#[test]
fn a_condition_compares_a_total_with_a_column_of_its_row() {
    let guard = "condition Room \"room\"\nholds(Room, sum(Line.amount) < Order.seen)\napplies_to(Room, Add)\n";
    let src = format!("{ORDER}{BACK}{guard}required(Order, total == 0)\n");
    // 0 < 0 never holds, so no line is added; without the condition one is.
    let none: [&str; 0] = [];
    assert_eq!(violated(&src), none);
    assert_eq!(violated(&src.replace(guard, "")), ["Required_Order_0"]);
}

#[test]
fn two_counts_are_compared_without_a_column() {
    let rules = "required(Order, count(Line) >= count(Line, kept == true))\nrequired(Order, count(Line) <= count(Line, kept == true))\n";
    assert_eq!(
        violated(&format!("{ORDER}{BACK}{rules}")),
        ["Quantifier_Order_1"]
    );
}

const TRANSFER: &str = r#"
entity Account "A" { id: Int @pk }
entity Transfer "T" { id: Int @pk  amount: Int @range(1..2) }
relate(Transfer, Account, N:1).role(debit)
relate(Transfer, Account, N:1).role(credit)
usecase Open "open"
usecase Move "move"
creates(Open, Account)
creates(Move, Transfer)
chooses(Move, Transfer.amount)
"#;

#[test]
fn a_role_names_one_of_two_keys() {
    let rule = |n: u8, role: &str| {
        format!("{TRANSFER}required(Account, sum(Transfer.amount) <= {n}).role({role})\n")
    };
    // Two transfers of 2 on one account.
    for role in ["debit", "credit"] {
        assert_eq!(violated(&rule(3, role)), ["Quantifier_Account_0"]);
        assert!(violated(&rule(4, role)).is_empty());
    }
    let (ast, _) = parse(&format!(
        "{TRANSFER}required(Account, sum(Transfer.amount) <= 3)\n"
    ));
    let (_, diags) = build_model(&ast);
    let errors: Vec<String> = diags.iter().map(|d| d.error.to_string()).collect();
    assert!(
        errors
            .iter()
            .any(|e| e.contains("2 keys link Transfer to Account: debit, credit")),
        "{errors:?}"
    );
}

#[test]
fn a_path_reaches_the_rows_of_every_row_between() {
    let shop = r#"
entity Shop "S" { id: Int @pk }
entity Order "O" { id: Int @pk }
entity Line "L" { id: Int @pk  amount: Int @range(0..2) }
relate(Order, Shop, N:1)
relate(Line, Order, N:1)
usecase Open "open"
usecase Start "start"
usecase Add "add"
creates(Open, Shop)
creates(Start, Order)
creates(Add, Line)
chooses(Add, Line.amount)
"#;
    let rule =
        |n: u8| format!("required(Shop, sum(Line.amount) <= {n}).along(Shop, Order, Line)\n");
    assert!(violated(&format!("{shop}{}", rule(4))).is_empty());
    assert_eq!(
        violated(&format!("{shop}{}", rule(3))),
        ["Quantifier_Shop_0"]
    );
    // In a condition the order between is the one row the call adds to: a second order of the
    // shop has a total of its own.
    let guard = "condition Empty \"empty\"\nholds(Empty, sum(Line.amount) == 0).along(Shop, Order, Line)\napplies_to(Empty, Add)\n";
    assert_eq!(
        violated(&format!("{shop}{guard}{}", rule(2))),
        ["Quantifier_Shop_0"]
    );
    let of_order = "required(Order, sum(Line.amount) <= 2)\n";
    assert!(violated(&format!("{shop}{guard}{of_order}")).is_empty());
}

/// The names of what `verify`'s exploration reports on orders with a limit and chosen amounts.
fn reports(amount: &str, rules: &str) -> Vec<String> {
    let src = format!("entity Order \"O\" {{ id: Int @pk  cap: Int @default(30) }}\nentity Line \"L\" {{ id: Int @pk  amount: Int {amount} }}\nrelate(Line, Order, N:1)\nusecase Start \"start\"\nusecase Add \"add\"\ncreates(Start, Order)\ncreates(Add, Line)\nchooses(Add, Line.amount)\n{rules}\n");
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    (d.diags.iter().map(|x| x.diag.name(&[])))
        .filter(|name| name.contains("Quantifier"))
        .collect()
}

#[test]
fn a_total_is_held_to_a_number_past_the_int_range() {
    assert_eq!(
        reports("", "required(Order, sum(Line.amount) <= 500)"),
        ["Quantifier_Order_0"]
    );
}

#[test]
fn a_limit_no_total_of_the_run_comes_to_is_vacuous() {
    for rule in [
        "required(Order, count(Line) <= cap)",
        "required(Order, count(Line) < cap)",
        "required(Order, cap >= sum(Line.amount))",
        "required(Order, sum(Line.amount) <= 20)",
        "required(Order, sum(Line.amount) < 10)",
    ] {
        assert_eq!(
            reports("@range(1..4)", rule),
            ["Vacuous_Quantifier_Order_0"],
            "{rule}"
        );
    }
    // Two lines of 4 come to 8, one short of 9.
    for rule in [
        "sum(Line.amount) <= 8",
        "sum(Line.amount) < 9",
        "sum(Line.amount) >= 0",
    ] {
        let got = reports("@range(0..4)", &format!("required(Order, {rule})"));
        assert!(got.is_empty(), "{rule}: {got:?}");
    }
}

#[test]
fn a_total_goes_past_the_int_range() {
    // Two lines of 2 are 4, past `Int 0..3`.
    let model = model_from(
        &format!("{ORDER}required(Order, sum(Line.amount) != 4)\n")
            .replace("sets(Add, Order.total == Order.total + Line.amount)\n", ""),
    );
    let bounds = Bounds::uniform(std::num::NonZeroU8::new(2).expect("two"), 3);
    let d = derive_scoped(&model, bounds, &Scope::ALL);
    let broken = |x: &Diag| matches!(x.diag, StateDiag::ConstraintViolated { .. });
    assert!(d.diags.iter().any(broken), "{:?}", d.diags);
}
