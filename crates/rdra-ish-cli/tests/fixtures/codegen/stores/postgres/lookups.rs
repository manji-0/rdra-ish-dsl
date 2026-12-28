//! Lets members with 1, 2 and 20 sessions leave, each session with a grant and each grant with a
//! token, over the test tables, a mark before each.

use shop::domain::*;
use shop::svc::db::test_port;

fn main() {
    let mut port = test_port();
    let db = port.0.database();
    for count in [1, 2, 20] {
        let mut tx = db.begin().unwrap();
        let member = MemberRow {
            id: count.into(),
            status: MemberStatus::Open,
        };
        assert!(tx.insert_member(&member).unwrap());
        for n in count * 100..count * 101 {
            let session = Session {
                id: n.into(),
                member_id: count.into(),
            };
            let grant = GrantRow {
                id: format!("g{n}").into(),
                status: GrantStatus::Gone,
                session_id: n.into(),
            };
            let token = TokenRow {
                id: n.into(),
                status: TokenStatus::Gone,
                grant_id: Some(format!("g{n}").into()),
            };
            assert!(tx.insert_session(&session).unwrap());
            assert!(tx.insert_grant(&grant).unwrap());
            assert!(tx.insert_token(&token).unwrap());
        }
        let token = TokenRow {
            id: (10_000 + count).into(),
            status: TokenStatus::Live,
            grant_id: None,
        };
        assert!(tx.insert_token(&token).unwrap());
        StoreTx::commit(tx).unwrap();
    }
    for count in [1, 2, 20] {
        println!("-- {count}");
        execute_leave(db, count.into()).unwrap();
    }
}
