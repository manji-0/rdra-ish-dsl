//! `updates(UC, E).role(role)`: one step writes the rows that the keys of another one name.

use super::*;

const TRANSFER: &str = r#"
entity Account "A" { id: Int @pk  balance: Int @range(0..2)  side: Enum(none, payer, payee) @default(none) }
entity Transfer "T" { id: Int @pk  amount: Int @range(1..2)  status: Enum(requested, posted) @default(requested) }
relate(Transfer, Account, N:1).role(debit)
relate(Transfer, Account, N:1).role(credit)
usecase Open "open"
usecase Request "request"
usecase Settle "settle"
creates(Open, Account)
chooses(Open, Account.balance)
creates(Request, Transfer)
chooses(Request, Transfer.amount)
transitions(Settle, Transfer.status, requested -> posted)
updates(Settle, Account).role(debit)
updates(Settle, Account).role(credit)
sets(Settle, Account.balance == Account.balance - Transfer.amount).role(debit)
sets(Settle, Account.balance == Account.balance + Transfer.amount).role(credit)
transitions(Settle, Account.side, none -> payer).role(debit)
transitions(Settle, Account.side, none -> payee).role(credit)
"#;

/// The errors and the violated checks of `src`, at two rows.
fn found(src: &str) -> Vec<String> {
    let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    let of = |x: &&Diag| {
        matches!(
            x.diag,
            StateDiag::ConstraintViolated { .. }
                | StateDiag::ConflictingEffects { .. }
                | StateDiag::UnsupportedRole { .. }
        )
    };
    d.diags
        .iter()
        .filter(of)
        .map(|x| x.diag.name(&[]))
        .collect()
}

fn with(more: &str) -> Vec<String> {
    found(&format!("{TRANSFER}{more}"))
}

#[test]
fn each_line_writes_the_row_of_its_role() {
    let side = |is: &str, role: &str| {
        format!("forbidden(Transfer, Account, Transfer.status == posted, Account.side != {is}).along(Transfer, Account).role({role})\n")
    };
    let own = side("payer", "debit") + &side("payee", "credit");
    assert_eq!(with(&own), names(&[]));
    let swapped = side("payer", "credit") + &side("payee", "debit");
    assert_eq!(
        with(&swapped),
        names(&["MultiForbidden_Transfer_0", "MultiForbidden_Transfer_1"])
    );
}

#[test]
fn a_condition_reads_the_row_of_its_role() {
    let only = |role: &str| {
        format!("condition Empty \"empty\"\nholds(Empty, Account.balance == 0).role({role})\napplies_to(Empty, Settle)\nforbidden(Transfer, status == posted)\n")
    };
    // An empty account gives nothing and may be given to.
    assert_eq!(with(&only("debit")), names(&[]));
    assert_eq!(with(&only("credit")), names(&["Forbidden_Transfer_0"]));
}

#[test]
fn the_rows_of_two_roles_are_not_one() {
    let same = TRANSFER.replace(
        "chooses(Open, Account.balance)\n",
        "sets(Open, Account.balance == 2)\n",
    );
    let posted = format!("{same}forbidden(Transfer, status == posted)\n");
    let model = model_from(&posted);
    let one = derive_scoped(
        &model,
        Bounds::uniform(std::num::NonZeroU8::MIN, 5),
        &Scope::ALL,
    );
    let violated = |d: &StateDiag| matches!(d, StateDiag::ConstraintViolated { .. });
    assert!(
        !one.diags.iter().any(|x| violated(&x.diag)),
        "{:?}",
        one.diags
    );
}

#[test]
fn a_line_without_a_role_is_of_the_new_row() {
    let price = r#"
entity Price "P" { id: Int @pk  state: Enum(current, ended) @default(current) }
relate(Price, Price, N:1).optional().role(replaces)
usecase First "first"
usecase Change "change"
creates(First, Price)
creates(Change, Price)
updates(Change, Price).role(replaces)
transitions(Change, Price.state, current -> ended).role(replaces)
"#;
    assert_eq!(
        found(&format!("{price}forbidden(Price, state == ended)\n")),
        names(&["Forbidden_Price_0"])
    );
    let own = format!("{price}updates(Change, Price)\n");
    assert_eq!(
        found(&own),
        names(&["ConflictingEffects_Change_Price__exists"])
    );
}

#[test]
fn a_row_that_no_written_row_names_is_unsupported() {
    let lone = TRANSFER
        .lines()
        .filter(|l| {
            !l.starts_with("transitions(Settle, Transfer") && !l.contains("Transfer.amount)")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let found = found(&lone);
    assert!(
        found.contains(&"UnsupportedRole_Settle_Account_debit".to_string()),
        "{found:?}"
    );
}
