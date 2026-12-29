use crate::build_model;
use rdra_ish_syntax::parse;

/// The conditions of `D.f`, a field declared `f: {field}` that maps to `c: {column}`, and the
/// first word of the message about it.
fn mapped(field: &str, column: &str) -> (Vec<String>, String) {
    let (ast, parse_errors) = parse(&format!(
        "entity E \"E\" {{\n  id: Int @pk\n  c: {column}\n}}\ndto D \"D\" {{ f: {field} }}\nmaps_field(D.f, E.c)\n"
    ));
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, diags) = build_model(&ast);
    let said: Vec<String> = (diags.iter())
        .map(|d| d.error.to_string())
        .filter_map(|text| {
            Some(
                text.strip_prefix("DtoCondition")?
                    .split(':')
                    .next()?
                    .to_string(),
            )
        })
        .collect();
    assert_eq!(
        diags.iter().any(|d| !d.is_warning),
        said == ["Unmeetable"],
        "{diags:?}"
    );
    let key = model.dtos.keys().next().unwrap();
    let field = &model.dto_fields(key)[0];
    let conditions = (field.range.iter().map(|r| r.to_string()))
        .chain(field.detail.length_display())
        .chain(field.format.map(|f| f.display()))
        .collect();
    (conditions, said.join(" "))
}

#[test]
fn a_field_takes_the_condition_of_its_column() {
    for (field, column, held, said) in [
        ("Int", "Int @range(1..9)", "@range(1..9)", ""),
        ("Int @range(2..*)", "Int @range(1..9)", "@range(2..9)", ""),
        ("Int @range(1..9)", "Int", "@range(1..9)", ""),
        (
            "Int @range(0..5)",
            "Int @range(1..9)",
            "@range(1..5)",
            "Wider",
        ),
        ("Money", "Decimal @range(0.5..*)", "@range(0.5..*)", ""),
        ("Decimal", "Int @range(1..9)", "", "NotInherited"),
        ("String", "Int @range(1..9)", "", "NotInherited"),
        ("String", "String(1..9)", "String(1..9)", ""),
        ("String(5)", "String(1..9)", "String(1..5)", ""),
        ("String(20)", "String(9)", "String(9)", "Wider"),
        ("String", "String @format(email)", "@format(email)", ""),
        ("String @format(email)", "String", "@format(email)", ""),
        (
            "String(20)",
            "String(9) @format(email)",
            "String(9) @format(email)",
            "Wider",
        ),
        (
            "String @format(guid)",
            "String @format(uuid)",
            "@format(uuid)",
            "",
        ),
        ("Enum(ab, cd)", "String @format(email)", "", "NotInherited"),
        ("Enum(ab, cd)", "String(1..2)", "", ""),
        ("Enum(ab, cde)", "String(1..2)", "", "NotInherited"),
    ] {
        let want: Vec<String> = held.split_whitespace().map(String::from).collect();
        assert_eq!(
            mapped(field, column),
            (want, said.to_string()),
            "{field} to {column}"
        );
    }
}

#[test]
fn a_field_no_value_can_fill_is_an_error() {
    for (field, column) in [
        ("Int @range(10..20)", "Int @range(1..9)"),
        ("String(10..20)", "String(1..9)"),
        ("String(3)", "String(4..*)"),
        ("Money(3, 2)", "Money(8, 2) @range(100..*)"),
        ("String(2)", "String @format(email)"),
        ("String @format(email)", "String(2)"),
        ("String @format(ulid)", "String @format(uuid)"),
    ] {
        assert_eq!(mapped(field, column).1, "Unmeetable", "{field} to {column}");
    }
}
