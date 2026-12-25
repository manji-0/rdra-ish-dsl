pub fn exec(url: &str, statements: &[&str]) {
    let mut db = postgres::Client::connect(url, postgres::NoTls).unwrap();
    for sql in statements {
        db.batch_execute(sql).unwrap();
    }
}
