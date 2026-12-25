//! Prints values of personal_data.rdra (codegen_marks.rs). Each value of a marked column holds
//! the text LEAK, which must not reach the output.

mod domain;
use domain::*;

fn show(name: &str, v: &dyn std::fmt::Debug) {
    println!("{name} {v:?} {v:#?}");
}

fn main() {
    let until = || "2026-01-02T03:04:05Z".parse::<DateTime>().expect("a time");
    let row = MemberRow {
        id: MemberId::from(1),
        status: MemberStatus::Active,
        email: "LEAK-email".to_string(),
        phone: Some("LEAK-phone".to_string()),
        tier: Some(MemberTier::Gold),
        misses: 424_242,
        verified: false,
        code_until: Some(until()),
        nickname: Some("shown-nickname".to_string()),
    };
    let memo_row = MemoRow {
        id: MemoId::from(2),
        body: "LEAK-body".to_string(),
        reply: Some("LEAK-reply".to_string()),
        flagged: true,
        written_at: until(),
        member_id: MemberId::from(1),
    };
    let member = Member::from_row(row.clone()).expect("a member");
    let memo = Memo::from_row(memo_row.clone());
    let joined = join(MemberId::from(3), Sensitive::new("LEAK-joined".to_string()));

    show("row", &row);
    show("state", &member);
    show("record row", &memo_row);
    show("record", &memo);
    show("wrapper", &memo.body);
    show("result", &joined);
    show(
        "dto",
        &MemberCard {
            email: "LEAK-dto".to_string(),
            phone: None,
            nickname: None,
        },
    );

    assert!(member.into_row() == row);
    assert_eq!(memo.body.expose(), "LEAK-body");
    assert!(memo.into_row() == memo_row);
    println!("done");
}
