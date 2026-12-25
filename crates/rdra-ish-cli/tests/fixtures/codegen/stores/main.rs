//! The shop over the exported schema, as main.ts, one call after another.
use shop::domain::{AccountId, DateTime, Db, OrderStore, PayError, PlaceError};
use shop::svc::{db::Database, pay::pay, place::place, stores::STORE_TABLES};

mod raw;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (url, before) = (&args[1], &args[2]);
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    let account = r#"INSERT INTO "Account" ("id") VALUES (7)"#;
    let mut statements = vec![before.as_str(), &schema];
    statements.extend(STORE_TABLES.iter().chain(STORE_TABLES.iter()));
    statements.push(account);
    raw::exec(url, &statements);

    let mut db = Database::open(url).unwrap();
    let ids = (0..12).map(|_| place(&mut db, AccountId::from(7)).unwrap().order.id().to_string());
    println!("placed {}", ids.collect::<Vec<_>>().join(" "));

    let at: DateTime = "2026-12-25T09:30:00.250+09:00".parse().unwrap();
    let paid = [1; 3].map(|id| match pay(&mut db, id.into(), at.clone()) {
        Ok(_) => "ok",
        Err(PayError::NotEnabled(_)) => "NotEnabled",
        Err(error) => panic!("{error}"),
    });
    println!("paid {}", paid.join(" "));
    match place(&mut db, AccountId::from(99)) {
        Err(PlaceError::NotFound(_)) => println!("NotFound"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    let row = db.begin().unwrap().load_order(&1.into()).unwrap().unwrap();
    // PostgreSQL keeps the instant, SQLite the text.
    let texts = ["2026-12-25T00:30:00.25Z", at.as_str()];
    assert!(texts.contains(&row.paid_at.unwrap().as_str()));
    println!("paid at 2026-12-25T00:30:00.250Z");
}
