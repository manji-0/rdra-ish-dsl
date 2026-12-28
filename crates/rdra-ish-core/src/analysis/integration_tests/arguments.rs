//! Every argument of a chain call or a rule is read: one the analysis has no use for is an
//! error, so a name nothing declares there is reported (claim F3).

use crate::analysis::build_model;
use crate::diagnostics::RdraError;
use crate::model::{RefAction, SemanticModel};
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

const SHIPMENT: &str = r#"
entity Order "Order" { id: Int @pk  no: Int @unique }
entity Shipment "Shipment" { id: Int @pk  order_ref: Int  order_no: Int }
"#;

/// `.role`, `.on_delete` and `.on_update` of a `relate` take one name, and `.key` and
/// `.references` one or more: an argument past those, an expression, a dotted name or no
/// argument at all is `RelateOptionArguments` naming the option.
#[test]
fn a_relate_option_with_an_argument_it_does_not_read_is_an_error() {
    let mut wrong = Vec::new();
    for (option, method) in [
        (".role(r, X)", "role"),
        (".role(X.s == b)", "role"),
        (".role(X.y)", "role"),
        (".role()", "role"),
        (".on_delete(cascade, X)", "on_delete"),
        (".on_delete(X.s == b)", "on_delete"),
        (".on_delete()", "on_delete"),
        (".on_update(cascade, X)", "on_update"),
        (".on_update(X.y)", "on_update"),
        (".key(X.s == b)", "key"),
        (".key(order_ref, X.y)", "key"),
        (".key()", "key"),
        (".references(X.s == b)", "references"),
        (".references(no, X.y)", "references"),
        (".references()", "references"),
    ] {
        let relate = format!("relate(Shipment, Order, N:1){option}");
        let (_, errors) = build(&format!("{SHIPMENT}\n{relate}\n"));
        if !matches!(errors.as_slice(), [RdraError::RelateOptionArguments { method: m }] if m == method)
        {
            wrong.push(format!("{relate}: {errors:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The valid forms of the options still pass and still shape the key.
#[test]
fn relate_options_with_their_arguments_still_shape_the_key() {
    let (model, errors) = build(&format!(
        "{SHIPMENT}\nrelate(Shipment, Order, N:1).role(origin).references(no).key(order_no).on_delete(cascade).on_update(restrict)\n"
    ));
    assert!(errors.is_empty(), "{errors:?}");
    let (_, fk) = model.foreign_keys().next().expect("the relate has a key");
    assert_eq!(fk.role.as_deref(), Some("origin"));
    assert_eq!(fk.columns, [("order_no".to_string(), "no".to_string())]);
    assert_eq!(fk.on_delete, Some(RefAction::Cascade));
    assert_eq!(fk.on_update, Some(RefAction::Restrict));
}

const ONE_ADDRESS: &str = r#"
entity Address "Address" { id: Int @pk  status: Enum(open, closed) }
entity Order "Order" { id: Int @pk  status: Enum(pending, shipped) }
relate(Order, Address, N:1).optional().role(ship_to)
usecase Ship "Ship"
"#;

const TWO_ADDRESSES: &str = r#"
entity Address "Address" { id: Int @pk  status: Enum(open, closed) }
entity Order "Order" { id: Int @pk  status: Enum(pending, shipped) }
relate(Order, Address, N:1).optional().role(ship_to)
relate(Order, Address, N:1).optional().role(bill_to)
usecase Ship "Ship"
"#;

/// `.same(..)` takes the names of columns, follows a quantifier, and compares with a row of the
/// counted entity that the body names.
#[test]
fn same_takes_columns_of_a_row_the_body_reads() {
    let mut wrong = Vec::new();
    for (body, same) in [
        ("holds(C, Order).none(Order).same()", true),
        ("holds(C, Order).none(Order).same(Order.status)", true),
        ("holds(C, Order).same(status)", true),
        ("holds(C, Order).along(Order, Address).same(status)", true),
        ("holds(C, Address).none(Order).same(status)", true),
        ("holds(C, Order).none(Order).same(nope)", false),
        ("holds(C, Order).none(Order).below()", true),
        ("holds(C, Order).none(Order).above(Order.status)", true),
        ("holds(C, Order).below(rank)", true),
        ("holds(C, Address).none(Order).below(rank)", true),
        ("holds(C, Order).none(Order).below(rank, id)", true),
        // An `Enum` and a key have no order.
        ("holds(C, Order).none(Order).below(status)", true),
        ("holds(C, Order).none(Order).above(ship_to_id)", true),
        ("holds(C, Order).none(Order).above(nope)", false),
    ] {
        let (_, errors) = build(&format!("{ONE_ADDRESS}\ncondition C \"c\"\n{body}\n"));
        let found = match errors.as_slice() {
            [RdraError::SameColumns { .. }] => same,
            [RdraError::UnknownColumn { col, .. }] => !same && col == "nope",
            _ => false,
        };
        if !found {
            wrong.push(format!("{body}: {errors:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let (_, errors) = build(&format!(
        "{ONE_ADDRESS}\ncondition C \"c\"\nholds(C, Order).none(Order).same(status)\n"
    ));
    assert!(errors.is_empty(), "{errors:?}");
}

/// A `.role(..)` that picks a key takes the names of keys: an expression, a dotted name or no
/// argument is `RoleArguments`, on a rule, a condition, a link and a property alike. The bad
/// forms are written where one key joins, so no ambiguity joins the error.
#[test]
fn a_role_that_picks_a_key_takes_names_only() {
    let forbid = "forbidden(Order, Address, Order.status == shipped, Address.status == closed).along(Order, Address)";
    let holds = "condition C \"c\"\nholds(C, Order.status == pending).none(Address, Address.status == closed)";
    let property = "property P always(not (Order.status == shipped) or (Address.status == open)).along(Order, Address)";
    let mut wrong = Vec::new();
    for (statement, pred) in [
        (format!("{forbid}.role(X.s == b)"), "forbidden"),
        (format!("{forbid}.role(X.y)"), "forbidden"),
        (format!("{forbid}.role()"), "forbidden"),
        (format!("{holds}.role(X.y)"), "holds"),
        (
            "links(Ship, Order, Address).role(X.s == b)".to_string(),
            "links",
        ),
        (
            "unlinks(Ship, Order, Address).role()".to_string(),
            "unlinks",
        ),
        (format!("{property}.role(X.y)"), "property"),
    ] {
        let (_, errors) = build(&format!("{ONE_ADDRESS}\n{statement}\n"));
        if !matches!(errors.as_slice(), [RdraError::RoleArguments { pred: p }] if p == pred) {
            wrong.push(format!("{statement}: {errors:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    for statement in [
        format!("{forbid}.role(bill_to)"),
        format!("{holds}.role(ship_to)"),
        "links(Ship, Order, Address).role(ship_to)".to_string(),
        format!("{property}.role(bill_to)"),
    ] {
        let (_, errors) = build(&format!("{TWO_ADDRESSES}\n{statement}\n"));
        assert!(errors.is_empty(), "{statement}: {errors:?}");
    }
}

const CARDS: &str = r#"
actor Staff "Staff"
entity Member "Member" { id: Int @pk  status: Enum(active, withdrawn) @default(active) }
entity Card "Card" { id: Int @pk  status: Enum(ok, lost) @default(ok)  limit: Int }
entity Loan "Loan" { id: Int @pk  status: Enum(open, returned) @default(open) }
relate(Card, Member, N:1)
relate(Loan, Card, N:1)
usecase Lend "Lend"
usecase Return "Return"
performs(Staff, Lend)
performs(Staff, Return)
creates(Lend, Loan)
transitions(Return, Loan.status, open -> returned)
condition C "c"
"#;

/// A rule's or an assertion's argument where a condition goes is a comparison (or a mark, in
/// a `.lemma()` rule): a name or a string there is `TypeMismatch`, not left out of the rule.
/// A quantifier that finds its entity in its conditions reports it once.
#[test]
fn a_name_where_a_condition_goes_is_an_error() {
    let mut wrong = Vec::new();
    for statement in [
        "forbidden(Card, Card.status == lost, X)",
        "forbidden(Card, Card.status == lost, \"X\")",
        "required(Card, Card.status == ok, X)",
        "exclusive(Card, Card.status == ok, Card.status == lost, X)",
        "invariant(Card).when(status, lost, X).then(Card.limit == 0)",
        "invariant(Card).when(Card.status == lost, X).then(Card.limit == 0)",
        "invariant(Card).when(Card.status == lost).then(Card.limit == 0, X)",
        "invariant(Card).when(Card.status == lost).then(Card.limit == 0).then(X)",
        "invariant(Card).when(Card.status == lost).then(X)",
        "forbidden(Loan, Member, Loan.status == open, X).along(Loan, Card, Member)",
        "invariant(Loan, Member).when(Loan.status == open, X).then(Member.status == active).along(Loan, Card, Member)",
        "invariant(Loan, Member).when(Loan.status == open).then(Member.status == active, X).along(Loan, Card, Member)",
        "holds(C, Card.status == ok).none(Loan, Loan.status == open, X)",
        "holds(C, Card.status == ok).none(Loan.status == open, X)",
        "holds(C, Card.status == ok).at_most(2, Loan, Loan.status == open, X)",
        "after(Lend, Return).assert(Loan.status == open, X)",
    ] {
        let (_, errors) = build(&format!("{CARDS}\n{statement}\n"));
        let want = if statement.contains("\"X\"") { "\"X\"" } else { "X" };
        if !matches!(errors.as_slice(), [RdraError::TypeMismatch { id, .. }] if id == want) {
            wrong.push(format!("{statement}: {errors:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The forms with every argument a condition still pass, the column-and-value pair of a
/// one-entity invariant among them.
#[test]
fn rules_whose_arguments_are_all_conditions_still_pass() {
    for statement in [
        "forbidden(Card, Card.status == lost, Card.limit == 0)",
        "required(Card, Card.status == ok)",
        "exclusive(Card, Card.status == ok, Card.status == lost)",
        "invariant(Card).when(status, lost).then(Card.limit == 0)",
        "invariant(Card).when(Card.status == lost).then(status, ok)",
        "forbidden(Loan, Member, Loan.status == open, Member.status == withdrawn).along(Loan, Card, Member)",
        "holds(C, Card.status == ok).none(Loan, Loan.status == open)",
        "after(Lend, Return).assert(Loan.status == returned)",
    ] {
        let (_, errors) = build(&format!("{CARDS}\n{statement}\n"));
        assert!(errors.is_empty(), "{statement}: {errors:?}");
    }
    let (model, _) = build(&format!(
        "{CARDS}\ninvariant(Card).when(status, lost).then(Card.limit == 0)\n"
    ));
    assert_eq!(model.entity_invariants.len(), 1);
    assert_eq!(model.entity_invariants[0].guards.len(), 1);
}

const BUSINESS: &str = r#"
business Clinic "Clinic"
buc Booking "Booking"
medium Desk "Desk"
"#;

/// `belongs(Buc, Business).by(...)` takes media and quoted strings: an expression there is
/// `TypeMismatch`, not dropped, and the valid forms are still recorded.
#[test]
fn belongs_by_takes_media_and_strings_only() {
    let (_, errors) = build(&format!(
        "{BUSINESS}belongs(Booking, Clinic).by(X.s == b)\n"
    ));
    assert!(
        matches!(errors.as_slice(), [RdraError::TypeMismatch { pred, .. }] if pred == "belongs context"),
        "{errors:?}"
    );
    let (model, errors) = build(&format!(
        "{BUSINESS}belongs(Booking, Clinic).by(Desk).by(\"tablet\")\n"
    ));
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(model.business_mapping_contexts[0].bys.len(), 2);
}
