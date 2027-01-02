//! Totals that no number of the language holds exactly.

use my_shop::domain::*;

fn files(receipts: &[&str], total: &str) -> bool {
    let row = ClaimRow { id: 1.into(), total: total.parse().unwrap(), status: ClaimStatus::Draft };
    let Claim::Draft(claim) = Claim::from_row(row).unwrap() else { unreachable!() };
    let receipt = |amount: &str, refused, claim_id: i64| Receipt {
        id: 1.into(),
        amount: amount.parse().unwrap(),
        refused,
        claim_id: claim_id.into(),
    };
    let mut rows: Vec<Receipt> = receipts.iter().map(|r| receipt(r, false, 1)).collect();
    // Neither counts: one is refused, and one is of another claim.
    rows.extend([receipt("0.01", true, 1), receipt("0.01", false, 2)]);
    file_claim(claim, &rows).is_ok()
}

#[test]
fn money_is_added_to_the_cent() {
    let cases: &[(&[&str], &str, bool)] = &[
        (&["0.10", "0.20"], "0.3", true),
        (&["0.1", "0.2"], "0.30", true),
        (&["-1.5", "4", "0.5"], "3.00", true),
        (&["99999999999999999999999999999999999999.99", "-99999999999999999999999999999999999998.99"], "1", true),
        (&["-0.25", "-0.75", "1.01"], "0.01", true),
        (&["0.5", "-0.5"], "0", true),
        (&[], "0", true),
        (&[], "1", false),
        (&["-0.5"], "0.5", false),
        (&["2.99"], "3", false),
        (&["10", "-7"], "3", true),
        (&["99999999999999999999999999999999999999.99", "0.01"], "0", false),
    ];
    for (receipts, total, ok) in cases {
        assert_eq!(files(receipts, total), *ok, "{receipts:?} {total}");
    }
}

fn posts(debits: &[i64], credits: &[i64]) -> bool {
    let row = EntryRow { id: 1.into(), status: EntryStatus::Draft };
    let Entry::Draft(entry) = Entry::from_row(row).unwrap() else { unreachable!() };
    let line = |side| move |amount: &i64| EntryLine { id: 1.into(), side, amount: *amount, entry_id: 1.into() };
    let credits = credits.iter().map(line(Side::Credit));
    let rows: Vec<EntryLine> = debits.iter().map(line(Side::Debit)).chain(credits).collect();
    post_entry(entry, &rows).is_ok()
}

#[test]
fn a_sum_does_not_wrap() {
    assert!(posts(&[i64::MAX, 2], &[i64::MAX, 1, 1]));
    assert!(!posts(&[i64::MAX, 1], &[i64::MAX]));
    assert!(!posts(&[i64::MAX, 1], &[i64::MIN]));
}
