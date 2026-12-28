//! Joins over two keys (#73): every join a guard, a quantifier, or a copy makes follows the
//! key [`crate::model::SemanticModel::join_key`] picks, so a second key between the same two
//! entities never changes which rows a rule reads. Two keys from one child to one parent
//! (#75) bind a parent row each, and a parent the use case writes takes only the key its `.role`
//! names (#76).

use std::num::NonZeroU8;

use super::*;
use crate::lifecycle::types::{Effect, GuardWhy, ParamRole, Pred, Rhs, Term, VarKind};

/// A permit is registered under its application (1:1); a renewal application `renews` a
/// permit. `{EXPIRY}` is the key the expiry's quantifier follows.
const RENEWAL: &str = r#"
entity Permit "許可" { id: Int @pk  status: Enum(valid, expired) @default(valid) }
entity App "申請" { id: Int @pk  kind: Enum(new, renewal)  status: Enum(open, done) @default(open) }
relate(Permit, App, 1:1)
relate(App, Permit, N:1).optional().role(renews)
usecase Issue "新規申請"
usecase Register "登録"
usecase Apply "更新申請"
usecase Renew "更新"
usecase Expire "失効"
creates(Issue, App)
sets(Issue, App.kind == new)
creates(Register, Permit)
condition NoPermitYet "許可がまだない新規申請"
holds(NoPermitYet, App.kind == new).none(Permit).role(App)
applies_to(NoPermitYet, Register)
creates(Apply, App)
sets(Apply, App.kind == renewal)
reads(Apply, Permit)
condition Renewable "更新する許可が有効"
holds(Renewable, Permit.status == valid).role(renews)
applies_to(Renewable, Apply)
applies_to(Renewable, Renew)
transitions(Renew, App.status, open -> done)
transitions(Expire, Permit.status, valid -> expired)
condition NotRenewed "更新済みの申請がない"
holds(NotRenewed, Permit.status == valid).none(App.status == done).role({EXPIRY})
applies_to(NotRenewed, Expire)
forbidden(App, Permit, App.status == done, Permit.status == expired).along(App, Permit).role(renews)
"#;

fn at_verify(src: &str) -> Derived {
    derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL)
}

fn violated(d: &Derived) -> bool {
    d.diags.iter().any(|x| {
        matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name == "MultiForbidden_App_0")
    })
}

fn never_runs(d: &Derived, uc: &str) -> bool {
    d.diags
        .iter()
        .any(|x| matches!(&x.diag, StateDiag::NeverRuns { action, .. } if action == uc))
}

/// Through `renews` the expiry waits while a renewal of the permit is done; through the
/// registration key it reads the new application, which no renewal moves, so a permit expires
/// under a done renewal.
#[test]
fn the_key_a_quantifier_names_decides_the_verdict() {
    let renews = at_verify(&RENEWAL.replace("{EXPIRY}", "renews"));
    assert!(!violated(&renews), "{:?}", renews.diags);
    assert!(!never_runs(&renews, "Renew"), "{:?}", renews.diags);
    let registered = at_verify(&RENEWAL.replace("{EXPIRY}", "App"));
    assert!(violated(&registered), "{:?}", registered.diags);
}

/// Without `.role`, every join between App and Permit is ambiguous: the body's witness, the
/// quantifiers, and the analysis's `.along`. The lifecycle names the candidates and the
/// rewrite, and links nothing.
#[test]
fn a_join_two_keys_could_follow_is_ambiguous() {
    let src = RENEWAL
        .replace(".role(App)", "")
        .replace(
            ".role(renews)\napplies_to(Renewable",
            "\napplies_to(Renewable",
        )
        .replace(".role({EXPIRY})", "");
    let model = model_from(&src);
    let diags: Vec<StateDiag> = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL)
        .diags
        .into_iter()
        .map(|d| d.diag)
        .collect();
    let mut ambiguous: Vec<(String, String)> = diags
        .iter()
        .filter_map(|d| match d {
            StateDiag::AmbiguousOwnerLink {
                statement,
                roles,
                rewrite,
                ..
            } => {
                assert_eq!(roles, "App, renews");
                Some((statement.clone(), rewrite.clone()))
            }
            _ => None,
        })
        .collect();
    ambiguous.sort();
    ambiguous.dedup();
    assert_eq!(
        ambiguous,
        [
            (".none(...)".to_string(), ".none(...).role(App)".to_string()),
            (
                ".none(Permit)".to_string(),
                ".none(Permit).role(App)".to_string()
            ),
            (
                "holds(Renewable, ...)".to_string(),
                "holds(Renewable, ...).role(App)".to_string()
            ),
        ]
    );
}

