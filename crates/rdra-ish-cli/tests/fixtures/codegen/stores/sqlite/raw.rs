pub fn exec(url: &str, statements: &[&str]) {
    let db = rusqlite::Connection::open(url).unwrap();
    for sql in statements {
        db.execute_batch(sql).unwrap();
    }
}
