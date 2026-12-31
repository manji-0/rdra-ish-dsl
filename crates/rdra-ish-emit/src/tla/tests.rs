use super::*;
use rdra_ish_core::analysis::build_model;
use rdra_ish_core::lifecycle::{has_errors, Bounds, Caps, Scope, Target};
use rdra_ish_syntax::parse;

pub(super) fn system(src: &str) -> TransitionSystem {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let built = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL);
    assert!(!has_errors(&built.diags), "{:?}", built.diags);
    built.ts
}

fn sample(name: &str) -> String {
    std::fs::read_to_string(format!("../../samples/formal-verification/{name}"))
        .expect("formal-verification sample")
}

#[test]
fn tla_order_snapshot() {
    let bundle = print(&system(&sample("order.rdra")), PrintMode::Check, "RdraSpec");
    insta::assert_snapshot!(bundle.tla);
    insta::assert_snapshot!("order_cfg", bundle.cfg);
}

const PUBLISHED_OUTBOX: &str = r#"
system Auth "Auth"
actor User "User"
usecase Login "Log in"
performs(User, Login)
entity Session "Session" { id: Int @pk  status: Enum(active, revoked) @default(active) }
entity LoginRecord "Login record" { id: Int @pk  result: Enum(succeeded, failed) }
creates(Login, Session)
creates(Login, LoginRecord)
sets(Login, LoginRecord.result == succeeded)
exposes(Auth, LoginRecord).append()
"#;

#[test]
fn tla_published_outbox_is_one_action_snapshot() {
    let bundle = print(&system(PUBLISHED_OUTBOX), PrintMode::Check, "RdraSpec");
    assert!(bundle.tla.contains("\nLogin(p0) ==\n"), "{}", bundle.tla);
    assert!(!bundle.tla.contains("Login_1"), "{}", bundle.tla);
    insta::assert_snapshot!(bundle.tla);
}

/// A `can_reach` is CTL, which TLC cannot check: the module names it in a comment, and no
/// cfg checks it.
#[test]
fn a_can_reach_is_a_comment_and_no_check() {
    let ts = system(&sample("can_reach_unmet.rdra"));
    let bundle = print(&ts, PrintMode::Check, "M");
    assert!(
        bundle.tla.contains(
            "\\* can_reach properties are CTL, AG (present => E[present U (present /\\ goal)]),\n\
             \\* which no TLA+ formula states and TLC does not check; rdra-ish check and verify\n\
             \\* decide them by BFS.\n\
             \\*   OrderCanFinish: \\A b0 \\in Order_Ids : AG((Order_exists[b0] = \"present\") => E[(Order_exists[b0] = \"present\") U ((Order_exists[b0] = \"present\") /\\ (Order_status[b0] \\in {\"delivered\", \"cancelled\"}))])\n"
        ),
        "{}",
        bundle.tla
    );
    assert!(!bundle.tla.contains("OrderCanFinish =="), "{}", bundle.tla);
    for mode in [PrintMode::Check, PrintMode::Temporal] {
        let cfg = print(&ts, mode, "M").cfg;
        assert!(!cfg.contains("OrderCanFinish"), "{cfg}");
    }
}

#[test]
fn check_cfg_names_each_invariant_and_explore_cfg_checks_nothing() {
    let ts = system(&sample("order.rdra"));
    let check = print(&ts, PrintMode::Check, "M").cfg;
    assert!(
        check.contains("INVARIANT TypeOK\nINVARIANT Forbidden_Order_0\nINVARIANT Inv_Order_0\n")
    );
    assert!(check.contains("PROPERTY AfterAssert_DeliverOrder_0\n"));
    assert!(!check.contains("Safety"));
    let explore = print(&ts, PrintMode::Explore, "M").cfg;
    assert_eq!(explore, "SPECIFICATION Spec\nCHECK_DEADLOCK FALSE\n");
}

/// `print_bound` splits `Next` into one operator per binding, which TLC names each step
/// by, and `bound_action_index` reads the action and binding back from that name (claim T1 of
/// docs/theory/claims.md). The cfg is `print`'s.
#[test]
fn a_bound_module_names_each_binding_of_an_action() {
    let ts = system(&sample("order.rdra"));
    let (plain, bound) = (
        print(&ts, PrintMode::Safety, "M"),
        print_bound(&ts, PrintMode::Safety, "M"),
    );
    assert_eq!(plain.cfg, bound.cfg);
    let pay = (ts.action_ids())
        .find(|&a| ts.actions()[a.index()].name == "CapturePay")
        .expect("CapturePay");
    let names = &bound.names;
    let slots = ts.slots(ts.actions()[pay.index()].params[0].entity);
    assert_eq!(slots, 2, "VERIFY bounds give two orders");
    for s in 0..slots as u8 {
        let name = names.bound_action(pay, &[s]);
        assert_eq!(name, format!("{}_at_{}", names.action(pay), s + 1));
        let def = format!("{name} == {}({}) /\\ TRUE\n", names.action(pay), s + 1);
        assert!(bound.tla.contains(&def), "{}", bound.tla);
        assert!(
            bound.tla.contains(&format!("  \\/ {name}\n")),
            "{}",
            bound.tla
        );
        assert_eq!(
            names.bound_action_index(&ts, &name),
            Some((pay, Some(vec![s])))
        );
        assert_eq!(names.action_index(&ts, &name), Some(pay));
    }
    let plain_name = names.action(pay);
    assert_eq!(names.bound_action_index(&ts, plain_name), Some((pay, None)));
    let two = format!("{plain_name}_at_1_1");
    assert_eq!(names.bound_action_index(&ts, &two), None);
    assert!(!plain.tla.contains(&format!("{plain_name}_at_1")));
}

