import {
  type DateTime,
  type Db,
  type OrderId,
  type PayError,
  type PayOutcome,
  type Result,
  executePay,
} from "../domain.ts";
import type { DbError } from "./db.ts";

export function pay(db: Db<DbError>, args: Readonly<{ order: OrderId }>, at: DateTime): Promise<Result<PayOutcome, PayError>> {
  return executePay(db, args, async () => ({ ok: true, value: { orderPaidAt: at } }));
}
