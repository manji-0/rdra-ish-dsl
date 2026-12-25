import type { OrderId, OrderRow, OrderStatus, OrderStore } from "../domain.ts";
import { type DbError, type Tx, table } from "./db.ts";

export const orderStore = (tx: Tx): OrderStore<DbError> =>
  table<OrderId, OrderRow, OrderStatus>(tx, "Order", (row) => row.status);
