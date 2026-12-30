//! The lists of a ticket service over the memory stores. `FAULT` names a mistake to plant.

use serde_json::{json, Value};

use crate::domain::*;
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

/// Every key there may be: the stores have no function for all rows.
const KEYS: std::ops::Range<i64> = 0..200;

fn shows(db: &mut Database) -> Vec<ShowRow> {
    let mut tx = db.begin().unwrap();
    KEYS.filter_map(|id| tx.load_show(&id.into()).unwrap()).collect()
}

fn orders(db: &mut Database) -> Vec<OrderRow> {
    let mut tx = db.begin().unwrap();
    let mut rows: Vec<OrderRow> = KEYS.filter_map(|id| tx.load_order(&id.into()).unwrap()).collect();
    if fault("strict") {
        // Correct too: it reads each row into a state of the domain, which refuses some.
        rows = rows.into_iter().map(|row| Order::from_row(row).unwrap().into_row()).collect();
    }
    rows
}

fn order(row: &OrderRow) -> Value {
    let mut item = json!({
        "id": row.id.to_string().parse::<i64>().unwrap(),
        "total": row.total.as_str(),
        "note": row.note,
        "status": row.status.as_str(),
        "paid_at": row.paid_at.as_ref().map(|t| t.as_str()),
    });
    if fault("note_dropped") {
        item["note"] = Value::Null;
    }
    if fault("total_left_out") {
        item.as_object_mut().unwrap().remove("total");
    }
    item
}

/// The number in the query under `name`.
fn asked(path: &str, name: &str) -> Option<usize> {
    let (_, query) = path.split_once('?')?;
    query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')?.parse().ok())
}

/// Answers a `GET`: `caller` is whose session it has, and `account` the id in it.
pub fn answer(db: &mut Database, path: &str, caller: Option<&str>, account: Option<&str>) -> (u16, String) {
    let segments: Vec<&str> = path.split('?').next().unwrap().split('/').skip(1).collect();
    let limit = asked(path, "limit");
    if caller.is_none() && segments != ["shows"] && !fault("anyone") {
        return (401, "who is it?".to_string());
    }
    let body = match segments[..] {
        ["shows"] => {
            let mut rows = shows(db);
            rows.retain(|r| r.status == ShowStatus::OnSale || fault("any_status"));
            rows.sort_by_key(|r| (r.starts_at.as_str().to_string(), r.id.to_string().parse::<i64>().unwrap()));
            if fault("by_id") {
                rows.sort_by_key(|r| r.id.to_string().parse::<i64>().unwrap());
            }
            if fault("reversed") {
                rows.reverse();
            }
            if fault("last_left_out") {
                rows.pop();
            }
            // The pages by a number of rows to pass over.
            let offset = asked(path, "offset").unwrap_or(0);
            let offset = if fault("offset_ignored") { 0 } else { offset };
            let offset = if fault("offset_by_one") && offset > 1 { offset + 1 } else { offset };
            let limit = limit.unwrap_or(if fault("page_of_5") { 5 } else { 100 });
            rows = rows.into_iter().skip(offset).take(limit).collect();
            if fault("empty_404") && rows.is_empty() {
                return (404, String::new());
            }
            let items: Vec<Value> = (rows.iter())
                .map(|r| json!({"id": r.id.to_string().parse::<i64>().unwrap(), "title": r.title, "starts_at": r.starts_at.as_str()}))
                .collect();
            match () {
                () if fault("two_lists") => json!({"items": items, "others": []}),
                () if fault("no_list") => json!({"count": items.len()}),
                // A list may be the body itself.
                () => json!(items),
            }
        }
        ["orders"] => {
            let mut rows = orders(db);
            rows.retain(|r| account == Some(r.account_id.to_string().as_str()) || fault("any_account"));
            rows.sort_by_key(|r| (r.placed_at.as_str().to_string(), r.id.to_string().parse::<i64>().unwrap()));
            if !fault("oldest_first") {
                rows.reverse();
            }
            // The pages by the key of the row before.
            let after = asked(path, "after").filter(|_| !fault("after_ignored"));
            let at = after.map_or(0, |id| rows.iter().position(|r| r.id.to_string() == id.to_string()).unwrap() + 1);
            let at = if fault("ties_left_out") && at > 0 {
                let last = rows[at - 1].placed_at.clone();
                rows.iter().position(|r| r.placed_at.as_str() < last.as_str()).unwrap_or(rows.len())
            } else {
                at
            };
            let limit = limit.unwrap_or(20) + usize::from(fault("one_too_many") && limit.is_some());
            let more = rows.len() > at + limit && !fault("no_next");
            let page: Vec<&OrderRow> = rows.iter().skip(at).take(limit).collect();
            let of_next = if fault("next_is_first") { page.first() } else { page.last() };
            let next = of_next.filter(|_| more).map(|r| r.id.to_string());
            if fault("page_500") && after.is_some() {
                return (500, String::new());
            }
            json!({"note": "a \"[text]\", {", "next": next, "items": page.into_iter().map(order).collect::<Vec<_>>()})
        }
        ["shows", show, "orders"] => {
            // Correct too: a show that is not there has no list.
            if !shows(db).iter().any(|r| r.id.to_string() == show) {
                return (404, String::new());
            }
            let show = if fault("one_show") { "9" } else { show };
            let rows = orders(db);
            let mut of: Vec<Value> = (rows.iter().filter(|r| r.show_id.to_string() == show)).map(order).collect();
            if fault("twice") && !of.is_empty() {
                of.push(of[0].clone());
            }
            json!({"warnings": [], "orders": of})
        }
        _ => panic!("no route for GET {path}"),
    };
    (200, body.to_string())
}
