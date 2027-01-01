//! Posts batches of 1, 2 and 20 entries, each of an account of its own, over the test tables, a
//! mark before each.

use shop::domain::*;
use shop::svc::db::test_port;

fn batch(count: i64) -> BatchId {
    format!("00000000-0000-4000-8000-{count:012}").into()
}

fn main() {
    let mut port = test_port();
    let db = port.0.database();
    for count in [1, 2, 20] {
        let mut tx = db.begin().unwrap();
        let row = BatchRow {
            id: batch(count),
            status: BatchStatus::Draft,
            total: 0,
        };
        assert!(tx.insert_batch(&row).unwrap());
        for n in count * 100..count * 101 {
            let account = Account {
                id: n.into(),
                balance: 0,
            };
            let entry = EntryRow {
                id: n.into(),
                amount: 1,
                state: EntryState::Open,
                done_at: None,
                rev: 1,
                batch_id: batch(count),
                account_id: n.into(),
            };
            assert!(tx.insert_account(&account).unwrap());
            assert!(tx.insert_entry(&entry).unwrap());
        }
        StoreTx::commit(tx).unwrap();
    }
    for count in [1, 2, 20] {
        println!("-- {count}");
        let now: DateTime = "2027-01-02T00:00:00Z".parse().unwrap();
        execute_post(db, batch(count), |_, _| {
            Ok::<_, PostError>(PostValues { now })
        })
        .unwrap();
    }
}
