//! Service module of tests/codegen_async_rust.rs: commit_service.rs on the async contracts of
//! `[code.rust] async = true`. Its store suspends in every write of a commit and is woken from
//! another thread, so the harness's `block_on` has to wait. FAULT=keep-mark plants one bug: the
//! store never deletes a run mark. An id is never used twice, as the model's slot is not.
use crate::domain::*;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Mutex, MutexGuard};
use std::task::Poll;

/// Every table, the run marks by (use case, entity, row id), and the raised events.
#[derive(Clone, Default)]
struct Store {
    keep_marks: bool,
    accounts: BTreeMap<i64, Account>,
    orders: BTreeMap<i64, OrderRow>,
    shipments: BTreeMap<i64, ShipmentRow>,
    marks: BTreeMap<(&'static str, &'static str, i64), u8>,
    ev_shipped: Vec<EvShipped>,
    /// Every id a row has had, deleted rows' included.
    used: BTreeSet<(&'static str, i64)>,
}

/// `NotFound` for the row `id` of `entity`.
fn not_found(usecase: &'static str, entity: &'static str, id: i64) -> NotFound {
    NotFound {
        usecase,
        entity,
        id: id.to_string(),
    }
}

/// The entity and the number of an id.
fn key(id: &StoredId) -> (&'static str, i64) {
    let n = match id {
        StoredId::Account(id) => id.get(),
        StoredId::Order(id) => id.get(),
        StoredId::Shipment(id) => id.get(),
    };
    (id.entity(), n)
}

impl Store {
    /// The tag of the row `id` names (`""` for a record), or `None` when there is no such row.
    fn tag(&self, id: &StoredId) -> Option<&'static str> {
        match id {
            StoredId::Account(id) => self.accounts.get(&id.get()).map(|_| ""),
            StoredId::Order(id) => self.orders.get(&id.get()).map(|r| r.status.as_str()),
            StoredId::Shipment(id) => self.shipments.get(&id.get()).map(|r| r.status.as_str()),
        }
    }

    /// Whether the row `id` names is still what `expected` names: the conditional write's
    /// WHERE clause.
    fn holds(&self, id: &StoredId, expected: ExpectedSource) -> bool {
        let tag = self.tag(id);
        match expected {
            ExpectedSource::Absent => !self.used.contains(&key(id)),
            ExpectedSource::Present => tag.is_some(),
            ExpectedSource::In { value, .. } => tag == Some(value),
        }
    }
}

impl CommitStore for Store {
    type Error = String;

    async fn write_row(&mut self, write: RowWrite) -> Result<bool, String> {
        pause().await;
        Ok(match write {
            RowWrite::Put { id, row, expected } => {
                let ok = self.holds(&id, expected);
                if ok {
                    self.used.insert(key(&id));
                    match row {
                        StoredRow::Account(r) => drop(self.accounts.insert(r.id.get(), r)),
                        StoredRow::Order(r) => drop(self.orders.insert(r.id.get(), r)),
                        StoredRow::Shipment(r) => drop(self.shipments.insert(r.id.get(), r)),
                    }
                }
                ok
            }
            RowWrite::Delete { id, expected } => {
                let ok = self.holds(&id, expected);
                if ok {
                    match id {
                        StoredId::Account(id) => drop(self.accounts.remove(&id.get())),
                        StoredId::Order(id) => drop(self.orders.remove(&id.get())),
                        StoredId::Shipment(id) => drop(self.shipments.remove(&id.get())),
                    }
                }
                ok
            }
        })
    }

    async fn write_mark(&mut self, write: MarkWrite) -> Result<bool, String> {
        pause().await;
        let (mark, delete) = match write {
            MarkWrite::Put(mark) => (mark, false),
            MarkWrite::Delete(mark) => (mark, true),
        };
        let id = match &mark {
            RunMark::ShipOrder { id, .. } => id.get(),
        };
        let key = (mark.usecase(), mark.entity(), id);
        let now = self.marks.get(&key).copied();
        let step = mark.step();
        if delete {
            if now != Some(step) {
                return Ok(false);
            }
            if !self.keep_marks {
                self.marks.remove(&key);
            }
        } else {
            let before = if step == 1 { None } else { Some(step - 1) };
            if now != before {
                return Ok(false);
            }
            self.marks.insert(key, step);
        }
        Ok(true)
    }

    async fn record_event(&mut self, event: RaisedEvent) -> Result<(), String> {
        match event {
            RaisedEvent::EvShipped(e) => self.ev_shipped.push(e),
        }
        Ok(())
    }
}

pub struct Service {
    store: Mutex<Store>,
}

/// Suspends once, and is woken from another thread, as a call to a database is.
async fn pause() {
    let mut started = false;
    std::future::poll_fn(move |cx| {
        if std::mem::replace(&mut started, true) {
            return Poll::Ready(());
        }
        let waker = cx.waker().clone();
        std::thread::spawn(move || waker.wake());
        Poll::Pending
    })
    .await;
}

impl Service {
    /// An empty store, with the fault `FAULT` names planted.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let keep_marks = std::env::var("FAULT").is_ok_and(|f| f == "keep-mark");
        Service {
            store: Mutex::new(Store { keep_marks, ..Store::default() }),
        }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    /// Commits any result in one transaction: a copy of the store takes the writes, and
    /// replaces it when they all hold.
    async fn commit<E: From<CommitFailed>>(&self, writes: impl IntoWrites) -> Result<(), E> {
        let mut tx = self.store().clone();
        commit_writes(&mut tx, writes).await?;
        *self.store() = tx;
        Ok(())
    }

