use crate::analysis::build_model;
use crate::diagnostics::RdraError;
use crate::model::{NodeRef, RelKind};
use rdra_ish_syntax::parse;

/// Reachability asks whether a path exists, which fairness cannot change.
#[test]
fn fair_on_can_reach_is_an_error_of_its_own() {
    let src = r#"
entity Order "注文" { id: Int @pk
  status: Enum(open, paid) @default(open) }
usecase Pay "支払い"
transitions(Pay, Order.status, open -> paid)
property P can_reach(Order.status == paid).fair(Pay)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, diags) = build_model(&ast);
    let errors: Vec<&RdraError> = diags
        .iter()
        .filter(|d| !d.is_warning)
        .map(|d| &d.error)
        .collect();
    assert!(
        matches!(errors.as_slice(), [RdraError::FairOnReachProperty { id }] if id == "P"),
        "{errors:?}"
    );
    assert!(errors[0]
        .to_string()
        .contains("reachability needs no fairness"));
    assert!(model.temporal_properties.is_empty());
}

/// The errors of `src`, and the properties the model keeps.
fn property_errors(src: &str) -> (Vec<RdraError>, usize) {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, diags) = build_model(&ast);
    let errors = diags
        .into_iter()
        .filter(|d| !d.is_warning)
        .map(|d| d.error)
        .collect();
    (errors, model.temporal_properties.len())
}

const PRESENT_MODEL: &str = r#"
entity Order "注文" { id: Int @pk
  status: Enum(open, paid) @default(open) }
usecase Pay "支払い"
transitions(Pay, Order.status, open -> paid)
"#;

/// `.present()` on `eventually` and `leads_to` asks the goal for a present row; the model
/// keeps the flag, before or after `.fair`.
#[test]
fn present_on_a_goal_form_is_kept() {
    let src = format!(
        "{PRESENT_MODEL}property E eventually(Order.status == paid).present()\n\
         property L leads_to(Order.status == open, Order.status == paid).fair(Pay).present()\n\
         property M leads_to(Order.status == open, Order.status == paid).present().fair(Pay)\n\
         property N leads_to(Order.status == open, Order.status == paid)\n"
    );
    let (ast, parse_errors) = parse(&src);
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let flags: Vec<(&str, bool)> = model
        .temporal_properties
        .iter()
        .map(|p| (p.id.as_str(), p.present_goal))
        .collect();
    assert_eq!(flags, [("E", true), ("L", true), ("M", true), ("N", false)]);
}

/// A form with no goal a deleted row can meet takes no `.present()`.
#[test]
fn present_on_a_form_without_a_goal_is_an_error() {
    for (formula, form) in [
        ("always(Order.status == paid)", "always"),
        ("can_reach(Order.status == paid)", "can_reach"),
        ("stable(Order.status == paid)", "stable"),
        ("unchanged(Order.status)", "unchanged"),
        (
            "precedes(Order.status == open, Order.status == paid)",
            "precedes",
        ),
    ] {
        let src = format!("{PRESENT_MODEL}property P {formula}.present()\n");
        let (errors, kept) = property_errors(&src);
        assert!(
            matches!(errors.as_slice(), [RdraError::PresentOnNonGoalProperty { id, form: f }] if id == "P" && f == form),
            "{formula}: {errors:?}"
        );
        assert!(errors[0].to_string().contains("drop `.present()`"));
        assert_eq!(kept, 0, "{formula}");
    }
}

/// `.present()` takes no arguments and is written once.
#[test]
fn present_with_arguments_or_twice_is_an_error() {
    for chain in [".present(Pay)", ".present().present()"] {
        let src = format!("{PRESENT_MODEL}property P eventually(Order.status == paid){chain}\n");
        let (errors, kept) = property_errors(&src);
        assert!(
            matches!(errors.as_slice(), [RdraError::PresentRequiresNoArguments { id }] if id == "P"),
            "{chain}: {errors:?}"
        );
        assert_eq!(kept, 0, "{chain}");
    }
}