/// The owner var of the key with this role (`App` names the registration key).
fn owner_of(ts: &TransitionSystem, role: Option<&str>) -> crate::lifecycle::types::VarId {
    let at = ts
        .vars()
        .iter()
        .position(|d| matches!(&d.kind, VarKind::Owner { role: r, .. } if r.as_deref() == role))
        .expect("owner var");
    crate::lifecycle::types::VarId::at(at)
}

/// `Register` creates a permit under an application it only reads (a parent param). The
/// application is the child of the `renews` key, and a parent param is never relinked, so the
/// new application does not renew the permit it was just granted. `Apply` creates a renewal
/// that a guard links through `renews` to the valid permit it reads.
#[test]
fn a_parent_param_is_not_relinked_and_a_guard_links_an_optional_key() {
    let model = model_from(&RENEWAL.replace("{EXPIRY}", "renews"));
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let renews = owner_of(&ts, Some("renews"));
    let assigns = |name: &str| -> Vec<Rhs> {
        let action = ts.actions().iter().find(|a| a.name == name).expect(name);
        action
            .effects
            .iter()
            .filter_map(|e| match e {
                Effect::Assign { var, rhs, .. } if *var == renews => Some(*rhs),
                _ => None,
            })
            .collect()
    };
    assert!(assigns("Register").is_empty());
    assert!(
        matches!(assigns("Apply").as_slice(), [Rhs::Param(_)]),
        "{:?}",
        assigns("Apply")
    );
}

/// A copy between two entities two keys join names the key to its source with `.role`.
#[test]
fn a_copy_through_two_keys_names_its_key() {
    let src = r#"
variation Kind "種類" {
  food "食品"
  drink "飲料"
}
entity Site "施設" { id: Int @pk  kind: Kind }
entity Permit "許可" { id: Int @pk  kind: Kind }
relate(Permit, Site, N:1).role(home)
relate(Permit, Site, N:1).role(branch)
usecase Fix "修正"
updates(Fix, Permit)
sets(Fix, Permit.kind == Site.kind)
"#;
    let build = |src: &str| -> Vec<StateDiag> {
        let model = model_from(src);
        TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL)
            .diags
            .into_iter()
            .map(|d| d.diag)
            .collect()
    };
    let ambiguous = build(src);
    assert!(
        ambiguous.iter().any(
            |d| matches!(d, StateDiag::AmbiguousOwnerLink { rewrite, .. }
            if rewrite == "sets(Fix, Permit.kind == Site.kind).role(home)")
        ),
        "{ambiguous:?}"
    );
    let named = build(&format!("{src}.role(branch)\n").replace("\n.role(", ".role("));
    assert!(
        !named.iter().any(|d| matches!(
            d,
            StateDiag::AmbiguousOwnerLink { .. } | StateDiag::UnboundCopySource { .. }
        )),
        "{named:?}"
    );
}

/// An order has two mandatory keys to Address, `ship_to` and `bill_to`, and `Place` creates
/// it without writing an address. `Ship` runs while the `{SHIP}` address is in the east; the
/// rule forbids a shipped order billed to the west. The rule is violated only when the two
/// keys point at different rows.
const TWO_KEYS: &str = r#"
entity Address "住所" { id: Int @pk  region: Enum(east, west) }
entity Order "注文" { id: Int @pk  status: Enum(open, shipped, cancelled) @default(open) }
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(bill_to)
usecase AddEast "東の住所"
usecase AddWest "西の住所"
usecase Place "注文"
usecase Ship "出荷"
usecase Cancel "取消"
creates(AddEast, Address)
sets(AddEast, Address.region == east)
creates(AddWest, Address)
sets(AddWest, Address.region == west)
creates(Place, Order)
transitions(Ship, Order.status, open -> shipped)
transitions(Cancel, Order.status, open -> cancelled)
condition ShipsEast "東へ出荷する"
holds(ShipsEast, Address.region == east).role({SHIP})
applies_to(ShipsEast, Ship)
forbidden(Order, Address, Order.status == shipped, Address.region == west).along(Order, Address).role(bill_to)
"#;

