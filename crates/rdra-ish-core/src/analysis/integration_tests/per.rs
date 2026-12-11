//! `entity X @per(Parent)` (#689): what it expands to on the model, and the diagnostics of
//! the edge cases.

use crate::analysis::build_model;
use crate::diagnostics::{Diagnostic, RdraError};
use crate::model::{ColumnType, SemanticModel};
use rdra_ish_syntax::parse;

const GRANT: &str = "entity Grant \"g\" {\n  id: Int @pk\n}\n";

fn built(src: &str) -> (SemanticModel, Vec<Diagnostic>) {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    build_model(&ast)
}

fn errors(src: &str) -> Vec<String> {
    let (_, diags) = built(src);
    (diags.iter())
        .filter(|d| !d.is_warning)
        .map(|d| d.error.to_string())
        .collect()
}

fn status(model: &SemanticModel, entity: &str) -> (Vec<String>, Option<String>) {
    let e = (model.entities.values())
        .find(|e| e.id == entity)
        .expect("the entity");
    let c = (e.columns.iter())
        .find(|c| c.name == "status")
        .expect("a status");
    let ColumnType::Enum(values) = &c.col_type else {
        panic!("status is no Enum");
    };
    (values.clone(), c.default_val.clone())
}

#[test]
fn per_adds_none_to_the_declared_status_and_a_one_to_one_key() {
    let src = format!(
        "{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n  status: Enum(valid, revoked) @index\n}}\n"
    );
    let (model, diags) = built(&src);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert_eq!(
        status(&model, "Token"),
        (
            vec!["none".into(), "valid".into(), "revoked".into()],
            Some("none".into())
        )
    );
    assert_eq!(model.per_keys.len(), 1);
    let pk = model.per_keys[0];
    let (_, fk) = (model.foreign_keys())
        .find(|(id, _)| *id == pk.fk)
        .expect("the key");
    assert_eq!(
        (fk.child, fk.parent, fk.unique(), fk.optional()),
        (pk.entity, pk.parent, true, false)
    );
    assert_eq!(model.entities[pk.parent].id, "Grant");
}

#[test]
fn per_without_a_status_adds_none_and_issued() {
    let src = format!("{GRANT}entity Code \"c\" @per(Grant) {{\n  id: Int @pk\n}}\n");
    let (model, diags) = built(&src);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert_eq!(
        status(&model, "Code"),
        (vec!["none".into(), "issued".into()], Some("none".into()))
    );
}

#[test]
fn nested_and_sibling_pers_build() {
    let src = format!(
        "{GRANT}entity A \"a\" @per(Grant) {{\n  id: Int @pk\n}}\n\
         entity B \"b\" @per(A) {{\n  id: Int @pk\n}}\n\
         entity C \"c\" @per(entity::Grant) {{\n  id: Int @pk\n}}\n"
    );
    let (model, diags) = built(&src);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert_eq!(model.per_keys.len(), 3);
}

#[test]
fn a_per_entity_is_neither_created_nor_deleted() {
    let src = format!(
        "{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n}}\n\
         usecase Issue \"i\"\nusecase Drop \"d\"\n\
         creates(Issue, Token)\ndeletes(Drop, Token)\n"
    );
    let errors = errors(&src);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].starts_with("creates(Issue, Token): entity 'Token' is declared @per(Grant)"));
    assert!(errors[1].starts_with("deletes(Drop, Token)"));
}

#[test]
fn a_per_row_is_never_moved_to_another_parent() {
    let src = format!(
        "{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n}}\n\
         usecase Grab \"g\"\nusecase Bind \"b\"\n\
         updates(Grab, Token)\ncreates(Grab, Grant)\n\
         relinks(Bind, Token, Grant)\n"
    );
    let found = errors(&src);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().any(|e| e.starts_with(
            "Grab updates 'Token' beside a create of its parent 'Grant', which moves the @per row"
        )),
        "{found:?}"
    );
    assert!(
        found.iter().any(|e| e.starts_with("relinks(Bind, Token)")),
        "{found:?}"
    );
    // A created parent on its own is the explicit encoding's: slot `i` waits, at `none`,
    // under the parent slot `i` that is not created yet.
    let src = format!(
        "{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n}}\n\
         usecase Open \"o\"\nusecase Issue \"i\"\n\
         creates(Open, Grant)\nupdates(Issue, Token)\n\
         transitions(Issue, Token.status, none -> issued)\n"
    );
    assert!(errors(&src).is_empty());
}