#[test]
fn test_duplicate_definition_same_kind() {
    let src = r#"
actor Customer "顧客"
actor Customer "重複"
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(!errors.is_empty());
    assert!(errors[0].error.to_string().contains("duplicate definition"));
}

#[test]
fn test_same_name_different_kind_allowed() {
    // `actor Add` and `usecase Add` must coexist without error when
    // references are qualified.
    let src = r#"
actor   Add "追加アクター"
usecase Add "追加UC"
performs(actor::Add, usecase::Add)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);

    let (model, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors.is_empty(),
        "unexpected errors: {:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );

    assert_eq!(model.actors.len(), 1);
    assert_eq!(model.use_cases.len(), 1);
    assert_eq!(model.relations.len(), 1);
}

#[test]
fn test_ambiguous_unqualified_reference() {
    // `contains`' second slot takes a use case and an API alike, so a bare `Add` there is
    // ambiguous; `usecase::Add` picks one.
    let src = r#"
buc     Order "注文"
usecase Add "追加UC"
api     Add "追加API"
contains(Order, Add)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let text = errors[0].error.to_string();
    assert!(text.contains("ambiguous reference"), "{text}");
    assert!(text.contains("usecase, api"), "{text}");

    let (ast, _) = parse(&src.replace("contains(Order, Add)", "contains(Order, usecase::Add)"));
    let (_, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
}

/// A bare name that declarations of several kinds share resolves by the kind of the slot it
/// is written in (#689): `performs` takes an actor first and a use case second.
#[test]
fn a_name_of_several_kinds_resolves_by_its_slot() {
    let src = r#"
actor   Add "追加アクター"
usecase Add "追加UC"
performs(Add, Add)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let performs: Vec<_> = (model.relations.iter())
        .filter(|r| r.kind == RelKind::Performs)
        .collect();
    assert_eq!(performs.len(), 1);
    assert!(matches!(performs[0].from, NodeRef::Actor(_)));
    assert!(matches!(performs[0].to, NodeRef::UseCase(_)));
}

/// An actor and an entity of one name (#689): every entity slot reads the entity, every actor
/// slot the actor, and `entity::Member` / `actor::Member` still pick one. A slot that takes
/// neither kind is an error, as before.
#[test]
fn an_actor_and_an_entity_may_share_a_name() {
    let src = r#"
actor Member "Member"
entity Member "Member account" {
  id: Int @pk
  status: Enum(a, b) @default(a)
}
entity Post "Post" {
  id: Int @pk
}
relate(Post, Member, N:1)
usecase Go "Go"
performs(Member, Go)
updates(Go, entity::Member)
reads(Go, Member)
transitions(Go, Member.status, a -> b)
condition Active "active"
holds(Active, Member.status == a).along(Post, Member)
forbidden(Member, Member.status == b).label("never b")
after(Go).assert(Member.status == b)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    assert_eq!(model.foreign_keys().count(), 1);
    let entity = |r: &&crate::model::Relation| matches!(r.to, NodeRef::Entity(_));
    let rels = |kind: RelKind| {
        (model.relations.iter())
            .filter(|r| r.kind == kind)
            .filter(entity)
            .count()
    };
    assert_eq!(rels(RelKind::Updates), 1);
    assert_eq!(rels(RelKind::Reads), 1);
    let (ast, _) = parse("actor Member \"m\"\nentity Member \"m\" {\n  id: Int @pk\n}\nbuc B \"b\"\ncontains(B, Member)\n");
    let (_, diags) = build_model(&ast);
    assert!(diags.iter().any(|d| !d.is_warning), "{diags:?}");
}

#[test]
fn test_type_mismatch() {
    let src = r#"
actor Customer "顧客"
usecase Browse "商品を探す"
performs(Browse, Customer)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(!errors.is_empty());
    assert!(errors[0].error.to_string().contains("type mismatch"));
}

#[test]
fn test_nm_relation_requires_via() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
relate(A, B, N:M)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(!errors.is_empty());
    assert!(errors[0].error.to_string().contains("N:M relation"));
    assert!(errors[0].error.to_string().contains(".via"));
}

