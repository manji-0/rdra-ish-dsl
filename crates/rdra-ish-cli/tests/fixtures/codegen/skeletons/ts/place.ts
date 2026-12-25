import {
  type AccountId,
  type Db,
  type PlaceError,
  type PlaceResult,
  type PlaceValues,
  type Result,
  executePlace,
} from "../domain.ts";
import type { DbError } from "./db.ts";

/** An error of the service's own: the shop is closed. */
export type Closed = Readonly<{ kind: "Closed" }>;

export function place(
  db: Db<DbError>,
  args: Readonly<{ parentAccount: AccountId }>,
  open: boolean,
): Promise<Result<PlaceResult, PlaceError | Closed>> {
  return executePlace(db, args, async (): Promise<Result<PlaceValues, Closed>> =>
    open ? { ok: true, value: {} } : { ok: false, error: { kind: "Closed" } },
  );
}
