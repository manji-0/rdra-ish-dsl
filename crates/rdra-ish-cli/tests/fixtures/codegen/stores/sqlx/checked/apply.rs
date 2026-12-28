//! Runs files of SQL on the database that the macros of `sqlx` then check statements against.
use sqlx::AssertSqlSafe;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pool = sqlx::Pool::<sqlx::DATABASE>::connect(&args[1]).await.unwrap();
    for file in &args[2..] {
        let sql = std::fs::read_to_string(file).unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    }
}
