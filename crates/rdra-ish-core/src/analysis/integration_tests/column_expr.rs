use crate::analysis::build_model;
use crate::diagnostics::{Diagnostic, RdraError};
use crate::model::*;
use rdra_ish_syntax::parse;

fn build(src: &str) -> (SemanticModel, Vec<Diagnostic>) {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    build_model(&ast)
}

fn errors(src: &str) -> Vec<RdraError> {
    build(src)
        .1
        .into_iter()
        .filter(|d| !d.is_warning)
        .map(|d| d.error)
        .collect()
}

fn column<'m>(model: &'m SemanticModel, entity: &str, column: &str) -> &'m ModelColumn {
    model
        .entities
        .values()
        .find(|e| e.id == entity)
        .and_then(|e| e.columns.iter().find(|c| c.name == column))
        .unwrap()
}

#[test]
fn a_check_resolves_to_a_typed_condition_over_its_entity() {
    let src = r#"entity Item "Item" {
  id: Int @pk
  qty: Int @check(qty >= 1 and not qty > stock)
  stock: Int
  net: Int @derived(stock - qty)
}"#;
    let (model, diags) = build(src);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let qty = column(&model, "Item", "qty");
    assert_eq!(qty.check_constraints.len(), 1);
    assert_eq!(qty.checks_display(), "(qty >= 1) and (not (qty > stock))");
    assert!(qty.check_constraints[0].site.is_some());
    // The emitters print what `rdra-ish fmt` writes.
    let formatted = rdra_ish_syntax::format_source(src).unwrap();
    assert!(
        formatted.contains(&format!("@check({})", qty.checks_display())),
        "{formatted}"
    );
    let net = column(&model, "Item", "net").derived_display();
    assert!(
        formatted.contains(&format!("@derived({net})")),
        "{formatted}"
    );
}

