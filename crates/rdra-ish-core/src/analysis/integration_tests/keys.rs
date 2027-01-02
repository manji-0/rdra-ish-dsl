//! `.role(..)`, `.key(..)`, composite parent keys and `.along(..).role(..)`.

use super::support::entity_key;
use crate::analysis::build_model;
use crate::diagnostics::RdraError;
use crate::model::{
    ColumnType, CrossConstraintScope, Join, LinkKind, Max, Min, SemanticModel, UniqueSource,
};
use rdra_ish_syntax::parse;

fn build(src: &str) -> (SemanticModel, Vec<RdraError>) {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    let errors = diags
        .into_iter()
        .filter(|d| !d.is_warning)
        .map(|d| d.error)
        .collect();
    (model, errors)
}

fn built(src: &str) -> SemanticModel {
    let (model, errors) = build(src);
    let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(errors.is_empty(), "model errors: {errors:?}");
    model
}

/// `(child column, parent key column)` pairs of every key of `child`, in fact order.
fn keys_of(model: &SemanticModel, child: &str) -> Vec<Vec<(String, String)>> {
    let key = entity_key(model, child);
    model
        .foreign_keys()
        .filter(|(_, fk)| fk.child == key)
        .map(|(_, fk)| fk.columns.clone())
        .collect()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(c, p)| (c.to_string(), p.to_string()))
        .collect()
}

const ADDRESSES: &str = r#"
entity Address "Address" { id: Int @pk }
entity Order "Order" { id: Int @pk }
"#;

#[test]
fn roles_name_two_keys_to_one_parent() {
    let model = built(&format!(
        "{ADDRESSES}
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(bill_to).optional()
"
    ));
    assert_eq!(
        keys_of(&model, "Order"),
        vec![
            pairs(&[("ship_to_id", "id")]),
            pairs(&[("bill_to_id", "id")])
        ]
    );
    let order = &model.entities[entity_key(&model, "Order")];
    let bill_to = order.columns.iter().find(|c| c.name == "bill_to_id");
    assert!(bill_to.is_some_and(|c| c.is_nullable));
}

#[test]
fn the_default_role_is_the_parent_id() {
    let model = built(&format!(
        "{ADDRESSES}
relate(Order, Address, N:1)
relate(Order, Address, N:1).role(bill_to)
"
    ));
    assert_eq!(
        keys_of(&model, "Order"),
        vec![
            pairs(&[("address_id", "id")]),
            pairs(&[("bill_to_id", "id")])
        ]
    );
}

#[test]
fn two_keys_to_one_parent_without_roles_are_a_duplicate_role() {
    let (model, errors) = build(&format!(
        "{ADDRESSES}
relate(Order, Address, N:1)
relate(Order, Address, N:1)
"
    ));
    assert!(
        matches!(
            errors.as_slice(),
            [RdraError::DuplicateRelateRole { child, role }] if child == "Order" && role == "Address"
        ),
        "{errors:?}"
    );
    assert!(errors[0].to_string().contains("add `.role(...)`"));
    assert_eq!(
        keys_of(&model, "Order"),
        vec![pairs(&[("address_id", "id")]), vec![]],
        "the second key keeps no columns"
    );
}

