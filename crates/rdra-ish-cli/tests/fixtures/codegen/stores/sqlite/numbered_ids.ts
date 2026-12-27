// The ids of the stores, over the tables `export --kind sql` writes: `numbered_ids.ts <schema>`.
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import { executeIssueBadge, executeOpenSession, executeOpenTicket } from "./domain.ts";
import { openDb } from "./svc/db.ts";
import { storeTables } from "./svc/stores.ts";

const [schema = ""] = process.argv.slice(2);
const raw = new DatabaseSync("ids.db");
raw.exec(readFileSync(schema, "utf8"));
for (const table of storeTables) {
  raw.exec(table);
}
const db = openDb("ids.db");
for (let i = 0; i < 2; i += 1) {
  for (const done of [
    await executeIssueBadge(db, async () => ({ ok: true, value: { badgeCode: "ab" } })),
    await executeOpenTicket(db, async () => ({ ok: true, value: {} })),
    await executeOpenSession(db, async () => ({ ok: true, value: { sessionNote: "" } })),
  ]) {
    if (!done.ok) {
      throw new Error(JSON.stringify(done.error));
    }
  }
}
const ids = (table: string) => raw.prepare(`SELECT id FROM "${table}" ORDER BY id`).all().map((row) => String(row["id"]));
console.log(ids("Badge").join(" "));
console.log(ids("Ticket").join(" "));
console.log(ids("Session").map((id) => id.length).join(" "));
