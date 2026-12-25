import type { ShipmentId, ShipmentRow, ShipmentStatus, ShipmentStore } from "../domain.ts";
import { type DbError, type Tx, fault, table } from "./db.ts";

export const shipmentStore = (tx: Tx): ShipmentStore<DbError> => {
  const rows = table<ShipmentId, ShipmentRow, ShipmentStatus>(tx, "Shipment", (row) => row.status);
  return {
    ...rows,
    byOrderId: (value) => rows.where((row) => fault !== "lost-lookup" && row.order_id === value),
  };
};