    /// The order of `id`: `NotFound` when no order has it.
    fn order(&self, id: OrderId, usecase: &'static str) -> Result<Order, NotFound> {
        let row = self.store().orders.get(&id.get()).cloned();
        let row = row.ok_or_else(|| not_found(usecase, "Order", id.get()))?;
        Ok(Order::from_row(row).expect("the store holds valid rows"))
    }
}

impl ConformancePort for Service {
    async fn seed(&self, rows: StoreSnapshot) {
        let mut store = self.store();
        *store = Store { keep_marks: store.keep_marks, ..Store::default() };
        for a in rows.account {
            store.used.insert(key(&StoredId::Account(a.id)));
            store.accounts.insert(a.id.get(), a);
        }
        for o in rows.order {
            store.used.insert(key(&StoredId::Order(o.id)));
            store.orders.insert(o.id.get(), o);
        }
        for s in rows.shipment {
            store.used.insert(key(&StoredId::Shipment(s.id)));
            store.shipments.insert(s.id.get(), s);
        }
        for m in rows.ship_order_runs {
            store.marks.insert(("Ship", "Order", m.id.get()), m.step);
        }
        store.ev_shipped = rows.ev_shipped;
    }

    async fn snapshot(&self) -> StoreSnapshot {
        let store = self.store();
        StoreSnapshot {
            account: store.accounts.values().cloned().collect(),
            order: store.orders.values().cloned().collect(),
            shipment: store.shipments.values().cloned().collect(),
            ship_order_runs: store
                .marks
                .iter()
                .map(|(&(_, _, id), &step)| ShipOrderRun {
                    id: OrderId::from(id),
                    step,
                })
                .collect(),
            ev_shipped: store.ev_shipped.clone(),
        }
    }
}

impl PlaceUseCase for Service {
    async fn prepare_place(&self, parent_account: AccountId, order_id: OrderId) -> Result<PlaceResult, PlaceError> {
        let account = self.store().accounts.get(&parent_account.get()).cloned();
        place(
            account.ok_or_else(|| not_found("Place", "Account", parent_account.get()))?,
            order_id,
        )
    }

    async fn commit_place(&self, write: PlaceResult) -> Result<(), PlaceError> {
        self.commit(write).await
    }
}

impl PayUseCase for Service {
    async fn prepare_pay(&self, order: OrderId) -> Result<PayOutcome, PayError> {
        run_pay(self.order(order, "Pay")?)
    }

    async fn commit_pay(&self, write: PayOutcome) -> Result<(), PayError> {
        self.commit(write).await
    }
}

impl ShipUseCase for Service {
    /// The rows, then the core, then the run mark: the model's order.
    async fn prepare_ship1(&self, order: OrderId) -> Result<Ship1Outcome, ShipError> {
        let out = run_ship1(self.order(order, "Ship")?)?;
        if self.store().marks.contains_key(&("Ship", "Order", order.get())) {
            return Err(NotEnabled { usecase: "Ship" }.into());
        }
        Ok(out)
    }

    async fn commit_ship1(&self, write: Ship1Outcome) -> Result<(), ShipError> {
        self.commit(write).await
    }

    /// The core, then the run mark it continues: the model's order.
    async fn prepare_ship2(&self, order_mark: OrderId, shipment_id: ShipmentId) -> Result<Ship2Result, ShipError> {
        let out = ship2(ShipOrderMark1 { id: order_mark }, shipment_id)?;
        if self.store().marks.get(&("Ship", "Order", order_mark.get())) != Some(&1) {
            return Err(NotEnabled { usecase: "Ship" }.into());
        }
        Ok(out)
    }

    async fn commit_ship2(&self, write: Ship2Result) -> Result<(), ShipError> {
        self.commit(write).await
    }
}

impl SendUseCase for Service {
    /// The rows, then the core, then the raise: the model's order.
    async fn prepare_send(&self, shipment: ShipmentId, ev_shipped: EvShipped) -> Result<SendOutcome, SendError> {
        let row = self.store().shipments.get(&shipment.get()).cloned();
        let row = row.ok_or_else(|| not_found("Send", "Shipment", shipment.get()))?;
        let raised = self.store().ev_shipped.contains(&ev_shipped);
        let out = run_send(Shipment::from_row(row).expect("the store holds valid rows"), ev_shipped)?;
        if !raised {
            return Err(NotEnabled { usecase: "Send" }.into());
        }
        Ok(out)
    }

    async fn commit_send(&self, write: SendOutcome) -> Result<(), SendError> {
        self.commit(write).await
    }
}

impl CancelUseCase for Service {
    async fn prepare_cancel(&self, order: OrderId) -> Result<CancelOutcome, CancelError> {
        run_cancel(self.order(order, "Cancel")?)
    }

    async fn commit_cancel(&self, write: CancelOutcome) -> Result<(), CancelError> {
        self.commit(write).await
    }
}

impl PurgeUseCase for Service {
    async fn prepare_purge(&self, order: OrderId) -> Result<PurgeOutcome, PurgeError> {
        let shipments: Vec<ShipmentRow> = self.store().shipments.values().cloned().collect();
        run_purge(self.order(order, "Purge")?, &shipments)
    }

    async fn commit_purge(&self, write: PurgeOutcome) -> Result<(), PurgeError> {
        self.commit(write).await
    }
}

/// An HTTP handler over any service: a runtime of several threads takes only a `Send` future.
#[allow(clippy::manual_async_fn)] // the signature states `Send`, which `async fn` cannot
pub fn pay_handler<S: PayUseCase + Sync>(service: &S, order: OrderId) -> impl Future<Output = Result<(), PayError>> + Send + '_ {
    async move {
        let paid = service.prepare_pay(order).await?;
        service.commit_pay(paid).await
    }
}
