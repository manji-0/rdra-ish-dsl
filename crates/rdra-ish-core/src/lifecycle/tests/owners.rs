//! Relate bindings: mandatory owners need a present parent, optional owners may stay unlinked.

use super::*;
use crate::lifecycle::{Action, At, CmpOp, Effect, GuardWhy, ParamRole, Pred, Rhs, Term, Value};

/// clinic-ops' Charge/Claim shape: the claim's creator updates the charge it bills.
fn billing(relate: &str) -> String {
    format!(
        r#"
entity Claim "請求" {{ id: Int @pk  status: Enum(draft, sent) }}
entity Charge "料金" {{ id: Int @pk  status: Enum(posted, billed) }}
usecase CreateCharge "計上"
usecase GenerateClaim "請求作成"
usecase SendClaim "送付"
{relate}
creates(CreateCharge, Charge)
creates(GenerateClaim, Claim)
updates(GenerateClaim, Charge)
transitions(GenerateClaim, Charge.status, posted -> billed)
transitions(SendClaim, Claim.status, draft -> sent)
"#
    )
}

#[test]
fn mandatory_owner_needs_a_present_parent_so_the_cycle_creates_nothing() {
    let model = model_from(&billing("relate(Charge, Claim, N:1)"));
    let built = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL);
    let create = built
        .ts
        .actions()
        .iter()
        .find(|a| a.name == "CreateCharge")
        .unwrap();
    assert!(create.params.iter().any(|p| !p.role.is_written()));
    let d = derive(&model);
    assert!(d.entity("Charge").patterns.is_empty());
    assert!(d.entity("Claim").patterns.is_empty());
}

#[test]
fn optional_owner_starts_unlinked_and_the_claim_links_it() {
    let model = model_from(&billing("relate(Charge, Claim, N:1).optional()"));
    let built = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL);
    let create = built
        .ts
        .actions()
        .iter()
        .find(|a| a.name == "CreateCharge")
        .unwrap();
    assert_eq!(
        create.params.len(),
        1,
        "no implied parent for an optional relate"
    );
    let d = derive(&model);
    assert_eq!(d.rows("Charge"), vec!["status=posted", "status=billed"]);
    assert_eq!(d.rows("Claim"), vec!["status=draft", "status=sent"]);
    let charge = d.entity("Charge");
    let axes: Vec<&str> = charge.axes.iter().map(|a| a.column.as_str()).collect();
    assert_eq!(
        axes,
        vec!["status"],
        "the foreign key is the owner var, not an axis"
    );
}

