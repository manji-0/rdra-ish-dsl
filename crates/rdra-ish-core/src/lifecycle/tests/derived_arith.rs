//! An arithmetic `@derived` column read by a rule, a condition or a property: the value its
//! expression has in the state, with no var of its own.

use super::*;

const LINE: &str = r#"
entity Line "明細" {
  id: Int @pk
  qty: Int
  price: Int
  off: Int @null
  total: Int @derived(qty * price)
  net: Int @null @derived(total - off)
  double: Int @derived(total + total)
  big: Bool @derived(total >= 25)
  paid: Bool @default(false)
}
usecase Add "追加"
usecase Cut "値引き"
usecase Pay "支払い"
creates(Add, Line)
chooses(Add, Line.qty)
chooses(Add, Line.price)
sets(Cut, Line.off == 2)
sets(Pay, Line.paid == true)
"#;

fn violated(d: &Derived) -> bool {
    let views = d.views.iter().flat_map(|v| &v.diagnostics);
    let all: Vec<&StateDiag> = views.chain(d.diags.iter().map(|d| &d.diag)).collect();
    let unread = (all.iter()).find(|x| {
        matches!(
            x,
            StateDiag::DerivedColumnRead { .. }
                | StateDiag::IntLiteralOutOfBounds { .. }
                | StateDiag::UnsupportedComparison { .. }
        )
    });
    assert!(unread.is_none(), "{unread:?}");
    all.iter()
        .any(|x| matches!(x, StateDiag::ConstraintViolated { .. }))
}

fn broken(rules: &str) -> bool {
    violated(&derive_src(&format!("{LINE}{rules}\n")))
}

/// At Int 0..5: `total` runs to 25, `double` to 50, and `net` down to -2. A rule that names a 5
/// of a column has the run hold 6 there too.
#[test]
fn a_rule_reads_the_true_value() {
    for (rule, want) in [
        ("forbidden(Line, total == 25)", true),
        // The columns it is worked out from hold the constants it is compared with: 1 times 7.
        ("forbidden(Line, total in (7, 18))", true),
        ("forbidden(Line, total == 7, qty > 1, price > 1)", false),
        ("forbidden(Line, total > 24, qty < 5)", true),
        ("forbidden(Line, total > 24, qty < 5, price < 6)", false),
        ("forbidden(Line, double == 50)", true),
        ("forbidden(Line, double != 50, total == 25)", false),
        ("forbidden(Line, big == true)", true),
        ("forbidden(Line, big == true, price < 5)", true),
        ("forbidden(Line, big == true, price < 5, qty < 6)", false),
        ("forbidden(Line, net < 0)", true),
        ("forbidden(Line, net < 0, total > 1)", false),
        ("forbidden(Line, total < qty, price > 0)", false),
        ("forbidden(Line, total < qty)", true),
    ] {
        assert_eq!(broken(rule), want, "{rule}");
    }
}

/// `net` is null while `off` is, and a null number is equal to nothing and less than nothing.
#[test]
fn a_null_operand_makes_the_value_null() {
    for (rule, want) in [
        ("forbidden(Line, net == null)", true),
        ("forbidden(Line, net == null, off == present)", false),
        ("forbidden(Line, net == present)", true),
        ("forbidden(Line, net == present, off == null)", false),
        ("forbidden(Line, net <= 25, off == null)", false),
        ("forbidden(Line, net == total)", false),
        ("forbidden(Line, net == off, off == null)", false),
        ("forbidden(Line, net == off, off == present)", true),
    ] {
        assert_eq!(broken(rule), want, "{rule}");
    }
}

#[test]
fn a_condition_reads_it_before_the_step_and_after() {
    let small = "condition Small \"少額\"\nholds(Small, Line.total <= 6)\n";
    let rule = "forbidden(Line, paid == true, total > 6)";
    assert!(broken(rule));
    assert!(!broken(&format!("{small}applies_to(Small, Pay)\n{rule}")));
    // On the row the use case creates it reads the numbers the caller chooses.
    assert!(!broken(&format!(
        "{small}applies_to(Small, Add)\nforbidden(Line, total > 6)"
    )));
    assert!(broken(&format!(
        "{small}applies_to(Small, Add)\nforbidden(Line, total == 6)"
    )));
}

