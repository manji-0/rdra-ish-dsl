//! The handlers of the two calls that write rows by their role. `FAULT` names a mistake to plant.

use crate::domain::*;
use crate::dto::{ApiFailure, PriceRequest};
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

fn refused<E: Into<ApiFailure>>(e: E) -> u16 {
    e.into().refusal().status
}

fn settle(db: &mut Database, transfer: TransferId, now: DateTime) -> u16 {
    if fault("settle_does_nothing") {
        return 204;
    }
    let values = |_: &SettleTransferContext, _: &mut _| {
        Ok::<_, SettleTransferError>(SettleTransferValues { now })
    };
    match execute_settle_transfer(db, transfer, values) {
        Ok(_) => 204,
        // Says that nothing is wrong.
        Err(_) if fault("refusal_hidden") => 204,
        Err(e) => refused(e),
    }
}

fn change(db: &mut Database, old: PriceId, body: &str, now: DateTime) -> u16 {
    let Ok(PriceRequest { amount }) = serde_json::from_str(body) else {
        return 400;
    };
    if fault("new_beside_old") {
        let values = |_: &SetPriceContext, _: &mut _| {
            Ok::<_, SetPriceError>(SetPriceValues { price_id: None, price_amount: amount })
        };
        return execute_set_price(db, values).map_or_else(refused, |_| 204);
    }
    let values = |_: &ChangePriceContext, _: &mut _| {
        Ok::<_, ChangePriceError>(ChangePriceValues { price_id: None, price_amount: amount, now })
    };
    execute_change_price(db, old, values).map_or_else(refused, |_| 204)
}

pub fn answer(db: &mut Database, path: &str, body: &str, now: &str) -> u16 {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let now = now.parse().unwrap();
    let id = |text: &str| text.parse::<i64>().unwrap();
    match parts[..] {
        ["transfers", transfer, "settle"] => settle(db, id(transfer).into(), now),
        ["prices", old, "change"] => change(db, id(old).into(), body, now),
        _ => 404,
    }
}