#[test]
fn test_nm_relation_via_generates_fks() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
entity AB "AB" { id: Int @pk }
relate(A, B, N:M).via(AB)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(errors.is_empty(), "{errors:?}");

    let (ab_key, ab) = model.entities.iter().find(|(_, e)| e.id == "AB").unwrap();
    let fk_names: Vec<_> = ab
        .columns
        .iter()
        .filter(|c| model.column_fk(ab_key, &c.name).is_some())
        .map(|c| c.name.as_str())
        .collect();
    let unique: Vec<_> = model
        .unique_keys(ab_key)
        .into_iter()
        .map(|u| u.columns)
        .collect();
    assert!(fk_names.contains(&"a_id"), "{fk_names:?}");
    assert!(fk_names.contains(&"b_id"), "{fk_names:?}");
    let mut expected_unique = vec!["a_id".to_string(), "b_id".to_string()];
    expected_unique.sort();
    assert!(
        unique.iter().any(|u| {
            let mut sorted = u.clone();
            sorted.sort();
            sorted == expected_unique
        }),
        "expected composite unique on junction FKs, got {unique:?}"
    );

    let nm = model
        .relations
        .iter()
        .find(|r| matches!(r.kind, RelKind::RelateManyToMany))
        .expect("N:M relation");
    assert!(matches!(nm.via, Some(NodeRef::Entity(_))));

    let a_ek = model
        .entities
        .iter()
        .find(|(_, e)| e.id == "A")
        .map(|(k, _)| k)
        .unwrap();
    let b_ek = model
        .entities
        .iter()
        .find(|(_, e)| e.id == "B")
        .map(|(k, _)| k)
        .unwrap();
    let ab_ek = model
        .entities
        .iter()
        .find(|(_, e)| e.id == "AB")
        .map(|(k, _)| k)
        .unwrap();
    let synth_n1: Vec<_> = model
        .relations
        .iter()
        .filter(|r| matches!(r.kind, RelKind::RelateManyToOne))
        .collect();
    assert_eq!(
        synth_n1.len(),
        2,
        "expected synthesized J→A and J→B: {synth_n1:?}"
    );
    assert!(synth_n1
        .iter()
        .any(|r| r.from == NodeRef::Entity(ab_ek) && r.to == NodeRef::Entity(a_ek)));
    assert!(synth_n1
        .iter()
        .any(|r| r.from == NodeRef::Entity(ab_ek) && r.to == NodeRef::Entity(b_ek)));
}

#[test]
fn test_junction_unique_uses_nm_ends_not_all_fks() {
    let src = r#"
entity Student "Student" { id: Int @pk }
entity Course "Course" { id: Int @pk }
entity Campus "Campus" { id: Int @pk }
entity Enrollment "Enrollment" { id: Int @pk }
relate(Student, Course, N:M).via(Enrollment)
relate(Enrollment, Campus, N:1)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(errors.is_empty(), "{errors:?}");

    let (enrollment_key, enrollment) = model
        .entities
        .iter()
        .find(|(_, e)| e.id == "Enrollment")
        .unwrap();
    let fk_names: Vec<_> = enrollment
        .columns
        .iter()
        .filter(|c| model.column_fk(enrollment_key, &c.name).is_some())
        .map(|c| c.name.as_str())
        .collect();
    let unique: Vec<_> = model
        .unique_keys(enrollment_key)
        .into_iter()
        .map(|u| u.columns)
        .collect();
    assert!(fk_names.contains(&"student_id"), "{fk_names:?}");
    assert!(fk_names.contains(&"course_id"), "{fk_names:?}");
    assert!(fk_names.contains(&"campus_id"), "{fk_names:?}");

    let mut expected_unique = vec!["course_id".to_string(), "student_id".to_string()];
    expected_unique.sort();
    assert!(
        unique.iter().any(|u| {
            let mut sorted = u.clone();
            sorted.sort();
            sorted == expected_unique
        }),
        "unique must be N:M ends only, got {unique:?}"
    );
    assert!(
        !unique.iter().any(|u| u.contains(&"campus_id".to_string())),
        "campus_id must not join the N:M composite unique: {unique:?}"
    );
}

