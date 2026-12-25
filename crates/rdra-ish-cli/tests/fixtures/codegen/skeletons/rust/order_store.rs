use super::db::{fault, DbError, Tx};
use crate::domain::{OrderId, OrderRow, OrderStatus, OrderStore};

impl OrderStore for Tx<'_> {
    fn load_order(&mut self, id: &OrderId) -> Result<Option<OrderRow>, DbError> {
        Ok(self.data.orders.iter().find(|r| r.id == *id).cloned())
    }

    fn all_order(&mut self) -> Result<Vec<OrderRow>, DbError> {
        Ok(self.data.orders.clone())
    }

    fn insert_order(&mut self, row: &OrderRow) -> Result<bool, DbError> {
        let free = self.load_order(&row.id)?.is_none() && !self.data.gone.contains(&row.id);
        if free {
            self.data.orders.push(row.clone());
        }
        Ok(free)
    }

    fn next_order_id(&mut self) -> Result<OrderId, DbError> {
        // The deleted ids count too: `insert_order` refuses them.
        let ids = (self.data.orders.iter().map(|r| r.id)).chain(self.data.gone.iter().copied());
        let last = ids.map(|id| id.get()).max().unwrap_or(0);
        Ok((last + i64::from(!fault("taken-id"))).into())
    }

    fn update_order(&mut self, row: &OrderRow, from: OrderStatus) -> Result<bool, DbError> {
        let still =
            |r: &&mut OrderRow| r.id == row.id && (r.status == from || fault("blind-write"));
        let at = self.data.orders.iter_mut().find(still);
        Ok(at.map(|r| *r = row.clone()).is_some())
    }

    fn delete_order(&mut self, id: &OrderId, from: OrderStatus) -> Result<bool, DbError> {
        let before = self.data.orders.len();
        self.data.orders.retain(|r| r.id != *id || r.status != from);
        let still = self.data.orders.len() < before;
        if still {
            self.data.gone.push(*id);
        }
        Ok(still)
    }
}
