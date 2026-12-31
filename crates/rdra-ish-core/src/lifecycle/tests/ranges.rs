//! `@range` on a number column a run holds: every step leaves the column inside it.

use super::*;
use crate::diagnostics::RdraError;
use crate::lifecycle::types::{GuardWhy, VarDecl, VarKind};

const CART: &str = r#"
entity Cart "Cart" {
  id: Int @pk
  qty: Int @range(1..3)
  price: Money @range(1..*)
}
usecase Open "open"
creates(Open, Cart)
chooses(Open, Cart.qty)
chooses(Open, Cart.price)
usecase More "more"
updates(More, Cart)
sets(More, Cart.qty == Cart.qty + 1)
forbidden(Cart, Cart.qty == 5)
forbidden(Cart, Cart.price == 5)
"#;

fn state_diags(src: &str) -> Vec<String> {
    let built = built_from(src, Bounds::STATES);
    built.diags.iter().map(|d| d.diag.to_string()).collect()
}

/// The numbers `column` of the one entity takes in any reached state.
fn numbers(src: &str, column: &str) -> Vec<String> {
    let rows = derive_src(src).rows("Cart");
    let mut out: Vec<String> = (rows.iter())
        .flat_map(|row| row.split([' ', ',']))
        .filter_map(|cell| cell.strip_prefix(&format!("{column}=")))
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn a_run_holds_the_numbers_of_the_range_alone() {
    assert_eq!(numbers(CART, "qty"), ["1", "2", "3"]);
    assert_eq!(numbers(CART, "price"), ["1", "2", "3", "4", "5", "6"]);
    let guards = |src: &str| {
        let ts = system_from(src, Bounds::STATES);
        let all = ts.actions.iter().flat_map(|a| &a.guards);
        all.filter(|g| g.why == GuardWhy::Range).count()
    };
    // Two chosen numbers and a sum.
    assert_eq!(guards(CART), 3);
    assert_eq!(guards(&CART.replace("1..*", "0..*")), 2);
}

/// A column no rule reads and no step adds to has no variable, with a range or without.
#[test]
fn a_range_alone_makes_no_variable() {
    let src = CART.replace("forbidden(Cart, Cart.price == 5)", "");
    let ts = system_from(&src, Bounds::STATES);
    assert!(ts
        .vars()
        .iter()
        .all(|v| !format!("{:?}", v.kind).contains("price")));
}

#[test]
fn a_created_row_starts_in_the_range() {
    let unset = CART.replace("chooses(Open, Cart.qty)", "");
    assert_eq!(
        state_diags(&unset),
        ["Open creates a row and gives Cart.qty no value, and it starts at 0, outside its @range(1..3); write its value with `chooses`, `sets` or `@default`"]
    );
    for column in [
        "@range(1..3) @default(2)",
        "@range(0..3)",
        "@range(1..3) @null",
    ] {
        let src = unset.replace("qty: Int @range(1..3)", &format!("qty: Int {column}"));
        let src = match column.contains("@null") {
            true => src.replace(
                "sets(More, Cart.qty == Cart.qty + 1)",
                "sets(More, Cart.qty == 1)",
            ),
            false => src,
        };
        assert_eq!(state_diags(&src), Vec::<String>::new(), "{column}");
    }
}

#[test]
fn a_range_a_run_cannot_hold_is_a_warning() {
    let of = |range: &str| {
        let src = CART.replace("@range(1..3)", range);
        (state_diags(&src), numbers(&src, "qty"))
    };
    // Past 0..5, a run holds the lowest two and the highest, and what is counted from the lowest.
    let (diags, held) = of("@range(6..9)");
    assert_eq!(diags, Vec::<String>::new());
    assert_eq!(held, ["6", "7", "8", "9"]);
    let (diags, held) = of("@range(3000000000..4000000000)");
    assert_eq!(
        diags,
        ["no number of the @range(3000000000..4000000000) of Cart.qty is in 0..5, so the column is explored as 0..5, without its range"]
    );
    assert_eq!(held, ["0", "1", "2", "3", "4", "5", "6"]);
    let (diags, held) = of("@range(-3..2)");
    assert_eq!(
        diags,
        ["the @range(-3..2) of Cart.qty holds numbers below 0, and the column is explored in 0..5 alone"]
    );
    assert_eq!(held, ["0", "1", "2"]);
}

/// A run holds 1, 2, .. of `0.01..*`: a rule that 0.5 breaks would pass without a word.
#[test]
fn a_fraction_bound_a_run_cuts_is_a_warning() {
    let src = CART
        .replace("Cart.price == 5", "Cart.price < 1")
        .replace("1..*", "0.01..*");
    assert_eq!(
        state_diags(&src),
        ["the @range(0.01..*) of Cart.price holds fractions between its bound and the next integer, and the column is explored in integers alone: a rule that only a fraction breaks is not found"]
    );
    assert_eq!(numbers(&src, "price"), ["1", "2", "3", "4", "5"]);
    let whole = src.replace("0.01..*", "0..99.99");
    assert_eq!(state_diags(&whole), Vec::<String>::new());
}

/// The number of an identity column starts at the lowest of its range, not at 0.
#[test]
fn a_generated_number_starts_in_the_range() {
    let src = CART
        .replace(
            "Int @range(1..3)",
            "Int @unique @generated(identity) @range(1..*)",
        )
        .replace("chooses(Open, Cart.qty)", "")
        .replace(
            "sets(More, Cart.qty == Cart.qty + 1)",
            "sets(More, Cart.price == Cart.qty)",
        );
    let diags = state_diags(&src);
    assert!(
        diags.iter().all(|d| !d.contains("starts at 0")),
        "{diags:?}"
    );
    assert_eq!(numbers(&src, "qty"), ["1"]);
}

/// TLC reads no number past 32 bits, and a run holds none past `--int-range-max`.
#[test]
fn a_bound_no_run_reaches_is_no_guard() {
    let src = CART
        .replace("1..3", "0..5000000000")
        .replace("1..*", "0..*");
    let ts = system_from(&src, Bounds::STATES);
    let mut guards = ts.actions.iter().flat_map(|a| &a.guards);
    assert!(guards.all(|g| g.why != GuardWhy::Range));
}

#[test]
fn a_copy_between_conditions_no_value_meets_together_is_an_error() {
    let errors = |from: &str, to: &str| -> Vec<String> {
        let src = format!(
            "entity A \"A\" {{\n  id: Int @pk\n  v: {from} @null\n}}\n\
             entity B \"B\" {{\n  id: Int @pk\n  v: {to} @null\n}}\n\
             usecase Copy \"copy\"\nreads(Copy, A)\ncreates(Copy, B)\nsets(Copy, B.v == A.v)\n"
        );
        let (ast, _) = parse(&src);
        let (_, diags) = build_model(&ast);
        diags.iter().map(|d| d.error.to_string()).collect()
    };
    for (from, to) in [
        ("String(1..2)", "String @format(email)"),
        ("String @format(email)", "String(2)"),
        ("String @format(email)", "String @format(base64)"),
        ("String(4..8)", "String(12..*)"),
        ("Int @range(1..3)", "Int @range(4..*)"),
        ("Decimal(3, 0)", "Decimal(8, 0) @range(1000..*)"),
    ] {
        let found = errors(from, to);
        assert!(
            matches!(&found[..], [e] if e.starts_with("CopyOutsideCondition: ")),
            "{from} to {to}: {found:?}"
        );
    }
    assert_eq!(
        errors("String(1..2)", "String(3..9) @format(email)"),
        ["CopyOutsideCondition: Copy sets B.v (String(3..9) @format(email)) to the value of A.v (String(1..2)), and no value meets both conditions"]
    );
    for (from, to) in [
        ("String(1..3)", "String @format(email)"),
        ("String(4..8)", "String(8..12)"),
        ("String", "String(12..*)"),
        ("Int @range(1..3)", "Int @range(3..*)"),
        ("Int", "Money(8, 2) @range(0.01..*)"),
    ] {
        assert_eq!(errors(from, to), Vec::<String>::new(), "{from} to {to}");
    }
}

#[test]
fn a_literal_outside_the_range_is_an_error_of_its_line() {
    let src = CART.replace("chooses(Open, Cart.qty)", "sets(Open, Cart.qty == 0)");
    let (ast, _) = parse(&src);
    let (_, diags) = build_model(&ast);
    let [diag] = &diags[..] else {
        panic!("{diags:?}");
    };
    assert!(matches!(diag.error, RdraError::ValueOutsideRange { .. }));
    assert_eq!(
        diag.error.to_string(),
        "ValueOutsideRange: Open sets Cart.qty to 0, outside its `@range(1..3)`"
    );
}

/// Two columns, `Cart.qty` compared with 90 constants and `Cart.price` with 1000; `more` is added.
fn crowded(more: &str) -> TransitionSystem {
    let many: Vec<String> = (0..90).map(|i| (2000 + 10 * i).to_string()).collect();
    let src = CART
        .replace(" @range(1..3)", "")
        .replace(" @range(1..*)", "")
        .replace("Cart.price == 5", "Cart.price > 1000")
        .replace(
            "Cart.qty == 5",
            &format!("Cart.qty in ({})", many.join(", ")),
        );
    system_from(&format!("{src}{more}"), Bounds::STATES)
}

fn column_ints(ts: &TransitionSystem, column: &str) -> String {
    let is = |v: &&VarDecl| matches!(&v.kind, VarKind::Column { column: c, .. } if c == column);
    let decl = ts.vars().iter().find(is).expect("the column has a var");
    decl.ints().expect("a number column").to_string()
}

/// The constants of a column take no room from one that nothing joins to it.
#[test]
fn a_column_leaves_out_numbers_for_its_own_constants_alone() {
    let ts = crowded("");
    assert_eq!(column_ints(&ts, "price"), "0..5, 999..1001");
    let qty = column_ints(&ts, "qty");
    assert!(qty.starts_with("0..5, 2000, 2010, "), "{qty}");
    let joined = crowded("forbidden(Cart, Cart.qty > Cart.price)");
    let qty = column_ints(&joined, "qty");
    assert!(qty.starts_with("0..5, 1000, 2000, "), "{qty}");
    assert_eq!(column_ints(&joined, "price"), qty);
}
