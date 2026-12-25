//! A store in memory: a transaction works on a copy of it.

use crate::domain::{
    Account, Db, OrderId, OrderRow, RaisedEvent, RunMark, ServicePort, ShipmentRow, StoreTx, TestDb,
};

/// The bug to plant, by codegen_skeletons.rs.
pub fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

pub type DbError = std::io::Error;

#[derive(Clone, Default)]
pub struct Data {
    pub accounts: Vec<Account>,
    pub orders: Vec<OrderRow>,
    /// The ids of the deleted orders.
    pub gone: Vec<OrderId>,
    pub shipments: Vec<ShipmentRow>,
    pub marks: Vec<RunMark>,
    pub events: Vec<RaisedEvent>,
}

pub struct Tx<'t> {
    pub data: Data,
    held: &'t mut Data,
}

impl StoreTx for Tx<'_> {
    type Error = DbError;

    fn commit(self) -> Result<(), DbError> {
        *self.held = self.data;
        Ok(())
    }
}

#[derive(Default)]
pub struct Database(Data);

impl Db for Database {
    type Tx<'t> = Tx<'t>;

    fn begin(&mut self) -> Result<Tx<'_>, DbError> {
        Ok(Tx {
            data: self.0.clone(),
            held: &mut self.0,
        })
    }
}

impl TestDb for Database {
    fn reset(&mut self) {
        self.0 = Data::default();
    }
}

pub type Port = ServicePort<Database>;

pub fn test_port() -> Port {
    ServicePort(Database::default())
}
