//! The shop over the exported schema, as ../main.ts, one call after another.
use shop::domain::{AccountId, DateTime, Db, OrderStore, PayError, PlaceError};
use shop::svc::{db::Database, pay::pay, place::place, stores::STORE_SCHEMA};
use sqlx::AssertSqlSafe;

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    runtime.unwrap().block_on(run());
}

async fn run() {
    let args: Vec<String> = std::env::args().collect();
    let (url, before) = (&args[1], &args[2]);
    let db = Database::open(url).await.unwrap();
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    let account = r#"INSERT INTO "Account" ("id") VALUES (7)"#;
    for sql in [before.as_str(), &schema, STORE_SCHEMA, STORE_SCHEMA, account] {
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(&db.0).await.unwrap();
    }

    let mut ids = Vec::new();
    for _ in 0..12 {
        let placed = place(&db, AccountId::from(7)).await.unwrap();
        ids.push(placed.order.id().to_string());
    }
    println!("placed {}", ids.join(" "));

    let at: DateTime = "2026-12-25T09:30:00.250+09:00".parse().unwrap();
    let mut paid = Vec::new();
    for _ in 0..3 {
        paid.push(match pay(&db, 1.into(), at.clone()).await {
            Ok(_) => "ok",
            Err(PayError::NotEnabled(_)) => "NotEnabled",
            Err(error) => panic!("{error}"),
        });
    }
    println!("paid {}", paid.join(" "));
    match place(&db, AccountId::from(99)).await {
        Err(PlaceError::NotFound(_)) => println!("NotFound"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    // A time that leaves the seconds out.
    let at: DateTime = "2026-12-25T09:30+09:00".parse().unwrap();
    pay(&db, 2.into(), at).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let row = tx.load_order(&2.into()).await.unwrap().unwrap();
    let texts = ["2026-12-25T00:30:00Z", "2026-12-25T00:30:00.000000Z"];
    assert!(texts.contains(&row.paid_at.unwrap().as_str()));
    let row = tx.load_order(&1.into()).await.unwrap().unwrap();
    // Both keep the instant; SQLite holds six digits of the second's fraction.
    let texts = ["2026-12-25T00:30:00.25Z", "2026-12-25T00:30:00.250000Z"];
    assert!(texts.contains(&row.paid_at.unwrap().as_str()));
    println!("paid at 2026-12-25T00:30:00.250Z");
}