#[test]
fn roles_that_differ_only_in_case_are_a_duplicate_role() {
    let (_, errors) = build(&format!(
        "{ADDRESSES}
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(Ship_To)
"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::DuplicateRelateRole { .. }]),
        "{errors:?}"
    );
}

#[test]
fn a_clash_with_an_author_column_hints_role_and_key() {
    let (_, errors) = build(
        r#"
entity Address "Address" { id: Int @pk }
entity Order "Order" { id: Int @pk  address_id: Int }
relate(Order, Address, N:1)
"#,
    );
    assert!(
        matches!(errors.as_slice(), [RdraError::FkConflict { col, .. }] if col == "address_id"),
        "{errors:?}"
    );
    let text = errors[0].to_string();
    assert!(
        text.contains("`.role(...)`") && text.contains("`.key(address_id)`"),
        "{text}"
    );
}

const SHIPMENT: &str = r#"
entity Order "Order" { id: Int @pk }
entity Shipment "Shipment" {
  id: Int @pk
  order_ref: Int @null
  code: String
}
"#;

#[test]
fn key_adopts_author_columns_as_the_key() {
    let model = built(&format!(
        "{SHIPMENT}\nrelate(Shipment, Order, 1:1).key(order_ref)\n"
    ));
    assert_eq!(
        keys_of(&model, "Shipment"),
        vec![pairs(&[("order_ref", "id")])]
    );
    let shipment = entity_key(&model, "Shipment");
    let column = model.entities[shipment]
        .columns
        .iter()
        .find(|c| c.name == "order_ref")
        .unwrap();
    assert!(column.is_unique, "a 1:1 key column is unique");
    assert!(!column.is_nullable, "a mandatory key is not null");
    assert!(model.column_fk(shipment, "order_ref").is_some());
    assert!(
        model.entities[shipment]
            .columns
            .iter()
            .all(|c| c.name != "order_id"),
        "no column is generated"
    );
}

fn key_error(relate: &str) -> RdraError {
    let (model, errors) = build(&format!("{SHIPMENT}\n{relate}\n"));
    assert_eq!(keys_of(&model, "Shipment"), vec![vec![]], "no key columns");
    match <[RdraError; 1]>::try_from(errors) {
        Ok([err]) => err,
        Err(errors) => panic!("{errors:?}"),
    }
}

#[test]
fn key_with_the_wrong_column_count_is_key_arity() {
    let err = key_error("relate(Shipment, Order, N:1).key(order_ref, code)");
    assert!(
        matches!(
            err,
            RdraError::KeyArity {
                got: 2,
                want: 1,
                ..
            }
        ),
        "{err:?}"
    );
}

#[test]
fn key_naming_an_undeclared_column_is_key_column_undefined() {
    let err = key_error("relate(Shipment, Order, N:1).key(order_no)");
    assert!(
        matches!(&err, RdraError::KeyColumnUndefined { column, .. } if column == "order_no"),
        "{err:?}"
    );
}

#[test]
fn key_of_another_type_is_key_type_mismatch() {
    let err = key_error("relate(Shipment, Order, N:1).key(code)");
    assert!(
        matches!(&err, RdraError::KeyTypeMismatch { got, want, .. } if got == "String" && want == "Int"),
        "{err:?}"
    );
}

#[test]
fn a_column_holds_one_key_only() {
    let (_, errors) = build(&format!(
        "{SHIPMENT}
relate(Shipment, Order, N:1).key(order_ref)
relate(Shipment, Order, N:1).role(origin).key(order_ref)
"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::KeyColumnShared { column, .. }] if column == "order_ref"),
        "{errors:?}"
    );
}

const BIN: &str = r#"
entity Bin "Bin" {
  site: String @pk(site, shelf)
  shelf: Int
}
entity Stock "Stock" {
  id: Int @pk
  alt_site: String
  alt_shelf: Int
}
"#;

#[test]
fn a_composite_parent_key_generates_one_column_per_key_column() {
    let model = built(&format!(
        "{BIN}
relate(Stock, Bin, N:1)
relate(Stock, Bin, N:1).role(alt).key(alt_site, alt_shelf)
"
    ));
    assert_eq!(
        keys_of(&model, "Stock"),
        vec![
            pairs(&[("bin_site", "site"), ("bin_shelf", "shelf")]),
            pairs(&[("alt_site", "site"), ("alt_shelf", "shelf")]),
        ]
    );
    let stock = &model.entities[entity_key(&model, "Stock")];
    let types: Vec<_> = stock
        .columns
        .iter()
        .filter(|c| c.name.starts_with("bin_"))
        .map(|c| c.col_type.clone())
        .collect();
    assert_eq!(types, [ColumnType::String, ColumnType::Int]);
}

#[test]
fn a_composite_one_to_one_key_is_a_unique_set_not_unique_columns() {
    let model = built(&format!("{BIN}\nrelate(Stock, Bin, 1:1)\n"));
    let stock = entity_key(&model, "Stock");
    assert!(model.entities[stock]
        .columns
        .iter()
        .filter(|c| c.name.starts_with("bin_"))
        .all(|c| !c.is_unique));
    let unique: Vec<_> = model
        .unique_keys(stock)
        .into_iter()
        .map(|k| (k.columns, k.source))
        .collect();
    assert!(
        matches!(
            unique.as_slice(),
            [(columns, UniqueSource::OneToOne(_))] if columns == &["bin_shelf", "bin_site"]
        ),
        "{unique:?}"
    );
}

#[test]
fn key_against_a_composite_parent_checks_arity_and_types_in_key_order() {
    let (_, errors) = build(&format!(
        "{BIN}\nrelate(Stock, Bin, N:1).key(alt_shelf, alt_site)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::KeyTypeMismatch { column, parent_column, .. }]
            if column == "alt_shelf" && parent_column == "site"),
        "{errors:?}"
    );
}

const TWO_ADDRESSES: &str = r#"
entity Address "Address" { id: Int @pk  status: Enum(open, closed) }
entity Order "Order" { id: Int @pk  status: Enum(pending, shipped) }
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(bill_to)
"#;

const FORBID: &str =
    "forbidden(Order, Address, Order.status == shipped, Address.status == closed).along(Order, Address)";

/// The keys each `.along` hop of the model's one cross forbidden resolved to, by role.
fn hop_roles(model: &SemanticModel) -> Vec<Option<String>> {
    let CrossConstraintScope::RelationPath { links, .. } =
        &model.cross_forbidden_constraints[0].scope_semantics
    else {
        panic!("expected an .along path");
    };
    links
        .iter()
        .map(|link| link.and_then(|id| model.foreign_key(id).role.clone()))
        .collect()
}

#[test]
fn along_between_two_keys_is_ambiguous_without_by() {
    let (model, errors) = build(&format!("{TWO_ADDRESSES}\n{FORBID}\n"));
    assert!(
        matches!(errors.as_slice(), [RdraError::AmbiguousOwnerLink { roles, .. }] if roles == "ship_to, bill_to"),
        "{errors:?}"
    );
    assert!(errors[0]
        .to_string()
        .contains("`.along(...).role(ship_to)`"));
    assert_eq!(hop_roles(&model), [None]);
}

#[test]
fn by_picks_the_key_with_its_role() {
    let model = built(&format!("{TWO_ADDRESSES}\n{FORBID}.role(bill_to)\n"));
    assert_eq!(hop_roles(&model), [Some("bill_to".to_string())]);
}

#[test]
fn along_with_one_key_needs_no_by() {
    let model = built(&format!(
        "{ADDRESSES}
relate(Order, Address, N:1)
forbidden(Order, Address, Order.id == 0, Address.id == 0).along(Order, Address)
"
    ));
    let CrossConstraintScope::RelationPath { links, .. } =
        &model.cross_forbidden_constraints[0].scope_semantics
    else {
        panic!("expected an .along path");
    };
    assert!(matches!(links.as_slice(), [Some(_)]), "{links:?}");
}

#[test]
fn by_naming_no_key_on_the_path_is_unknown_owner_role() {
    let (_, errors) = build(&format!("{TWO_ADDRESSES}\n{FORBID}.role(ship)\n"));
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, RdraError::UnknownOwnerRole { role, .. } if role == "ship")),
        "{errors:?}"
    );
}

