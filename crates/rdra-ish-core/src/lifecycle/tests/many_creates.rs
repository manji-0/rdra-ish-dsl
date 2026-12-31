//! `creates(UC, Child).many()`: one call creates one row of the child or more under the parent it
//! creates. The corpus case `safety_many_rows` holds what the engines decide of it.

use super::*;
use crate::lifecycle::types::{Action, Effect, GuardWhy, ParamRole};

const ORDER: &str = r#"
variation Kind "k" { gift "g" plain "p" }
entity Order "O" { id: Int @pk  status: Enum(open, sent) @default(open) }
entity Line "L" {
  id: Int @pk
  kind: Kind
  @unique(order_id, kind)
}
relate(Line, Order, N:1)
usecase Place "place"
"#;

fn model(lines: &str) -> SemanticModel {
    model_from(&format!("{ORDER}{lines}"))
}

/// The names of the findings `check` gives the model at two slots.
fn findings(model: &SemanticModel) -> Vec<String> {
    let d = derive_scoped(model, Bounds::VERIFY, &Scope::ALL);
    let names = d.diags.iter().map(|x| x.diag.name(&[]));
    names.collect()
}

/// Why `Place` cannot create several lines, or `None` when it can.
fn refusal(lines: &str) -> Option<String> {
    let built = TransitionSystem::build(&model(lines), Bounds::VERIFY, &Scope::ALL);
    built.diags.into_iter().find_map(|x| match x.diag {
        StateDiag::UnsupportedMany { why, .. } => Some(why),
        _ => None,
    })
}

#[test]
fn a_call_of_several_rows_adds_a_step_under_the_parent_it_created() {
    let model = model("creates(Place, Order)\ncreates(Place, Line).many()");
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let added = (ts.actions.iter())
        .find(|a| a.name == "Place_more_Line")
        .expect("the added step");
    let params: Vec<_> = added.params.iter().map(|p| (p.entity, p.role)).collect();
    let (line, order) = (ent(&ts, "Line"), ent(&ts, "Order"));
    assert_eq!(
        params,
        [(line, ParamRole::New), (order, ParamRole::Existing)]
    );
}

#[test]
fn a_model_without_many_keeps_its_steps() {
    let model = model("creates(Place, Order)\ncreates(Place, Line)");
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let names: Vec<&str> = ts.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Place"]);
}

/// Two lines of one order at one kind break the set. The caller picks each kind, so the call
/// refuses such a list; a call that gives every line one kind has no way to.
#[test]
fn the_rows_of_one_call_differ_where_the_call_can_vary_them() {
    let creates = "creates(Place, Order)\ncreates(Place, Line).many()\n";
    let picked = format!("{creates}chooses(Place, Line.kind)");
    assert_eq!(findings(&model(&picked)), Vec::<String>::new());
    let ts = TransitionSystem::build(&model(&picked), Bounds::VERIFY, &Scope::ALL).ts;
    let guards = ts.actions.iter().flat_map(|a| &a.guards);
    assert_eq!(guards.filter(|g| g.why == GuardWhy::RowsDiffer).count(), 1);
    let fixed = findings(&model(&format!("{creates}sets(Place, Line.kind == plain)")));
    assert!(
        fixed
            .iter()
            .any(|n| n.contains("Unique_Line_order_id_kind")),
        "{fixed:?}"
    );
}

/// A call takes several rows only of a child of a row it creates, in one transaction.
#[test]
fn many_needs_the_parent_created_in_the_same_transaction() {
    for (lines, says) in [
        ("creates(Place, Line).many()", "create the parent there too"),
        (
            "updates(Place, Order)\ncreates(Place, Line).many()",
            "create the parent there too",
        ),
        (
            "api PostOrder \"o\"\napi PostLine \"l\"\ninvokes(Place, PostOrder)\n\
             invokes(Place, PostLine)\ncreates(PostOrder, Order)\ncreates(PostLine, Line).many()",
            "several transactions",
        ),
    ] {
        let why = refusal(lines).unwrap_or_else(|| panic!("no refusal: {lines}"));
        assert!(why.contains(says), "{lines}: {why}");
    }
    assert_eq!(
        refusal("creates(Place, Order)\ncreates(Place, Line).many()"),
        None
    );
}

