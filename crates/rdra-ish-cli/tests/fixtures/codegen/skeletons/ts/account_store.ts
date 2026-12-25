import type { AccountId, Account, AccountStore } from "../domain.ts";
import { type DbError, type Tx, table } from "./db.ts";

export const accountStore = (tx: Tx): AccountStore<DbError> =>
  table<AccountId, Account, null>(tx, "Account", () => null);
