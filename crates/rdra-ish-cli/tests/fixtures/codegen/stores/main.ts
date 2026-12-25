// The shop over the exported schema: twelve orders at once, the paying of one three times at once,
// and an order of no account. Prints what the test compares.
import { readFileSync } from "node:fs";
import type { AccountId, DateTime, OrderId } from "./domain.ts";
import { exec } from "./raw.ts";
import { openDb } from "./svc/db.ts";
import { pay } from "./svc/pay.ts";
import { place } from "./svc/place.ts";
import { storeTables } from "./svc/stores.ts";

const [, , url = "", before = ""] = process.argv;
// The stores' own tables may be there already.
await exec(url, [before, readFileSync("schema.sql", "utf8"), ...storeTables, ...storeTables]);
await exec(url, [`INSERT INTO "Account" ("id") VALUES (7)`]);

const db = openDb(url);
const account = (id: number) => ({ parentAccount: id as AccountId });
const orders = await Promise.all(Array.from({ length: 12 }, () => place(db, account(7))));
const ids = orders.map((o) => (o.ok ? o.value.order.id : o.error.kind));
console.log("placed", ids.sort((a, b) => Number(a) - Number(b)).join(" "));

const order = 1 as OrderId;
const at = "2026-12-25T09:30:00.250+09:00" as DateTime;
const paid = await Promise.all([1, 2, 3].map(() => pay(db, { order }, at)));
console.log("paid", paid.map((p) => (p.ok ? "ok" : p.error.kind)).sort().reverse().join(" "));

const none = await place(db, account(99));
console.log(none.ok ? "placed" : none.error.kind);
const row = await db.transaction((stores) => stores.order.load(order));
if (row.ok && row.value != null && row.value.paid_at !== null) {
  console.log("paid at", new Date(row.value.paid_at).toISOString());
}
process.exit(0);