#[test]
fn a_property_cfg_checks_that_property_alone() {
    let ts = system(&sample("order.rdra"));
    let temporal = print(&ts, PrintMode::Temporal, "M");
    let one = print(&ts, PrintMode::Property(1), "M");
    let props = |cfg: &str| -> Vec<String> {
        cfg.lines()
            .filter(|l| l.starts_with("PROPERTY") || l.starts_with("INVARIANT"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(
        props(&temporal.cfg),
        [
            "INVARIANT TypeOK",
            "PROPERTY PaidLeadsToShipped",
            "PROPERTY EventuallyTerminal"
        ]
    );
    assert_eq!(
        props(&one.cfg),
        ["INVARIANT TypeOK", "PROPERTY EventuallyTerminal"]
    );
    assert_eq!(one.tla, temporal.tla, "the same module, fairness included");
}

/// The name BFS gives a failed after-assert is the property TLC checks and reports.
#[test]
fn the_bfs_after_assert_name_is_the_tla_property_name() {
    let src = sample("after_assert_unmet.rdra");
    let (ast, _) = parse(&src);
    let (model, _) = build_model(&ast);
    let report = rdra_ish_core::lifecycle::derive_states(
        &model,
        &Scope::ALL,
        rdra_ish_core::lifecycle::Caps::for_instances(1),
    );
    let names: Vec<String> = report
        .diags
        .iter()
        .filter(|d| {
            matches!(
                d.diag,
                rdra_ish_core::lifecycle::StateDiag::AfterAssertViolated { .. }
            )
        })
        .map(|d| d.diag.name(&[]))
        .collect();
    assert_eq!(names, ["AfterAssert_DeliverOrder_0"]);
    let cfg = print(&system(&src), PrintMode::Check, "M").cfg;
    assert!(cfg.contains(&format!("PROPERTY {}\n", names[0])), "{cfg}");
}

#[test]
fn a_one_to_one_key_is_a_unique_invariant_over_two_binders() {
    let bundle = print(
        &system(&sample("one_to_one_shared.rdra")),
        PrintMode::Check,
        "M",
    );
    assert!(bundle.tla.contains(
        "Unique_Shipment_Order == \\A b0 \\in Shipment_Ids, b1 \\in Shipment_Ids : (Shipment_exists[b0] = \"present\" /\\ Shipment_exists[b1] = \"present\") => ((b0 = b1) \\/ (Shipment_owner_Order[b0] # Shipment_owner_Order[b1]))\n"
    ), "{}", bundle.tla);
    assert!(bundle.cfg.contains("INVARIANT Unique_Shipment_Order\n"));
    let optional = system(
        "entity A \"A\" { id: Int @pk }\nentity B \"B\" { id: Int @pk }\nusecase U \"U\"\ncreates(U, B)\nrelate(B, A, 1:1).optional()\n",
    );
    assert!(print(&optional, PrintMode::Check, "M")
        .tla
        .contains("((b0 = b1) \\/ (B_owner_A[b0] # B_owner_A[b1]) \\/ (B_owner_A[b0] = 0))"));
}

/// A delete the key's children reject waits until no present child names the row, apart
/// from a child the step deletes with it; the key gets `DanglingKey_<Child>_<role>`. A
/// cascade key keeps its unguarded delete and gets no such rule (#199).
#[test]
fn a_restricted_delete_is_guarded_by_its_children_and_its_key_cannot_dangle() {
    let src = |key: &str, extra: &str| {
        format!(
            "entity O \"O\" {{ id: Int @pk }}\nentity L \"L\" {{ id: Int @pk }}\nrelate(L, O, N:1){key}\nusecase Open \"o\"\nusecase Add \"a\"\nusecase Cancel \"c\"\ncreates(Open, O)\ncreates(Add, L)\ndeletes(Cancel, O)\n{extra}"
        )
    };
    let guard =
        "  /\\ \\A b0 \\in L_Ids : (L_exists[b0] = \"present\") => (~(L_owner_O[b0] = p0))\n";
    let bundle = print(&system(&src("", "")), PrintMode::Check, "M");
    assert!(bundle.tla.contains(guard), "{}", bundle.tla);
    assert!(bundle.tla.contains(
        "DanglingKey_L_O == \\A b0 \\in L_Ids : (L_exists[b0] = \"present\") => (\\E b1 \\in O_Ids : (O_exists[b1] = \"present\") /\\ (L_owner_O[b0] = b1))\n"
    ), "{}", bundle.tla);
    assert!(bundle.cfg.contains("INVARIANT DanglingKey_L_O\n"));
    let together = print(
        &system(&src("", "deletes(Cancel, L)")),
        PrintMode::Check,
        "M",
    );
    assert!(
        together
            .tla
            .contains("(L_exists[b0] = \"present\") => ((b0 = p0) \\/ (~(L_owner_O[b0] = p1)))"),
        "{}",
        together.tla
    );
    let cascade = print(
        &system(&src(".on_delete(cascade)", "")),
        PrintMode::Check,
        "M",
    );
    assert!(
        !cascade.tla.contains("=> (~(L_owner_O[b0]"),
        "{}",
        cascade.tla
    );
    assert!(!cascade.tla.contains("DanglingKey_"), "{}", cascade.tla);
    assert!(!cascade.cfg.contains("DanglingKey_"), "{}", cascade.cfg);
}

#[test]
fn a_child_side_minimum_is_an_invariant_over_a_parent_and_a_witness_child() {
    let bundle = print(
        &system(&sample("min_card_unmet.rdra")),
        PrintMode::Check,
        "M",
    );
    assert!(bundle.tla.contains(
        "MinCard_OrderLine_Order == \\A b0 \\in Order_Ids : (Order_exists[b0] = \"present\") => (\\E b1 \\in OrderLine_Ids : (OrderLine_exists[b1] = \"present\") /\\ (OrderLine_owner_Order[b1] = b0))\n"
    ), "{}", bundle.tla);
    assert!(bundle.cfg.contains("INVARIANT MinCard_OrderLine_Order\n"));
    let master = system(
        "entity A \"A\" { id: Int @pk }\nentity B \"B\" { id: Int @pk }\nrelate(B, A, 1..*:1)\n",
    );
    assert!(print(&master, PrintMode::Check, "M")
        .tla
        .contains("  /\\ B_owner_A = [i \\in B_Ids |-> i]\n"));
}

#[test]
fn a_none_guard_on_a_condition_is_a_universal_over_the_related_ids() {
    let tla = print(
        &system(&sample("quantifier_guard.rdra")),
        PrintMode::Check,
        "M",
    )
    .tla;
    let revoke = tla
        .split("\nRevoke(p0) ==\n")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .unwrap_or_else(|| panic!("no Revoke action in {tla}"));
    assert!(
        revoke.contains("\\A b0 \\in TerminalCertAssignment_Ids :"),
        "{revoke}"
    );
    assert!(
        revoke.contains("TerminalCertAssignment_owner_ClientCertificate[b0] = p0)"),
        "{revoke}"
    );
}

#[test]
fn a_none_guard_without_a_relate_ranges_over_every_row() {
    let src = r#"
entity Payment "P" { id: Int @pk  status: Enum(open, paid) }
entity Room "R" { id: Int @pk  state: Enum(free, busy) }
usecase Open "O"
usecase Pay "Pay"
usecase Occupy "Occ"
usecase Prepare "Prep"
creates(Open, Payment)
transitions(Pay, Payment.status, open -> paid)
creates(Prepare, Room)
transitions(Occupy, Room.state, free -> busy)
condition Quiet "Q"
holds(Quiet, Payment.status == open).none(Room.state == busy)
applies_to(Quiet, Pay)
"#;
    let tla = print(&system(src), PrintMode::Check, "M").tla;
    let pay = tla
        .split("\nPay(p0) ==\n")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .unwrap_or_else(|| panic!("no Pay action in {tla}"));
    assert!(
        pay.contains("\\A b0 \\in Room_Ids : (Room_exists[b0] = \"present\") => (~(Room_state[b0] = \"busy\"))"),
        "{pay}"
    );
}

#[test]
fn a_column_check_is_an_invariant_that_fails_on_null() {
    let bundle = print(&system(&sample("check_unmet.rdra")), PrintMode::Check, "M");
    assert!(bundle.tla.contains(
        "Check_CartLine_qty_0 == \\A b0 \\in CartLine_Ids : (CartLine_exists[b0] = \"present\") => (CartLine_qty[b0] >= 1)\n"
    ), "{}", bundle.tla);
    assert!(bundle.cfg.contains("INVARIANT Check_CartLine_qty_0\n"));
    let nullable = system(
        "entity L \"L\" { id: Int @pk  qty: Int @null @check(qty >= 1) }\nusecase A \"A\"\ncreates(A, L)\nsets(A, L.qty == 2)\n",
    );
    let tla = print(&nullable, PrintMode::Check, "M").tla;
    assert!(tla.contains(
        "Check_L_qty_0 == \\A b0 \\in L_Ids : (L_exists[b0] = \"present\") => (L_qty[b0] # -1 /\\ L_qty[b0] >= 1)\n"
    ), "{tla}");
}

#[test]
fn a_pre_existing_child_owner_starts_linked() {
    let src = |card: &str| {
        format!("entity A \"A\" {{ id: Int @pk }}\nentity B \"B\" {{ id: Int @pk }}\nrelate(B, A, {card})\n")
    };
    let n_to_one = print(&system(&src("N:1")), PrintMode::Check, "M").tla;
    assert!(
        n_to_one.contains("  /\\ B_owner_A \\in [B_Ids -> A_Ids]\n"),
        "{n_to_one}"
    );
    let one_to_one = print(&system(&src("1:1")), PrintMode::Check, "M").tla;
    assert!(
        one_to_one.contains("  /\\ B_owner_A = [i \\in B_Ids |-> i]\n"),
        "{one_to_one}"
    );
}

#[test]
fn after_assert_reads_the_post_state_of_its_action() {
    let tla = print(&system(&sample("order.rdra")), PrintMode::Check, "M").tla;
    assert!(tla.contains(
        "AfterAssert_DeliverOrder_0 == [][(\\A p0 \\in Order_Ids : DeliverOrder(p0) => ((Order_status'[p0] = \"delivered\") /\\ (Order_delivered_at'[p0] = \"present\")))]_vars"
    ), "{tla}");
}

#[test]
fn clock_ticks_by_one_inside_the_int_range_and_needs_no_fairness() {
    let tla = print(&system(&sample("now_coupon.rdra")), PrintMode::Check, "M").tla;
    assert!(
        tla.contains("Tick ==\n  /\\ now < 5\n  /\\ now' = now + 1\n"),
        "{tla}"
    );
    assert!(tla.contains("  \\/ Tick\n"));
    assert!(tla.contains("Spec == Init /\\ [][Next]_vars\n"));
    assert!(tla.contains("(~(Coupon_expired_at[b0] < now))"));
}

const NULLABLE: &str = r#"
entity Item "Item" {
  id: Int @pk
  qty: Int @null
}
usecase Make "Make"
usecase Fill "Fill"
usecase Drop "Drop"
creates(Make, Item)
updates(Fill, Item)
deletes(Drop, Item)
sets(Fill, Item.qty == 3)
forbidden(Item, qty < 2)
"#;

#[test]
fn null_int_is_minus_one_and_never_ordered() {
    let tla = print(&system(NULLABLE), PrintMode::Check, "M").tla;
    assert!(
        tla.contains("Item_qty \\in [Item_Ids -> IntRange \\cup {-1}]"),
        "{tla}"
    );
    assert!(tla.contains("Item_qty = [i \\in Item_Ids |-> -1]"));
    assert!(
        tla.contains("~(Item_qty[b0] # -1 /\\ Item_qty[b0] < 2)"),
        "{tla}"
    );
}

#[test]
fn delete_resets_the_slot_and_marks_it_deleted() {
    let tla = print(&system(NULLABLE), PrintMode::Check, "M").tla;
    assert!(
        tla.contains("Item_exists' = [Item_exists EXCEPT ![p0] = \"deleted\"]"),
        "{tla}"
    );
    assert!(
        tla.contains("Item_qty' = [Item_qty EXCEPT ![p0] = -1]"),
        "{tla}"
    );
}

#[test]
fn names_avoid_the_module_own_identifiers() {
    let src = r#"
entity E "E" {
  id: Int @pk
  status: Enum(a, b) @default(a)
}
usecase Init "Init"
usecase Next "Next"
creates(Init, E)
updates(Next, E)
transitions(Next, E.status, a -> b)
"#;
    let tla = print(&system(src), PrintMode::Check, "M").tla;
    assert!(tla.contains("Init_2(p0) =="), "{tla}");
    assert!(tla.contains("Next_2(p0) =="), "{tla}");
    assert!(tla.contains("\\E p0 \\in E_Ids : Next_2(p0)"));
}

#[test]
fn values_render_as_tlc_prints_them() {
    let enumd = Domain::Enum(vec!["a\"b".to_string()]);
    assert_eq!(render_value(&enumd, Value(0)), "\"a\\\"b\"");
    assert_eq!(
        render_value(
            &Domain::NullableInt(rdra_ish_core::lifecycle::Ints::up_to(5)),
            Value(0)
        ),
        "-1"
    );
    assert_eq!(
        render_value(
            &Domain::NullableInt(rdra_ish_core::lifecycle::Ints::up_to(5)),
            Value(4)
        ),
        "3"
    );
    // A nullable Enum or Bool is all strings, null first (#359).
    let nullable = Domain::NullableEnum(vec!["red".to_string(), "blue".to_string()]);
    assert_eq!(render_value(&nullable, Value(0)), "\"<null>\"");
    assert_eq!(render_value(&nullable, Value(2)), "\"blue\"");
    assert_eq!(render_value(&Domain::NullableBool, Value(0)), "\"<null>\"");
    assert_eq!(render_value(&Domain::NullableBool, Value(1)), "\"false\"");
    assert_eq!(render_value(&Domain::NullableBool, Value(2)), "\"true\"");
    let parent = system(&sample("order.rdra")).entity_ids().next().unwrap();
    let owner = |optional| Domain::Instance { parent, optional };
    assert_eq!(render_value(&owner(false), Value(0)), "1");
    assert_eq!(render_value(&owner(true), Value(0)), "0");
}

#[test]
fn module_name_is_sanitized() {
    let ts = system(&sample("order.rdra"));
    assert_eq!(
        print(&ts, PrintMode::Check, "my-spec.tla").module_name,
        "my_spec"
    );
    assert_eq!(print(&ts, PrintMode::Check, "").module_name, "RdraSpec");
}

#[test]
fn owner_vars_take_the_role_only_when_one_is_given() {
    let ts = system(
        r#"
entity Address "Address" { id: Int @pk }
entity Order "Order" { id: Int @pk }
usecase Place "Place"
creates(Place, Order)
relate(Order, Address, N:1)
relate(Order, Address, N:1).role(bill_to).optional()
"#,
    );
    let names = TlaNames::new(&ts);
    let owners: Vec<&str> = names
        .vars()
        .iter()
        .map(String::as_str)
        .filter(|n| n.contains("_owner_"))
        .collect();
    assert_eq!(owners, ["Order_owner_Address", "Order_owner_bill_to"]);
}

#[test]
fn along_by_links_through_the_owner_of_that_role() {
    let src = |role: &str| {
        format!(
            r#"
entity Address "Address" {{ id: Int @pk  status: Enum(open, closed) }}
entity Order "Order" {{ id: Int @pk  status: Enum(pending, shipped) }}
usecase Place "Place"
usecase Close "Close"
usecase Ship "Ship"
creates(Place, Order)
transitions(Close, Address.status, open -> closed)
transitions(Ship, Order.status, pending -> shipped)
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(bill_to)
forbidden(Order, Address, Order.status == shipped, Address.status == closed)
  .along(Order, Address).role({role})
"#
        )
    };
    for (role, other) in [("ship_to", "bill_to"), ("bill_to", "ship_to")] {
        let tla = print(&system(&src(role)), PrintMode::Check, "M").tla;
        let line = tla
            .lines()
            .find(|l| l.starts_with("MultiForbidden_"))
            .expect("the forbidden prints as an invariant");
        assert!(line.contains(&format!("Order_owner_{role}")), "{line}");
        assert!(!line.contains(&format!("Order_owner_{other}")), "{line}");
    }
}

/// `decode` inverts `canon` on every reached state, and rejects a text that is no value of
/// its domain, a key the system does not have, and a missing key.
#[test]
fn decode_inverts_canon() {
    let caps = rdra_ish_core::lifecycle::Caps::new(usize::MAX, 100_000);
    for name in [
        "order.rdra",
        "cross_order_payment_split.rdra",
        "now_coupon.rdra",
        "int_stock.rdra",
        "one_to_one_shared.rdra",
    ] {
        let run = system(&sample(name)).run(caps);
        let ts = &run.system;
        let names = TlaNames::new(ts);
        for s in &run.states {
            let canon = names.canon(ts, &s);
            assert_eq!(names.decode(ts, &canon).as_deref(), Some(&*s), "{name}");
        }
        let canon = names.canon(ts, &run.states.at(0));
        let key = canon
            .keys()
            .find(|k| k.contains("_exists"))
            .unwrap()
            .clone();
        let mut bogus = canon.clone();
        bogus.insert(key, "\"bogus\"".to_string());
        assert_eq!(names.decode(ts, &bogus), None, "{name}");
        let mut extra = canon.clone();
        extra.insert("Ghost[1]".to_string(), "1".to_string());
        assert_eq!(names.decode(ts, &extra), None, "{name}");
        let mut missing = canon;
        missing.pop_first();
        assert_eq!(names.decode(ts, &missing), None, "{name}");
    }
}

/// A one-entity `invariant` ranging over related rows takes its scope from their columns, so it
/// prints the same spec as the form that names both entities.
#[test]
fn tla_one_entity_quantified_invariant_matches_the_two_entity_form() {
    let src = sample("quantifier_none.rdra");
    let line = src
        .lines()
        .find(|l| l.contains(".none("))
        .expect("the quantifier rule");
    let related = line.split(").none(").nth(1).expect("the related condition");
    let spec = |rule: String| {
        let model = src.replace(line, &rule);
        print(&system(&model), PrintMode::Check, "RdraSpec").tla
    };
    let one = spec(format!(
        "invariant(Cert).when(status == revoked).none({related}"
    ));
    let two = spec(format!(
        "invariant(Cert, Assign).when(Cert.status == revoked).none({related}"
    ));
    assert!(one.contains("Quantifier_Cert_0"), "{one}");
    assert_eq!(one, two);
}

const CHOICE: &str = r#"
entity Doc "Doc" {
  id: Int @pk
  status: Enum(searched, file, secret, drop) @default(searched)
}
usecase Submit "Submit"
usecase Decide "Decide"
creates(Submit, Doc)
transitions(Decide, Doc.status, searched -> file)
transitions(Decide, Doc.status, searched -> secret)
transitions(Decide, Doc.status, file -> drop)
"#;

/// Arms of one use case from one state are a choice: the post-value ranges over the set of
/// their targets, and the guard names each source state once. Without a choice the action
/// keeps the deterministic `CASE`.
#[test]
fn arms_from_one_state_are_a_choice_over_their_targets() {
    let tla = print(&system(CHOICE), PrintMode::Check, "M").tla;
    let decide = tla
        .split("Decide(p0) ==\n")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .expect("the Decide operator");
    assert_eq!(decide.matches("= \"searched\"").count(), 2, "{decide}");
    assert!(
        decide.contains(
            "  /\\ \\E v0 \\in (CASE Doc_status[p0] = \"searched\" -> {\"file\", \"secret\"} [] Doc_status[p0] = \"file\" -> {\"drop\"} [] OTHER -> {Doc_status[p0]}) : Doc_status' = [Doc_status EXCEPT ![p0] = v0]"
        ),
        "{decide}"
    );
    let single = print(&system(&sample("order.rdra")), PrintMode::Check, "M").tla;
    assert!(!single.contains("\\E v"), "{single}");
}

#[test]
fn a_set_membership_is_in_and_notin() {
    let src = r#"
entity Order "O" {
  id: Int @pk
  status: Enum(pending, paid, cancelled) @default(pending)
  qty: Int @default(0)
}
usecase Place "P"
usecase Cancel "C"
usecase Bump "B"
creates(Place, Order)
transitions(Cancel, Order.status, pending -> cancelled)
sets(Bump, Order.qty == 2)
condition Unpaid "U"
holds(Unpaid, Order.status not in (paid))
applies_to(Unpaid, Cancel)
forbidden(Order, status in (paid, cancelled), qty in (1, 2))
"#;
    let tla = print(&system(src), PrintMode::Check, "M").tla;
    assert!(tla.contains(r#"Order_status[p0] \notin {"paid"}"#), "{tla}");
    assert!(
        tla.contains(r#"Order_status[b0] \in {"paid", "cancelled"}"#),
        "{tla}"
    );
    assert!(tla.contains(r#"Order_qty[b0] \in {1, 2}"#), "{tla}");
}

pub(super) const FAIR: &str = r#"
entity App "App" { id: Int @pk  status: Enum(granted, registered) @default(granted) }
entity Patent "Patent" { id: Int @pk }
usecase File "File"
usecase Register "Register"
creates(File, App)
transitions(Register, App.status, granted -> registered)
creates(Register, Patent)
relate(Patent, App, 1:1)
property Ends leads_to(App.status == granted, App.status == registered).fair(Register)
property Plain leads_to(App.status == granted, App.status == registered)
"#;

/// `.fair(UC)` is weak fairness per instance the use case acts on: `\A` over the slots it
/// reads, `\E` over the slot it creates, so the lowest absent slot moving on does not reset an
/// instance's claim. The property assumes it; Spec, the cfg, and a property without `.fair`
/// stay as they are.
#[test]
fn a_fair_property_assumes_weak_fairness_per_instance() {
    let bundle = print(&system(FAIR), PrintMode::Check, "M");
    let tla = &bundle.tla;
    assert!(
        tla.contains(
            "Fair_Ends ==\n  /\\ \\A p0 \\in App_Ids : WF_vars(\\E p1 \\in Patent_Ids : Register(p0, p1))\n\
             Ends == Fair_Ends => (\\A b0 \\in App_Ids : "
        ),
        "{tla}"
    );
    assert!(tla.contains("\nPlain == \\A b0 \\in App_Ids : "), "{tla}");
    assert!(tla.contains("Spec == Init /\\ [][Next]_vars /\\ WF_vars(Next)\n"));
    assert!(bundle.cfg.contains("SPECIFICATION Spec\n"));
    assert!(bundle.cfg.contains("PROPERTY Ends\nPROPERTY Plain\n"));
}

const ORDER_AND_STABILITY: &str = r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, cancelled, shipped) @default(draft)
  amount: Int @default(0)
  paid: Bool @default(false)
}
entity Payment "Payment" { id: Int @pk  status: Enum(pending, captured) @default(pending) }
relate(Payment, Order, N:1)
usecase Cancel "Cancel"
usecase Pay "Pay"
usecase Amend "Amend"
transitions(Cancel, Order.status, draft -> cancelled)
sets(Amend, Order.amount == 2)
sets(Pay, Order.paid == true)
transitions(Pay, Payment.status, pending -> captured)
property Kept stable(Order.status == cancelled)
property Fixed unchanged(Order.amount, Order.paid).when(Order.status != draft)
property Paid precedes(Order.paid == true, Order.status == shipped)
property Captured precedes(Payment.status == captured, Order.status == shipped).along(Payment, Order)
"#;

/// `stable` and `unchanged` are action properties quantified inside `[]`, so TLC checks them
/// on every step; `precedes` reads a latch `<P>_seen` per binding that `Init` and every action
/// set (#166).
#[test]
fn the_order_and_stability_forms_print_as_steps_and_a_latch() {
    let ts = system(ORDER_AND_STABILITY);
    let tla = print(&ts, PrintMode::Check, "M").tla;
    let present = |e: &str, b: &str, primed: &str| format!("{e}_exists{primed}[{b}] = \"present\"");
    let expected = [
        format!(
            "Kept == [][\\A b0 \\in Order_Ids : (({}) /\\ (Order_status[b0] = \"cancelled\")) => (({}) => (Order_status'[b0] = \"cancelled\"))]_vars\n",
            present("Order", "b0", ""),
            present("Order", "b0", "'")
        ),
        format!(
            "Fixed == [][\\A b0 \\in Order_Ids : (({}) /\\ (~(Order_status[b0] = \"draft\"))) => (({}) => (Order_amount'[b0] = Order_amount[b0] /\\ Order_paid'[b0] = Order_paid[b0]))]_vars\n",
            present("Order", "b0", ""),
            present("Order", "b0", "'")
        ),
        format!(
            "Paid == [](\\A b0 \\in Order_Ids : (({}) /\\ (Order_status[b0] = \"shipped\")) => Paid_seen[b0])\n",
            present("Order", "b0", "")
        ),
        format!(
            "  /\\ Paid_seen = [b0 \\in Order_Ids |-> ({}) /\\ (Order_paid[b0] = TRUE)]\n",
            present("Order", "b0", "")
        ),
        format!(
            "Paid_latch == Paid_seen' = [b0 \\in Order_Ids |-> Paid_seen[b0] \\/ (({}) /\\ (Order_paid'[b0] = TRUE))]\n",
            present("Order", "b0", "'")
        ),
        "  /\\ Paid_seen \\in [Order_Ids -> BOOLEAN]\n".to_string(),
        "  /\\ Captured_seen \\in [Payment_Ids \\X Order_Ids -> BOOLEAN]\n".to_string(),
        format!(
            "Captured == [](\\A b0 \\in Payment_Ids, b1 \\in Order_Ids : (({} /\\ {} /\\ Payment_owner_Order[b0] = b1) /\\ (Order_status[b1] = \"shipped\")) => Captured_seen[b0, b1])\n",
            present("Payment", "b0", ""),
            present("Order", "b1", "")
        ),
        "vars == <<Order_vars, Payment_vars, Paid_seen, Captured_seen>>\n".to_string(),
        "  /\\ Paid_latch\n  /\\ Captured_latch\n".to_string(),
    ];
    for line in expected {
        assert!(tla.contains(&line), "{line}\n{tla}");
    }
}

/// A latch is a var only where the cfg checks its property: a safety cone and another
/// property's run keep the explorer's state graph.
#[test]
fn a_latch_is_declared_only_where_its_property_is_checked() {
    let ts = system(ORDER_AND_STABILITY);
    for mode in [
        PrintMode::Safety,
        PrintMode::Explore,
        PrintMode::ConeProperty(0),
    ] {
        let tla = print(&ts, mode, "M").tla;
        assert!(!tla.contains("_seen"), "{mode:?}\n{tla}");
        assert!(!tla.contains("_latch"), "{mode:?}\n{tla}");
    }
    let tla = print(&ts, PrintMode::ConeProperty(2), "M").tla;
    assert!(tla.contains("Paid_seen"), "{tla}");
    assert!(!tla.contains("Captured_seen"), "{tla}");
}

const ALONG: &str = r#"
entity Order "Order" { id: Int @pk  status: Enum(draft, paid) @default(draft) }
entity Payment "Payment" { id: Int @pk  status: Enum(pending, captured) @default(pending) }
relate(Payment, Order, N:1)
usecase Pay "Pay"
transitions(Pay, Order.status, draft -> paid)
transitions(Pay, Payment.status, pending -> captured)
property Paid always(not (Payment.status == captured) or (Order.status == paid)).along(Payment, Order)
property Eventually eventually(Payment.status == captured).along(Order, Payment)
property Leads leads_to(Payment.status == captured, Order.status == paid).along(Payment, Order)
property AnyPair always(not (Payment.status == captured) or (Order.status == paid))
"#;

/// `.along` joins the owner link to the trigger of each form, so the formula speaks only of
/// linked rows; a property without it quantifies every pair (#165).
#[test]
fn a_property_along_joins_the_link_to_its_trigger() {
    let tla = print(&system(ALONG), PrintMode::Check, "M").tla;
    let present =
        |a: &str, b: &str| format!("{a}_exists[b0] = \"present\" /\\ {b}_exists[b1] = \"present\"");
    let expected = [
        format!(
            "Paid == \\A b0 \\in Payment_Ids, b1 \\in Order_Ids : [](({} /\\ Payment_owner_Order[b0] = b1) => ((~(Payment_status[b0] = \"captured\")) \\/ (Order_status[b1] = \"paid\")))\n",
            present("Payment", "Order")
        ),
        format!(
            "Eventually == \\A b0 \\in Payment_Ids, b1 \\in Order_Ids : [](({} /\\ Payment_owner_Order[b0] = b1) => <>(Payment_status[b0] = \"captured\"))\n",
            present("Payment", "Order")
        ),
        format!(
            "Leads == \\A b0 \\in Payment_Ids, b1 \\in Order_Ids : (({} /\\ Payment_owner_Order[b0] = b1) /\\ (Payment_status[b0] = \"captured\")) ~> (Order_status[b1] = \"paid\")\n",
            present("Payment", "Order")
        ),
        format!(
            "AnyPair == \\A b0 \\in Payment_Ids, b1 \\in Order_Ids : [](({}) => ((~(Payment_status[b0] = \"captured\")) \\/ (Order_status[b1] = \"paid\")))\n",
            present("Payment", "Order")
        ),
    ];
    for line in expected {
        assert!(tla.contains(&line), "{line}\n{tla}");
    }
}

/// `.present()` conjoins the presence of every bound row with the goal, and only with the
/// goal: the link stays in the trigger.
#[test]
fn present_conjoins_every_bound_rows_presence_with_the_goal() {
    let src = format!(
        "{ALONG}property LeadsPresent leads_to(Payment.status == captured, Order.status == paid).along(Payment, Order).present()\n\
         property EventuallyPresent eventually(Payment.status == captured).present()\n"
    );
    let tla = print(&system(&src), PrintMode::Check, "M").tla;
    let goal = "(Payment_exists[b0] = \"present\") /\\ (Order_exists[b1] = \"present\") /\\ (Order_status[b1] = \"paid\")";
    let expected = [
        format!(
            "LeadsPresent == \\A b0 \\in Payment_Ids, b1 \\in Order_Ids : ((Payment_exists[b0] = \"present\" /\\ Order_exists[b1] = \"present\" /\\ Payment_owner_Order[b0] = b1) /\\ (Payment_status[b0] = \"captured\")) ~> ({goal})\n"
        ),
        "EventuallyPresent == \\A b0 \\in Payment_Ids : []((Payment_exists[b0] = \"present\") => <>((Payment_exists[b0] = \"present\") /\\ (Payment_status[b0] = \"captured\")))\n".to_string(),
    ];
    for line in expected {
        assert!(tla.contains(&line), "{line}\n{tla}");
    }
}

/// A use case split into transaction groups is fair on each of its actions, the later ones
/// per run: the second step binds the application the first step moved (an `Earlier` param,
/// selected by its run mark), so a started run is fair to finish.
#[test]
fn a_fair_split_use_case_is_fair_on_each_action() {
    let split = FAIR.replace("relate(Patent, App, 1:1)\n", "");
    let tla = print(&system(&split), PrintMode::Check, "M").tla;
    assert!(
        tla.contains(
            "Fair_Ends ==\n  /\\ \\A p0 \\in App_Ids : WF_vars(Register_1(p0))\n  /\\ \\A p1 \\in App_Ids : WF_vars(\\E p0 \\in Patent_Ids : Register_2(p0, p1))\n"
        ),
        "{tla}"
    );
    assert!(
        tla.contains("App_run_Register \\in [App_Ids -> {\"none\", \"1\"}]"),
        "{tla}"
    );
    assert!(
        tla.contains("Register_1(p0) ==\n  /\\ App_exists[p0] = \"present\"\n  /\\ App_status[p0] = \"granted\"\n  /\\ App_run_Register[p0] = \"none\"\n"),
        "{tla}"
    );
    assert!(
        tla.contains("Register_2(p0, p1) ==\n  /\\ FirstAbsent(Patent_exists, p0)\n  /\\ App_run_Register[p1] = \"1\"\n"),
        "{tla}"
    );
}

/// `transitions(UC, E.col, (a, b) -> z)` exports the same module as one line per source
/// (#89), guard included, so TLC reads the two spellings as one model.
#[test]
fn a_transition_source_list_exports_as_its_expanded_lines() {
    const ORDER: &str = r#"
usecase Place "Place"
usecase Hold "Hold"
usecase Cancel "Cancel"
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, held, paid, cancelled) @default(pending)
  flagged: Bool @default(false)
}
creates(Place, Order)
transitions(Hold, Order.status, pending -> held)
sets(Hold, Order.flagged == true)
condition Flagged "flagged"
holds(Flagged, Order.flagged == true)
"#;
    let listed = format!(
        "{ORDER}\ntransitions(Cancel, Order.status, (pending, held) -> cancelled).when(Flagged)"
    );
    let expanded = format!(
        "{ORDER}\ntransitions(Cancel, Order.status, pending -> cancelled).when(Flagged)\ntransitions(Cancel, Order.status, held -> cancelled).when(Flagged)"
    );
    let listed = print(&system(&listed), PrintMode::Check, "M");
    let expanded = print(&system(&expanded), PrintMode::Check, "M");
    assert!(listed.tla.contains("Cancel(p0) =="), "{}", listed.tla);
    assert_eq!(listed.tla, expanded.tla);
    assert_eq!(listed.cfg, expanded.cfg);
}

/// `.when(Cond)` on a rule exports the module the rule with the body's comparisons written in
/// place exports (#89), for an entity-local invariant and `forbidden`, a cross-entity
/// invariant, and a quantifier.
#[test]
fn a_rule_when_condition_exports_as_its_inline_form() {
    const COUPON: &str = r#"
entity Coupon "Coupon" { id: Int @pk  status: Enum(active, expired) @default(active)  expires_at: Date }
entity Handler "Handler" { id: Int @pk  busy: Bool @default(false) }
relate(Coupon, Handler, N:1)
usecase Issue "Issue"
usecase Expire "Expire"
usecase Free "Free"
creates(Issue, Coupon)
sets(Issue, Coupon.expires_at == 2)
transitions(Expire, Coupon.status, active -> expired)
sets(Free, Handler.busy == false)
condition PastDeadline "past the deadline"
holds(PastDeadline, Coupon.expires_at < now)
condition Busy "busy"
holds(Busy, Handler.busy == true)
"#;
    let with_conditions = format!(
        r#"{COUPON}
invariant(Coupon).when(PastDeadline).then(status == expired)
forbidden(Coupon, status == active).when(PastDeadline)
invariant(Coupon, Handler).along(Coupon, Handler).when(Busy).then(Coupon.status == expired)
invariant(Coupon).when(PastDeadline).none(Handler.busy == true)
"#
    );
    let inline = format!(
        r#"{COUPON}
invariant(Coupon).when(expires_at < now).then(status == expired)
forbidden(Coupon, status == active, expires_at < now)
invariant(Coupon, Handler).along(Coupon, Handler).when(Handler.busy == true).then(Coupon.status == expired)
invariant(Coupon).when(expires_at < now).none(Handler.busy == true)
"#
    );
    let with_conditions = print(&system(&with_conditions), PrintMode::Check, "M");
    let inline = print(&system(&inline), PrintMode::Check, "M");
    for name in [
        "Inv_Coupon_0",
        "Forbidden_Coupon_0",
        "MultiInv_Coupon_0",
        "Quantifier_Coupon_0",
    ] {
        assert!(
            with_conditions.cfg.contains(name),
            "{name}: {}",
            with_conditions.cfg
        );
    }
    assert_eq!(with_conditions.tla, inline.tla);
    assert_eq!(with_conditions.cfg, inline.cfg);
}

/// A gate with an unobserved latch and a key behind it; a job starts only at an open gate.
/// The job's cone reduces the gate and the key (#74).
pub(super) const GATE: &str = r#"
entity Key "鍵" { id: Int @pk  status: Enum(locked, unlocked) @default(locked) }
entity Gate "門" { id: Int @pk  status: Enum(shut, half, open) @default(shut)  latch: Bool @default(false) }
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
relate(Gate, Key, N:1)
relate(Job, Gate, N:1)
usecase Unlock "解錠"
usecase Crack "少し開ける"
usecase Unlatch "掛け金を外す"
usecase Swing "開く"
usecase Submit "投入"
usecase Start "開始"
transitions(Unlock, Key.status, locked -> unlocked)
transitions(Crack, Gate.status, shut -> half)
sets(Unlatch, Gate.latch == true)
transitions(Swing, Gate.status, half -> open)
condition Unlatched "掛け金が外れている"
holds(Unlatched, Gate.latch == true)
applies_to(Unlatched, Swing)
condition KeyOpen "鍵が開いている"
holds(KeyOpen, Key.status == unlocked)
applies_to(KeyOpen, Swing)
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
condition GateOpen "門が開いている"
holds(GateOpen, Gate.status == open)
applies_to(GateOpen, Start)
"#;

/// A reduced cone prints its sub-lifecycle as one variable over its classes: a table of the
/// representative's value per observed var, which the var's name reads, and a successor
/// table per class move, which steps the class and leaves the target side unchanged.
/// The Job view's cone of `src`, reduced.
pub(super) fn reduced_job_cone(src: &str) -> TransitionSystem {
    let ts = system(src);
    let job = ts
        .targets()
        .into_iter()
        .find(|t| matches!(t, Target::Entity(e) if ts.entity(*e).id == "Job"))
        .expect("the Job view");
    let cone = ts.target_cone(job);
    ts.reduced_cone(&cone, [ts.target_seed(job)], Caps::VERIFY)
}

#[test]
fn a_reduced_cone_prints_its_sub_lifecycle_as_classes() {
    let reduced = reduced_job_cone(GATE);
    let r = reduced
        .reduction()
        .expect("the job's cone reduces the gate");
    assert!(r.classes() > 1);
    let bundle = print(&reduced, PrintMode::Safety, "Cone");
    let tla = &bundle.tla;
    assert!(tla.contains("EXTENDS Integers\n"), "{tla}");
    assert!(
        tla.contains(&format!("S_class \\in 1..{}", r.classes())),
        "{tla}"
    );
    assert!(tla.contains("\nRep_Gate_status == <<"), "{tla}");
    assert!(
        tla.contains("\nGate_status == Rep_Gate_status[S_class]"),
        "{tla}"
    );
    // Each table is one tuple with a cell per class: TLC's evaluation depth stays flat however
    // many classes there are, where a chain of `@@` nests once per entry (and overflowed).
    let swing = tla
        .lines()
        .find_map(|l| l.strip_prefix("Succ_Swing == "))
        .expect("the Swing table");
    assert!(
        swing.starts_with("<<{") && swing.ends_with("}>>") && !swing.contains("@@"),
        "{swing}"
    );
    assert_eq!(swing.matches('{').count(), r.classes(), "{swing}");
    assert!(tla.contains("S_class' \\in Succ_Swing[S_class]"), "{tla}");
    assert!(
        !tla.contains("Gate_latch") && !tla.contains("Key_status"),
        "unobserved sub-lifecycle vars are not state vars: {tla}"
    );
    insta::assert_snapshot!(tla);
}

/// A use case named like a reduction table keeps its name, and the table takes the next free
/// one; SANY rejected the module that defined both.
#[test]
fn a_reduction_table_a_use_case_spells_takes_the_next_free_name() {
    let src = GATE
        .replace("Submit", "Succ_Swing")
        .replace("Start", "Rep_Gate_status");
    let tla = print(&reduced_job_cone(&src), PrintMode::Safety, "Cone").tla;
    for line in [
        "\nRep_Gate_status_2 == <<",
        "\nGate_status == Rep_Gate_status_2[S_class]\n",
        "\nSucc_Swing_2 == <<",
        "\nRep_Gate_status(p0) ==\n",
        "\nSucc_Swing(p0, p1) ==\n",
        "S_class' \\in Succ_Swing_2[S_class]",
    ] {
        assert!(tla.contains(line), "{line:?} missing\n{tla}");
    }
}

/// A temporal property keeps its declared name beside a use case of that name, which the
/// export does not promise to keep (docs/compatibility.md).
#[test]
fn a_property_keeps_its_name_beside_a_use_case_of_that_name() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
property Start "作業は待つ"
  always(Job.status == waiting)
"#;
    let bundle = print(&system(src), PrintMode::Check, "M");
    assert_eq!(bundle.names.property(0), "Start");
    assert!(bundle.tla.contains("\nStart_2(p0) ==\n"), "{}", bundle.tla);
    assert!(bundle.cfg.contains("PROPERTY Start\n"), "{}", bundle.cfg);
}

/// Columns named like the run mark, existence, and owner vars (`run_Go`, `exists`,
/// `owner_Gate`) give two vars one spelling; the later var takes the next free name, and a
/// state TLC prints decodes to the state it is.
#[test]
fn a_column_named_like_a_generated_var_decodes_apart() {
    let src = r#"
entity Gate "門" { id: Int @pk }
entity Note "記録" { id: Int @pk }
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting)  run_Go: Bool @default(false)  exists: Bool @default(false)  owner_Gate: Bool @default(false) }
relate(Job, Gate, N:1)
usecase Go "開始"
usecase BuildGate "設置"
usecase Submit "投入"
usecase Mark "印"
api JobApi "作業 API"
api NoteApi "記録 API"
creates(BuildGate, Gate)
creates(Submit, Job)
invokes(Go, JobApi)
updates(JobApi, Job)
transitions(Go, Job.status, waiting -> running)
invokes(Go, NoteApi)
creates(NoteApi, Note)
sets(Mark, Job.run_Go == true)
sets(Mark, Job.exists == true)
sets(Mark, Job.owner_Gate == true)
"#;
    let run = system(src).run(Caps::new(usize::MAX, 100_000));
    let ts = &run.system;
    let names = TlaNames::new(ts);
    let mut vars: Vec<&str> = names.vars().iter().map(String::as_str).collect();
    vars.sort_unstable();
    for pair in [
        ["Job_exists", "Job_exists_2"],
        ["Job_owner_Gate", "Job_owner_Gate_2"],
        ["Job_run_Go", "Job_run_Go_2"],
    ] {
        assert!(pair.iter().all(|v| vars.contains(v)), "{vars:?}");
    }
    let mut unique = vars.clone();
    unique.dedup();
    assert_eq!(unique, vars);
    for s in &run.states {
        assert_eq!(names.decode(ts, &names.canon(ts, &s)).as_deref(), Some(&*s));
    }
}

/// A property and a rule keep the names `check` prints beside a var or an action of that
/// spelling, which the export does not promise to keep (docs/compatibility.md): the var or
/// action takes the next free name, and a state TLC prints still decodes to the state it is.
#[test]
fn a_property_or_rule_keeps_its_name_beside_a_var_or_action() {
    let property_like_a_var = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running, done) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
property Job_status "never running"
  always(Job.status != running)
"#;
    let rule_like_a_var_and_an_action = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
entity Forbidden "x" { id: Int @pk  Job_0: Enum(a, b) @default(a) }
usecase Submit "投入"
usecase Forbidden_Job_0 "開始"
usecase Flip "flip"
creates(Submit, Job)
creates(Submit, Forbidden)
transitions(Forbidden_Job_0, Job.status, waiting -> running)
transitions(Flip, Forbidden.Job_0, a -> b)
forbidden(Job, status == running)
"#;
    let bundle = print(&system(property_like_a_var), PrintMode::Check, "M");
    assert_eq!(bundle.names.property(0), "Job_status");
    assert!(bundle.names.vars().iter().any(|v| v == "Job_status_2"));
    assert!(
        bundle.cfg.contains("PROPERTY Job_status\n"),
        "{}",
        bundle.cfg
    );

    let ts = system(rule_like_a_var_and_an_action);
    let bundle = print(&ts, PrintMode::Safety, "M");
    assert_eq!(ts.invariants()[0].name, "Forbidden_Job_0");
    assert_eq!(bundle.names.invariant(0), "Forbidden_Job_0");
    assert!(
        bundle.cfg.contains("INVARIANT Forbidden_Job_0\n"),
        "{}",
        bundle.cfg
    );
    let names = &bundle.names;
    let mut taken: Vec<&str> = names
        .vars()
        .iter()
        .map(String::as_str)
        .chain(ts.action_ids().map(|a| names.action(a)))
        .collect();
    taken.sort_unstable();
    assert_eq!(
        taken
            .iter()
            .filter(|n| n.starts_with("Forbidden_Job_0"))
            .collect::<Vec<_>>(),
        [&"Forbidden_Job_0_2", &"Forbidden_Job_0_3"]
    );
    let run = ts.run(Caps::new(usize::MAX, 100_000));
    let names = TlaNames::new(&run.system);
    for s in &run.states {
        assert_eq!(
            names
                .decode(&run.system, &names.canon(&run.system, &s))
                .as_deref(),
            Some(&*s)
        );
    }
}

