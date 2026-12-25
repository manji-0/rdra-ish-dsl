import {
  type AccountId,
  type Db,
  type OrderId,
  type PlaceError,
  type PlaceResult,
  type Result,
  executePlace,
} from "../domain.ts";
import type { DbError } from "./db.ts";

/** An error of the service's own: the shop is closed. */
export type Closed = Readonly<{ kind: "Closed" }>;

export function place(
  db: Db<DbError>,
  args: Readonly<{ parentAccount: AccountId }>,
  order: OrderId | null,
): Promise<Result<PlaceResult, PlaceError | Closed>> {
  return executePlace(db, args, async (): Promise<Result<{ orderId: OrderId }, Closed>> =>
    order === null ? { ok: false, error: { kind: "Closed" } } : { ok: true, value: { orderId: order } },
  );
}
