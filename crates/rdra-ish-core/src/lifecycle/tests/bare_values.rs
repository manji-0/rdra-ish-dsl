//! States read a comparison the way the analysis resolved it: a value, or a column.

use super::*;
use crate::lifecycle::InvKind;

const ORDER: &str = r#"
entity Order "注文" {
  id: Int @pk
  paid: Bool
  status: Enum(pending, paid, cancelled) @default(pending)
  previous: Enum(pending, paid, cancelled) @default(pending)
}
usecase Place "注文"
usecase Pay "支払"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
"#;

fn violated(d: &Derived, kind: InvKind) -> bool {
    d.has(
        "Order",
        |x| matches!(x, StateDiag::ConstraintViolated { text, .. } if text.kind() == kind),
    )
}

fn unsupported(d: &Derived) -> bool {
    d.has("Order", |x| {
        matches!(x, StateDiag::UnsupportedComparison { .. })
    })
}

#[test]
fn a_value_named_like_a_column_is_checked_as_the_value() {
    // `Pay` reaches status = paid with paid = false.
    let d = derive_src(&format!(
        "{ORDER}\nforbidden(Order, status == paid, paid == false)"
    ));
    assert!(!unsupported(&d));
    assert!(violated(&d, InvKind::Forbidden));
}

#[test]
fn not_equal_to_a_value_is_checked() {
    let d = derive_src(&format!("{ORDER}\nforbidden(Order, status != pending)"));
    assert!(!unsupported(&d));
    assert!(violated(&d, InvKind::Forbidden));
    let d = derive_src(&format!(
        "{ORDER}\nforbidden(Order, status != cancelled, status != paid, status != pending)"
    ));
    assert!(!violated(&d, InvKind::Forbidden));
}

#[test]
fn a_qualified_rhs_compares_two_enum_columns() {
    // `previous` stays pending, so `Pay` makes the two columns differ.
    let d = derive_src(&format!(
        "{ORDER}\nforbidden(Order, status != Order.previous)"
    ));
    assert!(!unsupported(&d));
    assert!(violated(&d, InvKind::Forbidden));
}

#[test]
fn a_check_on_an_enum_value_is_checked() {
    let d = derive_src(
        r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  paid: Bool @default(false) @check(status == pending or paid == true)
}
usecase Place "注文"
usecase Pay "支払"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
"#,
    );
    assert!(!unsupported(&d));
    assert!(d.has("Order", |x| matches!(
        x,
        StateDiag::ConstraintViolated { .. }
    )));
}

/// The comparisons `UnsupportedComparison` names on a model of `Unit` with `lines`.
fn refused(lines: &str) -> Vec<String> {
    let d = derive_src(&format!(
        r#"
entity Unit "組織" {{
  id: Int @pk
  level: Int @default(1)
  cap: Int @default(3)
  code: Int @null
  kind: Enum(a, b) @default(a)
  was: Enum(a, b) @default(a)
  parent_id: Int @null
}}
entity Item "品" {{
  id: Int @pk
  unit_id: Int
  size: Int @default(1)
}}
relate(Unit, Unit, N:1).optional().role(parent).key(parent_id)
relate(Item, Unit, N:1).key(unit_id)
usecase Make "作成"
usecase Grow "拡張"
usecase Add "追加"
creates(Make, Unit)
updates(Grow, Unit)
sets(Grow, Unit.level == 2)
sets(Grow, Unit.code == 1)
sets(Grow, Unit.kind == b)
creates(Add, Item)
sets(Add, Item.size == 2)
{lines}
"#
    ));
    let mut found: Vec<String> = (d.diags.iter())
        .filter_map(|x| match &x.diag {
            StateDiag::UnsupportedComparison {
                comparison, reason, ..
            } => {
                assert!(reason.contains("of the same row"), "{reason}");
                Some(comparison.clone())
            }
            _ => None,
        })
        .collect();
    found.dedup();
    found
}

/// Both sides of `level == level` are read on one row, so it holds always or never and never
/// compares two rows. Every operator is refused, in each place a comparison is read: a local
/// rule, a rule over two entities, an applied condition, a `@check`, and a property.
#[test]
fn a_comparison_of_a_column_with_itself_is_refused() {
    for op in ["==", "!=", "<", "<=", ">", ">="] {
        let rule = refused(&format!("forbidden(Unit, level {op} level)"));
        assert_eq!(rule.len(), 1, "{op}: {rule:?}");
        let cross = refused(&format!(
            "forbidden(Item, Unit, Item.size == 2, Unit.level {op} Unit.level).along(Item, Unit)"
        ));
        assert_eq!(cross, [format!("Unit.level {op} Unit.level")]);
        let guard = refused(&format!(
            "condition Same \"同じ\"\nholds(Same, Unit.level {op} Unit.level)\napplies_to(Same, Grow)"
        ));
        assert_eq!(guard.len(), 1, "{op}: {guard:?}");
        let property = refused(&format!("property P\n  always(Unit.level {op} Unit.level)"));
        assert_eq!(
            property,
            [format!("property P: Unit.level {op} Unit.level")]
        );
    }
    for column in ["code", "kind", "parent_id"] {
        let rule = refused(&format!("forbidden(Unit, {column} != Unit.{column})"));
        assert_eq!(rule.len(), 1, "{column}: {rule:?}");
    }
}

#[test]
fn a_check_of_a_column_with_itself_is_refused() {
    let d = derive_src(
        r#"
entity Unit "組織" {
  id: Int @pk
  level: Int @default(1) @check(level <= level)
}
usecase Make "作成"
creates(Make, Unit)
"#,
    );
    assert!(d.has("Unit", |x| matches!(
        x,
        StateDiag::UnsupportedComparison { .. }
    )));
}

/// Two columns of one row, columns of two joined rows, and `== present` stay comparisons.
#[test]
fn a_comparison_of_two_columns_or_two_rows_is_not_refused() {
    for lines in [
        "forbidden(Unit, level > cap)",
        "forbidden(Unit, kind != Unit.was)",
        "forbidden(Unit, code == present)",
        "forbidden(Item, Unit, Item.size > Unit.level).along(Item, Unit)",
        "property P\n  always(Unit.level <= Unit.cap)",
    ] {
        assert_eq!(refused(lines), Vec::<String>::new(), "{lines}");
    }
}