/// A renamed item's suffix skips a name another item asks for: beside a property `Start`,
/// the use case `Start` becomes `Start_3`, and a use case `Start_2` keeps its name.
#[test]
fn a_renamed_action_skips_another_actions_name() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running, done) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
usecase Start_2 "完了"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
transitions(Start_2, Job.status, running -> done)
property Start "作業は待つ"
  always(Job.status == waiting)
"#;
    let ts = system(src);
    let names = TlaNames::new(&ts);
    let actions: Vec<(&str, &str)> = ts
        .action_ids()
        .map(|a| (ts.actions()[a.index()].name.as_str(), names.action(a)))
        .collect();
    assert!(actions.contains(&("Start", "Start_3")), "{actions:?}");
    assert!(actions.contains(&("Start_2", "Start_2")), "{actions:?}");
    assert_eq!(names.property(0), "Start");
}

/// The entity `id` of `ts`.
fn entity_named(ts: &TransitionSystem, id: &str) -> EntId {
    ts.entity_ids()
        .find(|e| ts.entity(*e).id == id)
        .expect("the entity")
}

/// A state-model module checks a witness per state and a deadlock per state with a way out,
/// each under the name `check` gives the finding; its two cfgs say how TLC reads them.
#[test]
fn state_model_snapshot() {
    let ts = system(&sample("unwitnessed_state.rdra"));
    let order = entity_named(&ts, "Order");
    let bundle = print_state_models(&ts, &[order], "StateModel_Order");
    assert!(bundle
        .tla
        .starts_with("---- MODULE StateModel_Order ----\n"));
    insta::assert_snapshot!(bundle.tla);
    insta::assert_snapshot!("state_model_cfg", bundle.cfg);
    insta::assert_snapshot!(
        "state_model_witnesses_cfg",
        bundle.witness_cfg.expect("a witness cfg")
    );
}