/// A gift goes to an order of one line. The step that gives it counts the lines, so it runs
/// after the call and no line of that call follows it.
#[test]
fn a_step_that_counts_the_rows_runs_after_the_call() {
    let gift = r#"
entity Gift "G" { id: Int @pk  status: Enum(on, off) @default(on) }
relate(Gift, Order, N:1)
usecase Give "give"
creates(Place, Order)
creates(Place, Line).many()
chooses(Place, Line.kind)
creates(Give, Gift)
condition OneLine "one line"
holds(OneLine, Order.status == open).at_most(1, Line)
applies_to(OneLine, Give)
"#;
    let broken = |rule: &str| findings(&model(&format!("{gift}{rule}")));
    let after = broken("invariant(Gift).at_most(1, Line).along(Gift, Order, Line)");
    assert!(
        !after.iter().any(|n| n.starts_with("Quantifier_")),
        "{after:?}"
    );
    // The orders of two lines are there: a call of two.
    let two = broken("invariant(Order).at_most(1, Line)");
    assert!(two.iter().any(|n| n.starts_with("Quantifier_")), "{two:?}");
}

/// Each line of a call takes one from its own product, in the added step as in the first. A
/// product the order has a key to as well is one for the call, and so is one it creates.
#[test]
fn each_row_updates_its_own_other_parent() {
    let lines = r#"
entity Product "P" { id: Int @pk  stock: Int @default(0) }
relate(Line, Product, N:1)
usecase Add "add"
creates(Add, Product)
chooses(Add, Product.stock)
creates(Place, Order)
creates(Place, Line).many()
chooses(Place, Line.kind)
"#;
    let takes = format!(
        "{lines}updates(Place, Product)\nsets(Place, Product.stock == Product.stock - 1)\n"
    );
    let ts = TransitionSystem::build(&model(&takes), Bounds::VERIFY, &Scope::ALL).ts;
    let product = ent(&ts, "Product");
    for name in ["Place", "Place_more_Line"] {
        let a = ts.actions.iter().find(|a| a.name == name).expect(name);
        let p = (a.params.iter())
            .position(|p| (p.entity, p.role) == (product, ParamRole::Existing))
            .expect("the step binds a product");
        assert!(a.effects.iter().any(|eff| matches!(eff,
            Effect::Transition { param, offset: Some(-1), .. } if usize::from(*param) == p)));
        assert!(a.guards.iter().any(|g| g.why == GuardWhy::Floor), "{name}");
    }
    assert_eq!(findings(&model(&takes)), Vec::<String>::new());
    for (more, says) in [
        ("relate(Order, Product, N:1)", "links to the row it creates"),
        ("deletes(Place, Product)", "deletes"),
    ] {
        let why = refusal(&format!("{takes}{more}\n")).unwrap_or_else(|| panic!("{more}"));
        assert!(why.contains(says), "{why}");
    }
}

/// Each line adds its amount to the total of the order the call creates, within the credit of
/// the order's customer.
const TOTAL: &str = r#"
entity Customer "C" { id: Int @pk  credit: Int @default(0) }
entity Order "O" { id: Int @pk  status: Enum(open, paid) @default(open)  total: Int @default(1) }
entity Line "L" { id: Int @pk  amount: Int }
relate(Order, Customer, N:1)
relate(Line, Order, N:1)
usecase Join "join"
usecase Place "place"
usecase Pay "pay"
creates(Join, Customer)
chooses(Join, Customer.credit)
creates(Place, Order)
creates(Place, Line).many()
chooses(Place, Line.amount)
sets(Place, Order.total == Order.total + Line.amount)
transitions(Pay, Order.status, open -> paid)
"#;

fn total_model(lines: &str) -> TransitionSystem {
    let model = model_from(&format!("{TOTAL}{lines}"));
    let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
    assert!(built.diags.is_empty(), "{:?}", built.diags);
    built.ts
}

#[test]
fn each_row_adds_to_a_total_of_the_created_parent() {
    let ts = total_model("");
    let more = (ts.actions.iter())
        .find(|a| a.name == "Place_more_Line")
        .expect("the added step");
    assert!(more.guards.iter().any(|g| g.sum().is_some()));
    let broken = |rule: &str| {
        let model = model_from(&format!("{TOTAL}{rule}\n"));
        let names = findings(&model);
        names.iter().any(|n| n.contains("Forbidden_"))
    };
    // The default counts, so no order holds less, and a line of 1 beside a total of 5 has another.
    assert!(!broken("forbidden(Order, total == 0)"));
    assert!(broken(
        "forbidden(Order, Line, Order.total == 5, Line.amount == 1).along(Line, Order)"
    ));
}

