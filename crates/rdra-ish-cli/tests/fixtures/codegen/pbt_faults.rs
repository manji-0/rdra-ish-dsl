// Faults of tests/codegen_pbt_rust.rs and docs/design/pbt-conformance.md that `check
// --code=run` passes (the traces and their mutant self-check): each needs two orders, or a run
// longer than any trace. The Rust twin of ts_service/pbt_faults.ts, around the service of
// conformance_service.rs, which the test declares as the crate root with this file as the
// module `pbt_faults`. PBT_FAULT picks one; the base service's FAULT still works.
//   cancel-by-customer      Cancel writes every order of the customer, not just the one named
//   one-order-per-customer  Place refuses a second order of a customer
//   idempotency-by-time     a Pay at another order's payment time is a retry: ok, nothing written
//   long-history            every commit after the fifth fails
//   ascii-note              Place keeps the note without its non-ASCII letters, a column no trace compares
//   lost-update             Cancel overwrites a changed order, except the first one
use super::domain::*;
use super::Service;

pub struct FaultyService {
    base: Service,
    pbt_fault: String,
    commits: usize,
}

impl FaultyService {
    pub fn new(fault: &str, pbt_fault: &str) -> Self {
        Self {
            base: Service {
                fault: fault.to_string(),
                ..Service::default()
            },
            pbt_fault: pbt_fault.to_string(),
            commits: 0,
        }
    }

    /// A commit that went through, failed from the sixth on under `long-history`.
    fn count<E: From<StoreFailed>>(&mut self, out: Result<(), E>) -> Result<(), E> {
        if out.is_ok() && self.pbt_fault == "long-history" {
            self.commits += 1;
            if self.commits > 5 {
                return Err(StoreFailed::new("any", "audit log full").into());
            }
        }
        out
    }
}

impl ConformancePort for FaultyService {
    fn seed(&mut self, rows: StoreSnapshot) {
        self.base.seed(rows);
    }

    fn snapshot(&mut self) -> StoreSnapshot {
        self.base.snapshot()
    }
}

impl PlaceUseCase for FaultyService {
    /// A customer may hold one order: a uniqueness the model does not have.
    fn prepare_place(
        &mut self,
        parent_customer: CustomerId,
        order_id: OrderId,
        order_method: Method,
        order_note: String,
    ) -> Result<PlaceResult, PlaceError> {
        if self.pbt_fault == "one-order-per-customer"
            && self
                .base
                .orders
                .values()
                .any(|o| o.customer_id == parent_customer)
        {
            return Err(NotEnabled { usecase: "Place" }.into());
        }
        self.base
            .prepare_place(parent_customer, order_id, order_method, order_note)
    }

    fn commit_place(&mut self, write: PlaceResult) -> Result<(), PlaceError> {
        let out = self.base.commit_place(write);
        if self.pbt_fault == "ascii-note" {
            for o in self.base.orders.values_mut() {
                o.note.retain(|c| c.is_ascii());
            }
        }
        self.count(out)
    }
}

impl PayUseCase for FaultyService {
    fn prepare_pay(&mut self, order: OrderId, order_paid_at: DateTime) -> Result<PayOutcome, PayError> {
        self.base.prepare_pay(order, order_paid_at)
    }

    /// A payment whose time another order's payment has is taken as a retry: ok, nothing written.
    fn commit_pay(&mut self, write: PayOutcome) -> Result<(), PayError> {
        let PayOutcome::Ran(r) = &write;
        let (id, at) = (*r.order.id(), r.order.paid_at().clone());
        if self.pbt_fault == "idempotency-by-time"
            && self
                .base
                .orders
                .values()
                .any(|o| o.id != id && o.paid_at.as_ref() == Some(&at))
        {
            return Ok(());
        }
        let out = self.base.commit_pay(write);
        self.count(out)
    }
}

impl ShipUseCase for FaultyService {
    fn prepare_ship(&mut self, order: OrderId, shipment_id: ShipmentId) -> Result<ShipOutcome, ShipError> {
        self.base.prepare_ship(order, shipment_id)
    }

    fn commit_ship(&mut self, write: ShipOutcome) -> Result<(), ShipError> {
        let out = self.base.commit_ship(write);
        self.count(out)
    }
}

impl SendUseCase for FaultyService {
    fn prepare_send(&mut self, shipment: ShipmentId, ev_shipped: EvShipped) -> Result<SendOutcome, SendError> {
        self.base.prepare_send(shipment, ev_shipped)
    }

    fn commit_send(&mut self, write: SendOutcome) -> Result<(), SendError> {
        let out = self.base.commit_send(write);
        self.count(out)
    }
}

impl CancelUseCase for FaultyService {
    fn prepare_cancel(&mut self, order: OrderId) -> Result<CancelOutcome, CancelError> {
        self.base.prepare_cancel(order)
    }

    /// Cancel writes every order of the customer, not just the one named (WHERE customer_id = ?).
    /// Under `lost-update` it writes without a look at what the order became since it was read.
    fn commit_cancel(&mut self, write: CancelOutcome) -> Result<(), CancelError> {
        let customer = match &write {
            CancelOutcome::FromPending(r) => *r.order.customer_id(),
            CancelOutcome::FromPaid(r) => *r.order.customer_id(),
        };
        if self.pbt_fault == "lost-update" {
            let order = match &write {
                CancelOutcome::FromPending(r) => r.order.clone(),
                CancelOutcome::FromPaid(r) => r.order.clone(),
            };
            let id = order.id().get();
            if self.base.orders.keys().min() != Some(&id) {
                self.base.orders.insert(id, Order::Cancelled(order).into_row());
                return Ok(());
            }
        }
        let out = self.base.commit_cancel(write);
        if out.is_ok() && self.pbt_fault == "cancel-by-customer" {
            for o in self.base.orders.values_mut() {
                if o.customer_id == customer {
                    o.status = OrderStatus::Cancelled;
                }
            }
        }
        out
    }
}