/// `refunded` is an end state: it has a witness check and no deadlock check.
#[test]
fn an_end_state_has_no_deadlock_check() {
    let ts = system(&sample("unwitnessed_state.rdra"));
    let order = entity_named(&ts, "Order");
    let names = print_state_models(&ts, &[order], "M").names;
    let checks: Vec<(&str, Option<&str>)> = names
        .states()
        .iter()
        .map(|s| (s.witness.as_str(), s.deadlock.as_deref()))
        .collect();
    assert_eq!(
        checks,
        [
            (
                "Witness_Order_status_pending",
                Some("Deadlock_Order_status_pending")
            ),
            (
                "Witness_Order_status_paid",
                Some("Deadlock_Order_status_paid")
            ),
            (
                "Witness_Order_status_shipped",
                Some("Deadlock_Order_status_shipped")
            ),
            ("Witness_Order_status_refunded", None),
        ]
    );
}

/// On a reduced cone the checks read the target side, which the reduction never folds. Start
/// reads the gate, which is in the sub-lifecycle, so the vars a Job deadlock watches hold
/// the class var: a class move is a move.
#[test]
fn a_reduced_state_model_reads_its_own_entity() {
    let reduced = reduced_job_cone(GATE);
    assert!(reduced.reduction().is_some());
    let job = entity_named(&reduced, "Job");
    let tla = print_state_models(&reduced, &[job], "M").tla;
    let watched = "<<Job_exists, Job_status, Job_owner_Gate, S_class>>";
    assert!(
        tla.contains(&format!(
            "\nDeadlock_Job_status_waiting == \\A b0 \\in Job_Ids : (Job_exists[b0] = \"present\" /\\ Job_status[b0] = \"waiting\") => ENABLED (Next /\\ {watched}' # {watched})\n"
        )),
        "{tla}"
    );
    assert!(tla.contains("\nWitness_Job_status_running == "), "{tla}");
}

