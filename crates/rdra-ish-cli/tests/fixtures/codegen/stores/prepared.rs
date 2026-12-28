//! The database of a program over the exported schema.
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use shop::svc::{db::Database, stores::STORE_TABLES};

#[path = "raw.rs"]
mod raw;

macro_rules! ran {
    ($call:expr) => {
        $call.unwrap()
    };
}

/// Runs a program that awaits nothing.
pub fn run(program: impl Future<Output = ()>) {
    let done = pin!(program).poll(&mut Context::from_waker(Waker::noop()));
    assert_eq!(done, Poll::Ready(()));
}

pub async fn prepared() -> Database {
    let args: Vec<String> = std::env::args().collect();
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    let mut statements = vec![args[2].as_str(), &schema];
    statements.extend(STORE_TABLES);
    raw::exec(&args[1], &statements);
    Database::open(&args[1]).unwrap()
}
