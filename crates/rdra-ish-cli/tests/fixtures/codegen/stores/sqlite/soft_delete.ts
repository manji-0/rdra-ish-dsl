// The deletes of soft_delete.rdra, over the tables `export --kind sql` writes and their foreign
// keys: `soft_delete.ts <schema>`.
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import * as d from "./domain.ts";
import { openDb } from "./svc/db.ts";
import { storeTables } from "./svc/stores.ts";

const [schema = ""] = process.argv.slice(2);
const raw = new DatabaseSync("soft.db");
raw.exec(readFileSync(schema, "utf8"));
for (const table of storeTables) {
  raw.exec(table);
}
const db = openDb("soft.db");
const must = <T, E>(r: d.Result<T, E>): T => {
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.value;
};
const said = (r: d.Result<unknown, { kind: string }>): string => (r.ok ? "ok" : r.error.kind);
const marks = (table: string, column: string): string => {
  const rows = raw.prepare(`SELECT "${column}" AS mark FROM "${table}" ORDER BY "id"`).all();
  return rows.map((row) => String(row.mark).replaceAll(/[0-9]/g, "9")).join(" ");
};
const none = async () => ({ ok: true, value: {} }) as const;
const addRoom = () => d.executeAddRoom(db, async () => ({ ok: true, value: { roomName: "attic" } }));

const room = must(await addRoom()).room.id;
const booking = must(await d.executeBook(db, { parentRoom: room }, none)).booking.id;
const badge = must(await d.executeGiveBadge(db, { parentRoom: room }, none)).badge.id;
console.log("a second badge", said(await d.executeGiveBadge(db, { parentRoom: room }, none)));
console.log("take the badge", said(await d.executeTakeBadge(db, { badge })), marks("Badge", "gone_on"));
console.log("another badge", said(await d.executeGiveBadge(db, { parentRoom: room }, none)));
console.log("a second attic", said(await addRoom()));
console.log("retire", said(await d.executeRetire(db, { room })), marks("Room", "retired_at"));
console.log("retire again", said(await d.executeRetire(db, { room })));
console.log("book it", said(await d.executeBook(db, { parentRoom: room }, none)));
console.log("another attic", said(await addRoom()), marks("Room", "retired_at"));
console.log("call off", said(await d.executeCallOff(db, { booking })), marks("Booking", "gone_at"));
const note = must(await d.executeWrite(db, async () => ({ ok: true, value: { noteText: "n" } }))).note.id;
console.log("tear", said(await d.executeTear(db, { note })), marks("Note", "is_gone"));
const draft = must(await d.executeStart(db, none)).draft.id;
const at = must(d.DateTime.parse("2026-01-01T00:00:00Z"));
const trash = () => d.executeTrash(db, { draft }, async () => ({ ok: true, value: { draftTrashedAt: at } }));
console.log("trash", said(await trash()), marks("Draft", "trashed_at"));
console.log("trash again", said(await trash()));
console.log("purge", said(await d.executePurge(db, { draft })), marks("Draft", "trashed_at"));
raw.exec(`UPDATE "Room" SET "name" = 'cellar' WHERE "id" <> ${room}; UPDATE "Room" SET "retired_at" = NULL WHERE "id" = ${room}`);
console.log("retire a restored room", said(await d.executeRetire(db, { room })));