/// A column that only its own use cases write is the deadlock's whole cone: a toggle of
/// another column is no move of it.
#[test]
fn a_deadlock_watches_its_column_cone_only() {
    let src = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  flag: Bool @default(false)
}
usecase Place "注文確定"
usecase Pay "支払い"
usecase Mark "印"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
updates(Mark, Order)
sets(Mark, Order.flag == true)
"#;
    let ts = system(src);
    let order = entity_named(&ts, "Order");
    let tla = print_state_models(&ts, &[order], "M").tla;
    assert!(
        tla.contains("\nVARIABLES Order_exists, Order_status, Order_flag\n"),
        "{tla}"
    );
    let watched = "<<Order_exists, Order_status>>";
    assert!(
        tla.contains(&format!("ENABLED (Next /\\ {watched}' # {watched})\n")),
        "{tla}"
    );
}

/// Post moves a Ledger only once Execute raised EvExecuted on its Order, so the deadlock of
/// `open` watches the event mark Post reads, the link it joins by, and Execute's own reads:
/// with an Order still to execute the ledger has a way on, and Execute's step is a move of
/// the cone (#261).
const TRIGGERED_POST: &str = r#"
entity Order "依頼" { id: Int @pk  status: Enum(requested, executed) @default(requested) }
entity Ledger "台帳" { id: Int @pk  state: Enum(open, posted) @default(open) }
relate(Ledger, Order, N:1)
usecase Request "依頼"
usecase OpenLedger "台帳作成"
usecase Execute "実行"
usecase Post "記帳"
event EvExecuted "実行済"
creates(Request, Order)
creates(OpenLedger, Ledger)
transitions(Execute, Order.status, requested -> executed)
raises(Execute, EvExecuted)
triggers(EvExecuted, Post)
transitions(Post, Ledger.state, open -> posted)
"#;