fn order_violated(d: &Derived) -> bool {
    d.diags.iter().any(|x| {
        matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name == "MultiForbidden_Order_0")
    })
}

/// The `Parent` param of the key with this role, and the owner var `Place` assigns it to.
fn place_parent(ts: &TransitionSystem, role: &str) -> Option<u8> {
    let place = ts
        .actions()
        .iter()
        .find(|a| a.name == "Place")
        .expect("Place");
    let owner = owner_of(ts, Some(role));
    place.effects.iter().find_map(|e| match e {
        Effect::Assign {
            var,
            rhs: Rhs::Param(p),
            ..
        } if *var == owner
            && matches!(place.params[usize::from(*p)].role, ParamRole::Parent { .. }) =>
        {
            Some(*p)
        }
        _ => None,
    })
}

/// Each key of a created child has its own parent param, so an order may ship to one address
/// and bill another (#75). With one shared param the two keys were equal, and the violation
/// through two rows was unreachable.
#[test]
fn two_keys_to_one_parent_point_at_rows_of_their_own() {
    let model = model_from(&TWO_KEYS.replace("{SHIP}", "ship_to"));
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let ship = place_parent(&ts, "ship_to").expect("ship_to parent");
    let bill = place_parent(&ts, "bill_to").expect("bill_to parent");
    assert_ne!(ship, bill);
    assert!(order_violated(&at_verify(
        &TWO_KEYS.replace("{SHIP}", "ship_to")
    )));
    assert!(!order_violated(&at_verify(
        &TWO_KEYS.replace("{SHIP}", "bill_to")
    )));
}

#[test]
fn two_keys_to_one_parent_keep_the_cone_exact() {
    let model = model_from(&TWO_KEYS.replace("{SHIP}", "ship_to"));
    let (exact, _) = super::cone::assert_cones_exact("two_keys", &model, Bounds::VERIFY);
    assert!(exact > 0);
}

/// `Place` guarded by a `holds` on the address `by` names, and the rule on the open order it
/// leaves.
fn placed_under(by: &str) -> String {
    TWO_KEYS
        .replace("{SHIP}", "ship_to")
        .replace("Order.status == shipped", "Order.status == open")
        .replace(
            "applies_to(ShipsEast, Ship)",
            &format!(
                "applies_to(ShipsEast, Ship)\ncondition PlacesEast \"東の住所で注文する\"\nholds(PlacesEast, Address.region == east){by}\napplies_to(PlacesEast, Place)"
            ),
        )
}

/// An atom on a parent the action binds reads the row its `.role` key joins (#75): the
/// `bill_to` guard keeps every placed order billed to the east, the `ship_to` guard does not.
#[test]
fn a_guard_on_a_parent_param_reads_the_key_its_by_names() {
    assert!(!order_violated(&at_verify(&placed_under(".role(bill_to)"))));
    assert!(order_violated(&at_verify(&placed_under(".role(ship_to)"))));
}

/// With two parent params of one entity and no `.role`, the atom's row is ambiguous.
#[test]
fn a_guard_on_two_parent_params_without_by_is_ambiguous() {
    let model = model_from(&placed_under(""));
    let diags = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).diags;
    assert!(
        diags.iter().any(|d| matches!(&d.diag,
            StateDiag::AmbiguousOwnerLink { statement, rewrite, .. }
            if statement == "holds(PlacesEast, ...)" && rewrite == "holds(PlacesEast, ...).role(ship_to)")),
        "{diags:?}"
    );
}

/// An `.optional()` key whose parent a guard compares links the created child to that parent
/// (#73) through a param of its own, beside the mandatory `ship_to`'s.
#[test]
fn a_guard_links_an_optional_key_beside_a_mandatory_one() {
    let src = placed_under(".role(bill_to)").replace(
        "relate(Order, Address, N:1).role(bill_to)",
        "relate(Order, Address, N:1).optional().role(bill_to)",
    );
    let model = model_from(&src);
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let ship = place_parent(&ts, "ship_to").expect("ship_to parent");
    let bill = place_parent(&ts, "bill_to").expect("bill_to parent");
    assert_ne!(ship, bill);
    assert!(!order_violated(&at_verify(&src)));
}

