//! `lines: List(OrderLineRequest, 1..50)` in a DTO, and `maps_field(Api.param, Entity.column)`.

use crate::build_model;
use crate::model::SemanticModel;
use rdra_ish_syntax::parse;

fn build(text: &str) -> (SemanticModel, Vec<String>) {
    let (ast, parse_errors) = parse(text);
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, diags) = build_model(&ast);
    let lines = (diags.iter())
        .map(|d| d.error.to_string().lines().next().unwrap().to_string())
        .collect();
    (model, lines)
}

/// What the DTO `A` with the field `field` holds as lists, or the first line of each diagnostic.
fn lists(field: &str) -> Result<Vec<String>, Vec<String>> {
    let (model, diags) = build(&format!(
        "dto A \"A\" {{\n  n: Int\n  {field}\n}}\ndto B \"B\" {{\n  n: Int\n}}\ndto C \"C\" {{\n  back: List(A)\n}}\n"
    ));
    if !diags.is_empty() {
        return Err(diags);
    }
    let a = model.dtos.values().find(|dto| dto.id == "A").unwrap();
    assert_eq!(a.fields.len(), 1, "a list is no field of one value");
    Ok(a.lists.iter().map(|list| list.display(&model)).collect())
}

#[test]
fn a_dto_holds_lists_of_others() {
    for (written, held) in [
        ("List(B)", "List(B)"),
        ("List(B, 50)", "List(B, 50)"),
        ("List(B, 1..50)", "List(B, 1..50)"),
        ("List(B, 1..*)", "List(B, 1..*)"),
        ("List(B, 0..50)", "List(B, 50)"),
        ("List(B) @null @label(\"Bs\")", "List(B)"),
    ] {
        assert_eq!(lists(&format!("bs: {written}")), Ok(vec![held.to_string()]));
    }
}

#[test]
fn a_list_that_no_dto_can_hold_is_an_error() {
    let refused = |why: &str| {
        Err(vec![format!(
            "InvalidDtoList: 'A.bs' cannot hold that list: {why}"
        )])
    };
    assert_eq!(lists("bs: List(X)"), refused("X names no `dto`"));
    assert_eq!(lists("bs: List(A)"), refused("A would hold itself"));
    let size = refused("its size is written `50`, `1..50` or `1..*`, with a largest size above 0");
    for written in ["List(B, 0)", "List(B, 5..1)", "List(B, 1, 2)", "List(B, x)"] {
        assert_eq!(lists(&format!("bs: {written}")), size, "{written}");
    }
    let alone = refused("it takes `@null` and `@label` alone; put a condition on a field of B");
    assert_eq!(lists("bs: List(B) @personal"), alone);
    // Through another DTO, whichever of the two is written first.
    assert!(lists("bs: List(C)").is_err());
}

const PATHS: &str = "entity Order \"Order\" {\n  id: Int @pk @range(1..*)\n  open: Bool\n  email: String @personal\n}\napi View \"View\" method GET path \"/orders/{id}/{x}\"\n";

#[test]
fn a_segment_of_a_path_takes_the_type_of_a_column() {
    let (model, diags) = build(&format!("{PATHS}maps_field(View.id, Order.id)\n"));
    assert_eq!(diags, Vec::<String>::new());
    let view = model.apis.iter().next().unwrap().0;
    let column = model.path_column(view, "id").unwrap();
    assert!(column.range.is_some() && !column.is_nullable);
    assert!(model.path_column(view, "x").is_none());
}

#[test]
fn a_segment_that_can_carry_no_column_is_an_error() {
    for (mapping, said) in [
        (
            "maps_field(View.di, Order.id)",
            "InvalidPathMapping: 'View.di' maps to no column: the path of View has no `{di}`",
        ),
        (
            "maps_field(View.id, Order.id)\nmaps_field(View.id, Order.id)",
            "InvalidPathMapping: 'View.id' maps to no column: another `maps_field` maps it already",
        ),
        (
            "maps_field(View.x, Order.open)",
            "InvalidPathMapping: 'View.x' maps to no column: open is a Bool, which no path spells",
        ),
    ] {
        let (_, diags) = build(&format!("{PATHS}{mapping}\n"));
        assert_eq!(diags, [said]);
    }
    // A path is logged, so a marked value in one is a warning, as in a DTO field with no mark.
    let (_, diags) = build(&format!("{PATHS}maps_field(View.x, Order.email)\n"));
    assert!(
        matches!(diags.as_slice(), [one] if one.contains("Order.email") && one.contains("View.x")),
        "{diags:?}"
    );
    // A DTO of the API's name comes first, as before.
    let same = "dto View \"View\" {\n  id: Int\n}\nmaps_field(View.id, Order.id)\n";
    let (model, _) = build(&format!("{PATHS}{same}"));
    assert_eq!(
        (model.dto_mappings.len(), model.path_mappings.len()),
        (1, 0)
    );
}