#[test]
fn test_shared_junction_via_rejected() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
entity C "C" { id: Int @pk }
entity D "D" { id: Int @pk }
entity J "J" { id: Int @pk }
relate(A, B, N:M).via(J)
relate(C, D, N:M).via(J)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::SharedJunctionVia { .. })),
        "expected SharedJunctionVia, got {errors:?}"
    );
}

#[test]
fn test_self_nm_relation_rejected() {
    let src = r#"
entity A "A" { id: Int @pk }
entity AA "AA" { id: Int @pk }
relate(A, A, N:M).via(AA)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::SelfNMRelation { .. })),
        "{:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_via_must_be_distinct_from_ends() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
relate(A, B, N:M).via(A)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::ViaMustBeDistinct { .. })),
        "{:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_unresolved_via_does_not_also_emit_nm_relation() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
relate(A, B, N:M).via(MissingJunction)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::UndefinedSymbol { .. })),
        "expected UndefinedSymbol, got: {:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
    assert!(
        !errors
            .iter()
            .any(|d| matches!(d.error, RdraError::NMRelation { .. })),
        "L4: unresolved .via must not also emit NMRelation: {:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_via_only_for_nm() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
entity J "J" { id: Int @pk }
relate(A, B, N:1).via(J)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::ViaOnlyForNM)),
        "{:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_via_requires_entity() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
relate(A, B, N:M).via("not-an-entity")
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::ViaRequiresEntity)),
        "{:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_nm_via_fk_conflict() {
    let src = r#"
entity A "A" { id: Int @pk }
entity B "B" { id: Int @pk }
entity AB "AB" {
  id: Int @pk
  a_id: Int
}
relate(A, B, N:M).via(AB)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors
            .iter()
            .any(|d| matches!(d.error, RdraError::FkConflict { .. })),
        "{:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_missing_pk_error() {
    let src = r#"
entity A "A" { name: String }
entity B "B" { id: Int @pk }
relate(B, A, N:1)
"#;
    let (ast, _) = parse(src);
    let (_, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(!errors.is_empty());
    assert!(errors[0].error.to_string().contains("missing @pk"));
}

#[test]
fn test_one_to_many_fk_on_to_side() {
    let src = r#"
entity Customer "顧客" { id: Int @pk }
entity Order "注文" { id: Int @pk }
relate(Customer, Order, 1:N)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);

    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(
        errors.is_empty(),
        "unexpected errors: {:?}",
        errors
            .iter()
            .map(|d| d.error.to_string())
            .collect::<Vec<_>>()
    );

    let (order_key, order) = model
        .entities
        .iter()
        .find(|(_, e)| e.id == "Order")
        .unwrap();
    let fk = order.columns.iter().find(|c| c.name == "customer_id");
    assert!(fk.is_some(), "customer_id FK not found in Order");
    assert!(model.column_fk(order_key, "customer_id").is_some());
}

#[test]
fn test_drives_false_on_equals_is_rejected() {
    let src = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  stock: Int
  selling: Int
}
usecase Pay "支払"
usecase Refund "返金"
drives(Pay, Order.status == paid, false)
drives(Refund, Order.stock < selling, false)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);

    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert_eq!(errors.len(), 1, "diags: {diags:?}");
    assert!(
        errors[0]
            .error
            .to_string()
            .contains("drives(..., status == paid, false)"),
        "{}",
        errors[0].error
    );
    assert!(
        model.column_effects.is_empty(),
        "equals+false must not register a column effect"
    );
    assert_eq!(model.proposition_effects.len(), 1);
    assert!(!model.proposition_effects[0].truth);
}