#[test]
fn by_without_along_is_an_error() {
    let (_, errors) = build(&format!(
        "{TWO_ADDRESSES}
forbidden(Order, Address, Order.status == shipped, Address.status == closed).role(ship_to)
"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::RoleWithoutJoin]),
        "{errors:?}"
    );
}

#[test]
fn role_or_key_on_a_many_to_many_is_an_error_naming_the_junction_form() {
    for (chain, method) in [(".role(buyer)", "role"), (".key(order_ref)", "key")] {
        let (_, errors) = build(&format!(
            "{ADDRESSES}
entity OrderAddress \"OA\" {{ id: Int @pk  order_ref: Int }}
relate(Order, Address, N:M).via(OrderAddress){chain}
"
        ));
        assert!(
            matches!(errors.as_slice(), [RdraError::KeyOptionOnManyToMany { method: m }] if m == method),
            "{chain}: {errors:?}"
        );
        assert!(errors[0].to_string().contains("relate(Junction, A, N:1)"));
    }
}

#[test]
fn by_on_a_single_entity_constraint_is_an_error() {
    for constraint in [
        "forbidden(Order, status == shipped).role(ship_to)",
        "invariant(Order).when(status == shipped).then(status == shipped).role(ship_to)",
    ] {
        let (_, errors) = build(&format!("{TWO_ADDRESSES}\n{constraint}\n"));
        assert!(
            errors
                .iter()
                .any(|e| matches!(e, RdraError::RoleWithoutJoin)),
            "{constraint}: {errors:?}"
        );
    }
}

const LINES: &str = "entity Order \"O\" { id: Int @pk }\nentity Line \"L\" { id: Int @pk }\n";

/// `(optional, children.min, children.max)` of the one key of `Line`.
fn line_key(relate: &str) -> (bool, Min, Max) {
    let model = built(&format!("{LINES}{relate}\n"));
    let line = entity_key(&model, "Line");
    let (_, fk) = model
        .foreign_keys()
        .find(|(_, fk)| fk.child == line)
        .unwrap_or_else(|| panic!("{relate}: no key on Line"));
    (fk.optional(), fk.children.min, fk.children.max)
}

#[test]
fn a_child_side_range_sets_the_minimum_children_and_keeps_the_kind() {
    for (card, min, max) in [
        ("N:1", Min::Zero, Max::Many),
        ("0..*:1", Min::Zero, Max::Many),
        ("1..*:1", Min::One, Max::Many),
        ("1:1", Min::Zero, Max::One),
        ("0..1:1", Min::Zero, Max::One),
        ("1..1:1", Min::One, Max::One),
    ] {
        let relate = format!("relate(Line, Order, {card})");
        assert_eq!(line_key(&relate), (false, min, max), "{card}");
    }
    assert_eq!(
        line_key("relate(Order, Line, 1:1..*)"),
        (false, Min::One, Max::Many),
        "1:N puts the child on the right"
    );
    assert_eq!(
        line_key("relate(Line, Order, 1..*:1).optional()"),
        (true, Min::One, Max::Many)
    );
}

/// A high end from 2 to 255 is the many side with a maximum, `MaxCard_*`'s count.
#[test]
fn a_child_side_high_end_above_one_is_many_with_a_maximum() {
    for (card, min, most) in [
        ("0..3:1", Min::Zero, Some(3)),
        ("1..5:1", Min::One, Some(5)),
        ("0..255:1", Min::Zero, Some(255)),
        ("0..*:1", Min::Zero, None),
        ("N:1", Min::Zero, None),
    ] {
        let model = built(&format!("{LINES}relate(Line, Order, {card})\n"));
        let line = entity_key(&model, "Line");
        let (_, fk) = model
            .foreign_keys()
            .find(|(_, fk)| fk.child == line)
            .unwrap_or_else(|| panic!("{card}: no key on Line"));
        assert_eq!(
            (fk.children.min, fk.children.max, fk.children.most),
            (min, Max::Many, most),
            "{card}"
        );
    }
}

#[test]
fn a_range_out_of_bounds_on_the_parent_side_or_on_an_nm_is_an_error() {
    for (card, want) in [
        ("2..*:1", "range '2..*'"),
        ("0..0:1", "range '0..0'"),
        ("1..256:1", "range '1..256'"),
        ("0..03:1", "range '0..03'"),
        ("N:0..1", ".optional()"),
        ("1..*:1..1", ".optional()"),
        ("1:0..1", ".optional()"),
    ] {
        let (model, errors) = build(&format!("{LINES}relate(Line, Order, {card})\n"));
        assert!(
            matches!(
                errors.as_slice(),
                [RdraError::MinCardOutOfRange { .. } | RdraError::MinCardOnParentSide { .. }]
            ),
            "{card}: {errors:?}"
        );
        assert!(
            errors[0].to_string().contains(want),
            "{card}: {}",
            errors[0]
        );
        assert_eq!(model.foreign_keys().count(), 0, "{card}");
    }
    let (_, errors) = build(&format!(
        "{LINES}entity J \"J\" {{ id: Int @pk }}\nrelate(Line, Order, 1..*:M).via(J)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::MinCardOnManyToMany { .. }]),
        "{errors:?}"
    );
}

/// Permit is registered under its application (1:1, role `Application` by default), and an
/// application `renews` a permit: two keys between one pair, in opposite directions.
const RENEWS: &str = r#"
entity Permit "P" { id: Int @pk  status: Enum(valid, expired) @default(valid) }
entity Application "A" { id: Int @pk  status: Enum(open, done) @default(open) }
relate(Permit, Application, 1:1)
relate(Application, Permit, N:1).optional().role(renews)
"#;

fn role_of(model: &SemanticModel, join: Join) -> Option<String> {
    match join {
        Join::Key(id) => Some(model.key_role(model.foreign_key(id)).to_string()),
        Join::Unrelated => None,
        Join::Ambiguous(ids) => Some(format!(
            "ambiguous: {}",
            ids.iter()
                .map(|id| model.key_role(model.foreign_key(*id)))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

#[test]
fn join_key_is_the_one_key_or_the_one_a_selector_names() {
    let model = built(RENEWS);
    let (p, a) = (
        entity_key(&model, "Permit"),
        entity_key(&model, "Application"),
    );
    let join = |by: &[&str]| {
        let by: Vec<String> = by.iter().map(ToString::to_string).collect();
        role_of(&model, model.join_key(a, p, &by))
    };
    assert_eq!(join(&[]).as_deref(), Some("ambiguous: Application, renews"));
    assert_eq!(join(&["renews"]).as_deref(), Some("renews"));
    // The parent id names a key without `.role`, in any case.
    assert_eq!(join(&["application"]).as_deref(), Some("Application"));
    // A selector that names neither key leaves the join ambiguous; one that names both too.
    assert_eq!(
        join(&["nosuch"]).as_deref(),
        Some("ambiguous: Application, renews")
    );
    assert_eq!(
        join(&["renews", "Application"]).as_deref(),
        Some("ambiguous: Application, renews")
    );
    // Either direction is the same join.
    assert_eq!(
        role_of(&model, model.join_key(p, a, &["renews".to_string()])).as_deref(),
        Some("renews")
    );

    let one = built(&format!("{ADDRESSES}\nrelate(Order, Address, N:1)\n"));
    let (o, ad) = (entity_key(&one, "Order"), entity_key(&one, "Address"));
    assert_eq!(
        role_of(&one, one.join_key(o, ad, &[])).as_deref(),
        Some("Address")
    );
    // A selector on a unique join changes nothing.
    let by = ["nosuch".to_string()];
    assert_eq!(
        role_of(&one, one.join_key(o, ad, &by)).as_deref(),
        Some("Address")
    );
    assert_eq!(role_of(&one, one.join_key(o, o, &[])), None);
}

#[test]
fn join_key_tells_two_self_keys_apart_by_role() {
    let model = built(
        r#"
entity Staff "S" { id: Int @pk }
relate(Staff, Staff, N:1).optional().role(manager)
relate(Staff, Staff, N:1).optional().role(mentor)
"#,
    );
    let s = entity_key(&model, "Staff");
    assert_eq!(
        role_of(&model, model.join_key(s, s, &[])).as_deref(),
        Some("ambiguous: manager, mentor")
    );
    let by = ["mentor".to_string()];
    assert_eq!(
        role_of(&model, model.join_key(s, s, &by)).as_deref(),
        Some("mentor")
    );
}

#[test]
fn a_selector_naming_no_key_of_the_join_is_unknown_owner_role() {
    for statement in [
        "condition C \"c\"\nholds(C, Permit.status == valid).role(renew)",
        "condition C \"c\"\nholds(C, Application.status == open).none(Permit).role(renew)",
        "invariant(Application).when(status == done).none(Permit).role(renew)",
    ] {
        let (_, errors) = build(&format!("{RENEWS}\n{statement}\n"));
        assert!(
            errors.iter().any(
                |e| matches!(e, RdraError::UnknownOwnerRole { role, roles, .. }
                    if role == "renew" && roles.contains("renews"))
            ),
            "{statement}: {errors:?}"
        );
    }
    let (_, errors) = build(&format!(
        "{RENEWS}\nusecase U \"u\"\nupdates(U, Permit)\nsets(U, Permit.status == valid).role(renews)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::RoleNotUpdated { .. }]),
        "no `updates` of the use case writes the row of the role: {errors:?}"
    );
}

#[test]
fn a_selector_before_the_quantifier_of_an_invariant_selects_nothing() {
    let (_, errors) = build(&format!(
        "{RENEWS}\ninvariant(Application).role(renews).when(status == done).none(Permit)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::RoleWithoutJoin]),
        "{errors:?}"
    );
}

#[test]
fn each_selector_belongs_to_the_call_before_it() {
    let model = built(&format!(
        "{RENEWS}\ncondition C \"c\"\nholds(C, Application.status == open).role(renews).none(Permit).role(Application)\n"
    ));
    let body = model
        .conditions
        .values()
        .find_map(|c| c.body.as_ref())
        .unwrap();
    assert_eq!(body.by, ["renews"]);
    assert_eq!(body.quantifiers[0].by, ["Application"]);
    assert!(body.quantifiers[0].conditions.is_empty());
}

const ASSIGNMENT: &str = r#"
entity Handler "Handler" { id: Int @pk  busy: Bool @default(false) }
entity Case "Case" { id: Int @pk  status: Enum(new, assigned) @default(new) }
entity Note "Note" { id: Int @pk }
relate(Note, Case, N:1)
usecase Assign "assign"
"#;

/// `links(UC, Child, Parent)` follows the one `.optional()` key from the child to the parent,
/// or the one its `.role` names (#89).
#[test]
fn a_links_follows_the_optional_key_from_the_child_to_the_parent() {
    let model = built(&format!(
        "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nlinks(Assign, Case, Handler)\n"
    ));
    let key = model.links[0].key.expect("the key");
    assert_eq!(model.foreign_key(key).child, entity_key(&model, "Case"));
    assert_eq!(model.foreign_key(key).parent, entity_key(&model, "Handler"));

    let model = built(&format!(
        "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nrelate(Case, Handler, N:1).optional().role(backup)\nlinks(Assign, Case, Handler).role(backup)\n"
    ));
    let key = model.links[0].key.expect("the key");
    assert_eq!(model.foreign_key(key).role.as_deref(), Some("backup"));
}

/// `relinks` and `unlinks` follow the key as `links` does (#92): the one from the child to
/// the parent, or the one `.role` names. A `relinks` may follow a mandatory key, since a child
/// that always has a parent can still move.
#[test]
fn a_relinks_and_an_unlinks_follow_the_key_as_a_links_does() {
    let model = built(&format!(
        "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nrelate(Case, Handler, N:1).optional().role(backup)\n\
         usecase Reassign \"reassign\"\nusecase Release \"release\"\n\
         relinks(Reassign, Case, Handler).role(backup)\nunlinks(Release, Case, Handler).role(backup)\nrelinks(Assign, Note, Case)\n"
    ));
    let kinds: Vec<(LinkKind, Option<&str>)> = model
        .links
        .iter()
        .map(|l| {
            (
                l.kind,
                l.key
                    .map(|k| model.foreign_key(k).role.as_deref().unwrap_or("-")),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            (LinkKind::Relinks, Some("backup")),
            (LinkKind::Unlinks, Some("backup")),
            (LinkKind::Relinks, Some("-")),
        ]
    );
}

#[test]
fn a_links_without_a_usable_key_is_an_error_naming_the_fix() {
    for (links, check) in [
        (
            "relate(Case, Handler, N:1).optional()\nlinks(Assign, Handler, Case)",
            RdraError::LinkWithoutKey {
                pred: "links".into(),
                usecase: "Assign".into(),
                child: "Handler".into(),
                parent: "Case".into(),
            },
        ),
        (
            "relate(Case, Handler, N:1).optional()\nunlinks(Assign, Handler, Case)",
            RdraError::LinkWithoutKey {
                pred: "unlinks".into(),
                usecase: "Assign".into(),
                child: "Handler".into(),
                parent: "Case".into(),
            },
        ),
        (
            "links(Assign, Note, Case)",
            RdraError::LinkOnMandatoryKey {
                statement: "links(Assign, Note, Case)".into(),
                child: "Note".into(),
                parent: "Case".into(),
                role: "Case".into(),
            },
        ),
        (
            "unlinks(Assign, Note, Case)",
            RdraError::LinkOnMandatoryKey {
                statement: "unlinks(Assign, Note, Case)".into(),
                child: "Note".into(),
                parent: "Case".into(),
                role: "Case".into(),
            },
        ),
    ] {
        let (model, errors) = build(&format!("{ASSIGNMENT}\n{links}\n"));
        assert_eq!(
            errors.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec![check.to_string()],
            "{links}"
        );
        assert_eq!(model.links[0].key, None, "{links}");
    }
    // One use case states one link form per key; the second one is the error.
    for second in ["relinks", "unlinks", "links"] {
        let (model, errors) = build(&format!(
            "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nlinks(Assign, Case, Handler)\n{second}(Assign, Case, Handler)\n"
        ));
        assert_eq!(
            errors.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec![RdraError::ConflictingLinks {
                statement: format!("{second}(Assign, Case, Handler)"),
                role: "Handler".into(),
                first: "links(Assign, Case, Handler)".into(),
            }
            .to_string()],
            "{second}"
        );
        assert!(model.links[0].key.is_some() && model.links[1].key.is_none());
    }
    let (_, errors) = build(&format!(
        "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nrelate(Case, Handler, N:1).optional().role(backup)\nlinks(Assign, Case, Handler)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::AmbiguousOwnerLink { statement, first, .. }]
            if statement == "links(Assign, Case, Handler)" && first == "Handler"),
        "{errors:?}"
    );
    let (_, errors) = build(&format!(
        "{ASSIGNMENT}\nrelate(Case, Handler, N:1).optional()\nlinks(Assign, Case, Handler).role(nope)\n"
    ));
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, RdraError::UnknownOwnerRole { role, .. } if role == "nope")),
        "{errors:?}"
    );
}

#[test]
fn a_key_copied_from_an_enum_key_keeps_its_value_labels() {
    let model = built(
        r#"
entity Plan "Plan" { code: Enum(basic "ベーシック", pro "プロ") @pk }
entity Contract "Contract" { id: Int @pk }
relate(Contract, Plan, N:1)
"#,
    );
    let contract = &model.entities[entity_key(&model, "Contract")];
    let copied = contract
        .columns
        .iter()
        .find(|c| matches!(c.col_type, ColumnType::Enum(_)))
        .expect("Contract gets a key column copied from Plan.code");
    assert_eq!(
        copied.value_labels,
        [Some("ベーシック".to_string()), Some("プロ".to_string())]
    );
}
