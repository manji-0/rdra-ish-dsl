//! The handlers of the ticket service over the memory stores. `FAULT` names a mistake to plant.

use crate::domain::*;
use crate::dto::{self, ApiFailure, ApiRefusal};
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

/// The time `later` seconds from now.
fn time(later: i64) -> DateTime {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seconds = since.unwrap().as_secs() as i64 + later;
    // Good until 2099: no century year in between.
    let (mut days, mut year) = (seconds / 86_400, 1970);
    let leap = |year: i64| i64::from(year % 4 == 0);
    while days >= 365 + leap(year) {
        days -= 365 + leap(year);
        year += 1;
    }
    let mut month = 0;
    let lengths = [31, 28 + leap(year), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while days >= lengths[month] {
        days -= lengths[month];
        month += 1;
    }
    let (day, of_day) = (days + 1, seconds % 86_400);
    let (hour, minute, second) = (of_day / 3_600, of_day / 60 % 60, of_day % 60);
    format!("{year}-{:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z", month + 1)
        .parse()
        .unwrap()
}

type Answer = Result<(u16, serde_json::Value), ApiRefusal>;

fn failed<E: Into<ApiFailure>>(e: E) -> ApiRefusal {
    let mut refusal = e.into().refusal();
    if fault("missing_row_500") && refusal.status == 404 {
        refusal.status = 500;
    }
    if fault("every_error_400") {
        refusal.status = 400;
    }
    refusal
}

fn unread() -> ApiRefusal {
    ApiRefusal { status: 400, code: "request", detail: String::new() }
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, ApiRefusal> {
    serde_json::from_str(body).map_err(|_| unread())
}

fn id<T: From<i64>>(segment: &str) -> Result<T, ApiRefusal> {
    segment.parse::<i64>().map(T::from).map_err(|_| unread())
}

/// Answers a request: `account` is who the session is of.
pub fn answer(db: &mut Database, method: &str, path: &str, body: &str, account: i64) -> (u16, String) {
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let said = match (method, &segments[..]) {
        ("POST", ["members"]) => register(db, body),
        ("POST", ["shows"]) => add_show(db, body),
        ("POST", ["shows", show, "open"]) => open(db, show),
        ("POST", ["shows", show, "close"]) if fault("close_opens") => open(db, show),
        ("POST", ["shows", show, "close"]) => close(db, show),
        ("POST", ["orders"]) => place_order(db, body, account),
        ("POST", ["orders", order, "pay"]) if fault("pay_cancels") => cancel(db, order),
        ("POST", ["orders", order, "pay"]) => match pay(db, order) {
            Err(refusal) if fault("pay_error_200") => Ok((200, refusal.code.into())),
            said => said,
        },
        ("DELETE", ["orders", order]) => cancel(db, order),
        _ => panic!("no route for {method} {path}"),
    };
    match said {
        Err(_) if fault("two_lines") => (500, "one line\nanother".to_string()),
        Ok((status, body)) => (status, body.to_string()),
        Err(refusal) => (refusal.status, refusal.code.to_string()),
    }
}

fn organizer() -> OrganizerCapability {
    OrganizerCapability::issue()
}

fn member() -> MemberCapability {
    MemberCapability::issue()
}

fn register(db: &mut Database, body: &str) -> Answer {
    let request: dto::RegisterRequest = read(body)?;
    let email = request.email;
    execute_register(db, member().into(), |_, _| {
        Ok::<_, RegisterError>(RegisterValues { account_id: None, account_email: email })
    })
    .map_err(failed)?;
    Ok((201, "registered".into()))
}

fn add_show(db: &mut Database, body: &str) -> Answer {
    let request: dto::AddShowRequest = read(body)?;
    let (mut price, mut stock) = (request.price, request.stock);
    if fault("price_and_stock_swapped") {
        (price, stock) = (stock.to_string().parse().unwrap(), price.as_str().parse().unwrap());
    }
    execute_add_show(db, organizer().into(), |_, _| {
        Ok::<_, AddShowError>(AddShowValues {
            show_id: None,
            show_title: request.title,
            show_price: price,
            show_stock: stock,
        })
    })
    .map_err(failed)?;
    Ok((201, "added".into()))
}

fn open(db: &mut Database, show: &str) -> Answer {
    execute_open_sales(db, organizer().into(), id(show)?).map_err(failed)?;
    Ok((200, "open".into()))
}

fn close(db: &mut Database, show: &str) -> Answer {
    execute_close_sales(db, organizer().into(), id(show)?).map_err(failed)?;
    Ok((200, "closed".into()))
}

fn place_order(db: &mut Database, body: &str, account: i64) -> Answer {
    let request: dto::PlaceOrderRequest = read(body)?;
    let quantity = if fault("quantity_1") { 1 } else { request.quantity };
    let note = request.note.filter(|_| !fault("note_dropped"));
    execute_place_order(db, member().into(), request.show_id, account.into(), |_, _| {
        Ok::<_, PlaceOrderError>(PlaceOrderValues {
            order_id: None,
            order_quantity: quantity,
            // A total is the service's own: the model says nothing of it.
            order_total: "12.50".parse().unwrap(),
            order_note: note,
            order_pay_by: time(3_600),
        })
    })
    .map_err(failed)?;
    Ok((201, "placed".into()))
}

fn pay(db: &mut Database, order: &str) -> Answer {
    execute_pay(db, member().into(), id(order)?, |_, _| {
        Ok::<_, PayError>(PayValues { order_paid_at: time(0), now: time(0) })
    })
    .map_err(failed)?;
    Ok((200, "paid".into()))
}

fn cancel(db: &mut Database, order: &str) -> Answer {
    let order: OrderId = id(order)?;
    let mut tx = db.begin().unwrap();
    let show = match tx.load_order(&order).unwrap() {
        Some(row) => row.show_id,
        None => 0.into(),
    };
    drop(tx);
    execute_cancel(db, member().into(), order, show).map_err(failed)?;
    Ok((200, "cancelled".into()))
}