/// Each column `transitions` names is its own state model, and a value two of them share is
/// two states: an entity with several lifecycle columns names its states by column.
#[test]
fn several_lifecycle_columns_are_separate_state_models() {
    let src = r#"
entity Ticket "チケット" {
  id: Int @pk
  status: Enum(open, closed) @default(open)
  review: Enum(none "未審査", open "審査中") @default(none)
}
entity Note "メモ" { id: Int @pk  status: Enum(open, closed) @default(open) }
usecase Close "閉じる"
usecase Review "審査"
usecase Archive "保管"
transitions(Close, Ticket.status, open -> closed)
transitions(Review, Ticket.review, none -> open)
transitions(Archive, Note.status, open -> closed)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    let models: Vec<(&str, &str)> = crate::state_models(&model)
        .iter()
        .map(|sm| (sm.entity_id, sm.column))
        .collect();
    assert_eq!(
        models,
        [
            ("Note", "status"),
            ("Ticket", "review"),
            ("Ticket", "status")
        ]
    );
    let mut states: Vec<(&str, &str)> = model
        .states
        .values()
        .map(|s| (s.id.as_str(), s.label.as_str()))
        .collect();
    states.sort();
    assert_eq!(
        states,
        [
            ("Note_closed", "closed"),
            ("Note_open", "open"),
            ("Ticket_review_none", "未審査"),
            ("Ticket_review_open", "審査中"),
            ("Ticket_status_closed", "closed"),
            ("Ticket_status_open", "open"),
        ]
    );
}

fn event_origin_errors(line: &str) -> Vec<String> {
    let src = format!(
        r#"
entity Order "Order" {{
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  paid_at: DateTime @null
}}
usecase Pay "Pay"
event EvPay "Paid"
raises(Pay, EvPay)
{line}
"#
    );
    let (ast, parse_errors) = parse(&src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (_, diags) = build_model(&ast);
    diags
        .iter()
        .filter(|d| !d.is_warning)
        .map(|d| d.error.to_string())
        .collect()
}

#[test]
fn transitions_keyed_by_an_event_names_the_codemod() {
    for line in [
        "transitions(EvPay, Order.status, pending -> paid)",
        "transitions(event::EvPay, Order.status, pending -> paid)",
    ] {
        let errors = event_origin_errors(line);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("has kind event, expected usecase")
                    && e.contains("name the use case that raises `EvPay`")
                    && e.contains("scripts/migrate-phase3.py")),
            "{line}: {errors:?}"
        );
    }
}

#[test]
fn sets_with_an_event_origin_names_the_codemod() {
    let errors = event_origin_errors("sets(event::EvPay, Order.paid_at == present)");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("predicate 'sets'") && e.contains("scripts/migrate-phase3.py")),
        "{errors:?}"
    );
}

#[test]
fn other_type_mismatches_keep_the_generic_hint() {
    let errors = event_origin_errors("sets(Order, Order.paid_at == present)");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("check that you are passing the right element type")),
        "{errors:?}"
    );
}

#[test]
fn unknown_ref_action_is_an_error_naming_the_accepted_actions() {
    let src = r#"
entity Customer "Customer" { id: Int @pk }
entity Order "Order" { id: Int @pk }
relate(Order, Customer, N:1).on_delete(set_nul).on_update(cascade)
"#;
    let (ast, _) = parse(src);
    let (model, diags) = build_model(&ast);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| !d.is_warning)
        .map(|d| d.error.to_string())
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("'set_nul' in .on_delete(...)")
            && errors[0].contains("cascade, restrict, set_null, set_default, no_action"),
        "{errors:?}"
    );
    let (_, fk) = model
        .foreign_keys()
        .next()
        .expect("the relate still yields its key");
    assert_eq!(fk.on_delete, None);
    assert_eq!(fk.on_update, Some(crate::model::RefAction::Cascade));
}