#[test]
fn a_deadlock_watches_the_event_mark_its_way_out_reads() {
    let ts = system(TRIGGERED_POST);
    let ledger = entity_named(&ts, "Ledger");
    let tla = print_state_models(&ts, &[ledger], "M").tla;
    let watched = "<<Ledger_exists, Ledger_state, Order_exists, Order_status, Ledger_owner_Order, Order_raised_EvExecuted>>";
    assert!(
        tla.contains(&format!(
            "\nDeadlock_Ledger_state_open == \\A b0 \\in Ledger_Ids : (Ledger_exists[b0] = \"present\" /\\ Ledger_state[b0] = \"open\") => ENABLED (Next /\\ {watched}' # {watched})\n"
        )),
        "{tla}"
    );
}

/// Execute itself waits on EvApproved, which Approve raises while writing only `approved`,
/// a column nothing in the cone reads. The deadlock follows the chain to Approve's mark,
/// and leaves `approved` out.
#[test]
fn a_deadlock_follows_a_chain_of_events_to_the_first_raiser() {
    let src = r#"
entity Order "依頼" {
  id: Int @pk
  status: Enum(requested, executed) @default(requested)
  approved: Bool @default(false)
}
entity Ledger "台帳" { id: Int @pk  state: Enum(open, posted) @default(open) }
relate(Ledger, Order, N:1)
usecase Request "依頼"
usecase OpenLedger "台帳作成"
usecase Approve "承認"
usecase Execute "実行"
usecase Post "記帳"
event EvApproved "承認済"
event EvExecuted "実行済"
creates(Request, Order)
creates(OpenLedger, Ledger)
updates(Approve, Order)
sets(Approve, Order.approved == true)
raises(Approve, EvApproved)
triggers(EvApproved, Execute)
transitions(Execute, Order.status, requested -> executed)
raises(Execute, EvExecuted)
triggers(EvExecuted, Post)
transitions(Post, Ledger.state, open -> posted)
"#;
    let ts = system(src);
    let ledger = entity_named(&ts, "Ledger");
    let tla = print_state_models(&ts, &[ledger], "M").tla;
    let watched = "<<Ledger_exists, Ledger_state, Order_exists, Order_status, Ledger_owner_Order, Order_raised_EvApproved, Order_raised_EvExecuted>>";
    assert!(
        tla.contains(&format!(
            "\nDeadlock_Ledger_state_open == \\A b0 \\in Ledger_Ids : (Ledger_exists[b0] = \"present\" /\\ Ledger_state[b0] = \"open\") => ENABLED (Next /\\ {watched}' # {watched})\n"
        )),
        "{tla}"
    );
}

