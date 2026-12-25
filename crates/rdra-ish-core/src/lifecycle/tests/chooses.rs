//! `chooses(UC, Entity.column)` (#54): the caller gives the column's value when the use case
//! runs, one successor per value of its domain, as a variation column's on a creation.

use super::*;

const DRAFT: &str = r#"
variation Scope "補正の範囲" {
  limited "限定"
  free "限定なし"
}
variation Route "経路" {
  mail "郵送"
  online "電子"
}
usecase Receive "受領"
usecase Draft "応答案の作成"
usecase Reopen "最後の通知"
entity Notice "通知" {
  id: Int @pk
  status: Enum(open, drafted) @default(open)
  final: Bool @default(false)
  scope: Scope
  route: Route
}
creates(Receive, Notice)
sets(Receive, Notice.scope == limited)
sets(Receive, Notice.route == mail)
transitions(Draft, Notice.status, open -> drafted)
transitions(Reopen, Notice.status, drafted -> open)
sets(Reopen, Notice.final == true)
forbidden(Notice, status == drafted, scope == free)
forbidden(Notice, status == drafted, route == online)
"#;

fn violated(d: &Derived) -> Vec<String> {
    d.diags
        .iter()
        .filter_map(|x| match &x.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// Without `chooses` an update keeps the value the creation set: the rules hold.
#[test]
fn an_update_keeps_a_variation_value() {
    let d = derive_src(DRAFT);
    assert!(violated(&d).is_empty(), "{:?}", d.diags);
}

/// With `chooses` the update takes every value of the variation: the rule on `scope` breaks,
/// with a trace through the use case that picks it; the other column keeps its value.
#[test]
fn chooses_takes_every_value_on_an_update() {
    let d = derive_src(&format!("{DRAFT}\nchooses(Draft, Notice.scope)\n"));
    assert_eq!(violated(&d), ["Forbidden_Notice_0"], "{:?}", d.diags);
    let trace = d
        .diags
        .iter()
        .find_map(|x| x.diag.trace())
        .expect("a counterexample");
    let last = trace.steps.last().unwrap();
    assert_eq!(last.action, "Draft");
    // The step cites the `chooses` that picked the value.
    let cause = last
        .changes
        .iter()
        .find_map(|c| match c {
            crate::lifecycle::Change::Set { field, cause, .. } if field == "scope" => cause.clone(),
            _ => None,
        })
        .expect("the step sets scope");
    assert_eq!(cause.fact, crate::lifecycle::ModelRef::ColumnChoice(0));
}

/// Two chosen columns in one step: every pair of values is a successor.
#[test]
fn two_chosen_columns_take_every_pair() {
    let d = derive_src(&format!(
        "{DRAFT}\nchooses(Draft, Notice.scope)\nchooses(Draft, Notice.route)\n"
    ));
    let rows = d.rows("Notice");
    for want in [
        "route=mail, scope=limited",
        "route=mail, scope=free",
        "route=online, scope=limited",
        "route=online, scope=free",
    ] {
        assert!(
            rows.iter()
                .any(|r| r.contains("status=drafted") && r.contains(want)),
            "{want} missing in {rows:?}"
        );
    }
    let mut v = violated(&d);
    v.sort();
    assert_eq!(v, ["Forbidden_Notice_0", "Forbidden_Notice_1"]);
}

/// On the creating use case `chooses` is the creation's own choice: nothing changes.
#[test]
fn chooses_on_a_creation_is_the_creations_choice() {
    let src = DRAFT.replace("sets(Receive, Notice.scope == limited)\n", "");
    let with = derive_src(&format!("{src}\nchooses(Receive, Notice.scope)\n"));
    let without = derive_src(&src);
    assert_eq!(with.rows("Notice"), without.rows("Notice"));
}

/// A `chooses` counts as a write of the entity, as a `sets` does, with no CRUD edge.
#[test]
fn chooses_alone_writes_the_entity() {
    let d = derive_src(&format!(
        "{DRAFT}\nusecase Repick \"選び直し\"\nchooses(Repick, Notice.scope)\n"
    ));
    assert!(
        d.diags.iter().any(|x| matches!(
            &x.diag,
            StateDiag::ConstraintViolated { trace, .. }
                if trace.steps.iter().any(|s| s.action == "Repick")
        )),
        "{:?}",
        d.diags
    );
}

const STOCK: &str = r#"
usecase Receive "R"
usecase Edit "E"
usecase Ship "S"
entity Item "I" {
  id: Int @pk
  status: Enum(open, shipped) @default(open)
  qty: Int
  weight: Int @null
  packed: Bool
  note: String @null
  title: String
}
creates(Receive, Item)
updates(Edit, Item)
transitions(Ship, Item.status, open -> shipped)
"#;

/// Whether `forbidden(Item, atom)` breaks: some reachable state has a row where `atom` holds.
fn reached(more: &str, atom: &str) -> bool {
    let d = derive_src(&format!("{STOCK}{more}\nforbidden(Item, {atom})\n"));
    violated(&d) == ["Forbidden_Item_0"]
}

/// A column that is no variation takes every value of its domain, null only where it may be;
/// one no use case chooses keeps its base value.
#[test]
fn chooses_takes_every_value_of_any_type() {
    for (column, atoms) in [
        ("qty", &["qty == 5", "qty == 1"][..]),
        ("weight", &["weight == 0", "weight == 5"]),
        ("packed", &["packed == true"]),
        ("note", &["note != null"]),
    ] {
        for atom in atoms {
            assert!(!reached("", atom), "{atom} without chooses");
            let line = format!("chooses(Edit, Item.{column})");
            assert!(reached(&line, atom), "{atom} with {line}");
        }
    }
    // Back to null, from a value a `sets` gave.
    let given = "sets(Receive, Item.weight == 3)";
    assert!(!reached(given, "weight == null"));
    assert!(reached(
        &format!("{given}\nchooses(Edit, Item.weight)"),
        "weight == null"
    ));
}

/// The created row takes the value too, in place of the base value.
#[test]
fn chooses_gives_a_created_row_its_value() {
    assert!(reached("chooses(Receive, Item.qty)", "qty == 4"));
}
