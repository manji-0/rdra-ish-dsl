import {
  type Db,
  type OrderId,
  type Result,
  type Ship2Result,
  type ShipError,
  type ShipmentId,
  executeShip2,
} from "../domain.ts";
import type { DbError } from "./db.ts";

export function ship2(db: Db<DbError>, args: Readonly<{ orderMark: OrderId }>, shipment: ShipmentId): Promise<Result<Ship2Result, ShipError>> {
  return executeShip2(db, args, async () => ({ ok: true, value: { shipmentId: shipment } }));
}
