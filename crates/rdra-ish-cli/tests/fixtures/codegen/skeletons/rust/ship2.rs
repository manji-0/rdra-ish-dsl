use super::db::Database;
use crate::domain::{execute_ship2, OrderId, Ship2Result, Ship2Values, ShipError, ShipmentId};

pub fn ship2(
    db: &mut Database,
    order: OrderId,
    shipment_id: ShipmentId,
) -> Result<Ship2Result, ShipError> {
    execute_ship2(db, order, |_, _| {
        Ok(Ship2Values {
            shipment_id: Some(shipment_id),
        })
    })
}