/// Two rows, and a parent's column.
#[test]
fn a_rule_over_two_rows_reads_it_on_each() {
    let src = |rule: &str| {
        format!(
            r#"
entity Order "注文" {{ id: Int @pk  cap: Int @default(3) }}
entity Line "明細" {{ id: Int @pk  qty: Int  price: Int  total: Int @derived(qty * price) }}
relate(Line, Order, N:1)
usecase Open "開始"
usecase Add "追加"
creates(Open, Order)
creates(Add, Line)
chooses(Add, Line.qty)
chooses(Add, Line.price)
condition Fits "上限以内"
holds(Fits, Line.total <= Order.cap)
applies_to(Fits, Add)
condition Fresh "同じ合計の明細がない"
holds(Fresh, Line).none(Line).same(order_id, total)
applies_to(Fresh, Add)
{rule}
"#
        )
    };
    let at = Bounds::uniform(std::num::NonZeroU8::new(2).unwrap(), 3);
    let verdict = |rule: &str| {
        violated(&derive_scoped(
            &model_from(&src(rule)),
            at.clone(),
            &Scope::ALL,
        ))
    };
    let cap =
        |op: &str| format!("forbidden(Line, Order, Line.total {op} Order.cap).along(Line, Order)");
    assert!(!verdict(&cap(">")));
    assert!(verdict(&cap("==")));
}

fn diags(rule: &str) -> Vec<StateDiag> {
    let src = format!(
        r#"
entity Order "注文" {{ id: Int @pk }}
entity Line "明細" {{
  id: Int @pk
  order_id: Int
  a: Int
  of_key: Int @derived(order_id * 2)
  a2: Int @derived(a * a)
  a4: Int @derived(a2 * a2)
  a8: Int @derived(a4 * a4)
  a16: Int @derived(a8 * a8)
  less: Int @derived(a - 3)
  d1: Int @derived(a + a)
  d2: Int @derived(d1 + d1)
  d3: Int @derived(d2 + d2)
  d4: Int @derived(d3 + d3)
  d5: Int @derived(d4 + d4)
  d6: Int @derived(d5 + d5)
  d7: Int @derived(d6 + d6)
}}
relate(Line, Order, N:1).key(order_id)
usecase Open "開始"
usecase Add "追加"
creates(Open, Order)
creates(Add, Line)
chooses(Add, Line.a)
{rule}
"#
    );
    built_from(&src, Bounds::STATES)
        .diags
        .into_iter()
        .map(|d| d.diag)
        .collect()
}

/// What the lifecycle cannot work out is an error, never a verdict: a key's value, a number
/// some engine cannot hold, and a literal the value never reaches.
#[test]
fn a_value_the_lifecycle_cannot_work_out_is_an_error() {
    let read = |rule: &str, column: &str, why: &str| {
        let found = diags(rule);
        assert!(
            found.iter().any(|d| matches!(d,
                StateDiag::DerivedColumnRead { column: c, reason, .. }
                    if c == column && reason.contains(why))),
            "{rule}: {found:?}"
        );
    };
    read(
        "forbidden(Line, of_key > 3)",
        "Line.of_key",
        "order_id, a key",
    );
    read(
        "forbidden(Line, a16 > 3)",
        "Line.a16",
        "can pass 2147483647",
    );
    // `d6` holds 63 operations, `d7` 127.
    read(
        "forbidden(Line, d7 > 3)",
        "Line.d7",
        "more than 64 operations",
    );
    for fine in ["a8", "d6"] {
        assert!(!diags(&format!("forbidden(Line, {fine} > 3)"))
            .iter()
            .any(|d| matches!(d, StateDiag::DerivedColumnRead { .. })));
    }
    let past = |rule: &str| {
        diags(rule).iter().find_map(|d| match d {
            StateDiag::IntLiteralOutOfBounds { value, max, .. } => Some((*value, *max)),
            _ => None,
        })
    };
    // `a` holds 19, 20 and 21, and three less is 18 at most.
    assert_eq!(past("forbidden(Line, less == 20)"), Some((20, 18)));
    // A column holds the constants it is compared with, and so do the ones it is worked out from.
    assert_eq!(past("forbidden(Line, a2 > 26)"), None);
    assert_eq!(past("forbidden(Line, a > 6)"), None);
    assert_eq!(
        past("forbidden(Line, a > 6)\nforbidden(Line, a2 > 26)"),
        None
    );
}