/// An update that `transitions`, `sets`, `chooses`, `drives` or an invoked API implies moves
/// the row as an explicit `updates` does, when the step that writes the row is the one that
/// creates the parent or an earlier one (D8; the build's `owner_bindings`). The error points
/// at the statement that writes the row.
#[test]
fn a_per_row_is_never_moved_by_an_implied_update() {
    const SHOP: &str = "variation Method \"m\" {\n  cash \"c\"\n  card \"d\"\n}\n\
         entity Shop \"s\" {\n  id: Int @pk\n}\n\
         entity Permit \"p\" @per(Shop) {\n  id: Int @pk\n  flag: Bool\n  method: Method\n}\n\
         usecase Open \"o\"\napi Api \"a\"\napi Bpi \"b\"\n";
    let moved = [
        (
            "creates(Open, Shop)\n",
            "transitions(Open, Permit.status, none -> issued)",
        ),
        ("creates(Open, Shop)\n", "sets(Open, Permit.flag == true)"),
        (
            "creates(Open, Shop)\n",
            "chooses(Open, Permit.method, card)",
        ),
        // The row written through an API, in an earlier step than the create.
        (
            "invokes(Open, Api)\ncreates(Open, Shop)\n",
            "updates(Api, Permit)",
        ),
        // Two APIs: the one that writes the row runs first.
        (
            "invokes(Open, Api)\ninvokes(Open, Bpi)\ncreates(Bpi, Shop)\n",
            "updates(Api, Permit)",
        ),
    ];
    for (create, write) in moved {
        let src = format!("{SHOP}{create}{write}\n");
        let (_, diags) = built(&src);
        let found: Vec<&Diagnostic> = diags.iter().filter(|d| !d.is_warning).collect();
        assert_eq!(found.len(), 1, "{write}: {found:?}");
        assert!(
            matches!(&found[0].error, RdraError::PerEntityMoved { entity, created, .. }
                if entity == "Permit" && created == "Shop"),
            "{write}: {found:?}"
        );
        let at = found[0].location.as_ref().expect("a site").span.clone();
        assert!(src[at].starts_with(write), "{write}: {found:?}");
    }
    // A create in a step before the one that writes the row binds no owner: the row's owner
    // is only compared with the created parent.
    for (create, write) in [
        (
            "invokes(Open, Api)\ncreates(Api, Shop)\n",
            "transitions(Open, Permit.status, none -> issued)",
        ),
        (
            "invokes(Open, Bpi)\ninvokes(Open, Api)\ncreates(Bpi, Shop)\n",
            "updates(Api, Permit)",
        ),
    ] {
        let src = format!("{SHOP}{create}{write}\n");
        assert!(errors(&src).is_empty(), "{write}: {:?}", errors(&src));
    }
}

#[test]
fn a_relate_that_repeats_the_implied_key_is_an_error() {
    for relate in [
        "relate(Token, Grant, 1:1)",
        "relate(Token, Grant, N:1)",
        "relate(Grant, Token, 1:N)",
    ] {
        let src =
            format!("{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n}}\n{relate}\n");
        let errors = errors(&src);
        assert_eq!(errors.len(), 1, "{relate}: {errors:?}");
        assert!(
            errors[0].contains("repeats the key `@per(Grant)`"),
            "{errors:?}"
        );
    }
}

#[test]
fn a_status_that_cannot_take_none_is_an_error() {
    for (column, why) in [
        ("status: String", "is no Enum"),
        ("status: Enum(none, valid)", "lists `none`"),
        (
            "status: Enum(valid) @default(valid)",
            "has `@default` or `@null`",
        ),
        ("status: Enum(valid) @null", "has `@default` or `@null`"),
    ] {
        let src =
            format!("{GRANT}entity Token \"t\" @per(Grant) {{\n  id: Int @pk\n  {column}\n}}\n");
        let errors = errors(&src);
        assert_eq!(errors.len(), 1, "{column}: {errors:?}");
        assert!(errors[0].contains(why), "{column}: {errors:?}");
    }
}

#[test]
fn per_of_itself_a_cycle_or_an_unknown_entity_is_an_error() {
    let own = errors("entity T \"t\" @per(T) {\n  id: Int @pk\n}\n");
    assert_eq!(own.len(), 1, "{own:?}");
    assert!(own[0].contains("@per of itself"), "{own:?}");

    let cycle = errors(
        "entity A \"a\" @per(B) {\n  id: Int @pk\n}\nentity B \"b\" @per(A) {\n  id: Int @pk\n}\n",
    );
    assert!(!cycle.is_empty());
    assert!(
        cycle.iter().all(|e| e.contains("form a cycle")),
        "{cycle:?}"
    );

    let unknown = errors("entity T \"t\" @per(Nowhere) {\n  id: Int @pk\n}\n");
    assert!(
        unknown
            .iter()
            .any(|e| e.contains("undefined symbol: Nowhere")),
        "{unknown:?}"
    );

    let actor = errors("actor Grant \"g\"\nentity T \"t\" @per(Grant) {\n  id: Int @pk\n}\n");
    assert!(!actor.is_empty(), "an actor is no parent");
}

#[test]
fn per_on_another_kind_does_not_parse() {
    let (_, errors) = parse("actor A \"a\" @per(B)\n");
    assert!(
        errors
            .iter()
            .any(|e| format!("{e:?}").contains("only an `entity` takes `@per")),
        "{errors:?}"
    );
}

#[test]
fn per_formats_back_as_written() {
    for src in [
        "entity Token \"t\" @per(Grant) {\n  id: Int @pk\n}\n",
        "entity Token \"t\" description \"d\" @per(entity::Grant) {\n  id: Int @pk\n}\n",
        "entity Token \"t\"\n  rows 10\n  @per(a.Grant) {\n  id: Int @pk\n}\n",
    ] {
        assert_eq!(rdra_ish_syntax::format_source(src).expect("formats"), src);
    }
}

#[test]
fn per_has_no_unused_variable_warning_of_its_own() {
    // The expansion is the explicit model's, so its warnings are too: none about `@per`.
    let src = format!("{GRANT}entity Code \"c\" @per(Grant) {{\n  id: Int @pk\n}}\n");
    let (_, diags) = built(&src);
    let per: Vec<_> = (diags.iter())
        .filter(|d| matches!(d.error, RdraError::PerStatusColumn { .. }))
        .collect();
    assert!(per.is_empty());
}
