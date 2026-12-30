//! The handler of the order of several lines. `FAULT` names a mistake to plant.

use crate::domain::*;
use crate::dto::{self, ApiFailure, ApiRefusal};
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

pub fn answer(
    db: &mut Database,
    body: &str,
    caller: Option<&str>,
) -> (u16, String) {
    if caller.is_none() {
        return (401, "who is it?".to_string());
    }
    let Ok(request) = serde_json::from_str::<dto::OrderRequest>(body) else {
        return (400, "request".to_string());
    };
    if fault("several_refused") && request.lines.len() > 1 {
        return (422, "Range_Order_total".to_string());
    }
    match place(db, request.note, request.lines) {
        Ok(order) => (201, order),
        Err(e) => {
            let refusal = ApiFailure::from(e).refusal();
            (refusal.status, refusal.code.to_string())
        }
    }
}

fn place(
    db: &mut Database,
    note: Option<String>,
    mut lines: Vec<dto::LineRequest>,
) -> Result<String, PlaceOrderError> {
    if fault("first_alone") {
        lines.truncate(1);
    }
    if fault("equal_lines_once") {
        lines.dedup();
    }
    if fault("qty_one") {
        lines.iter_mut().for_each(|line| line.qty = 1);
    }
    for i in 1..lines.len() {
        let first = lines[0].clone();
        if fault("first_qty") {
            lines[i].qty = first.qty;
        }
        if fault("first_product") {
            lines[i].product = first.product.clone();
        }
        if fault("further_swapped") {
            let line = &mut lines[i];
            std::mem::swap(&mut line.text, &mut line.mark);
        }
        if fault("first_text") {
            lines[i].text = first.text;
        }
    }
    // As the generated comment asks: two calls lock the products in one order.
    lines.sort_by_key(|line| line.product.to_string());
    let whole = lines.clone();
    let mut lines = lines.into_iter();
    let first = lines.next().expect("the DTO takes no empty list");
    let customer = CustomerCapability::issue();
    let placed = execute_place_order(db, customer.into(), first.product, |_, _| {
        Ok::<_, PlaceOrderError>(PlaceOrderValues {
            order_id: None,
            order_note: note.clone(),
            // A total is the service's own: the model says nothing of it.
            order_total: 1,
            order_line_id: None,
            order_line_qty: first.qty,
            order_line_text: first.text,
            order_line_mark: first.mark,
            more_order_line_rows: lines
                .map(|line| PlaceOrderMoreOrderLineRow {
                    product: line.product,
                    values: PlaceOrderMoreOrderLineValues {
                        order_line_id: None,
                        order_line_qty: line.qty,
                        order_line_text: line.text,
                        order_line_mark: line.mark,
                    },
                })
                .collect(),
        })
    });
    match placed {
        Ok(out) => {
            let order = dto::OrderResponse { id: *out.order.id(), note: out.order.note().cloned() };
            Ok(serde_json::to_string(&order).unwrap())
        }
        // Sells what it can, and says nothing.
        Err(e)
            if whole.len() > 1
                && (fault("refused_line_dropped")
                    || fault("missing_product_dropped") && matches!(e, PlaceOrderError::NotFound(_))) =>
        {
            place(db, note, whole[..whole.len() - 1].to_vec())
        }
        Err(e) => Err(e),
    }
}