/// What a line adds may be on another row it has a key to, as the price of its product. A value
/// of the order or of its customer is added once, however many lines come.
#[test]
fn a_row_adds_a_value_of_its_other_parent() {
    let found = |amount: &str, rule: &str| {
        findings(&model_from(&format!(
            r#"
entity Customer "C" {{ id: Int @pk  fee: Int @default(1) }}
entity Product "P" {{ id: Int @pk  price: Int @default(1) }}
entity Order "O" {{ id: Int @pk  own: Int @default(1)  total: Int @default(0) }}
entity Line "L" {{ id: Int @pk }}
relate(Order, Customer, N:1)
relate(Line, Order, N:1)
relate(Line, Product, N:1)
usecase Place "place"
usecase Join "join"
usecase Stock "stock"
creates(Join, Customer)
creates(Stock, Product)
creates(Place, Order)
creates(Place, Line).many()
sets(Place, Order.total == Order.total + {amount})
{rule}
"#
        )))
    };
    let broken = |amount: &str, rule: &str| {
        let names = found(amount, rule);
        assert!(
            !names.iter().any(|n| n.contains("Unsupported")),
            "{names:?}"
        );
        names
            .iter()
            .any(|n| n.contains("Forbidden_") || n.contains("Quantifier_"))
    };
    let two = "forbidden(Order, total == 2)";
    assert!(broken("Product.price", two));
    // A limit of the total is checked with each line's price in it.
    let limited =
        "condition Cap \"c\"\nholds(Cap, Order.total <= Order.own)\napplies_to(Cap, Place)";
    assert!(!broken("Product.price", &format!("{limited}\n{two}")));
    // Two lines come, and the total holds the value once.
    let both = "invariant(Order).at_most(1, Line)";
    for once in ["Customer.fee", "Order.own"] {
        assert!(!broken(once, two), "{once}");
        assert!(broken(once, both), "{once}");
        let by_customer =
            "condition Cap \"c\"\nholds(Cap, Order.total <= Customer.fee)\napplies_to(Cap, Place)";
        assert!(broken(once, &format!("{by_customer}\n{both}")), "{once}");
    }
}

/// The limit is on the customer of the order, whom the line has no key to: the added step
/// binds the order's own.
#[test]
fn a_limit_of_the_total_holds_after_every_row() {
    let within = "condition Within \"w\"\nholds(Within, Order.total <= Customer.credit)\n\
                  applies_to(Within, Place)\n";
    let rule = "forbidden(Order, Customer, Order.total > Customer.credit).along(Order, Customer)\n";
    let found = |lines: &str| findings(&model_from(&format!("{TOTAL}{lines}")));
    let names = found(&format!("{within}{rule}"));
    assert!(!names.iter().any(|n| n.contains("Forbidden_")), "{names:?}");
    let names = found(rule);
    assert!(names.iter().any(|n| n.contains("Forbidden_")), "{names:?}");
}

/// A step that reads the total runs after the call: what it copies stays what the order holds.
#[test]
fn a_step_that_reads_the_total_runs_after_the_call() {
    let bill = r#"
entity Invoice "I" { id: Int @pk  total: Int }
relate(Invoice, Order, N:1)
usecase Bill "bill"
creates(Bill, Invoice)
sets(Bill, Invoice.total == Order.total)
forbidden(Invoice, Order, Invoice.total != Order.total).along(Invoice, Order)
"#;
    let names = findings(&model_from(&format!("{TOTAL}{bill}")));
    assert!(!names.iter().any(|n| n.contains("Forbidden_")), "{names:?}");
}

/// The steps check a condition after each row and the call after the last. The two agree only
/// on an upper limit of what the rows add to.
#[test]
fn a_condition_that_needs_the_last_total_is_refused() {
    let why = |cond: &str| {
        let lines = format!("condition C \"c\"\nholds(C, {cond})\napplies_to(C, Place)\n");
        let model = model_from(&format!("{TOTAL}{lines}"));
        let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
        built.diags.into_iter().find_map(|x| match x.diag {
            StateDiag::UnsupportedMany { why, .. } => Some(why),
            _ => None,
        })
    };
    for cond in [
        "Order.total >= 3",
        "Order.total == 3",
        "Order.total != 3",
        "Order.total <= Line.amount",
        "Order.total >= Customer.credit",
    ] {
        let why = why(cond).unwrap_or_else(|| panic!("no refusal: {cond}"));
        assert!(why.contains("only an upper limit"), "{cond}: {why}");
    }
    for cond in [
        "Order.total <= 4",
        "Order.total < Customer.credit",
        "Line.amount >= 1",
    ] {
        assert_eq!(why(cond), None, "{cond}");
    }
}