/// A generated check yields to a model name of its spelling: a property named like a witness
/// keeps its name, and the check takes `_2`.
#[test]
fn a_state_model_check_yields_to_a_model_name() {
    let src = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending) }
usecase Place "注文確定"
usecase Pay "支払い"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
property Witness_Order_status_paid "paid stays reachable"
  always(Order.status != pending or Order.status == pending)
"#;
    let ts = system(src);
    let order = entity_named(&ts, "Order");
    let names = print_state_models(&ts, &[order], "M").names;
    assert_eq!(names.property(0), "Witness_Order_status_paid");
    let witnesses: Vec<&str> = names.states().iter().map(|s| s.witness.as_str()).collect();
    assert_eq!(
        witnesses,
        [
            "Witness_Order_status_pending",
            "Witness_Order_status_paid_2"
        ]
    );
}

const TWO_ENTITIES: &str = r#"
entity Shop "Shop" {
  id: Int @pk
  vars: Bool @default(false)
  open: Bool @default(true)
}
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid, held, done) @default(pending)
}
entity Tag "Tag" { id: Int @pk }
relate(Order, Shop, N:1)
usecase Place "Place"
usecase Pay "Pay"
usecase Close "Close"
usecase Route "Route"
creates(Place, Order)
transitions(Pay, Order.status, (pending, held) -> paid)
transitions(Route, Order.status, pending -> held)
transitions(Route, Order.status, paid -> done)
updates(Close, Shop)
sets(Close, Shop.open == false)
"#;

