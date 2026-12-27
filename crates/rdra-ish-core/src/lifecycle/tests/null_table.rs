//! The truth table of a comparison over null in the language reference (§ Null), computed
//! here through the builder and the evaluator, so the table cannot drift from them (claim I2 of
//! docs/theory/claims.md).
//!
//! Each row is a `@check` on a row whose `x` and `y` (`Int @null`) are null and whose `k`
//! (`Int`) is 3: the check fails exactly where the comparison is false. Its negation is a
//! second `@check`. A rule reads every comparison the same way (`forbidden`, `required`,
//! `invariant`, `holds`, `property`), so `@check` stands for all of them.

use super::super::types::{Domain, Value};
use super::{derive_src, system_from, Bounds, StateDiag};

const SHAPES: [(&str, &str); 4] = [("x", "3"), ("x", "k"), ("k", "x"), ("x", "y")];
const OPS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];

/// Whether `expr` and `not (expr)` hold on the row.
fn truth(expr: &str) -> (bool, bool) {
    let src = format!(
        r#"
entity Item "品" {{
  id: Int @pk
  k: Int @default(3)
  y: Int @null
  x: Int @null @check({expr}) @check(not ({expr}))
}}
usecase Make "作成"
creates(Make, Item)
"#
    );
    let d = derive_src(&src);
    let failed = |n: usize| {
        d.diags.iter().any(|x| {
            matches!(&x.diag, StateDiag::ConstraintViolated { name, .. }
                if name == &format!("Check_Item_x_{n}"))
        })
    };
    (!failed(0), !failed(1))
}

fn cell(expr: &str) -> String {
    let word = |b: bool| if b { "true" } else { "false" };
    let (plain, negated) = truth(expr);
    format!("{} / {}", word(plain), word(negated))
}

/// One row per operand shape, one column per operator; a cell is `expr / not (expr)`. Then
/// the comparisons with `null` itself and the sets.
fn table() -> String {
    let mut out = format!(
        "| Operands | {} |\n|---|",
        OPS.map(|op| format!("`{op}`")).join(" | ")
    );
    out.push_str(&"---|".repeat(OPS.len()));
    out.push('\n');
    for (l, r) in SHAPES {
        let cells: Vec<String> = OPS
            .iter()
            .map(|op| cell(&format!("{l} {op} {r}")))
            .collect();
        out.push_str(&format!("| `{l}`, `{r}` | {} |\n", cells.join(" | ")));
    }
    out.push_str("\n| Comparison | Holds / `not` holds |\n|---|---|\n");
    for expr in ["x == null", "x != null", "x in (1, 3)", "x not in (1, 3)"] {
        out.push_str(&format!("| `{expr}` | {} |\n", cell(expr)));
    }
    out
}

/// The table between the markers in docs/language-reference.md is the one the evaluator
/// gives. On a mismatch, paste the printed table between the markers.
#[test]
fn the_null_truth_table_in_the_reference_is_the_evaluators() {
    let reference = include_str!("../../../../../docs/language-reference.md");
    let (begin, end) = (
        "<!-- null-truth-table:begin -->\n",
        "<!-- null-truth-table:end -->",
    );
    let start = reference.find(begin).expect("begin marker") + begin.len();
    let stop = reference.find(end).expect("end marker");
    let documented = reference[start..stop].trim();
    let computed = table();
    assert_eq!(
        documented,
        computed.trim(),
        "the table in docs/language-reference.md (§ Null) differs from the evaluator; it reads:\n{computed}"
    );
}

/// The cells claim I2 names, stated outright so a regenerated table that
/// changed them fails here too.
#[test]
fn null_meets_no_comparison_but_every_ne_and_not_flips_that() {
    assert_eq!(truth("x != 3"), (true, false));
    assert_eq!(truth("x < 3"), (false, true));
    assert_eq!(truth("x == y"), (false, true));
    assert_eq!(truth("x != y"), (true, false));
    assert_eq!(truth("x >= 3"), (false, true));
}

/// An `Item` with a column `u: Tier {attrs}` over a variation of two values, then `lines`.
fn tier(attrs: &str, lines: &str) -> String {
    format!(
        r#"
variation Tier "等級" {{
  basic "一般"
  gold "上位"
}}
entity Item "品" {{
  id: Int @pk
  u: Tier {attrs}
}}
{lines}
"#
    )
}

/// The rules and `after` assertions the run breaks.
fn violated(attrs: &str, lines: &str) -> Vec<String> {
    let d = derive_src(&tier(attrs, lines));
    (d.diags.iter())
        .filter_map(|x| match &x.diag {
            StateDiag::ConstraintViolated { name, .. }
            | StateDiag::AfterAssertViolated { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

const READS: &str = "forbidden(Item, u == present)\nforbidden(Item, u == null)";

/// D2 and D3: null comes first in the domain of a `@null` variation column, as in a `@null`
/// Enum column's, and the base is the `@default`, else null under `@null`, else the first value.
#[test]
fn a_nullable_variation_column_has_null_and_starts_there() {
    let values = || vec!["basic".to_string(), "gold".to_string()];
    let cases = [
        ("@null", Domain::NullableEnum(values()), Value::NULL),
        (
            "@null @default(gold)",
            Domain::NullableEnum(values()),
            Value::at(2),
        ),
        ("", Domain::Enum(values()), Value::at(0)),
        ("@default(gold)", Domain::Enum(values()), Value::at(1)),
    ];
    for (attrs, domain, base) in cases {
        let make = "usecase Make \"作成\"\ncreates(Make, Item)\nforbidden(Item, u == gold)";
        let ts = system_from(&tier(attrs, make), Bounds::STATES);
        let u = (ts.var_ids().find(|v| ts.var_name(*v) == "u")).expect("Item.u");
        let var = ts.var(u);
        assert_eq!((&var.domain, var.base), (&domain, base), "{attrs}");
    }
}

/// A row whose use case leaves the column unset, and a row that exists from the start, hold
/// any value or null (D4, D8), so each of `u == present` and `u == null` is reached.
#[test]
fn an_unset_nullable_variation_column_is_null_or_any_value() {
    for lines in [
        "usecase Make \"作成\"\ncreates(Make, Item)",
        "usecase Look \"参照\"\nreads(Look, Item)",
    ] {
        assert_eq!(
            violated("@null", &format!("{lines}\n{READS}")),
            ["Forbidden_Item_0", "Forbidden_Item_1"],
            "{lines}"
        );
    }
}

/// `sets(.., u == null)` leaves the column null, on a created row and on an updated one, and
/// `sets(.., u == gold)` at that value alone.
#[test]
fn sets_null_leaves_a_nullable_variation_column_null() {
    let make = "usecase Make \"作成\"\ncreates(Make, Item)\n";
    let null =
        format!("{make}sets(Make, Item.u == null)\nafter(Make).assert(Item.u == null)\n{READS}");
    assert_eq!(
        violated("@null @default(gold)", &null),
        ["Forbidden_Item_1"]
    );

    let cleared = format!(
        "{make}sets(Make, Item.u == gold)\nafter(Make).assert(Item.u == gold)\n\
         usecase Clear \"解除\"\nsets(Clear, Item.u == null)\n\
         after(Clear).assert(Item.u == null)\nforbidden(Item, u == basic)"
    );
    assert_eq!(violated("@null", &cleared), Vec::<String>::new());
}