/// An after-assert has no `.role`: an entity the step binds through two parent params is bound
/// over every row, so an address in the west fails it even when both keys point east.
#[test]
fn an_after_assert_over_two_parent_params_reads_every_row() {
    let src = format!(
        "{}condition BillsEast \"東へ請求する\"\nholds(BillsEast, Address.region == east).role(bill_to)\napplies_to(BillsEast, Place)\nafter(Place).assert(Address.region == east)\n",
        placed_under(".role(ship_to)")
    );
    let d = at_verify(&src);
    assert!(
        d.diags
            .iter()
            .any(|x| matches!(x.diag, StateDiag::AfterAssertViolated { .. })),
        "{:?}",
        d.diags
    );
}

/// `ShipBilled` checks the billing address and ships: it writes an address and an order. The
/// guard reads the address it writes, joined to the order through `{KEY}`. The rule forbids a
/// shipped order whose `ship_to` address is in the west.
const WRITTEN_PARENT: &str = r#"
entity Address "住所" { id: Int @pk  region: Enum(east, west)  checked: Bool @default(false) }
entity Order "注文" { id: Int @pk  status: Enum(open, shipped, cancelled) @default(open) }
relate(Order, Address, N:1).role(ship_to)
relate(Order, Address, N:1).role(bill_to)
usecase AddEast "東の住所"
usecase AddWest "西の住所"
usecase Place "注文"
usecase ShipBilled "請求先を確認して出荷"
usecase Cancel "取消"
creates(AddEast, Address)
sets(AddEast, Address.region == east)
creates(AddWest, Address)
sets(AddWest, Address.region == west)
creates(Place, Order)
sets(ShipBilled, Address.checked == true)
transitions(ShipBilled, Order.status, open -> shipped)
transitions(Cancel, Order.status, open -> cancelled)
condition BillsEast "請求先が東"
holds(BillsEast, Address.region == east){KEY}
applies_to(BillsEast, ShipBilled)
forbidden(Order, Address, Order.status == shipped, Address.region == west).along(Order, Address).role(ship_to)
"#;

fn written_parent(key: &str) -> String {
    WRITTEN_PARENT.replace("{KEY}", key)
}

/// The roles of the owner guards `ShipBilled` puts on the order it updates.
fn owner_guards(ts: &TransitionSystem) -> Vec<String> {
    let ship = ts
        .actions()
        .iter()
        .find(|a| a.name == "ShipBilled")
        .expect("ShipBilled");
    let mut roles: Vec<String> = ship
        .guards
        .iter()
        .filter(|g| matches!(g.why, GuardWhy::Owner))
        .filter_map(|g| match &g.pred {
            Pred::Cmp(Term::Slot { var, .. }, ..) => match &ts.vars()[var.index()].kind {
                VarKind::Owner { role, .. } => role.clone(),
                _ => None,
            },
            _ => None,
        })
        .collect();
    roles.sort();
    roles
}

/// A use case that writes the parent binds the written row to the key a `.role` of it names,
/// not to every key of the child (#76). Billed to the checked address, the order may ship to
/// another, in the west: the violation is reachable. Before, both keys were on the written
/// row, and `verify` said ok.
#[test]
fn a_written_parent_takes_only_the_key_its_by_names() {
    let billed = model_from(&written_parent(".role(bill_to)"));
    let ts = TransitionSystem::build(&billed, Bounds::VERIFY, &Scope::ALL).ts;
    assert_eq!(owner_guards(&ts), ["bill_to"]);
    assert!(order_violated(&at_verify(&written_parent(
        ".role(bill_to)"
    ))));
    assert!(!order_violated(&at_verify(&written_parent(
        ".role(ship_to)"
    ))));
}