/// An entity with two or more vars has a tuple of them, which `vars` and each action's
/// `UNCHANGED` name; a one-var entity is listed by its var, and a column `vars` keeps the
/// name the tuple would take.
#[test]
fn an_action_names_an_untouched_entity_by_its_tuple() {
    let tla = print(&system(TWO_ENTITIES), PrintMode::Check, "M").tla;
    for line in [
        "VARIABLES\n  Order_exists, Order_status, Order_owner_Shop,\n  Shop_exists, Shop_vars, Shop_open,\n  Tag_exists\n",
        "Shop_vars_2 == <<Shop_exists, Shop_vars, Shop_open>>\n",
        "Order_vars == <<Order_exists, Order_status, Order_owner_Shop>>\n",
        "vars == <<Order_vars, Shop_vars_2, Tag_exists>>\n",
        "  /\\ Shop_open' = [Shop_open EXCEPT ![p0] = FALSE]\n  /\\ UNCHANGED <<Order_vars, Shop_exists, Shop_vars, Tag_exists>>\n",
    ] {
        assert!(tla.contains(line), "missing {line}\n{tla}");
    }
}

/// Arms that all move to one state write it, since the guard holds the column at a source;
/// arms with a target per source keep the `CASE`. A comment names each param's entity.
#[test]
fn arms_to_one_state_write_it_and_params_are_named() {
    let tla = print(&system(TWO_ENTITIES), PrintMode::Check, "M").tla;
    for line in [
        "\\* p0: Order\nPay(p0) ==\n",
        "  /\\ (Order_status[p0] = \"pending\") \\/ (Order_status[p0] = \"held\")\n  /\\ Order_status' = [Order_status EXCEPT ![p0] = \"paid\"]\n",
        "  /\\ Order_status' = [Order_status EXCEPT ![p0] = CASE Order_status[p0] = \"pending\" -> \"held\" [] Order_status[p0] = \"paid\" -> \"done\" [] OTHER -> Order_status[p0]]\n",
        "\\* p0: Order (new), p1: Shop (read)\nPlace(p0, p1) ==\n",
    ] {
        assert!(tla.contains(line), "missing {line}\n{tla}");
    }
}

/// A module a print-time check faults ends in `ASSUME FALSE`, so TLC stops before it checks
/// anything, and its comments name each fault.
#[test]
fn a_faulted_module_assumes_false() {
    let tla = print(&system(TWO_ENTITIES), PrintMode::Check, "M").tla;
    let faults = ["Rep: one".to_string(), "Succ: two".to_string()];
    let out = poisoned(tla.clone(), &faults);
    assert_eq!(
        out.strip_suffix("ASSUME FALSE\n====\n")
            .map(|s| s.starts_with(tla.trim_end_matches("====\n"))),
        Some(true),
        "{out}"
    );
    assert!(out.contains("\\*   Rep: one\n\\*   Succ: two\n"), "{out}");
    assert_eq!(out.matches("====").count(), 1);
}