#[test]
fn a_check_naming_a_missing_column_is_unknown_column() {
    let errs = errors(r#"entity Item "Item" { id: Int @pk qty: Int @check(count >= 1) }"#);
    assert!(
        matches!(&errs[..], [RdraError::UnknownColumn { entity, col }] if entity == "Item" && col == "count"),
        "{errs:?}"
    );
}

#[test]
fn a_check_compares_by_the_rules_forbidden_uses() {
    let errs = errors(r#"entity Item "Item" { id: Int @pk name: String @check(name < 3) }"#);
    assert!(
        matches!(&errs[..], [RdraError::ComparisonOpNotOrdered { .. }]),
        "{errs:?}"
    );
}

#[test]
fn arithmetic_in_a_check_is_arith_not_in_check() {
    let errs = errors(r#"entity Item "Item" { id: Int @pk qty: Int @check(qty - 1) }"#);
    assert!(
        matches!(&errs[..], [RdraError::ArithNotInCheck { column, .. }] if column == "qty"),
        "{errs:?}"
    );
}

#[test]
fn derived_arithmetic_reads_numeric_columns_only() {
    let (model, diags) = build(
        r#"entity Order "Order" {
  id: Int @pk
  total: Money
  discount: Money
  net: Money @derived(total - discount)
  big: Bool @derived(total >= 3)
}"#,
    );
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert_eq!(
        column(&model, "Order", "net").derived_display(),
        "total - discount"
    );
    assert_eq!(
        column(&model, "Order", "big").derived_display(),
        "total >= 3"
    );

    let errs = errors(
        r#"entity Order "Order" { id: Int @pk note: String total: Money @derived(note * 2) }"#,
    );
    assert!(
        matches!(&errs[..], [RdraError::ArithTypeMismatch { operand, .. }] if operand == "note"),
        "{errs:?}"
    );
    let errs =
        errors(r#"entity Order "Order" { id: Int @pk total: Money @derived(total + gift) }"#);
    assert!(
        matches!(&errs[..], [RdraError::UnknownColumn { col, .. }] if col == "gift"),
        "{errs:?}"
    );
}

#[test]
fn a_derived_column_type_matches_its_expression() {
    let errs = errors(
        r#"entity Order "Order" { id: Int @pk total: Money flag: Bool @derived(total + 1) n: Int @derived(total >= 1) }"#,
    );
    assert!(
        matches!(
            &errs[..],
            [
                RdraError::DerivedTypeMismatch { column: a, .. },
                RdraError::DerivedTypeMismatch { column: b, .. }
            ] if a == "flag" && b == "n"
        ),
        "{errs:?}"
    );
}

#[test]
fn a_derived_column_carries_no_check_default_pk_or_unique() {
    let errs = errors(
        r#"entity Order "Order" {
  id: Int @pk
  total: Money
  net: Money @derived(total * 2) @check(net >= 0) @default(0) @unique
}"#,
    );
    let refused: Vec<&str> = errs
        .iter()
        .filter_map(|e| match e {
            RdraError::DerivedColumnAnnotation { annotation, .. } => Some(annotation.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(refused, ["@check", "@default", "@unique"], "{errs:?}");
}

#[test]
fn a_sets_or_transitions_on_a_derived_column_is_derived_column_written() {
    let errs = errors(
        r#"entity Order "Order" {
  id: Int @pk
  total: Money
  big: Bool @derived(total >= 3)
}
usecase Mark "Mark"
sets(Mark, Order.big == true)
"#,
    );
    assert!(
        errs.iter().any(|e| matches!(
            e,
            RdraError::DerivedColumnWritten { column, usecase, .. } if column == "big" && usecase == "Mark"
        )),
        "{errs:?}"
    );
}

/// One `Order` entity with a stored Int `x` and `columns`, one per line.
fn order_with(columns: &[String]) -> String {
    format!(
        "entity Order \"Order\" {{\n  id: Int @pk\n  x: Int\n{}\n}}\n",
        columns.join("\n")
    )
}

/// Each `DerivedColumnCycle` of `src`: the cycle, and the source text its span starts.
fn cycles(src: &str) -> Vec<(String, String)> {
    build(src)
        .1
        .into_iter()
        .filter_map(|d| match d.error {
            RdraError::DerivedColumnCycle { cycle, .. } => {
                let at = d.location.expect("a span").span.start;
                let head = src[at..].split_whitespace().next().unwrap_or("");
                Some((cycle, head.to_string()))
            }
            _ => None,
        })
        .collect()
}

fn pair(cycle: &str, head: &str) -> (String, String) {
    (cycle.to_string(), head.to_string())
}

#[test]
fn derived_columns_that_read_each_other_are_a_cycle_from_the_first_one() {
    let src = order_with(&[
        "  a: Bool @derived(b == true)".into(),
        "  b: Bool @derived(x >= 1 and a == false)".into(),
    ]);
    assert_eq!(cycles(&src), [pair("a -> b -> a", "a:")]);
    // Declared the other way round, the cycle still starts at the first column.
    let src = order_with(&[
        "  b: Bool @derived(x >= 1 and a == false)".into(),
        "  a: Bool @derived(b == true)".into(),
    ]);
    assert_eq!(cycles(&src), [pair("b -> a -> b", "b:")]);
    // Arithmetic columns read each other the same way.
    let src = order_with(&[
        "  n: Int @derived(m + 1)".into(),
        "  m: Int @derived(n - 1)".into(),
    ]);
    assert_eq!(cycles(&src), [pair("n -> m -> n", "n:")]);
}

#[test]
fn a_derived_column_that_reads_itself_is_a_cycle() {
    let src = order_with(&["  a: Bool @derived(a == true or x >= 1)".into()]);
    assert_eq!(cycles(&src), [pair("a -> a", "a:")]);
    // Read twice, it is still one cycle.
    let src = order_with(&["  a: Bool @derived(a == true or a == false)".into()]);
    assert_eq!(cycles(&src), [pair("a -> a", "a:")]);
}

/// `len` links: `d0` reads `x`, and each `d{i}` reads `d{i-1}` through `link`. They are
/// declared last link first, so the walk starts at the end of the chain.
fn chain(len: usize, link: &str) -> String {
    let mut cols = vec!["  d0: Bool @derived(x >= 1)".to_string()];
    cols.extend((1..len).map(|i| {
        let p = format!("d{}", i - 1);
        format!("  d{i}: Bool @derived({})", link.replace("{p}", &p))
    }));
    cols.reverse();
    order_with(&cols)
}

#[test]
fn a_long_acyclic_chain_of_derived_columns_is_refused_past_the_limit() {
    // 64 comparisons once substituted: accepted.
    let (model, diags) = build(&chain(64, "{p} == true"));
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert!(column(&model, "Order", "d63").derived_expr.is_some());
    // 5000 links: one error, on the first column past the limit, and the walk does not
    // overflow.
    let errs = errors(&chain(5000, "{p} == true"));
    assert!(
        matches!(
            &errs[..],
            [RdraError::DerivedChainTooLarge { column, size: 65, limit: 64, .. }] if column == "d64"
        ),
        "{errs:?}"
    );
}

#[test]
fn a_chain_that_reads_a_derived_column_twice_per_link_is_refused_by_its_size() {
    // Sizes 1, 4, 10, 22, 46, 94: the substitution doubles per link.
    let errs = errors(&chain(40, "{p} == true or {p} == false"));
    assert!(
        matches!(
            &errs[..],
            [RdraError::DerivedChainTooLarge { column, size: 94, .. }] if column == "d5"
        ),
        "{errs:?}"
    );
}

#[test]
fn a_chain_that_asks_each_link_for_null_is_refused_by_its_size() {
    // The lifecycle reads `d == null` as `d` neither true nor false, through `d`'s expression
    // twice: sizes 1, 3, 7, 15, 31, 63, then 127 past the limit.
    let nullable = |len| chain(len, "{p} == null").replace("Bool @derived", "Bool @null @derived");
    let (model, diags) = build(&nullable(6));
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert!(column(&model, "Order", "d5").derived_expr.is_some());
    let errs = errors(&nullable(40));
    assert!(
        matches!(
            &errs[..],
            [RdraError::DerivedChainTooLarge { column, size: 127, limit: 64, .. }] if column == "d6"
        ),
        "{errs:?}"
    );
}

#[test]
fn a_chain_of_constant_links_still_counts_each_link() {
    // `d in (true, false, null)` holds whatever `d` is, so the lifecycle reads no
    // expression through it; the count takes it once per link all the same.
    let src =
        chain(5000, "{p} in (true, false, null)").replace("Bool @derived", "Bool @null @derived");
    let errs = errors(&src);
    assert!(
        matches!(
            &errs[..],
            [RdraError::DerivedChainTooLarge { column, size: 65, limit: 64, .. }] if column == "d64"
        ),
        "{errs:?}"
    );
}
