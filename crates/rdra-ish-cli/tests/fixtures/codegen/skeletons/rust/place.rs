use super::db::Database;
use crate::domain::{execute_place, AccountId, OrderId, PlaceError, PlaceResult, PlaceValues};

/// The use case's errors, and one of the service's own.
#[derive(Debug)]
pub enum Refused {
    Place(PlaceError),
    Closed,
}

impl From<PlaceError> for Refused {
    fn from(e: PlaceError) -> Self {
        Self::Place(e)
    }
}

pub fn place(
    db: &mut Database,
    account: AccountId,
    order: Option<OrderId>,
) -> Result<PlaceResult, Refused> {
    execute_place(db, account, |_, _| {
        let order_id = order.ok_or(Refused::Closed)?;
        Ok(PlaceValues { order_id })
    })
}