#[test]
fn an_unlinked_optional_owner_is_not_linked_for_along() {
    let src = format!(
        "{}\ninvariant(Charge, Claim).along(Charge, Claim).when(Claim.status == sent).then(Charge.status == billed)\nforbidden(Charge, Claim, Charge.status == posted, Claim.status == sent).along(Charge, Claim)",
        billing("relate(Charge, Claim, N:1).optional()")
    );
    // Two slots: the second charge is created after the claim and stays unlinked.
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert!(
        !d.has("Charge", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "a posted charge is never linked to a claim: {:?}",
        d.entity("Charge").diagnostics
    );
    let global = format!(
        "{}\nforbidden(Charge, Claim, Charge.status == posted, Claim.status == sent)",
        billing("relate(Charge, Claim, N:1).optional()")
    );
    let d = derive_scoped(&model_from(&global), Bounds::VERIFY, &Scope::ALL);
    assert!(
        d.has("Charge", |x| matches!(
            x,
            StateDiag::ConstraintViolated {
                text: crate::lifecycle::InvText::CrossForbidden { .. },
                ..
            }
        )),
        "without .along any pair counts: {:?}",
        d.entity("Charge").diagnostics
    );
}

/// A revoked certificate is never assigned, so no session reaches it through a terminal.
fn session_path(along: &str) -> String {
    format!(
        r#"
entity AccessSession "セッション" {{ id: Int @pk  status: Enum(open, closed) @default(open) }}
entity Terminal "端末" {{ id: Int @pk }}
entity TerminalCertAssignment "割当" {{ id: Int @pk  status: Enum(live) @default(live) }}
entity ClientCertificate "証明書" {{ id: Int @pk  status: Enum(active, revoked) @default(active) }}
usecase AddTerminal "端末登録"
usecase IssueCert "発行"
usecase AssignCert "割当"
usecase OpenSession "接続"
usecase Revoke "失効"
creates(AddTerminal, Terminal)
creates(IssueCert, ClientCertificate)
creates(AssignCert, TerminalCertAssignment)
creates(OpenSession, AccessSession)
relate(AccessSession, Terminal, N:1)
relate(TerminalCertAssignment, Terminal, N:1)
relate(TerminalCertAssignment, ClientCertificate, N:1)
transitions(Revoke, ClientCertificate.status, active -> revoked)
condition CertActive "有効な証明書だけ割り当てる"
holds(CertActive, ClientCertificate.status == active)
applies_to(CertActive, AssignCert)
condition Unassigned "割り当てのない証明書だけ失効できる"
holds(Unassigned, ClientCertificate.status == active).none(TerminalCertAssignment.status == live)
applies_to(Unassigned, Revoke)
forbidden(AccessSession, ClientCertificate, AccessSession.status == open, ClientCertificate.status == revoked){along}
"#
    )
}

fn cross_forbidden_violated(d: &Derived) -> bool {
    d.has("AccessSession", |x| {
        matches!(
            x,
            StateDiag::ConstraintViolated {
                text: crate::lifecycle::InvText::CrossForbidden { .. },
                ..
            }
        )
    })
}

#[test]
fn along_binds_the_path_entities_the_scope_leaves_out() {
    let along = ".along(AccessSession, Terminal, TerminalCertAssignment, ClientCertificate)";
    let d = derive(&model_from(&session_path(along)));
    assert!(
        !d.has("AccessSession", |x| matches!(
            x,
            StateDiag::UnbindableScope { .. }
        )),
        "{:?}",
        d.entity("AccessSession").diagnostics
    );
    assert!(
        !cross_forbidden_violated(&d),
        "no session reaches a revoked certificate: {:?}",
        d.entity("AccessSession").diagnostics
    );
    let global = derive(&model_from(&session_path("")));
    assert!(
        cross_forbidden_violated(&global),
        "without .along an unassigned revoked certificate counts: {:?}",
        global.entity("AccessSession").diagnostics
    );
}

#[test]
fn quantifier_ignores_unlinked_related_rows() {
    let src = r#"
entity Cert "証明書" { id: Int @pk  status: Enum(active, revoked) @default(active) }
entity Assign "割当" { id: Int @pk  status: Enum(active, ended) @default(active) }
usecase Issue "発行"
usecase Revoke "失効"
usecase Spare "予備"
creates(Issue, Cert)
creates(Spare, Assign)
transitions(Revoke, Cert.status, active -> revoked)
relate(Assign, Cert, N:1).optional()
invariant(Cert).when(status == revoked).none(Assign.status == active)
"#;
    let d = derive_src(src);
    assert!(
        !d.has("Cert", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "the spare assignment belongs to no cert: {:?}",
        d.entity("Cert").diagnostics
    );
}

#[test]
fn owner_var_names_carry_the_role_only_when_one_is_given() {
    let model = model_from(
        r#"
entity Address "Address" { id: Int @pk }
entity Order "Order" { id: Int @pk }
usecase Place "Place"
creates(Place, Order)
relate(Order, Address, N:1)
relate(Order, Address, N:1).role(bill_to).optional()
"#,
    );
    let ts = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts;
    let owners: Vec<String> = ts
        .var_ids()
        .map(|v| ts.var_name(v))
        .filter(|n| n.contains("._owner_"))
        .collect();
    assert_eq!(owners, ["Order._owner_Address", "Order._owner_bill_to"]);
}

#[test]
fn an_adopted_key_column_is_the_owner_not_a_state_column() {
    let src = |relate: &str| {
        format!(
            r#"
entity Order "Order" {{ id: Int @pk }}
entity Shipment "Shipment" {{ id: Int @pk  order_ref: Int @null }}
usecase Ship "Ship"
creates(Ship, Shipment)
{relate}
"#
        )
    };
    let names = |relate: &str| {
        let model = model_from(&src(relate));
        let ts = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts;
        ts.var_ids().map(|v| ts.var_name(v)).collect::<Vec<_>>()
    };
    let generated = names("relate(Shipment, Order, N:1).optional()");
    assert!(generated.iter().any(|n| n == "order_ref"), "{generated:?}");
    let adopted = names("relate(Shipment, Order, N:1).optional().key(order_ref)");
    assert!(!adopted.iter().any(|n| n == "order_ref"), "{adopted:?}");
    assert!(adopted.iter().any(|n| n == "Shipment._owner_Order"));
}

/// Profile is master data; Account is too unless `parent_birth` creates it.
fn master(relate: &str, parent_birth: &str) -> String {
    format!(
        r#"
entity Account "Account" {{ id: Int @pk }}
entity Profile "Profile" {{ id: Int @pk }}
usecase Open "Open"
{parent_birth}
{relate}
"#
    )
}

/// Profile's owner in each initial state at two slots, as parent slots (`None`: unlinked).
fn initial_owners(src: &str) -> (Vec<Vec<Option<u8>>>, Vec<Diag>) {
    let built = built_from(src, Bounds::VERIFY);
    let mut idle = built.ts;
    // Without actions the reachable states are the initial states.
    idle.actions.clear();
    let profile = idle
        .entity_ids()
        .find(|e| idle.entity(*e).id == "Profile")
        .unwrap();
    let owner = idle.entity(profile).owners[0];
    let domain = idle.var(owner).domain.clone();
    let run = idle.run(Caps::new(Caps::for_instances(1).patterns, 100));
    let mut out: Vec<Vec<Option<u8>>> = run
        .states
        .iter()
        .map(|s| {
            (0..2)
                .map(|slot| domain.slot(s.get(&run.system, owner, slot)))
                .collect()
        })
        .collect();
    out.sort();
    (out, built.diags)
}

#[test]
fn a_pre_existing_n_to_one_child_starts_under_any_parent() {
    let (starts, _) = initial_owners(&master("relate(Profile, Account, N:1)", ""));
    let s = |a, b| vec![Some(a), Some(b)];
    assert_eq!(starts, [s(0, 0), s(0, 1), s(1, 0), s(1, 1)]);
    let (starts, _) = initial_owners(&master("relate(Profile, Account, N:1).optional()", ""));
    assert_eq!(
        starts.len(),
        9,
        "unlinked or either slot, per child: {starts:?}"
    );
}

#[test]
fn a_pre_existing_one_to_one_child_starts_under_its_own_slot() {
    for relate in [
        "relate(Profile, Account, 1:1)",
        "relate(Profile, Account, 1:1).optional()",
    ] {
        let (starts, diags) = initial_owners(&master(relate, ""));
        assert_eq!(starts, [vec![Some(0), Some(1)]], "{relate}");
        assert!(
            !diags
                .iter()
                .any(|d| matches!(d.diag, StateDiag::PreExistingChildOfCreatedParent { .. })),
            "{relate}: {diags:?}"
        );
    }
}

#[test]
fn a_pre_existing_child_of_a_created_parent_is_warned() {
    let created = "creates(Open, Account)";
    let (_, diags) = initial_owners(&master("relate(Profile, Account, 1:1)", created));
    assert!(
        diags.iter().any(|d| matches!(
            &d.diag,
            StateDiag::PreExistingChildOfCreatedParent { parent, .. } if parent == "Account"
        )),
        "{diags:?}"
    );
    // An optional key has a legitimate start: unlinked until the parent exists.
    let (starts, diags) =
        initial_owners(&master("relate(Profile, Account, N:1).optional()", created));
    assert_eq!(starts, [vec![None, None]]);
    assert!(!diags
        .iter()
        .any(|d| matches!(d.diag, StateDiag::PreExistingChildOfCreatedParent { .. })));
}

fn unique_violated(d: &Derived, child: &str) -> bool {
    d.diags.iter().any(|x| {
        matches!(&x.diag, StateDiag::ConstraintViolated { name, text: crate::lifecycle::InvText::Unique { .. }, .. }
            if *name == format!("Unique_{child}_Order"))
    })
}

#[test]
fn two_children_of_one_parent_break_a_one_to_one_key_only_at_two_slots() {
    let model = sample_model("samples/formal-verification/one_to_one_shared.rdra");
    assert!(unique_violated(
        &derive_scoped(&model, Bounds::VERIFY, &Scope::ALL),
        "Shipment"
    ));
    assert!(
        !unique_violated(&derive(&model), "Shipment"),
        "vacuous at one slot"
    );
}

#[test]
fn unlinked_children_share_no_parent_and_identity_starts_hold() {
    let src = |relate: &str, births: &str| {
        format!(
            "entity Order \"Order\" {{ id: Int @pk }}\nentity Note \"Note\" {{ id: Int @pk }}\nusecase Write \"Write\"\n{births}\n{relate}\n"
        )
    };
    // Two notes are created and never linked.
    let unlinked = src(
        "relate(Note, Order, 1:1).optional()",
        "creates(Write, Note)",
    );
    let d = derive_scoped(&model_from(&unlinked), Bounds::VERIFY, &Scope::ALL);
    assert!(!unique_violated(&d, "Note"), "{:?}", d.diags);
    let master = src("relate(Note, Order, 1:1)", "");
    let d = derive_scoped(&model_from(&master), Bounds::VERIFY, &Scope::ALL);
    assert!(!unique_violated(&d, "Note"), "{:?}", d.diags);
}

fn min_card_violated(d: &Derived) -> bool {
    d.diags.iter().any(|x| {
        matches!(&x.diag, StateDiag::ConstraintViolated { name, text: crate::lifecycle::InvText::MinCard { .. }, .. }
            if name == "MinCard_OrderLine_Order")
    })
}

fn needs_create(d: &Derived) -> Vec<&str> {
    d.diags
        .iter()
        .filter_map(|x| match &x.diag {
            StateDiag::MinCardNeedsCreate { usecase, .. } => Some(usecase.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_parent_created_without_a_child_breaks_the_minimum_at_one_slot() {
    let model = sample_model("samples/formal-verification/min_card_unmet.rdra");
    for d in [
        derive(&model),
        derive_scoped(&model, Bounds::VERIFY, &Scope::ALL),
    ] {
        assert!(min_card_violated(&d), "{:?}", d.diags);
        assert_eq!(needs_create(&d), ["Place"]);
    }
    // `check` reads the views: Order has no state column, and its view still reports it.
    let order = derive(&model);
    assert!(order.entity("Order").diagnostics.iter().any(|x| matches!(
        x,
        StateDiag::ConstraintViolated {
            text: crate::lifecycle::InvText::MinCard { .. },
            ..
        }
    )));
}

#[test]
fn a_parent_created_with_its_first_child_meets_the_minimum_until_a_delete() {
    let path = "skills/rdra-ish-verify/samples/min_card_met.rdra";
    let model = sample_model(path);
    for d in [
        derive(&model),
        derive_scoped(&model, Bounds::VERIFY, &Scope::ALL),
    ] {
        assert!(!min_card_violated(&d), "{:?}", d.diags);
        assert!(needs_create(&d).is_empty(), "{:?}", d.diags);
    }
    let src = std::fs::read_to_string(repo_root().join(path)).unwrap();
    let deleting =
        format!("{src}usecase RemoveLine \"明細削除\"\ndeletes(RemoveLine, OrderLine)\n");
    assert!(min_card_violated(&derive_src(&deleting)));
}

#[test]
fn a_pre_existing_parent_of_a_created_child_is_warned_and_fails_at_the_start() {
    let src = "entity Order \"O\" { id: Int @pk }\nentity OrderLine \"L\" { id: Int @pk }\nusecase AddLine \"A\"\ncreates(AddLine, OrderLine)\nrelate(OrderLine, Order, 1..*:1)\n";
    let d = derive_src(src);
    assert!(min_card_violated(&d), "{:?}", d.diags);
    assert!(d
        .diags
        .iter()
        .any(|x| matches!(&x.diag, StateDiag::MinCardOfPreExistingParent { child, .. } if child == "OrderLine")));
    // Master data on both sides starts linked one to one, so it holds at any slot count.
    let master = model_from("entity Order \"O\" { id: Int @pk }\nentity OrderLine \"L\" { id: Int @pk }\nrelate(OrderLine, Order, 1..*:1)\n");
    assert!(!min_card_violated(&derive(&master)));
    let d = derive_scoped(&master, Bounds::VERIFY, &Scope::ALL);
    assert!(!min_card_violated(&d), "{:?}", d.diags);
}

/// GenerateClaim creates a claim and updates an existing charge, so it links the charge.
fn relinking(relate: &str, extra: &str) -> String {
    format!(
        r#"
entity Claim "請求" {{ id: Int @pk  origin: Enum(opened, generated) @default(opened) }}
entity Charge "料金" {{ id: Int @pk }}
usecase CreateCharge "計上"
usecase GenerateClaim "請求作成"
creates(CreateCharge, Charge)
creates(GenerateClaim, Claim)
updates(GenerateClaim, Charge)
sets(GenerateClaim, Claim.origin == generated)
{relate}
{extra}
"#
    )
}

/// Every reachable `(claims present, charges present)` pair at two slots.
fn populations(src: &str) -> Vec<(usize, usize)> {
    let ts = system_from(src, Bounds::VERIFY);
    let run = ts.run(Caps::new(Caps::for_instances(1).patterns, 100_000));
    let ts = &run.system;
    let exists = |id: &str| {
        let e = ts.entity_ids().find(|e| ts.entity(*e).id == id).unwrap();
        ts.entity(e).exists
    };
    let (claim, charge) = (exists("Claim"), exists("Charge"));
    let mut out: Vec<(usize, usize)> = run
        .states
        .iter()
        .map(|s| {
            let present = |var| {
                (0..2)
                    .filter(|&i| s.get(ts, var, i) == Value::PRESENT)
                    .count()
            };
            (present(claim), present(charge))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn optional_child_is_linked_only_when_unlinked() {
    let pops = populations(&relinking("relate(Charge, Claim, N:1).optional()", ""));
    assert!(pops.contains(&(2, 2)), "{pops:?}");
    assert!(
        !pops.contains(&(2, 1)),
        "the second claim cannot take the first claim's charge: {pops:?}"
    );
}

#[test]
fn mandatory_child_moves_to_a_created_parent() {
    // OpenClaim creates the first claim; every charge then has one, so a link is a move.
    let src = relinking(
        "relate(Charge, Claim, N:1)",
        "usecase OpenClaim \"開設\"\ncreates(OpenClaim, Claim)",
    );
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert_eq!(d.rows("Claim"), vec!["origin=opened", "origin=generated"]);
    assert!(
        populations(&src).contains(&(2, 1)),
        "the charge moved to the second claim"
    );
}

#[test]
fn a_creating_action_that_links_an_existing_child_needs_no_create_hint() {
    let d = derive_src(&relinking("relate(Charge, Claim, 1..*:1).optional()", ""));
    assert!(needs_create(&d).is_empty(), "{:?}", d.diags);
}

/// A case is opened unlinked and `Assign` links it to a handler (#89). `{relate}` is the key,
/// `{assign}` what else Assign does.
fn assignment(relate: &str, assign: &str) -> String {
    format!(
        r#"
entity Handler "担当" {{ id: Int @pk  busy: Bool @default(false) }}
entity Case "案件" {{ id: Int @pk  status: Enum(new, assigned) @default(new) }}
{relate}
usecase OpenCase "受付"
usecase Assign "担当を割り当てる"
creates(OpenCase, Case)
transitions(Assign, Case.status, new -> assigned)
links(Assign, Case, Handler)
{assign}
"#
    )
}

fn never_runs(d: &Derived) -> Vec<String> {
    d.diags
        .iter()
        .filter_map(|x| match &x.diag {
            StateDiag::NeverRuns { action, .. } => Some(action.clone()),
            _ => None,
        })
        .collect()
}

/// `links` binds any present parent and links the child to it: the assigned case has a
/// handler, which a `.has(Handler)` on it sees. Its guard is that the child is unlinked, so a
/// second `links` on an assigned case never runs, and says so by the `links` guard.
#[test]
fn a_links_binds_a_present_parent_and_links_the_child_once() {
    let src = assignment(
        "relate(Case, Handler, N:1).optional()",
        "invariant(Case).when(status == assigned).has(Handler)\n\
         usecase Reassign \"担当を替える\"\nlinks(Reassign, Case, Handler)\n\
         condition Assigned \"割当済\"\nholds(Assigned, Case.status == assigned)\napplies_to(Assigned, Reassign)",
    );
    let d = derive_src(&src);
    assert_eq!(d.rows("Case"), vec!["status=new", "status=assigned"]);
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
    assert_eq!(never_runs(&d), vec!["Reassign"]);
    let ts = system_from(&src, Bounds::STATES);
    let reassign = ts.actions().iter().find(|a| a.name == "Reassign").unwrap();
    assert!(reassign.guards.iter().any(|g| g.why == GuardWhy::Link));
    assert!(reassign
        .params
        .iter()
        .any(|p| matches!(p.role, ParamRole::Parent { .. })));
}

/// The parent the use case writes is the one the child is linked to: Assign marks the
/// handler busy, and the assigned case's handler is that one.
#[test]
fn a_links_to_a_written_parent_links_the_row_the_step_writes() {
    let d = derive_src(&assignment(
        "relate(Case, Handler, N:1).optional()",
        "updates(Assign, Handler)\nsets(Assign, Handler.busy == true)\n\
         invariant(Case).when(status == assigned).has(Handler.busy == true)\n\
         invariant(Case).when(status == assigned).none(Handler.busy == false)",
    ));
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
}

/// An `.along` path through the linked key reaches the grandparent: the assigned case's
/// handler's team is open, which only a case linked to its handler can satisfy.
#[test]
fn a_links_is_followed_by_an_along_path_through_the_key() {
    let d = derive_src(&assignment(
        "relate(Case, Handler, N:1).optional()\n\
         entity Team \"班\" { id: Int @pk  open: Bool @default(true) }\n\
         relate(Handler, Team, N:1)\n\
         usecase Hire \"採用\"\ncreates(Hire, Handler)",
        "invariant(Case).when(status == assigned).has(Team.open == true).along(Case, Handler, Team)",
    ));
    assert_eq!(d.rows("Case"), vec!["status=new", "status=assigned"]);
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
}

/// `links` does not check that a 1:1 parent is free: two cases linked to one handler break
/// `Unique_Case_Handler` at two slots, as a guard with `.none(Case)` on the handler would
/// prevent.
#[test]
fn a_links_on_a_one_to_one_key_leaves_uniqueness_to_the_rule() {
    let src = assignment("relate(Case, Handler, 1:1).optional()", "");
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert!(d.diags.iter().any(|x| matches!(
        &x.diag,
        StateDiag::ConstraintViolated { name, text: crate::lifecycle::InvText::Unique { .. }, .. } if name == "Unique_Case_Handler"
    )));
}

/// In a split use case the child links to the row an earlier step of the run wrote: the
/// handler step 1 marks busy is the one step 2 links the case to.
#[test]
fn a_links_in_a_later_step_links_to_the_runs_parent() {
    let src = assignment(
        "relate(Case, Handler, N:1).optional()",
        "api HandlerApi \"handler\"\napi CaseApi \"case\"\n\
         invokes(Assign, HandlerApi)\ninvokes(Assign, CaseApi)\n\
         updates(HandlerApi, Handler)\nupdates(CaseApi, Case)\n\
         sets(Assign, Handler.busy == true)\n\
         invariant(Case).when(status == assigned).has(Handler.busy == true)",
    );
    let ts = system_from(&src, Bounds::STATES);
    let step_2 = ts.actions().iter().find(|a| a.name == "Assign_2").unwrap();
    let earlier = step_2
        .params
        .iter()
        .position(|p| matches!(p.role, ParamRole::Earlier { step: 1 }))
        .expect("the handler step 1 wrote") as u8;
    assert!(step_2.effects.iter().any(|e| matches!(
        e,
        Effect::Assign { rhs: Rhs::Param(p), .. } if *p == earlier
    )));
    let d = derive_src(&src);
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
}

/// The assignment above with a reassignment and a release (#92): `Reassign` moves the case
/// to another handler, `Release` takes its handler away. `{relate}` is the key, `{extra}`
/// what else the use cases do.
fn reassignment(relate: &str, extra: &str) -> String {
    format!(
        r#"
entity Handler "担当" {{ id: Int @pk  busy: Bool @default(false) }}
entity Case "案件" {{ id: Int @pk  status: Enum(new, assigned) @default(new) }}
{relate}
usecase OpenCase "受付"
usecase Assign "担当を割り当てる"
usecase Reassign "担当を替える"
usecase Release "担当を外す"
creates(OpenCase, Case)
transitions(Assign, Case.status, new -> assigned)
links(Assign, Case, Handler)
relinks(Reassign, Case, Handler)
transitions(Release, Case.status, assigned -> new)
unlinks(Release, Case, Handler)
{extra}
"#
    )
}

fn action<'a>(ts: &'a TransitionSystem, name: &str) -> &'a Action {
    ts.actions().iter().find(|a| a.name == name).unwrap()
}

/// The index of the handler row the action writes, or the one step 1 of its run wrote.
fn handler_param(ts: &TransitionSystem, a: &Action) -> u8 {
    a.params
        .iter()
        .position(|p| {
            ts.entity(p.entity).id == "Handler"
                && matches!(p.role, ParamRole::Existing | ParamRole::Earlier { step: 1 })
        })
        .expect("the handler the step binds") as u8
}

fn guards_on(a: &Action, p: u8) -> bool {
    a.guards.iter().any(|g| {
        g.why == GuardWhy::Link
            && matches!(&g.pred, Pred::Cmp(_, CmpOp::Eq, Term::Index(At::Param(x))) if *x == p)
    })
}

fn assigns(a: &Action, p: u8) -> bool {
    a.effects.iter().any(|e| {
        matches!(
            e,
            Effect::Assign { rhs: Rhs::Param(x), .. } if *x == p
        )
    })
}

/// `relinks` runs on a linked child and binds a present parent, the same one included, so
/// at one instance per entity it still runs; `unlinks` runs on a linked child, binds no
/// parent, and leaves it unlinked, which `.has/.none` on the child see.
#[test]
fn a_relinks_moves_a_linked_child_and_an_unlinks_frees_it() {
    let src = reassignment(
        "relate(Case, Handler, N:1).optional()",
        "invariant(Case).when(status == assigned).has(Handler)\n\
         invariant(Case).when(status == new).none(Handler)",
    );
    let d = derive_src(&src);
    assert_eq!(d.rows("Case"), vec!["status=new", "status=assigned"]);
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
    assert!(never_runs(&d).is_empty(), "{:?}", d.diags);
    let ts = system_from(&src, Bounds::STATES);
    let reassign = action(&ts, "Reassign");
    assert!(reassign.guards.iter().any(|g| g.why == GuardWhy::Link));
    assert!(reassign
        .params
        .iter()
        .any(|p| matches!(p.role, ParamRole::Parent { .. })));
    let release = action(&ts, "Release");
    assert!(release.guards.iter().any(|g| g.why == GuardWhy::Link));
    assert!(release.params.iter().all(|p| p.role.is_written()));
    assert!(release.effects.iter().any(|e| matches!(
        e,
        Effect::Assign {
            rhs: Rhs::Lit(Value::NULL),
            ..
        }
    )));
}

/// A condition whose path follows the key that a step moves reads the parent the child gets: an
/// open plan's price can be taken from any other, and a closed plan's cannot.
#[test]
fn a_condition_along_a_moved_key_reads_the_new_parent() {
    let model = |join: &str| {
        model_from(&format!(
            r#"
entity Plan "P" {{ id: Int @pk  open: Bool @default(false) }}
entity Price "Pr" {{ id: Int @pk }}
relate(Price, Plan, N:1)
entity Sub "S" {{ id: Int @pk  price_id: Int }}
relate(Sub, Price, N:1).key(price_id)
usecase Open "open"
sets(Open, Plan.open == true)
usecase Change "change"
relinks(Change, Sub, Price)
condition OpenPlan "The plan of the new price is open"
holds(OpenPlan, Plan.open == true){join}
applies_to(OpenPlan, Change)
property Fixed "the price never changes"
  unchanged(Sub.price_id)
"#
        ))
    };
    let guard = |join: &str| {
        let ts = TransitionSystem::build(&model(join), Bounds::VERIFY, &Scope::ALL).ts;
        action(&ts, "Change").guards.clone()
    };
    let preds = |join: &str| guard(join).into_iter().map(|g| g.pred).collect::<Vec<_>>();
    assert_eq!(
        preds(".along(Sub, Price, Plan)"),
        preds(".along(Price, Plan)")
    );
}

/// So does one whose step also writes a row with a key of its own to the parent's entity, which
/// binds a second row of it.
#[test]
fn a_condition_along_a_moved_key_tells_the_new_parent_from_a_log_rows() {
    let model = |log: &str| {
        model_from(&format!(
            r#"
entity Item "I" {{ id: Int @pk  open: Bool @default(true) }}
entity Place "P" {{ id: Int @pk }}
relate(Place, Item, N:1).optional()
entity Log "L" {{ id: Int @pk }}
relate(Log, Item, N:1)
usecase Create "create"
creates(Create, Item)
creates(Create, Place)
usecase Move "move"
relinks(Move, Place, Item)
{log}
condition Open "the parent is open"
holds(Open, Item.open == true).along(Place, Item)
applies_to(Open, Move)
"#
        ))
    };
    let runs = |log: &str| {
        let found = derive_scoped(&model(log), Bounds::VERIFY, &Scope::ALL).diags;
        !found.iter().any(|x| x.diag.name(&[]) == "Runs_Move")
    };
    assert!(runs(""));
    assert!(runs("creates(Move, Log)"));
}

/// The parent the use case writes is the one the child moves to, or is taken from: Reassign
/// marks the handler it moves the case to busy, and Release frees the case's own handler.
#[test]
fn a_relinks_and_an_unlinks_to_a_written_parent_use_the_row_the_step_writes() {
    let src = reassignment(
        "relate(Case, Handler, N:1).optional()",
        "updates(Assign, Handler)\nsets(Assign, Handler.busy == true)\n\
         updates(Reassign, Handler)\nsets(Reassign, Handler.busy == true)\n\
         updates(Release, Handler)\nsets(Release, Handler.busy == false)\n\
         condition Free \"空き\"\nholds(Free, Handler.busy == false)\n\
         applies_to(Free, Assign)\napplies_to(Free, Reassign)\n\
         invariant(Case).when(status == assigned).has(Handler.busy == true)",
    );
    let ts = system_from(&src, Bounds::STATES);
    let release = action(&ts, "Release");
    assert!(guards_on(release, handler_param(&ts, release)));
    let reassign = action(&ts, "Reassign");
    assert!(assigns(reassign, handler_param(&ts, reassign)));
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert!(
        !d.has("Case", |x| matches!(
            x,
            StateDiag::ConstraintViolated { .. }
        )),
        "{:?}",
        d.diags
    );
}

/// In a split use case the child moves to, or is taken from, the row an earlier step of the
/// run wrote (#80): the handler step 1 writes is the one step 2 relinks the case to, and the
/// one step 2 unlinks it from.
#[test]
fn a_relinks_and_an_unlinks_in_a_later_step_use_the_runs_parent() {
    let src = reassignment(
        "relate(Case, Handler, N:1).optional()",
        "api HandlerApi \"handler\"\napi CaseApi \"case\"\n\
         invokes(Reassign, HandlerApi)\ninvokes(Reassign, CaseApi)\n\
         invokes(Release, HandlerApi)\ninvokes(Release, CaseApi)\n\
         updates(HandlerApi, Handler)\nupdates(CaseApi, Case)\n\
         sets(Reassign, Handler.busy == true)\nsets(Release, Handler.busy == false)",
    );
    let ts = system_from(&src, Bounds::STATES);
    let reassign = action(&ts, "Reassign_2");
    assert!(assigns(reassign, handler_param(&ts, reassign)));
    let release = action(&ts, "Release_2");
    assert!(guards_on(release, handler_param(&ts, release)));
}

/// A child of a mandatory key always has a parent, so `relinks` moves it with no guard,
/// while `links` and `unlinks` on such a key are rejected at load (`LinkOnMandatoryKey`).
#[test]
fn a_relinks_on_a_mandatory_key_moves_the_child_with_no_guard() {
    let src = r#"
entity Ward "病棟" { id: Int @pk }
entity Bed "病床" { id: Int @pk }
relate(Bed, Ward, N:1)
usecase OpenWard "開設"
usecase AddBed "増床"
usecase MoveBed "移動"
creates(OpenWard, Ward)
creates(AddBed, Bed)
relinks(MoveBed, Bed, Ward)
"#;
    let ts = system_from(src, Bounds::VERIFY);
    let moved = action(&ts, "MoveBed");
    assert!(moved.guards.iter().all(|g| g.why != GuardWhy::Link));
    assert!(moved
        .params
        .iter()
        .any(|p| matches!(p.role, ParamRole::Parent { .. })));
    assert!(moved.effects.iter().any(|e| matches!(
        e,
        Effect::Assign {
            rhs: Rhs::Param(_),
            ..
        }
    )));
    let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    assert!(never_runs(&d).is_empty(), "{:?}", d.diags);
}

/// `unlinks` does not check that a `1..*` parent keeps a child: taking the only case away
/// from a handler breaks `MinCard_Case_Handler`, as `links` leaves `Unique_*` to the rule.
#[test]
fn an_unlinks_on_a_min_card_key_leaves_the_minimum_to_the_rule() {
    let src = reassignment(
        "relate(Case, Handler, 1..*:1).optional()\nusecase Hire \"採用\"\ncreates(Hire, Handler)",
        "",
    );
    let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert!(
        d.diags.iter().any(|x| matches!(
            &x.diag,
            StateDiag::ConstraintViolated { name, text: crate::lifecycle::InvText::MinCard { .. }, .. } if name == "MinCard_Case_Handler"
        )),
        "{:?}",
        d.diags
    );
}

/// A key column (one a relate's `.key(..)` adopts) has no var: the relate's owner var holds
/// it, null exactly where the owner is unlinked. A rule reads its null through the owner
/// (claim F4 of docs/theory/claims.md).
fn keyed_line(relate: &str, rest: &str) -> Derived {
    derive_src(&format!(
        r#"
entity Order "注文" {{ id: Int @pk }}
entity Line "明細" {{ id: Int @pk  order_ref: Int @null }}
usecase Add "追加"
creates(Add, Line)
{relate}
{rest}
"#
    ))
}

fn violated_rule(d: &Derived, rule: &str) -> bool {
    d.diags
        .iter()
        .any(|x| matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name == rule))
}

fn unsupported_key(d: &Derived) -> bool {
    d.has("Line", |x| {
        matches!(x, StateDiag::UnsupportedComparison { comparison, .. } if comparison.contains("order_ref"))
    })
}

#[test]
fn a_rule_reads_an_unlinked_key_as_null() {
    // `Add` creates a Line no use case links: its key stays null.
    let d = keyed_line(
        "relate(Line, Order, N:1).optional().key(order_ref)",
        "forbidden(Line, Line.order_ref == null)\nforbidden(Line, Line.order_ref != null)",
    );
    assert!(!unsupported_key(&d), "{:?}", d.diags);
    assert!(violated_rule(&d, "Forbidden_Line_0"), "{:?}", d.diags);
    assert!(!violated_rule(&d, "Forbidden_Line_1"), "{:?}", d.diags);
}

#[test]
fn a_rule_reads_a_linked_key_as_present() {
    // A mandatory relate links every Line it creates: its key is never null.
    let d = keyed_line(
        "relate(Line, Order, N:1).key(order_ref)\nusecase Place \"注文\"\ncreates(Place, Order)",
        "forbidden(Line, Line.order_ref == null)\nforbidden(Line, Line.order_ref != null)",
    );
    assert!(!unsupported_key(&d), "{:?}", d.diags);
    assert!(!violated_rule(&d, "Forbidden_Line_0"), "{:?}", d.diags);
    assert!(violated_rule(&d, "Forbidden_Line_1"), "{:?}", d.diags);
}

#[test]
fn a_rule_reads_an_optional_key_through_its_owner() {
    // `Add` creates an unlinked Line, `Attach` links it: the key is null, then present.
    let d = keyed_line(
        "relate(Line, Order, N:1).optional().key(order_ref)\nusecase Place \"注文\"\n\
         usecase Attach \"紐付け\"\ncreates(Place, Order)\nlinks(Attach, Line, Order)",
        "forbidden(Line, Line.order_ref == null)\nforbidden(Line, Line.order_ref != null)",
    );
    assert!(!unsupported_key(&d), "{:?}", d.diags);
    assert!(violated_rule(&d, "Forbidden_Line_0"), "{:?}", d.diags);
    assert!(violated_rule(&d, "Forbidden_Line_1"), "{:?}", d.diags);
}

#[test]
fn a_key_compared_with_a_value_is_unsupported() {
    for rule in [
        "forbidden(Line, Line.order_ref == 1)",
        "forbidden(Line, Line.order_ref in (1, 2))",
        "forbidden(Line, Line.order_ref < 3)",
        "forbidden(Line, Line.order_ref == Line.id)",
        "property KeyLow always(Line.order_ref == 2)",
    ] {
        let d = keyed_line("relate(Line, Order, N:1).optional().key(order_ref)", rule);
        assert!(unsupported_key(&d), "{rule}: {:?}", d.diags);
    }
}

#[test]
fn a_property_reads_a_key_columns_null() {
    let d = keyed_line(
        "relate(Line, Order, N:1).optional().key(order_ref)",
        "property Unlinked always(Line.order_ref == null)",
    );
    assert!(!unsupported_key(&d), "{:?}", d.diags);
}

/// `Order.first_id` is mandatory and `second_id` optional, both keys to User, so the two owner
/// vars number a User differently. `Take` links the second user under `rule`.
fn two_keys(rule: &str, rest: &str) -> Derived {
    derive_scoped(
        &model_from(&format!(
            r#"
entity User "利用者" {{ id: Int @pk }}
entity Order "注文" {{ id: Int @pk  first_id: Int  second_id: Int @null }}
relate(Order, User, N:1).role(first).key(first_id)
relate(Order, User, N:1).optional().role(second).key(second_id)
usecase Join "登録"
usecase Place "注文する"
usecase Take "担当"
creates(Join, User)
creates(Place, Order)
links(Take, Order, User).role(second)
condition Rule "条件"
holds(Rule, {rule})
applies_to(Rule, Take)
{rest}
"#
        )),
        Bounds::VERIFY,
        &Scope::ALL,
    )
}

#[test]
fn two_keys_to_one_parent_compare_by_the_row_they_name() {
    let rules = "forbidden(Order, Order.second_id == Order.first_id)\n\
                 forbidden(Order, Order.first_id != Order.second_id, Order.second_id != null)";
    for (guard, same, other) in [
        ("User.id != Order.first_id", false, true),
        ("Order.first_id == User.id", true, false),
    ] {
        let d = two_keys(guard, rules);
        assert_eq!(violated_rule(&d, "Forbidden_Order_0"), same, "{guard}");
        assert_eq!(violated_rule(&d, "Forbidden_Order_1"), other, "{guard}");
    }
}

/// An unlinked key is null: it equals no key, and so differs from every one.
#[test]
fn an_unlinked_key_differs_from_every_key() {
    let never = "Order.first_id == User.id, Order.first_id != User.id";
    let d = two_keys(
        never,
        "forbidden(Order, Order.second_id == Order.first_id)\n\
         forbidden(Order, Order.second_id != Order.first_id)",
    );
    assert!(!violated_rule(&d, "Forbidden_Order_0"), "{:?}", d.diags);
    assert!(violated_rule(&d, "Forbidden_Order_1"), "{:?}", d.diags);
}

/// A tree: a key from an entity to itself. A created row is a root and an update keeps the
/// row's key, so a row is no parent of its own for being written: the minimum of one child
/// fails, and a flag may be set on a root. `links` binds any present row.
#[test]
fn a_row_with_a_self_key_is_not_its_own_parent() {
    let violated = |src: &str, name: &str| {
        derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL)
            .diags
            .iter()
            .any(|d| matches!(&d.diag, StateDiag::ConstraintViolated { name: n, .. } if n == name))
    };
    let tree = |card: &str, more: &str| {
        format!(
            "entity Node \"節\" {{ id: Int @pk  seen: Bool @default(false) }}\n\
             relate(Node, Node, {card}:1).optional().role(parent)\n\
             usecase Add \"追加\"\ncreates(Add, Node)\n{more}"
        )
    };
    assert!(violated(&tree("1..*", ""), "MinCard_Node_parent"));
    let see = "usecase See \"確認\"\nsets(See, Node.seen == true)\nforbidden(Node, seen == true)\n";
    assert!(violated(&tree("N", see), "Forbidden_Node_0"));
    let link = "usecase Link \"接続\"\nlinks(Link, Node, Node).role(parent)\n";
    assert!(violated(&tree("1", link), "Unique_Node_parent"));
    assert!(!violated(&tree("1", ""), "Unique_Node_parent"));
}

/// A child created in a later step of a run belongs to the row of its entity an earlier step
/// wrote, not to itself. Under a mandatory key a row with no such parent takes a present one.
#[test]
fn a_created_row_with_a_self_key_belongs_to_the_row_of_the_earlier_step() {
    let ts = system_from(
        "entity Node \"節\" { id: Int @pk }\nrelate(Node, Node, N:1)\n\
         usecase Add \"追加\"\ncreates(Add, Node)\n\
         usecase Spawn \"子追加\"\napi Up \"親\"\napi Down \"子\"\n\
         invokes(Spawn, Up)\nupdates(Up, Node)\ninvokes(Spawn, Down)\ncreates(Down, Node)\n",
        Bounds::VERIFY,
    );
    let parent = |name: &str| {
        let a = ts.actions().iter().find(|a| a.name == name).expect(name);
        a.effects.iter().find_map(|e| match e {
            Effect::Assign {
                param,
                rhs: Rhs::Param(p),
                ..
            } => Some((
                a.params[usize::from(*param)].role,
                a.params[usize::from(*p)].role,
            )),
            _ => None,
        })
    };
    assert!(matches!(
        parent("Add"),
        Some((ParamRole::New, ParamRole::Parent { .. }))
    ));
    assert!(matches!(
        parent("Spawn_2"),
        Some((ParamRole::New, ParamRole::Earlier { .. }))
    ));
}

/// Bids name their listing and a listing its winning bid: keys both ways.
const AUCTION: &str = r#"
entity Listing "出品" { id: Int @pk  bids: Int @default(0) }
entity Bid "入札" { id: Int @pk }
relate(Bid, Listing, N:1).role(listing)
relate(Listing, Bid, N:1).optional().role(top)
usecase Open "出品する"
usecase Place "入札する"
creates(Open, Listing)
creates(Place, Bid)
updates(Place, Listing)
sets(Place, Listing.bids == Listing.bids + 1)
invariant(Listing).at_most(1, Bid).role(listing)
"#;

/// A step that creates a row under the row it updates writes the created row's key alone. The
/// updated row's own key to it is a fact of its own, which only a `links` states. Set without
/// one, it kept a second bid from ever being made, and `at_most(1, Bid)` held.
#[test]
fn a_created_child_does_not_become_its_parents_own_link() {
    let two_bids = |src: &str| {
        derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL)
            .diags
            .iter()
            .any(|x| matches!(x.diag, StateDiag::ConstraintViolated { .. }))
    };
    assert!(two_bids(AUCTION));
    let linked = format!("{AUCTION}links(Place, Listing, Bid).role(top)\n");
    assert!(!two_bids(&linked), "a `links` runs once per listing");
}
