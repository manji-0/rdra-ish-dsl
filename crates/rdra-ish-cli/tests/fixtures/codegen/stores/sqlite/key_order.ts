// The order of the writes, over the tables `export --kind sql` writes: `key_order.ts <schema>`.
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import { executeDrop, executePlace, Money } from "./domain.ts";
import { openDb } from "./svc/db.ts";
import { storeTables } from "./svc/stores.ts";

const [schema = ""] = process.argv.slice(2);
const raw = new DatabaseSync("keys.db");
raw.exec(readFileSync(schema, "utf8"));
for (const table of storeTables) {
  raw.exec(table);
}
const db = openDb("keys.db");
const count = (table: string) => raw.prepare(`SELECT id FROM "${table}"`).all().length;
const place = async (total: string) => {
  const orderTotal = Money.parse(total);
  if (!orderTotal.ok) {
    throw new Error(total);
  }
  const done = await executePlace(db, async () => ({ ok: true, value: { orderTotal: orderTotal.value } }));
  console.log(done.ok ? "placed" : done.error.kind, count("Order"), count("Item"));
};
await place("1200.50");
await place("9".repeat(309));
const read = await db.transaction((stores) => stores.order.all());
console.log(read.ok ? read.value.map((order) => order.total).join(" ") : "unread");
const dropped = await executeDrop(db, { order: 1, item: 1 });
console.log(dropped.ok ? "dropped" : dropped.error.kind, count("Order"), count("Item"));
