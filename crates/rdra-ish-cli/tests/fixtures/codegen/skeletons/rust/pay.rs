use super::db::Database;
use crate::domain::{execute_pay, DateTime, OrderId, PayError, PayOutcome, PayValues};

pub fn pay(db: &mut Database, order: OrderId, at: DateTime) -> Result<PayOutcome, PayError> {
    execute_pay(db, order, |_, _| Ok(PayValues { order_paid_at: at }))
}