/// A line of a call takes a `Lot`, which lies in an `Area` that opens once.
const LOTS: &str = r#"
entity Area "A" { id: Int @pk  open: Bool @default(false) }
entity Lot "Lot" { id: Int @pk  free: Bool @default(true) }
relate(Lot, Area, N:1)
entity Client "C" { id: Int @pk  vip: Bool @default(true) }
entity Order "O" { id: Int @pk  status: Enum(open, sent) @default(open) }
relate(Order, Client, N:1)
entity Line "L" { id: Int @pk }
relate(Line, Order, N:1)
relate(Line, Lot, N:1)
usecase Open "open"
updates(Open, Area)
sets(Open, Area.open == true)
usecase Place "place"
creates(Place, Order)
creates(Place, Line).many()
condition C "the condition"
applies_to(C, Place)
"#;

/// The added step of `Place` in `LOTS` with `lines`, or why there is none.
fn lots(lines: &str) -> Result<Action, String> {
    let model = model_from(&format!("{LOTS}{lines}"));
    let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
    if let Some(why) = built.diags.into_iter().find_map(|x| match x.diag {
        StateDiag::UnsupportedMany { why, .. } => Some(why),
        _ => None,
    }) {
        return Err(why);
    }
    Ok((built.ts.actions.into_iter())
        .find(|a| a.name == "Place_more_Line")
        .expect("the added step"))
}

fn conditions(a: &Action) -> usize {
    (a.guards.iter())
        .filter(|g| matches!(g.why, GuardWhy::Condition { .. }))
        .count()
}

/// Every line is held to a condition on a row it reaches over another, not the first alone.
#[test]
fn each_row_asks_a_condition_over_a_join() {
    let over_a_join = "holds(C, Area.open == true).along(Line, Lot, Area)";
    assert_eq!(conditions(&lots(over_a_join).unwrap()), 1);
    // No use case closes an area, so a line in one that is not open was let in there.
    let rule = "forbidden(Line, Lot, Area, Area.open == false).along(Line, Lot, Area)";
    let guarded = model_from(&format!("{LOTS}{over_a_join}\n{rule}"));
    let broken = |m: &SemanticModel| {
        let names = findings(m).into_iter();
        (names.filter(|n| n.starts_with("MultiForbidden"))).collect::<Vec<_>>()
    };
    assert_eq!(broken(&guarded), Vec::<String>::new());
    let open = model_from(&format!("{LOTS}holds(C, Lot.free == true)\n{rule}"));
    assert_eq!(broken(&open).len(), 1, "{:?}", broken(&open));
}

/// A condition of the whole call is asked once, by its first row: from the second on, a count of
/// the client's orders has the order of the call in it.
#[test]
fn a_condition_that_reads_no_row_of_the_line_is_asked_once() {
    let count = "holds(C, Client.vip == true).none(Order.status == open).along(Client, Order)";
    assert_eq!(conditions(&lots(count).unwrap()), 0);
}

/// A row that the parent has a key to is bound for a condition that compares each line with it.
#[test]
fn a_condition_on_each_row_reads_a_row_of_the_parent() {
    let added = lots("holds(C, Lot.free == Client.vip)").unwrap();
    assert_eq!(conditions(&added), 1);
    assert_eq!(added.params.len(), 4, "{:?}", added.params);
}

/// A call of several rows takes one version, and each of its rows may update another row.
#[test]
fn a_version_the_caller_saw_is_refused_beside_many_rows() {
    let fresh = r#"
condition Fresh "f"
holds(Fresh, Lot.version == given(Lot.version))
"#;
    let model = LOTS.replace("free: Bool", "version: Int @version  free: Bool");
    let refused = |lines: &str| {
        let model = model_from(&format!("{model}{fresh}{lines}"));
        let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
        (built.diags.iter()).any(|x| matches!(x.diag, StateDiag::UnsupportedMany { .. }))
    };
    assert!(!refused("updates(Place, Lot)\n"));
    assert!(refused("updates(Place, Lot)\napplies_to(Fresh, Place)\n"));
}
