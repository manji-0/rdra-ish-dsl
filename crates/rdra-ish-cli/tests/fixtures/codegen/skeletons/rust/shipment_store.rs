use super::db::{fault, DbError, Tx};
use crate::domain::{OrderId, ShipmentId, ShipmentRow, ShipmentStatus, ShipmentStore};

impl ShipmentStore for Tx<'_> {
    fn load_shipment(&mut self, id: &ShipmentId) -> Result<Option<ShipmentRow>, DbError> {
        Ok((self.data.shipments.iter()).find(|r| r.id == *id).cloned())
    }

    fn shipment_by_order_id(&mut self, value: &OrderId) -> Result<Vec<ShipmentRow>, DbError> {
        let mut rows = self.data.shipments.clone();
        rows.retain(|r| r.order_id == *value && !fault("lost-lookup"));
        Ok(rows)
    }

    fn all_shipment(&mut self) -> Result<Vec<ShipmentRow>, DbError> {
        Ok(self.data.shipments.clone())
    }

    fn insert_shipment(&mut self, row: &ShipmentRow) -> Result<bool, DbError> {
        let free = self.load_shipment(&row.id)?.is_none();
        if free {
            self.data.shipments.push(row.clone());
        }
        Ok(free)
    }

    fn next_shipment_id(&mut self) -> Result<ShipmentId, DbError> {
        let last = self.data.shipments.iter().map(|r| r.id.get()).max();
        Ok((last.unwrap_or(0) + 1).into())
    }

    fn update_shipment(
        &mut self,
        row: &ShipmentRow,
        from: ShipmentStatus,
    ) -> Result<bool, DbError> {
        let mut rows = self.data.shipments.iter_mut();
        let at = rows.find(|r| r.id == row.id && r.status == from);
        Ok(at.map(|r| *r = row.clone()).is_some())
    }
}
