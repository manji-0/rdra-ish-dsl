// Faults of tests/codegen_pbt.rs and docs/design/pbt-conformance.md that `check --code=run`
// passes (the traces and their mutant self-check): each needs two orders, or a run longer than
// any trace. PBT_FAULT picks one; the base service's FAULT still works.
//   cancel-by-customer      Cancel writes every order of the customer, not just the one named
//   one-order-per-customer  Place refuses a second order of a customer
//   idempotency-by-time     a Pay at another order's payment time is a retry: ok, nothing written
//   long-history            every commit after the fifth fails
//   ascii-note              Place keeps the note without its non-ASCII letters, a column no trace compares
//   lost-update             Cancel overwrites a changed order, except the first one
import * as d from "./domain.ts";
import { OrderService } from "./order_service.ts";

declare const process: { env: Record<string, string | undefined> };

type Inner = { orders: Map<number, d.OrderRow> };

export class FaultyService extends OrderService {
  private readonly pbtFault = process.env["PBT_FAULT"] ?? "";
  private commits = 0;

  constructor() {
    super();
    const base = { place: this.preparePlace, pay: this.commitPay, cancel: this.commitCancel, ship: this.commitShip, placed: this.commitPlace, send: this.commitSend };
    const inner = this as unknown as Inner;
    const count = async <T,>(r: Promise<d.Result<void, T>>): Promise<d.Result<void, T | d.StoreFailed>> => {
      const out = await r;
      if (out.ok && this.pbtFault === "long-history" && ++this.commits > 5) {
        return { ok: false, error: { kind: "StoreFailed", usecase: "any", cause: "audit log full" } };
      }
      return out;
    };
    // Cancel writes every order of the customer, not just the one named (WHERE customer_id = ?).
    // Under `lost-update` it writes without a look at what the order became since it was read.
    this.commitCancel = async (r) => {
      if (this.pbtFault === "lost-update" && r.order.id !== Math.min(...inner.orders.keys())) {
        inner.orders.set(r.order.id, d.Order.toRow(r.order));
        return { ok: true, value: undefined };
      }
      const out = await base.cancel(r);
      if (out.ok && this.pbtFault === "cancel-by-customer") {
        for (const [id, o] of inner.orders) {
          if (o.customer_id === r.order.customer_id) inner.orders.set(id, { ...o, status: "cancelled" });
        }
      }
      return out;
    };
    // A customer may hold one order: a uniqueness the model does not have.
    this.preparePlace = async (args) => {
      if (this.pbtFault === "one-order-per-customer" && [...inner.orders.values()].some((o) => o.customer_id === args.parentCustomer)) {
        return { ok: false, error: { kind: "NotEnabled", usecase: "Place" } };
      }
      return base.place(args);
    };
    // A payment whose time another order's payment has is taken as a retry: ok, nothing written.
    this.commitPay = async (r) => {
      if (this.pbtFault === "idempotency-by-time" && [...inner.orders.values()].some((o) => o.id !== r.order.id && o.paid_at !== null && o.paid_at === d.Order.toRow(r.order).paid_at)) {
        return { ok: true, value: undefined };
      }
      return count(base.pay(r)) as Promise<d.Result<void, d.PayError>>;
    };
    this.commitShip = async (r) => count(base.ship(r)) as Promise<d.Result<void, d.ShipError>>;
    this.commitPlace = async (r) => {
      const out = await base.placed(r);
      if (out.ok && this.pbtFault === "ascii-note") {
        const row = d.Order.toRow(r.order);
        inner.orders.set(row.id, { ...row, note: row.note.replace(/[^\x00-\x7f]/g, "") });
      }
      return count(Promise.resolve(out)) as Promise<d.Result<void, d.PlaceError>>;
    };
    this.commitSend = async (r) => count(base.send(r)) as Promise<d.Result<void, d.SendError>>;
  }
}
