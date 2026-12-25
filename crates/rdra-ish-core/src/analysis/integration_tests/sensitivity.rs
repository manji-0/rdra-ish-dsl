use crate::build_model;
use crate::model::Sensitivity;
use rdra_ish_syntax::parse;

/// Each diagnostic as `(is_warning, first line of its message)`.
fn findings(src: &str) -> Vec<(bool, String)> {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (_, diags) = build_model(&ast);
    diags
        .iter()
        .map(|d| {
            let text = d.error.to_string();
            (
                d.is_warning,
                text.lines().next().unwrap_or_default().to_string(),
            )
        })
        .filter(|(_, text)| !text.starts_with("api "))
        .collect()
}

fn error(text: &str) -> (bool, String) {
    (false, text.to_string())
}

fn unmarked(reader: &str, source: &str, mark: &str) -> (bool, String) {
    (
        true,
        format!(
            "SensitiveValueUnmarked: '{reader}' takes the value of '{source}', which is `{mark}`, and has no mark"
        ),
    )
}

#[test]
fn a_column_takes_one_mark() {
    assert_eq!(
        findings("entity E \"E\" {\n  id: Int @pk\n  a: String @personal @secret\n}\n"),
        [error("column 'E.a' carries both `@personal` and `@secret`")]
    );
}

#[test]
fn a_primary_key_takes_no_mark() {
    for key in [
        "a: String @pk @personal",
        "a: String @personal\n  b: Int @pk(a, b)",
    ] {
        assert_eq!(
            findings(&format!("entity E \"E\" {{\n  {key}\n}}\n")),
            [error(
                "`@personal` on column 'E.a', which is part of the primary key"
            )],
            "{key}"
        );
    }
}

#[test]
fn a_lifecycle_column_takes_no_mark_and_another_enum_does() {
    let src = r#"
entity E "E" {
  id: Int @pk
  status: Enum(a, b) @default(a) @secret
  blood: Enum(x, y) @default(x) @personal
}
usecase Go "Go"
updates(Go, E)
transitions(Go, E.status, a -> b)
"#;
    assert_eq!(
        findings(src),
        [error(
            "`@secret` on column 'E.status', which `transitions` moves"
        )]
    );
}

#[test]
fn a_key_column_has_the_mark_of_the_column_it_refers_to() {
    let parent = "entity P \"P\" {\n  id: Int @pk\n  email: String @unique @personal\n}\n";
    for (child, relate, column) in [
        ("", "relate(C, P, N:1).references(email)", "p_email"),
        (
            "  owner: String\n",
            "relate(C, P, N:1).key(owner).references(email)",
            "owner",
        ),
    ] {
        let src = format!("{parent}entity C \"C\" {{\n  id: Int @pk\n{child}}}\n{relate}\n");
        assert_eq!(findings(&src), [], "{relate}");
        let (model, _) = build_model(&parse(&src).0);
        let c = model.entities.values().find(|e| e.id == "C").unwrap();
        let key = c.columns.iter().find(|c| c.name == column).unwrap();
        assert_eq!(key.sensitivity, Some(Sensitivity::Personal), "{relate}");
    }
    let src = format!(
        "{parent}entity C \"C\" {{\n  id: Int @pk\n  p: Int @personal\n}}\nrelate(C, P, N:1).key(p)\n"
    );
    assert_eq!(
        findings(&src),
        [error(
            "`@personal` on column 'C.p', which is the key of a column that has no mark"
        )]
    );
}

#[test]
fn a_value_that_flows_into_an_unmarked_column_is_a_warning() {
    let model = |mark: &str| {
        format!(
            r#"
entity A "A" {{
  id: Int @pk
  phone: String @null @personal
  born: Int @personal
  adult: Bool @derived(born >= 3) {mark}
  next: Int @derived(born + 1) {mark}
  reachable: Bool @derived(phone == present)
}}
entity B "B" {{
  id: Int @pk
  phone: String @null {mark}
}}
relate(B, A, N:1)
dto R "R" {{
  tel: String @null {mark}
  id: Int
}}
usecase Mk "Mk"
api G "G"
invokes(Mk, G)
response(G, R)
creates(Mk, B)
sets(Mk, B.phone == A.phone)
maps_field(R.tel, A.phone)
maps_field(R.id, A.id)
"#
        )
    };
    assert_eq!(
        findings(&model("")),
        [
            unmarked("A.adult", "A.born", "@personal"),
            unmarked("A.next", "A.born", "@personal"),
            unmarked("B.phone", "A.phone", "@personal"),
            unmarked("R.tel", "A.phone", "@personal"),
        ]
    );
    // Either mark keeps the value hidden.
    assert_eq!(findings(&model("@personal")), []);
    assert_eq!(findings(&model("@secret")), []);
}
