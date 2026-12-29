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

/// The macros take a row in the state the call leaves it in.
macro_rules! show {
    ($row:expr, $status:ident) => {
        json(dto::ShowResponse {
            id: $row.id().clone(),
            title: $row.title().clone(),
            price: $row.price().clone(),
            stock: *$row.stock(),
            status: ShowResponseStatus::$status,
        })
    };
}

macro_rules! order {
    ($row:expr, $status:ident) => {
        json(dto::OrderResponse {
            id: if fault("another_id") { 999.into() } else { $row.id().clone() },
            status: OrderResponseStatus::$status,
            quantity: *$row.quantity(),
            total: if fault("total_0") { "0".parse().unwrap() } else { $row.total().clone() },
            // The cases write a value of any kind so; in a body it is a text like another.
            note: if fault("note_marked") { Some("?".to_string()) } else { $row.note().cloned() },
        })
    };
}

fn json<T: serde::Serialize>(dto: T) -> serde_json::Value {
    let mut body = serde_json::to_value(dto).unwrap();
    if fault("price_left_out") {
        body.as_object_mut().unwrap().remove("price");
    }
    if let (true, Some(total)) = (fault("total_as_number"), body.get_mut("total")) {
        *total = total.as_str().unwrap().parse::<f64>().unwrap().into();
    }
    body
}

/// Answers a request: `caller` is whose session it has, and `account` the id in it.
pub fn answer(
    db: &mut Database,
    method: &str,
    path: &str,
    body: &str,
    caller: Option<&str>,
    account: i64,
) -> (u16, String) {
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let open_to_all = segments == ["members"] || fault("anyone");
    if caller.is_none() && !open_to_all {
        return (401, "who is it?".to_string());
    }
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
    let out = execute_register(db, member().into(), |_, _| {
        let email = if fault("email_fixed") { Sensitive::new("s@example.com".to_string()) } else { email };
        Ok::<_, RegisterError>(RegisterValues { account_id: None, account_email: email })
    })
    .map_err(failed)?;
    Ok((201, json(dto::AccountResponse { id: out.account.id })))
}

fn add_show(db: &mut Database, body: &str) -> Answer {
    let request: dto::AddShowRequest = read(body)?;
    let (mut price, mut stock) = (request.price, request.stock);
    if fault("cents_dropped") {
        price = price.as_str().split('.').next().unwrap().parse().unwrap();
    }
    if fault("price_and_stock_swapped") {
        (price, stock) = (stock.to_string().parse().unwrap(), price.as_str().split('.').next().unwrap().parse().unwrap());
    }
    let out = execute_add_show(db, organizer().into(), |_, _| {
        Ok::<_, AddShowError>(AddShowValues {
            show_id: None,
            show_title: if fault("title_fixed") { "s".to_string() } else { request.title },
            show_price: price,
            show_stock: stock,
        })
    })
    .map_err(failed)?;
    Ok((201, show!(out.show, Draft)))
}

fn open(db: &mut Database, show: &str) -> Answer {
    let OpenSalesOutcome::Ran(out) = execute_open_sales(db, organizer().into(), id(show)?).map_err(failed)?;
    Ok((200, show!(out.show, OnSale)))
}

fn close(db: &mut Database, show: &str) -> Answer {
    let CloseSalesOutcome::Ran(out) = execute_close_sales(db, organizer().into(), id(show)?).map_err(failed)?;
    Ok((200, show!(out.show, Closed)))
}

fn place_order(db: &mut Database, body: &str, account: i64) -> Answer {
    let request: dto::PlaceOrderRequest = read(body)?;
    let quantity = if fault("quantity_1") { 1 } else { request.quantity };
    let note = request.note.filter(|_| !fault("note_dropped"));
    let PlaceOrderOutcome::FromOnSale(out) = execute_place_order(db, member().into(), request.show_id, account.into(), |_, _| {
        Ok::<_, PlaceOrderError>(PlaceOrderValues {
            order_id: None,
            order_quantity: quantity,
            // A total is the service's own: the model says nothing of it.
            order_total: if fault("total_negative") { "-1" } else { "12.50" }.parse().unwrap(),
            order_note: note,
            order_pay_by: time(3_600),
        })
    })
    .map_err(failed)?;
    Ok((201, order!(out.order, Placed)))
}

fn pay(db: &mut Database, order: &str) -> Answer {
    let PayOutcome::Ran(out) = execute_pay(db, member().into(), id(order)?, |_, _| {
        Ok::<_, PayError>(PayValues { order_paid_at: time(0), now: time(0) })
    })
    .map_err(failed)?;
    Ok((200, order!(out.order, Paid)))
}

fn cancel(db: &mut Database, order: &str) -> Answer {
    let order: OrderId = id(order)?;
    let mut tx = db.begin().unwrap();
    let show = match tx.load_order(&order).unwrap() {
        Some(row) => row.show_id,
        None => 0.into(),
    };
    drop(tx);
    let order = match execute_cancel(db, member().into(), order, show).map_err(failed)? {
        CancelOutcome::FromDraft(out) => out.order,
        CancelOutcome::FromOnSale(out) => out.order,
        CancelOutcome::FromClosed(out) => out.order,
    };
    Ok((200, order!(order, Cancelled)))
}
