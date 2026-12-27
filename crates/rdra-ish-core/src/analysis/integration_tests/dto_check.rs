use crate::build_model;
use rdra_ish_syntax::parse;

/// The first lines of the `DtoCheckNotRead` warnings of a DTO of `fields`.
fn unread(fields: &str) -> Vec<String> {
    let (ast, parse_errors) = parse(&format!("dto D \"D\" {{\n{fields}\n}}\n"));
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (_, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    diags
        .iter()
        .map(|d| d.error.to_string())
        .filter(|text| text.starts_with("DtoCheckNotRead"))
        .map(|text| text.lines().next().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn a_check_no_reader_can_decide_is_a_warning() {
    let warning = |check: &str, why: &str| {
        vec![format!(
            "DtoCheckNotRead: no generated reader checks `@check({check})` on 'D.a': {why}"
        )]
    };
    assert_eq!(
        unread("a: Date @check(a > now)"),
        warning("a > now", "a reader has no clock")
    );
    assert_eq!(
        unread("a: Date @check(a > b)\nb: DateTime"),
        warning("a > b", "it compares two types that have no common order")
    );
    assert_eq!(
        unread("a: DateTime @null @check(a in (null, 5))"),
        warning(
            "a in (null, 5)",
            "it compares the field with a value of another type"
        )
    );
    assert_eq!(
        unread("a: Enum(x, y) @check(a != D.b)\nb: Enum(z)"),
        warning("a != b", "it compares two value sets that share no value")
    );
    assert_eq!(
        unread("a: Int @check(a == D.a)"),
        warning("a == a", "it compares a field with itself")
    );
}

#[test]
fn a_check_a_reader_decides_is_none() {
    for fields in [
        "a: Int @check(a >= 1 and a <= b)\nb: Decimal(5, 2)",
        "a: Date @null @check(a == null or a >= b)\nb: Date",
        "a: Enum(x, y) @check(a in (x, y))",
        "a: Enum(x, y) @check(a != D.b)\nb: Enum(y, z)",
        "a: Money @null @check(a in (null, 5))",
        "a: String @check(a != b)\nb: String @null",
    ] {
        assert_eq!(unread(fields), Vec::<String>::new(), "{fields}");
    }
}