/// Two keys and no `.role` of the use case naming one is `AmbiguousOwnerLink`, as for any other
/// join (#73): the error names the guard that compares the address with `.role(ship_to)` added,
/// the first key declared. The link is left unbound, so the guard reads an address unrelated
/// to the order. A use case with no guard or copy that reads the parent is told where a `.role`
/// can go.
#[test]
fn a_written_parent_without_by_is_ambiguous() {
    let src = written_parent("");
    let built = built_from(&src, Bounds::VERIFY);
    assert!(owner_guards(&built.ts).is_empty());
    let ambiguous: Vec<(String, String)> = built
        .diags
        .iter()
        .filter_map(|d| match &d.diag {
            StateDiag::AmbiguousOwnerLink {
                statement, rewrite, ..
            } => Some((statement.clone(), rewrite.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        ambiguous,
        vec![(
            "holds(BillsEast, ...)".to_string(),
            "holds(BillsEast, ...).role(ship_to)".to_string()
        )]
    );
    let unread = src
        .replace("holds(BillsEast, Address.region == east)\n", "")
        .replace("applies_to(BillsEast, ShipBilled)\n", "")
        .replace("condition BillsEast \"請求先が東\"\n", "");
    let built = built_from(&unread, Bounds::VERIFY);
    let rewrites: Vec<String> = built
        .diags
        .iter()
        .filter_map(|d| match &d.diag {
            StateDiag::AmbiguousOwnerLink {
                statement, rewrite, ..
            } if statement == "usecase ShipBilled" => Some(rewrite.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        rewrites,
        vec![".role(ship_to) on a holds guard applied to ShipBilled that compares Address, or on a copy from Address in it".to_string()]
    );
}

/// An order created with an address it creates takes the new address on the key the `.role`
/// names, and a row of its own on the other.
#[test]
fn a_created_parent_takes_the_named_key_of_a_created_child() {
    let src = TWO_KEYS.replace("{SHIP}", "ship_to").replace(
        "creates(Place, Order)",
        "creates(Place, Order)\ncreates(Place, Address)\nsets(Place, Address.region == east)\ncondition NewShipTo \"新しい配送先\"\nholds(NewShipTo, Address.region == east).role(ship_to)\napplies_to(NewShipTo, Place)",
    );
    let ts = system_from(&src, Bounds::VERIFY);
    let place = ts
        .actions()
        .iter()
        .find(|a| a.name == "Place")
        .expect("Place");
    let role_of = |role: &str| {
        let owner = owner_of(&ts, Some(role));
        place.effects.iter().find_map(|e| match e {
            Effect::Assign {
                var,
                rhs: Rhs::Param(p),
                ..
            } if *var == owner => Some(place.params[usize::from(*p)].role),
            _ => None,
        })
    };
    assert_eq!(role_of("ship_to"), Some(ParamRole::New));
    assert!(
        matches!(role_of("bill_to"), Some(ParamRole::Parent { .. })),
        "{:?}",
        role_of("bill_to")
    );
}

#[test]
fn a_written_parent_on_one_key_keeps_the_cone_exact() {
    let model = model_from(&written_parent(".role(bill_to)"));
    let (exact, _) = super::cone::assert_cones_exact("written_parent", &model, Bounds::VERIFY);
    assert!(exact > 0);
}

const FOLLOWS: &str = r#"
entity User "u" { id: Int @pk }
entity Follow "f" {
  id: Int @pk
  follower_id: Int
  followee_id: Int @unique(follower_id, followee_id)
  status: Enum(on, off) @default(on)
}
relate(Follow, User, N:1).role(follower).key(follower_id)
relate(Follow, User, N:1).role(followee).key(followee_id)
usecase SignUp "s"
usecase Start "f"
creates(SignUp, User)
creates(Start, Follow)
condition NotYet "n"
applies_to(NotYet, Start)
"#;

fn breaks_uniqueness(d: &Derived) -> bool {
    d.diags.iter().any(|x| {
        matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name.starts_with("Unique_Follow"))
    })
}

/// `.same` over both keys to one entity guards the pair; over one key it guards more than the
/// pair, and a guard that reads the follower alone leaves the pair open.
#[test]
fn same_guards_one_row_for_each_pair_of_one_entity() {
    let derived = |body: &str| at_verify(&format!("{FOLLOWS}holds(NotYet, Follow){body}\n"));
    let pair = derived(".none(Follow).same(follower_id, followee_id)");
    assert!(!breaks_uniqueness(&pair), "{:?}", pair.diags);
    assert!(!never_runs(&pair, "Start"));
    let two = derived(".at_most(1, Follow).same(follower_id, followee_id)");
    assert!(breaks_uniqueness(&two), "{:?}", two.diags);
    let off = derived(".none(Follow.status == off).same(follower_id, followee_id)");
    assert!(breaks_uniqueness(&off), "{:?}", off.diags);
}

/// The row a step updates is not its own peer, so it does not refuse itself.
#[test]
fn same_does_not_count_the_row_the_step_updates() {
    let d = at_verify(&format!(
        "{FOLLOWS}holds(NotYet, Follow).none(Follow).same(follower_id, followee_id)\n\
         usecase Mute \"m\"\ntransitions(Mute, Follow.status, on -> off)\napplies_to(NotYet, Mute)\n"
    ));
    assert!(!never_runs(&d, "Mute"), "{:?}", d.diags);
}

/// A key of the entity to itself does not join the two rows `.same` compares: the children of
/// one parent are peers.
#[test]
fn same_compares_the_children_of_one_parent_in_a_tree() {
    // A parent and two children.
    let bounds = Bounds::uniform(NonZeroU8::new(3).unwrap(), 5);
    let tree = |body: &str| {
        let src = format!(
            r#"
entity Folder "f" {{ id: Int @pk  parent_id: Int  kind: Enum(a, b) @unique(parent_id, kind) }}
relate(Folder, Folder, N:1).optional().role(parent).key(parent_id)
usecase AddRoot "r"
usecase Add "a"
creates(AddRoot, Folder)
creates(Add, Folder)
links(Add, Folder, Folder)
condition Free "n"
holds(Free, Folder){body}
applies_to(Free, Add)
"#
        );
        derive_scoped(&model_from(&src), bounds.clone(), &Scope::ALL)
    };
    let broken = |d: &Derived| {
        d.diags.iter().any(|x| {
            matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name.starts_with("Unique_Folder"))
        })
    };
    let free = tree(".none(Folder).same(parent_id, kind)");
    assert!(
        !broken(&free) && !never_runs(&free, "Add"),
        "{:?}",
        free.diags
    );
    let open = tree("");
    assert!(broken(&open), "{:?}", open.diags);
}

/// `.below` and `.above` count the other rows by order and never the row itself: the calls go in
/// the order of the tickets, whichever entry joined first.
#[test]
fn below_and_above_count_the_other_rows_by_order() {
    let queue = |join: &str, call: &str| {
        at_verify(&format!(
            r#"
entity Queue "q" {{ id: Int @pk  last: Int @default(0) }}
entity Entry "e" {{
  id: Int @pk
  ticket: Int
  status: Enum(waiting, called) @default(waiting) @end(called)
}}
relate(Entry, Queue, N:1)
usecase Open "o"
usecase Join "j"
usecase Call "c"
creates(Open, Queue)
creates(Join, Entry)
chooses(Join, Entry.ticket)
transitions(Call, Entry.status, waiting -> called)
updates(Call, Queue)
sets(Call, Queue.last == Entry.ticket)
condition Newest "n"
holds(Newest, Entry){join}
applies_to(Newest, Join)
condition First "f"
holds(First, Entry.status == waiting){call}
applies_to(First, Call)
forbidden(Entry, Queue, Entry.status == waiting, Entry.ticket < Queue.last).along(Entry, Queue)
"#
        ))
    };
    let passed_by = |d: &Derived| {
        d.diags.iter().any(|x| {
            matches!(&x.diag, StateDiag::ConstraintViolated { name, .. } if name.starts_with("MultiForbidden"))
        })
    };
    let above = ".none(Entry).same(queue_id).above(ticket)";
    let below = ".none(Entry.status == waiting).same(queue_id).below(ticket)";
    let first = queue(above, below);
    assert!(!passed_by(&first), "{:?}", first.diags);
    assert!(!never_runs(&first, "Call") && !never_runs(&first, "Join"));
    let last = below.replace("below", "above");
    assert!(passed_by(&queue(above, &last)));
    assert!(passed_by(&queue(&above.replace("above", "below"), below)));
}
