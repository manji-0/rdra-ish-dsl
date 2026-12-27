//! The database of a program over the exported schema.
use std::future::Future;

use shop::svc::{db::Database, stores::STORE_SCHEMA};
use sqlx::AssertSqlSafe;

macro_rules! ran {
    ($call:expr) => {
        $call.await.unwrap()
    };
}

pub fn run(program: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    runtime.unwrap().block_on(program);
}

pub async fn prepared() -> Database {
    let args: Vec<String> = std::env::args().collect();
    let db = Database::open(&args[1]).await.unwrap();
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    for sql in [args[2].as_str(), &schema, STORE_SCHEMA] {
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(&db.0).await.unwrap();
    }
    db
}
