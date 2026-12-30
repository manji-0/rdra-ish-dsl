//! A logical `@derived` column that reads another derived column: null passes through the
//! chain as it does when the expressions are inlined by hand (SQL's three values).

use super::*;
use crate::lifecycle::InvKind;

fn violated(d: &Derived) -> bool {
    d.has(
        "Item",
        |x| matches!(x, StateDiag::ConstraintViolated { text, .. } if text.kind() == InvKind::Forbidden),
    )
}

/// Make creates an Item with `x` null and Fill sets `x` to 2; nothing sets it to 0, so no
/// derived column below is ever false. `d1` reads `d0` and `d2` reads `d1`, each null while
/// `x` is; `dz` reads `d0 == null`, which is two-valued, and `dp` lists `present`, which the
/// shortcut for Bool values does not take.
fn model(rule: &str) -> String {
    format!(
        r#"
entity Item "品目" {{
  id: Int @pk
  x: Int @null
  d0: Bool @null @derived(x >= 1)
  d1: Bool @null @derived(d0 == true)
  d2: Bool @null @derived(d1 != false)
  dz: Bool @null @derived(d0 == null)
  dp: Bool @null @derived(d0 in (true, present))
}}
usecase Make "作成"
usecase Fill "記入"
creates(Make, Item)
sets(Fill, Item.x == 2)
{rule}
"#
    )
}

fn check(cases: &[(&str, bool)]) {
    for (rule, broken) in cases {
        let d = derive_src(&model(rule));
        assert_eq!(violated(&d), *broken, "{rule}: {:?}", d.diags);
    }
}

#[test]
fn a_derived_column_over_a_null_operand_is_null() {
    check(&[
        ("forbidden(Item, d0 == null)", true),
        ("forbidden(Item, d0 == false)", false),
        ("forbidden(Item, d0 == true, x == null)", false),
    ]);
}

#[test]
fn null_passes_through_a_two_link_chain() {
    check(&[
        ("forbidden(Item, d1 == null)", true),
        ("forbidden(Item, d1 == null, x == 2)", false),
        ("forbidden(Item, d1 == false)", false),
        // A rule reads `!=` two-valued: a null d1 is not true.
        ("forbidden(Item, d1 != true, x == null)", true),
        ("forbidden(Item, d1 != true, x == 2)", false),
        ("forbidden(Item, d1 == true, x == null)", false),
        ("forbidden(Item, d1 == true)", true),
        ("forbidden(Item, d1 == present, x == null)", false),
    ]);
}

#[test]
fn null_passes_through_a_three_link_chain() {
    check(&[
        ("forbidden(Item, d2 == null)", true),
        ("forbidden(Item, d2 == null, x == 2)", false),
        ("forbidden(Item, d2 == false)", false),
        ("forbidden(Item, d2 != true, x == null)", true),
        ("forbidden(Item, d2 == true, x == null)", false),
        ("forbidden(Item, d2 == true)", true),
    ]);
}

#[test]
fn a_derived_column_that_asks_for_null_or_lists_present_reads_it_as_written() {
    check(&[
        // `d0 == null` is true while x is null and false once it is 2: never null.
        ("forbidden(Item, dz == null)", false),
        ("forbidden(Item, dz == true, x == null)", true),
        ("forbidden(Item, dz == false, x == 2)", true),
        ("forbidden(Item, dz == true, x == 2)", false),
        // `d0 in (true, present)`: `true` is unknown on a null d0 and `present` false there.
        ("forbidden(Item, dp == null)", true),
        ("forbidden(Item, dp == null, x == 2)", false),
        ("forbidden(Item, dp == false)", false),
    ]);
}

/// A Bool column that reads an arithmetic one is unknown where that one is null.
#[test]
fn a_chain_through_an_arithmetic_derived_column_passes_null_on() {
    for (rule, broken) in [
        ("forbidden(Item, dn == null)", true),
        ("forbidden(Item, dn == null, x == present)", false),
        ("forbidden(Item, dn == true)", true),
        ("forbidden(Item, dn == false)", false),
    ] {
        let d = derive_src(&format!(
            r#"
entity Item "品目" {{
  id: Int @pk
  x: Int @null
  n: Int @null @derived(x + 1)
  dn: Bool @null @derived(n >= 3)
}}
usecase Make "作成"
usecase Fill "記入"
creates(Make, Item)
sets(Fill, Item.x == 2)
{rule}
"#
        ));
        assert_eq!(violated(&d), broken, "{rule}: {:?}", d.diags);
    }
}
