//! `updates(UC, Child).each(Parent)`: one step changes every matching child of the parent's row.

use super::*;

const CANCEL: &str = r#"
entity Order "O" { id: Int @pk  status: Enum(open, cancelled) @default(open) }
entity Alloc "A" { id: Int @pk  status: Enum(held, parked, shipped, released) @default(held) }
relate(Alloc, Order, N:1)
usecase Place "place"
creates(Place, Order)
usecase Hold "hold"
creates(Hold, Alloc)
condition StillOpen "open"
holds(StillOpen, Order.status == open)
applies_to(StillOpen, Hold)
usecase Ship "ship"
transitions(Ship, Alloc.status, held -> shipped)
usecase Cancel "cancel"
transitions(Cancel, Order.status, open -> cancelled)
transitions(Cancel, Alloc.status, held -> released)
updates(Cancel, Alloc).each(Order)
"#;

const POST: &str = r#"
entity Account "C" { id: Int @pk  bal: Int @default(0) }
entity Entry "E" { id: Int @pk  status: Enum(draft, posted) @default(draft) }
entity Line "L" { id: Int @pk  amount: Int  state: Enum(open, done) @default(open) }
relate(Line, Entry, N:1)
relate(Line, Account, N:1)
usecase Open "open"
creates(Open, Account)
usecase Write "write"
creates(Write, Entry)
usecase Add "add"
creates(Add, Line)
sets(Add, Line.amount == 1)
condition Draft "draft"
holds(Draft, Entry.status == draft)
applies_to(Draft, Add)
usecase Post "post"
transitions(Post, Entry.status, draft -> posted)
transitions(Post, Line.state, open -> done)
updates(Post, Line).each(Entry)
updates(Post, Account)
sets(Post, Account.bal == Account.bal + Line.amount)
"#;

/// The violated checks of `base` with `more`, at two rows.
fn violated(base: &str, more: &str) -> Vec<String> {
    let d = derive_scoped(
        &model_from(&format!("{base}{more}")),
        Bounds::VERIFY,
        &Scope::ALL,
    );
    (d.diags.iter().filter(|x| {
        matches!(
            x.diag,
            StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
        )
    }))
    .map(|x| x.diag.name(&[]))
    .collect()
}

#[test]
fn no_state_lies_between_two_rows_of_one_call() {
    let rule = "forbidden(Alloc, Order, Alloc.status == held, Order.status == cancelled).along(Alloc, Order)\n";
    assert_eq!(violated(CANCEL, rule), names(&[]));
    // Written for one row, the same use case leaves the other held.
    let one = CANCEL.replace("updates(Cancel, Alloc).each(Order)\n", "");
    assert_eq!(violated(&one, rule), names(&["MultiForbidden_Alloc_0"]));
}

#[test]
fn a_row_that_does_not_match_is_left_alone() {
    // A shipped row can lie under a cancelled order, and is still shipped.
    let rule = "forbidden(Alloc, Order, Alloc.status == shipped, Order.status == cancelled).along(Alloc, Order)\n";
    assert_eq!(violated(CANCEL, rule), names(&["MultiForbidden_Alloc_0"]));
}

#[test]
fn without_a_transition_every_row_of_the_parent_is_changed() {
    let src = CANCEL
        .replace(
            "status: Enum(held",
            "told: Bool @default(false)  status: Enum(held",
        )
        .replace(
            "transitions(Cancel, Alloc.status, held -> released)",
            "sets(Cancel, Alloc.told == true)",
        );
    let rule = "forbidden(Alloc, Order, Alloc.told == false, Order.status == cancelled).along(Alloc, Order)\n";
    assert_eq!(violated(&src, rule), names(&[]));
    // The shipped ones too, and none of an order that is open.
    let shipped = "forbidden(Alloc, Alloc.told == true, Alloc.status == shipped)\n";
    assert_eq!(violated(&src, shipped), names(&["Forbidden_Alloc_0"]));
    let open =
        "forbidden(Alloc, Order, Alloc.told == true, Order.status == open).along(Alloc, Order)\n";
    assert_eq!(violated(&src, open), names(&[]));
}

