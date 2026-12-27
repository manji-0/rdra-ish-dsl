//! Pairs of calls on PostgreSQL, as ../postgres/races.go: the second begins while the first holds
//! its transaction open, and each line says what the two returned, the second before the first where
//! it ended while the first held its transaction, so it did not wait.
use std::cell::Cell;
use std::time::Duration;

use shop::domain::{
    execute_book, execute_shut, BookError, BookValues, BookingRow, BookingStatus, BookingStore, Db,
    RoomId, StoreTx,
};
use shop::svc::{db::Database, stores::STORE_SCHEMA};
use sqlx::AssertSqlSafe;
use tokio::sync::Notify;

/// What the first call of a race tells the second, and hears from it.
#[derive(Default)]
struct Race {
    loaded: Notify,
    second_ended: Notify,
    overtaken: Cell<bool>,
}

impl Race {
    /// Lets the second call begin, and waits until it has ended or waits for a lock.
    async fn loaded(&self) {
        self.loaded.notify_one();
        let ended = self.second_ended.notified();
        let ended = tokio::time::timeout(Duration::from_millis(500), ended).await;
        self.overtaken.set(ended.is_ok());
    }
}

async fn race(first: impl AsyncFnOnce(&Race) -> String, second: impl AsyncFnOnce() -> String) {
    let race = Race::default();
    let (first, second) = tokio::join!(first(&race), async {
        race.loaded.notified().await;
        let said = second().await;
        race.second_ended.notify_one();
        said
    });
    if race.overtaken.get() {
        println!("second {second}, first {first}");
    } else {
        println!("first {first}, second {second}");
    }
}

async fn book(db: &Database, room: i64, race: Option<&Race>) -> String {
    let booked = execute_book(db, RoomId::from(room), async |_, _| {
        if let Some(race) = race {
            race.loaded().await;
        }
        Ok::<_, BookError>(BookValues { booking_id: None })
    });
    match booked.await {
        Ok(_) => "ok".to_string(),
        Err(BookError::Rejected(_)) => "Rejected".to_string(),
        Err(error) => error.to_string(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db = Database::open(&args[1]).await.unwrap();
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    let rooms = r#"INSERT INTO "Room" ("id", "open") VALUES (1, true), (2, true)"#;
    for sql in [args[2].as_str(), &schema, STORE_SCHEMA, rooms] {
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(&db.0).await.unwrap();
    }

    // The second changes a row the first only reads.
    race(async |r| book(&db, 1, Some(r)).await, async || {
        execute_shut(&db, RoomId::from(1)).await.map_or_else(|e| e.to_string(), |_| "ok".to_string())
    })
    .await;
    // The second adds a row the first found absent.
    race(async |r| book(&db, 2, Some(r)).await, async || book(&db, 2, None).await).await;
    // The second takes the id of a row the first deletes.
    race(
        async |r| {
            let mut tx = db.begin().await.unwrap();
            assert!(tx.delete_booking(&1.into(), BookingStatus::Held).await.unwrap());
            r.loaded().await;
            tx.commit().await.unwrap();
            "ok".to_string()
        },
        async || {
            let mut tx = db.begin().await.unwrap();
            let row = BookingRow { id: 1.into(), room_id: 2.into(), status: BookingStatus::Held };
            let inserted = tx.insert_booking(&row).await.unwrap();
            tx.commit().await.unwrap();
            format!("ok inserted {inserted}")
        },
    )
    .await;
}
