//! The handlers of the two calls that change every matching row. `FAULT` names a mistake to plant.

use crate::domain::*;
use crate::dto::ApiFailure;
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

fn refused<E: Into<ApiFailure>>(e: E) -> u16 {
    e.into().refusal().status
}

fn cancel(db: &mut Database, order: OrderId) -> u16 {
    match execute_cancel_order(db, order) {
        Ok(_) => 204,
        Err(e) => refused(e),
    }
}

fn post(db: &mut Database, batch: BatchId, now: &str) -> u16 {
    let now = now.parse().unwrap();
    match execute_post(db, batch, |_, _| Ok::<_, PostError>(PostValues { now })) {
        Ok(_) => 204,
        // Says that nothing is wrong.
        Err(_) if fault("refusal_hidden") => 204,
        Err(e) => refused(e),
    }
}

/// Whether `text` is a UUID of a version and a variant in use, as the model asks.
fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let lengths: Vec<usize> = parts.iter().map(|p| p.len()).collect();
    lengths == [8, 4, 4, 4, 12]
        && parts.concat().bytes().all(|b| b.is_ascii_hexdigit())
        && ('1'..='8').contains(&parts[2].chars().next().unwrap())
        && "89abAB".contains(&parts[3][..1])
}

pub fn answer(db: &mut Database, path: &str, now: &str) -> u16 {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match parts[..] {
        ["orders", id, "cancel"] if fault("cancel_closes") => {
            match execute_close_order(db, id.parse::<i64>().unwrap().into()) {
                Ok(_) => 204,
                Err(e) => refused(e),
            }
        }
        ["orders", id, "cancel"] => cancel(db, id.parse::<i64>().unwrap().into()),
        ["batches", id, "post"] if !is_uuid(id) => 400,
        ["batches", id, "post"] => post(db, id.to_string().into(), now),
        _ => 404,
    }
}