#[test]
fn an_after_assert_reads_the_rows_the_call_changed() {
    // Not those of other orders, nor the shipped ones, nor every row when the call changes none.
    let holds = "after(Cancel).assert(Order.status == cancelled, Alloc.status == released)\n";
    assert_eq!(violated(CANCEL, holds), names(&[]));
    let broken = "after(Cancel).assert(Alloc.status == held)\n";
    assert_eq!(violated(CANCEL, broken), names(&["AfterAssert_Cancel_0"]));
}

#[test]
fn a_row_several_rows_name_gets_the_sum() {
    let rules = "invariant(Account).when(Account.bal == 0).none(Line.state == done)\n\
                 invariant(Account).when(Account.bal == 1).at_most(1, Line.state == done)\n\
                 invariant(Account).when(Account.bal == 2).at_least(2, Line.state == done)\n";
    assert_eq!(violated(POST, rules), names(&[]));
    // Two on one account are reached: the sum is not the last one written.
    let two = "forbidden(Account, Account.bal == 2)\n";
    assert_eq!(violated(POST, two), names(&["Forbidden_Account_0"]));
}

#[test]
fn a_condition_one_matching_row_fails_refuses_the_call() {
    let kind = POST.replace("state: Enum", "ready: Bool @default(false)  state: Enum")
        + "usecase Check \"check\"\nupdates(Check, Line)\nsets(Check, Line.ready == true)\n\
           condition Ready \"ready\"\nholds(Ready, Line.ready == true)\napplies_to(Ready, Post)\n";
    let rule =
        "forbidden(Line, Entry, Line.ready == false, Entry.status == posted).along(Line, Entry)\n";
    assert_eq!(violated(&kind, rule), names(&[]));
    let reached =
        "forbidden(Line, Entry, Line.ready == true, Entry.status == posted).along(Line, Entry)\n";
    assert_eq!(violated(&kind, reached), names(&["MultiForbidden_Line_0"]));
}

/// What one step on every matching row cannot be is an error with its reason, never a step on one row.
#[test]
fn what_no_such_step_can_be_is_refused() {
    let why = |src: &str| -> Vec<String> {
        let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
        (d.diags.iter())
            .filter_map(|x| match &x.diag {
                StateDiag::UnsupportedEach { why, .. } => Some(why.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(why(CANCEL), names(&[]));
    assert_eq!(why(POST), names(&[]));
    let arm = "transitions(Cancel, Alloc.status, held -> released)\n";
    let each = "updates(Cancel, Alloc).each(Order)\n";
    for (src, said) in [
        (
            format!("{CANCEL}transitions(Cancel, Alloc.status, held -> parked)\n"),
            "chooses the next",
        ),
        (
            CANCEL.replace(
                arm,
                "transitions(Cancel, Alloc.status, held -> released).when(StillOpen)\n",
            ),
            "`.when(...)`",
        ),
        (
            CANCEL.replace("transitions(Cancel, Order.status, open -> cancelled)\n", ""),
            "writes no Order row",
        ),
        (
            CANCEL.replace(arm, "").replace(
                each,
                "deletes(Cancel, Alloc)\nupdates(Cancel, Alloc).each(Order)\n",
            ),
            "Alloc",
        ),
        (
            POST.replace("Account.bal + Line.amount", "Account.bal + 1"),
            "changes by an amount",
        ),
    ] {
        let d = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
        let errors: Vec<String> = (d.diags.iter())
            .filter(|x| {
                matches!(
                    x.diag,
                    StateDiag::UnsupportedEach { .. } | StateDiag::ConflictingEffects { .. }
                )
            })
            .map(|x| x.diag.to_string())
            .collect();
        assert!(
            errors.iter().any(|e| e.contains(said)),
            "{said}: {errors:?}"
        );
    }
}
